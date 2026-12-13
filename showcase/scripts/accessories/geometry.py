"""Mesh building for the modelled accessories, in the solver frame (metres, z up, the wearer facing -y).

Angles go round the vertical axis from the front (-y, 0) toward the wearer's left (+x, pi/2):
direction(t) = (sin t, -cos t, 0).
"""
import math

import numpy as np

TAU = 2.0 * math.pi


def direction(t):
    t = np.asarray(t, dtype=np.float64)
    return np.stack([np.sin(t), -np.cos(t), np.zeros_like(t)], axis=-1)


def angles(n):
    return np.arange(n) * TAU / n


def profile(points, centre, z, half_band, n=96, smooth=2):
    """The outermost radius of `points` round `centre` (x, y) within `half_band` of height `z`, per angle (n bins).
    Empty bins take their neighbours' values; `smooth` passes of a [1, 2, 1] filter on the circle."""
    sel = points[np.abs(points[:, 2] - z) <= half_band]
    radii = np.full(n, np.nan)
    if len(sel):
        dx, dy = sel[:, 0] - centre[0], sel[:, 1] - centre[1]
        t = np.mod(np.arctan2(dx, -dy), TAU)
        r = np.hypot(dx, dy)
        k = np.minimum((t / TAU * n).astype(int), n - 1)
        for i in range(n):
            m = r[k == i]
            if len(m):
                radii[i] = m.max()
    good = ~np.isnan(radii)
    if not good.any():
        raise ValueError(f"no surface within {half_band} m of z = {z:.3f}")
    idx = np.arange(n)
    radii = np.interp(idx, idx[good], radii[good], period=n)
    for _ in range(smooth):
        radii = 0.25 * np.roll(radii, 1) + 0.5 * radii + 0.25 * np.roll(radii, -1)
    return radii


def ring(centre, radii, z):
    """Points round `centre` at height `z` with one radius per angle."""
    n = len(radii)
    d = direction(angles(n))
    out = np.empty((n, 3))
    out[:, 0] = centre[0] + d[:, 0] * radii
    out[:, 1] = centre[1] + d[:, 1] * radii
    out[:, 2] = z
    return out


class Mesh:
    """Parts by id, each with a material kind, a colour and triangles. Orientation: counter-clockwise seen from
    outside; the stage draws both faces of thin parts."""

    def __init__(self):
        self.parts = {}

    def add(self, pid, material, colour, vertices, faces, **extra):
        vertices = np.asarray(vertices, dtype=np.float64).reshape(-1, 3)
        faces = np.asarray(faces).reshape(-1, 3)
        if not np.isfinite(vertices).all():
            raise ValueError(f"{pid}: non-finite vertex")
        # Check before applying the part offset. A negative local index
        # would silently attach a new strip to the previous strip's end.
        if faces.size and (not np.issubdtype(faces.dtype, np.integer)
                           or faces.min() < 0 or faces.max() >= len(vertices)):
            raise ValueError(f"{pid}: invalid local face index")
        faces = faces.astype(np.int64, copy=False)
        part = self.parts.setdefault(pid, {"material": material, "colour": colour, "v": [], "f": [], "n": 0, **extra})
        if part["material"] != material or part["colour"] != colour:
            raise ValueError(f"{pid}: one material and colour per part")
        part["v"].append(vertices)
        part["f"].append(faces + part["n"])
        part["n"] += len(vertices)

    def document(self):
        parts = []
        for pid, p in self.parts.items():
            v = np.concatenate(p["v"]) if p["v"] else np.zeros((0, 3))
            f = np.concatenate(p["f"]) if p["f"] else np.zeros((0, 3), dtype=np.int64)
            positions = [round(float(x), 4) for x in v.ravel()]
            # At a dart tip or a strip clipped against a seam, rounding can
            # merge corners. Test exact area on the stored 0.1 mm grid, so
            # even the smallest representable nonzero face keeps its winding.
            grid = np.rint(np.asarray(positions)*10000).astype(np.int64).reshape(-1, 3)
            a, b, c = grid[f].transpose(1, 0, 2)
            f = f[np.cross(b-a, c-a).any(axis=1)]
            if p["n"] and not len(f):
                raise ValueError(f"{pid}: no surface remains after rounding")
            extra = {k: val for k, val in p.items() if k not in ("material", "colour", "v", "f", "n")}
            parts.append({"id": pid, "material": p["material"], "colour": p["colour"], **extra,
                          "positions": positions,
                          "indices": [int(i) for i in f.ravel()]})
        return parts


def loft(rings, closed=True, cap_start=False, cap_end=False):
    """Triangles joining consecutive rings of equal length (each (n, 3)); optional fan caps at either end."""
    rings = [np.asarray(r, dtype=np.float64) for r in rings]
    n = len(rings[0])
    verts = list(rings)
    faces = []
    span = n if closed else n - 1
    for j in range(len(rings) - 1):
        a, b = j * n, (j + 1) * n
        for i in range(span):
            i2 = (i + 1) % n
            faces.append((a + i, a + i2, b + i2))
            faces.append((a + i, b + i2, b + i))
    count = len(rings) * n
    if cap_start:
        verts.append(rings[0].mean(0, keepdims=True))
        c = count
        count += 1
        faces += [(c, (i + 1) % n, i) for i in range(span)]
    if cap_end:
        verts.append(rings[-1].mean(0, keepdims=True))
        c = count
        last = (len(rings) - 1) * n
        faces += [(c, last + i, last + (i + 1) % n) for i in range(span)]
    return np.concatenate(verts), np.asarray(faces)


def frame_along(path):
    """Unit tangents and two normals along a polyline (rotation-minimising)."""
    path = np.asarray(path, dtype=np.float64)
    tan = np.gradient(path, axis=0)
    tan /= np.linalg.norm(tan, axis=1, keepdims=True)
    ref = np.array([0.0, 0.0, 1.0]) if abs(tan[0, 2]) < 0.9 else np.array([1.0, 0.0, 0.0])
    n1 = np.cross(tan[0], ref)
    n1 /= np.linalg.norm(n1)
    normals = [n1]
    for i in range(1, len(path)):
        n = normals[-1] - np.dot(normals[-1], tan[i]) * tan[i]
        norm = np.linalg.norm(n)
        normals.append(n / norm if norm > 1e-12 else normals[-1])
    normals = np.asarray(normals)
    return tan, normals, np.cross(tan, normals)


def tube(path, radius, sides=8, cap=True):
    """A tube of `radius` (a number or one per path point) along a polyline."""
    path = np.asarray(path, dtype=np.float64)
    radius = np.broadcast_to(np.asarray(radius, dtype=np.float64), (len(path),))
    _, n1, n2 = frame_along(path)
    t = angles(sides)
    rings = [p + r * (np.cos(t)[:, None] * a + np.sin(t)[:, None] * b) for p, r, a, b in zip(path, radius, n1, n2)]
    return loft(rings, closed=True, cap_start=cap, cap_end=cap)


def band(lower, upper, thickness):
    """A closed band between two rings (n, 3) of points on a surface, given a thickness outward (radially from the
    rings' own centre): its outside, inside, top and bottom edges."""
    lower, upper = np.asarray(lower), np.asarray(upper)
    c = np.concatenate([lower, upper]).mean(0)

    def out(r, d):
        v = r - c
        v[:, 2] = 0.0
        v /= np.maximum(np.linalg.norm(v, axis=1, keepdims=True), 1e-9)
        return r + v * d

    rings = [out(lower, 0.0), out(lower, thickness), out(upper, thickness), out(upper, 0.0), out(lower, 0.0)]
    return loft(rings, closed=True)


def transform(verts, origin, x_axis, y_axis, z_axis):
    """Local (x, y, z) to the frame at `origin` with the given axes."""
    verts = np.asarray(verts, dtype=np.float64)
    m = np.stack([x_axis, y_axis, z_axis], axis=0)
    return origin + verts @ m


def box(size):
    """A centred box (sx, sy, sz)."""
    sx, sy, sz = (s / 2.0 for s in size)
    v = np.array([[x, y, z] for z in (-sz, sz) for y in (-sy, sy) for x in (-sx, sx)])
    f = [(0, 2, 3), (0, 3, 1), (4, 5, 7), (4, 7, 6), (0, 1, 5), (0, 5, 4),
         (2, 6, 7), (2, 7, 3), (0, 4, 6), (0, 6, 2), (1, 3, 7), (1, 7, 5)]
    return v, np.asarray(f)


def cylinder(radius, height, sides=24, radius_top=None):
    """A capped (truncated) cylinder on the local z axis from 0 to `height`."""
    t = angles(sides)
    rt = radius if radius_top is None else radius_top
    lo = np.stack([radius * np.cos(t), radius * np.sin(t), np.zeros(sides)], 1)
    hi = np.stack([rt * np.cos(t), rt * np.sin(t), np.full(sides, height)], 1)
    return loft([lo, hi], closed=True, cap_start=True, cap_end=True)


def sphere(radius, rings=8, sides=12, squash=1.0):
    """A sphere (an ellipsoid with `squash` on z) as a loft of rings with fan caps."""
    out = []
    for k in range(1, rings):
        a = math.pi * k / rings
        t = angles(sides)
        out.append(np.stack([radius * math.sin(a) * np.cos(t), radius * math.sin(a) * np.sin(t),
                             np.full(sides, -radius * squash * math.cos(a))], 1))
    v, f = loft(out, closed=True)
    bottom, top = len(v), len(v) + 1
    v = np.concatenate([v, [[0, 0, -radius * squash], [0, 0, radius * squash]]])
    last = (rings - 2) * sides
    f = np.concatenate([f, [(bottom, (i + 1) % sides, i) for i in range(sides)],
                        [(top, last + i, last + (i + 1) % sides) for i in range(sides)]])
    return v, f


def surface_frame(points, centre, z, theta):
    """A point on the outermost surface of `points` at angle `theta` and height `z`, its outward normal (horizontal)
    and the up and sideways axes there."""
    r = profile(points, centre, z, 0.012, n=96)
    k = int(round(np.mod(theta, TAU) / TAU * 96)) % 96
    d = direction(theta)
    p = np.array([centre[0] + d[0] * r[k], centre[1] + d[1] * r[k], z])
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    return p, d, up, side
