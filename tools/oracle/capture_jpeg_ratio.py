#!/usr/bin/env python3
"""Capture JPEG files whose channels are sampled at ratios that are not whole numbers (3:2, 4:3).

The pinned reference refuses these files (libjpeg-turbo JERR_FRACT_SAMPLE_NOTIMPL), so this is not a parity
fixture: decoding them is an extension. Writes OUT_DIR/raster_jpeg_ratio.json: the files and the BGR arrays a
decoder should give, from code that shares nothing with ftx-trace:
- the samples of each channel are what Pillow decodes from that channel alone as a gray JPEG with the same
  coefficients;
- Pillow's own BILINEAR resize, a triangle filter between sample centres, takes them to full size over the
  span the image covers. It rounds after each direction and ftx-trace once, so a sample may differ by 1.

Most files are Adobe RGB (transform 0), so a pixel is its three samples; YCbCr goes through Pillow's own
conversion, with a wider tolerance. The interleaved files come from the small baseline encoder below, the
progressive ones from Pillow's own scans of each channel, put into one file. Usage:
    python capture_jpeg_ratio.py OUT_DIR          (needs numpy and pillow 12.3; deterministic)
"""

from __future__ import annotations

import base64
import io
import json
import sys
from pathlib import Path

import numpy as np
import PIL
from PIL import Image, features

ZIGZAG = sorted(range(64), key=lambda n: (n // 8 + n % 8, (n // 8, n % 8)[(n // 8 + n % 8) % 2 == 0]))
Q = 3                                                   # one flat quantization table
# One valid Huffman table per class: every symbol an encoder can need, each with an 8-bit code.
DC = ([0] * 7 + [12] + [0] * 8, list(range(12)))
AC_SYMBOLS = [0x00, 0xF0] + [r << 4 | s for s in range(1, 11) for r in range(16)]
AC = ([0] * 7 + [len(AC_SYMBOLS)] + [0] * 8, AC_SYMBOLS)


def codes(table):
    return {s: format(i, "08b") for i, s in enumerate(table[1])}


DC_CODE, AC_CODE = codes(DC), codes(AC)
BASIS = np.array([[np.cos((2 * x + 1) * u * np.pi / 16) * (np.sqrt(1 / 8) if u == 0 else 0.5) for x in range(8)]
                  for u in range(8)])


def blocks(plane, rows, cols):
    """The quantized, zigzag coefficients of `rows` x `cols` blocks, the plane's edge repeated to fill them."""
    p = np.pad(plane.astype(float), ((0, rows * 8 - plane.shape[0]), (0, cols * 8 - plane.shape[1])), "edge") - 128
    b = p.reshape(rows, 8, cols, 8).swapaxes(1, 2)
    return np.rint((BASIS @ b @ BASIS.T) / Q).astype(int).reshape(rows, cols, 64)[..., ZIGZAG]


def bits(v):
    n = abs(v).bit_length()
    return n, format(v if v > 0 else v + (1 << n) - 1, f"0{n}b") if n else ""


def segment(marker, body):
    return bytes([0xFF, marker]) + (len(body) + 2).to_bytes(2, "big") + bytes(body)


def baseline(planes, factors, w, h, head=b""):
    """One interleaved baseline scan."""
    mh, mv = (max(f[i] for f in factors) for i in (0, 1))
    mx, my = -(-w // (8 * mh)), -(-h // (8 * mv))
    if len(planes) == 1:
        factors = [(1, 1)]
    coef = [blocks(p, my * v, mx * k) for p, (k, v) in zip(planes, factors)]
    out, last = [], [0] * len(planes)
    for y in range(my):
        for x in range(mx):
            for c, (k, v) in enumerate(factors):
                for at in range(k * v):
                    z = [int(q) for q in coef[c][y * v + at // k, x * k + at % k]]
                    n, tail = bits(z[0] - last[c])
                    last[c] = z[0]
                    out.append(DC_CODE[n] + tail)
                    run = 0
                    for q in z[1:max((i for i in range(64) if z[i]), default=0) + 1]:
                        if q == 0:
                            run += 1
                            continue
                        out += [AC_CODE[0xF0]] * (run // 16)
                        n, tail = bits(q)
                        out.append(AC_CODE[run % 16 << 4 | n] + tail)
                        run = 0
                    if z[63] == 0:
                        out.append(AC_CODE[0])
    s = "".join(out)
    s += "1" * (-len(s) % 8)
    data = bytes(int(s[i:i + 8], 2) for i in range(0, len(s), 8)).replace(b"\xff", b"\xff\x00")
    ids = range(1, len(planes) + 1)
    frame = bytes([8]) + h.to_bytes(2, "big") + w.to_bytes(2, "big") + bytes([len(planes)])
    frame += b"".join(bytes([i, k << 4 | v, 0]) for i, (k, v) in zip(ids, factors))
    scan = bytes([len(planes)]) + b"".join(bytes([i, 0]) for i in ids) + bytes([0, 63, 0])
    return (b"\xff\xd8" + head + segment(0xDB, [0] + [Q] * 64) + segment(0xC0, frame)
            + segment(0xC4, [0, *DC[0], *DC[1]]) + segment(0xC4, [0x10, *AC[0], *AC[1]]) + segment(0xDA, scan)
            + data + b"\xff\xd9")


def progressive(planes, factors, w, h, head=b""):
    """Pillow's progressive scans of each channel's gray file, one channel after another in one frame."""
    body, files = b"", []
    for c, p in enumerate(planes):
        f = io.BytesIO()
        Image.fromarray(p).save(f, "JPEG", progressive=True, qtables=[[Q] * 64])
        files.append(f.getvalue())
        d, i = files[-1], 2
        while d[i + 1] != 0xD9:
            end = i + 2 + int.from_bytes(d[i + 2:i + 4], "big")
            if d[i + 1] == 0xC4:
                body += d[i:end]
            elif d[i + 1] == 0xDA:
                body += d[i:i + 5] + bytes([c + 1]) + d[i + 6:end]
                start = end
                while not (d[end] == 0xFF and d[end + 1] != 0):
                    end += 1
                body += d[start:end]
            i = end
    frame = bytes([8]) + h.to_bytes(2, "big") + w.to_bytes(2, "big") + bytes([len(planes)])
    frame += b"".join(bytes([c + 1, k << 4 | v, 0]) for c, (k, v) in enumerate(factors))
    return (b"\xff\xd8" + head + segment(0xDB, [0] + [Q] * 64) + segment(0xC2, frame) + body + b"\xff\xd9"), files


def main() -> int:
    out_dir = Path(sys.argv[1])
    adobe = segment(0xEE, b"Adobe\x00\x64\x00\x00\x00\x00\x00")
    rng = np.random.default_rng(29)
    cases = []

    def scene(h, w, c):
        """Smooth waves, one hard-edged line and a little noise, over the whole image's span."""
        y, x = (np.arange(n) + 0.5 for n in (h, w))
        y, x = y[:, None] / h, x[None, :] / w
        a = 128 + 80 * np.sin((5 + c) * x + 2 * y) * np.cos((3 + 2 * c) * y) + rng.normal(0, 3, (h, w))
        a[abs(y - 0.2 - 0.6 * x) < 0.06] = 30 + 60 * c
        return np.clip(a, 0, 255).astype(np.uint8)

    def add(cid, w, h, factors, kind=baseline, rgb=True):
        mh, mv = (max(f[i] for f in factors) for i in (0, 1))
        planes = [scene(-(-h * v // mv), -(-w * k // mh), c) for c, (k, v) in enumerate(factors)]
        if kind is baseline:
            data = baseline(planes, factors, w, h, adobe if rgb else b"")
            files = [baseline([p], [(1, 1)], p.shape[1], p.shape[0]) for p in planes]
        else:
            data, files = progressive(planes, factors, w, h, adobe if rgb else b"")
        full = []
        for f, (k, v) in zip(files, factors):
            gray = Image.open(io.BytesIO(f))
            assert gray.mode == "L"
            full.append(gray.resize((w, h), Image.Resampling.BILINEAR, box=(0, 0, w * k / mh, h * v / mv)))
        picture = Image.merge("RGB" if rgb else "YCbCr", full).convert("RGB")
        bgr = np.asarray(picture)[..., ::-1]
        cases.append({"id": cid, "input": {"jpeg": base64.b64encode(data).decode()}, "tolerance": 1 if rgb else 4,
                      "output": {"shape": [h, w, 3], "bgr": bgr.reshape(-1).tolist()}})

    add("across-3to2", 53, 29, [(3, 1), (2, 1), (2, 1)])
    add("down-3to2", 29, 53, [(1, 3), (1, 2), (1, 2)])
    add("across-3to2-down-2to1", 53, 29, [(3, 2), (2, 1), (2, 1)])
    add("across-4to3", 41, 23, [(4, 1), (3, 1), (3, 1)])
    add("first-channel-coarser", 43, 19, [(2, 1), (3, 1), (3, 1)])
    add("three-different", 35, 37, [(1, 3), (2, 2), (1, 2)])
    for w, h in ((1, 1), (2, 5), (5, 2)):
        add(f"narrow-{w}x{h}", w, h, [(3, 1), (2, 1), (2, 1)])
        add(f"narrow-down-{w}x{h}", w, h, [(1, 3), (1, 2), (1, 2)])
    add("ycbcr-across-3to2", 53, 29, [(3, 1), (2, 1), (2, 1)], rgb=False)
    add("progressive-across-3to2", 53, 29, [(3, 1), (2, 1), (2, 1)], progressive)
    add("progressive-both-3to2", 47, 45, [(3, 3), (2, 2), (2, 2)], progressive)

    meta = {"numpy_version": np.__version__, "pillow_version": PIL.__version__,
            "libjpeg_turbo_version": features.version("libjpeg_turbo")}
    path = out_dir / "raster_jpeg_ratio.json"
    path.write_text(json.dumps({"schema": "ftx-oracle/1", "subsystem": "trace", "fixture": "raster_jpeg_ratio",
                                "meta": meta, "cases": cases}, separators=(",", ":")) + "\n")
    print(f"wrote {len(cases)} cases to {path}, {path.stat().st_size} bytes")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
