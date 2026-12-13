"""Read a packed outfit drape (scripts/prepare-hussar-drape.py): the body and the settled cloth, in the solver frame
(metres, z up, the wearer facing -y, +x the wearer's left)."""
import gzip
import json
from pathlib import Path

import numpy as np


class Drape:
    """`body` (B, 3) and `body_faces` (F, 3) of the whole body, head included; `cloth` (N, 3) the settled frame,
    `flat` (N, 2) the cut pieces in metres, `faces` (T, 3) the cloth triangles and `panels` {instance: (lo, hi)}."""

    def __init__(self, base):
        base = Path(base)
        try:
            meta = json.loads(base.with_suffix(".json").read_text(encoding="utf-8"))
            data = gzip.decompress(base.with_suffix(".gz").read_bytes())
        except (OSError, json.JSONDecodeError) as e:
            raise SystemExit(f"cannot read the packed drape {base}: {e}") from e
        head = np.frombuffer(data, dtype="<u4", count=4)
        body_count, index_count, n, frames = (int(v) for v in head)
        if n != meta["vertices"] or frames != len(meta["frames"]):
            raise SystemExit(f"{base}: mismatched packaged drape")
        at = 16
        self.body = np.frombuffer(data, "<f4", body_count * 3, at).reshape(-1, 3).astype(np.float64)
        at += body_count * 12
        self.body_faces = np.frombuffer(data, "<u4", index_count, at).reshape(-1, 3).astype(np.int64)
        at += index_count * 4
        self.flat = np.frombuffer(data, "<f4", n * 2, at).reshape(-1, 2).astype(np.float64)
        at += n * 8
        last = at + (frames - 1) * n * 12
        self.cloth = np.frombuffer(data, "<f4", n * 3, last).reshape(-1, 3).astype(np.float64)
        self.faces = np.asarray(meta["triangles"], dtype=np.int64).reshape(-1, 3)
        self.panels = {k: tuple(v) for k, v in meta["panels"].items()}
        self.patches = meta.get("patches", [])
        self.buttons = meta.get("buttons", [])
        self.floor = float(self.body[:, 2].min())
        self.top = float(self.body[:, 2].max())

    def vertex_normals(self):
        """Area-weighted normals of the settled cloth, per vertex (cached)."""
        if getattr(self, "_normals", None) is None:
            tri = self.cloth[self.faces]
            n = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
            out = np.zeros_like(self.cloth)
            for k in range(3):
                np.add.at(out, self.faces[:, k], n)
            self._normals = out / np.maximum(np.linalg.norm(out, axis=1, keepdims=True), 1e-12)
        return self._normals

    def piece(self, name):
        """The vertex indices of every instance whose name ends with `name` (`dolman::front.R`, `front.R`)."""
        out = [np.arange(lo, hi) for k, (lo, hi) in self.panels.items() if k == name or k.endswith("::" + name)]
        return np.concatenate(out) if out else np.zeros(0, dtype=np.int64)
