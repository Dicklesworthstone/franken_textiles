"""The modelled accessories: each builder adds its parts to a geometry.Mesh, placed on a figure.Figure.

Sizes are metres. Colours are a look (as the cloth colours are), not measured.
"""
import math

import numpy as np

from geometry import (TAU, angles, band, box, cylinder, direction, loft, ring, sphere, transform, tube)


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


def viking_helmet(mesh, fig, *, dome, metal, horn, depth=0.36):
    """A costume helmet: a dome of four gores under a riveted brow band and a riveted crest band from front to back,
    with two horns curving up from the sides."""
    z0 = fig.band_z(depth)
    base = fig.head_ring(z0, 0.007)
    c = fig.head_centre
    crown = fig.top + 0.016
    rings = []
    for k in range(10):
        a = math.pi / 2 * k / 9
        rings.append(_scaled_ring(c, base, z0 + (crown - z0) * math.sin(a), math.cos(a) * 0.97 + 0.03))
    v, f = loft(rings, closed=True, cap_end=True)
    mesh.add("helmet_dome", "leather", dome, v, f)
    v, f = band(_scaled_ring(c, base, z0 - 0.002, 1.0, 0.0025), _scaled_ring(c, base, z0 + 0.026, 0.985, 0.0025), 0.003)
    mesh.add("helmet_brow_band", "iron", metal, v, f)
    # the crest band from the front over the top to the back, and rivets
    path = []
    for k in range(25):
        a = math.pi * k / 24
        th = 0.0 if a <= math.pi / 2 else math.pi
        e = math.sin(a)
        rr = base[0 if th == 0.0 else 48] * abs(math.cos(a)) * 0.97 + 0.004
        path.append(np.array([c[0], c[1], z0 + 0.01 + (crown - z0 - 0.008) * e]) + direction(th) * rr)
    v, f = tube(path, 0.007, 8)
    v_scaled = v.copy()
    mesh.add("helmet_crest", "iron", metal, v_scaled, f)
    for a in angles(16):
        p = np.array([c[0], c[1], z0 + 0.012]) + direction(a) * (base[int(round(a / TAU * 96)) % 96] + 0.006)
        v, f = sphere(0.0028, 4, 8)
        mesh.add("helmet_rivets", "iron", metal, v + p, f)
    for s in (-1, 1):
        a = s * math.pi / 2
        root = np.array([c[0], c[1], z0 + 0.05]) + direction(a) * (base[int(round(np.mod(a, TAU) / TAU * 96)) % 96] * 0.92)
        out = direction(a)
        pts = []
        for k in range(14):
            u = k / 13
            pts.append(root + out * (0.075 * u) + np.array([0, 0, 0.09 * u * u]) + direction(0.0) * 0.012 * u)
        v, f = tube(pts, np.linspace(0.016, 0.002, 14), 10)
        mesh.add("helmet_horns", "horn", horn, v, f)
    return crown + 0.09


def tellerbarett(mesh, fig, *, segments, puffs, ring_colour, band_colour, plumes, radius=0.24, depth=0.3):
    """A flat round bonnet of eight segments, each slashed over a contrasting puff, a black ring beneath and a black
    velvet head band carrying a plume on each side; worn tilted."""
    z0 = fig.band_z(depth)
    base = fig.head_ring(z0, 0.004)
    c = fig.head_centre
    v, f = band(_scaled_ring(c, base, z0, 1.0, 0.001), _scaled_ring(c, base, z0 + 0.028, 1.0, 0.001), 0.004)
    mesh.add("bonnet_band", "cloth", band_colour, v, f)
    zc = z0 + 0.05
    tilt = 0.16  # radians, down to the wearer's right
    up = np.array([0.0, 0.0, 1.0])

    def at(a, r, h):
        d = direction(a)
        p = np.array([c[0] + d[0] * r, c[1] + d[1] * r, zc + h])
        p[2] += -math.sin(tilt) * (p[0] - c[0])
        return p

    for k in range(8):
        a0, a1 = TAU * k / 8, TAU * (k + 1) / 8
        rows = []
        # a soft bonnet: domed over the head, its rim drooping
        crown_h = lambda u: 0.045 * (1 - u ** 2) - 0.05 * u ** 3 + 0.004
        for u in np.linspace(0, 1, 6):
            rr = radius * u
            rows.append([at(a, rr, crown_h(u)) for a in np.linspace(a0, a1, 6)])
        under = [[at(a, radius * u, crown_h(u) - 0.008 - 0.012 * (1 - u)) for a in np.linspace(a0, a1, 6)] for u in np.linspace(0, 1, 6)]
        for grid, pid in ((rows, f"bonnet_top_{k}"), (under, "bonnet_ring")):
            g = np.array(grid).reshape(-1, 3)
            ff = []
            for i in range(5):
                for j in range(5):
                    a_, b_ = i * 6 + j, (i + 1) * 6 + j
                    ff += [(a_, b_, b_ + 1), (a_, b_ + 1, a_ + 1)]
            mesh.add(pid, "cloth", segments[k % len(segments)] if pid != "bonnet_ring" else ring_colour, g, ff)
        mid = at((a0 + a1) / 2, radius * 0.62, 0.045 * (1 - 0.62 ** 2) - 0.05 * 0.62 ** 3 + 0.008)
        v, f = sphere(0.013, 5, 10, squash=0.45)
        d = direction((a0 + a1) / 2)
        v[:, 0] *= 1.7
        _place(mesh, f"bonnet_puffs_{k % len(puffs)}", "cloth", puffs[k % len(puffs)], (v, f), mid, d, np.cross(up, d), up)
    for s, colour in zip((-1, 1), plumes):
        a = s * math.pi / 2
        root = at(a, radius * 0.55, 0.02)
        d = direction(a)
        _plume(mesh, f"bonnet_plume_{s}", [colour], root, up, np.cross(up, d), d, height=0.12, spread=0.09, strands=110,
               lean=d * 0.7)
    return zc + 0.17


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
def waistband(mesh, fig, pid, material, colour, *, centre, width, lift, thickness=0.003, n=96):
    """A band round the dressed trunk between centre - width/2 and centre + width/2 (above the floor in the solver
    frame), `lift` outside the outermost cloth."""
    lo, hi = centre - width / 2, centre + width / 2
    rl, rh = fig.outer(lo, n), fig.outer(hi, n)
    r = np.maximum(rl, rh) + lift
    v, f = band(ring(fig.axis, r, lo), ring(fig.axis, r, hi), thickness)
    mesh.add(pid, material, colour, v, f)
    return r


def sash(mesh, fig, *, colour, centre, width):
    """A long sash wound round the waist: three soft turns, a little proud of the cloth under it."""
    r = np.maximum(fig.outer(centre - width / 2), fig.outer(centre + width / 2)) + 0.004
    rings = []
    for k in range(7):
        u = k / 6
        z = centre - width / 2 + width * u
        rings.append(ring(fig.axis, r + 0.006 * math.sin(math.pi * u) + 0.002 * math.sin(3 * math.pi * u), z))
    v, f = loft(rings, closed=True)
    mesh.add("sash", "cloth", colour, v, f)
    return r


def belt(mesh, fig, *, colour, centre, width, buckle="frame", metal="#c9a24a", plate=None, lift=0.008):
    """A leather waist belt with a brass frame buckle (or an oval plate) at the front."""
    r = waistband(mesh, fig, "belt", "leather", colour, centre=centre, width=width, lift=lift, thickness=0.003)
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


def pouch(mesh, fig, *, colour, centre, theta, size, lift=0.012, flap=True):
    """A leather pouch (cartridge box) riding on the belt at angle `theta` round the waist."""
    p, d = fig.outer_point(centre, theta, lift + size[1] / 2)
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    v, f = box(size)
    _place(mesh, "pouch", "leather", colour, (v, f), p - up * size[2] * 0.15, side, d, up)
    if flap:
        fv, ff = box((size[0] * 1.02, size[1] * 0.15, size[2] * 0.75))
        _place(mesh, "pouch_flap", "leather", colour, (fv, ff), p + d * size[1] * 0.5 + up * size[2] * 0.05, side, d, up)


def cross_strap(mesh, fig, *, colour, from_side, to_theta, to_z, width=0.022, lift=0.006):
    """A leather strap from over one shoulder (side +1 the wearer's left) across the chest to a point on the waist."""
    sh = fig.shoulder(from_side)
    th0 = math.atan2(sh[0] - fig.axis[0], -(sh[1] - fig.axis[1]))
    z0 = sh[2] - 0.03
    pts = []
    for s in np.linspace(0.0, 1.0, 26):
        z = z0 + (to_z - z0) * s
        th = th0 + (to_theta - th0) * s
        q, _ = fig.outer_point(z, th, lift)
        pts.append(q)
    pts = np.array(pts)
    up = np.array([0.0, 0.0, 1.0])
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
    _ = up


def sabretache(mesh, fig, *, colour, lace, slings, centre):
    """A cloth sabretache with a scalloped foot, laced round the edge, hung at the left hip on slings from the belt."""
    p, d = fig.outer_point(centre - 0.14, math.pi / 2 + 0.25, 0.03)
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
    for dx in (-w / 2 + 0.01, w / 2 - 0.01):
        top = p + side * dx + up * h / 2
        belt_pt, _ = fig.outer_point(centre, math.pi / 2 + 0.25 + dx * 2, 0.008)
        sv, sf = tube(np.linspace(top, belt_pt, 6), 0.004, 5)
        mesh.add("sabretache_slings", "leather", slings, sv, sf)


# --- legs and feet -------------------------------------------------------------------------------------------------
def leg_shells(mesh, fig, pid, material, colour, *, z_lo, z_hi, lift, rings=10, foot=False):
    """Shells round both legs between two heights (`lift` outside the body), with a foot when `foot`."""
    for side in (-1, 1):
        pts = fig.leg(side)
        sec = []
        for z in np.linspace(z_lo, z_hi, rings):
            c = fig.leg_centre(side, z)
            from geometry import profile
            r = profile(pts, c, z, 0.008, n=48) + lift
            sec.append(ring(c, r, z))
        v, f = loft(sec, closed=True, cap_end=False)
        mesh.add(pid, material, colour, v, f)
        if foot:
            c = fig.leg_centre(side, fig.ankle_z)
            fp = pts[pts[:, 2] < fig.ankle_z + 0.01]
            if len(fp):
                lo = fp.min(0)
                hi = fp.max(0)
                centre = (lo + hi) / 2
                size = (hi - lo) + 2 * lift + np.array([0.004, 0.006, 0.0])
                v, f = sphere(0.5, 8, 16)
                v = v * np.array([size[0], size[1], max(size[2], 0.04)])
                mesh.add(pid, material, colour, v + np.array([centre[0], centre[1], fig.floor + max(size[2], 0.04) / 2]), f)
            _ = c


def foot_shells(mesh, fig, pid, material, colour, *, z_hi, lift, extra=0.0):
    """Shells round both feet and legs from the floor to z_hi, following the body's own foot (a shoe, a boot)."""
    from geometry import profile
    for side in (-1, 1):
        pts = fig.leg(side)
        zs = np.concatenate([np.linspace(fig.floor + 0.0015, fig.ankle_z + 0.01, 8),
                             np.linspace(fig.ankle_z + 0.02, z_hi, max(2, int((z_hi - fig.ankle_z) / 0.02)))])
        sec = []
        for z in zs:
            near = pts[np.abs(pts[:, 2] - z) < 0.006]
            if len(near) < 6:
                continue
            c = np.array([(near[:, 0].min() + near[:, 0].max()) / 2, (near[:, 1].min() + near[:, 1].max()) / 2])
            r = profile(near, c, z, 0.006, n=48, smooth=3) + lift + (extra if z < fig.ankle_z else 0.0)
            sec.append(ring(c, r, z))
        if len(sec) >= 2:
            v, f = loft(sec, closed=True, cap_start=True)
            mesh.add(pid, material, colour, v, f)


def boots(mesh, fig, *, colour, top_z):
    foot_shells(mesh, fig, "boots", "leather", colour, z_hi=top_z, lift=0.006, extra=0.004)


def stockings(mesh, fig, *, colours, z_hi, stripes=12):
    """Close knit stockings striped down the leg, from above the knee to the foot."""
    from geometry import profile
    for side in (-1, 1):
        pts = fig.leg(side)
        zs = np.linspace(fig.ankle_z - 0.01, z_hi, 14)
        secs = []
        for z in zs:
            c = fig.leg_centre(side, z)
            r = profile(pts, c, z, 0.008, n=96) + 0.0025
            secs.append(ring(c, r, z))
        per = 96 // stripes
        for k in range(stripes):
            cols = list(range(k * per, (k + 1) * per + 1))
            rows = [sec[[i % 96 for i in cols]] for sec in secs]
            v, f = loft(rows, closed=False)
            mesh.add(f"stockings_{k % len(colours)}", "cloth", colours[k % len(colours)], v, f)


def gaiters(mesh, fig, *, colour, buttons="#e8e4da"):
    leg_shells(mesh, fig, "gaiters", "cloth", colour, z_lo=fig.floor + 0.02, z_hi=fig.knee_z - 0.04, lift=0.008)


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
def front_panel(mesh, fig, pid, material, colour, *, z_lo, z_hi, half_angle, lift, rows=12):
    """A layer seen in a jacket's opening (a shirt front, a vest): a patch of the dressed surface's shape just inside
    the jacket, from z_lo to z_hi and half_angle either side of the front."""
    body = fig.d.body
    grid = []
    for z in np.linspace(z_lo, z_hi, rows):
        r = profile_body(fig, z)
        row = []
        for a in np.linspace(-half_angle, half_angle, 13):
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
    _ = body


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
    p, d = fig.outer_point(end_z - 0.035, 0.32, 0.03)
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    v, f = sphere(1.0, 10, 16)
    v *= np.array([0.038, 0.032, 0.042])
    _place(mesh, "pelt_head", "fur", head_colour, (v, f), p, side, d, up)
    v, f = cylinder(0.024, 0.065, 14, radius_top=0.009)
    _place(mesh, "pelt_head", "fur", head_colour, (v, f), p - up * 0.025 + d * 0.006, side, d, -up)
    v, f = sphere(0.009, 5, 8)
    mesh.add("pelt_nose", "leather", "#1a1714", v + p - up * 0.095 + d * 0.008, f)
    for s_ in (-1, 1):
        ear = p + up * 0.03 + side * s_ * 0.024
        v, f = cylinder(0.012, 0.03, 8, radius_top=0.002)
        mesh.add("pelt_head", "fur", head_colour, v + ear, f)


def bow(mesh, fig, *, colour, centre):
    """A big sash bow tied at the front waist: two loops and two tails."""
    p, d = fig.outer_point(centre, 0.0, 0.012)
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    for s in (-1, 1):
        pts = []
        for a in np.linspace(0, TAU, 24):
            pts.append(p + side * s * (0.045 + 0.045 * math.cos(a + math.pi)) * 1.0 + up * 0.032 * math.sin(a) + d * 0.008)
        v, f = tube(pts, 0.012, 8)
        v = p + (v - p) * np.array([1.0, 1.0, 1.0])
        mesh.add("bow", "cloth", colour, v, f)
        tail = [p + side * s * 0.02 * t - up * 0.15 * t + d * 0.006 for t in np.linspace(0, 1, 8)]
        tv, tf = tube(tail, np.linspace(0.012, 0.016, 8), 8)
        mesh.add("bow", "cloth", colour, tv, tf)
    v, f = sphere(0.016, 6, 10)
    mesh.add("bow", "cloth", colour, v + p + d * 0.01, f)


def bracer(mesh, fig, *, colour, side=1):
    """A dark metal bracer on the forearm (side +1 the wearer's left)."""
    c = fig.d.body
    arm = c[(np.sign(c[:, 0] - fig.axis[0]) == side) & (np.abs(c[:, 0] - fig.axis[0]) > 0.14)]
    if not len(arm):
        return
    zs = np.sort(arm[:, 2])
    lo, hi = zs[int(0.15 * len(zs))], zs[int(0.4 * len(zs))]
    seg = arm[(arm[:, 2] > lo) & (arm[:, 2] < hi)]
    axis0 = seg.mean(0)
    from geometry import profile
    rings_ = []
    for z in np.linspace(lo, hi, 6):
        s = arm[np.abs(arm[:, 2] - z) < 0.006]
        if not len(s):
            continue
        cc = np.array([s[:, 0].mean(), s[:, 1].mean()])
        r = profile(s, cc, z, 0.006, n=32) + 0.01
        rings_.append(ring(cc, r, z))
    if len(rings_) >= 2:
        v, f = loft(rings_, closed=True)
        mesh.add("bracer", "iron", colour, v, f)
    _ = axis0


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
    mesh.add(pid, "fur", colour, verts, faces)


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


def applied_overlays(mesh, drape, colours, lift=0.0026, step=0.003, grid=0.004):
    """Every applied piece that is not fur (stripes, panes, lace and braid bands, facings, false pockets) as its own
    smooth-edged layer on the settled host cloth: the strip's outline and a grid inside it, each point placed on the
    host by its barycentric position on the flat cut, triangulated flat and kept inside the outline. The host's own
    colouring is per triangle, so a strip's edge there is stepped; this layer follows the outline itself."""
    from scipy.spatial import Delaunay
    faces = drape.faces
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
        for instance in [k for k in drape.panels if k == piece["id"] or k.startswith(piece["id"] + ".")]:
            to_board = _piece_to_board(drape, piece, instance)
            c = colour if isinstance(colour, str) else colour[1 if instance.endswith(".L") else 0]
            for lens in lenses:
                if overlay_polygon(mesh, drape, instance, to_board(lens), "slashes_" + c.lstrip("#"), "cloth", c, lift, puff=puff):
                    count += 1
    return count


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
                    if len(pts) < 2:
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
