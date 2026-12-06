#!/usr/bin/env python3
"""Capture PyTorch oracle fixtures from pinned upstream zhojyu/nedo (commit ef77a7c9738d705e).

Generates two reproducible JSON fixtures:
  1. `nedo-synthetic-v1.json`:
     Deterministic small-width LearnedOptimizer(width=8, depth=1) and (width=16, depth=2) weights
     and multi-iteration forward outputs from upstream `nedo/nn/network.py`, plus exact DAT separator
     and plane-truncation vectors from `nedo/collision/separators.py`. Small enough to commit so
     unconditional CI verifies exact parity with zero external weight files.
  2. `nedo-2026-12-05-reference.json`:
     Inputs and exact PyTorch CPU float32 outputs of the pinned `checkpoints/2026-12-05.pt`
     (113,574 params, width=96, depth=1) across 5 cloth optimization scenarios. Verified in
     `ftx-conformance` whenever `FTX_NEDO_WEIGHTS` points to the converted `2026-12-05.ftxnedo`.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import math
import struct
import sys
from pathlib import Path

import torch

PINNED_COMMIT = "ef77a7c9738d705e24c7d5644e4ef968ea6f485a"
PINNED_CHECKPOINT_SHA256 = "2be06733c735120e89ad008b1a79e216290a3026db9b83d5cb6389e06b3c498f"


def build_mesh_edges_and_graph(num_verts: int, undirected_edges: list[tuple[int, int]], MeshGraph):
    # Match nedo/solver/solver.py:43-46 exactly: undirected edges + flipped + self-loops.
    src: list[int] = []
    dst: list[int] = []
    for u, v in undirected_edges:
        src.extend([u, v])
        dst.extend([v, u])
    for v in range(num_verts):
        src.append(v)
        dst.append(v)
    edges = torch.tensor([src, dst], dtype=torch.long)
    return MeshGraph.build(edges, num_verts)


def grid_undirected_edges(nx: int, ny: int) -> tuple[int, list[tuple[int, int]]]:
    edges: set[tuple[int, int]] = set()
    for y in range(ny - 1):
        for x in range(nx - 1):
            a = y * nx + x
            b = a + 1
            c = a + nx
            d = c + 1
            for tri in ((a, b, d), (a, d, c)):
                for i in range(3):
                    u, v = tri[i], tri[(i + 1) % 3]
                    if u > v:
                        u, v = v, u
                    edges.add((u, v))
    return nx * ny, sorted(edges)


def deterministic_synthetic_network(LearnedOptimizer, width: int, depth: int, initial_scale: float, seed: int):
    g = torch.Generator(device="cpu").manual_seed(seed)
    net = LearnedOptimizer(width=width, depth=depth, initial_scale=initial_scale).eval()
    with torch.no_grad():
        for name, param in net.named_parameters():
            if name.endswith(".weight") and "norm" in name:
                param.copy_(1.0 + 0.1 * torch.randn(param.shape, generator=g, dtype=torch.float32))
            elif name.endswith(".bias") and "norm" in name:
                param.copy_(0.05 * torch.randn(param.shape, generator=g, dtype=torch.float32))
            elif name.endswith(".weight"):
                scale = 0.25 / math.sqrt(param.shape[-1])
                param.copy_(scale * torch.randn(param.shape, generator=g, dtype=torch.float32))
            else:
                param.copy_(0.1 * torch.randn(param.shape, generator=g, dtype=torch.float32))
    return net


def flatten_state_dict(net) -> tuple[list[float], str]:
    flat: list[float] = []
    chunks: list[bytes] = []
    for _, v in net.state_dict().items():
        vals = v.detach().cpu().float().contiguous().view(-1).tolist()
        flat.extend(vals)
        chunks.append(struct.pack(f"<{len(vals)}f", *vals))
    return flat, hashlib.sha256(b"".join(chunks)).hexdigest()


@torch.no_grad()
def run_sequence(net, History, MeshGraph, *, name: str, num_verts: int, undirected_edges: list[tuple[int, int]],
                 pinned: list[bool], gradients: list[list[list[float]]],
                 truncation_factors: list[list[float]] | None = None):
    graph = build_mesh_edges_and_graph(num_verts, undirected_edges, MeshGraph)
    pinned_t = torch.tensor(pinned, dtype=torch.bool)
    pos_dummy = torch.zeros((1, num_verts, 3), dtype=torch.float32)
    history = net.initial_history(pos_dummy)
    steps = []
    for step_idx, grad_list in enumerate(gradients):
        grad_t = torch.tensor([grad_list], dtype=torch.float32)
        update, next_hist = net(gradient=grad_t, history=history, pinned=pinned_t, graph=graph)
        upd_list = update[0].tolist()
        if truncation_factors is not None:
            factors = truncation_factors[step_idx]
            applied = torch.tensor(
                [[[upd_list[i][a] * factors[i] for a in range(3)] for i in range(num_verts)]],
                dtype=torch.float32,
            )
            applied = applied.masked_fill(pinned_t[None, :, None], 0.0)
            history = History(next_hist.last_gradient, applied, next_hist.log_scale)
            applied_list = applied[0].tolist()
        else:
            history = next_hist
            applied_list = upd_list
        steps.append({
            "gradient": grad_list,
            "truncation_factors": truncation_factors[step_idx] if truncation_factors is not None else None,
            "expected_update": upd_list,
            "expected_applied_update": applied_list,
            "expected_log_scale": next_hist.log_scale[0, 0].tolist(),
        })
    return {
        "name": name,
        "num_verts": num_verts,
        "edges": [list(e) for e in undirected_edges],
        "pinned": pinned,
        "steps": steps,
    }


# Pure-Python faithful mirror of zhojyu/nedo/nedo/collision/separators.py (f64 exact arithmetic)
# so DAT separator oracle vectors do not require CUDA/Warp on CPU-only capture hosts.
def _vsub(a, b):
    return (a[0] - b[0], a[1] - b[1], a[2] - b[2])


def _vadd(a, b):
    return (a[0] + b[0], a[1] + b[1], a[2] + b[2])


def _vscale(a, s):
    return (a[0] * s, a[1] * s, a[2] * s)


def _vdot(a, b):
    return a[0] * b[0] + a[1] * b[1] + a[2] * b[2]


def _vcross(a, b):
    return (a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0])


def _vlen2(a):
    return _vdot(a, a)


def _vlen(a):
    return math.sqrt(_vlen2(a))


def _clamp(x, lo, hi):
    return max(lo, min(hi, x))


def _sep_eps(scale: float) -> float:
    return max(1e-6, 4.0 * 1.1920929e-7 * scale)


def _tri_closest(a, b, c, p):
    ab = _vsub(b, a)
    ac = _vsub(c, a)
    n = _vcross(ab, ac)
    a2 = _vlen2(n)
    if a2 > 0.0:
        v = _vdot(_vcross(_vsub(p, a), ac), n) / a2
        w = _vdot(_vcross(ab, _vsub(p, a)), n) / a2
        u = 1.0 - v - w
        if min(u, v, w) >= 0.0:
            return _vadd(_vadd(a, _vscale(ab, v)), _vscale(ac, w))
    verts = (a, b, c)
    best_p = a
    best_d2 = _vlen2(_vsub(p, a))
    for i in range(3):
        j = (i + 1) % 3
        e = _vsub(verts[j], verts[i])
        l2 = _vlen2(e)
        if l2 > 0.0:
            t = _clamp(_vdot(_vsub(p, verts[i]), e) / l2, 0.0, 1.0)
            q = _vadd(verts[i], _vscale(e, t))
            d2 = _vlen2(_vsub(p, q))
            if d2 < best_d2:
                best_d2 = d2
                best_p = q
    return best_p


def _seg_closest(p, a, b):
    d = _vsub(b, a)
    d2 = _vlen2(d)
    if d2 <= 1e-18:
        return a
    if _vlen2(_vsub(p, a)) <= _vlen2(_vsub(p, b)):
        t = _clamp(_vdot(_vsub(p, a), d) / d2, 0.0, 1.0)
        return _vadd(a, _vscale(d, t))
    t = _clamp(_vdot(_vsub(p, b), _vscale(d, -1.0)) / d2, 0.0, 1.0)
    return _vsub(b, _vscale(d, t))


def _ee_closest_st(a0, a1, b0, b1):
    da = _vsub(a1, a0)
    db = _vsub(b1, b0)
    r = _vsub(a0, b0)
    a = _vdot(da, da)
    e = _vdot(db, db)
    f = _vdot(db, r)
    eps = 1e-18
    if a <= eps and e <= eps:
        return 0.0, 0.0
    if a <= eps:
        return 0.0, _clamp(f / e, 0.0, 1.0)
    c = _vdot(da, r)
    if e <= eps:
        return _clamp(-c / a, 0.0, 1.0), 0.0
    b = _vdot(da, db)
    denom = a * e - b * b
    s = _clamp((b * f - c * e) / denom, 0.0, 1.0) if denom > 0.0 else 0.0
    t = (b * s + f) / e
    if t < 0.0:
        t = 0.0
        s = _clamp(-c / a, 0.0, 1.0)
    elif t > 1.0:
        t = 1.0
        s = _clamp((b - c) / a, 0.0, 1.0)
    return s, t


def _certify_sep(raw_n, pos_verts, neg_verts):
    l = _vlen(raw_n)
    if l <= 1e-9:
        return False, (0.0, 0.0, 0.0), neg_verts[0], 0.0
    n = _vscale(raw_n, 1.0 / l)
    origin = neg_verts[0]
    pos_min = min(_vdot(n, _vsub(v, origin)) for v in pos_verts)
    neg_max = 0.0
    neg_sup = neg_verts[0]
    for v in neg_verts[1:]:
        proj = _vdot(n, _vsub(v, origin))
        if proj > neg_max:
            neg_max = proj
            neg_sup = v
    gap = pos_min - neg_max
    return gap > 0.0, n, neg_sup, gap


def _certify_unoriented(axis, pos_verts, neg_verts):
    ok, n, sup, gap = _certify_sep(axis, pos_verts, neg_verts)
    if ok:
        return ok, n, sup, gap
    return _certify_sep(_vscale(axis, -1.0), pos_verts, neg_verts)


def _feature_cross(u, v):
    u2, v2 = _vlen2(u), _vlen2(v)
    if u2 <= 1e-18 or v2 <= 1e-18:
        return (0.0, 0.0, 0.0)
    c = _vcross(u, v)
    c2 = _vlen2(c)
    if c2 <= 1e-8 * u2 * v2:
        return (0.0, 0.0, 0.0)
    return _vscale(c, 1.0 / math.sqrt(c2))


def ref_vt_division(v, dv, t0, dt0, t1, dt1, t2, dt2, gamma=0.85, thickness=0.0):
    coord_scale = max(1.0, max(abs(c) for p in (v, t0, t1, t2) for c in p))
    eps = _sep_eps(coord_scale) + 0.5 * thickness
    closest = _tri_closest(t0, t1, t2, v)
    ok, bn, bsup, bgap = _certify_unoriented(_vsub(v, closest), [v], [t0, t1, t2])
    if not (ok and bgap >= 2.0 * eps):
        if not ok:
            bn, bsup, bgap = (0.0, 0.0, 0.0), t0, 0.0
        fn = _feature_cross(_vsub(t1, t0), _vsub(t2, t0))
        for axis in (fn, _vcross(fn, _vsub(t1, t0)), _vcross(fn, _vsub(t2, t0)), _vcross(fn, _vsub(t2, t1))):
            ok2, n2, s2, g2 = _certify_unoriented(axis, [v], [t0, t1, t2])
            if ok2 and g2 > bgap:
                bn, bsup, bgap = n2, s2, g2
    if bgap <= 0.0:
        return {"valid": False}
    pos_app = max(-_vdot(bn, dv), 0.0)
    neg_app = max(_vdot(bn, dt0), _vdot(bn, dt1), _vdot(bn, dt2), 0.0)
    ratio = 0.5
    if bgap >= 2.0 * eps:
        tot = pos_app + neg_app
        if tot > 0.0:
            ratio = neg_app / tot
        lo = max(0.05, eps / bgap)
        ratio = _clamp(ratio, lo, 1.0 - lo)
    plane = _vadd(bsup, _vscale(bn, ratio * bgap))

    def clip_t(pt, dpt, nrm):
        s0 = _vdot(nrm, _vsub(pt, plane)) - eps
        s1 = s0 + _vdot(nrm, dpt)
        if s0 < 0.0:
            return 1.0 if s1 >= s0 else 0.0
        if s1 >= 0.0:
            return 1.0
        return _clamp(s0 / (s0 - s1) * gamma, 0.0, 1.0)

    neg_n = _vscale(bn, -1.0)
    return {
        "valid": True,
        "normal": list(bn),
        "plane": list(plane),
        "gap": bgap,
        "margin": eps,
        "fractions": [clip_t(v, dv, bn), clip_t(t0, dt0, neg_n), clip_t(t1, dt1, neg_n), clip_t(t2, dt2, neg_n)],
    }


def ref_ee_division(a0, da0, a1, da1, b0, db0, b1, db1, gamma=0.85, thickness=0.0):
    coord_scale = max(1.0, max(abs(c) for p in (a0, a1, b0, b1) for c in p))
    eps = _sep_eps(coord_scale) + 0.5 * thickness
    s, t = _ee_closest_st(a0, a1, b0, b1)
    da = _vsub(a1, a0)
    db = _vsub(b1, b0)
    axis0 = _vsub(_vadd(a0, _vscale(da, s)), _vadd(b0, _vscale(db, t)))
    ok, bn, bsup, bgap = _certify_unoriented(axis0, [a0, a1], [b0, b1])
    if not (ok and bgap >= 2.0 * eps):
        if not ok:
            bn, bsup, bgap = (0.0, 0.0, 0.0), b0, 0.0
        da2, db2 = _vlen2(da), _vlen2(db)
        axes = [
            _feature_cross(db, da),
            _vsub(a0, _seg_closest(a0, b0, b1)),
            _vsub(a1, _seg_closest(a1, b0, b1)),
            _vsub(_seg_closest(b0, a0, a1), b0),
            _vsub(_seg_closest(b1, a0, a1), b1),
            _vsub(axis0, _vscale(da, _vdot(axis0, da) / da2)) if da2 > 1e-18 else (0.0, 0.0, 0.0),
            _vsub(axis0, _vscale(db, _vdot(axis0, db) / db2)) if db2 > 1e-18 else (0.0, 0.0, 0.0),
        ]
        for axis in axes:
            ok2, n2, s2, g2 = _certify_unoriented(axis, [a0, a1], [b0, b1])
            if ok2 and g2 > bgap:
                bn, bsup, bgap = n2, s2, g2
    if bgap <= 0.0:
        return {"valid": False}
    pos_app = max(-_vdot(bn, da0), -_vdot(bn, da1), 0.0)
    neg_app = max(_vdot(bn, db0), _vdot(bn, db1), 0.0)
    ratio = 0.5
    if bgap >= 2.0 * eps:
        tot = pos_app + neg_app
        if tot > 0.0:
            ratio = neg_app / tot
        lo = max(0.05, eps / bgap)
        ratio = _clamp(ratio, lo, 1.0 - lo)
    plane = _vadd(bsup, _vscale(bn, ratio * bgap))

    def clip_t(pt, dpt, nrm):
        s0 = _vdot(nrm, _vsub(pt, plane)) - eps
        s1 = s0 + _vdot(nrm, dpt)
        if s0 < 0.0:
            return 1.0 if s1 >= s0 else 0.0
        if s1 >= 0.0:
            return 1.0
        return _clamp(s0 / (s0 - s1) * gamma, 0.0, 1.0)

    neg_n = _vscale(bn, -1.0)
    return {
        "valid": True,
        "normal": list(bn),
        "plane": list(plane),
        "gap": bgap,
        "margin": eps,
        "fractions": [clip_t(a0, da0, bn), clip_t(a1, da1, bn), clip_t(b0, db0, neg_n), clip_t(b1, db1, neg_n)],
    }


def main() -> int:
    ap = argparse.ArgumentParser(description=__doc__)
    ap.add_argument("--upstream", type=Path, required=True, help="Path to pinned zhojyu/nedo checkout")
    ap.add_argument("--checkpoint", type=Path, required=True, help="Path to checkpoints/2026-12-05.pt")
    ap.add_argument("--out-dir", type=Path, required=True, help="Output directory for JSON fixtures")
    args = ap.parse_args()

    sys.path.insert(0, str(args.upstream.resolve()))
    from nedo.nn.network import LearnedOptimizer, MeshGraph
    from nedo.state import History

    ckpt_path = args.checkpoint.resolve()
    ckpt_sha = hashlib.sha256(ckpt_path.read_bytes()).hexdigest()
    if ckpt_sha != PINNED_CHECKPOINT_SHA256:
        raise SystemExit(f"ERROR: checkpoint SHA-256 mismatch: {ckpt_sha} != {PINNED_CHECKPOINT_SHA256}")

    args.out_dir.mkdir(parents=True, exist_ok=True)

    # 1. Committed synthetic-weight fixture (width=8/d=1, width=16/d=2, edge cases, DAT vectors)
    net_small = deterministic_synthetic_network(LearnedOptimizer, width=8, depth=1, initial_scale=1e-4, seed=20261205)
    small_weights, small_sha = flatten_state_dict(net_small)

    net_deep = deterministic_synthetic_network(LearnedOptimizer, width=16, depth=2, initial_scale=2.5e-4, seed=20261206)
    deep_weights, deep_sha = flatten_state_dict(net_deep)

    n4, e4 = grid_undirected_edges(2, 2)
    n9, e9 = grid_undirected_edges(3, 3)

    g_rng = torch.Generator(device="cpu").manual_seed(42)
    strip_grads = [(0.5 * torch.randn((n9, 3), generator=g_rng)).tolist() for _ in range(3)]
    strip_trunc = [[1.0, 1.0, 1.0, 0.5, 0.25, 0.8, 1.0, 0.6, 1.0],
                   [1.0, 1.0, 1.0, 1.0, 0.9, 1.0, 0.4, 1.0, 1.0],
                   [1.0] * n9]

    synthetic_cases = [
        run_sequence(
            net_small, History, MeshGraph,
            name="quad_2x2_mixed_pin_3step",
            num_verts=n4,
            undirected_edges=e4,
            pinned=[True, False, False, False],
            gradients=[
                [[1.5, -2.0, 0.3], [0.1, -9.81, 0.2], [-0.4, -8.5, -0.1], [0.2, -9.1, 0.05]],
                [[2.0, 1.0, -0.5], [-0.2, -3.2, 0.1], [0.3, -2.8, -0.4], [-0.1, -3.0, 0.2]],
                [[0.0, 0.0, 0.0], [0.01, -0.15, 0.02], [-0.02, -0.12, 0.01], [0.005, -0.11, -0.01]],
            ],
            truncation_factors=[[1.0, 0.7, 1.0, 0.4], [1.0, 1.0, 0.5, 1.0], [1.0, 1.0, 1.0, 1.0]],
        ),
        run_sequence(
            net_small, History, MeshGraph,
            name="zero_gradient_edge_case",
            num_verts=n4,
            undirected_edges=e4,
            pinned=[False, False, False, False],
            gradients=[[[0.0, 0.0, 0.0]] * n4],
        ),
        run_sequence(
            net_small, History, MeshGraph,
            name="all_pinned_edge_case",
            num_verts=n4,
            undirected_edges=e4,
            pinned=[True] * n4,
            gradients=[[[12.0, -5.0, 3.0]] * n4],
        ),
        run_sequence(
            net_small, History, MeshGraph,
            name="huge_gradient_overflow_safe_rms",
            num_verts=n4,
            undirected_edges=e4,
            pinned=[True, False, False, False],
            gradients=[[[1e25, -1e25, 1e25], [2e25, -3e25, 1e25], [-1e25, 4e25, -2e25], [0.5e25, -1.5e25, 0.25e25]]],
        ),
    ]

    deep_cases = [
        run_sequence(
            net_deep, History, MeshGraph,
            name="strip_3x3_depth2_truncated_history",
            num_verts=n9,
            undirected_edges=e9,
            pinned=[True, True, True, False, False, False, False, False, False],
            gradients=strip_grads,
            truncation_factors=strip_trunc,
        ),
    ]

    dat_vt_cases = [
        {
            "name": "vt_approaching_static_triangle",
            "v": [0.25, 0.25, 0.01], "dv": [0.0, 0.0, -0.05],
            "t0": [0.0, 0.0, 0.0], "dt0": [0.0, 0.0, 0.0],
            "t1": [1.0, 0.0, 0.0], "dt1": [0.0, 0.0, 0.0],
            "t2": [0.0, 1.0, 0.0], "dt2": [0.0, 0.0, 0.0],
            "gamma": 0.85, "thickness": 0.0,
            "expected": ref_vt_division(
                (0.25, 0.25, 0.01), (0.0, 0.0, -0.05),
                (0.0, 0.0, 0.0), (0.0, 0.0, 0.0),
                (1.0, 0.0, 0.0), (0.0, 0.0, 0.0),
                (0.0, 1.0, 0.0), (0.0, 0.0, 0.0),
                gamma=0.85, thickness=0.0,
            ),
        },
        {
            "name": "vt_moving_both_with_thickness",
            "v": [0.3, 0.2, 0.02], "dv": [0.0, 0.0, -0.03],
            "t0": [0.0, 0.0, 0.0], "dt0": [0.0, 0.0, 0.015],
            "t1": [1.0, 0.0, 0.0], "dt1": [0.0, 0.0, 0.015],
            "t2": [0.0, 1.0, 0.0], "dt2": [0.0, 0.0, 0.015],
            "gamma": 0.85, "thickness": 0.002,
            "expected": ref_vt_division(
                (0.3, 0.2, 0.02), (0.0, 0.0, -0.03),
                (0.0, 0.0, 0.0), (0.0, 0.0, 0.015),
                (1.0, 0.0, 0.0), (0.0, 0.0, 0.015),
                (0.0, 1.0, 0.0), (0.0, 0.0, 0.015),
                gamma=0.85, thickness=0.002,
            ),
        },
        {
            "name": "vt_separating_no_clip",
            "v": [0.25, 0.25, 0.01], "dv": [0.0, 0.0, 0.05],
            "t0": [0.0, 0.0, 0.0], "dt0": [0.0, 0.0, 0.0],
            "t1": [1.0, 0.0, 0.0], "dt1": [0.0, 0.0, 0.0],
            "t2": [0.0, 1.0, 0.0], "dt2": [0.0, 0.0, 0.0],
            "gamma": 0.85, "thickness": 0.001,
            "expected": ref_vt_division(
                (0.25, 0.25, 0.01), (0.0, 0.0, 0.05),
                (0.0, 0.0, 0.0), (0.0, 0.0, 0.0),
                (1.0, 0.0, 0.0), (0.0, 0.0, 0.0),
                (0.0, 1.0, 0.0), (0.0, 0.0, 0.0),
                gamma=0.85, thickness=0.001,
            ),
        },
    ]

    dat_ee_cases = [
        {
            "name": "ee_skew_crossing_approach",
            "a0": [-0.5, 0.0, 0.015], "da0": [0.0, 0.0, -0.04],
            "a1": [0.5, 0.0, 0.015], "da1": [0.0, 0.0, -0.04],
            "b0": [0.0, -0.5, 0.0], "db0": [0.0, 0.0, 0.01],
            "b1": [0.0, 0.5, 0.0], "db1": [0.0, 0.0, 0.01],
            "gamma": 0.85, "thickness": 0.001,
            "expected": ref_ee_division(
                (-0.5, 0.0, 0.015), (0.0, 0.0, -0.04),
                (0.5, 0.0, 0.015), (0.0, 0.0, -0.04),
                (0.0, -0.5, 0.0), (0.0, 0.0, 0.01),
                (0.0, 0.5, 0.0), (0.0, 0.0, 0.01),
                gamma=0.85, thickness=0.001,
            ),
        },
    ]

    synthetic_doc = {
        "schema": "ftx-nedo-oracle/1",
        "upstream_commit": PINNED_COMMIT,
        "models": [
            {
                "id": "synthetic_w8_d1",
                "width": 8,
                "depth": 1,
                "initial_scale": 1e-4,
                "layer_norm_eps": 1e-5,
                "weights_sha256": small_sha,
                "weights_f32": small_weights,
                "cases": synthetic_cases,
            },
            {
                "id": "synthetic_w16_d2",
                "width": 16,
                "depth": 2,
                "initial_scale": 2.5e-4,
                "layer_norm_eps": 1e-5,
                "weights_sha256": deep_sha,
                "weights_f32": deep_weights,
                "cases": deep_cases,
            },
        ],
        "dat_vt_cases": dat_vt_cases,
        "dat_ee_cases": dat_ee_cases,
    }
    synth_path = args.out_dir / "nedo-synthetic-v1.json"
    synth_path.write_text(json.dumps(synthetic_doc, indent=2) + "\n")

    # 2. Pinned pretrained 2026-12-05.pt reference fixture (no weights embedded; verified via FTX_NEDO_WEIGHTS)
    ckpt = torch.load(ckpt_path, map_location="cpu", weights_only=True)
    net_cfg = ckpt["config"]["network"]
    net_real = LearnedOptimizer(**net_cfg).eval()
    net_real.load_state_dict(ckpt["network"])
    _, real_payload_sha = flatten_state_dict(net_real)

    n16, e16 = grid_undirected_edges(4, 4)
    rng2 = torch.Generator(device="cpu").manual_seed(98765)
    real_cases = [
        run_sequence(
            net_real, History, MeshGraph,
            name="cloth_4x4_gravity_3step",
            num_verts=n16,
            undirected_edges=e16,
            pinned=[i < 4 for i in range(n16)],
            gradients=[
                [[0.0, 0.002 * 9.81, 0.0] if i >= 4 else [0.1, -0.2, 0.3] for i in range(n16)],
                (0.05 * torch.randn((n16, 3), generator=rng2)).tolist(),
                (0.01 * torch.randn((n16, 3), generator=rng2)).tolist(),
            ],
            truncation_factors=[
                [1.0] * n16,
                [1.0 if i % 3 != 0 else 0.35 for i in range(n16)],
                [1.0] * n16,
            ],
        ),
        run_sequence(
            net_real, History, MeshGraph,
            name="cloth_3x3_contact_spike_2step",
            num_verts=n9,
            undirected_edges=e9,
            pinned=[True, False, True, False, False, False, False, False, False],
            gradients=[
                [[0.0, 0.0, 0.0], [0.2, 1.5, -0.3], [0.0, 0.0, 0.0],
                 [-0.4, 2.0, 0.1], [0.0, -50.0, 12.0], [0.4, 2.0, -0.1],
                 [-0.2, 1.8, 0.2], [0.1, 1.9, -0.2], [0.2, 1.7, 0.1]],
                [[0.0, 0.0, 0.0], [0.05, 0.4, -0.1], [0.0, 0.0, 0.0],
                 [-0.1, 0.5, 0.05], [0.02, -4.5, 1.2], [0.1, 0.5, -0.05],
                 [-0.05, 0.45, 0.05], [0.02, 0.48, -0.04], [0.05, 0.42, 0.03]],
            ],
        ),
        run_sequence(
            net_real, History, MeshGraph,
            name="cloth_2x2_zero_grad",
            num_verts=n4,
            undirected_edges=e4,
            pinned=[False] * n4,
            gradients=[[[0.0, 0.0, 0.0]] * n4],
        ),
    ]

    ref_doc = {
        "schema": "ftx-nedo-reference/1",
        "upstream_commit": PINNED_COMMIT,
        "checkpoint": "checkpoints/2026-12-05.pt",
        "checkpoint_sha256": PINNED_CHECKPOINT_SHA256,
        "payload_sha256": real_payload_sha,
        "width": int(net_cfg["width"]),
        "depth": int(net_cfg["depth"]),
        "initial_scale": float(net_cfg["initial_scale"]),
        "layer_norm_eps": 1e-5,
        "cases": real_cases,
    }
    ref_path = args.out_dir / "nedo-2026-12-05-reference.json"
    ref_path.write_text(json.dumps(ref_doc, indent=2) + "\n")

    print(f"Wrote {synth_path} ({synth_path.stat().st_size} bytes, sha256={hashlib.sha256(synth_path.read_bytes()).hexdigest()})")
    print(f"Wrote {ref_path} ({ref_path.stat().st_size} bytes, sha256={hashlib.sha256(ref_path.read_bytes()).hexdigest()})")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
