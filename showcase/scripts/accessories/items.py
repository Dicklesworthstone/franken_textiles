"""The modelled accessories: each builder adds its parts to a geometry.Mesh, placed on a figure.Figure.

Sizes are metres. Colours are a look (as the cloth colours are), not measured.
"""
import math

import numpy as np

from geometry import (TAU, angles, band, box, cylinder, direction, loft, profile, ring, sphere, transform, tube)


# --- helpers -------------------------------------------------------------------------------------------------------
def _scaled_ring(centre, radii, z, scale=1.0, add=0.0):
    return ring(centre, radii * scale + add, z)


def _front_frame(fig, z, theta=0.0, lift=0.004):
    p, d = fig.outer_point(z, theta, lift)
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    return p, d, up, side


def _place(mesh, pid, material, colour, local, origin, x, y, z):
    v, f = local
    if np.dot(np.cross(x, y), z) < 0:
        f = np.asarray(f)[:, ::-1]
    mesh.add(pid, material, colour, transform(v, origin, x, y, z), f)


def _disc(radius, thickness, sides=24):
    return cylinder(radius, thickness, sides)


def _arc_path(a, b, sag, n=16, side=None):
    """A hanging curve from a to b sagging `sag` (straight down, or along `side` when given)."""
    a, b = np.asarray(a), np.asarray(b)
    t = np.linspace(0.0, 1.0, n)[:, None]
    dip = np.array([0.0, 0.0, -1.0]) if side is None else np.asarray(side)
    return a + (b - a) * t + dip * sag * (4 * t * (1 - t))


def _tassel(mesh, pid, material, colour, top, length, radius):
    v, f = cylinder(radius * 0.5, radius, 12)
    mesh.add(pid, material, colour, v + top - np.array([0, 0, radius]), f)
    for k in range(10):
        a = TAU * k / 10
        start = top + np.array([math.cos(a) * radius * 0.5, math.sin(a) * radius * 0.5, -radius])
        end = start + np.array([math.cos(a) * radius * 0.35, math.sin(a) * radius * 0.35, -length])
        v, f = tube(np.linspace(start, end, 4), radius * 0.18, sides=5)
        mesh.add(pid, material, colour, v, f)


# --- head ----------------------------------------------------------------------------------------------------------
def shako(mesh, fig, *, felt, trim, height, flare, band_colour=None, peak="#111111", plume=None, emblem="ring",
          depth=0.27):
    """A hussar shako: a felt body widening to the top, laced round its top edge, an oval cockade on the front, a
    loop of three cords down to an emblem, a plaited cord swagged across the front to tassels at the sides, a plume
    and a crescent peak."""
    z0 = fig.band_z(depth)
    base = fig.head_ring(z0, 0.004)
    c = fig.head_centre
    rings = [_scaled_ring(c, base, z0 + height * k / 6, 1.0 + (flare - 1.0) * k / 6) for k in range(7)]
    v, f = loft(rings, closed=True, cap_end=True)
    mesh.add("shako_body", "felt", felt, v, f)
    top_r = base * flare
    if band_colour:  # a leather band round the base
        v, f = band(_scaled_ring(c, base, z0 - 0.001, 1.0, 0.001), _scaled_ring(c, base, z0 + 0.022, 1.0 + (flare - 1) * 0.022 / height, 0.001), 0.002)
        mesh.add("shako_band", "leather", band_colour, v, f)
    # lace round the top edge
    zt = z0 + height
    v, f = band(_scaled_ring(c, top_r, zt - 0.016, 1.0, 0.001), _scaled_ring(c, top_r, zt + 0.001, 1.0, 0.001), 0.002)
    mesh.add("shako_lace", "bullion", trim, v, f)
    front = direction(0.0)
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, front)
    r_front_top = top_r[0]
    r_front_base = base[0]
    # the cockade: an oval standing on the front top
    cock = np.array([c[0], c[1], zt]) + front * (r_front_top + 0.004) + up * 0.012
    v, f = sphere(0.018, 6, 16, squash=1.35)
    v[:, 1] *= 0.35
    _place(mesh, "shako_cockade", "bullion", trim, (v, f), cock, side, front, up)
    # a loop of three cords from the cockade down to the emblem, which sits 40 % up the front
    ze = z0 + 0.4 * height
    rf = lambda z: r_front_base + (r_front_top - r_front_base) * (z - z0) / height
    emb = np.array([c[0], c[1], ze]) + front * (rf(ze) + 0.004)
    for dx in (-0.006, 0.0, 0.006):
        pts = [np.array([c[0], c[1], z]) + front * (rf(z) + 0.004) + side * dx * (1 - abs(z - (zt + ze) / 2) / (zt - ze) * 1.6)
               for z in np.linspace(zt - 0.012, ze + 0.01, 8)]
        v, f = tube(pts, 0.0022, 6)
        mesh.add("shako_cords", "bullion", trim, v, f)
    if emblem == "ring":
        t = angles(24)
        pts = [emb + 0.013 * (math.cos(a) * side + math.sin(a) * up) for a in t] + [emb + 0.013 * side]
        v, f = tube(pts, 0.0028, 6)
        mesh.add("shako_emblem", "bullion", trim, v, f)
        v, f = sphere(0.006, 5, 10)
        mesh.add("shako_emblem", "bullion", trim, v + emb, f)
    else:  # a heart-shaped knot
        t = np.linspace(0, TAU, 40)
        hx = 16 * np.sin(t) ** 3
        hz = 13 * np.cos(t) - 5 * np.cos(2 * t) - 2 * np.cos(3 * t) - np.cos(4 * t)
        pts = [emb + 0.0009 * (x * side + z * up) for x, z in zip(hx, hz)]
        v, f = tube(pts, 0.0024, 6)
        mesh.add("shako_emblem", "bullion", trim, v, f)
    # the plaited cord swagged across the front between the sides, with tassels
    left = np.array([c[0], c[1], z0 + 0.55 * height]) + direction(1.35) * (base[int(96 * 1.35 / TAU)] * (1 + (flare - 1) * 0.55) + 0.005)
    right = np.array([c[0], c[1], z0 + 0.55 * height]) + direction(-1.35) * (base[int(96 * (TAU - 1.35) / TAU)] * (1 + (flare - 1) * 0.55) + 0.005)
    swag = _arc_path(right, left, 0.03, 24, side=None)
    swag = np.array([p + front * 0.02 * (4 * k / 23 * (1 - k / 23)) for k, p in enumerate(swag)])
    v, f = tube(swag, 0.0035, 7)
    mesh.add("shako_swag", "bullion", trim, v, f)
    for end in (left, right):
        _tassel(mesh, "shako_tassels", "bullion", trim, end - np.array([0, 0, 0.004]), 0.04, 0.009)
    # the crescent peak: a curved visor along the front base, angled down
    t = np.linspace(-1.1, 1.1, 24)
    inner = np.array([np.array([c[0], c[1], z0 + 0.003]) + direction(a) * (base[int(round(np.mod(a, TAU) / TAU * 96)) % 96] + 0.003) for a in t])
    reach = 0.042 * np.clip(np.cos(t / 1.1 * math.pi / 2), 0.0, None) ** 0.7 + 0.004
    outer = np.array([p + direction(a) * w - np.array([0, 0, w * 0.5]) for p, a, w in zip(inner, t, reach)])
    v = np.concatenate([inner, outer])
    n = len(t)
    f = [(i, i + 1, n + i + 1) for i in range(n - 1)] + [(i, n + i + 1, n + i) for i in range(n - 1)]
    mesh.add("shako_peak", "leather", peak, v, f)
    if plume:
        _plume(mesh, "shako_plume", plume, cock + up * 0.015, up, side, front, height=0.17, spread=0.075, strands=140)
    return z0 + height + (0.13 if plume else 0.02)


def _plume(mesh, pid, colours, root, up, side, front, *, height, spread, strands, lean=None):
    """A full feather plume: many fine curling strands from one root, fanning out and drooping at their tips."""
    rng = np.random.default_rng(11)
    lean = np.zeros(3) if lean is None else np.asarray(lean)
    for k in range(strands):
        a = rng.uniform(0, TAU)
        r = spread * math.sqrt(rng.uniform(0.05, 1.0))
        out = math.cos(a) * side + math.sin(a) * front
        h = height * rng.uniform(0.65, 1.0)
        tip = root + up * h + out * r + lean * h
        ctrl = root + up * h * 0.75 + out * r * 0.35 + lean * h * 0.5
        droop = root + up * (h - 0.25 * r) + out * r * 1.25 + lean * h
        path = [(1 - t) ** 3 * root + 3 * (1 - t) ** 2 * t * ctrl + 3 * (1 - t) * t ** 2 * tip + t ** 3 * droop
                for t in np.linspace(0, 1, 9)]
        v, f = tube(path, np.linspace(0.0035, 0.0009, 9), 4)
        mesh.add(f"{pid}_{k % len(colours)}", "plume", colours[k % len(colours)], v, f)


def jaeger_shako(mesh, fig, *, felt, band_colour, piping, height, depth=0.29):
    """A straight Jäger shako: a dark green body on a black band, the crown piped red, a black leather peak bound in
    brass, the eagle plate and a cockade at the front."""
    z0 = fig.band_z(depth)
    base = fig.head_ring(z0, 0.004)
    c = fig.head_centre
    rings = [_scaled_ring(c, base, z0 + height * k / 4, 1.0 + 0.04 * k / 4) for k in range(5)]
    v, f = loft(rings, closed=True, cap_end=True)
    mesh.add("shako_body", "felt", felt, v, f)
    v, f = band(_scaled_ring(c, base, z0 - 0.001, 1.0, 0.0015), _scaled_ring(c, base, z0 + 0.03, 1.01, 0.0015), 0.002)
    mesh.add("shako_band", "leather", band_colour, v, f)
    top = rings[-1]
    path = np.concatenate([top, top[:1]])
    v, f = tube(path, 0.002, 6, cap=False)
    mesh.add("shako_piping", "felt", piping, v, f)
    front, up = direction(0.0), np.array([0.0, 0.0, 1.0])
    side = np.cross(up, front)
    rf = base[0] * 1.02
    # the eagle plate: a flat spread shape on the front
    plate = np.array([c[0], c[1], z0 + 0.55 * height]) + front * (rf + 0.004)
    wing = [(-1.0, 0.1), (-0.8, 0.5), (-0.45, 0.35), (-0.2, 0.75), (0.0, 0.9), (0.2, 0.75), (0.45, 0.35), (0.8, 0.5),
            (1.0, 0.1), (0.5, -0.1), (0.25, -0.55), (0.0, -0.8), (-0.25, -0.55), (-0.5, -0.1)]
    pts = np.array([[x * 0.032, 0.0, y * 0.024] for x, y in wing])
    v = np.concatenate([pts, [[0, 0, 0]], pts + [0, 0.003, 0]])
    m = len(pts)
    f = [(m, i, (i + 1) % m) for i in range(m)]
    mesh.add("shako_eagle", "brass", "#c9a24a", transform(v[:m + 1], plate, side, front, up), f)
    cock = np.array([c[0], c[1], z0 + height - 0.012]) + front * (rf + 0.006)
    for r, col in ((0.012, "#151515"), (0.009, "#eeeeee"), (0.006, "#b3171d"), (0.003, "#151515")):
        v, f = _disc(r, 0.003, 20)
        _place(mesh, f"shako_cockade_{col}", "enamel", col, (v, f), cock + front * (0.012 - r) * 0.3, side, up, front)
    _peak(mesh, c, base, z0, 0.04, "#111111", "#c9a24a")
    return z0 + height + 0.02


def _peak(mesh, c, base, z0, reach, colour, binding=None, span=1.1, droop=0.5):
    t = np.linspace(-span, span, 26)
    inner = np.array([np.array([c[0], c[1], z0 + 0.003]) + direction(a) * (base[int(round(np.mod(a, TAU) / TAU * 96)) % 96] + 0.003) for a in t])
    w = reach * np.clip(np.cos(t / span * math.pi / 2), 0.0, None) ** 0.7 + 0.004
    outer = np.array([p + direction(a) * ww - np.array([0, 0, ww * droop]) for p, a, ww in zip(inner, t, w)])
    n = len(t)
    v = np.concatenate([inner, outer])
    f = [(i, i + 1, n + i + 1) for i in range(n - 1)] + [(i, n + i + 1, n + i) for i in range(n - 1)]
    mesh.add("peak", "leather", colour, v, f)
    if binding:
        tv, tf = tube(outer, 0.0016, 5)
        mesh.add("peak_binding", "brass", binding, tv, tf)


def fez(mesh, fig, *, colour, height, taper, tassel=None, depth=0.3):
    """A tall tapered felt fez with a round tip and, at age 5, a tassel falling over the right side."""
    z0 = fig.band_z(depth)
    base = fig.head_ring(z0, 0.004)
    c = fig.head_centre
    rings = [_scaled_ring(c, base, z0 + height * k / 5, 1.0 - (1.0 - taper) * k / 5) for k in range(6)]
    v, f = loft(rings, closed=True, cap_end=True)
    mesh.add("fez", "felt", colour, v, f)
    if tassel:
        top = np.array([c[0], c[1], z0 + height + 0.004])
        right = direction(-math.pi / 2)
        edge = np.array([c[0], c[1], z0 + height]) + right * (base[72] * taper + 0.006)
        path = _arc_path(top, edge + np.array([0, 0, -0.005]), -0.006, 10)
        v, f = tube(path, 0.0035, 6)
        mesh.add("fez_cord", "felt", tassel, v, f)
        _tassel(mesh, "fez_tassel", "felt", tassel, edge - np.array([0, 0, 0.006]), 0.085, 0.013)
    return z0 + height + 0.01


def turban_fez(mesh, fig, *, fez_colour, turban, spray, height=0.06, depth=0.29):
    """A low rust-red fez with a yellow cord spray embroidered on the front and a mid-blue turban band wound round its
    base."""
    z0 = fig.band_z(depth)
    base = fig.head_ring(z0, 0.004)
    c = fig.head_centre
    rings = [_scaled_ring(c, base, z0 + height * k / 4, 1.0 - 0.06 * k / 4) for k in range(5)]
    v, f = loft(rings, closed=True, cap_end=True)
    mesh.add("fez", "felt", fez_colour, v, f)
    # the turban: three wound turns, each a flattened tube round the base, slightly tilted
    for k, (lift, tilt) in enumerate(((0.006, 0.006), (0.016, -0.005), (0.026, 0.004))):
        pts = []
        for i, a in enumerate(angles(64)):
            r = base[int(round(a / TAU * 96)) % 96] + 0.011
            pts.append(np.array([c[0], c[1], z0 + lift + tilt * math.sin(a)]) + direction(a) * r)
        pts.append(pts[0])
        v, f = tube(pts, 0.0085, 10, cap=False)
        mesh.add("turban", "cloth", turban, v, f)
    # the embroidered spray on the front: a stem and curling leaves of cord
    front, up = direction(0.0), np.array([0.0, 0.0, 1.0])
    side = np.cross(up, front)
    root = np.array([c[0], c[1], z0 + 0.034]) + front * (base[0] + 0.003)
    for ang in (-0.9, -0.45, 0.0, 0.45, 0.9):
        tip = root + up * 0.022 * math.cos(ang) + side * 0.02 * math.sin(ang)
        path = [root + (tip - root) * s + front * 0.001 for s in np.linspace(0, 1, 6)]
        v, f = tube(path, 0.0012, 5)
        mesh.add("fez_spray", "bullion", spray, v, f)
    return z0 + height + 0.01


def pickelhaube(mesh, fig, *, leather, brass, depth=0.34):
    """A costume Pickelhaube: a black leather skull over the head, front and rear peaks, a head band, a spike on a
    cruciform base, the eagle plate, side rosettes and a chin strap with square brass slides."""
    z0 = fig.band_z(depth)
    base = fig.head_ring(z0, 0.006)
    c = fig.head_centre
    crown = fig.top + 0.02
    rings = []
    for k in range(9):
        a = math.pi / 2 * k / 8
        rings.append(_scaled_ring(c, base, z0 + (crown - z0) * math.sin(a), math.cos(a) * 0.98 + 0.02))
    v, f = loft(rings, closed=True, cap_end=True)
    mesh.add("helmet_skull", "leather", leather, v, f)
    _peak(mesh, c, base, z0, 0.035, leather, brass, span=1.0, droop=0.55)
    # the rear peak: a neck guard sloping down at the back
    t = np.linspace(math.pi - 1.2, math.pi + 1.2, 24)
    inner = np.array([np.array([c[0], c[1], z0 + 0.004]) + direction(a) * (base[int(round(np.mod(a, TAU) / TAU * 96)) % 96]) for a in t])
    w = 0.04 * np.clip(np.cos((t - math.pi) / 1.2 * math.pi / 2), 0.0, None) ** 0.6 + 0.004
    outer = np.array([p + direction(a) * ww - np.array([0, 0, ww * 0.8]) for p, a, ww in zip(inner, t, w)])
    n = len(t)
    v = np.concatenate([inner, outer])
    f = [(i, i + 1, n + i + 1) for i in range(n - 1)] + [(i, n + i + 1, n + i) for i in range(n - 1)]
    mesh.add("helmet_rear_peak", "leather", leather, v, f)
    up = np.array([0.0, 0.0, 1.0])
    top = np.array([c[0], c[1], crown - 0.004])
    v, f = cylinder(0.022, 0.006, 4)
    mesh.add("helmet_spike_base", "brass", brass, v + top, f)
    v, f = cylinder(0.008, 0.03, 16, radius_top=0.0035)
    mesh.add("helmet_spike", "brass", brass, v + top + up * 0.006, f)
    v, f = cylinder(0.0035, 0.025, 16, radius_top=0.0004)
    mesh.add("helmet_spike", "brass", brass, v + top + up * 0.036, f)
    front = direction(0.0)
    side = np.cross(up, front)
    plate_c = np.array([c[0], c[1], z0 + 0.55 * (crown - z0)]) + front * (base[0] * 0.85 + 0.006)
    wing = [(-1.0, 0.3), (-0.7, 0.8), (-0.3, 0.55), (0.0, 1.0), (0.3, 0.55), (0.7, 0.8), (1.0, 0.3), (0.6, -0.2),
            (0.3, -0.7), (0.0, -1.0), (-0.3, -0.7), (-0.6, -0.2)]
    pts = np.array([[x * 0.036, 0.0, y * 0.03] for x, y in wing])
    v = np.concatenate([pts, [[0, 0, 0]]])
    m = len(pts)
    f = [(m, i, (i + 1) % m) for i in range(m)]
    mesh.add("helmet_eagle", "brass", brass, transform(v, plate_c, side, front * 0.4 + up * 0.6, np.cross(side, front * 0.4 + up * 0.6)), f)
    for s in (-1, 1):
        a = s * math.pi / 2
        p = np.array([c[0], c[1], z0 + 0.012]) + direction(a) * (base[int(round(np.mod(a, TAU) / TAU * 96)) % 96] + 0.003)
        v, f = _disc(0.01, 0.003, 16)
        _place(mesh, "helmet_rosettes", "brass", brass, (v, f), p, np.cross(up, direction(a)), up, direction(a))
        strap = [p + np.array([0, 0, -0.004])]
        chin = np.array([c[0], c[1], fig.neck_z + 0.01]) + direction(0.0) * 0.05
        for s2 in np.linspace(0.15, 1.0, 8):
            strap.append(p + (chin - p) * s2 + direction(a) * 0.012 * math.sin(math.pi * s2))
        v, f = tube(strap, 0.0035, 6)
        mesh.add("helmet_chin_strap", "leather", leather, v, f)
        sl = strap[2]
        v, f = box((0.012, 0.012, 0.004))
        _place(mesh, "helmet_slides", "brass", brass, (v, f), sl, np.cross(up, direction(a)), up, direction(a))
    return crown + 0.065


def stage_egg(fig):
    """The plain head the stage draws under a hat (SolverDrape smoothHead), in the solver frame: an ellipsoid over the
    head's box between 25 mm above the neck section and the crown, ears and nose tip left out. Returns its centre and
    semi-axes (x across, y front to back, z up)."""
    b = fig.d.body
    cx = (b[:, 0].min() + b[:, 0].max()) / 2
    head = b[(b[:, 2] > fig.neck_z + 0.025) & (np.abs(b[:, 0] - cx) < 0.12)]
    lo, hi = head.min(0), head.max(0)
    size = hi - lo
    bottom = fig.neck_z - 0.01
    half_z = (hi[2] + 0.004 - bottom) / 2
    centre = np.array([(lo[0] + hi[0]) / 2, (lo[1] + hi[1]) / 2 + 0.02 * size[1], bottom + half_z])
    return centre, np.array([0.46 * size[0], 0.45 * size[1], half_z])


def _egg_radius(axes, theta):
    """The egg's horizontal radius at its equator along direction(theta)."""
    d = direction(np.asarray(theta, dtype=np.float64))
    return 1.0 / np.sqrt((d[..., 0] / axes[0]) ** 2 + (d[..., 1] / axes[1]) ** 2)


def viking_helmet(mesh, fig, *, dome, metal, horn, depth=0.36, horns=1.0):
    """A costume helmet on the stage's plain head: a dome over the egg, a riveted brow band `depth` of the head's height
    below its top, a riveted crest band from front to back, and two horns (`horns` times the base size) curving out and
    up from the sides."""
    centre, axes = stage_egg(fig)
    gap = 0.006  # the helmet's padding over the head
    z0 = fig.band_z(depth)
    phi0 = math.asin(float(np.clip((z0 - centre[2]) / axes[2], -0.95, 0.95)))
    t = angles(96)
    eq = _egg_radius(axes, t)

    def shell(phi, extra=0.0):
        r = (eq + gap + extra) * math.cos(phi)
        d = direction(t)
        return np.stack([centre[0] + d[:, 0] * r, centre[1] + d[:, 1] * r,
                         np.full(len(t), centre[2] + (axes[2] + gap + extra) * math.sin(phi))], 1)

    rings = [shell(phi) for phi in np.linspace(phi0, math.pi / 2 - 0.08, 14)]
    mesh.add("helmet_dome", "leather", dome, *loft(rings, closed=True, cap_end=True))
    lower, upper = shell(phi0, 0.001), shell(min(phi0 + 0.026 / axes[2], math.pi / 2 - 0.2), 0.001)
    upper[:, 2] = np.maximum(upper[:, 2], lower[:, 2] + 0.024)
    mesh.add("helmet_brow_band", "iron", metal, *band(lower - [0, 0, 0.002], upper, 0.003))
    for th in (0.0, math.pi):  # the crest band, front to back over the top
        r = float(_egg_radius(axes, th)) + gap + 0.004
        d = direction(th)
        path = [np.array([centre[0] + d[0] * r * math.cos(ph), centre[1] + d[1] * r * math.cos(ph),
                          centre[2] + (axes[2] + gap + 0.004) * math.sin(ph)]) for ph in np.linspace(phi0 + 0.05, math.pi / 2, 12)]
        mesh.add("helmet_crest", "iron", metal, *tube(path, 0.007, 8))
    zr = z0 + 0.012
    ring_scale = math.cos(math.asin(float(np.clip((zr - centre[2]) / axes[2], -0.99, 0.99))))
    for a in angles(16):
        r = float(_egg_radius(axes, a)) * ring_scale + gap + 0.006
        v, f = sphere(0.0028, 4, 8)
        mesh.add("helmet_rivets", "iron", metal, v + centre * [1, 1, 0] + direction(a) * r + [0, 0, zr], f)
    zh = z0 + 0.045
    h_scale = math.cos(math.asin(float(np.clip((zh - centre[2]) / axes[2], -0.99, 0.99))))
    crown = centre[2] + axes[2] + gap
    for s_ in (-1, 1):
        a = s_ * math.pi / 2
        out = direction(a)
        root = np.array([centre[0], centre[1], zh]) + out * (float(_egg_radius(axes, a)) * h_scale + gap - 0.004)
        pts = [root + out * (0.075 * horns * u) + np.array([0, 0, 0.09 * horns * u * u]) + direction(0.0) * 0.012 * horns * u
               for u in np.linspace(0.0, 1.0, 14)]
        mesh.add("helmet_horns", "horn", horn, *tube(pts, np.linspace(0.016 * horns ** 0.5, 0.002, 14), 10))
    return crown + 0.09 * horns


def tellerbarett(mesh, fig, *, segments, puffs, ring_colour, band_colour, plumes, radius=0.24, depth=0.3):
    """A soft Landsknecht bonnet on the stage's plain head: a puffed crown of eight segments standing over the head,
    a thick rolled rim and a dark underside turning in to a velvet head band; each segment slashed over a contrasting
    puff, a plume on each side; worn tilted down to the wearer's right."""
    centre, axes = stage_egg(fig)
    z0 = fig.band_z(depth)
    ring_scale = math.cos(math.asin(float(np.clip((z0 - centre[2]) / axes[2], -0.99, 0.99))))

    def head_r(a):
        return float(_egg_radius(axes, a)) * ring_scale + 0.005

    def flat_ring(z, extra=0.0):
        return np.array([[centre[0] + direction(a)[0] * (head_r(a) + extra), centre[1] + direction(a)[1] * (head_r(a) + extra), z]
                         for a in angles(96)])
    mesh.add("bonnet_band", "cloth", band_colour, *band(flat_ring(z0, 0.001), flat_ring(z0 + 0.028, 0.001), 0.004))
    big = radius * 0.8  # the bonnet's outer radius
    crown = centre[2] + axes[2] + 0.03 - z0  # the crown stands 30 mm over the head
    rim_h, roll = 0.034, 0.017
    tilt = 0.16  # radians, down to the wearer's right
    up = np.array([0.0, 0.0, 1.0])

    def at(a, rho, h):
        d = direction(a)
        p = np.array([centre[0] + d[0] * rho, centre[1] + d[1] * rho, z0 + h])
        p[2] += -math.sin(tilt) * (p[0] - centre[0])
        return p

    def top_h(u):
        return crown * (1 - u ** 3) + rim_h * u ** 3

    top = [(big * u, top_h(u)) for u in np.linspace(0.0, 1.0, 10)]
    rim = [(big + roll * math.sin(t), rim_h - roll + roll * math.cos(t)) for t in np.linspace(0.0, math.pi, 8)]

    def under(a):
        hr = head_r(a) + 0.004
        return [(big - (big - hr) * v, (rim_h - 2 * roll) * (1 - v) + 0.028 * v - 0.012 * math.sin(math.pi * v))
                for v in np.linspace(0.0, 1.0, 7)]

    for k in range(8):
        a0, a1 = TAU * k / 8, TAU * (k + 1) / 8
        sweep = np.linspace(a0, a1, 7)
        rows = [[at(a, rho, h) for a in sweep] for rho, h in top]
        mesh.add(f"bonnet_top_{k}", "cloth", segments[k % len(segments)], *loft(rows, closed=False))
        rows = [[at(a, *(rim + under(a))[i]) for a in sweep] for i in range(len(rim) + 7)]
        mesh.add("bonnet_ring", "cloth", ring_colour, *loft(rows, closed=False))
        mid_a = (a0 + a1) / 2
        mid = at(mid_a, big * 0.62, top_h(0.62) + 0.004)
        v, f = sphere(0.014, 5, 10, squash=0.45)
        d = direction(mid_a)
        v[:, 0] *= 1.8
        _place(mesh, f"bonnet_puffs_{k % len(puffs)}", "cloth", puffs[k % len(puffs)], (v, f), mid, d, np.cross(up, d), up)
    for s_, colour in zip((-1, 1), plumes):
        a = s_ * math.pi / 2
        root = at(a, big * 0.82, rim_h + 0.012)
        d = direction(a)
        _plume(mesh, f"bonnet_plume_{s_}", [colour], root, up, np.cross(up, d), d, height=0.12, spread=0.09, strands=110,
               lean=d * 0.7)
    return z0 + crown + 0.12


def beret(mesh, fig, *, crown, band_colour, piping, puffs, depth=0.29):
    """A blue crown gathered into a green band piped in pink, slashed all round with pink puffs."""
    z0 = fig.band_z(depth)
    base = fig.head_ring(z0, 0.004)
    c = fig.head_centre
    v, f = band(_scaled_ring(c, base, z0, 1.0, 0.001), _scaled_ring(c, base, z0 + 0.02, 1.0, 0.001), 0.004)
    mesh.add("beret_band", "cloth", band_colour, v, f)
    pts = np.concatenate([ring(c, base + 0.006, z0 + 0.002), ring(c, base + 0.006, z0 + 0.002)[:1]])
    v, f = tube(pts, 0.002, 6, cap=False)
    mesh.add("beret_piping", "cloth", piping, v, f)
    zc = z0 + 0.02
    rings = []
    for k in range(10):
        u = k / 9
        bulge = 1.0 + 0.55 * math.sin(math.pi * min(1.0, u * 1.25)) * (1 - u) ** 0.3
        rings.append(_scaled_ring(c, base, zc + 0.07 * math.sin(math.pi / 2 * u) + 0.004, bulge * math.cos(math.pi / 2 * u ** 2) + 0.02))
    v, f = loft(rings, closed=True, cap_end=True)
    mesh.add("beret_crown", "cloth", crown, v, f)
    for k in range(10):
        a = TAU * (k + 0.5) / 10
        r = base[int(round(a / TAU * 96)) % 96] * 1.45
        p = np.array([c[0], c[1], zc + 0.032]) + direction(a) * r
        v, f = sphere(0.011, 5, 10, squash=0.55)
        mesh.add("beret_puffs", "cloth", puffs, v + p, f)
    return zc + 0.09


# --- waist ---------------------------------------------------------------------------------------------------------
def _waist(fig, centre, width, n=96):
    """A taut wrap bridges valleys between folds. Sample the full width, including the waist seam."""
    rays = direction(angles(n))[:, :2]
    xy = np.concatenate([fig.trunk(z, 0.009)[:, :2] for z in np.linspace(centre - width/2, centre + width/2, 7)])
    support = ((xy - fig.axis) @ rays.T).max(axis=0)
    dots = rays @ rays.T
    return np.nanmin(support / np.where(dots > 0, dots, np.nan), axis=1)


def waistband(mesh, fig, pid, material, colour, *, centre, width, lift, thickness=0.003, n=96, under=None):
    """A band round the dressed trunk between centre - width/2 and centre + width/2 (above the floor in the solver
    frame), `lift` outside the outermost cloth."""
    lo, hi = centre - width / 2, centre + width / 2
    r = _waist(fig, centre, width, n) + lift
    if under is not None:
        r = np.maximum(r, under + 0.001)
    bottom, top = ring(fig.axis, r, lo), ring(fig.axis, r, hi)
    v, f = band(bottom, top, thickness)
    mesh.add(pid, material, colour, v, f)
    if under is not None:
        # Fold the edge back into the narrower top turn of the sash.
        mesh.add(pid, material, colour, *loft([top, ring(fig.axis, r*.78, hi-.004)]))
    return r


def sash(mesh, fig, *, colour, centre, width):
    """A long sash wound round the waist: three soft turns, a little proud of the cloth under it."""
    # The lower turn rides on bloused trousers, the top on a much narrower waist.
    # Finish both edges back into the underlying clothing instead of leaving an open tube.
    lo = _waist(fig, centre - width*.39, width*.22) + .003
    hi = _waist(fig, centre + width*.39, width*.22) + .003
    mid = _waist(fig, centre, width*.52) + .003
    rings = []
    for u in np.linspace(0, 1, 19):
        z = centre - width / 2 + width * u
        r = mid + max(0, 1-2*u)*(lo-mid) + max(0, 2*u-1)*(hi-mid)
        fold = 0.003 * np.sin(3 * math.pi * u + 0.7 * np.sin(angles(len(r)))) ** 2
        rings.append(ring(fig.axis, r + 0.004 * math.sin(math.pi * u) + fold, z))
    rings.insert(0, ring(fig.axis, lo*.82, centre - width*.45))
    rings.append(ring(fig.axis, hi*.75, centre + width*.43))
    v, f = loft(rings, closed=True)
    mesh.add("sash", "cloth", colour, v, f)
    return np.maximum.reduce([mid, (lo+mid)/2, (hi+mid)/2]) + .007


def belt(mesh, fig, *, colour, centre, width, buckle="frame", metal="#c9a24a", plate=None, lift=0.008, under=None):
    """A leather waist belt with a brass frame buckle (or an oval plate) at the front."""
    r = waistband(mesh, fig, "belt", "leather", colour, centre=centre, width=width, lift=lift, thickness=0.003, under=under)
    for sign in (-1, 1):
        line = ring(fig.axis, r + .0031, centre + sign * (width / 2 - .003))
        mesh.add("belt_welting", "leather", "#875937", *tube(np.vstack([line, line[0]]), .00085, 5, cap=False))
    front, up = direction(0.0), np.array([0.0, 0.0, 1.0])
    side = np.cross(up, front)
    p = np.array([fig.axis[0], fig.axis[1], centre]) + front * (r[0] + 0.004)
    if buckle == "oval":
        v, f = _disc(1.0, 0.004, 28)
        v[:, 0] *= (plate or (0.06, 0.04))[0] / 2
        v[:, 1] *= (plate or (0.06, 0.04))[1] / 2
        _place(mesh, "belt_plate", "brass", metal, (v, f), p, side, up, front)
    elif buckle == "ring":
        t = angles(28)
        pts = [p + 0.022 * (math.cos(a) * side + math.sin(a) * up) for a in t] + [p + 0.022 * side]
        v, f = tube(pts, 0.005, 8, cap=False)
        mesh.add("belt_ring", "leather", "#c9a879", v, f)
        tail = [p + side * 0.01 + up * (-0.005 - 0.11 * s) + front * 0.004 for s in np.linspace(0, 1, 8)]
        v, f = tube(tail, 0.004, 4)
        v2 = tail
        tv = []
        for q in v2:
            tv += [q - side * width * 0.45, q + side * width * 0.45]
        tv = np.array(tv)
        tf = []
        for k in range(len(v2) - 1):
            a, b = 2 * k, 2 * k + 2
            tf += [(a, b, b + 1), (a, b + 1, a + 1)]
        mesh.add("belt_tail", "leather", colour, tv, tf)
    else:
        w, h = width * 1.6, width * 1.25
        frame = [p + side * x + up * y for x, y in ((-w / 2, -h / 2), (w / 2, -h / 2), (w / 2, h / 2), (-w / 2, h / 2), (-w / 2, -h / 2))]
        v, f = tube(frame, 0.0028, 6, cap=False)
        mesh.add("belt_buckle", "brass", metal, v, f)
        v, f = tube([p - side * w / 2, p + side * w * 0.2], 0.002, 5)
        mesh.add("belt_buckle", "brass", metal, v + front * 0.002, f)
    return r


def pouch(mesh, fig, *, colour, centre, theta, size, lift=0.012, flap=True, belt_edge=None):
    """A leather pouch (cartridge box) riding on the belt at angle `theta` round the waist."""
    p, d = fig.outer_point(centre, theta, lift + size[1] / 2)
    if belt_edge is not None:
        p = np.r_[fig.axis, centre] + d * (belt_edge[round(theta * len(belt_edge) / TAU)] + size[1] / 2 + .005)
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    v, f = box(size)
    _place(mesh, "pouch", "leather", colour, (v, f), p - up * size[2] * 0.15, side, d, up)
    if flap:
        fv, ff = box((size[0] * 1.02, size[1] * 0.15, size[2] * 0.75))
        _place(mesh, "pouch_flap", "leather", colour, (fv, ff), p + d * size[1] * 0.5 + up * size[2] * 0.05, side, d, up)
        outer = p + d * size[1] * .58
        _place(mesh, "pouch_tab", "leather", colour, box((.014, .004, size[2] * .66)), outer - up * size[2] * .22, side, d, up)
        v, f = sphere(.004, 6, 10)
        mesh.add("pouch_stud", "brass", "#c59949", v + outer - up * size[2] * .41 + d * .002, f)


def cross_strap(mesh, fig, *, colour, from_side, to_theta, to_z, width=0.022, lift=0.006):
    """A leather strap from over one shoulder (side +1 the wearer's left) across the chest to a point on the waist."""
    sh = fig.shoulder(from_side)
    th0 = math.atan2(sh[0] - fig.axis[0], -(sh[1] - fig.axis[1]))
    z0 = sh[2] - 0.008
    pts = []
    for s in np.linspace(0.0, 1.0, 26):
        z = z0 + (to_z - z0) * s
        th = th0 + (to_theta - th0) * s
        q, _ = fig.outer_point(z, th, lift)
        # A flat strap bridges the opening of the jacket and clears the sash.
        if abs(th) < 1.35:
            nearby = fig.trunk(z)
            strip = nearby[np.abs(nearby[:, 0] - q[0]) < width]
            if len(strip):
                q[1] = min(q[1], strip[:, 1].min() - lift)
        pts.append(q)
    pts = np.array(pts)
    for _ in range(4):
        pts[1:-1] = (pts[2:] + 2*pts[1:-1] + pts[:-2]) / 4
    pts[:, 1] -= .004
    verts, faces = [], []
    for k, q in enumerate(pts):
        t = pts[min(k + 1, len(pts) - 1)] - pts[max(k - 1, 0)]
        t = t / max(np.linalg.norm(t), 1e-9)
        out = q - np.array([fig.axis[0], fig.axis[1], q[2]])
        out /= max(np.linalg.norm(out), 1e-9)
        w = np.cross(out, t)
        w /= max(np.linalg.norm(w), 1e-9)
        verts += [q - w * width / 2, q + w * width / 2]
        if k:
            a, b = 2 * (k - 1), 2 * k
            faces += [(a, b, b + 1), (a, b + 1, a + 1)]
    mesh.add("cross_strap", "leather", colour, verts, faces)
    for line in (verts[::2], verts[1::2]):
        mesh.add("strap_binding", "leather", "#90613d", *tube(line, .001, 5))


def parade_belt(mesh, fig, *, silver):
    """Recover the height and width from the belt placements on the front panels.
    Make one continuous belt across the overlap, with its centre plate."""
    label = "silver lace" if silver else "gold lace"
    corners = []
    for patch in fig.d.patches:
        if patch["cloth"] != label or "::front." not in patch["instance"]:
            continue
        poly = np.array(patch["outline"]).reshape(-1, 2)
        if np.ptp(poly[:, 0]) < .45:
            continue
        lo, hi = fig.d.panels[patch["instance"]]
        flat = fig.d.flat[lo:hi]
        covered = fig.d.cloth[lo:hi][(flat[:, 1] >= poly[:, 1].min()) & (flat[:, 1] <= poly[:, 1].max())]
        if len(covered):
            corners.extend(covered[:, 2])
            width = np.ptp(poly[:, 1])
    if not corners:
        return
    centre = np.median(corners)
    metal = "#c7c7c4" if silver else "#d3aa56"
    r = waistband(mesh, fig, "parade_belt", "bullion", metal, centre=centre, width=width, lift=.003)
    for sign in (-1, 1):
        for k, tone in enumerate(("#24212b", "#b72121") if silver else ("#936d32", "#ffde83")):
            row = ring(fig.axis, r+.003, centre + sign*(width*.5-.004-.003*k))
            mesh.add(f"belt_lace_{k}", "cloth" if silver else "bullion", tone, *tube(np.vstack([row, row[0]]), .0014, 5))
    p = np.r_[fig.axis, centre] + direction(0)*(r[0]+.006)
    v, f = box((width*1.5, .005, width*1.06))
    mesh.add("buckle_plate", "brass", "#d9b258", v+p, f)
    for radius, colour in ((.42, "#8e6329"), (.31, "#f3d88f")):
        v, f = _disc(width*radius, .003, 24)
        _place(mesh, f"buckle_relief_{radius}", "bullion", colour, (v, f),
               p + direction(0)*(.004 if radius > .4 else .006), [1,0,0], [0,0,1], [0,-1,0])


def brocade(mesh, fig, centre, gold):
    r = waistband(mesh, fig, "brocade_belt", "cloth", "#87242a", centre=centre, width=.05, lift=.01)
    for sign in (-1, 1):
        for offset in (.021, .016):
            line = ring(fig.axis, r+.003, centre+offset*sign)
            mesh.add("brocade_lace", "bullion", gold, *tube(np.vstack([line, line[0]]), .0022, 5))
        line = ring(fig.axis, r+.003, centre + .013*sign*np.cos(angles(len(r))*24))
        mesh.add("brocade_lace", "bullion", gold, *tube(np.vstack([line, line[0]]), .002, 5))
    p = np.r_[fig.axis, centre] + direction(0)*(r[0]+.007)
    _place(mesh, "gilt_plate", "brass", gold, box((.056, .008, .041)), p, [1, 0, 0], [0, 1, 0], [0, 0, 1])
    v, f = sphere(.013, 8, 16)
    mesh.add("gilt_boss", "bullion", "#faf0af", v*[1, .4, 1]+p+[0, -.005, 0], f)


def sabretache(mesh, fig, *, colour, lace, slings, centre, straps=3):
    """A cloth sabretache with a scalloped foot, laced round the edge, hung at the left hip on slings from the belt."""
    p, d = fig.outer_point(centre - 0.156, 1.16, 0.038)
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    w, h = 0.095, 0.12
    outline = [(-w / 2, h / 2), (w / 2, h / 2), (w / 2, -h / 2 + 0.02), (w / 4, -h / 2 + 0.006), (0, -h / 2),
               (-w / 4, -h / 2 + 0.006), (-w / 2, -h / 2 + 0.02)]
    pts = np.array([p + side * x + up * y for x, y in outline])
    v = np.concatenate([pts, [p]])
    m = len(pts)
    f = [(m, i, (i + 1) % m) for i in range(m)]
    mesh.add("sabretache", "cloth", colour, v + d * 0.001, f)
    lv, lf = tube(np.concatenate([pts, pts[:1]]) + d * 0.003, 0.0025, 5, cap=False)
    mesh.add("sabretache_lace", "bullion", lace, lv, lf)
    for phase in (0, math.pi):
        t = np.linspace(0, TAU, 36)
        cord = [p + d*.004 + side*.022*math.sin(u) + up*(.017*math.sin(2*u+phase)+.01*math.cos(u)) for u in t]
        mesh.add("sabretache_lace", "bullion", lace, *tube(cord, .0018, 6))
    for dx in np.linspace(-w / 2 + 0.01, w / 2 - 0.01, straps):
        top = p + side * dx + up * h / 2
        belt_pt, _ = fig.outer_point(centre, 1.16 + dx * 9, 0.012)
        sv, sf = tube(np.linspace(top, belt_pt, 6), 0.003, 6)
        mesh.add("sabretache_slings", "leather", slings, sv, sf)


# --- legs and feet -------------------------------------------------------------------------------------------------
def foot_shells(mesh, fig, pid, material, colour, *, z_hi, lift, extra=0.0):
    """Shells round both feet and legs from the floor to z_hi, following the body's own foot (a shoe, a boot)."""
    for side in (-1, 1):
        zs = np.r_[np.linspace(fig.floor, fig.ankle_z, 14, endpoint=False),
                   np.linspace(fig.ankle_z, z_hi, 1 + math.ceil((z_hi - fig.ankle_z) / 0.012))]
        sec = [ring(c, r + extra * max(0, min(1, (fig.ankle_z - z) / 0.025)), z)
               for c, r, z in fig.leg_sections(side, zs, lift, tuck=pid == "boots")]
        # A level welt and sole give the toe a footprint even where only a heel touches the floor.
        sole = sec[3].copy()
        sole[:, 2] = fig.floor
        sole[:, :2] += direction(angles(len(sole)))[:, :2] * 0.002
        mesh.add("sole", "leather", "#211913", *loft([sole, sole + [0, 0, 0.008]], cap_start=True, cap_end=True))
        mesh.add(pid, material, colour, *loft(sec[1:]))
        rim = sec[-1]
        mesh.add(pid + "_binding", "leather", "#38291f", *tube(np.vstack([rim, rim[0]]), 0.0022, 6, cap=False))


def boots(mesh, fig, *, colour, top_z):
    if any("::cuff." in name for name in fig.d.panels):
        top_z = min(top_z, fig.d.cloth[:, 2].min() + .021)
    foot_shells(mesh, fig, "boots", "leather", colour, z_hi=top_z, lift=0.006, extra=0.004)


def stockings(mesh, fig, *, colours, z_hi, stripes=12):
    """Close knit stockings striped down the leg, from above the knee to the foot."""
    for side in (-1, 1):
        zs = np.linspace(fig.ankle_z - 0.01, z_hi, 26)
        secs = [ring(c, r, z) for c, r, z in fig.leg_sections(side, zs, 0.0025, n=96)]
        per = 96 // stripes
        for k in range(stripes):
            cols = list(range(k * per, (k + 1) * per + 1))
            rows = [sec[[i % 96 for i in cols]] for sec in secs]
            v, f = loft(rows, closed=False)
            mesh.add(f"stockings_{k % len(colours)}", "cloth", colours[k % len(colours)], v, f)


def garters(mesh, fig):
    """The 44 mm strip folds in half and ties at the outside of the opposite-coloured knee band."""
    for side, colour in ((-1, "#2845a0"), (1, "#b92322")):
        pts = fig.d.cloth[fig.d.piece("cuff.L" if side > 0 else "cuff.R")]
        c = (pts.max(0)+pts.min(0))/2
        radius = np.linalg.norm(pts[:, :2]-c[:2], axis=1).max() + .002
        row = c + direction(angles(40))*radius
        mesh.add("garter_"+str(side), "cloth", colour, *band(row-[0,0,.011], row+[0,0,.011], .001))
        out = direction(side*1.2)
        knot = c + out*(radius+.005)
        for s in (-1, 1):
            loop = [knot + [side*.011*(1-math.cos(t)), s*.021*(1-math.cos(t)), .013*math.sin(t)]
                    for t in np.linspace(0, TAU, 20)]
            mesh.add("garter_"+str(side), "cloth", colour, *tube(loop, .006, 5))
            tail = [knot + [side*.012*u, s*.02*u, -.055*u] for u in np.linspace(0, 1, 6)]
            mesh.add("garter_"+str(side), "cloth", colour, *loft([[p-[0,.009,0], p+[0,.009,0]] for p in tail], closed=False))


def gaiters(mesh, fig, *, colour, buttons="#947e61"):
    # The calf cuff of these bloused trousers ends well below the anatomical knee.
    top = fig.d.cloth[:, 2].min() + 0.018
    for side in (-1, 1):
        zs = np.linspace(fig.ankle_z - 0.012, top, 13)
        rows = [ring(c, r, z) for c, r, z in fig.leg_sections(side, zs, 0.009, tuck=True)]
        mesh.add("gaiters", "cloth", colour, *loft(rows))
        seam = np.array([row[side * 9] for row in rows])
        mesh.add("gaiter_piping", "cloth", "#c9bea7", *tube(seam, 0.0016))
        for p in seam[1:11:2]:
            v, f = sphere(0.0038, 6, 10)
            mesh.add("gaiter_buttons", "brass", buttons, v + p + direction(side * 1.18) * 0.002, f)
        foot = rows[0]
        strap = [foot[12], foot[12] - [0, 0, 0.032], foot[-12] - [0, 0, 0.032], foot[-12]]
        mesh.add("instep", "leather", "#4f3928", *loft([[p - [0, .005, 0], p + [0, .005, 0]] for p in strap], closed=False))


def shoes(mesh, fig, *, colour):
    foot_shells(mesh, fig, "shoes", "leather", colour, z_hi=fig.ankle_z + 0.012, lift=0.004, extra=0.002)


# --- chest and shoulders -------------------------------------------------------------------------------------------
def aiguillette(mesh, fig, *, colour, side=-1):
    """Gold aiguillette cords from under the right shoulder strap, looping across the chest to the front, ending in
    metal tips."""
    sh = fig.shoulder(side)
    z_chest = sh[2] - 0.11
    th_front = side * 0.35
    end, _ = fig.outer_point(z_chest + 0.04, side * 0.15, 0.008)
    loops = []
    for k, sag in enumerate((0.06, 0.1, 0.14)):
        pts = []
        for s in np.linspace(0, 1, 20):
            z = sh[2] - 0.01 + (end[2] - sh[2]) * s - sag * math.sin(math.pi * s)
            th = side * (1.2 - 1.05 * s)
            q, _ = fig.outer_point(z, th, 0.008 + 0.002 * k)
            pts.append(q)
        loops.append(pts)
    for pts in loops:
        for dx in (-0.003, 0.003):
            v, f = tube(np.array(pts) + np.array([dx, 0, 0]), 0.0024, 6)
            mesh.add("aiguillette", "bullion", colour, v, f)
    tip_base, d = fig.outer_point(z_chest - 0.03, th_front, 0.01)
    for dx in (-0.006, 0.006):
        p = tip_base + np.array([dx, 0, 0])
        v, f = tube(np.linspace(end, p, 6), 0.0022, 6)
        mesh.add("aiguillette", "bullion", colour, v, f)
        v, f = cylinder(0.003, 0.03, 10, radius_top=0.0012)
        mesh.add("aiguillette_tips", "brass", "#d6b45a", v * np.array([1, 1, -1]) + p, f)


def epaulettes(mesh, fig, *, field, metal, fringe, crescent=True):
    """Epaulettes: a strap and a padded field of the facing cloth on each shoulder, a gold crescent and a bullion fringe
    hanging over the upper arm."""
    for side in (-1, 1):
        sh = fig.shoulder(side)
        out = np.array([side, 0.0, 0.0])
        fwd = np.array([0.0, -1.0, 0.0])
        up = np.array([0.0, 0.0, 1.0])
        centre = sh + up * 0.006 + out * 0.02
        v, f = sphere(1.0, 6, 20, squash=0.18)
        v *= np.array([0.046, 0.04, 0.046])
        mesh.add("epaulette_field", "cloth", field, v + centre, f)
        if crescent:
            t = np.linspace(-math.pi * 0.55, math.pi * 0.55, 18)
            pts = [centre + out * 0.04 * np.cos(a) * 1.0 + fwd * 0.04 * np.sin(a) for a in t]
            v, f = tube(pts, 0.006, 8)
            mesh.add("epaulette_crescent", "bullion", metal, v, f)
        strap = [centre - out * 0.025 + fwd * 0.0, centre - out * 0.075 + up * 0.004]
        v, f = tube(np.linspace(strap[0], strap[1], 5), 0.006, 6)
        mesh.add("epaulette_strap", "bullion", metal, v * np.array([1, 1, 1]), f)
        for a in np.linspace(-math.pi * 0.62, math.pi * 0.62, 34):
            top = centre + out * 0.043 * math.cos(a) + fwd * 0.043 * math.sin(a) - up * 0.004
            bottom = top + out * 0.012 * math.cos(a) - up * 0.065
            v, f = tube(np.linspace(top, bottom, 5), 0.0026, 6)
            mesh.add("epaulette_fringe", "bullion", fringe, v, f)


def shoulder_boards(mesh, fig, *, colour):
    for side in (-1, 1):
        sh = fig.shoulder(side)
        out = np.array([side, 0.0, 0.0])
        a = sh + np.array([0, 0, 0.004]) - out * 0.06
        b = sh + np.array([0, 0, 0.004])
        for dy in (-0.01, 0.0, 0.01):
            pts = [a + (b - a) * s + np.array([0, dy, 0.002 * math.sin(math.pi * s * 4)]) for s in np.linspace(0, 1, 10)]
            v, f = tube(pts, 0.0038, 6)
            mesh.add("shoulder_boards", "bullion", colour, v, f)


def medal(mesh, fig, pid, kind, colours, *, z, theta, size):
    """A medal, cross or breast star on the dressed chest at height z and angle theta."""
    p, d = fig.outer_point(z, theta, 0.004)
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    if kind == "star":
        pts = []
        for k in range(16):
            r = size if k % 2 == 0 else size * 0.45
            a = math.pi * k / 8
            pts.append([r * math.cos(a), 0.0, r * math.sin(a)])
        pts = np.array(pts)
        v = np.concatenate([pts, [[0, -0.003, 0]]])
        f = [(16, k, (k + 1) % 16) for k in range(16)]
        mesh.add(pid, "silver", colours[0], transform(v, p, side, -d, up), f)
        cv, cf = _disc(size * 0.32, 0.003, 16)
        _place(mesh, pid + "_centre", "enamel", colours[1], (cv, cf), p, side, up, d)
    elif kind == "cross":
        arms = []
        for a in (0, math.pi / 2, math.pi, 3 * math.pi / 2):
            arms += [(0.0, 0.0), (size * math.cos(a - 0.3), size * math.sin(a - 0.3)),
                     (size * math.cos(a + 0.3), size * math.sin(a + 0.3))]
        pts = np.array([[x, 0.0, y] for x, y in arms])
        f = [(3 * k, 3 * k + 1, 3 * k + 2) for k in range(4)]
        mesh.add(pid, "enamel", colours[0], transform(pts, p, side, -d, up), f)
    elif kind == "ribbons":
        w = size / len(colours)
        for k, col in enumerate(colours):
            bv, bf = box((w * 0.95, 0.004, size * 0.35))
            _place(mesh, f"{pid}_{k}", "cloth", col, (bv, bf), p + side * (k - (len(colours) - 1) / 2) * w, side, d, up)
    else:  # a round medal on a short ribbon
        bv, bf = box((size * 0.6, 0.003, size * 0.7))
        _place(mesh, pid + "_ribbon", "cloth", colours[1], (bv, bf), p + up * size * 0.6, side, d, up)
        cv, cf = _disc(size * 0.5, 0.003, 20)
        _place(mesh, pid, "brass", colours[0], (cv, cf), p - up * size * 0.2, side, up, d)


# --- inner layers and fur ------------------------------------------------------------------------------------------
def front_panel(mesh, fig, pid, material, colour, *, z_lo, z_hi, half_angle, lift, rows=12, buttoned=False):
    """A layer seen in a jacket's opening (a shirt front, a vest): a patch of the dressed surface's shape just inside
    the jacket, from z_lo to z_hi and half_angle either side of the front."""
    grid = []
    for z in np.linspace(z_lo, z_hi, rows):
        r = profile_body(fig, z)
        spread = half_angle
        if pid == "vest":
            spread += 1.22 * max(0, 1 - (z-z_lo)/.13)
        row = []
        for a in np.linspace(-spread, spread, 13):
            k = int(round(np.mod(a, TAU) / TAU * len(r))) % len(r)
            d = direction(a)
            row.append(np.array([fig.axis[0] + d[0] * (r[k] + lift), fig.axis[1] + d[1] * (r[k] + lift), z]))
        grid.append(row)
    g = np.array(grid).reshape(-1, 3)
    f = []
    for i in range(rows - 1):
        for j in range(12):
            a, b = i * 13 + j, (i + 1) * 13 + j
            f += [(a, b + 1, b), (a, a + 1, b + 1)]
    mesh.add(pid, material, colour, g, f)
    if buttoned:
        for i in np.linspace(2, rows-2, 5, dtype=int):
            v, faces = sphere(.004, 6, 10)
            mesh.add("vest_buttons", "brass", "#c9a24a", v + grid[i][6] + [0, -.003, 0], faces)


def profile_body(fig, z):
    from geometry import profile
    b = fig.d.body
    sel = b[np.abs(b[:, 2] - z) < 0.01]
    off = np.abs(sel[:, 0] - fig.axis[0])
    order = np.sort(off)
    limit = order[-1]
    for a, c in zip(order[:-1], order[1:]):
        if c - a > 0.03:
            limit = a
            break
    return profile(sel[off <= limit + 1e-9], fig.axis, z, 0.01, n=96)


def fur_mantle(mesh, fig, pid, colour, *, z_lo, theta_lo, theta_hi, lift, collar=True, flare=0.05, pile=0.02):
    """Fur over the shoulders and down the back to `z_lo`, between two angles (a half-circle cloak from the neck):
    a shell outside the dressed surface; the stage gives it its hair."""
    rows = []
    zs = np.linspace(fig.neck_z - 0.02, z_lo, 18)
    for i, z in enumerate(zs):
        r = fig.outer(z, n=96)
        spread = lift + 0.006 + flare * (i / (len(zs) - 1)) ** 1.5
        row = []
        for a in np.linspace(theta_lo, theta_hi, 41):
            k = int(round(np.mod(a, TAU) / TAU * 96)) % 96
            d = direction(a)
            row.append(np.array([fig.axis[0] + d[0] * (r[k] + spread), fig.axis[1] + d[1] * (r[k] + spread), z]))
        rows.append(row)
    g = np.array(rows).reshape(-1, 3)
    f = []
    for i in range(len(zs) - 1):
        for j in range(40):
            a, b = i * 41 + j, (i + 1) * 41 + j
            f += [(a, b + 1, b), (a, a + 1, b + 1)]
    mesh.add(pid, "fur", colour, g, f, pile=pile)
    if collar:
        c = np.array([fig.axis[0], fig.axis[1], fig.neck_z - 0.01])
        r = fig.outer(fig.neck_z - 0.03, n=96) + lift + 0.02
        pts = [np.array([c[0], c[1], c[2]]) + direction(a) * r[int(round(np.mod(a, TAU) / TAU * 96)) % 96]
               for a in np.linspace(theta_lo, theta_hi, 30)]
        v, f = tube(pts, 0.018, 10)
        mesh.add(pid, "fur", colour, v, f)


def pelt(mesh, fig, *, colour, head_colour):
    """A grey wolf pelt laid round the shoulders and over the upper back, one side hanging down the left front with the
    stuffed head at its end, snout down."""
    # the pelt wrapped round the neck and shoulders: a thick roll of fur, lowest at the back
    c = np.array([fig.axis[0], fig.axis[1], fig.neck_z - 0.03])
    r = fig.outer(fig.neck_z - 0.04, n=96)
    roll = []
    for a in np.linspace(0.45, TAU - 0.45, 40):
        k = int(round(np.mod(a, TAU) / TAU * 96)) % 96
        dip = 0.025 * (1 - math.cos(a)) / 2
        roll.append(np.array([c[0], c[1], c[2] - dip]) + direction(a) * (r[k] + 0.018))
    v, f = tube(roll, 0.03, 14)
    mesh.add("pelt", "fur", colour, v, f)
    end_z = fig.waist_z + 0.04
    fur_strip(mesh, fig, "pelt", colour, from_side=1, to_theta=0.32, to_z=end_z, width=0.085, thickness=0.016, lift=0.006)
    animal_head(mesh, fig, end_z, .32, head_colour)

    # Age-2 pelt cut, round 001. The first part of the hide lies across
    # the shoulder. Hang the rest down the back, including both hind flaps.
    length, width = .52 * fig.stature, .24 * fig.stature
    stations = [.42, .62, .70, .76, .82, .95, 1.]
    half_widths = [.37, .40, .58, .60, .36, .20, .05]
    u = np.linspace(-1., 1., 25)
    rows = []
    rear = roll[len(roll)//2][1]
    points = np.vstack((fig.d.body, fig.d.cloth))
    for s in np.union1d(stations, np.linspace(.42, 1., 26)):
        z = fig.neck_z - .052 - (s - .42) * length
        x = u * width * np.interp(s, stations, half_widths)
        # A free hanging panel clears the dressed back without following it
        # inward again at the waist. Fold the loose edges around the sides.
        band = points[(np.abs(points[:, 2]-z) < .012) & (np.abs(points[:, 0]-fig.axis[0]) < .13)]
        rear = max(rear, band[:, 1].max() + .012)
        y = rear - 1.7*x*x + .005*np.cos(85*x + s*3)
        rows.append(np.column_stack((fig.axis[0]+x, y, np.full(len(x), z))))
    mesh.add("pelt_back", "fur", colour, *loft(rows, closed=False), pile=.016)
    # The two tail halves form a tapered tube. Seat its first ring under the fur.
    t = np.linspace(0., 1., 21)
    root = rows[-1][len(u)//2]
    tail = root + np.column_stack((.018*np.sin(4*t), .012*t, -.45*length*t))
    mesh.add("pelt_tail", "fur", head_colour, *tube(tail, width*(.06-.04*t)*2/math.pi, 10), pile=.014)


def animal_head(mesh, fig, height, angle, head_colour):
    """Stuffed head on the chest or at the left shoulder of the faux fur cloak."""
    p, d = fig.outer_point(height, angle, .052)
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    v, f = sphere(1.0, 10, 16)
    v *= np.array([0.038, 0.032, 0.042])
    _place(mesh, "pelt_head", "fur", head_colour, (v, f), p, side, d, up)
    muzzle = p - up*.02 + d*.047
    v, f = sphere(1, 8, 12)
    _place(mesh, "muzzle", "cloth", "#bfaa89", (v * [.024, .024, .017], f), muzzle, side, d, up)
    v, f = sphere(.009, 6, 10)
    mesh.add("pelt_nose", "leather", "#1a1714", v + muzzle + d*.022, f)
    for s_ in (-1, 1):
        ear = p + up * 0.035 + side * s_ * 0.027
        v, f = cylinder(0.017, 0.035, 8, radius_top=0.002)
        mesh.add("pelt_head", "fur", head_colour, v + ear, f)
        v, f = sphere(.0055, 6, 10)
        mesh.add("pelt_eyes", "enamel", "#241712", v + p + side*s_*.019 + d*.036 + up*.006, f)
    mesh.parts["pelt_head"]["pile"] = .009


def lacing(mesh, drape, pattern):
    """Finish the Viking tunic on the settled cut. Slits are visual insets only."""
    for piece in pattern["pieces"]:
        name = piece["id"]
        if name not in ("tunic::front", "tunic::back", "front", "back"):
            continue
        instance = next(k for k in drape.panels if k == name or k.startswith(name + "."))
        lo, hi = drape.panels[instance]
        host = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
        maps = _board_maps(drape, piece, instance)
        pairs = []
        for mark in piece.get("internal", []):
            # The group label is only on the first of the four drawn circles.
            if name.endswith("front") and mark.get("kind") == "draw" and mark.get("closed"):
                pair = []
                for board in maps:
                    ring = board(mark["pts"])
                    pair.append(ring[:-1].mean(0))
                    xyz, n = _map_flat(drape, host, ring)
                    mesh.add("eyelets", "brass", "#b69b60", *tube(xyz + n*.004, .0011, 6, cap=False))
                pairs.append(pair)
            if mark.get("kind") != "cut" or len(mark["pts"]) != 2:
                continue
            for board in maps:
                a, b = board(mark["pts"])
                if b[1] < a[1]:  # neck slit lies on the fold, so it occurs only once
                    binding = np.array([a+[-.018, 0], a+[.018, 0], b+[.016, -.005], b+[-.016, -.005]])
                    _clip_strip(mesh, drape, host, binding, "leather_placket", "#613d28", .0016)
                    opening = np.array([a+[-.005, 0], a+[.005, 0], b])
                    _clip_strip(mesh, drape, host, opening, "neck_slit", "#27190f", .0024)
                    break
                opening = np.array([a+[-.005, 0], a+[.005, 0], b])
                _clip_strip(mesh, drape, host, opening, "hem_slit", "#4a3628", .0008)
                for edge in opening[:2]:
                    xyz, n = _map_flat(drape, host, np.linspace(edge, b, 32))
                    mesh.add("tab_edges", "leather", "#68452d", *tube(xyz + n*.0016, .0011, 6))
        # Trace each crossover on the cloth so the diagonal does not cut through a fold.
        if not pairs:
            continue
        if len(pairs) != 4 or len(maps) != 2:
            raise ValueError("expected four paired eyelets on the folded Viking front")
        for side in range(2):
            points = [pair[(i+side) % 2] for i, pair in enumerate(pairs)]
            line = []
            for i, (a, b) in enumerate(zip(points, points[1:])):
                xyz, n = _map_flat(drape, host, np.linspace(a, b, 13))
                height = .004 + (.002 + .003*((i+side) % 2))*np.sin(np.linspace(0, math.pi, len(xyz)))
                line.extend((xyz + n*height[:, None])[1 if i else 0:])
            mesh.add("neck_tie", "leather", "#af8154", *tube(line, .0015, 6))


def prussian_facings(mesh, drape, pattern, colours):
    """Place the four unsimulated Waffenrock pieces on their sewn hosts."""
    pieces = {p["id"].removeprefix("tunic::"): p for p in pattern["pieces"]}
    flap, strap = pieces["cuff_flap"], pieces["shoulder_strap"]
    sleeve, front, back = pieces["sleeve"], pieces["front"], pieces["back"]
    colours = colours or {}
    red = colours.get("__trims", {}).get("soutache", "#c8322e")

    def panel(piece, suffix="", half=0):
        key = piece["id"] + suffix
        lo, hi = drape.panels[key]
        host = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
        board = _board_maps(drape, piece, key)[half]
        return lambda pts: _map_flat(drape, host, board(pts))

    def finish(piece, rows, surface):
        name = piece["id"].split("::")[-1]
        green = colours.get(piece["cut"].get("material"), "#2f4636")
        # Raise the cloth above the horizontal cuff piping. Follow the same
        # curved surface for the outline braid and the centres of the buttons.
        xyz, n = surface(np.vstack(rows))
        lift = .0035 if piece is flap else .002
        v, f = loft((xyz + lift*n).reshape(len(rows), -1, 3), closed=False)
        # Join the perimeter to the sleeve or shoulder. Leave the braid and
        # buttons on the outward surface even when the cut is mirrored.
        grid = np.arange(len(v)).reshape(len(rows), -1)
        edge = np.r_[grid[0, :-1], grid[:-1, -1], grid[-1, :0:-1], grid[:0:-1, 0]]
        inside = np.arange(len(v), len(v) + len(edge))
        wall = np.stack([inside, np.roll(inside, -1), np.roll(edge, -1), edge], axis=1)
        v = np.vstack([v, xyz[edge]])
        a, b, c = v[f].transpose(1, 0, 2)
        reverse = (np.cross(b-a, c-a) * n[f[:, 0]]).sum() < 0
        f = np.vstack([f, wall[:, :3], wall[:, [0, 2, 3]]])
        if reverse:
            f = f[:, ::-1]
        mesh.add(name, "cloth", green, v, f)
        for line in piece["decor"]:
            xyz, n = surface(np.asarray(line["pts"]))
            mesh.add(name + "_piping", "cloth", red, *tube(xyz + (lift+.001)*n, line["width_mm"]/2000, 6))
        for mark in piece["internal"]:
            circle = np.asarray(mark["pts"][:-1])
            centre = circle.mean(0)
            radius = np.linalg.norm(circle[0] - centre) / 1000
            xyz, n = surface(centre[None, :])
            up = n[0]
            axis = np.cross([1, 0, 0] if abs(up[0]) < .9 else [0, 1, 0], up)
            axis /= np.linalg.norm(axis)
            _place(mesh, name + "_buttons", "brass", "#c9a24a", sphere(radius, 6, 12, squash=.55),
                   xyz[0] + (lift+.0025)*up, axis, np.cross(up, axis), up)

    # The sleeve's centre mark starts 4 mm up from the hem and ends at the flap top.
    mark = next(m for m in sleeve["internal"] if "Brandenburg" in m.get("label", ""))
    width, height = flap["vertices"]["tr"]
    origin = np.asarray(mark["pts"][-1]) - [width/2, height]
    rectangle = [np.linspace([0, y], [width, y], 11) for y in np.linspace(0, height, 23)]
    length, middle = strap["vertices"]["tip"]
    pointed = [np.linspace([0, y], [length-abs(y-middle), y], 23) for y in np.linspace(0, 2*middle, 11)]

    def shoulder(piece, project):
        tip = np.asarray(piece["vertices"]["tip"])
        along = piece["vertices"]["snp"] - tip
        along /= np.linalg.norm(along)
        inward = np.array([along[1], -along[0]]) * np.sign(along[0])
        return lambda pts: project(tip + pts[:, :1]*along + np.abs(pts[:, 1:]-middle)*inward)

    for half, suffix in enumerate((".R", ".L")):
        arm = panel(sleeve, suffix)
        finish(flap, rectangle, lambda pts: arm(pts + origin))
        # Span the welded shoulder seam. Each half follows its own cut on the
        # board, from the sleeve tip towards the side neck point.
        fore = shoulder(front, panel(front, suffix))
        rear = shoulder(back, panel(back, half=half))

        def across(points):
            xyz, n = np.empty((2, len(points), 3))
            for mask, project in ((points[:, 1] <= middle, fore), (points[:, 1] > middle, rear)):
                if mask.any():
                    xyz[mask], n[mask] = project(points[mask])
            return xyz, n

        finish(strap, pointed, across)


def frills(mesh, fig, colour, *, collar=True, wrists=True):
    """Gathered trim flares from a fitted band at the neck and the open ends of the sleeves."""
    def ruffle(origin, axis, r, length, count):
        axis = axis / np.linalg.norm(axis)
        x = np.cross(axis, [0., 1., 0.])
        x /= np.linalg.norm(x)
        y = np.cross(axis, x)
        t = angles(count * 8)
        rad = np.outer(np.cos(t), x) + np.outer(np.sin(t), y)
        rows = []
        for u in [-.55, 0, .25, .55, .8, 1]:
            w = max(u, 0)
            radius = r + length * w * (.56 + .24*np.sin(count*t + .6*w))
            h = length * (u + w*w*.11*np.cos(count*t))
            rows.append(origin + rad * radius[:, None] + np.outer(h, axis))
        mesh.add("gathered_frill", "cloth", colour, *loft(rows))
        mesh.add("frill_edge", "cloth", colour, *tube(np.vstack([rows[-1], rows[-1][0]]), .0009, 4, cap=False))

    if collar:
        neck = fig.d.body
        section = neck[(np.abs(neck[:, 2]-fig.neck_z) < .006) & (np.abs(neck[:, 0]-fig.axis[0]) < .075)]
        centre = (section.min(0) + section.max(0))/2
        ruffle(centre - [0, 0, .025], np.array([0., 0., 1.]), np.ptp(section[:, :2], axis=0).max()/2+.004, .024, 27)
    if wrists:
        for side in (-1, 1):
            idx = fig.d.piece("sleeve_lower.L" if side == 1 else "sleeve_lower.R")
            if not len(idx):
                continue
            sleeve = fig.d.cloth[idx]
            axis = np.array([side*.53, .05, -.85])
            depth = sleeve @ axis
            rim = sleeve[depth > depth.max()-.015]
            centre = (rim.min(0) + rim.max(0))/2
            centre += axis * (depth.max() - centre @ axis)
            ruffle(centre, axis, .031*fig.stature, .029*fig.stature, 14)


def bow(mesh, fig, *, colour, centre):
    """Folded ribbons open out from the pinched centre and return behind the knot."""
    p, d = fig.outer_point(centre, 0.0, 0.028)
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    for s in (-1, 1):
        rows = []
        for a in np.linspace(0, TAU, 36):
            u = .5 - .5*math.cos(a)
            rows.append([p + side*s*(.006 + .083*u - .004*t*t)
                         + up*(.013*u + t*(.011 + .025*u))
                         + d*(.016*math.sin(a) + .006*math.cos(5*t)*(1-.65*u)) for t in np.linspace(-1, 1, 13)])
        mesh.add("bow", "cloth", colour, *loft(rows, closed=False))
        tail = []
        for u in np.linspace(0, 1, 16):
            z = centre - (.12 + .015*s)*u
            q, _ = fig.outer_point(z, s*(.025+.28*u), .009)
            q[1] = min(q[1], p[1]+.01)
            tail.append([q + side*t*(.012+.009*u) + d*.004*math.sin(4*t+3*u)
                         - up*.015*u**9*abs(t) for t in np.linspace(-1, 1, 9)])
        mesh.add("bow", "cloth", colour, *loft(tail, closed=False))
    v, f = sphere(1, 10, 16)
    mesh.add("bow", "cloth", colour, v*[.017, .015, .021] + p + d*.005, f)


def bracer(mesh, fig, *, colour, side=1):
    """A dark metal bracer on the forearm (side +1 the wearer's left)."""
    c = fig.d.body
    arm = c[(c[:, 0] - fig.axis[0])*side > 0.18]
    if not len(arm):
        return
    # The metal finish is a tapered cuff, with its rims perpendicular to the forearm.
    centres = []
    for z in fig.floor + fig.stature*np.array([.515, .595]):
        s = arm[np.abs(arm[:, 2] - z) < .016]
        centres.append(np.r_[(s[:, :2].min(0)+s[:, :2].max(0))/2, z])
    axis = centres[1]-centres[0]
    axis /= np.linalg.norm(axis)
    x = np.cross([0, 1, 0], axis)
    x /= np.linalg.norm(x)
    y = np.cross(axis, x)
    t = angles(32)
    radial = np.outer(np.sin(t), x)-np.outer(np.cos(t), y)
    rings_ = [centre + radial*(.026+.006*u) for u, centre in zip(np.linspace(0, 1, 9), np.linspace(*centres, 9))]
    if len(rings_) >= 2:
        v, f = loft(rings_, closed=True)
        mesh.add("bracer", "iron", colour, v, f)
        for rim in (rings_[0], rings_[-1]):
            mesh.add("bracer_binding", "leather", "#462613", *tube(np.vstack([rim, rim[0]]), .004, 6))
        for k in (-1, 1):
            line = [row[-side*8 + k*2*(-1)**i] for i, row in enumerate(rings_)]
            mesh.add("bracer_ties", "leather", "#462613", *tube(line, .0022))


def fur_strip(mesh, fig, pid, colour, *, from_side, to_theta, to_z, width=0.045, thickness=0.012, lift=0.008):
    """A thick band of fur from over one shoulder down across the front (the fur edge of a pelisse worn slung over
    that shoulder): a flat solid along the dressed surface; the stage gives it its hair."""
    sh = fig.shoulder(from_side)
    th0 = math.atan2(sh[0] - fig.axis[0], -(sh[1] - fig.axis[1])) - from_side * 0.25
    z0 = sh[2] - 0.01
    rows = []
    for s in np.linspace(0.0, 1.0, 24):
        z = z0 + (to_z - z0) * s
        th = th0 + (to_theta - th0) * s
        inner, d = fig.outer_point(z, th, lift)
        outer = inner + d * thickness
        rows.append((inner, outer))
    verts, faces = [], []
    for k, (inner, outer) in enumerate(rows):
        nxt = rows[min(k + 1, len(rows) - 1)][0] - rows[max(k - 1, 0)][0]
        nxt = nxt / max(np.linalg.norm(nxt), 1e-9)
        out = outer - inner
        out = out / max(np.linalg.norm(out), 1e-9)
        w = np.cross(out, nxt)
        w = w / max(np.linalg.norm(w), 1e-9) * width / 2
        verts += [inner - w, inner + w, outer + w, outer - w]
    n = len(rows)
    for k in range(n - 1):
        a, b = 4 * k, 4 * (k + 1)
        for i in range(4):
            j = (i + 1) % 4
            faces += [(a + i, b + i, b + j), (a + i, b + j, a + j)]
    faces += [(0, 1, 2), (0, 2, 3), (4 * (n - 1), 4 * (n - 1) + 2, 4 * (n - 1) + 1), (4 * (n - 1), 4 * (n - 1) + 3, 4 * (n - 1) + 2)]
    # The path goes down the chest. Reverse the winding so the pile grows
    # out of the exposed face instead of into the band.
    mesh.add(pid, "fur", colour, verts, np.asarray(faces)[:, ::-1])


def slung_pelisse(mesh, fig, *, cloth, fur, braid, side=1):
    """A hussar's pelisse worn slung over one shoulder (side +1 the wearer's left): its body hanging over that shoulder
    and down the back to the hip, fur along its front edge and round its collar, a few rows of braid showing."""
    z_top = fig.neck_z - 0.025
    z_bot = fig.waist_z - 0.08
    lo, hi = (0.55, 2.7) if side > 0 else (TAU - 2.7, TAU - 0.55)
    rows = []
    zs = np.linspace(z_top, z_bot, 16)
    for i, z in enumerate(zs):
        r = fig.outer(z, n=96)
        lift = 0.022 + 0.02 * (i / (len(zs) - 1))
        row = []
        for a in np.linspace(lo, hi, 33):
            k = int(round(np.mod(a, TAU) / TAU * 96)) % 96
            d = direction(a)
            row.append(np.array([fig.axis[0] + d[0] * (r[k] + lift), fig.axis[1] + d[1] * (r[k] + lift), z]))
        rows.append(row)
    g = np.array(rows)
    v = g.reshape(-1, 3)
    f = []
    for i in range(len(zs) - 1):
        for j in range(32):
            a, b = i * 33 + j, (i + 1) * 33 + j
            f += [(a, b + 1, b), (a, a + 1, b + 1)]
    mesh.add("slung_pelisse", "cloth", cloth, v, f)
    edge = g[:, 0 if side > 0 else -1]
    fv, ff = tube(edge, 0.016, 10)
    mesh.add("slung_pelisse_fur", "fur", fur, fv, ff)
    collar = g[0]
    cv, cf = tube(collar, 0.016, 10)
    mesh.add("slung_pelisse_fur", "fur", fur, cv, cf)
    hem = g[-1]
    hv, hf = tube(hem, 0.012, 8)
    mesh.add("slung_pelisse_fur", "fur", fur, hv, hf)
    for i in range(2, 11, 2):
        row = g[i, 1:9] + np.array([0, 0, 0])
        bv, bf = tube(row, 0.003, 5)
        mesh.add("slung_pelisse_braid", "bullion", braid, bv, bf)


FUR_COLOURS = {"brown fur": "#6e4f35", "black fur": "#1c1917", "dark brown fur": "#3f2b1f", "grey fur": "#8d8579"}


def _inside(points, poly):
    """Even-odd point-in-polygon for many points."""
    x, y = points[:, 0], points[:, 1]
    res = np.zeros(len(points), dtype=bool)
    j = len(poly) - 1
    for i in range(len(poly)):
        xi, yi = poly[i]
        xj, yj = poly[j]
        cross = ((yi > y) != (yj > y)) & (x < (xj - xi) * (y - yi) / np.where(yj - yi == 0, 1e-30, yj - yi) + xi)
        res ^= cross
        j = i
    return res


def applied_fur(mesh, drape, lift=0.0025):
    """Every applied fur strip (a fur collar, front edges, cuffs, a hem band) as fur over exactly the host cloth it
    covers: the host's settled triangles inside the strip's outline, lifted along their normals."""
    faces = drape.faces
    normals = np.zeros_like(drape.cloth)
    tri = drape.cloth[faces]
    n = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
    for k in range(3):
        np.add.at(normals, faces[:, k], n)
    normals /= np.maximum(np.linalg.norm(normals, axis=1, keepdims=True), 1e-12)
    count = 0
    for patch in drape.patches:
        cloth = patch.get("cloth", "")
        if "fur" not in cloth or patch["instance"] not in drape.panels:
            continue
        lo, hi = drape.panels[patch["instance"]]
        poly = np.asarray(patch["outline"], dtype=np.float64).reshape(-1, 2)
        host = faces[(faces[:, 0] >= lo) & (faces[:, 0] < hi)]
        centroids = drape.flat[host].mean(axis=1)
        keep = host[_inside(centroids, poly)]
        if not len(keep):
            continue
        used, local = np.unique(keep, return_inverse=True)
        verts = drape.cloth[used] + normals[used] * lift
        mesh.add(f"fur_{cloth.replace(' ', '_')}", "fur", FUR_COLOURS.get(cloth, "#5b4330"), verts, local.reshape(-1, 3))
        count += len(keep)
    return count


def _kind_of(cloth):
    low = cloth.lower()
    if "lace" in low or "brocade" in low or "bullion" in low:
        return "bullion"
    if "leather" in low:
        return "leather"
    if "fur" in low:
        return "fur"
    return "cloth"


def _map_flat(drape, host, points):
    """Each 2D board point to the settled cloth: barycentric in the host triangle containing it (or the nearest),
    with the interpolated vertex normal."""
    from geometry import TAU as _unused  # noqa: F401
    tri2 = drape.flat[host]                       # (T, 3, 2)
    a, b, c = tri2[:, 0], tri2[:, 1], tri2[:, 2]
    v0, v1 = b - a, c - a
    den = v0[:, 0] * v1[:, 1] - v0[:, 1] * v1[:, 0]
    den = np.where(np.abs(den) < 1e-14, 1e-14, den)
    out_p, out_n = [], []
    normals = drape.vertex_normals()
    for p in points:
        w = p - a
        l1 = (w[:, 0] * v1[:, 1] - w[:, 1] * v1[:, 0]) / den
        l2 = (v0[:, 0] * w[:, 1] - v0[:, 1] * w[:, 0]) / den
        l0 = 1 - l1 - l2
        worst = np.minimum(np.minimum(l0, l1), l2)
        k = int(np.argmax(worst))
        bary = np.clip(np.array([l0[k], l1[k], l2[k]]), 0.0, None)
        bary /= bary.sum()
        idx = host[k]
        out_p.append(bary @ drape.cloth[idx])
        n = bary @ normals[idx]
        out_n.append(n / max(np.linalg.norm(n), 1e-12))
    return np.array(out_p), np.array(out_n)


def _resample(poly, step):
    pts = []
    for i in range(len(poly)):
        p, q = poly[i], poly[(i + 1) % len(poly)]
        n = max(1, int(np.ceil(np.linalg.norm(q - p) / step)))
        for t in range(n):
            pts.append(p + (q - p) * t / n)
    return np.array(pts)


def _clip_strip(mesh, drape, host, poly, label, colour, lift):
    """Intersect a convex patch with the actual triangles on the cutting table.

    Carry the clipped polygons on those same faces. A long belt no longer stretches past
    a side seam or collapses thousands of off-panel samples onto the same edge.
    """
    lo, hi = poly.min(0), poly.max(0)
    flat = drape.flat[host]
    keep = ((flat.min(1) <= hi) & (flat.max(1) >= lo)).all(1)
    normals = drape.vertex_normals()
    vertices, faces, seen = [], [], {}
    for tri in host[keep]:
        xy = drape.flat[tri]
        mat = (xy[1:] - xy[0]).T
        if abs(np.linalg.det(mat)) < 1e-14:
            continue
        uv = (poly - xy[0]) @ np.linalg.inv(mat).T
        pts = np.column_stack((1 - uv.sum(1), uv))
        for k in range(3):
            out = []
            prev = pts[-1]
            for p in pts:
                if (prev[k] < 0) != (p[k] < 0):
                    out.append(prev + (p - prev) * (prev[k] / (prev[k] - p[k])))
                if p[k] >= 0:
                    out.append(p)
                prev = p
            pts = out
            if len(pts) < 3:
                break
        if len(pts) < 3:
            continue
        ids = []
        for weights in pts:
            key = tuple(np.rint((weights @ xy) * 1e7))
            if key not in seen:
                n = weights @ normals[tri]
                seen[key] = len(vertices)
                vertices.append(weights @ drape.cloth[tri] + n * (lift / max(np.linalg.norm(n), 1e-12)))
            ids.append(seen[key])
        for i in range(1, len(ids) - 1):
            a, b, c = ids[0], ids[i], ids[i + 1]
            if len({a, b, c}) == 3:
                v, w = pts[i] - pts[0], pts[i + 1] - pts[0]
                faces.append((a, b, c) if v[1] * w[2] > v[2] * w[1] else (a, c, b))
    if faces:
        mesh.add("applied_" + label.replace(" ", "_"), _kind_of(label), colour, vertices, faces)
    return bool(faces)


def applied_overlays(mesh, drape, colours, lift=0.0026, step=0.003, grid=0.004):
    """Every applied piece that is not fur (stripes, panes, lace and braid bands, facings, false pockets) as its own
    smooth-edged layer on the settled host cloth: the strip's outline and a grid inside it, each point placed on the
    host by its barycentric position on the flat cut, triangulated flat and kept inside the outline. The host's own
    colouring is per triangle, so a strip's edge there is stepped; this layer follows the outline itself."""
    from scipy.spatial import Delaunay
    faces = drape.faces
    covered = []
    for n_patch, patch in enumerate(drape.patches):
        cloth = patch.get("cloth", "")
        if "fur" in cloth or patch["instance"] not in drape.panels:
            continue
        label = cloth
        if " / " in cloth:
            right, left = cloth.split(" / ", 1)
            label = left if patch["instance"].endswith(".L") else right
        colour = colours.get(label)
        if not colour:
            continue
        lo, hi = drape.panels[patch["instance"]]
        host = faces[(faces[:, 0] >= lo) & (faces[:, 0] < hi)]
        poly = np.asarray(patch["outline"], dtype=np.float64).reshape(-1, 2)
        if len(poly) < 3 or not len(host):
            continue
        # stage-outfit-patterns uses a four-metre rectangle to mark every host of a
        # separate belt or sash. The fitted band already wraps those layers as one.
        if np.ptp(poly, axis=0).max() > 3.9 and ("belt" in mesh.parts or "brocade_belt" in mesh.parts):
            covered.append(n_patch)
            continue
        if "parade_belt" in mesh.parts and label in ("gold lace", "silver lace") and np.ptp(poly[:, 0]) >= .45:
            covered.append(n_patch)
            continue
        delta = np.roll(poly, -1, axis=0) - poly
        after = np.roll(delta, -1, axis=0)
        turns = delta[:, 0] * after[:, 1] - delta[:, 1] * after[:, 0]
        if turns.min() >= -1e-12 or turns.max() <= 1e-12:
            if _clip_strip(mesh, drape, host, poly, label, colour, lift):
                covered.append(n_patch)
            continue
        rim = _resample(poly, step)
        lo2, hi2 = poly.min(0), poly.max(0)
        gx, gy = np.meshgrid(np.arange(lo2[0] + grid / 2, hi2[0], grid), np.arange(lo2[1] + grid / 2, hi2[1], grid))
        inner = np.stack([gx.ravel(), gy.ravel()], 1)
        inner = inner[_inside(inner, poly)] if len(inner) else inner
        if len(inner):
            d = np.min(np.linalg.norm(inner[:, None, :] - rim[None, :, :], axis=2), axis=1)
            inner = inner[d > grid * 0.45]
        pts = np.concatenate([rim, inner]) if len(inner) else rim
        try:
            tri = Delaunay(pts).simplices
        except Exception:  # noqa: BLE001  (a degenerate outline: skip the strip, the host colouring stays)
            continue
        cent = pts[tri].mean(axis=1)
        tri = tri[_inside(cent, poly)]
        if not len(tri):
            continue
        p3, n3 = _map_flat(drape, host, pts)
        # braid and lace sit over the facings they edge
        verts = p3 + n3 * (lift + (0.0008 if _kind_of(label) == "bullion" else 0.0))
        # keep each triangle's winding facing out (its normal along the cloth's)
        a, b, c = verts[tri[:, 0]], verts[tri[:, 1]], verts[tri[:, 2]]
        flip = np.einsum("ij,ij->i", np.cross(b - a, c - a), n3[tri].mean(axis=1)) < 0
        tri[flip] = tri[flip][:, ::-1]
        mesh.add(f"applied_{label.replace(' ', '_')}", _kind_of(label), colour, verts, tri)
        covered.append(n_patch)
    return covered


def overlay_polygon(mesh, drape, instance, poly, pid, material, colour, lift, step=0.002, grid=0.003, puff=0.0):
    """A polygon given on the flat cut (board coordinates, metres) laid on the settled host instance as a smooth layer
    `lift` proud of the cloth (and `puff` more at its middle)."""
    from scipy.spatial import Delaunay
    lo, hi = drape.panels[instance]
    faces = drape.faces
    host = faces[(faces[:, 0] >= lo) & (faces[:, 0] < hi)]
    if len(poly) < 3 or not len(host):
        return False
    rim = _resample(poly, step)
    lo2, hi2 = poly.min(0), poly.max(0)
    gx, gy = np.meshgrid(np.arange(lo2[0] + grid / 2, hi2[0], grid), np.arange(lo2[1] + grid / 2, hi2[1], grid))
    inner = np.stack([gx.ravel(), gy.ravel()], 1)
    inner = inner[_inside(inner, poly)] if len(inner) else inner
    if len(inner):
        dist = np.min(np.linalg.norm(inner[:, None, :] - rim[None, :, :], axis=2), axis=1)
        inner, dist = inner[dist > grid * 0.45], dist[dist > grid * 0.45]
    pts = np.concatenate([rim, inner]) if len(inner) else rim
    depth = np.concatenate([np.zeros(len(rim)), dist / max(dist.max(), 1e-9)]) if len(inner) else np.zeros(len(rim))
    try:
        tri = Delaunay(pts).simplices
    except Exception:  # noqa: BLE001  (a degenerate outline: nothing to lay)
        return False
    tri = tri[_inside(pts[tri].mean(axis=1), poly)]
    if not len(tri):
        return False
    p3, n3 = _map_flat(drape, host, pts)
    verts = p3 + n3 * (lift + puff * np.sqrt(depth))[:, None]
    a, b, c = verts[tri[:, 0]], verts[tri[:, 1]], verts[tri[:, 2]]
    flip = np.einsum("ij,ij->i", np.cross(b - a, c - a), n3[tri].mean(axis=1)) < 0
    tri[flip] = tri[flip][:, ::-1]
    mesh.add(pid, material, colour, verts, tri)
    return True


def _piece_to_board(drape, piece, instance):
    """The map from a piece's own frame (mm) to the flat cut of one of its instances (m): a translation, after mirroring x
    for a `.L` instance, found by matching the piece's corners to the instance's flat points."""
    lo, hi = drape.panels[instance]
    flat = drape.flat[lo:hi]
    corners = np.array(list(piece["vertices"].values()), dtype=np.float64) / 1000.0
    mirror = instance.endswith(".L")
    if mirror:
        corners = corners * np.array([-1.0, 1.0])
    offset = flat.min(0) - corners.min(0)
    for _ in range(3):
        moved = corners + offset
        near = flat[np.argmin(np.linalg.norm(moved[:, None, :] - flat[None, :, :], axis=2), axis=1)]
        offset = offset + np.median(near - moved, axis=0)
    return lambda pts: (np.asarray(pts, dtype=np.float64) / 1000.0) * (np.array([-1.0, 1.0]) if mirror else 1.0) + offset


def slashes(mesh, drape, pattern, underlay, lift=0.0034, puff=0.004):
    """The slashes cut in a piece (a closed lens mark around a cut line) as openings showing the underlay puffing
    through: each lens laid on the draped piece in the underlay's colour, a little proud at its middle. `underlay` maps a
    piece id (as packed, `doublet::front`) to its colour, or to (right, left) for a pair cut in two cloths."""
    count = 0
    # a garment draped alone packs its pieces without the garment's prefix (`sleeve_lower`, not `dress::sleeve_lower`)
    by_name = {**underlay, **{k.split("::")[-1]: v for k, v in underlay.items()}}
    for piece in pattern["pieces"]:
        colour = by_name.get(piece["id"])
        if not colour:
            continue
        marks = piece.get("internal", [])
        cuts = [np.asarray(m["pts"], dtype=np.float64) for m in marks if m.get("kind") == "cut" and len(m.get("pts", [])) == 2]
        lenses = [np.asarray(m["pts"], dtype=np.float64) for m in marks
                  if m.get("kind") == "draw" and len(m.get("pts", [])) >= 8 and any(_inside(c.mean(0, keepdims=True), np.asarray(m["pts"], dtype=np.float64))[0] for c in cuts)]
        fold = next((e for e in piece["edges"] if e["id"] == piece["cut"].get("on_fold")), None)
        if fold:
            a, b = (np.asarray(piece["vertices"][fold[key]]) for key in ("from", "to"))
            axis = (b-a) / np.linalg.norm(b-a)
            mirror = 2 * np.outer(axis, axis) - np.eye(2)
            lenses += [a + (lens-a) @ mirror for lens in lenses]
        for instance in [k for k in drape.panels if k == piece["id"] or k.startswith(piece["id"] + ".")]:
            to_board = _piece_to_board(drape, piece, instance)
            c = colour if isinstance(colour, str) else colour[1 if instance.endswith(".L") else 0]
            if fold:
                lo, hi = drape.panels[instance]
                host = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
                for line in piece.get("decor", []):
                    pts = np.asarray(line["pts"])
                    p3, n3 = _map_flat(drape, host, to_board(a + (pts-a) @ mirror))
                    mesh.add("fold_trim", "cloth", c, *tube(p3+n3*.004, .0035, 6))
            for lens in lenses:
                if overlay_polygon(mesh, drape, instance, to_board(lens), "slashes_" + c.lstrip("#"), "cloth", c, lift, puff=puff):
                    count += 1
    return count


def sleeve_panes(mesh, drape, pattern, colours):
    """Spread the separate panes across the fuller pink sleeve. Keep the cut width of
    each pane so the gathered puff can show between them at the elbow."""
    pieces = {p["id"]: p for p in pattern["pieces"]}
    sleeve = pieces["sleeve"]
    panes = [p for name, p in pieces.items() if name.startswith("pane_")]
    width = np.ptp(list(sleeve["vertices"].values()), axis=0)[0]
    flat_width = np.ptp([v for p in panes for v in p["vertices"].values()], axis=0)[0]
    for side in (".R", ".L"):
        name = "sleeve" + side
        board = _piece_to_board(drape, sleeve, name)
        for piece in panes:
            poly = np.array([piece["vertices"][edge["from"]] for edge in piece["edges"]])
            offset = (poly[:, 0].min() + poly[:, 0].max())/2 * (width/flat_width-1)
            # The upper ends follow the gathered armhole, the lower ends the elbow.
            poly[:, 0] += offset
            colour = colours[piece["cut"]["material"]]
            overlay_polygon(mesh, drape, name, board(poly), "sleeve_panes", "cloth", colour, .003)


def applied_decor(mesh, drape, pattern, trims, lift=0.0042):
    """Braid and embroidery drawn on a piece the solver does not drape (a cuff, a cuff flap, a lace band) but that is
    applied on a draped host in the host's own frame: each line laid on the host's settled cloth as a cord, in the
    costume's braid colour. Pieces placed in another frame (a strip laid along an edge) are left to the host colouring."""
    by_id = {p["id"]: p for p in pattern["pieces"]}
    count = 0
    for piece in pattern["pieces"]:
        on = piece.get("applied_on")
        decor = piece.get("decor") or []
        if piece.get("sim") is not False or not on or not decor:
            continue
        targets = on if isinstance(on, list) else [on]
        prefix = piece["id"].rsplit("::", 1)[0] + "::" if "::" in piece["id"] else ""
        for target in targets:
            name = target.get("piece", "") if isinstance(target, dict) else ""
            host = by_id.get(name) or by_id.get(prefix + name)
            if host is None:
                continue
            own = np.array(list(piece["vertices"].values()), dtype=np.float64)
            spot = np.asarray(target.get("outline") or [], dtype=np.float64)
            # no outline: the piece's own outline, in the host's frame; an outline elsewhere: another frame, left out
            if len(spot) >= 3 and (np.abs(own.min(0) - spot.min(0)).max() > 3.0 or np.abs(own.max(0) - spot.max(0)).max() > 3.0):
                continue
            for instance in [k for k in drape.panels if k == host["id"] or k.startswith(host["id"] + ".")]:
                to_board = _piece_to_board(drape, host, instance)
                lo, hi = drape.panels[instance]
                faces = drape.faces
                tris = faces[(faces[:, 0] >= lo) & (faces[:, 0] < hi)]
                for line in decor:
                    pts = np.asarray(line.get("pts") or [], dtype=np.float64)
                    if len(pts) < 2 or line.get("kind") == "embroidery":  # embroidery(): satin-filled leaves, cords
                        continue
                    colour = trims.get(line.get("kind", "soutache"), "#d4b25c")
                    board = _resample(to_board(pts), 0.002)[:-1] if line.get("closed") else to_board(pts)
                    if len(board) < 2:
                        continue
                    p3, n3 = _map_flat(drape, tris, board)
                    path = p3 + n3 * lift
                    width = float(line.get("width_mm", 3.0)) / 1000.0
                    v, f = tube(path, width * 0.45, 5, cap=True)
                    mesh.add("applied_decor_" + colour.lstrip("#"), "bullion", colour, v, f)
                    count += 1
    return count


# --- cloaks, arms and carried gear ---------------------------------------------------------------------------------
def _facing_out(verts, faces, axis):
    """Faces of a sheet wound so their normals point away from the vertical line through `axis` (fur grows along
    the normals, so a sheet wound inward would grow its fur under itself)."""
    v = np.asarray(verts, dtype=np.float64)
    f = np.asarray(faces, dtype=np.int64).reshape(-1, 3)
    a, b, c = v[f[:, 0]], v[f[:, 1]], v[f[:, 2]]
    radial = (a + b + c) / 3 - [axis[0], axis[1], 0.0]
    radial[:, 2] = 0.0
    if (np.einsum("ij,ij->i", np.cross(b - a, c - a), radial) < 0).mean() > 0.5:
        f = f[:, ::-1]
    return v, f


def fur_cloak(mesh, fig, pid, colour, *, cape_drop, back_lo, pile, lift=0.008, opening=0.4, back_half=1.0, flare=0.07,
              reach=0.045):
    """A fur cloak as worn over a tunic: a cape from the neck over the shoulders and the tops of the arms (as far as
    `reach` past the shoulder), hanging, never tucking in, down to `cape_drop` below the neck and open at the front,
    over a long panel hanging from the shoulder blades behind the arms to `back_lo`. A fur roll lies round the neck."""
    body_cloth = np.concatenate([fig.d.body, fig.d.cloth])
    shoulder_x = max(abs(fig.shoulder(s)[0] - fig.axis[0]) for s in (-1, 1))
    near = body_cloth[np.hypot(body_cloth[:, 0] - fig.axis[0], body_cloth[:, 1] - fig.axis[1]) < shoulder_x + reach]
    n = 96
    ts = np.linspace(opening, TAU - opening, 49)
    ks = (np.round(np.mod(ts, TAU) / TAU * n).astype(int)) % n

    def row(r, z):
        d = direction(ts)
        return np.stack([fig.axis[0] + d[:, 0] * r, fig.axis[1] + d[:, 1] * r, np.full(len(ts), z)], 1)

    # the cape: each row at least as wide as the one above it, so it hangs from the shoulders
    zs = np.linspace(fig.neck_z + 0.004, fig.neck_z - cape_drop, 16)
    rows, widest = [], None
    for i, z in enumerate(zs):
        r = profile(near, fig.axis, z, 0.008, n=n, smooth=4)[ks]
        widest = r if widest is None else np.maximum(widest, r)
        s = i / (len(zs) - 1)
        rows.append(row(widest + lift + 0.004 + 0.018 * s, z))
    mesh.add(pid, "fur", colour, *_facing_out(*loft(rows, closed=False), fig.axis), pile=pile)
    cape_last = widest + lift + 0.022
    # the back panel, from under the cape down behind the arms
    tb = np.linspace(math.pi - back_half, math.pi + back_half, 33)
    kb = (np.round(np.mod(tb, TAU) / TAU * n).astype(int)) % n
    cape_back = np.interp(tb, ts, cape_last)
    zs = np.linspace(fig.neck_z - 0.55 * cape_drop, back_lo, 22)
    rows, widest = [], None
    for i, z in enumerate(zs):
        r = fig.outer(z, n=n)[kb]
        widest = r if widest is None else np.maximum(widest, r)
        s = i / (len(zs) - 1)
        r_row = np.maximum(widest + lift + 0.006 + flare * s ** 1.3, cape_back - 0.008)
        hem = z + (0.012 * np.sin(5.0 * tb) + 0.008 * np.sin(11.0 * tb + 1.0)) * s ** 4  # a ragged pelt edge
        d = direction(tb)
        rows.append(np.stack([fig.axis[0] + d[:, 0] * r_row, fig.axis[1] + d[:, 1] * r_row, hem], 1))
    mesh.add(pid, "fur", colour, *_facing_out(*loft(rows, closed=False), fig.axis), pile=pile)
    # the fur roll at the neck
    neck = profile(fig.d.body, fig.axis, fig.neck_z - 0.004, 0.006, n=n)
    path = row(neck[ks] + 0.02, fig.neck_z - 0.004)
    mesh.add(pid, "fur", colour, *tube(path, 0.016, 10), pile=pile * 0.6)


def _arm_frame(fig, side):
    """The arm on `side` (+1 the wearer's left) beyond the shoulder: its points (body and sleeve) and its axis from the
    shoulder to the fingertips (origin, unit direction, length)."""
    shoulder_x = abs(fig.shoulder(side)[0] - fig.axis[0])
    pts = np.concatenate([fig.d.body, fig.d.cloth])
    dx = (pts[:, 0] - fig.axis[0]) * side
    arm = pts[(dx > shoulder_x + 0.01) & (pts[:, 2] > fig.knee_z)]
    centre = arm.mean(0)
    _, _, vt = np.linalg.svd(arm - centre, full_matrices=False)
    a = vt[0] if (vt[0][0] * side) > 0 else -vt[0]
    s = (arm - centre) @ a
    return arm, centre + a * s.min(), a, float(s.max() - s.min())


def _cross_ring(points, origin, axis, at, lift, n=36, half=0.006):
    """The outermost ring of `points` in the plane across `axis` at `at` along it, `lift` outside."""
    e1 = np.cross(axis, [0.0, 0.0, 1.0])
    e1 /= max(np.linalg.norm(e1), 1e-9)
    e2 = np.cross(axis, e1)
    rel = points - origin
    s = rel @ axis
    sel = rel[np.abs(s - at) < half]
    centre = origin + axis * at
    if len(sel) < 6:
        return None
    u, v = (sel - axis * at) @ e1, (sel - axis * at) @ e2
    c = np.array([u.mean(), v.mean()])
    t = np.mod(np.arctan2(v - c[1], u - c[0]), TAU)
    r = np.hypot(u - c[0], v - c[1])
    radii = np.full(n, np.nan)
    k = np.minimum((t / TAU * n).astype(int), n - 1)
    for i in range(n):
        if (k == i).any():
            radii[i] = r[k == i].max()
    good = ~np.isnan(radii)
    radii = np.interp(np.arange(n), np.arange(n)[good], radii[good], period=n)
    radii = 0.25 * np.roll(radii, 1) + 0.5 * radii + 0.25 * np.roll(radii, -1) + lift
    a = np.arange(n) * TAU / n
    mid = centre + e1 * c[0] + e2 * c[1]
    return mid + np.outer(radii * np.cos(a), e1) + np.outer(radii * np.sin(a), e2)


def arm_bracer(mesh, fig, *, side, colour, trim, lo=0.56, hi=0.8):
    """A bracer laced round the forearm (`lo`..`hi` of the arm's length from the shoulder) with rolled edges."""
    arm, origin, axis, length = _arm_frame(fig, side)
    rows = [r for r in (_cross_ring(arm, origin, axis, length * t, 0.005) for t in np.linspace(lo, hi, 9)) if r is not None]
    if len(rows) < 2:
        return
    mesh.add("bracer", "iron", colour, *loft(rows))
    for r in (rows[0], rows[-1]):
        mesh.add("bracer_trim", "leather", trim, *tube(np.vstack([r, r[0]]), 0.0028, 6, cap=False))


def _slab(outline, origin, u, v, w, thickness):
    """A flat solid: a 2D outline (in the u, v plane, star-shaped about its first point) extruded `thickness` along w."""
    outline = np.asarray(outline, dtype=np.float64)
    m = len(outline)
    flat = origin + np.outer(outline[:, 0], u) + np.outer(outline[:, 1], v)
    verts = np.concatenate([flat - w * thickness / 2, flat + w * thickness / 2])
    faces = []
    for i in range(1, m - 1):
        faces += [(0, i + 1, i), (m, m + i, m + i + 1)]
    for i in range(m):
        j = (i + 1) % m
        faces += [(i, j, m + j), (i, m + j, m + i)]
    return verts, faces


def belt_tool(mesh, fig, *, theta, waist, kind, haft=0.3, wood="#8a5a33", iron="#55524e"):
    """An axe or a hammer pushed through the belt at angle `theta` round the waist, its head resting above the belt
    and its haft down along the thigh, the head flat against the hip."""
    top, d = fig.outer_point(waist + 0.05, theta, 0.024)
    low, _ = fig.outer_point(waist - haft + 0.07, theta + 0.08, 0.03)
    axis = (top - low) / np.linalg.norm(top - low)
    mesh.add("tool_haft", "leather", wood, *tube([low, top + axis * 0.03], 0.0075 * haft / 0.3, 8))
    tangent = np.cross(axis, d)
    tangent /= np.linalg.norm(tangent)
    out = np.cross(tangent, axis)
    head = top + axis * 0.012
    if kind == "axe":
        s = haft / 0.3
        blade = [(0.0, 0.0), (0.0, 0.022), (0.03, 0.02), (0.06, 0.05), (0.072, 0.03), (0.078, -0.005), (0.068, -0.045),
                 (0.05, -0.06), (0.035, -0.03), (0.0, -0.022)]
        blade = [(-x * s, y * s) for x, y in blade]
        mesh.add("tool_head", "iron", iron, *_slab(blade, head, tangent, axis, out, 0.007 * s))
        mesh.add("tool_head", "iron", iron, *tube([head - axis * 0.022 * s, head + axis * 0.024 * s], 0.011 * s, 10))
    else:
        s = haft / 0.25
        v, f = box((0.075 * s, 0.032 * s, 0.032 * s))
        mesh.add("tool_head", "iron", iron, transform(v, head + axis * 0.012 * s, tangent, out, axis), f)


def round_shield(mesh, fig, *, side, radius, wood, rim, boss, planks=5):
    """A round shield held on the forearm on `side`: planks, an iron rim and a domed boss, facing out and forward;
    moved out until it clears the body and the cloth."""
    arm, origin, axis, length = _arm_frame(fig, side)
    at = origin + axis * length * 0.72
    normal = np.array([side * 0.75, -0.66, 0.0])
    normal /= np.linalg.norm(normal)
    up = np.array([0.0, 0.0, 1.0])
    across = np.cross(up, normal)
    everything = np.concatenate([fig.d.body, fig.d.cloth])
    for push in np.arange(0.035, 0.2, 0.005):
        centre = at + normal * push
        rel = everything - centre
        depth = rel @ normal
        lateral = np.linalg.norm(rel - np.outer(depth, normal), axis=1)
        hit = (lateral < radius + 0.004) & (depth > -0.02) & (depth < 0.016)
        if not hit.any():
            break
    v, f = cylinder(radius, 0.012, 48)
    mesh.add("shield_face", "leather", wood, transform(v, centre - normal * 0.006, across, up, normal), f)
    for k in range(1, planks):
        x = -radius + 2 * radius * k / planks
        h = math.sqrt(max(radius ** 2 - x ** 2, 0.0)) * 0.98
        line = [centre + normal * 0.0065 + across * x + up * y for y in np.linspace(-h, h, 8)]
        mesh.add("shield_seams", "leather", "#4b3420", *tube(line, 0.0012, 5))
    edge = [centre + across * radius * math.cos(a) + up * radius * math.sin(a) for a in np.linspace(0, TAU, 65)]
    mesh.add("shield_rim", "iron", rim, *tube(edge, 0.0065, 8, cap=False))
    v, f = sphere(radius * 0.24, 6, 16, squash=0.55)
    mesh.add("shield_boss", "iron", boss, transform(v, centre + normal * 0.006, across, up, normal), f)


def _board_maps(drape, piece, instance):
    """Maps from a piece's own frame (mm) to the flat cut of one of its instances (m): one map, or two for a piece cut
    on a fold (packed unfolded: the drawn half and its mirror about the fold)."""
    fold = (piece.get("cut") or {}).get("on_fold")
    if not fold:
        return [_piece_to_board(drape, piece, instance)]
    lo, hi = drape.panels[instance]
    flat = drape.flat[lo:hi]
    own = np.array(list(piece["vertices"].values()), dtype=np.float64)
    edge = next((e for e in piece["edges"] if e["id"] == fold), None)
    fold_x = (piece["vertices"][edge["from"]][0] + piece["vertices"][edge["to"]][0]) / 2 if edge else own[:, 0].min()
    middle = (flat[:, 0].min() + flat[:, 0].max()) / 2
    dy = flat[:, 1].min() - own[:, 1].min() / 1000.0

    def mapper(sign):
        return lambda pts: np.c_[middle + sign * (np.asarray(pts, dtype=np.float64)[:, 0] - fold_x) / 1000.0,
                                 np.asarray(pts, dtype=np.float64)[:, 1] / 1000.0 + dy]
    return [mapper(1.0), mapper(-1.0)]


def embroidery(mesh, drape, pattern, colour, lift_draped=0.0014, lift_applied=0.0042):
    """Satin-stitched embroidery as worked in gold: each closed outline (a leaf) filled as a raised patch, each open line
    (a stem, a lace lattice) a cord at least 1.8 mm thick. On the draped pieces it lies on the cloth; on an applied
    piece (a cuff, a cuff flap) it lies over the applied layer, placed through the host's frame: the piece's own frame
    when `applied_on` gives no outline, or shifted onto the outline it gives (the same shape moved)."""
    by_id = {p["id"]: p for p in pattern["pieces"]}
    pid = "embroidery_" + colour.lstrip("#")
    count = 0
    for piece in pattern["pieces"]:
        marks = [d for d in piece.get("decor") or [] if d.get("kind") == "embroidery" and len(d.get("pts") or []) >= 2]
        if not marks:
            continue
        targets = []
        if piece.get("sim") is not False:
            targets.append((piece, np.zeros(2), lift_draped))
        else:
            on = piece.get("applied_on")
            prefix = piece["id"].rsplit("::", 1)[0] + "::" if "::" in piece["id"] else ""
            own = np.array(list(piece["vertices"].values()), dtype=np.float64)
            for target in (on if isinstance(on, list) else [on] if on else []):
                name = target.get("piece", "") if isinstance(target, dict) else ""
                host = by_id.get(name) or by_id.get(prefix + name)
                if host is None:
                    continue
                spot = np.asarray(target.get("outline") or [], dtype=np.float64)
                if len(spot) < 3:
                    targets.append((host, np.zeros(2), lift_applied))
                elif np.abs((spot.max(0) - spot.min(0)) - (own.max(0) - own.min(0))).max() < 3.0:
                    targets.append((host, spot.min(0) - own.min(0), lift_applied))
        for host, shift, lift in targets:
            for instance in [k for k in drape.panels if k == host["id"] or k.startswith(host["id"] + ".")]:
                lo, hi = drape.panels[instance]
                tris = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
                for to_board in _board_maps(drape, host, instance):
                    for d in marks:
                        pts = np.asarray(d["pts"], dtype=np.float64) + shift
                        closed = d.get("closed") or (len(pts) > 3 and np.allclose(pts[0], pts[-1]))
                        if closed:
                            if np.allclose(pts[0], pts[-1]):
                                pts = pts[:-1]
                            if overlay_polygon(mesh, drape, instance, to_board(pts), pid, "bullion", colour, lift,
                                               step=0.0012, grid=0.0016, puff=0.0012):
                                count += 1
                        else:
                            board = to_board(pts)
                            p3, n3 = _map_flat(drape, tris, board)
                            width = max(float(d.get("width_mm", 1.0)), 1.8) / 1000.0
                            mesh.add(pid, "bullion", colour, *tube(p3 + n3 * (lift + width * 0.3), width / 2, 6))
                            count += 1
    return count


def chest_cord(mesh, fig, *, colour, from_side, to_theta, to_z, lift=0.009, radius=0.0022):
    """A round cord (a pelisse's slung cord) from over one shoulder (side +1 the wearer's left) across the chest to a
    point at the waist, lying over the dressed surface and its braid; a tassel knot at the low end."""
    sh = fig.shoulder(from_side)
    th0 = math.atan2(sh[0] - fig.axis[0], -(sh[1] - fig.axis[1])) - from_side * 0.35
    z0 = sh[2] - 0.004
    pts = np.array([fig.outer_point(z0 + (to_z - z0) * s, th0 + (to_theta - th0) * s, lift)[0]
                    for s in np.linspace(0.0, 1.0, 40)])
    for _ in range(6):
        pts[1:-1] = (pts[2:] + 2 * pts[1:-1] + pts[:-2]) / 4
    mesh.add("chest_cord", "bullion", colour, *tube(pts, radius, 8))
    v, f = sphere(radius * 2.6, 6, 10)
    mesh.add("chest_cord", "bullion", colour, v + pts[-1], f)
    return pts[-1]


def scabbard(mesh, fig, *, theta, waist, length, leather, metal, hilt="#8d8a84"):
    """A bayonet in its leather scabbard hanging from a frog on the belt at `theta`: the scabbard hangs straight down,
    held out over whatever the dressed surface bulges to below it; a brass chape at the tip, the hilt above the frog."""
    d = direction(theta)
    zs = np.linspace(waist - 0.012, waist - length, 24)
    need = np.array([float(np.linalg.norm(fig.outer_point(z, theta, 0.011)[0][:2] - fig.axis)) for z in zs])
    reach = np.maximum.accumulate(need)
    path = np.array([[fig.axis[0] + d[0] * r, fig.axis[1] + d[1] * r, z] for r, z in zip(reach, zs)])
    for _ in range(4):
        path[1:-1] = (path[2:] + 2 * path[1:-1] + path[:-2]) / 4
    mesh.add("scabbard", "leather", leather, *tube(path, np.linspace(0.0085, 0.0055, len(path)), 10))
    mesh.add("scabbard_chape", "brass", metal, *tube([path[-1] + [0, 0, 0.022], path[-1] - [0, 0, 0.004]],
                                                    np.array([0.0062, 0.0045]), 10))
    up = np.array([0.0, 0.0, 1.0])
    frog_at = path[0] + up * 0.006
    side = np.cross(up, d)
    v, f = box((0.03, 0.012, 0.045))
    mesh.add("scabbard_frog", "leather", leather, transform(v, frog_at, side, d, up), f)
    mesh.add("bayonet_hilt", "iron", hilt, *tube([frog_at + up * 0.02, frog_at + up * 0.075], 0.0065, 8))
    v, f = box((0.034, 0.008, 0.008))
    mesh.add("bayonet_hilt", "iron", hilt, transform(v, frog_at + up * 0.024, side, d, up), f)


def _hand(fig, side):
    """The centre of the hand on `side` (+1 the wearer's left): the last tenth of the arm from the shoulder."""
    arm, origin, axis, length = _arm_frame(fig, side)
    s = (arm - origin) @ axis
    return arm[s > 0.88 * length].mean(0)


def halberd(mesh, fig, *, side, wood="#6b4a2f", iron="#8c8c8a"):
    """A halberd held upright in the hand on `side`, its butt on the floor and its head at the wearer's eye level:
    a long spike, an axe blade turned outward and a back hook."""
    hand = _hand(fig, side)
    out = direction(side * math.pi / 2)
    base = np.array([hand[0], hand[1], fig.floor])
    top_z = fig.neck_z + 0.55 * fig.head_height
    up = np.array([0.0, 0.0, 1.0])
    mesh.add("halberd_shaft", "leather", wood, *tube([base, np.array([hand[0], hand[1], top_z])], 0.0085, 10))
    head = np.array([hand[0], hand[1], top_z])
    mesh.add("halberd_head", "iron", iron, *tube([head - up * 0.03, head + up * 0.03], 0.011, 10))
    spike = [head + up * 0.03, head + up * 0.16]
    mesh.add("halberd_head", "iron", iron, *tube(spike, np.array([0.007, 0.0008]), 8))
    front = np.cross(up, out)
    blade = [(0.0, 0.035), (0.03, 0.04), (0.07, 0.06), (0.085, 0.02), (0.08, -0.03), (0.06, -0.06), (0.03, -0.02),
             (0.0, -0.025)]
    mesh.add("halberd_head", "iron", iron, *_slab(blade, head, out, up, front, 0.004))
    hook = [(0.0, 0.015), (-0.03, 0.02), (-0.06, 0.045), (-0.05, 0.012), (-0.03, -0.004), (0.0, -0.015)]
    mesh.add("halberd_head", "iron", iron, *_slab(hook, head, out, up, front, 0.004))
    for z in (top_z - 0.06, top_z - 0.11):  # the langets' rivet bands
        mesh.add("halberd_head", "iron", iron, *tube([[hand[0], hand[1], z - 0.004], [hand[0], hand[1], z + 0.004]],
                                                    0.0098, 10))


def drum(mesh, fig, *, side, z, radius, depth, shell, hoop, head="#efe9dc", rope="#f2eee4", strap="#151515"):
    """A side drum slung on a strap from the opposite shoulder, hanging at the hip on `side`, its head tilted up and
    out; a striped shell, hoops, a zigzag rope."""
    theta = side * 1.35
    p, d = fig.outer_point(z, theta, 0.0)
    axis = np.array([d[0] * 0.35, d[1] * 0.35, 0.94])
    axis /= np.linalg.norm(axis)
    centre = p + d * (radius * 0.98 + 0.012)
    e1 = np.cross(axis, [0.0, 0.0, 1.0]) if abs(axis[2]) < 0.99 else np.array([1.0, 0.0, 0.0])
    e1 /= np.linalg.norm(e1)
    e2 = np.cross(axis, e1)
    n = 48
    for k in range(len(shell)):  # the shell in vertical stripes of the given colours
        a0, a1 = TAU * k / len(shell), TAU * (k + 1) / len(shell)
        ring_ = [centre + e1 * radius * math.cos(a) + e2 * radius * math.sin(a) for a in np.linspace(a0, a1, n // len(shell) + 1)]
        rows = [np.array(ring_) - axis * depth / 2, np.array(ring_) + axis * depth / 2]
        mesh.add("drum_shell_" + shell[k].lstrip("#"), "leather", shell[k], *loft(rows, closed=False))
    for sgn in (-1, 1):
        rim = [centre + axis * sgn * depth / 2 + e1 * radius * math.cos(a) + e2 * radius * math.sin(a)
               for a in np.linspace(0, TAU, n + 1)]
        mesh.add("drum_hoop", "leather", hoop, *tube(rim, 0.0055, 8, cap=False))
        v, f = cylinder(radius * 0.97, 0.002, n)
        mesh.add("drum_head", "cloth", head, transform(v, centre + axis * sgn * (depth / 2 - 0.001), e1, e2, axis), f)
    zig = []
    for k in range(17):
        a = TAU * k / 16
        sgn = 1 if k % 2 else -1
        zig.append(centre + axis * sgn * (depth / 2 - 0.006) + (e1 * math.cos(a) + e2 * math.sin(a)) * (radius + 0.003))
    mesh.add("drum_rope", "cloth", rope, *tube(zig, 0.0016, 5))
    # Suspend the shell from two lugs on the tilted upper hoop. The waist
    # contour and the radius of the skirt at drum height need not coincide.
    top = centre + axis * depth / 2
    knot = chest_cord(mesh, fig, colour=strap, from_side=-side, to_theta=theta * 0.8,
                      to_z=top[2] + radius * 0.57, lift=0.008, radius=0.004)
    for sign in (-1, 1):
        lug = top + radius * (sign * e1 - e2) / math.sqrt(2)
        mesh.add("drum_sling", "leather", strap, *tube([knot, lug], 0.004, 8))
        v, f = sphere(0.007, 6, 10)
        mesh.add("drum_lugs", "brass", "#b99653", v + lug, f)


def general_boards(mesh, fig, *, gold, silver, underlay, scale=1.0, stars=2):
    """A general's shoulder boards: plaited gold and silver cord over a red underlay, along the top of each shoulder from
    its tip toward the collar, following the dressed surface; silver stars on the plait and a small button at the
    collar end."""
    length, width = 0.07 * scale, 0.026 * scale
    up = np.array([0.0, 0.0, 1.0])
    for side in (-1, 1):
        sh = fig.shoulder(side)
        path = []
        for s in np.linspace(0.0, 1.0, 24):
            q = np.array([sh[0] - side * length * s, sh[1], 0.0])
            near = fig.dressed[(np.abs(fig.dressed[:, 0] - q[0]) < 0.008) & (np.abs(fig.dressed[:, 1] - q[1]) < 0.02)]
            q[2] = (near[:, 2].max() if len(near) else sh[2]) + 0.003
            path.append(q)
        path = np.array(path)
        for _ in range(3):
            path[1:-1] = (path[2:] + 2 * path[1:-1] + path[:-2]) / 4
        across = np.array([0.0, 1.0, 0.0])
        lo = [p - across * width / 2 for p in path]
        hi = [p + across * width / 2 for p in path]
        rows = [np.array([a, b, b + up * 0.003, a + up * 0.003]) for a, b in zip(lo, hi)]
        mesh.add("board_underlay", "cloth", underlay, *loft(rows, closed=True, cap_start=True, cap_end=True))
        turns = 3.5
        for i in range(4):
            cord = [p + across * (width * 0.36) * math.sin(TAU * turns * s + i * math.pi / 2)
                    + up * (0.0062 + 0.0022 * math.cos(TAU * turns * s + i * math.pi / 2))
                    for p, s in zip(path, np.linspace(0.0, 1.0, len(path)))]
            mesh.add("board_gold" if i % 2 == 0 else "board_silver", "bullion" if i % 2 == 0 else "silver",
                     gold if i % 2 == 0 else silver, *tube(cord, 0.0031 * scale, 6))
        along = (path[-1] - path[0]) / np.linalg.norm(path[-1] - path[0])
        star = [(0.0, 0.0)] + [((0.0062 if k % 2 == 0 else 0.0026) * scale * math.cos(math.pi * k / 4),
                                (0.0062 if k % 2 == 0 else 0.0026) * scale * math.sin(math.pi * k / 4)) for k in range(9)]
        for t in np.linspace(0.25, 0.55, stars):
            at = path[int(t * (len(path) - 1))] + up * 0.0105
            mesh.add("board_stars", "silver", silver, *_slab(star, at, along, across, up, 0.0016))
        v, f = sphere(0.0042 * scale, 5, 10, squash=0.6)
        mesh.add("board_button", "brass", gold, v + path[-1] + up * 0.009, f)
