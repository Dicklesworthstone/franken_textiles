#!/usr/bin/env python3
"""Offline converter from pinned upstream zhojyu/nedo checkpoints (.pt or NEDW) to .ftxnedo.

Format (`FTXNEDO1`):
  - 8 bytes: magic `b"FTXNEDO1"`
  - 8 bytes: little-endian u64 UTF-8 JSON header byte length (<= 65536)
  - N bytes: canonical UTF-8 JSON header (NedoWeightHeader)
  - remaining bytes: raw IEEE-754 little-endian f32 payload (`compression == "none"`)
    or raw DEFLATE stream (`compression == "deflate"`, RFC 1951, wbits=-15)
"""

from __future__ import annotations

import argparse
import gzip
import hashlib
import json
import math
import os
import struct
import sys
import tempfile
import zlib
from pathlib import Path

MAGIC_FTXNEDO1 = b"FTXNEDO1"
MAGIC_NEDW = b"NEDW"
PINNED_REPO = "https://github.com/zhojyu/nedo"
PINNED_COMMIT = "ef77a7c9738d705e24c7d5644e4ef968ea6f485a"
PINNED_CHECKPOINT = "checkpoints/2026-12-05.pt"
PINNED_CHECKPOINT_SHA256 = "2be06733c735120e89ad008b1a79e216290a3026db9b83d5cb6389e06b3c498f"
PINNED_NEDW_SHA256 = "65a502f432d8cf0c7b6e808d8eae5678dfa7688401ccf8ab3d35186d16562f09"
PINNED_LICENSE = "Apache-2.0"


def expected_tensor_spec(width: int, depth: int, input_dim: int = 9) -> list[tuple[str, tuple[int, ...]]]:
    spec: list[tuple[str, tuple[int, ...]]] = [
        ("input_encoder.0.weight", (width, input_dim)),
        ("input_encoder.0.bias", (width,)),
        ("input_encoder.2.weight", (width, width)),
        ("input_encoder.2.bias", (width,)),
    ]
    for b in range(depth):
        spec.extend([
            (f"blocks.{b}.norm1.weight", (width,)),
            (f"blocks.{b}.norm1.bias", (width,)),
            (f"blocks.{b}.projection.weight", (width, width)),
            (f"blocks.{b}.projection.bias", (width,)),
            (f"blocks.{b}.norm2.weight", (width,)),
            (f"blocks.{b}.norm2.bias", (width,)),
            (f"blocks.{b}.mlp.0.weight", (4 * width, width)),
            (f"blocks.{b}.mlp.0.bias", (4 * width,)),
            (f"blocks.{b}.mlp.2.weight", (width, 4 * width)),
            (f"blocks.{b}.mlp.2.bias", (width,)),
        ])
    spec.extend([
        ("output_norm.weight", (width,)),
        ("output_norm.bias", (width,)),
        ("direction_head.0.weight", (width, width)),
        ("direction_head.0.bias", (width,)),
        ("direction_head.2.weight", (3, width)),
        ("direction_head.2.bias", (3,)),
        ("scale_head.0.weight", (width, width)),
        ("scale_head.0.bias", (width,)),
        ("scale_head.2.weight", (3, width)),
        ("scale_head.2.bias", (3,)),
    ])
    return spec


def expected_param_count(width: int, depth: int, input_dim: int = 9) -> int:
    total = 0
    for _, shape in expected_tensor_spec(width, depth, input_dim):
        n = 1
        for d in shape:
            n *= d
        total += n
    return total


def sha256_bytes(data: bytes) -> str:
    return hashlib.sha256(data).hexdigest()


def deflate_raw(data: bytes) -> bytes:
    comp = zlib.compressobj(level=9, method=zlib.DEFLATED, wbits=-15)
    return comp.compress(data) + comp.flush()


def inflate_raw(data: bytes) -> bytes:
    return zlib.decompress(data, wbits=-15)


def load_pt(path: Path, allow_unpinned: bool) -> tuple[bytes, dict]:
    raw_file = path.read_bytes()
    file_sha = sha256_bytes(raw_file)
    if not allow_unpinned and file_sha != PINNED_CHECKPOINT_SHA256:
        raise SystemExit(
            f"ERROR: checkpoint SHA-256 mismatch:\n"
            f"  got:      {file_sha}\n"
            f"  expected: {PINNED_CHECKPOINT_SHA256}\n"
            f"Pass --allow-unpinned only for intentionally unpinned custom checkpoints."
        )
    import torch  # offline conversion only

    ckpt = torch.load(path, map_location="cpu", weights_only=True)
    if not isinstance(ckpt, dict) or "network" not in ckpt or "config" not in ckpt:
        raise SystemExit("ERROR: checkpoint must be a dict with 'network' and 'config' keys")
    net_cfg = ckpt["config"].get("network", {})
    width = int(net_cfg["width"])
    depth = int(net_cfg["depth"])
    initial_scale = float(net_cfg["initial_scale"])
    sd = ckpt["network"]
    spec = expected_tensor_spec(width, depth, 9)
    expected_keys = [k for k, _ in spec]
    if list(sd.keys()) != expected_keys:
        missing = sorted(set(expected_keys) - set(sd.keys()))
        extra = sorted(set(sd.keys()) - set(expected_keys))
        raise SystemExit(f"ERROR: state_dict key mismatch (missing={missing}, extra={extra})")

    chunks: list[bytes] = []
    param_count = 0
    for key, shape in spec:
        tensor = sd[key].detach().cpu().to(dtype=torch.float32).contiguous()
        if tuple(tensor.shape) != shape:
            raise SystemExit(f"ERROR: tensor {key} has shape {tuple(tensor.shape)}, expected {shape}")
        if not bool(torch.isfinite(tensor).all()):
            raise SystemExit(f"ERROR: tensor {key} contains non-finite values")
        vals = tensor.view(-1).tolist()
        chunks.append(struct.pack(f"<{len(vals)}f", *vals))
        param_count += len(vals)

    payload = b"".join(chunks)
    assert param_count == expected_param_count(width, depth, 9)
    assert len(payload) == 4 * param_count
    meta = {
        "width": width,
        "depth": depth,
        "input_dim": 9,
        "initial_scale": initial_scale,
        "layer_norm_eps": 1e-5,
        "param_count": param_count,
        "upstream": {
            "repo": PINNED_REPO,
            "commit": PINNED_COMMIT if file_sha == PINNED_CHECKPOINT_SHA256 else "unpinned",
            "checkpoint": PINNED_CHECKPOINT if file_sha == PINNED_CHECKPOINT_SHA256 else path.name,
            "checkpoint_sha256": file_sha,
            "license": PINNED_LICENSE,
        },
    }
    return payload, meta


def load_nedw(path: Path, allow_unpinned: bool) -> tuple[bytes, dict]:
    raw_file = path.read_bytes()
    file_sha = sha256_bytes(raw_file)
    if not allow_unpinned and file_sha != PINNED_NEDW_SHA256:
        raise SystemExit(
            f"ERROR: NEDW SHA-256 mismatch:\n"
            f"  got:      {file_sha}\n"
            f"  expected: {PINNED_NEDW_SHA256}\n"
            f"Pass --allow-unpinned only for intentionally unpinned NEDW binaries."
        )
    dec = gzip.decompress(raw_file) if raw_file[:2] == b"\x1f\x8b" else raw_file
    if len(dec) < 20 or dec[:4] != MAGIC_NEDW:
        raise SystemExit("ERROR: input is not a valid NEDW binary")
    ver, nparams = struct.unpack("<II", dec[4:12])
    depth_f, initial_scale = struct.unpack("<ff", dec[12:20])
    if ver != 1:
        raise SystemExit(f"ERROR: unsupported NEDW version {ver}")
    depth = int(round(depth_f))
    width = 96
    if depth != 1 or nparams != expected_param_count(width, depth, 9):
        raise SystemExit(f"ERROR: unsupported NEDW layout (depth={depth_f}, nparams={nparams})")
    payload = dec[20:]
    if len(payload) != 4 * nparams:
        raise SystemExit(f"ERROR: NEDW payload size {len(payload)} != {4 * nparams}")
    for val in struct.unpack(f"<{nparams}f", payload):
        if not math.isfinite(val):
            raise SystemExit("ERROR: NEDW payload contains non-finite values")
    meta = {
        "width": width,
        "depth": depth,
        "input_dim": 9,
        "initial_scale": float(initial_scale),
        "layer_norm_eps": 1e-5,
        "param_count": nparams,
        "upstream": {
            "repo": PINNED_REPO,
            "commit": "web-demo-nedw" if file_sha == PINNED_NEDW_SHA256 else "unpinned",
            "checkpoint": path.name,
            "checkpoint_sha256": file_sha,
            "license": PINNED_LICENSE,
        },
    }
    return payload, meta


def write_ftxnedo(out_path: Path, payload: bytes, meta: dict, compress: bool) -> str:
    payload_sha = sha256_bytes(payload)
    body = deflate_raw(payload) if compress else payload
    if compress:
        round_trip = inflate_raw(body)
        if round_trip != payload:
            raise SystemExit("ERROR: deflate round-trip verification failed")
    header = {
        "format_version": 1,
        "architecture": "learned_optimizer_v1",
        "width": meta["width"],
        "depth": meta["depth"],
        "input_dim": meta["input_dim"],
        "initial_scale": meta["initial_scale"],
        "layer_norm_eps": meta["layer_norm_eps"],
        "compression": "deflate" if compress else "none",
        "param_count": meta["param_count"],
        "payload_sha256": payload_sha,
        "upstream": meta["upstream"],
    }
    header_bytes = json.dumps(header, sort_keys=True, separators=(",", ":")).encode("utf-8")
    if len(header_bytes) > 65536:
        raise SystemExit("ERROR: header exceeds 64 KiB limit")
    blob = MAGIC_FTXNEDO1 + struct.pack("<Q", len(header_bytes)) + header_bytes + body
    out_path.parent.mkdir(parents=True, exist_ok=True)
    fd, tmp_name = tempfile.mkstemp(dir=out_path.parent, prefix=".tmp_nedo_")
    try:
        with os.fdopen(fd, "wb") as f:
            f.write(blob)
            f.flush()
            os.fsync(f.fileno())
        os.replace(tmp_name, out_path)
    except Exception:
        if os.path.exists(tmp_name):
            os.unlink(tmp_name)
        raise
    return sha256_bytes(blob)


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("input", type=Path, help="Input .pt checkpoint or .nedo (NEDW) file")
    ap.add_argument("output", type=Path, help="Output .ftxnedo file path")
    ap.add_argument("--no-compress", action="store_true", help="Store raw uncompressed f32 payload")
    ap.add_argument("--allow-unpinned", action="store_true", help="Allow unpinned checkpoint SHA-256")
    args = ap.parse_args()

    inp = args.input.resolve()
    raw_head = inp.read_bytes()[:4]
    if raw_head[:2] == b"\x1f\x8b" or raw_head == MAGIC_NEDW:
        payload, meta = load_nedw(inp, args.allow_unpinned)
    else:
        payload, meta = load_pt(inp, args.allow_unpinned)

    out_sha = write_ftxnedo(args.output.resolve(), payload, meta, compress=not args.no_compress)
    print(
        json.dumps(
            {
                "output": str(args.output.resolve()),
                "bytes": args.output.resolve().stat().st_size,
                "file_sha256": out_sha,
                "payload_sha256": sha256_bytes(payload),
                "width": meta["width"],
                "depth": meta["depth"],
                "param_count": meta["param_count"],
                "compression": "none" if args.no_compress else "deflate",
            },
            indent=2,
        )
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
