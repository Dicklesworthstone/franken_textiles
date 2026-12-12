"""Where things go on a dressed figure: the head, the trunk's outer (dressed) surface, the shoulders and the legs, read
off a packed drape (package.Drape) in the solver frame."""
import numpy as np

from geometry import TAU, direction, profile


class Figure:
    def __init__(self, drape, stature):
        self.d = drape
        self.stature = stature
        body = drape.body
        self.floor, self.top = drape.floor, drape.top
        tall = self.top - self.floor
        # the neck: the narrowest section within 80 mm of the axis, 10-21 % of the height below the top (as the stage)
        cx = float(np.median(body[:, 0]))
        best = None
        for z in np.arange(self.top - 0.21 * tall, self.top - 0.10 * tall, 0.002):
            s = body[(np.abs(body[:, 2] - z) < 0.002) & (np.abs(body[:, 0] - cx) < 0.08)]
            if len(s):
                half = float(np.abs(s[:, 0] - cx).max())
                if best is None or half < best[0]:
                    best = (half, float(z))
        self.neck_z = best[1]
        head = body[body[:, 2] > self.neck_z]
        self.head = head
        self.head_height = self.top - self.neck_z
        self.head_centre = np.array([float(head[:, 0].mean()), float(np.median(head[:, 1]))])
        # the trunk's axis at the waist: the body's own centre between the hips
        hips = body[np.abs(body[:, 2] - (self.floor + 0.5 * tall)) < 0.01]
        self.axis = np.array([float(np.median(hips[:, 0])), float(np.median(hips[:, 1]))])
        sleeve = np.zeros(len(drape.cloth), dtype=bool)
        for name, (lo, hi) in drape.panels.items():
            low = name.lower()
            if "sleeve" in low or "cuff" in low and "sleeve" in low:
                sleeve[lo:hi] = True
        self.dressed = drape.cloth[~sleeve]
        lower = [i for n, (lo, hi) in drape.panels.items() for i in range(lo, hi)
                 if any(k in n for k in ("tr_front", "tr_back", "hose", "leg"))]
        self.waist_z = float(drape.cloth[lower, 2].max()) - 0.02 if lower else self.floor + 0.585 * tall
        self.knee_z = self.floor + 0.28 * tall
        self.ankle_z = self.floor + 0.055 * tall

    # --- the trunk -----------------------------------------------------------------------------------------------
    def trunk(self, z, band=0.012, reach=None):
        """Body and dressed (sleeveless) cloth points at height z within the trunk: the central run of offsets from the
        axis, up to the first gap over 30 mm (the arms hang beside it)."""
        pts = np.concatenate([self.d.body, self.dressed])
        sel = pts[np.abs(pts[:, 2] - z) <= band]
        off = np.abs(sel[:, 0] - self.axis[0])
        order = np.sort(off)
        limit = order[-1] if len(order) else 0.0
        for a, b in zip(order[:-1], order[1:]):
            if b - a > 0.03:
                limit = a
                break
        if reach is not None:
            limit = min(limit, reach)
        return sel[off <= limit + 1e-9]

    def outer(self, z, n=96, band=0.012):
        """The dressed trunk's outermost radius per angle round the axis at height z."""
        return profile(self.trunk(z, band), self.axis, z, band, n=n)

    def outer_point(self, z, theta, lift=0.0):
        r = self.outer(z)
        k = int(round(np.mod(theta, TAU) / TAU * len(r))) % len(r)
        d = direction(theta)
        return np.array([self.axis[0] + d[0] * (r[k] + lift), self.axis[1] + d[1] * (r[k] + lift), z]), d

    # --- the head ------------------------------------------------------------------------------------------------
    def head_ring(self, z, clearance=0.003, n=96):
        r = profile(self.head, self.head_centre, z, 0.004, n=n) + clearance
        return r

    def band_z(self, depth=0.36):
        """The hat band line: `depth` of the head's height below its top."""
        return self.top - depth * self.head_height

    # --- the legs ------------------------------------------------------------------------------------------------
    def leg(self, side):
        """Body points of one leg below the crotch (side +1 the wearer's left, -1 the right)."""
        b = self.d.body
        crotch = self.floor + 0.44 * (self.top - self.floor)
        return b[(b[:, 2] < crotch) & (np.sign(b[:, 0] - self.axis[0]) == side)]

    def leg_centre(self, side, z):
        pts = self.leg(side)
        s = pts[np.abs(pts[:, 2] - z) < 0.008]
        if not len(s):
            s = pts[np.argsort(np.abs(pts[:, 2] - z))[:40]]
        return np.array([float((s[:, 0].min() + s[:, 0].max()) / 2), float((s[:, 1].min() + s[:, 1].max()) / 2)])

    def leg_sections(self, side, heights, lift, n=48, *, tuck=False):
        """Enclose the actual mesh in each slab between rings, including sparsely sampled shins.

        Each ring bounds both its adjoining slabs. Intersect the body edges with the slab planes,
        then intersect radial rays with the supporting lines of that convex section. An empty
        vertex band between the knee and ankle must never drop a ring from a boot.
        """
        b = self.d.body
        faces = self.d.body_faces
        keep = (b[:, 2] < self.floor + 0.44 * (self.top - self.floor)) & ((b[:, 0] - self.axis[0]) * side > 0)
        faces = faces[keep[faces].all(axis=1)]
        a, c = b[faces.ravel()], b[np.roll(faces, -1, axis=1).ravel()]
        points = b[keep]
        if tuck:
            # The boot and gaiter go outside the knee band as well as the leg.
            # Keep the rising edge of a sloping cuff inside the entire top ring.
            cuff = self.d.piece("cuff.L" if side > 0 else "cuff.R")
            cuff = cuff[self.d.cloth[cuff, 2] < self.knee_z + .04]
            if len(cuff):
                cloth = self.d.cloth
                edges = self.d.faces[np.isin(self.d.faces, cuff).all(axis=1)]
                a = np.vstack((a, cloth[edges.ravel()]))
                c = np.vstack((c, cloth[np.roll(edges, -1, axis=1).ravel()]))
                points = np.vstack((points, cloth[cuff]))
        delta = c - a
        rays = direction(np.arange(n) * TAU / n)[:, :2]
        dots = rays @ rays.T
        for i, z in enumerate(heights):
            lo, hi = heights[max(0, i - 1)], heights[min(i + 1, len(heights) - 1)]
            parts = [points[(points[:, 2] >= lo) & (points[:, 2] <= hi), :2]]
            for h in (lo, hi):
                crosses = (a[:, 2] < h) != (c[:, 2] < h)
                t = (h - a[crosses, 2]) / delta[crosses, 2]
                parts.append(a[crosses, :2] + t[:, None] * delta[crosses, :2])
            xy = np.concatenate(parts)
            if not len(xy):
                raise ValueError(f"no leg surface between {lo} and {hi}")
            centre = (xy.max(0) + xy.min(0)) / 2
            support = ((xy - centre) @ rays.T).max(0) + lift
            radius = (support / np.where(dots > 0, dots, np.nan))
            yield centre, np.nanmin(radius, axis=1), z

    def shoulder(self, side):
        """The top of the shoulder over the dressed surface (side +1 the wearer's left)."""
        c = self.dressed
        z0 = self.neck_z - 0.02
        sel = c[(np.sign(c[:, 0] - self.axis[0]) == side) & (c[:, 2] > z0 - 0.08) & (c[:, 2] < z0 + 0.02)]
        w = np.abs(sel[:, 0] - self.axis[0])
        target = np.percentile(w, 80)
        near = sel[np.abs(w - target) < 0.01]
        p = near[np.argmax(near[:, 2])]
        return p
