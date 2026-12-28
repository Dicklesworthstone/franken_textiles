"""The modelled accessories: each builder adds its parts to a geometry.Mesh, placed on a figure.Figure.

Sizes are metres. Colours are a look (as the cloth colours are), not measured.
"""
import math
from copy import copy
from itertools import pairwise

import numpy as np

from geometry import (TAU, angles, band, box, cylinder, direction, frame_along, loft, profile, ring, sphere, transform, tube)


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


def _egg_band(fig, depth, clearance):
    """Where a hat's band sits on the stage's plain head (stage_egg): its centre (x, y), its radius at each of 96
    angles `clearance` outside the egg, and its height `depth` of the head's height below the top."""
    centre, axes = stage_egg(fig)
    z0 = fig.band_z(depth)
    scale = math.cos(math.asin(float(np.clip((z0 - centre[2]) / axes[2], -0.99, 0.99))))
    return centre[:2].copy(), _egg_radius(axes, angles(96)) * scale + clearance, z0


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


def _plait(mesh, pid, material, colour, path, across, out, *, width, cord, period):
    """A flat plait of three cords (radius `cord`), `width` wide, laid along a dense `path`: each cord swings from edge to
    edge over `period` metres and passes over and under the other two, `out` being the way it stands off its ground."""
    s = np.r_[0., np.cumsum(np.linalg.norm(np.diff(path, axis=0), axis=1))]
    for phase in angles(3):
        w = TAU*s/period + phase
        line = path + (.5*width-cord)*np.sin(w)[:, None]*across + .75*cord*np.sin(2*w)[:, None]*out
        mesh.add(pid, material, colour, *tube(line, cord, 6))


def _laid_cord(path, radius, pitch):
    """A cord of three plies winding once about `path` every `pitch` metres, seen as the ridges along it. `radius` is a
    number or one per path point."""
    path = np.asarray(path, dtype=np.float64)
    run = np.r_[0., np.cumsum(np.linalg.norm(np.diff(path, axis=0), axis=1))]
    s = np.linspace(0., run[-1], max(3, round(9*run[-1]/pitch)+1))
    radius = np.interp(s, run, np.broadcast_to(radius, run.shape))[:, None]
    path = np.stack([np.interp(s, run, path[:, k]) for k in range(3)], axis=1)
    _, n1, n2 = frame_along(path)
    turn = angles(6) + TAU*s[:, None]/pitch
    r = radius*np.where(np.arange(6) % 2, .72, 1.)
    return loft(path[:, None] + (r*np.cos(turn))[..., None]*n1[:, None] + (r*np.sin(turn))[..., None]*n2[:, None],
                cap_start=True, cap_end=True)


def _thread_tassel(mesh, pid, colour, top, *, length, radius, seed=5, material="bullion", lean=0.):
    """A tassel hanging from `top`: a corded knob, a tight neck and a skirt of separate twisted threads, its foot carried
    `lean` aside by what it hangs against."""
    rng = np.random.default_rng(seed)
    v, f = sphere(radius*.62, 6, 12, squash=.9)
    mesh.add(pid, material, colour, v+top-[0., 0., radius*.55], f)
    a = angles(16)[:, None]
    round_ = np.column_stack([np.cos(a), np.sin(a), np.zeros(16)])
    neck = top - [0., 0., radius*1.15]
    mesh.add(pid, material, colour, *tube(np.vstack([neck+round_*radius*.50, neck+round_[:1]*radius*.50]), radius*.16, 6, cap=False))
    drop = np.array([0., 0., -(length-radius*1.15)]) + lean
    mesh.add(pid, material, colour, *loft([neck+round_*radius*.42, neck+round_*radius*.74+.55*drop, neck+round_*radius*.78+.93*drop],
                                           cap_end=True))
    u = np.linspace(0., 1., 5)[:, None]
    for k in range(26):
        b = TAU*(k+rng.uniform(-.25, .25))/26
        ray = np.array([math.cos(b), math.sin(b), 0.])
        mesh.add(pid, material, colour, *tube(neck + ray*radius*(.46+.50*u**.6) + drop*u*rng.uniform(.93, 1.05), radius*.105, 5))


def _hackles(mesh, pid, colours, root, up, side, front, *, height, spread, feathers):
    """A burst of cock's hackles from one root: shafts bending outward and over at the tip, each with separate barbs swept
    toward its point. Every second feather reaches further out and droops; the others stand up in the middle."""
    rng = np.random.default_rng(11)
    t = np.linspace(0., 1., 35)[:, None]
    for k in range(feathers):
        a = TAU*(k+rng.uniform(-.4, .4))/feathers*2.  # twice round, so near and far feathers mix their colours
        droops = k % 2 == 1
        r = spread*math.sqrt(rng.uniform(.04, 1.))*(1. if droops else .62)
        out = math.cos(a)*side + .55*math.sin(a)*front
        h = height*rng.uniform(.6, 1.)*(1.-.28*(r/spread)**3)
        shaft = ((1-t)**3*root + 3*(1-t)**2*t*(root+up*h*.55+out*r*.12) + 3*(1-t)*t*t*(root+up*h*1.02+out*r*.75)
                 + t**3*(root+up*(h-(.75 if droops else .30)*r)+out*r*1.35))
        tangent = np.gradient(shaft, axis=0)
        tangent /= np.linalg.norm(tangent, axis=1, keepdims=True)
        across = np.cross(tangent, front)
        across /= np.linalg.norm(across, axis=1, keepdims=True)
        twist = rng.uniform(-.7, .7) + .8*t
        across = np.cos(twist)*across + np.sin(twist)*np.cross(tangent, across)
        vane = rng.uniform(.0125, .0165)*np.clip(np.sin(math.pi*np.clip(t, .03, .985)**.72), 0., 1.)**.6
        core = np.stack([shaft-across*(.0004+.24*vane), shaft+across*(.0004+.24*vane)], axis=1)
        v, f = loft(core, closed=False)
        colour, part = colours[k % len(colours)], f"{pid}_{k % len(colours)}"
        mesh.add(part, "plume", colour, v, f)
        fine = np.linspace(3., 33.5, 46)
        at = lambda rows: np.stack([np.interp(fine, np.arange(35), rows[:, j]) for j in range(rows.shape[1])], axis=1)
        base, way, wide, reach = at(shaft), at(tangent), at(across), at(vane)
        for sign in (-1, 1):
            lean = rng.uniform(.75, 1.15, (46, 1))
            tip = base + (sign*wide*np.cos(lean)+way*np.sin(lean))*reach*rng.uniform(.95, 1.55, (46, 1))
            barbs = np.stack([base-way*.0011, base+way*.0011, tip], axis=1).reshape(-1, 3)
            mesh.add(part, "plume", colour, barbs, np.arange(138).reshape(-1, 3))


# --- head ----------------------------------------------------------------------------------------------------------
def shako(mesh, fig, *, felt, trim, height, flare, rise=.038, band_colour=None, plume=None, emblem="ring", stone="#cbb078",
          cockade=(.0195, .0310), tassels=(2, 1), depth=0.52):
    """A hussar shako: a felt body widening a little to a top cut `rise` higher at the front, plaited lace round that edge,
    a beaded oval cockade with a stone over it, a broad plaited loop down to an emblem (`ring`: a ring of plaited lace
    round a coiled disc, or `trefoil`: an open knot), a plaited cap line from side to side
    ending in `tassels` (the wearer's right, left), hackles behind the cockade and a patent leather peak, with a strap
    (`band_colour`) over it."""
    c, base, z0 = _egg_band(fig, depth, 0.004)
    front, up = direction(0.0), np.array([0.0, 0.0, 1.0])
    side = np.cross(up, front)

    def tall(t):  # the wall's height at each angle from the front
        return height + rise*(np.clip(np.cos(t), 0., 1.)**1.15 - .3*np.clip(-np.cos(t), 0., 1.))

    def wall(t, h, lift):
        """Points at angle `t`, the share `h` of the wall's height there, `lift` in front of the felt."""
        t, h = np.broadcast_arrays(np.asarray(t, dtype=float), np.asarray(h, dtype=float))
        r = np.interp(t, angles(len(base)), base, period=TAU)*(1+(flare-1)*h) + lift
        return np.column_stack([c[0]+direction(t)[:, 0]*r, c[1]+direction(t)[:, 1]*r, z0+h*tall(t)])

    t = angles(96)
    mesh.add("shako_body", "felt", felt, *loft([wall(t, h, 0.) for h in np.linspace(0., 1., 9)], closed=True, cap_end=True))
    if band_colour:  # the chin strap, buckled up over the peak
        mesh.add("shako_band", "patent", band_colour, *band(wall(t, .010/tall(t), .001), wall(t, .021/tall(t), .001), .0022))
    # The lace: a flat ground with a plait worked along it.
    t = np.linspace(0., TAU, 481)
    mesh.add("shako_lace", "bullion", trim, *band(wall(t[:-1:5], 1-.0135/tall(t[:-1:5]), .0006), wall(t[:-1:5], 1., .0006), .0012))
    _plait(mesh, "shako_lace_plait", "bullion", trim, wall(t, 1-.0068/tall(t), .0036), up, direction(t), width=.0128, cord=.0021,
           period=.0165)

    # The knot lies on the wall: (x, z) in metres from its centre, half way up the front.
    centre, r0 = .53, base[0]*(1+(flare-1)*.53)

    def knot(xz, cord, lift, weave):
        way = np.gradient(xz, axis=0)
        normal = np.column_stack([-way[:, 1], way[:, 0]])/np.linalg.norm(way, axis=1)[:, None]
        for s in (-1, 1):  # a doubled cord
            x, z = (xz+normal*s*cord*1.05).T
            line = wall(x/r0, centre+z/tall(x/r0), lift+weave)
            mesh.add("shako_emblem", "bullion", trim, *tube(line, cord, 6, cap=False))

    a = np.linspace(0., TAU, 145)
    foot = -.018
    if emblem == "ring":  # a broad ring of plaited lace; the loop ends in it at a bar over a coiled disc and an oval
        def on(x, z, lift):
            x, z = np.broadcast_arrays(np.asarray(x, dtype=float), np.asarray(z, dtype=float))
            return wall(x/r0, centre+z/tall(x/r0), lift)

        def laid(x, z, lift, cord):
            mesh.add("shako_emblem", "bullion", trim, *tube(on(x, z, lift), cord, 6, cap=False))

        rx, rz, half = .0315, .0262, .0043
        c_, s_ = np.cos(a), np.sin(a)
        mesh.add("shako_emblem", "bullion", trim, *loft([on((rx+k)*c_, (rz+k)*s_, .0016) for k in (half, -half)], closed=False))
        ring = on(rx*c_, rz*s_, .0036)
        _plait(mesh, "shako_emblem", "bullion", trim, ring, on((rx+.001)*c_, (rz+.001)*s_, .0036)/.001-ring/.001,
               direction(rx*c_/r0), width=2*half-.0012, cord=.0015, period=.0135)
        for k in (half, -half):
            laid((rx+k)*c_, (rz+k)*s_, .0026, .0008)
        for z, ax, az, turns in ((-.0055, .0125, .0108, 5), (-.0232, .0165, .0085, 4)):
            # Each is a cord coiled in from the rim over a low dome.
            v, f = sphere(1., 8, 28)
            seat = on([0.], z, .0022)[0]
            _place(mesh, "shako_emblem", "bullion", trim, (v*[ax, .0052, az], f), seat, side, front, up)
            w = np.linspace(0., 1., 36*turns)
            r, b = 1.-.93*w, TAU*turns*w
            laid(ax*r*np.cos(b), z+az*r*np.sin(b), .0028+.0052*np.sqrt(np.clip(1-r*r, 0., 1.)), .0011)
        x = np.linspace(-1., 1., 25)
        for k in (-1, 0, 1):  # the bar that covers the loop's end
            laid(.0172*x, .0082+.0030*(1-x*x)+.0019*k, .0092-.0010*abs(k), .0012)
        for s in (-1, 1):  # a thin doubled cord from the ring to the disc on each side
            x = np.linspace(.0115, rx+half+.001, 13)
            for k in (-1, 1):
                laid(s*x, -.0035-.12*(x-.0115)+.0009*k, .0060, .0009)
        foot = .0085
    else:  # an open knot of three on a ring
        knot(np.column_stack([np.cos(a), np.sin(a)])*.0205, .0013, .0036, 0.)
        knot(.0102*np.column_stack([np.sin(a)+2*np.sin(2*a), 2*np.cos(2*a)-np.cos(a)]), .0015, .0048, .0014*np.sin(6*a))
    # The loop: three plaits side by side, from under the cockade down into the knot.
    h = np.linspace(centre+foot/tall(0.), 1., 81)
    for s in (-1, 0, 1):
        _plait(mesh, "shako_loop", "bullion", trim, wall(np.full(81, s*.0080/r0), h, .0066), side, front, width=.0092, cord=.0018,
               period=.0165)

    # The cap line wraps the actual flared, elliptical felt: a chord from ear to ear would travel inside the crown.
    t = np.linspace(-1., 1., 193)
    swag = wall(1.35*t, .53-.24*(1-t*t), .0074)
    _plait(mesh, "shako_swag", "bullion", trim, swag, up, direction(1.35*t), width=.0125, cord=.0026, period=.0225)
    size = height/.145
    for end, count, s in ((swag[0], tassels[0], -1), (swag[-1], tassels[1], 1)):
        ray = direction(s*1.35)
        v, f = sphere(.0068, 6, 10)
        mesh.add("shako_rosettes", "bullion", trim, v+end, f)
        for k in range(count):
            top = end + ray*(.0085+.003*k) - up*(.010+.050*size*k)
            mesh.add("shako_tassels", "bullion", trim, *tube(_arc_path(end, top, 0., 5), .0018, 6))
            _thread_tassel(mesh, "shako_tassels", trim, top, length=.047*size, radius=.0132*size, seed=5+k)

    # The cockade straddles the top edge: rows of beads climbing to the stone.
    ax, az = cockade
    seat = wall(np.zeros(1), 1., .0085)[0] + up*.18*az
    v, f = sphere(1.0, 8, 24)
    _place(mesh, "shako_pompon", "bullion", trim, (v*[ax, .0080, az], f), seat, side, front, up)
    for share in (1., .80, .60):
        beads = int(TAU*share*(ax+az)/2/.0040)
        b = np.linspace(0., TAU, 7*beads+1)[:, None]
        row = seat + front*(.0010+.0082*math.sqrt(1-.92*share**2)) + ax*share*np.cos(b)*side + az*share*np.sin(b)*up
        mesh.add("shako_beads", "bullion", trim, *tube(row, .0019*(1+.34*np.cos(beads*b[:, 0])), 6, cap=False))
    _place(mesh, "shako_stone", "enamel", stone, (v*[.43*ax, .0050, .43*az], f), seat+front*.0074, side, front, up)

    # The peak: a crescent of patent leather, bowed over and angled down, with a turned edge.
    t = np.linspace(-1.12, 1.12, 41)
    reach = .034*np.clip(np.cos(t/1.12*math.pi/2), 0., None)**.7 + .003
    inner = wall(t, .003/tall(t), .0028)
    rows = [inner + direction(t)*(reach*v)[:, None] - np.outer(.40*reach*v**1.5, up) for v in np.linspace(0., 1., 7)]
    mesh.add("shako_peak", "patent", "#111113", *loft(rows, closed=False))
    mesh.add("shako_peak_edge", "patent", "#111113", *tube(rows[-1], .0013, 6))
    if plume:
        _hackles(mesh, "shako_plume", plume, seat+up*.05*az-front*.012, up, side, front, height=.128, spread=.082, feathers=34)
    return z0 + height + rise + (.13 if plume else .03)


def _ostrich(mesh, pid, colour, controls, *, vane, seed=3, stations=34, barbs=4):
    """One ostrich plume: a shaft along the cubic curve of the four `controls`, clothed in soft barbs about `vane` long
    that fan out to both sides, sweep toward the tip and curl down at their ends, broad right to the rounded tip."""
    rng = np.random.default_rng(seed)
    up = np.array([0.0, 0.0, 1.0])
    root, c1, c2, tip = controls
    t = np.linspace(0.0, 1.0, 60)[:, None]
    shaft = (1 - t) ** 3 * root + 3 * (1 - t) ** 2 * t * c1 + 3 * (1 - t) * t * t * c2 + t ** 3 * tip
    mesh.add(f"{pid}_shaft", "plume", colour, *tube(shaft, np.linspace(0.0022, 0.0007, len(shaft)), 5))
    tangent = np.gradient(shaft, axis=0)
    tangent /= np.linalg.norm(tangent, axis=1, keepdims=True)
    # the vane lies in the frontal plane, so a plume hanging beside the head shows its full width from the front
    # (taken square to the vertical, the side vanished where the shaft hangs straight down and the barbs collapsed
    # into a strand)
    side = np.cross(tangent, np.array([0.0, 1.0, 0.0]))
    flat = np.linalg.norm(side, axis=1) < 0.2
    side[flat] = np.cross(tangent[flat], up)
    side /= np.maximum(np.linalg.norm(side, axis=1, keepdims=True), 1e-9)
    verts, faces = [], []
    for s in np.linspace(0.04, 0.99, stations):
        k = int(round(s * (len(shaft) - 1)))
        base, tg, sd = shaft[k], tangent[k], side[k]
        nrm = np.cross(sd, tg)
        full = min(1., .25 + 2.6 * s) * (1.0 - .22 * s)  # an ostrich plume ends broad and round
        for sign in (-1, 1):
            for j in range(barbs):
                # Each strand leaves the quill at its own slant, then falls under its own weight.
                fan = rng.uniform(-1.05, 1.15)
                d = sign * sd * math.cos(fan) + nrm * math.sin(fan) + tg * rng.uniform(0.4, 1.3 + 1.5 * s)
                d /= np.linalg.norm(d)
                ln = vane * full * rng.uniform(0.6, 1.2)
                curl = ln * rng.uniform(0.35, 1.05)
                sway = (sd * rng.uniform(-.16, .16) + nrm * rng.uniform(-.2, .2)) * ln
                pts = [base + d * ln * (u - .22 * u * u) - up * curl * u * u + sway * u * u * u for u in np.linspace(0, 1, 5)]
                w = 0.0019 * (0.6 + full)
                start = len(verts)
                for u, p in zip(np.linspace(0, 1, 5), pts):
                    half = w * (1.0 - 0.8 * u) / 2
                    verts += [p - tg * half, p + tg * half]
                for i in range(4):
                    a = start + 2 * i
                    faces += [(a, a + 2, a + 3), (a, a + 3, a + 1)]
    mesh.add(f"{pid}_barbs", "plume", colour, np.asarray(verts), np.asarray(faces))
    # The soft body of the plume: two crossed ribbons along the shaft under a long pile that falls away from it all
    # round. Ribbons much broader than this made a solid leaf of it from the side.
    keep = np.arange(0, len(shaft), 2)
    nrm_all = np.cross(side, tangent)
    for o, across in enumerate((side, nrm_all)):
        rows = []
        for i in keep:
            u = i / (len(shaft) - 1)
            half = vane * 0.26 * math.sin(math.pi * min(1.0, 0.08 + u * 1.05)) ** 0.6
            rows.append([shaft[i] + across[i] * half * w - up * half * 0.25 * w * w for w in (-1.0, -0.5, 0.0, 0.5, 1.0)])
        mesh.add(f"{pid}_fluff{o}", "fur", colour, *loft(np.asarray(rows), closed=False), pile=vane * 0.64)


def _eagle_plate(mesh, pid, brass, rings, z, scale, lift):
    """Illustrative embossed bird within the chart's brass-plate marks.
    Project the relief onto the front of the actual loft, including its taper."""
    n = len(rings[0])
    front = np.arange(-n//4, n//4+1)
    levels = np.array([r[0, 2] for r in rings])
    unit = np.asarray(scale)*.001

    def mount(v, f):
        x, h, relief = v.T
        x = rings[0][0, 0] + x*unit[0]
        h = z + h*unit[1]
        depth = np.array([np.interp(x, r[front, 0], r[front, 1]) for r in rings])
        j = np.searchsorted(levels, h)
        if j.min() == 0 or j.max() >= len(levels):
            raise ValueError(f"{pid} beyond the crown")
        t = (h-levels[j-1])/(levels[j]-levels[j-1])
        k = np.arange(len(x))
        y = (1-t)*depth[j-1, k] + t*depth[j, k]
        mesh.add(pid, "brass", brass, np.column_stack([x, y-lift-relief*.001, h]), f)

    def feather(a, b, width, raised=0.):
        a, b = np.array(a), np.array(b)
        d = b-a
        cross = np.array([d[1], -d[0]])/np.linalg.norm(d)
        rows = []
        for t in np.linspace(0., 1., 8):
            w = np.linspace(-1., 1., 5)
            # Keep at least 0.15 mm between neighbouring tip samples
            # on the smaller plate, even on the narrowest crest.
            swell = .33+.67*math.sin(math.pi*t)**.6
            xy = a+t*d+np.outer(w*width*swell, cross)
            rows.append(np.column_stack([xy, raised+1.6*swell*(1-w*w)]))
        mount(*loft(rows, closed=False))

    # Local coordinates in a 110 by 60 mm spread. Each wing rises to a wrist beside the neck and sweeps out and down to
    # its point. The flight feathers fan with it, the inner ones hanging and the outer ones lying along the leading edge.
    lead = np.array([(4.5, 4.), (9., 13.5), (16., 20.5), (25., 18.5), (35.5, 11.), (45.5, .5), (54.3, -10.5)])
    trail = np.array([(8., -3.), (14.5, -6.), (23., -8.), (32.5, -10.), (42., -12.), (49.5, -13.), (54.3, -10.5)])

    def at(line, t):
        return np.array([np.interp(t, np.linspace(0., 1., len(line)), c) for c in line.T])
    for sign in (-1, 1):
        flip = np.array([sign, 1.])
        for t in np.linspace(0., 1., 11):
            feather(flip*at(lead, .08+.6*t), flip*at(trail, t), 2.7)
        for t, reach, raised, width in [*((t, .60, 1.3, 2.3) for t in np.linspace(.04, .94, 9)),
                                        *((t, .32, 2.3, 1.9) for t in np.linspace(.08, .88, 8))]:
            a = at(lead, .08+.6*t)
            feather(flip*a, flip*(a+reach*(at(trail, t)-a)), width, raised)
        for a, b in pairwise(lead):
            feather(flip*a, flip*b, 1.5, 3.2)
        # A feathered thigh, the shank below it and three talons.
        feather((sign*4., -9.), (sign*13., -19.5), 3.6, 2.4)
        feather((sign*11.5, -18.), (sign*17., -22.5), 1.5, 3.2)
        for dx, dy in ((5.5, .6), (4.5, -2.2), (1.5, -3.6)):
            feather((sign*16., -21.8), (sign*(16.+dx), -21.8+dy), 1., 3.4)
    for i in range(-3, 4):
        feather((i*.8, -12.), (i*4.2, -30.+.35*i*i), 2.3, 1.2+.3*(3-abs(i)))
    # The breast is covered in short feathers, laid from the tail up so that each row covers the roots of the one below.
    feather((0., -16.), (0., 15.), 8.2, 2.2)
    for k, y in enumerate((-9.5, -5.5, -1.5, 2.5, 6.5)):
        count = 4 if k % 2 else 3
        for i in range(count):
            x = (i-(count-1)/2)*4.
            feather((x*.9, y+2.8), (x, y-3.4), 1.9, 3.5-.055*x*x)
    # The neck, the crowned head turned to one side and its hooked beak.
    feather((.4, 5.), (-1.4, 22.), 5.6, 3.2)
    feather((2., 20.4), (-6.4, 19.8), 3.2, 3.8)
    feather((-5., 20.2), (-9.8, 19.2), 1.6, 3.8)
    feather((-9.2, 19.8), (-10.6, 16.4), .9, 3.8)
    feather((-5.2, 23.8), (2.4, 24.), 1.1, 4.)
    for i in range(-1, 2):
        feather((i*2.3-1.4, 23.8), (i*3.3-1.4, 30.-.8*abs(i)), 1.2, 4.)
    # The sceptre in one claw, the orb and its cross in the other.
    feather((-12., -26.), (-36., -8.5), 1.2, 4.)
    feather((-34., -10.6), (-39.5, -5.6), 2.4, 4.2)
    feather((-35.6, -5.4), (-39.4, -9.8), 1.1, 4.4)
    feather((20.6, -24.6), (29.4, -20.2), 4.4, 3.6)
    feather((28., -20.8), (33.4, -18.), 1., 4.)
    feather((29.6, -16.8), (32., -21.6), .9, 4.)


def jaeger_shako(mesh, fig, *, felt, band_colour, piping, height, depth=0.54):
    """A straight Jäger shako: a dark green body on a black band, the crown piped red, a black leather peak bound in
    brass, the eagle plate and a cockade at the front."""
    c, base, z0 = _egg_band(fig, depth, 0.004)
    # a soft cap: straight over the band, the crown swelling out above it and rounding over to a flat top
    # photo: the crown flares well out over the band, widest just under the flat top
    profile_ = ((0.0, 1.0), (0.25, 1.03), (0.5, 1.1), (0.75, 1.18), (0.9, 1.21), (0.97, 1.12), (1.0, 0.8))
    rings = [_scaled_ring(c, base, z0 + height * h, r) + direction(0.0) * 0.006 * h for h, r in profile_]
    v, f = loft(rings, closed=True, cap_end=True)
    mesh.add("shako_body", "felt", felt, v, f)
    # The deep black band follows the crown up to its middle, where the eagle lies half on it.
    wrap = [_scaled_ring(c, base, z0 + height*h - .001*(h == 0.), np.interp(h, *zip(*profile_)), add) + direction(0.)*.006*h
            for h, add in ((0., .0002), *((h, .0016) for h in np.linspace(0., .5, 5)), (.5, .0002))]
    mesh.add("shako_band", "felt", band_colour, *loft(wrap))
    top = rings[4]  # the piping round the crown's widest edge
    path = np.concatenate([top, top[:1]])
    v, f = tube(path, 0.002, 6, cap=False)
    mesh.add("shako_piping", "felt", piping, v, f)
    front, up = direction(0.0), np.array([0.0, 0.0, 1.0])
    side = np.cross(up, front)
    # photo: a big eagle spread across the crown, between the band and the cockade
    _eagle_plate(mesh, "shako_eagle", "#e2bd62", rings, z0+.5*height, (1.08, 1.12), .0038)
    cock = np.array([c[0], c[1], z0+height-.004]) + front * (base[0] * 1.2 + 0.006 * 0.9 + 0.004)
    for r, col in ((0.0145, "#151515"), (0.0112, "#e9e6df"), (0.0070, "#a51c24"), (0.0032, "#151515")):
        v, f = _disc(r, 0.003, 24)
        _place(mesh, f"shako_cockade_{col}", "felt", col, (v, f), cock + front * (0.0145 - r) * 0.3, side, up, front)
    for r, size, count, col in ((.0148, .0022, 22, "#151515"), (.0106, .0015, 24, "#e9e6df")):  # its gathered edges
        v, f = sphere(size, 5, 8)
        for a in angles(count):
            _place(mesh, f"shako_cockade_{col}", "felt", col, (v, f),
                   cock + front * (.0145-r)*.3 + front*.0022 + r*(math.cos(a)*side + math.sin(a)*up), side, up, front)
    _peak(mesh, c, base, z0, .030, "#111111", "#c9a24a", material="patent", rim=.0021)
    return z0 + height + 0.02


def _peak(mesh, c, base, z0, reach, colour, binding=None, span=1.1, droop=0.5, material="leather", rim=.0016):
    t = np.linspace(-span, span, 26)
    inner = np.array([np.array([c[0], c[1], z0 + 0.003]) + direction(a) * (base[int(round(np.mod(a, TAU) / TAU * 96)) % 96] + 0.003) for a in t])
    w = reach * np.clip(np.cos(t / span * math.pi / 2), 0.0, None) ** 0.7 + 0.004
    outer = np.array([p + direction(a) * ww - np.array([0, 0, ww * droop]) for p, a, ww in zip(inner, t, w)])
    n = len(t)
    v = np.concatenate([inner, outer])
    f = [(i, i + 1, n + i + 1) for i in range(n - 1)] + [(i, n + i + 1, n + i) for i in range(n - 1)]
    mesh.add("peak", material, colour, v, f)
    if binding:
        tv, tf = tube(outer, rim, 6)
        mesh.add("peak_binding", "brass", binding, tv, tf)


def fez(mesh, fig, *, colour, height, taper, tassel=None, depth=0.55):
    """A tall tapered felt fez with a round tip and, at age 5, a tassel falling over the right side."""
    c, base, z0 = _egg_band(fig, depth, 0.006)
    rings = [_scaled_ring(c, base, z0 + height * k / 5, 1.0 - (1.0 - taper) * k / 5) for k in range(5)]
    # The blocked felt turns over a soft edge onto the tip.
    a = np.linspace(0., math.pi/2, 5)
    rings += [_scaled_ring(c, base, z0 + height - .007*(1-math.sin(t)), taper + (1-taper)*.01 - .06*(1-math.cos(t))) for t in a]
    v, f = loft(rings, closed=True, cap_end=True)
    mesh.add("fez", "felt", colour, v, f)
    if tassel:
        # The cord lies across the tip, turns over its rounded edge and drops down the wall; the tassel hangs against
        # the felt, which widens on the way down, to just past the brim.
        right, up = direction(-math.pi / 2), np.array([0., 0., 1.])
        r, drop, radius = base[72], .030, .0135
        slope = r * (1. - taper) / height
        turn = np.linspace(0., math.pi/2, 7)[:, None]
        corner = r * (taper - .05) * right + (height - .007) * up
        path = np.vstack([np.linspace(up * (height + .0032), corner + .0102 * up, 8, endpoint=False),
                          corner + np.sin(turn) * (.05 * r + .0032) * right + np.cos(turn) * .0102 * up])
        side = path[-1]
        path = np.vstack([path, [side + k * (right * (drop * slope + .0055) * k - up * drop) for k in np.linspace(.2, 1., 5)]])
        path += [c[0], c[1], z0]
        mesh.add("fez_cord", "cloth", tassel, *tube(path, .0022, 6))
        length = height - .007 - drop + .008
        _thread_tassel(mesh, "fez_tassel", tassel, path[-1], length=length, radius=radius, material="cloth",
                       lean=right * (slope * length + .0065))
    v, f = sphere(.0055, 6, 12)
    mesh.add("fez_button", "felt", tassel or colour, v + [c[0], c[1], z0 + height + .003], f)
    return z0 + height + 0.01


def _tilted_band(fig, tilt, rise):
    """The plane of a hat worn on the back of the head: tilted back `tilt` radians and `rise` of the head's half height
    along its own normal from the egg's centre. Returns its origin, its normal toward the crown, the direction in it at
    angle a from the brow, and how far along that direction it meets the egg."""
    centre, axes = stage_egg(fig)
    nrm = np.array([0.0, math.sin(tilt), math.cos(tilt)])
    brow = np.array([0.0, -math.cos(tilt), math.sin(tilt)])
    p0 = centre + nrm * (axes[2] * rise)

    def u_of(a):
        return np.multiply.outer(np.sin(a), [1.0, 0.0, 0.0]) + np.multiply.outer(np.cos(a), brow)

    def egg_t(a):
        u, d = u_of(a) / axes, (p0 - centre) / axes
        qa, qb, qc = (u * u).sum(-1), 2 * (u @ d), d @ d - 1.0
        return (-qb + np.sqrt(qb * qb - 4 * qa * qc)) / (2 * qa)
    return p0, nrm, u_of, egg_t


def turban_fez(mesh, fig, *, fez_colour, turban, spray, height=0.075, tilt=.48, rise=.25):
    """A low rust-red fez worn back on the head, a yellow cord spray embroidered on its front and a mid-blue turban band
    wound close round its base."""
    p0, nrm, u_of, egg_t = _tilted_band(fig, tilt, rise)
    rays = angles(96)
    base = egg_t(rays) + .004

    def ring_at(h, scale=1., add=0.):
        return p0 + np.multiply.outer(np.broadcast_to(h, (96,)), nrm) + u_of(rays) * (base * scale + add)[:, None]
    turn = np.linspace(0., math.pi/2, 5)  # the blocked felt turns over a soft edge onto the tip
    rings = [ring_at(h, 1.0 - .06*h/height) for h in (0., .02, .04, height - .011)]
    rings += [ring_at(height - .011*(1-math.sin(a)), 1.0 - .06*(height-.011)/height - .11*(1-math.cos(a))) for a in turn[1:]]
    mesh.add("fez", "felt", fez_colour, *loft(rings, closed=True, cap_end=True))
    # The folded wrap finishes at 30 mm, each turn tucked inside the one below. Keep the crossed turns below
    # the yellow cordwork, whose stem begins 36 mm above the lower edge.
    for k, (lift, cross) in enumerate(((0., .004), (.008, -.004), (.016, .003))):
        h = lift + cross*np.sin(rays)
        lo, hi = ring_at(h, 1., .0070 - .0018*k), ring_at(h + .014, .985, .0070 - .0018*k)
        mesh.add("turban", "cloth", turban, *band(lo, hi, .003))
        mesh.add("turban", "cloth", turban, *tube(np.vstack([hi, hi[:1]]) + nrm*.0008, .0022, 6, cap=False))
    # The six embroidered lines of the crown draft, in mm from front centre.
    def cord(x, y, width):
        h = np.asarray(y)*.001
        theta = np.asarray(x)*.001/(base[0]*(1-.06*h/height))
        r = np.interp(theta, rays, base, period=TAU)*(1-.06*h/height)
        p = p0 + u_of(theta)*(r+.0012)[:, None] + np.outer(h, nrm)
        mesh.add("fez_spray", "bullion", spray, *tube(p, width*.0005, 6))

    cord([0, 0], [36, 54], 2)
    for x in (-5.16, 0., 5.16):
        cord([0, x], [54, 61.37 if x else 63], 3)
    t, a = np.linspace(0., 1., 13), np.linspace(0., TAU, 17)[1:]
    for sign in (-1, 1):
        cord(sign*np.r_[4+30*t, 34+5*np.sin(a)],
             np.r_[40+8*np.sin(math.pi*t), 45-5*np.cos(a)], 2)
    return float(max(r[:, 2].max() for r in rings)) + .004


def pickelhaube(mesh, fig, *, leather, brass, depth=0.45):
    """A costume Pickelhaube: a black leather skull over the head, front and rear peaks, a head band, a spike on a
    round bell, the eagle plate, side rosettes and a chin strap with square brass slides."""
    c, base, z0 = _egg_band(fig, depth, 0.006)
    crown = fig.top + 0.014
    rings = []
    # End the dome with one apex. A 96-point ring at the pole
    # collapses into coincident vertices in the packed geometry.
    for k in range(8):
        a = math.pi / 2 * k / 8
        rings.append(_scaled_ring(c, base, z0 + (crown - z0) * math.sin(a), math.cos(a) * 0.98 + 0.02))
    v, f = loft(rings, closed=True, cap_end=True)
    v[-1] = [c[0], c[1], crown]
    mesh.add("helmet_skull", "patent", leather, v, f)
    _peak(mesh, c, base, z0, 0.035, leather, brass, span=1.0, droop=0.55, material="patent", rim=.0023)
    # the rear peak: a neck guard sloping down at the back
    t = np.linspace(math.pi - 1.2, math.pi + 1.2, 24)
    inner = np.array([np.array([c[0], c[1], z0 + 0.004]) + direction(a) * (base[int(round(np.mod(a, TAU) / TAU * 96)) % 96]) for a in t])
    w = 0.04 * np.clip(np.cos((t - math.pi) / 1.2 * math.pi / 2), 0.0, None) ** 0.6 + 0.004
    outer = np.array([p + direction(a) * ww - np.array([0, 0, ww * 0.8]) for p, a, ww in zip(inner, t, w)])
    n = len(t)
    v = np.concatenate([inner, outer])
    f = [(i, i + 1, n + i + 1) for i in range(n - 1)] + [(i, n + i + 1, n + i) for i in range(n - 1)]
    mesh.add("helmet_rear_peak", "patent", leather, v, f)
    up = np.array([0.0, 0.0, 1.0])
    top = np.array([c[0], c[1], crown - 0.004])
    # A short spike drawn up from a wide bell, which sits on a plain collar.
    turned = ((0., .0165), (.0045, .0160), (.0060, .0195), (.0075, .0212), (.0090, .0212), (.0105, .0196), (.0135, .0148),
              (.0175, .0104), (.0230, .0070), (.0300, .0044), (.0380, .0025), (.0460, .0012), (.0510, .0005))
    mesh.add("helmet_spike", "brass", brass,
             *loft([ring(top[:2], np.full(32, r), top[2] + h) for h, r in turned], cap_start=True, cap_end=True))
    _eagle_plate(mesh, "helmet_eagle", brass, rings, z0+.051, (.96, .90), .001)
    # Worn up over the peak. The 15 mm strap passes through two open slides.
    for s in (-1, 1):
        t = np.linspace(0., s*math.pi/2, 33)
        ray = direction(t)
        radii = np.interp(t, angles(len(base)), base, period=TAU)
        strap = [c[0], c[1], z0+.0200] + ray*(radii+.003)[:, None]
        strap[:, 2] += .0035*np.sin(t)**2
        rows = [strap + dr*ray + dh*up for dr, dh in
                [(0., -.0075), (.002, -.0075), (.002, .0075), (0., .0075), (0., -.0075)]]
        v, f = loft(rows, closed=False)
        mesh.add("helmet_chin_strap", "leather", leather, v, f if s<0 else f[:, ::-1])
        normal = ray[-1]
        _place(mesh, "helmet_rosettes", "brass", brass, _disc(.010, .004, 20),
               strap[-1]+normal*.002, np.cross(up, normal), up, normal)
        normal = ray[7]
        side = np.cross(up, normal)
        for sign in (-1, 1):
            for x, z, width, height in ((0., .0100, .0235, .0032), (.0102, 0., .0032, .0172)):
                at = strap[7]+.0030*normal+sign*(x*side+z*up)
                _place(mesh, "helmet_slides", "brass", brass, box((width, height, .003)), at, side, up, normal)
    return crown + 0.047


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


def viking_helmet(mesh, fig, *, dome, metal, horn, depth=0.36, horns=1.0, steel=False):
    """A costume helmet on the stage's plain head: a dome over the egg, leather or `steel`, a riveted brow band `depth` of
    the head's height below its top, one broad riveted band from front to back, and two smooth horns (`horns` times the
    base size) that leave the sides almost level, turn up beside the dome and darken to their points."""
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
    mesh.add("helmet_dome", "iron" if steel else "leather", dome, *loft(rings, closed=True, cap_end=True))
    lower, upper = shell(phi0, 0.001), shell(min(phi0 + 0.034 / axes[2], math.pi / 2 - 0.2), 0.001)
    upper[:, 2] = np.maximum(upper[:, 2], lower[:, 2] + 0.031)
    mesh.add("helmet_brow_band", "iron", metal, *band(lower - [0, 0, 0.002], upper, 0.003))
    # The broad flat band over the crown, in a front and a back half.
    for th in (0., math.pi):
        d, across = direction(th), direction(th + math.pi/2)
        r = float(_egg_radius(axes, th)) + gap
        ph = np.linspace(phi0 + .030/axes[2], math.pi/2, 14)  # its ends are tucked under the brow band
        line = np.array([[*(centre[:2] + d[:2]*r*math.cos(p)), centre[2] + (axes[2]+gap)*math.sin(p)] for p in ph])
        out = np.array([d*math.cos(p) + [0., 0., math.sin(p)] for p in ph])
        half = np.linspace(.020, .016, len(ph))[:, None]*across
        # A broad band bows with the dome it crosses: its edges lie lower than its middle.
        sag = .0022*out
        mesh.add("helmet_straps", "iron", metal, *loft(np.stack([line-half+.0005*out-sag,
                 line-half*.8+.003*out-sag*.4, line+.003*out+sag*.4, line+half*.8+.003*out-sag*.4,
                 line+half+.0005*out-sag], axis=1), cap_start=True, cap_end=True))
        for k in range(2, len(ph)-1, 3):
            v, f = sphere(.0036, 6, 10)
            mesh.add("helmet_strap_rivets", "iron", "#8d8474", v + line[k] + .0032*out[k], f)
    zr = z0 + 0.015
    ring_scale = math.cos(math.asin(float(np.clip((zr - centre[2]) / axes[2], -0.99, 0.99))))
    for a in angles(12):
        r = float(_egg_radius(axes, a)) * ring_scale + gap + 0.0042
        v, f = sphere(0.0038, 6, 10)
        mesh.add("helmet_rivets", "iron", metal, v + centre * [1, 1, 0] + direction(a) * r + [0, 0, zr], f)
    zh = z0 + 0.050
    h_scale = math.cos(math.asin(float(np.clip((zh - centre[2]) / axes[2], -0.99, 0.99))))
    crown = centre[2] + axes[2] + gap
    for s_ in (-1, 1):
        a = s_ * math.pi / 2
        out = direction(a)
        root = np.array([centre[0], centre[1], zh]) + out * (float(_egg_radius(axes, a)) * h_scale + gap - 0.004)
        u = np.linspace(0., 1., 121)
        pts = (root + np.outer(.050*horns*np.sin(math.pi*.76*u), out) + np.outer(.068*horns*u**1.45, [0., 0., 1.])
               + np.outer(.008*horns*u, direction(0.0)))
        radii = .0018 + (.0235*horns**.5 - .0018)*(1-u)**.72
        # The bone is stained at the root and shades to near black at the point: one colour to a part, so in short lengths.
        bone, dark = (np.array([int(c[k:k+2], 16) for k in (1, 3, 5)]) for c in (horn, "#2b231d"))
        stops = [0, 8, 16, 24, *range(56, 105, 6), 120]
        _, n1, n2 = frame_along(pts)
        ring_at = np.linspace(0., TAU, 20, endpoint=False)[:, None]
        hoops = [p+r*(np.cos(ring_at)*a+np.sin(ring_at)*b) for p, r, a, b in zip(pts, radii, n1, n2)]
        for k, (lo, hi) in enumerate(pairwise(stops)):
            mid = (u[lo]+u[hi])/2
            shade = float(np.clip((mid-.42)/.42, 0., 1.))**1.2 + .34*max(0., 1-mid/.2)
            tint = "#%02x%02x%02x" % tuple(np.rint(bone+(dark-bone)*min(shade, 1.)).astype(int))
            mesh.add(f"helmet_horns_{k}", "bone", tint, *loft(hoops[lo:hi+1], cap_end=hi == 120))
        # The horn is let into a bound leather socket.
        way = pts[2] - pts[0]
        way /= np.linalg.norm(way)
        a = np.linspace(0., TAU, 25)[:, None]
        u1 = np.cross(way, up_ := np.array([0., 0., 1.]))
        u1 /= np.linalg.norm(u1)
        mesh.add("helmet_sockets", "leather", metal, *tube(
            pts[3] + (radii[0]*1.02)*(np.cos(a)*u1 + np.sin(a)*np.cross(way, u1)), .0036, 8, cap=False))
    return max(crown, zh + 0.07 * horns)


def _slashed_sector(mesh, pid, colour, lining, surface, start, end, slits):
    """Split a crown sector along its radial marks. The lining and both
    cut edges share their boundary samples, including the two slit tips."""
    mid = (start+end)/2
    stations = sorted(set(np.linspace(0., 1., 14)).union(
        *(np.linspace(lo, hi, 11) for lo, hi, _ in slits)))
    left, right = [], []
    panels = [[] for _ in slits]
    for u in stations:
        width = 0.
        for panel, (lo, hi, half) in zip(panels, slits):
            if not lo <= u <= hi:
                continue
            t = (u-lo)/(hi-lo)
            swell = 0. if u in (lo, hi) else math.sin(math.pi*t)**1.15  # a lens, pointed at both ends
            tangent = surface(u, mid+.001)-surface(u, mid-.001)
            width = half*swell*.002/np.linalg.norm(tangent)
            outward = np.cross(surface(u+.001, mid)-surface(u-.001, mid), tangent)
            outward /= np.linalg.norm(outward)
            row = []
            for w in np.linspace(-1., 1., 7):
                fold = .88+.12*math.cos(2*TAU*w + 3*t)
                row.append(surface(u, mid+width*w) + outward*.5*half*swell*(1-w*w)**.6*fold)
            panel.append(row)
        left.append([surface(u, a) for a in np.linspace(start, mid-width, 7)])
        right.append([surface(u, a) for a in np.linspace(mid+width, end, 7)])
    for rows, name, dye in [(left, pid, colour), (right, pid, colour),
                            *((panel, pid+"_lining", lining) for panel in panels)]:
        v, f = loft(rows, closed=False)
        # At the pole and slit tips a row contracts to one point.
        a, b, c = v[f].transpose(1, 0, 2)
        keep = np.linalg.norm(np.cross(b-a, c-a), axis=1) > 1e-12
        mesh.add(name, "cloth", dye, v, np.asarray(f)[keep, ::-1])


def tellerbarett(mesh, fig, *, segments, puffs, ring_colour, band_colour, plumes, radius=.15, depth=0.3):
    """A soft Landsknecht bonnet on the stage's plain head: a puffed crown of eight segments standing over the head, two
    of them meeting at the centre front, and a dark underside turning in to a velvet head band; each segment slashed
    twice, side by side, over a contrasting puff; a plume on each side; worn tilted down to the wearer's left.
    `segments` run from the centre front round by the wearer's left."""
    centre, axes = stage_egg(fig)
    z0 = fig.band_z(depth)
    ring_scale = math.cos(math.asin(float(np.clip((z0 - centre[2]) / axes[2], -0.99, 0.99))))

    def head_r(a):
        return float(_egg_radius(axes, a)) * ring_scale + 0.005

    def flat_ring(z, extra=0.0):
        return np.array([[centre[0] + direction(a)[0] * (head_r(a) + extra), centre[1] + direction(a)[1] * (head_r(a) + extra), z]
                         for a in angles(96)])
    mesh.add("bonnet_band", "cloth", band_colour, *band(flat_ring(z0, 0.001), flat_ring(z0 + 0.028, 0.001), 0.004))
    big = radius
    # A big soft velvet beret, a pouf rather than a disc. Its front stands upright from the black head band on the brow
    # to a cushioned top about 60 mm over the head; it barely projects forward, billows out widest over the ears and
    # falls there to the cheek, curving back in under itself (a flat disc with dropped sides read as a tricorn, flat
    # side flaps as a bicorn). Each segment's own cloth turns under the edge to meet the black band. Per direction the
    # profile is a quarter-plus of a squared-off ellipse about a centre over the band.
    up = np.array([0.0, 0.0, 1.0])
    tilt = 0.08  # radians, down to the wearer's left (+x)
    az = .070
    hc = centre[2] + axes[2] + 0.062 - az - z0  # the pouf's centre over the band
    crown = hc + az

    def spread(a):  # the pouf's half-width in direction a: little to the front, most to the sides
        return big * (0.74 + 0.26 * math.sin(a) ** 2 + 0.1 * max(0.0, -math.cos(a)))

    def fall(a):  # how far the pouf's lower half falls: none at the brow, most over the ears
        return .032 * math.sin(a) ** 2 + .016 * max(0.0, -math.cos(a))

    def at(a, rho, h):
        d = direction(a)
        p = np.array([centre[0] + d[0] * rho, centre[1] + d[1] * rho, z0 + h])
        p[2] += -math.sin(tilt) * (p[0] - centre[0])
        return p

    def profile(a, phi):  # phi 0 at the top, pi/2 the widest, toward pi under the pouf
        w = math.sin(min(phi, math.pi / 2)) ** 2 + max(0.0, phi - math.pi / 2)  # how much of the fall applies
        c = math.cos(phi)
        # The underside is half as deep as the crown: the brim's edge stays at the brow in front.
        return spread(a) * abs(math.sin(phi)) ** .64, hc + (az if c > 0 else -.5*az) * abs(c) ** .64 - fall(a) * w

    def phi_end(a):  # where the underside comes back in to the head
        hr = head_r(a) + 0.008
        for phi in np.linspace(math.pi / 2, math.pi, 200):
            if profile(a, phi)[0] <= hr:
                return float(phi)
        return math.pi

    phi_top = 0.56 * math.pi  # the slashed top runs just past the widest point

    def surface(u, a):
        puff = .006*math.sin(math.pi*u)**2*(.4*math.sin(16*a+2*u)-math.cos(8*a))  # each segment bulges between seams
        rho, h = profile(a, phi_top * u)
        return at(a, rho + puff * math.sin(phi_top * u), h + puff * math.cos(phi_top * u))

    def under(a):  # from the slashed top's edge round under the pouf, then the black band up to the head band
        pe = phi_end(a)
        lower = [profile(a, phi) for phi in np.linspace(phi_top, pe, 9)]
        hr = head_r(a) + 0.004
        x_lo, z_lo = lower[-1]
        band_rows = [(x_lo + (hr - x_lo) * v, z_lo + (0.028 - z_lo) * v) for v in np.linspace(0.0, 1.0, 4)]
        return lower, band_rows

    for k in range(8):
        a0, a1 = TAU * k / 8, TAU * (k + 1) / 8  # segments 7 and 0 meet at the centre front
        sweep = np.linspace(a0, a1, 13)
        # Two openings side by side, one on each half of the wedge, cut 58 x 23 mm on the crown's upright side. `low` is
        # the height of an opening's middle over the edge where the cloth turns under.
        for i, low in enumerate((.052, .046)):
            us = np.linspace(0., 1., 201)
            line = np.array([surface(u, a0+(a1-a0)*(i+.5)/2) for u in us])
            run = np.r_[0., np.cumsum(np.linalg.norm(np.diff(line, axis=0), axis=1))]
            _slashed_sector(mesh, f"bonnet_top_{k}", segments[k], puffs[k % len(puffs)], surface,
                            a0+(a1-a0)*i/2, a0+(a1-a0)*(i+1)/2,
                            [(*np.interp([run[-1]-low-.029, run[-1]-low+.029], run, us), .0130)])
        profiles = [under(a) for a in sweep]
        rows = [[at(a, *pr[0][i]) for a, pr in zip(sweep, profiles)] for i in range(9)]
        mesh.add(f"bonnet_under_{k}", "cloth", segments[k], *loft(rows[:6], closed=False))
        rows = rows[5:] + [[at(a, *pr[1][i]) for a, pr in zip(sweep, profiles)] for i in range(1, 4)]
        mesh.add("bonnet_ring", "cloth", ring_colour, *loft(rows, closed=False))
    # Two ostrich plumes to a side, one colour each. Their quills start behind the crown; they run along its back edge, so
    # that only the tips of their barbs show over it, then curl out over the brim and fall beside the cheek.
    for s_, colour in zip((-1, 1), plumes):
        for j, path in enumerate((
                ((.030, .105, .040), (.110, .115, .100), (.245, .070, .088), (.222, .035, -.085)),
                ((.055, .100, .020), (.150, .125, .075), (.215, .105, .030), (.180, .085, -.110)))):
            controls = [np.array([centre[0]+s_*x, centre[1]+y, z0+hc+h-math.sin(tilt)*s_*x]) for x, y, h in path]
            _ostrich(mesh, f"bonnet_plume_{s_}_{j}", colour, controls, vane=.066, seed=5 + 3 * j + (s_ > 0), stations=84)
    return z0 + crown + 0.12


def beret(mesh, fig, *, crown, band_colour, piping, puffs, depth=0.36, tilt=0.0, radius=.145, height=.078):
    """A blue crown gathered into a green band piped in pink, slashed all round with pink puffs. With a tilt (radians)
    the band lies in a plane through the egg tilted back that far from level, as a beret worn on the back of the head:
    the band frames the face and the crown fans out behind it."""
    if tilt:
        p0, nrm, u_of, egg_t = _tilted_band(fig, tilt, .08)
    else:
        c, base, z0 = _egg_band(fig, depth, 0.004)
        p0, nrm = np.array([c[0], c[1], z0]), np.array([0.0, 0.0, 1.0])

        def u_of(a):
            return direction(a)

        def egg_t(a):
            return float(np.interp(a, angles(len(base)), base, period=TAU)) - 0.004
    rays = angles(240)
    base_r = np.array([egg_t(a) + 0.004 for a in rays])

    def ring_at(lift, extra):
        return np.array([p0 + nrm * lift + u_of(a) * (r + extra) for a, r in zip(rays, base_r)])
    band_h = .03 if tilt else .02  # photo: worn back, the broad band frames the face
    v, f = band(ring_at(0.0, 0.001), ring_at(band_h, 0.001), 0.004)
    mesh.add("beret_band", "cloth", band_colour, v, f)
    pts = ring_at(0.002, 0.006)
    v, f = tube(np.concatenate([pts, pts[:1]]), 0.002, 6, cap=False)
    mesh.add("beret_piping", "cloth", piping, v, f)
    lift0 = band_h - .001
    # The disc of the given radius from pole to band. Fit the swell of each meridian to that length, then use distance
    # on the cut for the slashes. This constrains the modelled silhouette only. The folds are illustrative.
    rim = base_r[:, None]
    t = np.linspace(0., 1., 97)
    fold = .008*np.cos(10*rays + .4*np.sin(3*rays))
    pleat = .0042*np.cos(20*rays + .5*np.sin(7*rays))  # drawn up at the band, spent halfway to the pole
    z = height*(1-t*t) + fold[:, None]*6*t*t*(1-t) + pleat[:, None]*9*t**5*(1-t)
    dz = np.diff(z)

    def profile(swell):
        r = rim*t*(2-t) + swell*4*t*(1-t)
        return r, np.hypot(np.diff(r), dz)

    lo, hi = np.zeros_like(rim), np.full_like(rim, .1)
    if np.any(profile(lo)[1].sum(1) > radius) or np.any(profile(hi)[1].sum(1) < radius):
        raise ValueError("beret crown cannot reach the band at the cut radius")
    for _ in range(16):
        mid = (lo+hi)/2
        short = profile(mid)[1].sum(1, keepdims=True) < radius
        lo, hi = np.where(short, mid, lo), np.where(short, hi, mid)
    r, ds = profile((lo+hi)/2)
    lengths = np.column_stack((np.zeros(len(rays)), np.cumsum(ds, axis=1)))

    def surface(u, a):
        k, w = divmod(a*len(rays)/TAU, 1.)
        i, j = int(k) % len(rays), int(k+1) % len(rays)
        def at(values):
            return ((1-w)*np.interp(u*radius, lengths[i], values[i])
                    + w*np.interp(u*radius, lengths[j], values[j]))
        return p0 + nrm * (lift0 + at(z)) + u_of(a) * at(r)

    for k in range(10):
        _slashed_sector(mesh, "beret_crown", crown, puffs, surface, TAU*(k-.5)/10, TAU*(k+.5)/10,
                        [((radius - .049)/radius, (radius - .009)/radius, .010)])
    return float(max(surface(u, a)[2] for u in np.linspace(0, 1, 9) for a in angles(24)))


# --- waist ---------------------------------------------------------------------------------------------------------
def _waist(fig, centre, width, n=96, *, cloth_only=False, cloth_margin=0.):
    """Taut section through the wool. Include sloping triangle edges between vertex rows."""
    rays = direction(angles(n))[:, :2]
    lo, hi = centre-width/2, centre+width/2
    samples = ([fig.dressed[np.abs(fig.dressed[:, 2]-centre) <= width/2 + cloth_margin, :2]]
               if cloth_only else [fig.trunk(centre, width/2 + .001)[:, :2]])
    cloth = fig.d.cloth
    edges = fig.d.faces
    for name, (start, end) in fig.d.panels.items():
        if "sleeve" in name or "cuff" in name:
            continue
        tris = edges[(edges[:, 0] >= start) & (edges[:, 0] < end)]
        z = cloth[tris, 2]
        band = tris[(z.max(1) >= lo) & (z.min(1) <= hi)]
        a, b = cloth[band.ravel()], cloth[np.roll(band, 1, axis=1).ravel()]
        for level in (lo, hi):
            cut = (a[:, 2] < level) != (b[:, 2] < level)
            p, q = a[cut], b[cut]
            t = (level-p[:, 2]) / (q[:, 2]-p[:, 2])
            samples.append(p[:, :2] + t[:, None]*(q[:, :2]-p[:, :2]))
    xy = np.concatenate(samples)
    support = ((xy - fig.axis) @ rays.T).max(axis=0)
    dots = rays @ rays.T
    return np.nanmin(support / np.where(dots > 0, dots, np.nan), axis=1)


def _sections(fig, tris, z, n=96):
    """Radius of every triangle's cut at height z along n rays from the trunk's axis (NaN where a ray misses it)."""
    a, b = tris.reshape(-1, 3), np.roll(tris, -1, axis=1).reshape(-1, 3)
    cut = (a[:, 2] > z) != (b[:, 2] > z)
    p, q = a[cut], b[cut]
    hit = (p + (q-p)*((z-p[:, 2])/(q[:, 2]-p[:, 2]))[:, None])[:, :2].reshape(-1, 2, 2) - fig.axis
    start, run = hit[:, 0, None], (hit[:, 1]-hit[:, 0])[:, None]
    rays = direction(angles(n))[None, :, :2]
    turn = run[..., 0]*rays[..., 1] - run[..., 1]*rays[..., 0]
    s = -(start[..., 0]*rays[..., 1] - start[..., 1]*rays[..., 0]) / np.where(np.abs(turn) > 1e-12, turn, np.nan)
    r = ((start + s[..., None]*run)*rays).sum(-1)
    return np.where((s >= -1e-9) & (s <= 1+1e-9) & (r > 0), r, np.nan)


def under_jacket(mesh, fig, layers):
    """Waist pieces worn beneath an open jacket. Returns the figure without its jacket (dressed in the trousers and the
    parts named in `layers`), and a hold that keeps rings of a given thickness inside the jacket where it covers them;
    in the open front and below the hem they keep their own shape."""
    first = fig.d.faces[:, 0]

    def panels(garment):
        return [span for k, span in fig.d.panels.items() if k.startswith(garment+"::") and "sleeve" not in k]

    def cloth(garment):
        return fig.d.cloth[fig.d.faces[np.any([(first >= lo) & (first < hi) for lo, hi in panels(garment)], axis=0)]]

    jacket, trousers = cloth("jacket"), cloth("trousers")
    inner = copy(fig)
    inner.d = copy(fig.d)
    inner.d.panels = {k: v for k, v in fig.d.panels.items() if k.startswith("trousers::")}
    inner.dressed = np.vstack([*(v for name in layers for v in mesh.parts[name]["v"]),
                               *(fig.d.cloth[lo:hi] for lo, hi in panels("trousers"))])

    def hold(radii, zs, thickness):
        room = []
        for z in zs:
            r = np.vstack([np.full((1, radii.shape[1]), np.inf), *(_sections(fig, jacket, z+dz) for dz in (-.003, 0., .003))])
            r = np.nanmin(r, axis=0)
            room.append(np.minimum(r, np.minimum(np.roll(r, 1), np.roll(r, -1))))
        out = np.minimum(radii, np.array(room) - .0012 - thickness)
        # Ease out again below the hem and towards the open front.
        for i in range(len(zs)-2, -1, -1):
            out[i] = np.minimum(out[i], out[i+1] + .6*(zs[i+1]-zs[i]))
        for _ in range(24):
            out = np.minimum(out, np.minimum(np.roll(out, 1, axis=1), np.roll(out, -1, axis=1)) + .002)
        n = radii.shape[1]
        for i, z in enumerate(zs):
            # Gathers are finer than the rings: probe four times as densely, and take the most out to both neighbours.
            skin = np.nanmax(np.vstack([np.zeros((1, 4*n)),
                                        *(_sections(fig, trousers, z+dz, 4*n) for dz in (-.004, -.002, 0., .002, .004))]), axis=0)
            skin = np.max([np.roll(skin, k) for k in range(-4, 5)], axis=0)[::4] + .0014
            # Outside the trousers wherever they show, and under the jacket as far as its room allows.
            out[i] = np.maximum(out[i], np.minimum(skin, room[i] - .0002 - thickness))
        return out
    return inner, hold


def jacket_seat(fig, centre, width):
    """The outside of an open jacket at the height of the belt beneath it: 96 points round the trunk."""
    return ring(fig.axis, _waist(fig, centre, width) + .003, centre)


def waistband(mesh, fig, pid, material, colour, *, centre, width, lift, thickness=0.003, n=96, under=None,
              cloth_only=False, cloth_margin=0., opening=None, hold=None):
    """A band round the dressed trunk between centre - width/2 and centre + width/2 (above the floor in the solver
    frame), `lift` outside the outermost cloth."""
    # A broad band is a shallow cone, particularly over bloused trousers.
    zs = np.linspace(centre-width/2, centre+width/2, 7)
    radii = np.array([_waist(fig, z, width/4, n, cloth_only=cloth_only, cloth_margin=cloth_margin) + lift for z in zs])

    def clear(gap):
        heights, turns = under
        for i, z in enumerate(zs):
            k = np.searchsorted(heights, z) - 1
            if not 0 <= k < len(heights)-1:
                raise ValueError("belt extends beyond its sash")
            t = (z-heights[k])/(heights[k+1]-heights[k])
            radii[i] = np.maximum(radii[i], (1-t)*turns[k] + t*turns[k+1] + gap)
        # The two polylines have different knots. Checking only belt rows
        # lets the crest of a narrower fold pass through the leather.
        for h, turn in zip(heights, turns):
            if zs[0] < h < zs[-1]:
                k = np.searchsorted(zs, h) - 1
                t = (h-zs[k]) / (zs[k+1]-zs[k])
                delta = turn + gap - ((1-t)*radii[k] + t*radii[k+1])
                radii[k:k+2] += np.maximum(0, delta)
    if under is not None:
        clear(.0008)
    # Bridge a deep crease between turns without cutting into either of them.
    for rows in (radii, radii[::-1]):
        for prev, row in zip(rows, rows[1:]):
            np.maximum(row, prev - (zs[1]-zs[0])*.5, out=row)
    # A buckle needs an unbroken seat. Keep the rest of the belt close to each section.
    seat = np.maximum(0, 1 - np.abs(np.sin(angles(n)/2))/.24)**2
    radii += (radii.max(0) - radii)*seat
    if hold:
        radii = hold(radii, zs, thickness+.001)
        if under is not None:
            clear(.0004)  # the sash was drawn in on its own rings
    outside = [ring(fig.axis, r+thickness, z) for r, z in zip(radii, zs)]
    inside = [ring(fig.axis, r, z) for r, z in zip(radii, zs)]
    rows = [*outside, *reversed(inside), outside[0]]
    if opening:
        rows = [opening(row, .0025) for row in rows]
    mesh.add(pid, material, colour, *loft(rows, closed=opening is None))
    return radii


def sash(mesh, fig, *, colour, centre, width, opening=None, hold=None, over=None):
    """A long sash wound round the waist: three soft turns, a little proud of the cloth under it. `over`: the centre
    and width of a belt drawn in over it, which then lies on the sash's own rings."""
    # The lower turn rides on bloused trousers, the top on a much narrower waist.
    # Turn both edges under, keeping the return inside the sash's own relief.
    zs = np.linspace(centre - width/2, centre + width/2, 19)
    if over:
        belt = np.linspace(over[0]-over[1]/2, over[0]+over[1]/2, 7)
        zs = np.concatenate([zs[zs < belt[0]-.002], belt, zs[zs > belt[-1]+.002]])
    turns = []
    for z, u in zip(zs, np.linspace(0, 1, len(zs))):
        r = _waist(fig, z, width/7) + .003
        fold = 0.003 * np.sin(3 * math.pi * u + 0.7 * np.sin(angles(len(r)))) ** 2
        turns.append(r + 0.0015 * math.sin(math.pi * u) + fold)
    if hold:
        turns = list(hold(np.array(turns), zs, .0042))  # room for the belt over it
    rings = [ring(fig.axis, r, z) for r, z in zip(turns, zs)]
    rings.insert(0, ring(fig.axis, turns[0]-.0015, centre - width*.45))
    rings.append(ring(fig.axis, turns[-1]-.0015, centre + width*.43))
    if opening:
        rings = [opening(row, .0016) for row in rings]
    v, f = loft(rings, closed=opening is None)
    mesh.add("sash", "cloth", colour, v, f)
    return zs, turns


def belt(mesh, fig, *, colour, centre, width, buckle="frame", metal="#c9a24a", plate=None, lift=0.008, under=None,
         opening=None, hold=None, welt="#875937"):
    """A leather waist belt with a brass frame buckle (or an oval plate) at the front."""
    thick = .003 if hold is None else .002
    belt = waistband(mesh, fig, "belt", "leather", colour, centre=centre, width=width, lift=lift if under is None else .003,
                     thickness=thick, under=under, opening=opening, hold=hold)
    r = belt[3]
    for sign in (-1, 1):
        edge = (belt[3+3*sign] + belt[3+2*sign]) / 2
        line = ring(fig.axis, edge + thick + .0001, centre + sign * (width / 2 - width/12))
        path = opening(line, .003) if opening else np.vstack([line, line[0]])
        mesh.add("belt_welting", "leather", welt, *tube(path, .00085, 5, cap=opening is not None))
    front, up = direction(0.0), np.array([0.0, 0.0, 1.0])
    side = np.cross(up, front)
    p = np.array([fig.axis[0], fig.axis[1], centre]) + front * (r[0] + 0.004)
    if buckle == "oval":
        v, f = _disc(1.0, 0.004, 28)
        v[:, 0] *= (plate or (0.06, 0.04))[0] / 2
        v[:, 1] *= (plate or (0.06, 0.04))[1] / 2
        _place(mesh, "belt_plate", "brass", metal, (v, f), p, side, up, front)
        # a flat stamped plate, not a lump: a raised rim and an eagle with spread wings in relief (photo 3)
        a, b = (plate or (0.06, 0.04))[0] / 2, (plate or (0.06, 0.04))[1] / 2
        face = p + front * 0.0042
        rim = [face + side * a * 0.9 * math.cos(t) + up * b * 0.88 * math.sin(t) for t in np.linspace(0, TAU, 41)]
        mesh.add("belt_plate_relief", "brass", metal, *tube(rim, 0.0014, 6, cap=False))
        for s in (-1, 1):
            for k, lift in enumerate((0.0, -0.18, -0.36)):  # three rows of wing feathers
                wing = [face + side * s * a * (0.1 + 0.55 * u) + up * b * (0.12 + lift + 0.42 * math.sin(math.pi * u * 0.85)
                        - 0.1 * k * u) for u in np.linspace(0, 1, 9)]
                mesh.add("belt_plate_relief", "brass", metal, *tube(wing, 0.0011 - 0.0002 * k, 5))
        body = [face + up * b * y for y in (0.38, 0.1, -0.35, -0.55)]
        mesh.add("belt_plate_relief", "brass", metal, *tube(body, 0.0019, 6))
        mesh.add("belt_plate_relief", "brass", metal, *_placed_sphere(face + up * b * 0.5, 0.0026))
    elif buckle == "ring":
        # Bring the centre of the strap through the opening before it
        # broadens again and hangs in front of the lower half of the ring.
        pivot = p + .009*front
        a = np.linspace(0., TAU, 49)
        circle = np.cos(a)[:, None]*side + np.sin(a)[:, None]*up
        mesh.add("belt_ring", "leather", "#a27a42", *tube(pivot+.022*circle, .004, 10, cap=False))
        mesh.add("ring_binding", "leather", "#c79a5a", *tube(pivot+.022*circle+.0039*front, .00065, 5, cap=False))
        # Sew the keeper ends to three actual vertices of the outer strap.
        # Its curved face can sit several millimetres behind the ring seat.
        # The loft starts with the outside rows, then returns along the inside.
        strap = mesh.parts["belt"]["v"][-1].reshape(2*len(belt)+1, -1, 3)
        for sign in (-1, 1):
            arc = np.linspace(-math.pi/2, math.pi/2, 11)
            loop = pivot + (.022-.006*np.cos(arc))[:, None]*sign*side + .006*np.sin(arc)[:, None]*front
            # Leave two columns inside each cut end, or follow the complete
            # belt five angular samples round from centre front.
            column = (2 if sign < 0 else -3) if opening else 5*sign
            seat = strap[2:5, column]
            rows = [q+np.array([-.007, 0., .007])[:, None]*up for q in loop]
            rows.extend([seat+.003*front-.0015*sign*side, seat])
            mesh.add("ring_keeper", "leather", colour, *loft(rows, closed=False))
        bend = np.linspace(0., math.pi/2, 9)
        line = pivot + .002*up + .009*(np.sin(bend)[:, None]*front + np.cos(bend)[:, None]*up)
        line = np.vstack((line[0]-.009*front, line))
        u = np.linspace(0., 1., 28)[1:, None]
        hanging = line[-1] - .142*u*up - .040*u**1.6*side + (.007*np.sin(1.5*math.pi*u)-.002*u)*front
        path = np.vstack((line, hanging))
        half = np.r_[np.full(len(line), width*.35),
                     width*(.35+.105*np.minimum(1., u[:, 0]*4))*(1.-.10*u[:, 0]**40)]
        normal = np.cross(np.gradient(path, axis=0), side)
        normal /= np.linalg.norm(normal, axis=1, keepdims=True)
        # A rounded edge shows the leather thickness even at a grazing angle.
        strip = [path+sign*side*(half-.001)[:, None]+h*.0013*normal
                 for sign, h in ((-1, 1), (1, 1), (1.07, 0), (1, -1), (-1, -1), (-1.07, 0))]
        mesh.add("belt_tail", "leather", colour, *loft(np.stack(strip, axis=1), cap_start=True, cap_end=True))
        for sign in (-1, 1):
            line = path + sign*side*(half-.0024)[:, None] + .00135*normal
            mesh.add("tail_crease", "leather", "#5d4a2e", *tube(line[:-1], .00044, 5))
        # The end is cut square, turned up and sewn down.
        for k in (-7, -2):
            for t in np.linspace(-.8, .65, 8):
                a, b = (path[k] + x*(half[k]-.002)*side + .0016*normal[k] for x in (t, t+.13))
                mesh.add("tail_stitching", "cloth", "#d9c79c", *tube([a, b], .0006, 4))
    elif buckle == "star":
        # A cast five-pointed star riveted flat on the strap, its middle raised.
        a = np.arange(10) * math.pi/5 + math.pi/2 + .16
        reach = width * .5 * np.where(np.arange(10) % 2, .42, 1.)
        edge = p + np.outer(reach*np.cos(a), side) + np.outer(reach*np.sin(a), up)
        v = np.vstack([edge - .003*front, edge + .001*front, p + .005*front])
        f = [t for i in range(10) for j in [(i+1) % 10] for t in ((i, j, 10+j), (i, 10+j, 10+i), (20, 10+i, 10+j))]
        mesh.add("belt_star", "iron", metal, v, f)
    else:
        # A forged frame a little taller than the strap, its corners rounded, the tongue across it.
        w, h = width, width * 1.22
        a = np.linspace(0., TAU, 65)
        x, y = (np.sign(q)*np.abs(q)**.42 for q in (np.cos(a), np.sin(a)))
        frame = p + front*.003 + np.outer(w/2*x, side) + np.outer(h/2*y, up)
        mesh.add("belt_buckle", "brass", metal, *tube(frame, width*.075, 8, cap=False))
        tongue = [p + front*.004 - side*w*.52, p + front*.0065, p + front*.006 + side*w*.52]
        mesh.add("belt_buckle", "brass", metal, *tube(tongue, width*.05, 7))
    return r


def pouch(mesh, fig, *, colour, centre, theta, size, lift=0.012, belt_edge=None, hung=None, seat=None):
    """A leather box with stitched ends, its flap rolled over the top and closed by a tongue on a brass stud. It rides
    on the belt at angle `theta` round the waist or, as a satchel, hangs `hung` below `centre` and leans with the
    cloth behind it. `seat`: the ring round the outside of the jacket that takes the belt's place where it is covered."""
    wide, deep, high = size
    up = np.array([0.0, 0.0, 1.0])
    p, d = fig.outer_point(centre, theta, lift + deep / 2)
    if seat is not None:
        p = seat[round(theta * 96 / TAU)] + d * (deep / 2 + .002)
        if hung is None:  # stand off fuller trousers below the belt
            rel = fig.d.cloth - (p - up * high * .15)
            behind = (np.abs(rel @ np.cross(up, d)) < wide/2 + .004) & (np.abs(rel[:, 2]) < high*.6) & (rel @ d > -.08)
            p = p + d * max(0., float((rel[behind] @ d).max(initial=-1.)) + deep/2 + .0015)
    elif belt_edge is not None:
        p = np.r_[fig.axis, centre] + d * (belt_edge[round(theta * len(belt_edge) / TAU)] + deep / 2 + .005)
    side = np.cross(up, d)
    p = p - up * high * 0.15
    if hung is not None:
        rows = [[fig.outer_point(centre - hung - s * high, theta + a, .003)[0] for a in (0., -.24, -.12, .12, .24)]
                for s in np.linspace(0., 1., 7)]
        up = rows[0][0] - rows[-1][0]
        up /= np.linalg.norm(up)
        d = np.cross(side, up)
        middle = (rows[0][0] + rows[-1][0]) / 2
        p = middle + d * (deep / 2 + max(0., float(((np.array(rows) - middle) @ d).max())))
        belt = mesh.parts["belt"]["v"][0].reshape(-1, 96, 3)[3] if seat is None else seat
        top = belt[int(round(theta * 96 / TAU)) % 96] + direction(theta) * .005
        t = np.linspace(0., 1., 7)[:, None]
        _strap(mesh, "pouch_hanger", "leather", colour,
               top + t * (p + d * deep * .2 + up * high * .5 - top) + np.sin(math.pi * t) * d * .006, side, .016, .002)

    def rounded(a):
        c, s = np.cos(a), np.sin(a)
        return np.column_stack([deep / 2 * np.sign(c) * np.abs(c)**.4, high / 2 * np.sign(s) * np.abs(s)**.4])
    section = rounded(angles(32))
    rows = [np.column_stack([np.full(32, x * wide / 2), section * k])
            for x, k in ((-1., .93), (-.97, 1.), (.97, 1.), (1., .93))]
    _place(mesh, "pouch", "leather", colour, loft(rows, cap_start=True, cap_end=True), p, side, d, up)

    # The flap in one strip from behind the box: over the top, down the front, in at two round corners to its tongue.
    r, y, z = .3 * deep, deep / 2 + .0014, high / 2 + .0014
    corner, neck, tip = -.06 * high, -.24 * high, -.41 * high
    q = np.linspace(0., math.pi / 2, 7)
    front = np.concatenate([np.linspace(z - r, corner, 5)[1:], corner + (neck - corner) * np.sin(q[1:]),
                            np.linspace(neck, tip + .006, 3)[1:], tip + .006 * (1 - np.sin(q[1:]))])
    path = np.vstack([[[-y, .15 * high]], np.column_stack([-y + r - r * np.cos(q), z - r + r * np.sin(q)]),
                      np.column_stack([y - r + r * np.sin(q), z - r + r * np.cos(q)]),
                      np.column_stack([np.full(len(front), y), front])])
    half, tongue = np.full(len(path), wide / 2 + .0012), min(.0095, .1 * wide)
    fall = path[-len(front):, 1]
    half[-len(front):] = tongue + (half[0] - tongue) * np.sqrt(1 - np.clip((corner - fall) / (corner - neck), 0., 1.)**2)
    half[-6:] = tongue * np.maximum(np.cos(q[1:]), .12)
    along = np.gradient(path, axis=0)
    along /= np.linalg.norm(along, axis=1, keepdims=True)
    s = np.linspace(-1., 1., 9)
    rows = [np.vstack([np.column_stack([s * h, np.full((9, 1), 1.) * (at + .0022 * np.array([-t[1], t[0]]))]),
                       np.column_stack([-s * h, np.full((9, 1), 1.) * at])]) for at, t, h in zip(path, along, half)]
    _place(mesh, "pouch_flap", "leather", colour, loft(rows, cap_start=True, cap_end=True), p, side, d, up)
    v, f = sphere(.0036, 6, 10)
    _place(mesh, "pouch_stud", "brass", "#c59949", (v + [0., y + .0035, tip + .0085], f), p, side, d, up)

    # Each end is let in behind a raised seam and saddle-stitched.
    edge = rounded(np.linspace(math.pi / 3, -.85 * math.pi, 41))
    for x in (-1, 1):
        _place(mesh, "pouch_seam", "leather", colour,
               tube(np.column_stack([np.full(41, x * (wide / 2 - .0012)), edge]), .0013, 6), p, side, d, up)
        line = np.column_stack([np.full(41, x * (wide / 2 + .0002)), edge * .84])
        run = np.r_[0., np.cumsum(np.linalg.norm(np.diff(line, axis=0), axis=1))]
        for t in np.arange(.002, run[-1] - .003, .0048):
            stitch = np.column_stack([np.interp((t, t + .0028), run, c) for c in line.T])
            _place(mesh, "pouch_stitching", "cloth", "#b9a27c", tube(stitch, .0006, 4), p, side, d, up)


def _shoulder_strap(mesh, fig, pid, colour, from_side, front, back, width, lift=.006, rear_turn=()):
    """Fit one strap from its rear attachment over the dressed shoulder to the front attachment."""
    sh = fig.shoulder(from_side)
    x0 = .86*sh[0]+.14*fig.axis[0]
    z0 = sh[2]-.033
    layers = [fig.dressed, fig.d.body]
    for name in ("belt", "sash", "dress_sash", "vest", "vest_front", "vest_buttons", "placket_buttons", "back_buttons", "bow"):
        if name in mesh.parts:
            layers.extend(mesh.parts[name]["v"])
    trunk = np.vstack(layers)
    shoulder = fig.dressed[(np.abs(fig.dressed[:, 0]-x0) < width*.75) & (fig.dressed[:, 2] >= z0)]
    # Support lines in the shoulder section give a rounded turn between
    # the two faces even when no vertex lies at the top of the shoulder.
    arc = []
    for t in np.linspace(0., math.pi, 13):
        normal = np.array([math.cos(t), math.sin(t)])
        yz = shoulder[:, 1:]
        edge = yz[np.argmax(yz @ normal)] + normal*lift
        arc.append([x0, *edge])

    def across(end, sign):
        rows = []
        for u in np.linspace(0, 1, 27, endpoint=False):
            x = x0 + (end[0]-x0)*u
            z = z0 + (end[2]-z0)*u
            band = trunk[(np.abs(trunk[:, 0]-x) < width*.8) & (np.abs(trunk[:, 2]-z) < .01)]
            if len(band):
                rows.append([x, sign*((sign*band[:, 1]).max()+lift), z])
        # A strap pulled by its load runs taut: straight from the hoop to
        # the chest, following the cloth only where that stands proud.
        if len(rear_turn) and sign == -1:
            hull = []
            for q in [*rows, end]:
                while len(hull) > 1 and ((hull[-2][2]-hull[-1][2])*(q[1]-hull[-2][1]) <=
                                         (hull[-1][1]-hull[-2][1])*(hull[-2][2]-q[2])):
                    hull.pop()
                hull.append(q)
            line = np.array(hull)
            rows = [[x, np.interp(-z, -line[:, 2], line[:, 1]), z] for x, _, z in rows]
        return rows + [end]

    pts = np.array([*rear_turn, *across(back, 1)[::-1], *arc, *across(front, -1)])
    for _ in range(8):
        pts[1:-1] = (pts[2:] + 2*pts[1:-1] + pts[:-2]) / 4
    t = np.gradient(pts, axis=0)
    t /= np.linalg.norm(t, axis=1, keepdims=True)
    out = pts - [fig.axis[0], fig.axis[1], z0]
    turn = np.clip(1+(pts[:, 2]-z0)/.05, 0, 1)
    out[:, 2] = np.maximum(out[:, 2]+.02, 0)
    out[:, 0] *= 1-turn
    if len(rear_turn):
        out[-9:] = [0., -1., 0.]
    if pid in ("cross_strap", "drum_webbing"):
        # Smoothing the centreline cuts across the shoulder and the raised
        # fronts. Support the whole strap width on the underlying surfaces.
        # The path runs from back to front over the shoulder in the yz plane.
        outward = np.column_stack([np.zeros(len(t)), t[:, 2], -t[:, 1]])
        outward /= np.linalg.norm(outward, axis=1, keepdims=True)
        across_width = np.cross(outward, t)
        shifts, lean = np.zeros(len(pts)), np.zeros(len(pts))
        slung = pid == "drum_webbing"  # a loose strap leans with the slope of the shoulder
        # A shoulder ridge can run between the vertices of a coarse cloth.
        corners = fig.d.cloth[fig.d.faces]
        support = np.vstack([trunk, corners.mean(1), *((corners[:, k]+corners[:, k-1])/2 for k in range(3))])
        for i in range(1, len(pts)-1):
            delta = support - pts[i]
            local = delta[(np.abs(delta @ outward[i]) < width) &
                          (np.abs(delta @ t[i]) < .010) &
                          (np.abs(delta @ across_width[i]) < width*.8)]
            if not len(local):
                continue
            high, edge = local @ outward[i], local @ across_width[i]
            if slung and edge.min() < 0. < edge.max():
                lean[i] = np.clip((high[edge > 0].max() - high[edge < 0].max())/(width*.8), -.8, .8)
            shifts[i] = max(-lift if slung else 0., (high - lean[i]*edge).max() + lift*.6)
        for _ in range(4):
            lean[1:-1] = (lean[2:] + 2*lean[1:-1] + lean[:-2]) / 4
        for rows in (shifts, shifts[::-1]):
            for i in range(1, len(rows)-1):
                rows[i] = max(rows[i], rows[i-1] - .002)
        # The last few sections curl round the belt rather than lying
        # against the chest. Retain the twist into the two keepers. The
        # drum's webbing needs the support over the shoulder only: below
        # that it bridges to the lugs.
        rise = (pts[:, 2] - front[2])/width - 1 if pid == "cross_strap" else (pts[:, 2] - z0)/.03 + 1
        blend = np.clip(rise, 0., 1.)[:, None]
        pts += shifts[:, None]*outward*blend
        t = np.gradient(pts, axis=0)
        t /= np.linalg.norm(t, axis=1, keepdims=True)
        out = (outward - lean[:, None]*across_width)*blend + out/np.linalg.norm(out, axis=1, keepdims=True)*(1-blend)
    w = np.cross(out, t)
    w /= np.linalg.norm(w, axis=1, keepdims=True)
    h = np.cross(t, w)*.001
    left, right = pts-w*width/2, pts+w*width/2
    rows = np.stack([left+h, left-h, right-h, right+h], axis=1)
    mesh.add(pid, "leather", colour, *loft(rows, cap_start=True, cap_end=True))
    return left, right


def cross_strap(mesh, fig, *, colour, from_side, to_theta, to_z, width=0.022, lift=0.006, seat=None):
    """Both ends tuck into the belt, one in front and one behind. Over a jacket that covers the belt they meet on the
    ring `seat` round its outside instead: the back end goes on round the hip to the front one, under a brass stud."""
    belt = mesh.parts["belt"]["v"][0].reshape(-1, 96, 3)[3] if seat is None else seat
    front, back = [belt[int(round(a*96/TAU)) % 96] for a in (to_theta, math.pi-to_theta)]
    lines = _shoulder_strap(mesh, fig, "cross_strap", colour, from_side, front, back, width, lift)
    for line in lines:
        mesh.add("strap_binding", "leather", "#90613d", *tube(line, .001, 5))
    left, right = [line[-2] for line in lines]
    if seat is not None:
        k = np.arange(round(to_theta*96/TAU), round((math.pi-to_theta)*96/TAU)+1)[::-1] % 96
        _strap(mesh, "strap_sling", "leather", colour, seat[k] + direction(angles(96)[k])*.0015,
               np.array([0., 0., 1.]), width, .002)
        d = direction(to_theta)
        _place(mesh, "strap_stud", "brass", "#c59949", sphere(.0042, 6, 12, squash=.5), (left+right)/2 + d*.0035,
               np.cross([0., 0., 1.], d), np.array([0., 0., 1.]), d)
        return
    # Turn the cut end back over the belt through a leather keeper.
    for pt in (left, right):
        mesh.add("strap_keeper", "leather", colour, *tube([pt+[0,.003,-.004], pt+[0,-.003,.004]], .0025, 6))
    mesh.add("strap_keeper", "leather", colour, *tube([left+[0,-.003,.004], right+[0,-.003,.004]], .0025, 6))


def parade_belt(mesh, fig, *, silver):
    """Recover the height and width from the belt placements on the front panels.
    Make one continuous belt across the overlap, with its centre plate."""
    label = "silver lace" if silver else "gold lace"
    corners = []
    for patch in fig.d.patches:
        if patch["cloth"] != label or not patch["instance"].split("::")[-1].startswith("front."):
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
    metal = "#dcd0b8" if silver else "#d3aa56"
    # The closed tunic carries the belt. Keep the trunk probe's 1 mm vertex margin
    # without including forearms that approach the waist during a bend.
    belt = waistband(mesh, fig, "parade_belt", "cloth" if silver else "bullion", metal if silver else "#a47a30",
                     centre=centre, width=width, lift=.002, cloth_only=True, cloth_margin=.001)
    if silver:  # plain cream lace with four fine lines woven along it
        for k in (1, 2, 4, 5):
            row = ring(fig.axis, belt[k]+.003, centre + (k-3)*width/6)
            mesh.add("belt_lace_0", "cloth", "#a08f78", *tube(np.vstack([row, row[0]]), .0008, 5))
        return
    # Lace woven in ribs along the belt, with a band of fine crossed threads on either side of its middle ribs. It runs
    # unbroken across the front: the clasp is hidden under it.
    levels = np.linspace(-.5, .5, len(belt))
    for at in (-.45, -.385, -.32, -.065, 0., .065, .32, .385, .45):
        r = np.array([np.interp(at, levels, belt[:, k]) for k in range(belt.shape[1])]) + .0031
        row = ring(fig.axis, r, centre + at*width)
        mesh.add("belt_lace", "bullion", "#e0bb66", *tube(np.vstack([row, row[0]]), .031*width, 4, cap=False))
    steps = 2*round(TAU*belt.mean()/(.24*width))
    a = np.arange(steps + 1) % steps / steps * TAU
    for at in (-.1925, .1925):
        r = np.interp(a, angles(belt.shape[1]), [np.interp(at, levels, belt[:, k]) for k in range(belt.shape[1])],
                      period=TAU) + .0032
        for sign in (-1, 1):
            rise = width*(at + sign*.085*np.where(np.arange(steps + 1) % 2, 1, -1))
            mesh.add("belt_weave", "bullion", metal, *tube(
                np.c_[fig.axis + direction(a)[:, :2]*r[:, None], centre + rise], .0006, 4, cap=False))


def brocade(mesh, fig, centre, gold, field="#5a1d26", plate_theta=0.1):
    """A brocade ribbon belt: a dark madder field woven with pale gold rosettes and leafy sprays between plaited borders,
    closed by an engraved gilt plate just to the wearer's left of centre (`plate_theta`, radians, + the wearer's left).
    It rides over the coat's ball buttons."""
    normals = fig.d.vertex_normals()

    def over_buttons(radii, zs, room):
        n = radii.shape[1]
        for b in fig.d.buttons:
            t, u, v = b["anchor"]
            w, tri = np.array([u, v, 1-u-v]), fig.d.faces[t]
            tip = w @ fig.d.cloth[tri] + .0105*(w @ normals[tri]) - [*fig.axis, 0.]
            r, at = math.hypot(tip[0], tip[1]), math.atan2(tip[0], -tip[1])
            off = np.hypot(r*np.angle(np.exp(1j*(angles(n)-at)))[None], (zs-tip[2])[:, None])
            radii = np.maximum(radii, r + .001 - .45*np.maximum(0., off-.007))
        return radii
    belt = waistband(mesh, fig, "brocade_belt", "cloth", field, centre=centre, width=.05, lift=.003, hold=over_buttons)
    n, mean = belt.shape[1], float(belt[3].mean())

    def on(x, h, lift=.0036):
        """Points on the belt `x` metres round it and `h` above its middle."""
        s = np.clip(np.asarray(h) * 6 / .05 + 3, 0., 5.999)
        i, j = s.astype(int), np.mod(np.asarray(x) / mean, TAU) * n / TAU
        a, u = j.astype(int) % n, j % 1
        low, high = ((1-u)*belt[k, a] + u*belt[k, (a+1) % n] for k in (i, i+1))
        return np.column_stack([fig.axis + direction(np.asarray(x) / mean)[:, :2]*(low + (s-i)*(high-low) + lift)[:, None],
                                centre + np.asarray(h)])

    def satin(pid, colour, x, h, middle, rise):
        """A closed motif filled with thread, a little proud at its `middle` (x, h)."""
        shares = (1., .7, .35, .04)
        rings = [on(middle[0]+(x-middle[0])*k, middle[1]+(h-middle[1])*k, .0034+rise*(1-k*k)) for k in shares]
        if np.sum(x*np.roll(h, -1)-np.roll(x, -1)*h) < 0:
            rings.reverse()
        mesh.add(pid, "bullion", colour, *loft(rings, closed=False))
    thread, shade, green, rose = "#b7a566", "#7d6a38", "#3f5040", "#a5414d"
    # Each border is a plait of pale gold between two fine cords, a little in from the belt's edge.
    run = np.linspace(0., TAU*mean, 721)
    for sign in (-1, 1):
        _plait(mesh, "brocade_lace", "bullion", thread, on(run, np.full(721, .0188*sign), .0044), np.array([0., 0., 1.]),
               direction(run/mean), width=.0062, cord=.0013, period=.0105)
        for h in (.0148, .0226):
            mesh.add("brocade_lace", "bullion", thread, *tube(on(run[::5], np.full(145, h*sign), .0038), .0006, 5, cap=False))
    repeats = round(TAU*mean/.066)
    turn = np.linspace(0., TAU, 73)
    leaf = np.linspace(0., math.pi, 9)
    s = np.r_[leaf, leaf[-2::-1]]
    for k in range(repeats):
        x0 = TAU*mean*k/repeats
        petal = .0132*(.80+.20*np.abs(np.cos(6*turn)))  # a rosette of twelve petals, their seams drawn in
        satin("brocade_flowers", thread, x0+petal*np.sin(turn), petal*np.cos(turn), (x0, 0.), .0012)
        for a in np.linspace(0., TAU, 12, endpoint=False) + TAU/24:
            r = np.linspace(.0025, .0104, 5)
            mesh.add("brocade_seams", "bullion", shade, *tube(on(x0+r*math.sin(a), r*math.cos(a), .0047), .00035, 4))
        x1 = x0+math.pi*mean/repeats
        for side in (-1, 1):
            petal = .0062*(.55+.45*np.abs(np.cos(2.5*turn)))  # two small rose blooms, one over the other
            satin("brocade_blooms", rose, x1+.0035*side+petal*np.sin(turn), .0072*side+petal*np.cos(turn), (x1+.0035*side, .0072*side), .0008)
            for tilt in (-1, 1):
                # A long gold leaf over its green shadow, and a short one between it and the next.
                for pid, colour, width, reach, rise, out, lift in (
                        ("brocade_leaves", green, .0040, .0200, .46, .89, .0004), ("brocade_flowers", thread, .0031, .0180, .46, .89, .0011),
                        ("brocade_leaves", green, .0030, .0150, .10, .99, .0004), ("brocade_flowers", thread, .0021, .0132, .10, .99, .0011)):
                    far = .0035+reach*(1-np.cos(s))/2
                    off = width*np.sin(s)*np.r_[np.ones(9), -np.ones(8)] + .0030*np.sin(s)
                    x, h = x1+side*(far*out-off*rise), tilt*(.0008+far*rise+off*out)
                    satin(pid, colour, x, h, (x.mean(), h.mean()), lift)
    d = direction(plate_theta)
    j = int(round(np.mod(plate_theta, TAU) / TAU * n)) % n
    p = np.r_[fig.axis, centre] + d*(belt[3, j]+.006)
    side, up = np.cross([0.0, 0.0, 1.0], d), np.array([0., 0., 1.])
    _place(mesh, "gilt_plate", "brass", gold, box((.036, .049, .006)), p, side, up, d)
    _place(mesh, "gilt_plate_face", "bullion", gold, box((.032, .045, .003)), p + d*.0035, side, up, d)
    # Engraved scrolls run down the plate inside a beaded edge.
    face = p + d*.0052
    h = np.linspace(-.0195, .0195, 41)[:, None]
    for x in np.linspace(-.0115, .0115, 6):
        mesh.add("gilt_plate_scrolls", "brass", gold,
                 *tube(face + side*(x+.0016*np.sin(h*520+x*300)) + up*h, .0008, 5))
    corners = np.array([[-1, -1], [1, -1], [1, 1], [-1, 1], [-1, -1]])*[.0150, .0215]
    edge = np.vstack([np.linspace(a, b, 16, endpoint=False) for a, b in zip(corners, corners[1:])] + [corners[:1]])
    mesh.add("gilt_plate_scrolls", "brass", gold,
             *tube(face + edge[:, :1]*side + edge[:, 1:]*up, .0009, 5, cap=False))


def sabretache(mesh, fig, *, colour, lace, slings, centre, straps=3, hem=None):
    """A cloth sabretache with a scalloped foot, laced round the edge, hung at the left hip on slings from the belt. With
    the belt under a coat, the slings come out from below its `hem`."""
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
        if hem is not None:
            belt_pt, _ = fig.outer_point(min(hem, float(top[2]) + .012), 1.16 + dx * 1.5, .001)
        sv, sf = tube(np.linspace(top, belt_pt, 6), 0.003, 6)
        mesh.add("sabretache_slings", "leather", slings, sv, sf)


# --- legs and feet -------------------------------------------------------------------------------------------------
def _vamp(mesh, sections, colour, style):
    """Display details on the actual upper. Sample the same triangle diagonal
    as loft so a lace stays on the steep part of the instep on either foot."""
    rings = np.asarray(sections)

    def point(s, t):
        i, j = math.floor(s), math.floor(t)
        x, y = s-i, t-j
        a, b = rings[j, i], rings[j, i+1]
        c, d = rings[j+1, i], rings[j+1, i+1]
        if x >= y:
            return a+x*(b-a)+y*(d-b)
        return a+x*(d-c)+y*(c-a)

    def upper(s, t, lift=.001):
        across = point(s+.35, t)-point(s-.35, t)
        along = point(s, t+.35)-point(s, t-.35)
        normal = np.cross(across, along)
        return point(s, t) + lift*normal/np.linalg.norm(normal)

    # A straight transverse cut through the upper continues right down to
    # the welt. Equal steps in ring index would bunch the stitches at the toe.
    v, f = loft(rings[1:12])
    low = style == "low"
    y = v[:, 1].min()+(.11 if low else .22)*np.ptp(v[:, 1])
    a, b = v[f].reshape(-1, 3), v[np.roll(f, 1, axis=1)].reshape(-1, 3)
    crosses = (a[:, 1] <= y) & (b[:, 1] > y)
    a, b = a[crosses], b[crosses]
    cut = a + (b-a)*(y-a[:, 1:2])/(b[:, 1:2]-a[:, 1:2])
    centre = .5*(cut[:, 0].min()+cut[:, 0].max())
    cut = cut[np.argsort(np.arctan2(cut[:, 0]-centre, cut[:, 2]-rings[0, 0, 2]))]
    run = np.r_[0., np.cumsum(np.linalg.norm(np.diff(cut, axis=0), axis=1))]
    steps = np.linspace(0., run[-1], 1+round(run[-1]/.0029))
    line = np.stack([np.interp(steps, run, axis) for axis in cut.T], axis=1)
    out = np.cross(np.gradient(line, axis=0), [0., 1., 0.])
    out /= np.linalg.norm(out, axis=1, keepdims=True)
    cap = line + .0004*out
    mesh.add("vamp_seam", "leather", "#392d26", *tube(cap, .0008, 6))
    stitches = line + .0012*out
    for a, b in pairwise(stitches):
        mesh.add("vamp_stitches", "cloth", "#9b805b", *tube([.85*a+.15*b, .15*a+.85*b], .00039, 4))
    if style == "gaiter":
        return
    if style == "boot":
        # The shaft joins the vamp just above the bend of the ankle.
        arc = np.linspace(-10, 10, 41)
        seam = np.array([upper(s, 14.2-2.1*(s/10)**2, .0008) for s in arc])
        mesh.add("boot_vamp", "leather", "#352b27", *tube(seam, .0012, 6))
        return
    if style == "strap":
        # A wide latchet held by a small rectangular frame.
        band = [[upper(s, t, .0019) for s in np.linspace(-12, 12, 49)] for t in (8., 8.5, 9., 9.5, 10., 10.5, 11.)]
        mesh.add("instep_strap", "leather", colour, *loft(band, closed=False))
        for row in (band[0], band[-1]):
            mesh.add("latchet_edge", "leather", "#775238", *tube(row, .0008, 5))
        frame = [(-1.45, 7.75), (1.45, 7.75), (1.45, 11.25), (-1.45, 11.25), (-1.45, 7.75)]
        path = [upper(s, t, .0035) for a, b in pairwise(frame) for s, t in np.linspace(a, b, 7, endpoint=False)]
        mesh.add("shoe_buckle", "brass", "#bc914b", *tube([*path, path[0]], .00145, 8, cap=False))
        mesh.add("shoe_buckle", "brass", "#bc914b", *tube([upper(s, 9.5, .0037) for s in np.linspace(-1.45, .54, 8)], .001, 6))
        return
    # Two quarters over a tongue, with paired eyelets and crossed waxed cord.
    levels = (6.6, 10.1, 13.7) if low else (8., 9.9, 11.8, 13.7)
    lace = "#553420" if style == "hide" else "#292425"
    for hand in (-1, 1):
        panel = [[upper(hand*s, t, .0013) for s in (.6, 1., 1.5, 2., 2.5, 3., 3.5)]
                 for t in np.linspace(levels[0]-.6, 14.4, 15)]
        mesh.add("shoe_quarters", "leather", colour, *loft([row[::hand] for row in panel], closed=False))
        edge = [row[0] for row in panel] + panel[-1][1:]
        mesh.add("quarter_binding", "leather", "#49372c", *tube(edge, .00085, 5))
        for k, t in enumerate(levels):
            s = hand*1.26
            centre = upper(s, t, .002)
            n = centre-upper(s, t, .001)
            x = upper(s+.05, t)-upper(s-.05, t)
            x /= np.linalg.norm(x)
            y = np.cross(n, x)
            y /= np.linalg.norm(y)
            hole = [centre+.0022*(x*math.cos(a)+y*math.sin(a)) for a in np.linspace(0., TAU, 13)]
            mesh.add("shoe_eyelets", "leather" if style == "hide" else "brass",
                     "#7e5935", *tube(hole, .00062, 5, cap=False))
            if k:
                line = [upper(s*(1-2*u), t-(t-levels[k-1])*u,
                              .0022+(.0039 if hand == 1 else .0013)*math.sin(math.pi*u))
                        for u in np.linspace(0., 1., 13)]
                mesh.add("shoe_lacing", "cloth", lace, *tube(line, .00105, 6))
    mesh.add("shoe_lacing", "cloth", lace, *tube([upper(s, levels[0], .0026) for s in np.linspace(-1.26, 1.26, 9)], .00105, 6))
    for hand in (-1, 1):
        knot = [upper(hand*1.26*(1-u), 13.7-.35*u, .0023+.0057*u) for u in np.linspace(0., 1., 7)]
        loop = [upper(hand*2.3*math.sin(t), 13.35+.85*math.sin(2*t), .008+.002*math.sin(t))
                for t in np.linspace(0., math.pi, 19)]
        end = [upper(hand*2.8*u, 13.35-3.6*u*u, .008-.004*u) for u in np.linspace(0., 1., 10)]
        mesh.add("shoe_ties", "cloth", lace, *tube(knot+loop[1:]+end[1:], .0011, 6))
    mesh.add("shoe_ties", "cloth", lace, *_placed_sphere(upper(0., 13.35, .008), .0026))


def _open_shoe(mesh, sections, colour, side, foot):
    """A low strap shoe: toe and heel closed, the instep open to the stocking, and one broad strap across it with a
    small dark buckle at the outside. `sections` are the last's level rings and `foot` the foot's own at the same
    heights, index 0 at the toe."""
    rings, inner = np.asarray(sections), np.asarray(foot)
    n = rings.shape[1]

    def point(s, t, r=rings):
        i, j = math.floor(s), min(math.floor(t), len(r)-2)
        x, y = s-i, t-j
        a, b, c, d = r[j, i % n], r[j, (i+1) % n], r[j+1, i % n], r[j+1, (i+1) % n]
        return a+x*(b-a)+y*(d-b) if x >= y else a+x*(d-c)+y*(c-a)

    def upper(s, t, lift):
        normal = np.cross(point(s+.35, t)-point(s-.35, t), point(s, t+.35)-point(s, t-.35))
        return point(s, t) + lift*normal/np.linalg.norm(normal)

    def topline(s):  # low over the toes, rising along the quarters to the back of the heel
        u = min(max((min(s, n-s)/(n/2)-.16)/.5, 0.), 1.)
        return 5.4 + 6.8*u*u*(3-2*u)

    tops = [topline(s) for s in range(n)]
    rows = [[point(s, 1+(tops[s]-1)*r) for s in range(n)] for r in np.linspace(0., 1., 13)]
    mesh.add("shoes", "leather", colour, *loft(rows))
    rim = np.array(rows[-1])
    mesh.add("shoe_lining", "leather", colour, *loft([rim, [point(s, tops[s], inner) for s in range(n)]]))
    mesh.add("shoes_binding", "leather", "#1f1b19", *tube(np.vstack([rim, rim[0]]), .0014, 6, cap=False))

    def centre(s):
        return 9.4 - 1.9*(s/12.)**2

    strap = [[upper(s, centre(s)+w, .0021) for s in np.linspace(-12., 12., 49)] for w in np.linspace(-1.2, 1.2, 6)]
    mesh.add("instep_strap", "leather", colour, *loft(strap, closed=False))
    for row in (strap[0], strap[-1]):
        mesh.add("latchet_edge", "leather", "#1f1b19", *tube(row, .0008, 5))
    s0 = side*8.
    frame = [upper(s0+ds, centre(s0)+dt, .0036) for ds, dt in ((-.8, -1.5), (.8, -1.5), (.8, 1.5), (-.8, 1.5))]
    mesh.add("shoe_buckle", "iron", "#4b4a48", *tube([*frame, frame[0]], .0011, 6, cap=False))


def foot_shells(mesh, fig, pid, material, colour, *, z_hi, lift, extra=0.0, style="boot"):
    """Shells round both feet and legs from the floor to z_hi, following the body's own foot (a shoe, a boot)."""
    for side in (-1, 1):
        above = 3 if pid == "shoes" else math.ceil((z_hi - fig.ankle_z) / .012)
        zs = np.r_[np.linspace(fig.floor, fig.ankle_z, 14, endpoint=False),
                   np.linspace(fig.ankle_z, z_hi, 1 + above)]
        if style == "low":
            # Keep the sole and toe. The quarters of an oxford end
            # below the low trouser hem, leaving the ankle to the hose.
            zs[6:] = np.linspace(zs[5], z_hi, len(zs)-5)[1:]
        sec = [ring(c, r + extra * max(0, min(1, (fig.ankle_z - z) / 0.025)), z)
               for c, r, z in fig.leg_sections(side, zs, lift, tuck=pid == "boots")]
        # A level welt and sole give the toe a footprint even where only a heel touches the floor.
        sole = sec[3].copy()
        sole[:, 2] = fig.floor
        sole[:, :2] += direction(angles(len(sole)))[:, :2] * 0.002
        mesh.add("sole", "leather", "#211913", *loft([sole, sole + [0, 0, 0.008]], cap_start=True, cap_end=True))
        if style == "open":
            _open_shoe(mesh, sec, colour, side, [ring(c, r, z) for c, r, z in fig.leg_sections(side, zs, .0015)])
            continue
        mesh.add(pid, material, colour, *loft(sec[1:]))
        _vamp(mesh, sec, colour, style)
        # Raised welt over the sole and a stitched heel counter following the
        # back of the actual last. The front of each section is at index zero.
        outward = direction(angles(len(sole)))
        welt = sole + [0, 0, .008]
        mesh.add("welt", "leather", "#48352a", *tube(np.vstack([welt, welt[0]]), .0016, 6, cap=False))
        heel = slice(len(sole)//3, 2*len(sole)//3 + 1)
        counter = [row[heel] + .0014*outward[heel] for row in sec[3:14]]
        mesh.add("heel_counter", material, colour, *loft(counter, closed=False))
        seam = np.vstack([np.array(counter)[:-1, 0], counter[-1], np.array(counter)[-2::-1, -1]])
        mesh.add("heel_seam", material, "#392d26", *tube(seam, .0008, 5))
        if pid == "boots":
            back = len(sole)//2
            line = np.array(sec)[13:, back] + .001*outward[back]
            mesh.add("boot_seam", material, "#392d26", *tube(line, .0016, 6))
            cuff = [row + .002*outward for row in sec[-3:]]
            mesh.add("boot_top", material, colour, *loft([sec[-3], *cuff, sec[-1]]))
        rim = sec[-1]
        if style == "low":
            # Turn the open edge back to the actual ankle section, rather
            # than leaving a through-gap where the instep slopes away.
            c, r, z = next(fig.leg_sections(side, [z_hi], .0015))
            inside = ring(c, r, z)
            mesh.add("shoe_lining", "leather", colour, *loft([rim, inside]))
        mesh.add(pid + "_binding", "leather", "#38291f", *tube(np.vstack([rim, rim[0]]), 0.0022, 6, cap=False))


def boots(mesh, fig, *, colour, top_z):
    if any("::cuff." in name for name in fig.d.panels):
        top_z = min(top_z, fig.d.cloth[:, 2].min() + .021)
    foot_shells(mesh, fig, "boots", "leather", colour, z_hi=top_z, lift=0.006, extra=0.004)


def _hose(fig, side, top, lift, foot=False):
    # Match the shoe's last three ring heights. A coarse slab containing
    # part of the instep otherwise pushes the knitting through the leather.
    a = fig.ankle_z
    zs = np.r_[a+.004, a+.008, a+.012, np.linspace(a+.016, top, 24)]
    if foot:  # the shoe's own ring heights again, from the toes up
        zs = np.r_[np.linspace(fig.floor, a, 14, endpoint=False)[2:], a, zs]
    return [ring(c, r, z) for c, r, z in fig.leg_sections(side, zs, lift)]


def _under_knee_band(fig, side, sections):
    """End a stocking just inside the knee band, following the band's own lower edge round the leg."""
    ix = fig.d.piece("cuff.L" if side > 0 else "cuff.R")
    edge = fig.d.cloth[ix[fig.d.flat[ix, 1] <= fig.d.flat[ix, 1].min()+1e-6]]
    rows = np.array(sections)
    level = edge[:, 2].mean()
    c = rows[np.abs(rows[:, 0, 2]-level).argmin()].mean(0)
    turn = np.arctan2(edge[:, 0]-c[0], c[1]-edge[:, 1]) % TAU
    order = turn.argsort()
    reach = np.linalg.norm(edge[:, :2]-c[:2], axis=1)
    for i in range(rows.shape[1]):
        line = rows[:, i].copy()
        x, y = (np.interp(level, line[:, 2], line[:, k]) for k in (0, 1))
        a = math.atan2(x-c[0], c[1]-y) % TAU
        top = np.interp(a, turn[order], edge[order, 2], period=TAU)+.003
        z = line[:, 2].copy()
        above = z > fig.ankle_z
        z[above] = fig.ankle_z+(z[above]-fig.ankle_z)*(top-fig.ankle_z)/(z[-1]-fig.ankle_z)
        at = np.stack([np.interp(z, line[:, 2], line[:, k]) for k in (0, 1)], axis=1)-c[:2]
        r = np.linalg.norm(at, axis=1)
        inside = np.minimum(r, np.interp(a, turn[order], reach[order], period=TAU)-.001)
        blend = np.clip((z-top+.012)/.012, 0., 1.)
        rows[:, i, :2] = c[:2]+at*(1+blend*(inside/r-1))[:, None]
        rows[:, i, 2] = z
    return rows


def stockings(mesh, fig, *, colours, z_hi, stripes=12, foot=False):
    """Close knit stockings striped down the leg, from under the knee band to the foot. `foot` carries the stripes on
    over the instep, for a shoe that leaves it open."""
    for side in (-1, 1):
        secs = _under_knee_band(fig, side, _hose(fig, side, z_hi, .002, foot))
        n = len(secs[0])
        per = n // stripes
        for k in range(stripes):
            cols = list(range(k * per, (k + 1) * per + 1))
            rows = [sec[[i % n for i in cols]] for sec in secs]
            v, f = loft(rows, closed=False)
            mesh.add(f"stockings_{k % len(colours)}", "cloth", colours[k % len(colours)], v, f)


def garters(mesh, fig):
    """A 22 mm ribbon tied in a bow and sewn to the outside of the opposite-coloured knee band. Its two loops and two
    slant-cut ends hang down over the stocking."""
    up = np.array([0., 0., 1.])
    for side, colour in ((-1, "#22397f"), (1, "#a51c22")):
        name = "garter_"+str(side)
        pts = fig.d.cloth[fig.d.piece("cuff.L" if side > 0 else "cuff.R")]
        c = (pts.max(0)+pts.min(0))/2
        out = direction(side*1.12)
        along = np.cross(up, out)
        near = pts[np.abs((pts-c) @ along) < .012]
        knot = c + out*(((near-c) @ out).max()+.005) + up*.004
        for s in (-1, 1):
            across = s*.80*along - .60*up  # the loop hangs out and down from the knot
            width = s*.60*along + .80*up
            rows = []
            for a in np.linspace(0., TAU, 33):
                u = .5-.5*math.cos(a)
                rows.append([knot + across*(.003+.036*u) + width*t*(.0045+.0065*math.sin(math.pi*u/2))
                             + out*(.0065*math.sin(a)*(1-.25*t*t) + .0015*math.cos(4*t)*(1-u)) for t in np.linspace(-1, 1, 9)])
            mesh.add(name, "cloth", colour, *loft(rows, closed=False))
            tail = [[knot + along*(s*(.002+.013*u) + t*(.0045+.0065*u)) - up*((.060+.006*s)*u + .007*s*t*u**6)
                     + out*(.001+.0045*math.sin(math.pi*u) + .0018*math.sin(3*t+5*u)) for t in np.linspace(-1, 1, 7)]
                    for u in np.linspace(0., 1., 15)]
            mesh.add(name, "cloth", colour, *loft(tail, closed=False))
        t = angles(16)
        pinch = [knot + up*x*.0075 + np.outer((.0062-.0014*x*x)*np.cos(t), along) + np.outer((.0075-.0014*x*x)*np.sin(t), out)
                 for x in np.linspace(-1, 1, 7)]
        mesh.add(name, "cloth", colour, *loft(pinch, cap_start=True, cap_end=True))


def gaiters(mesh, fig, *, colour, buttons="#947e61"):
    # The calf cuff of these bloused trousers ends well below the anatomical knee. Its hem slopes up about 12 mm to the
    # outer side and leans out above that, so the gaiter stops just over the hem instead of flaring along the cuff.
    top = fig.d.cloth[:, 2].min() + 0.013
    for side in (-1, 1):
        zs = np.linspace(fig.ankle_z - 0.012, top, 13)
        rows = [ring(c, r, z) for c, r, z in fig.leg_sections(side, zs, 0.009, tuck=True)]
        mesh.add("gaiters", "cloth", colour, *loft(rows))
        # A turned top and a reinforced placket carry the five buttons.
        rim = np.array(rows[-1])
        inset = rim - .003*direction(angles(len(rim)))
        mesh.add("gaiter_turn", "cloth", colour, *loft([rim, inset, inset-[0., 0., .005]]))
        for row in (rows[0], rim):
            mesh.add("gaiter_binding", "cloth", "#e1d6c4", *tube([*row, row[0]], .0018, 7, cap=False))
        panel = [[r[side*k]+.001*direction(side*k*TAU/len(r)) for k in range(7, 12)] for r in rows]
        mesh.add("gaiter_placket", "cloth", "#e4ddcd", *loft(panel, closed=False))
        seam = np.array([row[side * 9] for row in rows])
        mesh.add("gaiter_piping", "cloth", "#c9bea7", *tube(seam, 0.0016))
        for p in seam[1:11:2]:
            v, f = sphere(0.0038, 6, 10)
            mesh.add("gaiter_buttons", "brass", buttons, v + p + direction(side * 1.18) * 0.002, f)
        foot = rows[0]
        strap = [foot[12], foot[12] - [0, 0, 0.032], foot[-12] - [0, 0, 0.032], foot[-12]]
        mesh.add("instep", "leather", "#4f3928", *loft([[p - [0, .005, 0], p + [0, .005, 0]] for p in strap], closed=False))


def shoes(mesh, fig, *, colour, style="lace", hose=None):
    opening = fig.ankle_z + .012
    hem = fig.d.cloth[:, 2].min()
    if hose and style == "lace" and hem < fig.ankle_z + .015:
        style = "low"
        opening = hem-.004
        if opening <= fig.floor + .5*(fig.ankle_z-fig.floor):
            raise ValueError("trouser hem too low to clear the instep")
    foot_shells(mesh, fig, "shoes", "leather", colour, z_hi=opening, lift=.004, extra=.002, style=style)
    if hose:
        # The solver already keeps the trousers outside the chart skin.
        # Use that exact surface for close hose (the display form is inset),
        # so a convex shin section cannot cut through the low turn-up.
        top = min(fig.knee_z-.025, hem+.042)
        body, faces = fig.d.body, fig.d.body_faces
        z = body[faces, 2]
        for side in (-1, 1):
            leg = ((body[faces, 0]-fig.axis[0])*side > 0).all(1)
            inside = leg & (z.max(1) >= opening-.004) & (z.min(1) <= top)
            vertices, indices = np.unique(faces[inside].ravel(), return_inverse=True)
            mesh.add("hose", "cloth", hose, body[vertices], indices.reshape(-1, 3))


# --- chest and shoulders -------------------------------------------------------------------------------------------
def _clear_cord(path, cloth, radius, under=None, *, shoulder=14, apart=None):
    """Take sections from above the shoulder (the first `shoulder` points) round to the front of the chest.
    Probe the centre and rim of the cord against triangle interiors. Bridge
    small dips without smoothing the high points back into the tunic."""
    lift = []
    axes = []
    rim = np.linspace(0., TAU, 12, endpoint=False)
    x = np.r_[0., radius*np.cos(rim)]
    y = np.r_[0., radius*np.sin(rim)]
    gap = np.r_[radius, np.zeros(len(rim))] + .001
    # The normal changes from +z to -y along the first shoulder arc.
    for i, q in enumerate(path):
        angle = .5*math.pi*min(1., i/shoulder if shoulder else 1.)
        up = np.array([0., -math.sin(angle), math.cos(angle)])
        axes.append(up)
        local = cloth - q
        u = local[:, :, 0]
        v = local @ [0., up[2], -up[1]]
        near = ((u.min(1) <= radius) & (u.max(1) >= -radius) &
                (v.min(1) <= radius) & (v.max(1) >= -radius))
        a, b, c = u[near].T
        d, e, f = v[near].T
        h, j, k = (local[near] @ up).T
        det = (b-a)*(f-d) - (c-a)*(e-d)
        det = np.where(np.abs(det) < 1e-14, np.nan, det)
        s = ((x[:, None]-a)*(f-d) - (y[:, None]-d)*(c-a))/det
        t = ((y[:, None]-d)*(b-a) - (x[:, None]-a)*(e-d))/det
        depth = h+s*(j-h)+t*(k-h)+gap[:, None]
        height = np.max(depth, where=(s>=0) & (t>=0) & (s+t<=1), initial=0.)
        # A ridge can stand between two probes: its corners are tested against the round of the cord itself.
        rho = u[near]**2+v[near]**2
        height = max(height, np.max((local[near] @ up)+np.sqrt(np.maximum(0., radius**2-rho))+.001,
                                    where=rho < radius**2, initial=0.))
        if under is not None:
            # The plait crosses the thinner cords. Keep a centreline
            # clearance even where the two are nearly tangent.
            rel = under-q
            along = rel @ up
            across = np.linalg.norm(rel-along[:, None]*up, axis=1)
            reach = apart or max(.008, 2*radius)
            close = across < reach
            if close.any():
                height = max(height, np.max(along[close]+np.sqrt(reach**2-across[close]**2)))
        lift.append(height)
    height = np.array(lift)
    for _ in range(10):
        height[1:-1] = np.maximum(height[1:-1], (height[:-2]+height[2:])*.5)
    return path + np.array(axes)*height[:, None]


def aiguillette(mesh, fig, *, colour, side=-1):
    """A gold aiguillette from under the right shoulder strap: two round cords and two flat plaits hang in loops one
    inside the other and gather on the second button of the near row; a ring hangs from the cords, and two tagged cords
    fall from the gathering to just above the belt."""
    sh = fig.shoulder(side)
    s = 1. if fig.stature > 1. else .8
    # Use the same exposed front and barycentric marks as SolverDrape, even on a nearly centred row.
    buttons = []
    for button in fig.d.buttons:
        if button["instance"] in ("tunic::front.L", "front.L"):
            t, u, v = button["anchor"]
            buttons.append([u, v, 1-u-v] @ fig.d.cloth[fig.d.faces[t]])
    if len(buttons) != 12:
        raise ValueError("expected two six-button rows on the outer tunic front")
    row = sorted(sorted(buttons, key=lambda p: side*p[0], reverse=True)[:6], key=lambda p: -p[2])
    belt = mesh.parts["parade_belt"]["v"] if "parade_belt" in mesh.parts else []
    low = max((float(v[:, 2].max()) for v in belt), default=fig.waist_z+.03)+.004
    reach = sh[2]-low
    gather = row[1]+[side*.013*s, -.002, .002]
    tunic = fig.d.cloth[fig.d.faces]
    tunic = tunic[tunic[:, :, 2].max(1) >= low-.02]
    t = np.linspace(0., 1., 41)
    blend = np.stack([(1-t)**3, 3*t*(1-t)**2, 3*t*t*(1-t), t**3])

    def hang(offset, out, depth):
        """From the shoulder, `offset` in from its point, down to `depth` of the way to the belt and up to the gathering."""
        end = gather+[side*out, 0., 0.]
        first = side*(1.18-6*offset)
        last = math.atan2(end[0]-fig.axis[0], fig.axis[1]-end[1])
        z0, lo, hi = sh[2]-.012, low-2*reach, sh[2]
        for _ in range(40):  # the control height whose curve just reaches the depth
            c = .5*(lo+hi)
            if (blend.T @ [z0, c, c, end[2]]).min() > sh[2]-depth*reach:
                hi = c
            else:
                lo = c
        z = blend.T @ [z0, c, c, end[2]]
        th = blend.T @ [first, first, .55*first+.45*last, last]
        pts = np.array([fig.outer_point(h, a, .009)[0] for h, a in zip(z, th)])
        pts += (end-pts[-1])*t[:, None]**10
        start = sh+np.array([-side*offset, 0., .004])
        shoulder = np.linspace(start, pts[0], 10, endpoint=False)
        shoulder[:, 2] += .008*np.sin(np.linspace(0., math.pi, 10, endpoint=False))
        pts = np.vstack([shoulder, pts])
        for _ in range(4):
            pts[1:-1] = (pts[:-2]+2*pts[1:-1]+pts[2:])*.25
        return dense(pts, .004)[1]

    def dense(pts, step):
        run = np.r_[0., np.cumsum(np.linalg.norm(np.diff(pts, axis=0), axis=1))]
        along = np.linspace(0., run[-1], 1+math.ceil(run[-1]/step))
        return along, np.stack([np.interp(along, run, x) for x in pts.T], axis=1)

    def plait(pts):
        """Three strands laid flat, each crossing over the next: the herringbone face of a braided cord."""
        along, axis = dense(pts, .0016*s)
        tangent = np.gradient(axis, axis=0)
        tangent /= np.linalg.norm(tangent, axis=1, keepdims=True)
        a = .5*math.pi*np.clip(along/(.045*s), 0., 1.)  # it lies on the shoulder first, then on the chest
        face = np.column_stack([np.zeros(len(a)), -np.sin(a), np.cos(a)])
        face -= tangent*(face*tangent).sum(1)[:, None]
        face /= np.linalg.norm(face, axis=1, keepdims=True)
        across = np.cross(tangent, face)
        thin = .55+.45*np.clip((along[-1]-along)/(.022*s), 0., 1.)
        for k in range(3):
            turn = along*TAU/(.0225*s)+k*TAU/3
            strand = axis+(.0034*s*thin*np.sin(turn))[:, None]*across+(.0014*s*np.sin(2*turn))[:, None]*face
            mesh.add("aiguillette", "bullion", colour, *tube(strand, .0021*s*thin, 6))

    def wound(centre, along, wide, deep, turns, wire):
        """A tight winding of fine cord round whatever passes through `centre`."""
        along = along/np.linalg.norm(along)
        face = np.array([0., -1., 0.])-along*-along[1]
        face /= np.linalg.norm(face)
        a = np.linspace(0., TAU, 17)[:, None]
        loop = wide*np.cos(a)*np.cross(along, face)+deep*np.sin(a)*face
        for k in range(turns):
            mesh.add("aiguillette_windings", "bullion", colour,
                     *tube(centre+loop+along*(k-.5*(turns-1))*1.8*wire, wire, 6, cap=False))

    cords = []
    for offset, out in ((.0265, .0072), (.0210, .0026)):
        line = _clear_cord(hang(offset*s, out*s, .62), tunic, .0032*s)
        mesh.add("aiguillette_loops", "bullion", colour, *tube(line, .0021*s, 8))
        cords.append(line)
    laid = [dense(line, .003)[1] for line in cords]
    for offset, out, depth in ((.0112, -.0030, .80), (.0002, -.0078, .93)):
        # (its strands reach .0055 from the line)
        line = _clear_cord(hang(offset*s, out*s, depth), tunic, .0060*s, np.concatenate(laid), apart=.0082*s)
        plait(line)
        laid.append(dense(line, .003)[1])
    # The two cords are bound where they hang lowest, with a ring below the binding.
    i = int(np.argmin(cords[0][:, 2]))
    foot = .5*(cords[0][i]+cords[1][np.argmin(np.linalg.norm(cords[1]-cords[0][i], axis=1))])
    gap = np.linalg.norm(foot-cords[0][i])
    wound(foot, cords[0][i+1]-cords[0][i-1], gap+.0034*s, .0036*s, 4, .0013*s)
    a = np.linspace(0., TAU, 33)
    ring_ = foot+np.column_stack([.0085*s*np.sin(a), np.zeros(33), -.0125*s-.0125*s*np.cos(a)])
    ring_[:, 1] = np.max(_clear_cord(ring_+[0., .006, 0.], tunic, .0018*s, shoulder=0)[:, 1].min())
    mesh.add("aiguillette_ring", "bullion", colour, *tube(ring_, .0017*s, 8, cap=False))
    # The gathering: bound together, and looped over the button beside it.
    top = np.mean([line[-1] for line in (*cords, *laid[2:])], axis=0)
    wound(top, np.array([side*.8, 0., -1.]), .0066*s, .0062*s, 3, .0015*s)
    hook = np.linspace(top, row[1]+[side*.002, -.003, 0.], 9)
    mesh.add("aiguillette_hook", "bullion", colour, *tube(hook, .0016*s, 6))
    # Two tagged cords fall over the loops, each wound once and ending in a turned metal tag clear of the belt.
    support = np.concatenate(laid)
    for k, out in enumerate((-.001, .0075)):
        foot_z = low+.002+.013*s*k
        z = np.linspace(gather[2], foot_z, 40)
        x = gather[0]+side*s*(.001+(out-.001)*np.minimum(1., np.linspace(0., 3., 40)))
        line = np.column_stack([x, np.full(40, fig.axis[1]), z])
        for q in line:
            r = tunic.reshape(-1, 3)
            near = r[np.hypot(r[:, 0]-q[0], r[:, 2]-q[2]) < .012]
            q[1] = near[near[:, 1] < fig.axis[1]][:, 1].min()
        line = _clear_cord(line, tunic, .0040*s, support, shoulder=0, apart=.0066*s)
        support = np.concatenate([support, dense(line, .003)[1]])
        tag = foot_z+.040*s
        cord = line[line[:, 2] >= tag]
        mesh.add("aiguillette_tags", "bullion", colour, *tube(cord, .0018*s, 7))
        middle = cord[int(len(cord)*(.42+.12*k))]
        wound(middle, np.array([0., 0., 1.]), .0034*s, .0034*s, 7, .0012*s)
        z = np.array([0., .002, .004, .006, .021, .0225, .024, .0255, .040])*s
        tip = np.column_stack([np.interp(tag-z, line[::-1, 2], line[::-1, j]) for j in range(3)])
        mesh.add("aiguillette_tips", "brass", "#d6b45a",
                 *tube(tip, np.array([.0022, .0034, .0034, .0026, .0024, .0033, .0033, .0024, .0010])*s, 12))
        for h in (.009, .012):
            rim = [np.interp(tag-h*s, line[::-1, 2], line[::-1, j]) for j in range(3)] + \
                .0026*s*direction(np.linspace(0., TAU, 13))
            mesh.add("tip_rings", "bullion", colour, *tube(rim, .0006*s, 5, cap=False))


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


# One arm of a cross as (radius, angle from the arm's middle), the way round to the next arm: flared arms with hollow
# sides, or the narrow notched arms of a cross with eight points.
FLARED_ARM = ((1., -.42), (1., .42), (.535, .363), (.2, math.pi/4), (.535, math.pi/2-.363))
NOTCHED_ARM = ((1., -.40), (.56, 0.), (1., .40), (.11, math.pi/4))


def _inset(outline, width):
    """The closed outline (counter-clockwise, n x 2) moved in by `width`, its sharp corners cut off at three widths."""
    before, after = outline - np.roll(outline, 1, axis=0), np.roll(outline, -1, axis=0) - outline
    normals = [np.column_stack([-e[:, 1], e[:, 0]]) / np.linalg.norm(e, axis=1)[:, None] for e in (before, after)]
    middle = normals[0] + normals[1]
    middle /= np.linalg.norm(middle, axis=1)[:, None]
    reach = width / np.maximum((middle * normals[0]).sum(1), 1/3)
    return outline + middle * reach[:, None]


def medal(mesh, fig, pid, kind, colours, *, z, theta, size, mount=None):
    """A medal, cross, breast star or bar of medals on the dressed chest at height z and angle theta. A bar's colours are
    its ribbons, each a list of (colour, share of the width) stripes."""
    p, d = mount if mount is not None else fig.outer_point(z, theta, .004)
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    if mount is None:
        # A flat badge must clear the coat over its entire footprint. Fit
        # the tangent across the chest, then seat it on the highest fold.
        span = size*.52 if kind == "ribbons" else size
        low, high = {"ribbons": (-size*.50, .004), "medal": (-size, size*1.65)}.get(kind, (-size, size))
        rel = fig.dressed - p
        patch = rel[(rel[:, 2] >= low-.004) & (rel[:, 2] <= high+.004)
                    & (np.abs(rel @ side) <= span+.004) & (rel @ d > -.028)]
        if len(patch) >= 3:
            x = patch @ side
            x -= x.mean()
            slope = (x @ (patch @ d)) / (x @ x + .0001)
            d = (d - slope*side) / math.sqrt(1+slope*slope)
            side = np.cross(up, d)
            p = p + d*((patch @ d).max() + .004)
    if kind == "star":
        # Separate cut rays, each a ridge ending in its own point, the longest at each of the eight points.
        a = angles(112)
        ray = np.arange(112)//2
        r = size * (.66 + .34*(1 - np.abs((ray+3.5)%7 - 3.5)/3.5)**1.2)
        r[1::2] = np.minimum(r[1::2], np.roll(r, -1)[1::2]) * .90
        pts = np.column_stack([r*np.cos(a), -.0016*(np.arange(112)%2 == 0), r*np.sin(a)])
        v = np.concatenate([pts, [[0, -.004, 0]]])
        f = [(112, k, (k+1)%112) for k in range(112)]
        mesh.add(pid, "silver", colours[0], transform(v, p, side, -d, up), f)
        _place(mesh, pid+"_rim", "silver", "#cfcabb", _disc(size*.42, .002), p+d*.003, side, up, d)
        _place(mesh, pid+"_centre", "enamel", colours[1], _disc(size*.28, .002), p+d*.005, side, up, d)
        a = np.linspace(0., TAU, 25)[:, None]
        turn = np.cos(a)*side + np.sin(a)*up
        for radius in (.42, .28):
            mesh.add(pid+"_beading", "brass", "#d9c48a", *tube(p+.0062*d+size*radius*turn, .0006, 6, cap=False))
        mesh.add(pid+"_cipher", "brass", "#d9b45a", *tube(p+.0064*d+size*(.13+.05*np.cos(4*a))*turn, .0006, 6, cap=False))
    elif kind == "cross":
        # A solid cross standing proud of the cloth, its enamel let in below a metal edge of one width all round.
        notched = pid == "pour_le_merite"
        outline = np.array([(r*math.cos(a+b), r*math.sin(a+b)) for a in angles(4)
                            for r, b in (NOTCHED_ARM if notched else FLARED_ARM)])
        metal = ("silver", "#d4d8d4") if colours[0] == "#151515" else ("brass", "#e0c98c" if notched else "#d3b063")

        def flat(shape, height):
            return p + d*height + size*(np.outer(shape[:, 0], side) + np.outer(shape[:, 1], up))

        mesh.add(pid+"_rim", *metal, *loft([flat(outline, 0.), flat(outline, .0022)], cap_start=True, cap_end=True))
        face = _inset(outline, .05 if notched else .10)
        mesh.add(pid, "enamel" if colours[0] not in ("#d9b45a", "#d4d8d4") else metal[0], colours[0],
                 *loft([flat(face, .0018), flat(face, .0029)], cap_start=True, cap_end=True))
        if notched:  # a gold device fills each angle between the arms
            for a in angles(4) + math.pi/4:
                b = a + np.linspace(-.27, .27, 11)
                r = np.where(np.arange(11) % 2, .44, .60 - .5*np.abs(b-a))
                fan = np.vstack([.16*np.array([[math.cos(a), math.sin(a)]]), np.column_stack([r*np.cos(b), r*np.sin(b)])])
                mesh.add(pid+"_eagles", "brass", "#d9b45a",
                         *loft([flat(fan, .0002), flat(fan, .0016)], cap_start=True, cap_end=True))
        if len(colours) > 1:
            a = np.linspace(0., TAU, 25)[:, None]
            turn = np.cos(a)*side + np.sin(a)*up
            boss = .09 if notched else .30
            _place(mesh, pid + "_centre", "brass", colours[1], _disc(size*boss, .002, 20), p + d*.0034, side, up, d)
            if not notched:  # a wreathed medallion, a scroll on each arm, and the long ring it hangs by
                mesh.add(pid+"_relief", "brass", colours[1], *tube(p+.0046*d+size*.31*turn, .0007, 6, cap=False))
                mesh.add(pid+"_relief", "brass", colours[1],
                         *tube(p+.0046*d+size*(.15+.04*np.cos(3*a))*turn, .0006, 6, cap=False))
                for b in angles(4):
                    at = p + .0031*d + size*.68*(math.cos(b)*side + math.sin(b)*up)
                    mesh.add(pid+"_relief", "brass", colours[1],
                             *tube(at+size*(.12+.035*np.cos(4*a))*turn, .0006, 6, cap=False))
                mesh.add(pid+"_ring", "brass", "#d3b063",
                         *tube(p + .001*d + size*(.13*np.cos(a)*side + (1.36+.42*np.sin(a))*up), .0008, 6, cap=False))
    elif kind == "ribbons":
        # Ribbons mounted side by side, a medal over the foot of each. The medals are wider than their ribbons, so each
        # lies a little over the next.
        w, drop = size / len(colours), size * .36
        a = np.linspace(0., TAU, 25)[:, None]
        turn = np.cos(a)*side + np.sin(a)*up
        minis = (("gold", "cross"), ("silver", "disc"), ("silver", "cross"), ("gold", "disc"), ("gold", "disc"))
        for k, stripes in enumerate(colours):
            at = p + side*(k - (len(colours)-1)/2)*w
            left = -.5
            for colour, share in stripes:
                _place(mesh, f"{pid}_{colour.lstrip('#')}", "cloth", colour, box((w*share, .002, drop)),
                       at + side*(left + share/2)*w - up*drop/2, side, d, up)
                left += share
            metal, shape = minis[k % len(minis)]
            material, tone = ("brass", "#d9b45a") if metal == "gold" else ("silver", "#d4d8d4")
            hang = at - up*(drop - w*.05) + d*(.0008 + .0005*(len(colours)-k))
            if shape == "cross":
                medal(mesh, fig, f"{pid}_{metal}_cross", "cross", [tone], z=hang[2], theta=theta, size=w*.56, mount=(hang, d))
            else:
                _place(mesh, f"{pid}_{metal}_disc", material, tone, _disc(w*.55, .0022, 28), hang, side, up, d)
                for radius, thick in ((.50, .0006), (.27+.07*np.cos(5*a), .0005)):
                    mesh.add(f"{pid}_{metal}_relief", material, tone,
                             *tube(hang+.0013*d+w*radius*turn, thick, 6, cap=False))
    else:
        # A round medal on a ribbon folded to a point: broad at its top, the medal's ring at the fold, one colour down
        # the middle and the other along both edges.
        for x0, x1 in ((-1., -.36), (-.36, .36), (.36, 1.)):
            middle = x0+x1 == 0.
            face = np.array([p + size*(x*wide*side + z*up) for x, z, wide in ((x0, .37, .14), (x1, .37, .14),
                                                                            (x1, 1.65, .78), (x0, 1.65, .78))])
            mesh.add(pid + ("_ribbon" if middle else "_ribbon_edges"), "cloth", colours[1 if middle else 2],
                     *loft([face, face + .0024*d], cap_start=True, cap_end=True))
        a = np.linspace(0., TAU, 25)[:, None]
        ring = np.cos(a)*side+np.sin(a)*up
        link = p + d*.0017 + size*(.32*up + .105*ring)
        mesh.add(pid+"_link", "brass", colours[0], *tube(link, .0008, 6, cap=False))
        cv, cf = _disc(size * 0.5, 0.003, 20)
        at = p - up * size * .26
        _place(mesh, pid, "brass", colours[0], (cv, cf), at, side, up, d)
        mesh.add(pid+"_rim", "brass", "#f3d88f", *tube(at+.003*d+size*.43*ring, .00075, 6, cap=False))
        rays = (.24+.055*np.cos(8*a))*size
        mesh.add(pid+"_relief", "bullion", "#eac774", *tube(at+.003*d+rays*ring, .0005, 6, cap=False))


# --- inner layers and fur ------------------------------------------------------------------------------------------
def shirt_front(mesh, fig, *, z_lo, half_width, stand=None, vest=False, yoke_half_width=None):
    """A bound crew neck under the open jacket. Fit its yoke to the chart
    form in x,z so the neckline follows the hollows beside the neck."""
    u = np.linspace(-1., 1., 33 if stand is None else len(stand))
    top = fig.neck_z - .042 + (.022 if stand is None else .010)*u*u
    triangles = fig.d.body[fig.d.body_faces]
    triangles = triangles[(triangles[:, :, 2].max(1) >= z_lo) &
                          (triangles[:, :, 2].min(1) <= top.max()) &
                          (np.abs(triangles[:, :, 0]-fig.axis[0]).min(1) <= half_width+.012)]
    a, b, c = triangles.transpose(1, 0, 2)
    ab, ac = b-a, c-a
    det = ab[:, 0]*ac[:, 2] - ac[:, 0]*ab[:, 2]
    det = np.where(np.abs(det) < 1e-14, np.nan, det)
    rows = []
    for t in np.linspace(0., 1., 1+math.ceil((top.max()-z_lo)/.005)):
        z = z_lo + t*(top-z_lo)
        # Widen the tuck below the chest while keeping the yoke under the stand.
        width = half_width
        if vest:
            width -= .025*np.clip((z - (fig.neck_z - .120))/.075, 0, 1)
        if yoke_half_width is not None:
            t = np.clip((fig.neck_z - .050 - z)/.094, 0, 1)
            width = yoke_half_width + (half_width-yoke_half_width)*t*t*(3-2*t)
        x = fig.axis[0] + width*u
        dx, dz = x[:, None]-a[:, 0], z[:, None]-a[:, 2]
        v = (dx*ac[:, 2] - dz*ac[:, 0]) / det
        w = (dz*ab[:, 0] - dx*ab[:, 2]) / det
        y = np.where((v>=0) & (w>=0) & (v+w<=1), a[:, 1]+v*ab[:, 1]+w*ac[:, 1], np.inf).min(1)
        if not np.isfinite(y).all():
            raise ValueError("shirt yoke extends beyond the chart form")
        # Allow both layers between the inset display form and the bolero.
        rows.append(np.column_stack([x, y+(.0006 if stand is not None else -.0016), z]))
    if vest:
        # The hem rises above the sash at the sides too. Continue each
        # shirt row around the waist, joining the two front edges exactly.
        back = []
        edges = fig.d.body[fig.d.body_faces]
        p, q = edges.reshape(-1, 3), np.roll(edges, -1, axis=1).reshape(-1, 3)
        for row in rows:
            z = row[0, 2]
            if z > fig.waist_z + .090:
                break
            cut = (p[:, 2]<z) & (q[:, 2]>=z)
            start, delta = p[cut], q[cut]-p[cut]
            xy = start[:, :2] + delta[:, :2]*((z-start[:, 2])/delta[:, 2])[:, None] - fig.axis
            # The posed arms lie outside this chart form's torso.
            xy = xy[np.abs(xy[:, 0]) < .13]
            theta = np.arctan2(xy[:, 0], -xy[:, 1])
            ends = row[[-1, 0], :2]-fig.axis
            left, right = np.arctan2(ends[:, 0], -ends[:, 1])
            arc = np.linspace(left, TAU+right, 81)[1:-1]
            r = np.interp(arc, theta, np.linalg.norm(xy, axis=1), period=TAU)
            side = [*fig.axis, z] + direction(arc)*(r-.0005)[:, None]
            back.append(np.vstack([row[-1], side, row[0]]))
        mesh.add("shirt_back", "cloth", "#eeeade", *loft(back, closed=False))
        _open_zouave_vest(mesh, np.asarray(rows), np.asarray(back), fig.waist_z)
    if stand is None:
        mesh.add("neck_binding", "cloth", "#f6f2e7", *tube(rows[-1], .0022, 7))
    else:
        rows.append(stand)
        mesh.add("neck_binding", "cloth", "#f6f2e7", *tube(stand, .001, 6))
    mesh.add("shirt", "cloth", "#eeeade", *loft(rows, closed=False))


def zouave_waist(mesh, fig):
    """Show the exposed sash and belt between the age-two jacket fronts.
    The return behind the jacket is not modelled. The full waist sections
    still determine the strap profile over the shirt and gathered trousers."""
    waist = fig.waist_z
    # End the shirt just above the casing's front edge, behind the sash. The elastic can hold the casing closer to the
    # form than the shirt lies, so a tail tucked into it would show through.
    casing = next((s for k, s in fig.d.panels.items() if k == "trousers::waistband"), None)
    if casing is None:
        raise ValueError("Zouave belt needs the draped trousers")
    band = fig.d.cloth[slice(*casing)]
    band = band[(np.abs(band[:, 0]-fig.axis[0]) < .069) & (band[:, 1] < fig.axis[1])]
    hem = band[:, 2].max()+.002
    # Narrower trousers settle higher. The sash keeps 5 mm over the casing and the belt stays on its middle.
    middle = max(waist, hem-.025)
    if middle > waist+.015:
        raise ValueError("the sash does not reach the shirt over the casing")
    shirt_front(mesh, fig, z_lo=hem, half_width=.069, yoke_half_width=.034)
    # _waist samples both the dressed vertices and the edges of each panel.
    # Leave the original figure intact for the sleeve, shoe and trim builders.
    inner = copy(fig)
    inner.d = copy(fig.d)
    inner.d.panels = {k: v for k, v in fig.d.panels.items() if k.startswith("trousers::")}
    inner.dressed = np.vstack([mesh.parts["shirt"]["v"][0],
                               *(fig.d.cloth[a:b] for a, b in inner.d.panels.values())])

    sides = []
    for suffix in ("R", "L"):
        lo, hi = fig.d.panels["jacket::front."+suffix]
        faces = fig.d.faces
        tris = fig.d.cloth[faces[(faces[:, 0] >= lo) & (faces[:, 0] < hi)]]
        sides.append((tris.reshape(-1, 3), np.roll(tris, -1, axis=1).reshape(-1, 3)))

    def opening(row, inset):
        # Intersect at each turn's own height. The opening narrows upwards.
        z = row[0, 2]
        ends = []
        for (a, b), sign in zip(sides, (-1, 1)):
            cut = (a[:, 2] > z) != (b[:, 2] > z)
            p, delta = a[cut], b[cut]-a[cut]
            hit = p + delta*((z-p[:, 2])/delta[:, 2])[:, None]
            front = hit[hit[:, 1] < fig.axis[1]]
            if not len(front):
                raise ValueError("belt extends beyond the jacket front")
            ends.append(sign*((sign*front[:, 0]).min()-inset))
        # Keep the centre-facing arc and inset both ends towards the opening.
        arc = row[row[:, 1] < fig.axis[1]]
        lo, hi = ends
        if not lo < fig.axis[0] < hi or lo < arc[:, 0].min() or hi > arc[:, 0].max():
            raise ValueError("belt needs an open jacket across the sash")
        arc = arc[np.argsort(arc[:, 0])]
        x = np.linspace(lo, hi, 33)
        return np.column_stack([x, np.interp(x, arc[:, 0], arc[:, 1]), np.full_like(x, z)])

    under = sash(mesh, inner, colour="#243560", centre=middle, width=.060, opening=opening)
    belt(mesh, inner, colour="#8c744c", centre=middle, width=.034, buckle="ring", under=under, opening=opening)


def _open_zouave_vest(mesh, shirt, back, waist):
    """Age-five underlayers. Reuse the shirt grid so the two open edges
    follow the chest even in the narrow space below the jacket neckline."""
    mid = shirt.shape[1]//2
    left, right = mid-6, mid+6
    front = shirt[:-2] - [0, .0012, 0]
    for panel, edge, step in ((front[:, :left+1], -1, -1), (front[:, right:], 0, 1)):
        mesh.add("vest_front", "cloth", "#1b2442", *loft(panel, closed=False))
        turn = np.vstack([panel[:, edge], panel[-1, edge+step::step]])
        mesh.add("vest_turn", "cloth", "#243154", *tube(turn - [0, .00025, 0], .00065, 6))

    # Continue the waist around the flanks. Join the fronts exactly,
    # easing their forward offset into the outward normal at each side.
    delta = np.roll(back, -1, axis=1) - np.roll(back, 1, axis=1)
    outside = np.cross(delta, [0, 0, 1])
    outside /= np.linalg.norm(outside, axis=2, keepdims=True)
    for i in range(4):
        for j in (i, -1-i):
            outside[:, j] = (i/4)*outside[:, j] + (1-i/4)*np.array([0, -1, 0])
    mesh.add("vest_back", "cloth", "#1b2442", *loft(back+.0012*outside, closed=False))

    def at_height(grid, height):
        z = grid[:, mid, 2]
        i = np.searchsorted(z, height)
        if i == 0 or i == len(z):
            raise ValueError("front fastening outside the shirt grid")
        return grid[i-1] + (grid[i]-grid[i-1])*((height-z[i-1])/(z[i]-z[i-1]))

    def button_frame(grid, height, index):
        row = at_height(grid, height)
        across = row[index+1] - row[index-1]
        across /= np.linalg.norm(across)
        up = at_height(grid, height+.001)[index] - row[index]
        normal = np.cross(across, up)
        normal /= np.linalg.norm(normal)
        return row, across, np.cross(normal, across), normal

    # Keep the marked spacing. The vest lifts 7 mm at the waistband. The
    # lowest of its five fastenings is out of sight inside the trousers.
    for height in waist + .007 + np.linspace(.010, .19238, 5)[1:]:
        row, across, up, normal = button_frame(front, height, left-4)
        centre = row[left-4]+.0026*normal
        _place(mesh, "vest_buttons", "brass", "#c9a24a", sphere(.0065, 8, 20, squash=.38),
               centre, across, up, normal)
        # The left front has a 16 mm worked slit, 13 mm in from its edge.
        edge = row[right:]
        length = np.r_[0., np.cumsum(np.linalg.norm(np.diff(edge, axis=0), axis=1))]
        slit = np.column_stack([np.interp(np.linspace(.013, .029, 9), length, c) for c in edge.T])
        mesh.add("vest_holes", "cloth", "#080c19", *tube(slit-[0, .0007, 0], .00075, 6))
        loop = np.vstack([slit+[0, 0, .001], slit[::-1]-[0, 0, .001], slit[0]+[0, 0, .001]])
        mesh.add("vest_stitches", "cloth", "#41537c", *tube(loop-[0, .0008, 0], .00045, 6, cap=False))

    # Only three of the cotton shirt's five 10 mm buttons lie above the sash.
    for i in (mid-3, mid+3):
        mesh.add("placket_edge", "cloth", "#d9cebb", *tube(shirt[:, i]-[0, .0004, 0], .00042, 6))
    for y in (.05306, .12660, .20013):
        row, across, up, normal = button_frame(shirt, waist+y, mid)
        centre = row[mid]+.0018*normal
        _place(mesh, "placket_buttons", "enamel", "#e6d9c0", sphere(.005, 8, 16, squash=.32),
               centre, across, up, normal)
        mesh.add("placket_thread", "cloth", "#9b8b74", *tube(
            [centre+.0016*normal+h*up for h in (-.0014, .0014)], .00048, 6))


def zouave_buttonholes(mesh, drape, pattern, *, slit="#080c19", thread="#243253"):
    """Worked slits on the left front. Shirts interleave the button
    circles and slits, while the jacket groups them by kind."""
    piece = next(p for p in pattern["pieces"] if p["id"].split("::")[-1] == "front")
    instance = piece["id"] + ".L"
    lo, hi = drape.panels[instance]
    faces = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
    board = _piece_to_board(drape, piece, instance)
    marks = piece["internal"]
    first = next(i for i, mark in enumerate(marks) if "buttonholes, L front" in mark.get("label", ""))
    count = int(marks[first]["label"].split()[0])
    holes = [m for m in marks[first:] if m["kind"] == "draw" and len(m["pts"]) == 2]
    if len(holes) < count:
        raise ValueError("missing marked buttonhole")
    for mark in holes[:count]:
        a, b = board(mark["pts"])
        edge = np.array([a[1]-b[1], b[0]-a[0]])
        edge *= .0012 / np.linalg.norm(edge)
        axis = np.linspace(a, b, 7)
        xyz, n = _map_flat(drape, faces, axis)
        mesh.add("buttonholes", "cloth", slit, *tube(xyz+.0015*n, .00085, 6))
        loop = np.vstack([axis+edge, axis[::-1]-edge, a+edge])
        xyz, n = _map_flat(drape, faces, loop)
        mesh.add("buttonhole_stitches", "cloth", thread, *tube(xyz+.0019*n, .0006, 6, cap=False))


def placket_buttons(mesh, d, front, *, brass=False):
    """Read the marked diameters and centres on the right front of an
    individual garment. The opposite panel carries the worked holes."""
    circles = [np.array(m["pts"]) for m in front["internal"] if m["kind"] == "draw" and m.get("closed")]
    centres = [(p.min(0)+p.max(0))/2 for p in circles]
    lo, hi = d.panels["front.R"]
    faces = d.faces[(d.faces[:, 0] >= lo) & (d.faces[:, 0] < hi)]
    board = _piece_to_board(d, front, "front.R")
    buttons, normals = _map_flat(d, faces, board(centres))
    for p, n, circle in zip(buttons, normals, circles):
        radius = np.ptp(circle[:, 0])/2000
        x = np.cross(n, [0., 0., 1.])
        x /= np.linalg.norm(x)
        y = np.cross(n, x)
        if brass:
            centre = p + .0024*n
            _place(mesh, "placket_buttons", "brass", "#c9a24a", sphere(radius, 8, 20, squash=.42),
                   centre, x, y, n)
        else:
            # Keep a thin button beneath a lapping front. Where the
            # placket curls, clear the cloth across the whole button.
            rim = board(circle)
            mid = (rim.min(0)+rim.max(0))/2
            samples, _ = _map_flat(d, faces, np.vstack([rim, .5*(rim+mid)]))
            delta = samples-p
            height = delta@n
            r2 = np.sum(delta*delta, axis=1)-height*height
            underside = .18*np.sqrt(np.maximum(0., radius*radius-r2))
            centre = p + (.00065 + max(.18*radius, (height+underside).max()))*n
            _place(mesh, "placket_buttons", "enamel", "#e6d9c0", sphere(radius, 8, 20, squash=.18),
                   centre, x, y, n)
            mesh.add("placket_thread", "cloth", "#9b8b74", *tube(
                [centre+.18*radius*n+h*y for h in (-.0014, .0014)], .00048, 6))


def doublet_loops(mesh, drape, pattern):
    """The buttons are drawn once on the shared front cut. At those same
    heights work thread eyes into the opposite edge, even when worn open."""
    front = next(p for p in pattern["pieces"] if p["id"].split("::")[-1] == "front")
    marks = front["internal"]
    first = next(i for i, m in enumerate(marks) if "thread loops" in m.get("label", ""))
    instance = front["id"] + ".R"
    lo, hi = drape.panels[instance]
    host = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
    board = _piece_to_board(drape, front, instance)
    edge = front["vertices"]["cfn"][0]
    for mark in marks[first:]:
        if not mark.get("closed"):
            continue
        circle = np.asarray(mark["pts"])
        x, y = .5*(circle.min(0)+circle.max(0))
        radius = np.ptp(circle[:, 0])/2000
        (a, b, inside), normals = _map_flat(drape, host, board([[edge, y+2], [edge, y-2], [x, y]]))
        normal = normals[:2].mean(0)
        up = (a-b)/np.linalg.norm(a-b)
        out = (a+b)*.5-inside
        out /= np.linalg.norm(out)
        # The loop goes round the shank when the fronts meet. When open
        # it hangs freely from the same two stitches on the right front.
        t = np.linspace(0., math.pi, 19)[:, None]
        centre = (a+b)*.5 + (edge-x)*.001*out
        arc = centre+radius*(.78*np.sin(t)*out+.55*np.cos(t)*up)
        line = np.vstack([a, arc, b])+.0016*normal
        mesh.add("doublet_loops", "cloth", "#d39c53", *tube(line, .00078, 6))


def _pullover_trim(mesh, d, pieces):
    """Bound neckline, back opening and buttons on the gathered cuffs.

    The solver welds the bands closed and leaves the marked back slit
    uncut. The facing and fastenings here depict that closed state.
    """
    ivory = "#f3f0e8"
    normals = d.vertex_normals()

    def faces(name):
        lo, hi = d.panels[name]
        return d.faces[(d.faces[:, 0] >= lo) & (d.faces[:, 0] < hi)]

    # Follow the actual boundary samples between the two shoulder points
    # on each unfolded half. Both end pairs share a weld at the shoulder.
    binding = []
    for name in ("back", "front"):
        f = faces(name)
        edges = np.stack((f, np.roll(f, -1, axis=1)), axis=-1).reshape(-1, 2)
        edges, counts = np.unique(np.sort(edges, axis=1), axis=0, return_counts=True)
        boundary = np.unique(edges[counts == 1])
        piece = pieces[name]
        maps = _board_maps(d, piece, name)
        shoulders = sorted(board([piece["vertices"]["snp"]])[0, 0] for board in maps)
        # A curved back neck can dip below its centre mark. Keep the
        # entire upper boundary between the two shoulder endpoints.
        low = maps[0]([piece["vertices"]["ua"]])[0, 1]
        x, y = d.flat[boundary].T
        neck = boundary[(x >= shoulders[0]-1e-6) & (x <= shoulders[1]+1e-6) & (y >= low-1e-6)]
        neck = neck[np.argsort(d.flat[neck, 0])]
        if len(neck) < 3 or not np.allclose(d.flat[neck[[0, -1]], 0], shoulders, atol=1e-6):
            raise ValueError(f"{name}: could not locate both ends of the neck binding")
        binding.append(neck)
    back_neck, front_neck = binding
    if not np.allclose(d.cloth[back_neck[[0, -1]]], d.cloth[front_neck[[-1, 0]]], atol=1e-6):
        raise ValueError("pullover neck has open shoulder seams")
    rim = np.r_[back_neck[:-1], front_neck[:-1]]
    outward = normals[rim].copy()
    outward[[0, len(back_neck)-1]] += normals[[front_neck[-1], back_neck[-1]]]
    outward /= np.linalg.norm(outward, axis=1, keepdims=True)
    centre = d.cloth[rim] + .0015*outward
    tangent = np.roll(centre, -1, axis=0) - np.roll(centre, 1, axis=0)
    across = np.cross(outward, tangent)
    across /= np.linalg.norm(across, axis=1, keepdims=True)
    # Close both directions so the tube shares normals all the way round.
    v, f = loft([centre + .00105*(math.cos(t)*outward + math.sin(t)*across)
                 for t in np.linspace(0, TAU, 9)])
    mesh.add("neck_binding", "cloth", ivory, v[:-len(rim)], f % (len(v)-len(rim)))

    back = pieces["back"]
    a, b = next(mark["pts"] for mark in back["internal"] if mark["kind"] == "cut")
    opening = _board_maps(d, back, "back")[0]([a, b])
    line = np.linspace(*opening, 41)
    for offset, radius, colour in [(0, .00055, "#897d6b"), (-.0016, .0009, ivory), (.0016, .0009, ivory)]:
        points, n = _map_flat(d, faces("back"), line + [offset, 0])
        mesh.add("back_facing" if offset else "back_slit", "cloth", colour,
                 *tube(points+.0013*n, radius, 6))
    _sewn_cuffs(mesh, d, pieces, opening[0])


def _sewn_cuffs(mesh, d, pieces, back_slit=None):
    """Place the fastenings on the welded bands and any lawn trim on their free edge."""
    def faces(name):
        lo, hi = d.panels[name]
        return d.faces[(d.faces[:, 0] >= lo) & (d.faces[:, 0] < hi)]

    def button(name, anchors, radius):
        points, directions = _map_flat(d, faces(name), anchors)
        if not np.allclose(points, points[0], atol=1e-6):
            raise ValueError(f"{name}: wrist band is open at the button")
        p, n = points[0], directions.sum(axis=0)
        n /= np.linalg.norm(n)
        x = np.cross(n, np.eye(3)[np.argmin(np.abs(n))])
        x /= np.linalg.norm(x)
        y = np.cross(n, x)
        centre = p + (.001+.32*radius)*n
        _place(mesh, "shirt_buttons", "enamel", "#e6d9c0", sphere(radius, 8, 16, squash=.32),
               centre, x, y, n)
        mesh.add("button_thread", "cloth", "#d4cbb9", *tube(
            [centre+.32*radius*n+h*y for h in (-.0014, .0014)], .00048, 6))

    band = pieces["wrist_band"]
    mark = next(m for m in band["internal"] if m.get("label") == "button")
    radius = np.ptp(np.asarray(mark["pts"])[:, 0])/2000
    # The simulation has taken up the extension and folded the band.
    # The button closes at the welded ends, halfway up the finished cuff.
    for side in ("R", "L"):
        name = "wrist_band." + side
        corners = _piece_to_board(d, band, name)([band["vertices"][c] for c in ("bl", "tl", "br", "tr")])
        button(name, corners.reshape(2, 2, 2).mean(axis=1), radius)
        if "wrist_frill" in pieces:
            # Start on the actual cuff curve. Continue along the wrist axis
            # while the folded lawn flares over the hand.
            cut = pieces["wrist_frill"]["vertices"]
            length = (cut["tl"][1]-cut["bl"][1])/2000
            waves = round((cut["br"][0]-cut["bl"][0])/(1000*length))
            t = angles(waves*10)
            base, normal = _map_flat(d, faces(name),
                                     np.linspace(corners[0], corners[2], len(t), endpoint=False))
            top, _ = _map_flat(d, faces(name), np.linspace(corners[1], corners[3], len(t), endpoint=False))
            axis = (base-top).mean(0)
            axis /= np.linalg.norm(axis)
            radial = base-base.mean(0)
            radial -= np.outer(radial@axis, axis)
            radial /= np.linalg.norm(radial, axis=1, keepdims=True)
            # A splayed thumb can reach outside the flare. Bound each
            # strip by the hand sections at both ends and any vertices
            # between them, including edges spanning the entire strip.
            origin = base.mean(0)
            rel = d.body-origin
            h = rel@axis
            a, b = d.body_faces.ravel(), np.roll(d.body_faces, 1, axis=1).ravel()
            rows = []
            for u in (0, .10, .25, .55, .8, 1):
                row = base + .0007*normal + length*u*(
                    (.36+.13*np.sin(waves*t+.5*u))[:, None]*radial +
                    np.outer(1+.075*u*np.cos(waves*t), axis))
                rows.append(row)
            for first, second in pairwise(rows):
                low, high = ((first-origin)@axis).min(), ((second-origin)@axis).max()
                samples = [rel[(h >= low) & (h <= high)]]
                for z in (low, high):
                    cut = (h[a] < z) & (h[b] >= z)
                    j, k = a[cut], b[cut]
                    samples.append(rel[j]+(rel[k]-rel[j])*((z-h[j])/(h[k]-h[j]))[:, None])
                hand = np.vstack(samples)
                hand = hand[np.linalg.norm(hand, axis=1) < .065]
                if len(hand):
                    extent = (hand@radial.T).max(0) + .0012
                    # The sewn edge stays on the cuff even where the
                    # thumb requires the next row to flare sharply.
                    for row in ((second,) if first is rows[0] else (first, second)):
                        reach = ((row-origin)*radial).sum(1)
                        row += np.maximum(0., extent-reach)[:, None]*radial
            if np.cross(base[1]-base[0], axis)@normal[0] < 0:
                rows = [row[::-1] for row in rows]
            mesh.add("gathered_frill", "cloth", "#f3f0e8", *loft(rows))
            mesh.add("frill_edge", "cloth", "#ede5d6", *tube(np.vstack([rows[-1], rows[-1][0]]), .0008, 5, cap=False))
    if back_slit is not None:
        button("back", [back_slit+[.006, -.008]], radius)


def cotton_shirt(mesh, fig, pattern):
    """Finish the unfastened shirt on its own form. Keep each mark on its
    own panel even where one side of the placket laps over the other."""
    d = fig.d
    pieces = {p["id"]: p for p in pattern["pieces"]}
    if pieces["front"]["cut"].get("on_fold"):
        return _pullover_trim(mesh, d, pieces)
    ivory = "#f3f0e8"
    def folded(piece):
        return (piece["vertices"]["tl"][1]-piece["vertices"]["bl"][1]) / 2000

    if "wrist_band.R" in d.panels:
        _sewn_cuffs(mesh, d, pieces)
    else:
        wrist = folded(pieces["wrist_frill"]) if "wrist_frill" in pieces else None
        frills(mesh, fig, ivory, shirt=True, collar=False, wrist_frill=wrist)
    zouave_buttonholes(mesh, d, pattern, slit="#786f60", thread="#d8cdb9")
    placket_buttons(mesh, d, pieces["front"])
    if "frill" not in pieces:
        return  # The plain stand is itself a draped panel.

    # The open frill follows the folded collar's actual top edge from one
    # front end round the nape to the other. The cut supplies the gather ratio.
    collar = pieces["collar"]["vertices"]
    dx, dy = np.subtract(collar["fe_top"], collar["cb_top"])
    lo, hi = d.panels["collar"]
    faces = d.faces[(d.faces[:, 0] >= lo) & (d.faces[:, 0] < hi)]
    flat = d.flat[lo:hi]
    origin = np.array([(flat[:, 0].min()+flat[:, 0].max())/2,
                       flat[:, 1].max() - dy/1000])
    t = np.linspace(-1, 1, 241)
    seam, outward = _map_flat(d, faces, origin + np.c_[dx*t, dy*np.abs(t)]/1000)
    frill = pieces["frill"]
    height = folded(frill)
    length = frill["vertices"]["br"][0] - frill["vertices"]["bl"][0]
    gathers = round(length/(2000*height))
    wave = np.sin(math.pi*gathers*t)
    rows = [seam + outward*(.0007+height*u*(.38+.28*wave))[:, None]
            + np.outer(height*u*(.92+.08*u*wave), [0., 0., 1.]) for u in (0, .3, .65, 1)]
    # The neck can widen into the rolled edge. Allow for the
    # tube radius as well as the same stand-off as at the seam. Only the
    # free edge moves, and the turned cord follows that exact edge.
    radius = .0007
    centre = seam[:, :2].mean(0)
    radial = rows[-1][:, :2] - centre
    distance = np.linalg.norm(radial, axis=1)
    if not np.all(np.isfinite(distance) & (distance > 1e-9)):
        raise ValueError("Collar edge needs a defined direction from the neck centre")
    angle = np.arctan2(radial[:, 0], -radial[:, 1])
    neck = np.array([_body_section(d, centre, z, a, .123)
                     for z, a in zip(rows[-1][:, 2], angle)])
    lift = np.maximum(0., neck + radius + .0007 - distance)
    rows[-1][:, :2] += radial * (lift / distance)[:, None]
    mesh.add("collar_frill", "cloth", ivory, *loft(rows, closed=False))
    mesh.add("collar_turn", "cloth", "#ede5d6", *tube(rows[-1], radius, 5))


def _body_section(drape, centre, z, angle, reach):
    """Radius in the requested directions on a horizontal cut of the chart form."""
    faces = drape.body_faces
    h = drape.body[:, 2]
    a, b = faces.ravel(), np.roll(faces, 1, axis=1).ravel()
    cut = (h[a] < z) & (h[b] >= z)
    p = drape.body[a[cut]]
    delta = drape.body[b[cut]] - p
    xy = p[:, :2] + delta[:, :2]*((z-p[:, 2])/delta[:, 2])[:, None] - centre
    xy = xy[np.linalg.norm(xy, axis=1) < reach]
    return np.interp(angle, np.arctan2(xy[:, 0], -xy[:, 1]), np.linalg.norm(xy, axis=1), period=TAU)


def closed_vest(mesh, fig, colour):
    """Younger Zouave. The separate vest's front edge runs from -10 to
    182.708 mm at centre front, the base of the neck. Model its turn under
    the open jacket: three 4 mm rows of braid down each front, one round
    the neck."""
    z0 = fig.waist_z - .010
    u = np.linspace(-1., 1., 97)
    z1 = fig.waist_z + .182708 + .014*u*u
    levels = np.linspace(z0, z1.max(), 73)
    rows = []
    for z in levels:
        spread = .85 + 1.33 * max(0, 1 - (z-z0)/.13)
        angle = spread*u
        r = _body_section(fig.d, fig.axis, z, angle, .123)
        rows.append([*fig.axis, z] + direction(angle)*(r+.0004)[:, None])
    rows = np.array(rows)
    # Trim the upper edge to the neck.
    height = np.linspace(z0, z1, len(levels))
    grid = np.empty_like(rows)
    for i in range(len(u)):
        for c in range(3):
            grid[:, i, c] = np.interp(height[:, i], levels, rows[:, i, c])
    mesh.add("vest", "cloth", colour, *loft(grid, closed=False))

    mid = len(u)//2

    def row(lines, start):
        """One rounded row of braid, `start` to `start`+4 mm along each cloth line from its first point."""
        across = start + .004*np.linspace(0, 1, 7)
        rise = .0005 + .0010*np.sin(np.linspace(0, math.pi, 7))**.6
        strip = []
        for line in lines:
            s = np.r_[0, np.cumsum(np.linalg.norm(np.diff(line, axis=0), axis=1))]
            p = np.stack([np.interp(across, s, line[:, c]) for c in range(3)], axis=1)
            out = p[:, :2] - fig.axis
            p[:, :2] += out/np.linalg.norm(out, axis=1)[:, None]*rise[:, None]
            strip.append(p)
        mesh.add("vest_braid", "cloth", "#c8322e", *loft(strip, closed=False))

    for side in (grid[:, mid::-1], grid[:, mid:]):
        for k in range(3):
            row(side[:-1], .004*k)
    row(grid[::-1].transpose(1, 0, 2), .0005)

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


def pelt(mesh, fig, *, colour, head_colour, saddle):
    """A grey wolf pelt laid round the shoulders and over the upper back, one side hanging down the left front with the
    stuffed head at its end, snout down. A band of `saddle` runs along the spine."""
    # the pelt wrapped round the neck and shoulders: a thick roll of fur, lowest at the back
    c = np.array([fig.axis[0], fig.axis[1], fig.neck_z - 0.03])
    r = fig.outer(fig.neck_z - 0.04, n=96)
    roll = []
    # as worn in the photo: over the left shoulder and round the back only, the right shoulder bare
    for a in np.linspace(0.45, math.pi + 0.55, 30):
        k = int(round(np.mod(a, TAU) / TAU * 96)) % 96
        dip = 0.025 * (1 - math.cos(a)) / 2
        roll.append(np.array([c[0], c[1], c[2] - dip]) + direction(a) * (r[k] + 0.018))
    v, f = tube(roll, 0.03, 14)
    mesh.add("pelt", "fur", colour, v, f, grizzle=1.)
    end_z = fig.waist_z + .022
    root = fur_strip(mesh, fig, "pelt", colour, from_side=1, to_theta=-.12, to_z=end_z, width=.118, thickness=.020, lift=.008)
    fur_strip(mesh, fig, "pelt_saddle", saddle, from_side=1, to_theta=-.12, to_z=end_z, width=.036, thickness=.003, lift=.0265)
    mesh.parts["pelt_saddle"].update(pile=.024, grizzle=.7)
    # One foreleg hangs free from the lower edge of the wrap. The paw
    # turns inwards at the wrist, slightly clear of the front of the skirt.
    t = np.linspace(0, 1, 23)
    path = root + np.column_stack([.012*np.sin(math.pi*t)-.008*t, .016-.043*t, .036-.196*t])
    radius = np.interp(t, [0, .15, .36, .76, .92, 1], [.012, .027, .024, .014, .018, .013])
    mesh.add("pelt_foreleg", "fur", colour, *tube(path, radius, 12), pile=.012, grizzle=.7)
    v, f = sphere(1., 7, 10)
    for i in (-1, 0, 1):
        tip = path[-1] + [i*.010, -.004, -.006 + abs(i)*.003]
        mesh.add("pelt_paw", "fur", "#c0b196", v*[.008,.012,.012]+tip, f, pile=.006)
    animal_head(mesh, fig, end_z, -.12, head_colour)

    # Age-2 pelt cut, round 001. The first part of the hide lies across
    # the shoulder. Hang the rest down the back, including both hind flaps.
    length, width = .52 * fig.stature, .24 * fig.stature
    stations = [.42, .62, .70, .76, .82, .95, 1.]
    half_widths = [.37, .40, .58, .60, .36, .20, .05]
    u = np.linspace(-1., 1., 25)
    rows = []
    rear = roll[int(np.argmin([abs(a - math.pi) for a in np.linspace(0.45, math.pi + 0.55, 30)]))][1]  # the back centre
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
    mesh.add("pelt_back", "fur", colour, *loft(rows, closed=False), pile=.016, grizzle=1.)
    mesh.add("pelt_saddle", "fur", saddle, *loft([r[10:15] + [0., .002, 0.] for r in rows], closed=False))
    # The two tail halves form a tapered tube. Seat its first ring under the fur.
    t = np.linspace(0., 1., 21)
    root = rows[-1][len(u)//2]
    tail = root + np.column_stack((.018*np.sin(4*t), .012*t, -.45*length*t))
    mesh.add("pelt_tail", "fur", head_colour, *tube(tail, width*(.06-.04*t)*2/math.pi, 10), pile=.014, grizzle=1.)


def animal_head(mesh, fig, height, angle, head_colour, tones=("#a08c6a", "#bfae90", "#8d7654")):
    """A soft mask with a long tapered snout hanging along the pile; tones are the cheeks', muzzle's and ear rims'
    fur."""
    cheek_c, muzzle_c, ear_c = tones
    p, out = fig.outer_point(height, angle, .043)
    up = np.array([0., 0., 1.])
    right = np.cross(up, out)
    lean = .38 if angle > -.3 else -.3
    along = up*math.cos(lean) + right*math.sin(lean)
    across = right*math.cos(lean) - up*math.sin(lean)
    scale = fig.stature / .95

    def point(x, y, z):
        return p + scale * (across*x + out*y + along*z)

    def tuft(name, colour, centre, axes, pile):
        v, f = sphere(1, 8, 16)
        _place(mesh, name, "fur", colour, (v*axes*scale, f), centre, across, -out, along)
        mesh.parts[name]["pile"] = pile

    # Cross sections from the nose to the nape. Local +y points out of the chest.
    rings = []
    for z, depth, rx, ry in [(-.091, .042, .012, .008), (-.079, .039, .019, .016),
                             (-.056, .030, .025, .022), (-.033, .020, .041, .032),
                             (-.009, .010, .053, .037), (.015, .004, .061, .039),
                             (.041, .001, .059, .035), (.068, -.002, .047, .024)]:
        rings.append([point(rx*math.cos(t), depth-ry*math.sin(t), z) for t in angles(24)])
    mesh.add("pelt_head", "fur", head_colour, *loft(rings, cap_start=True, cap_end=True), pile=.012, grizzle=.8)
    tuft("pelt_bridge", "#3b3228", point(0, .044, -.026), [.021, .009, .050], .007)
    tuft("pelt_crown", "#574a3a", point(0, .034, .022), [.040, .008, .030], .012)
    for sign in (-1, 1):
        tuft("pelt_cheeks", cheek_c, point(sign*.038, .021, -.022), [.021, .020, .036], .011)
        tuft("pelt_muzzle", muzzle_c, point(sign*.011, .036, -.068), [.013, .018, .024], .005)
        # The folded ear has a lined hollow and a rolled edge.
        rim = [point(sign*x, y, z) for x, y, z in
               [(.021,.034,.028), (.039,.040,.046), (.079,.024,.065),
                (.070,.026,.035), (.054,.031,.016), (.037,.037,.013)]]
        centre = point(sign*.046, .019, .033)
        mesh.add("ear_lining", "cloth", "#b39c78", rim+[centre], [(6, i, (i+1)%6) for i in range(6)])
        mesh.add("ear_roll", "fur", ear_c, *tube(rim+rim[:1], .006*scale, 8, cap=False), pile=.006)
        brow = [point(sign*x, y, z) for x, y, z in
                [(.012,.050,-.021), (.020,.050,-.011), (.034,.043,-.004), (.048,.035,-.001)]]
        mesh.add("pelt_brow", "fur", "#45382a", *tube(brow, .004*scale, 7), pile=.004)
        seam = [q - .007*along + .001*out for q in brow]
        mesh.add("pelt_eyes", "leather", "#221c15", *tube(seam, [.001,.0028,.002,.0006], 7))
    v, f = sphere(1, 7, 14)
    _place(mesh, "pelt_nose", "leather", "#241e1a", (v*[.014,.010,.009]*scale, f),
           point(0, .048, -.087), across, -out, along)


def bear_mask(mesh, fig, height, angle, colour, muzzle, lean=.62):
    """The flat, broad head left on a bear pelt: small round ears, a low brow and a short muzzle leaning by `lean`
    towards the wearer's left. The skull keeps the pelt's long pile, so only the face stands clear of it."""
    p, _ = fig.outer_point(height, angle, .024)
    # Lie along the chest, which slopes back towards the neck.
    up = fig.outer_point(height + .05, angle)[0] - fig.outer_point(height - .04, angle)[0]
    up /= np.linalg.norm(up)
    right = np.cross(up, direction(angle))
    right /= np.linalg.norm(right)
    out = np.cross(right, up)
    along = up*math.cos(lean) - right*math.sin(lean)
    across = right*math.cos(lean) + up*math.sin(lean)
    scale = fig.stature / .95

    def point(x, y, z):
        return p + scale * (across*x + out*y + along*z)

    def blob(name, material, tone, centre, axes, **extra):
        v, f = sphere(1, 8, 16)
        _place(mesh, name, material, tone, (v*axes*scale, f), point(*centre), across, -out, along)
        mesh.parts[name].update(extra)

    # Cross sections from the nose to the nape: z along the head, then the middle's height, half width and half depth.
    def shell(name, tone, rows, **extra):
        rings = [[point(rx*math.cos(t), y - ry*math.sin(t), z) for t in angles(28)] for z, y, rx, ry in rows]
        mesh.add(name, "fur", tone, *loft(rings, cap_start=True, cap_end=True), **extra)

    shell("bear_skull", colour, [(-.004, .006, .051, .021), (.010, .005, .056, .022), (.028, .001, .057, .021),
                                 (.048, -.004, .049, .017), (.068, -.009, .032, .010)], pile=.024, grizzle=.5)
    shell("bear_face", colour, [(-.034, .010, .026, .017), (-.022, .008, .038, .020), (-.008, .006, .049, .022),
                                (.006, .005, .050, .022)], pile=.011, grizzle=.4)
    shell("bear_muzzle", muzzle, [(-.069, .013, .010, .006), (-.062, .013, .019, .011), (-.047, .012, .024, .015),
                                  (-.031, .010, .027, .017), (-.018, .008, .028, .017)], pile=.008, grizzle=.4)
    for sign in (-1, 1):
        blob("bear_ruff", "fur", colour, (sign*.043, -.003, -.012), [.017, .024, .013], pile=.022, grizzle=.5)
        blob("bear_ears", "fur", colour, (sign*.044, .014, .036), [.015, .014, .008], pile=.012, grizzle=.4)
        blob("bear_ear_hollows", "fur", "#30251a", (sign*.043, .021, .034), [.007, .006, .003], pile=.006)
        blob("bear_brow", "fur", colour, (sign*.022, .024, .000), [.017, .008, .007], pile=.012, grizzle=.4)
        # Shut, or nearly: a dark slit slanting down to the muzzle.
        slit = [point(sign*x, y, z) for x, y, z in ((.012, .0285, -.019), (.018, .0290, -.0155), (.026, .0270, -.0145))]
        mesh.add("bear_eyes", "leather", "#120d0a", *tube(slit, [.0012, .0026, .0010], 7))
    blob("bear_nose", "leather", "#191310", (0, .019, -.069), [.0110, .0070, .0065])


def lacing(mesh, drape, pattern, beneath="#33271e"):
    """Finish the Viking tunic on the settled cut. Slits are visual insets only, showing the cloth `beneath`."""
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
                gape = .11*np.linalg.norm(b-a)  # a cut tab hangs away from its neighbour, over the long tunic beneath
                hem = drape.flat[_hem_path(drape, instance)]
                x = a[0] + np.array([-gape, gape])
                opening = np.vstack([np.c_[x, np.interp(x, *hem.T) + .0005], b])
                _clip_strip(mesh, drape, host, opening, "hem_slit", beneath, .0008)
                for edge in opening[:2]:
                    xyz, n = _map_flat(drape, host, np.linspace(edge, b, 32))
                    mesh.add("tab_edges", "leather", "#3f2a1b", *tube(xyz + n*.0016, .0011, 6))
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
    # The flap and its buttons face the front with the arms hanging. On the drape's raised arm the sleeve's centre line
    # faces up, so the flap goes a third of the way round towards the front seam.
    hem_w = sleeve["vertices"]["hem_f"][0] - sleeve["vertices"]["hem_b"][0]
    origin = np.asarray(mark["pts"][-1]) - [width/2, height] + [hem_w * 0.35, 0.0]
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


def _wrist_band(mesh, colour, rim, centre, axis, depth):
    """A narrow gathered band sewn to a sleeve's open end: it takes the shape of that edge and waves a little."""
    x = np.cross(axis, [0., 1., 0.])
    x /= np.linalg.norm(x)
    y = np.cross(axis, x)
    rel = rim - centre
    angle, reach = np.arctan2(rel@y, rel@x), np.hypot(rel@x, rel@y)
    t = angles(144)
    # the edge's own outline, evened over about a fifth of a turn
    near = np.exp(-.5*(np.angle(np.exp(1j*(t[:, None]-angle)))/.22)**2)
    r = near@reach/near.sum(1)
    rad = np.outer(np.cos(t), x) + np.outer(np.sin(t), y)
    wave = np.sin(13*t+.8*np.sin(2*t))
    rows = [centre + rad*(r+.0012+.0012*w+.0021*w*wave)[:, None]
            + np.outer(depth*u + .0011*w*np.cos(13*t+.8*np.sin(2*t)+.6), axis)
            for u in (-.45, 0., .3, .6, .85, 1.) for w in (max(u, 0.),)]
    mesh.add("gathered_frill", "cloth", colour, *loft(rows))
    mesh.add("frill_edge", "cloth", colour, *tube(np.vstack([rows[-1], rows[-1][0]]), .0008, 4, cap=False))


def _inside_collar(fig, rows, centre, n=192):
    """Draw a shirt's frill in where a jacket's standing collar surrounds it; above the collar it stands free."""
    lo, hi = fig.d.panels["jacket::collar"]
    first = fig.d.faces[:, 0]
    tris = fig.d.cloth[fig.d.faces[(first >= lo) & (first < hi)]]
    neck = copy(fig)
    neck.axis = centre[:2]
    rows = np.array(rows)
    out = rows[..., :2] - centre[:2]
    r = np.linalg.norm(out, axis=-1)
    base = rows[..., 2].min() - .001
    room = np.array([np.nanmin(np.vstack([np.full((1, n), np.inf), _sections(neck, tris, z, n)]), axis=0)
                     for z in np.arange(base, rows[..., 2].max() + .002, .001)])
    for axis in (0, 1):
        room = np.minimum(room, np.minimum(np.roll(room, 1, axis), np.roll(room, -1, axis)))
    level = np.round((rows[..., 2]-base)/.001).astype(int)
    turn = np.round(np.arctan2(out[..., 0], -out[..., 1])*n/TAU).astype(int) % n
    # 0.7 mm for the frill's own rolled edge, and a little air.
    rows[..., :2] = centre[:2] + out*(np.minimum(r, room[level, turn] - .0014)/r)[..., None]
    return list(rows)


def frills(mesh, fig, colour, *, collar=True, depth=.024, shirt=False, wrist_frill=None, plain_collar=False, vest=False,
           cuff=None):
    """Gathered trim flares from a fitted band at the neck and the open ends of the sleeves. `plain_collar`: the neck
    is a plain standing band (a shirt's collar), not a gathered frill. `cuff`: the finished depth (m) of a sleeve's own
    frill, which then follows the sleeve's edge as a narrow gathered band."""
    def ruffle(origin, axis, r, length, count, plain=False, turned=False, flare=(.56, .24)):
        axis = axis / np.linalg.norm(axis)
        x = np.cross(axis, [0., 1., 0.])
        x /= np.linalg.norm(x)
        y = np.cross(axis, x)
        t = angles(count * 8)
        rad = np.outer(np.cos(t), x) + np.outer(np.sin(t), y)
        rows = []
        if turned:
            # The turned wrist edge meets a hand whose thumb can splay
            # outside the circular cuff. Follow it only on that side.
            rel = fig.d.body - origin
            along = rel @ axis
            edges = fig.d.body_faces.ravel()
            ends = np.roll(fig.d.body_faces, 1, axis=1).ravel()
        levels = [0, .25, .55, .8, 1] if turned else [-.55, 0, .25, .55, .8, 1]
        if plain and shirt:
            levels = np.linspace(-.55, 1., 12)
        for u in levels:
            w = max(u, 0)
            if plain and shirt:
                # Fit the stand to actual neck sections. A circular collar
                # sized to the widest axis pierces the doublet at the sides.
                z = origin[2] + length*u
                radius = _body_section(fig.d, origin[:2], z, np.arctan2(rad[:, 0], -rad[:, 1]), .125)
                h = length * u + np.zeros_like(t)
                radius += .0006 * w * w
            elif plain:
                radius = r + length * w * w * .12 + np.zeros_like(t)
                h = length * u + np.zeros_like(t)
            else:
                radius = r + length * w * (flare[0] + flare[1]*np.sin(count*t + .6*w))
                h = length * (u + w*w*.11*np.cos(count*t))
                if turned:
                    limit = h.max() + .002
                    cut = (along[edges] < limit) & (along[ends] >= limit)
                    p, q = edges[cut], ends[cut]
                    section = rel[p] + (rel[q]-rel[p])*((limit-along[p])/(along[q]-along[p]))[:, None]
                    near = np.vstack([section, rel[(along >= 0) & (along <= limit)]])
                    near = near[np.linalg.norm(near, axis=1) < .065]
                    if len(near):
                        radius += np.maximum(0., (near@rad.T).max(0) + .001 - r - length*w*.32)
            rows.append(origin + rad * radius[:, None] + np.outer(h, axis))
        if plain and shirt:
            # Drop the stand below the chin along its fitted sections,
            # preserving the lower edge where the shirt joins it.
            fall = np.maximum(0., -rad[:, 1])
            column = np.arange(len(t))
            stand = np.asarray(rows)
            for i in range(1, len(rows)):
                level = i*(1 - .0065/(1.55*length)*fall)
                lower = np.floor(level).astype(int)
                rows[i] = stand[lower, column] + (level-lower)[:, None]*(
                    stand[np.ceil(level).astype(int), column] - stand[lower, column])
        mesh.add("gathered_frill", "cloth", colour, *loft(rows))
        mesh.add("frill_edge", "cloth", colour, *tube(np.vstack([rows[-1], rows[-1][0]]), .0009, 4, cap=False))
        if plain and vest:
            # The same folded 24 mm strip as on the separate shirt, turned
            # out over the stand. Leave the two ends open at centre front.
            order = np.arange(len(t)//4+1, len(t)*5//4) % len(t)
            wave = np.sin(np.linspace(0, 48*math.pi, len(order)))
            edge = rows[-1][order]
            angle = .76 - 1.32*fall[order] + .65*np.maximum(0., rad[order, 1])**2 + .18*wave
            gathers = [edge + rad[order]*(.012*u*np.cos(angle))[:, None]
                       + np.outer(.012*u*np.sin(angle), axis) for u in (0, .32, .7, 1)]
            if "jacket::collar" in fig.d.panels:
                gathers = _inside_collar(fig, gathers, origin)
            mesh.add("collar_frill", "cloth", colour, *loft(gathers, closed=False))
            mesh.add("collar_turn", "cloth", "#ede5d6", *tube(gathers[-1], .0007, 5))
        return rows[0]

    if collar:
        neck = fig.d.body
        section = neck[(np.abs(neck[:, 2]-fig.neck_z) < .006) & (np.abs(neck[:, 0]-fig.axis[0]) < .075)]
        centre = (section.min(0) + section.max(0))/2
        base = ruffle(centre - [0, 0, .014 if shirt and plain_collar else .018],
                      np.array([0., 0., 1.]), np.ptp(section[:, :2], axis=0).max()/2+.004, depth, 16,
                      plain=plain_collar)
        if shirt:
            # From the wearer's right at -x around the front (-y) to +x.
            yoke = .080 if fig.stature == .87 else .062
            shirt_front(mesh, fig, z_lo=fig.waist_z-.010 if vest else fig.neck_z-yoke,
                        half_width=.077 if vest else .052, stand=base[:len(base)//2+1], vest=vest)
    for side, suffix in ((-1, ".R"), (1, ".L")):
        idx = fig.d.piece("sleeve_lower"+suffix)
        if not len(idx):
            idx = fig.d.piece("sleeve"+suffix)
        if not len(idx):
            raise ValueError("missing sleeve for wrist trim")
        sleeve = fig.d.cloth[idx]
        axis = np.array([side*.53, .05, -.85])
        axis /= np.linalg.norm(axis)
        along = sleeve @ axis
        rim = sleeve[along > along.max()-.015]
        centre = (rim.min(0) + rim.max(0))/2
        centre += axis*(along.max()-centre@axis)
        if not shirt:
            if cuff:
                _wrist_band(mesh, colour, rim, centre, axis, cuff)
            else:
                ruffle(centre, axis, .031*fig.stature, .029*fig.stature, 14)
            continue
        # Centre the shirt on the wrist inside the loose sleeve. The turned
        # band extends under the outer coat, with its fastener on the visible lap.
        x = np.cross(axis, [0., 1., 0.])
        x /= np.linalg.norm(x)
        y = np.cross(axis, x)
        height, girth = (.024, .148) if fig.stature == 1.10 else (.019, .137)
        # A cylinder large enough for the thumb cuts through the outer sleeve
        # at the wrist. Bound each short section of the hand in the cuff plane.
        end = centre + axis*height*.42
        pts = fig.d.body-end
        h = pts@axis
        a = fig.d.body_faces.ravel()
        b = np.roll(fig.d.body_faces, 1, axis=1).ravel()
        levels = np.linspace(-height, 0., 17)
        cuts = []
        for z in levels:
            i = (h[a]<z) & (h[b]>=z)
            p, q = a[i], b[i]
            cuts.append(pts[p] + (pts[q]-pts[p])*((z-h[p])/(h[q]-h[p]))[:, None])
        plane = np.stack([x, y])
        t = angles(40)
        rays = np.column_stack([np.cos(t), np.sin(t)])
        support = np.full((len(levels), len(t)), -np.inf)
        for i, (lo, hi) in enumerate(zip(levels, levels[1:])):
            near = np.vstack([cuts[i], pts[(h >= lo) & (h <= hi)], cuts[i+1]])
            near = near[np.linalg.norm(near, axis=1) < .06]
            if not len(near):
                raise ValueError("no wrist under shirt band")
            # Both ends must enclose the entire slab, including long hand
            # edges crossing it without an interior vertex.
            bound = (near@plane.T@rays.T).max(0) + .0007
            np.maximum(support[i:i+2], bound, out=support[i:i+2])
        # Keep the visible lap at least as wide as the specified band. For
        # equally spaced normals, perimeter = 2 tan(pi/n) sum(support).
        target = girth/(2*len(t)*math.tan(math.pi/len(t)))
        support[-5:] += np.maximum(0, target-support[-5:].mean(1, keepdims=True))
        support[-1] += .0012  # clearance for the rolled edge at the thumb
        # Intersect consecutive supporting lines at each level.
        normals = np.stack([rays, np.roll(rays, -1, axis=0)], axis=1)
        offsets = np.stack([support, np.roll(support, -1, axis=1)], axis=2)
        profile = np.linalg.solve(normals, offsets[..., None])[..., 0]
        rings = end + profile@plane + levels[:, None, None]*axis
        mesh.add("shirt_band", "cloth", colour, *loft(rings))
        mesh.add("shirt_turn", "cloth", colour, *tube(np.vstack([rings[-1], rings[-1][0]]), .001, 5, cap=False))
        lap = rings[-5, [len(t)//4-1, len(t)//4]].mean(0)
        _place(mesh, "shirt_buttons", "enamel", "#e2d9bf", sphere(.005, 6, 12, squash=.4),
               lap + y*.0025, axis, x, y)
        if wrist_frill:
            centre = rings[-1].mean(0)
            ruffle(centre, axis, np.linalg.norm(rings[-1]-centre, axis=1).max(), wrist_frill, 14, turned=True)


def dress_waist(mesh, fig, *, colour):
    """The folded 60 mm sash sits just above the seam, including where the back gathers rise."""
    d = fig.d
    waist = []
    for panel in ("skirt_front", "skirt_back.L", "skirt_back.R"):
        ix = d.piece(panel)
        waist.extend(d.cloth[ix[d.flat[ix, 1] >= d.flat[ix, 1].max() - 1e-6], 2])
    centre = float(np.median(waist)) + .015
    # The skirt is attached all the way around. At low arm angles there
    # is no reliable gap between the elbow and the waist in a body slice.
    radii = waistband(mesh, fig, "dress_sash", "cloth", colour, centre=centre, width=.030,
                      lift=.0025, thickness=.002, cloth_only=True)
    for i in (0, 6):
        line = ring(fig.axis, radii[i]+.002, centre+(i-3)*.005)
        mesh.add("sash_selvedge", "cloth", "#cf5c74", *tube([*line, line[0]], .00085, 6, cap=False))
    # The knot sits low on the band, clear of the bodice slashes.
    bow(mesh, fig, colour=colour, centre=centre-.010, seat=radii[3, 0]+.002)


def bow(mesh, fig, *, colour, centre, seat=None):
    """Folded ribbons open out from the pinched centre and return behind the knot."""
    p, d = fig.outer_point(centre, 0.0, 0.028)
    if seat is not None:
        p[1] = fig.axis[1] - seat - .0205
    up = np.array([0.0, 0.0, 1.0])
    side = np.cross(up, d)
    for s in (-1, 1):
        # The sash is doubled to 48 mm. Gather that width into the knot,
        # then turn the 70 mm loop back on itself over a rounded end.
        rows = []
        for a in np.linspace(0, TAU, 57):
            u = .5 - .5*math.cos(a)
            rows.append([p + side*s*(.005 + .070*u - .003*t*t - .004*t*u)
                         + up*((.003+.004*s)*u + .005*math.sin(a) + t*(.009 + .014*u))
                         + d*(.015*math.sin(a) + .0044*math.cos(6*t+u*s)*(1-.78*u))
                         for t in np.linspace(-1, 1, 17)])
        mesh.add("bow", "cloth", colour, *loft(rows, closed=False))
        for edge in (0, -1):
            mesh.add("bow_selvedge", "cloth", "#cf5c74", *tube(np.asarray(rows)[:, edge], .0008, 6, cap=False))
        def hang(drop):
            tail = []
            for u in np.linspace(0, 1, 34):
                z = centre - drop*u
                q = p + side*s*(.006 + .042*u + .004*math.sin(math.pi*u)) - d*.01
                q[2] = z
                row = np.array([q + side*t*(.011+.016*min(1., 1.4*u)) + d*.0036*math.sin(4*t+3*u)
                                + up*.022*u**5*t*s for t in np.linspace(-1, 1, 13)])
                # A broad bias-cut end spans several skirt folds. Bridge them
                # without letting a pleat break through either edge of the tail.
                panel = fig.dressed
                strip = panel[(np.abs(panel[:, 0]-q[0]) < .017+.017*min(1., 1.4*u)) &
                              (np.abs(panel[:, 2]-z) < .009+.022*u**5)]
                if len(strip):
                    row[:, 1] -= max(0., row[:, 1].max()-strip[:, 1].min()+.004)
                tail.append(row)
            tail = np.array(tail)
            for seq in (tail, tail[::-1]):
                for prev, row in zip(seq, seq[1:]):
                    row[:, 1] -= max(0., (row[:, 1]-prev[:, 1]).max()-.004)
            # A ribbon bridges close peaks. Fair its centre line only outward
            # (-y), retaining both the transverse curl and the clearance above.
            for _ in range(12):
                y = tail[:, :, 1]
                y[1:-1] -= np.maximum(0., (y[1:-1]-.5*(y[:-2]+y[2:])).mean(1))[:, None]
            return tail
        # The cut length is fixed: over a fuller skirt the end hangs higher.
        cut = drop = .143 + .008*s
        for _ in range(4):
            tail = hang(drop)
            drop *= cut/np.linalg.norm(np.diff(tail[:, 6], axis=0), axis=1).sum()
        tail = hang(drop)
        mesh.add("bow", "cloth", colour, *loft(tail, closed=False))
        for edge in (tail[:, 0], tail[:, -1], tail[-1]):
            mesh.add("bow_selvedge", "cloth", "#cf5c74", *tube(edge, .0008, 6))
    # A gathered ribbon turns around the pinched loops at the centre.
    t = angles(24)
    knot = [p + side*x*.013 + d*.003 + np.outer((.0135+.001*x*x)*np.cos(t), d) +
            np.outer((.0135+.002*x*x)*np.sin(t), up) for x in np.linspace(-1, 1, 9)]
    mesh.add("bow", "cloth", colour, *loft(knot, cap_start=True, cap_end=True))


def bracer(mesh, fig, *, colour, side=1):
    """A dark metal bracer from the wrist to below the elbow (side +1 the wearer's left), with a raised line inside each rim."""
    c = fig.d.body
    arm = c[(c[:, 0] - fig.axis[0])*side > 0.18]
    if not len(arm):
        return
    # The metal finish is a tapered cuff, with its rims perpendicular to the forearm.
    centres = []
    for z in fig.floor + fig.stature*np.array([.507, .607]):
        s = arm[np.abs(arm[:, 2] - z) < .016]
        centres.append(np.r_[(s[:, :2].min(0)+s[:, :2].max(0))/2, z])
    axis = centres[1]-centres[0]
    axis /= np.linalg.norm(axis)
    x = np.cross([0, 1, 0], axis)
    x /= np.linalg.norm(x)
    y = np.cross(axis, x)
    t = angles(32)
    radial = np.outer(np.sin(t), x)-np.outer(np.cos(t), y)
    rings_ = [centre + radial*(.0262+.0088*u) for u, centre in zip(np.linspace(0, 1, 13), np.linspace(*centres, 13))]
    if len(rings_) >= 2:
        v, f = loft(rings_, closed=True)
        mesh.add("bracer", "iron", colour, v, f)
        for rim in (rings_[0], rings_[-1]):
            mesh.add("bracer_binding", "leather", "#462613", *tube(np.vstack([rim, rim[0]]), .004, 6))
        for k in (1, 2, -3, -2):
            row = rings_[k] + radial*.0006
            mesh.add("bracer_lines", "iron", colour, *tube(np.vstack([row, row[0]]), .0013, 6))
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
        s = k / (len(rows)-1)
        w = w / max(np.linalg.norm(w), 1e-9) * width / 2
        left = w * (.64 + .47*math.sin(math.pi*s) + .08*math.sin(4*math.pi*s))
        right = w * (.55 + .56*math.sin(math.pi*s) - .10*math.sin(5*math.pi*s))
        verts += [inner - left, inner + right, outer + right, outer - left]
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
    station = 4*round(.65*(n-1))
    return max(verts[station+2:station+4], key=lambda p: p[0])


def _slung_front(mesh, fig, sh, zs, lean, side, *, cloth, fur, braid):
    """The front of a slung pelisse lying over one side of the chest: from its fur edge (x = `lean` at each height `zs`)
    to the arm, with doubled frogging and a fur hem. Returns its depth (y) under the fur edge at each height."""
    pts = np.vstack((fig.d.body, fig.d.cloth))
    px, py, pz = pts[(pts[:, 1] < fig.axis[1]) & (pts[:, 2] > zs[-1]-.04) & (pts[:, 2] < zs[0]+.03)
                     & (side*(pts[:, 0]-fig.axis[0]) > -.02)].T
    far = sh[0] + side*.027*np.clip(np.linspace(0., 1., len(zs))/.4, .1, 1.)  # the armhole's line, wider below it

    def lay(x, z, lift):
        """The slope-limited envelope of what is worn beneath, `lift` in front of it."""
        x, z = np.atleast_1d(x), np.atleast_1d(z)
        y = (py + .38*abs(px-x[:, None]) + .30*abs(pz-z[:, None])).min(axis=1)
        return np.column_stack([x, y-lift, np.broadcast_to(z, x.shape)])

    u = np.linspace(0., 1., 29)
    g = np.array([lay(x+(end-x)*u, np.full(len(u), z), .010+.003*np.sin(2.5*math.pi*u+z*9))
                  for x, end, z in zip(lean, far, zs)])
    mesh.add("slung_pelisse_front", "cloth", cloth, *_facing_out(*loft(g, closed=False), fig.axis))

    def on(row, x):  # the same folded surface, a cord's height in front of it
        return np.array([np.interp(side*x, side*g[row, :, 0], g[row, :, 1])-.0022])

    rows, ball = np.linspace(2, len(zs)-4, 11), sphere(.0034, rings=6, sides=10)
    pitch = (zs[0]-zs[-1])*(rows[1]-rows[0])/(len(zs)-1)
    for r in rows:
        r0 = min(int(r), len(zs)-2)
        z = float(np.interp(r, np.arange(len(zs)), zs))
        x0 = float(np.interp(r, np.arange(len(zs)), lean)) + side*.031
        x1 = float(np.interp(r, np.arange(len(zs)), far)) - side*(.014+.010*(r/len(zs)))
        # One cord: out along the row, round a loop at each end and back beside itself.
        t = np.linspace(0., 1., 13)
        turn = np.linspace(0., 1., 13)[1:-1]
        loop = .82*pitch
        reach, swing = loop*np.sin(math.pi*turn), .32*loop*np.sin(TAU*turn)
        c, k = math.cos(.5), math.sin(.5)
        xz = np.vstack([np.column_stack([x0+(x1-x0)*t, np.full(13, z+.0019)]),
                        np.column_stack([x1+side*(c*reach+k*swing), z+k*reach-c*swing]),
                        np.column_stack([x1+(x0-x1)*t, np.full(13, z-.0019)]),
                        np.column_stack([x0-side*(c*reach+k*swing), z+k*reach-c*swing])])
        q = np.arange(len(zs), dtype=float)
        level = np.clip(np.interp(-xz[:, 1], -zs, q), 0, len(zs)-1.001)
        low = level.astype(int)
        y = [(1-w)*on(j, x)[0]+w*on(j+1, x)[0] for x, j, w in zip(xz[:, 0], low, level-low)]
        line = np.column_stack([xz[:, 0], y, xz[:, 1]])
        mesh.add("slung_pelisse_braid", "bullion", braid, *tube(np.vstack([line, line[:1]]), .0018, 6, cap=False))
        for x in (x0, .5*(x0+x1), x1):
            mesh.add("pelisse_front_studs", "bullion", braid, ball[0]+[x, on(r0, x)[0]-.0022, z], ball[1])
    hem = g[-1] + [0., -.004, .004]
    mesh.add("slung_pelisse_fur", "fur", fur, *_oval(hem, np.array([0., 0., 1.]), .017, .008), pile=.014)
    return np.array([np.interp(side*x, side*row[:, 0], row[:, 1]) for x, row in zip(lean, g)])


def _collar_cord(fig, side, out, *, turns=(-2.5, .5), lift=.0025):
    """A cord's centreline resting on the coat round the outside of its collar, `out` beyond the seam, by its angle
    round the neck (0 the front, negative the shoulder away from `side`): seen from inside the neck, coat and collar
    are one surface with no step between them, which a level section over the sloping shoulder has."""
    worn = fig.d.cloth[fig.d.faces]
    seam = fig.d.cloth[fig.d.piece("collar")]
    eye = np.array([fig.axis[0], (seam[:, 1].min()+seam[:, 1].max())/2, seam[:, 2].min()-.02])
    worn = worn[np.linalg.norm(worn.mean(1)-eye, axis=1) < .16] - eye
    e1, e2 = worn[:, 1]-worn[:, 0], worn[:, 2]-worn[:, 0]
    normal = np.cross(e1, e2)
    normal /= np.linalg.norm(normal, axis=1, keepdims=True)

    def hit(ray):  # how far out a cord `lift` clear of the outermost cloth lies
        p = np.cross(ray, e2)
        det = np.einsum("ij,ij->i", e1, p)
        det = np.where(np.abs(det) < 1e-14, np.nan, det)
        u = -np.einsum("ij,ij->i", worn[:, 0], p)/det
        q = np.cross(-worn[:, 0], e1)
        v, t = q @ ray/det, np.einsum("ij,ij->i", e2, q)/det
        t = t + lift/np.maximum(.35, np.abs(normal @ ray))
        return np.max(t, where=(u >= 0) & (v >= 0) & (u+v <= 1), initial=0.)

    # The seam is the collar's lowest edge at each angle: a smooth curve through its vertices, carried over the open front.
    foot = seam - eye
    at = np.arctan2(side*foot[:, 0], -foot[:, 1])
    steps = np.linspace(*turns, 61)
    near = [foot[np.abs((at-a+math.pi) % TAU - math.pi) < .16] for a in steps]
    low = np.array([n[np.argmin(n[:, 2])] if len(n) else [np.nan]*3 for n in near])
    known = ~np.isnan(low[:, 0])
    far = np.linalg.norm(low, axis=1)
    angle = np.arctan2(low[:, 2], np.hypot(low[:, 0], low[:, 1])) - (.006+out)/far
    rise = np.polynomial.Polynomial.fit(steps[known], angle[known], 4)(steps)
    rays = np.c_[direction(side*steps)[:, :2]*np.cos(rise)[:, None], np.sin(rise)]
    reach = np.array([hit(d) for d in rays])
    for _ in range(60):  # drawn taut: it bridges the open front and every hollow
        reach[1:-1] = np.maximum(reach[1:-1], (reach[:-2]+reach[2:])/2)
    return eye + rays*reach[:, None]


def slung_pelisse(mesh, fig, *, cloth, fur, braid, younger, side=1):
    """A hussar's pelisse worn slung over one shoulder (side +1 the wearer's left): its body hanging over that shoulder
    and down the back to the hip. Its exposed front faces backwards. The younger one's other front also lies over the
    chest on that side, frogged like the coat beneath and edged with fur down to a fur hem at the waist."""
    sh = fig.shoulder(side)
    z_top, z_bot = sh[2] - .006, fig.waist_z - .08
    # The arm passes in front. A radial section jumps from arm to waist at
    # the armpit, dragging the coat sideways by nearly 100 mm in one row.
    # Bound the back depth with a slope-limited envelope of both surfaces.
    pts = np.vstack((fig.d.body, fig.d.cloth))
    px, py, pz = pts[(pts[:, 1] > fig.axis[1]) & (pts[:, 2] > z_bot-.04) &
                     (pts[:, 2] < z_top+.02)].T
    rows = []
    u = np.linspace(0., 1., 33)
    for t in np.linspace(0., 1., 33):
        z = z_top + t*(z_bot-z_top)
        near = fig.axis[0] + side*(.032-.046*t)
        far = sh[0] + side*(.024+.021*t)
        x = near + (far-near)*u
        y = (py - .38*abs(px-x[:, None]) - .26*abs(pz-z)).max(axis=1)
        # Leave room for the turned hem and collar rolls at either end.
        y += .017 + .011*t**6 + .005*(1-t)**6 + (.003+.005*t)*np.sin(5*math.pi*u + 1.2*t)
        rows.append(np.column_stack([x, y, np.full_like(x, z)]))
    g = np.asarray(rows)
    mesh.add("slung_pelisse", "cloth", cloth, *_facing_out(*loft(g, closed=False), fig.axis))

    # The front facing rolls over the shoulder into the back collar.
    # photo: a broad flat strip of fur (about 6 cm) lying down the front from the collar to past the hem (a round
    # 34 mm roll read as a sausage)
    face = []
    z_hem = fig.waist_z + .012
    zs = np.linspace(z_top, z_hem if younger else z_bot-.03, 27)
    theta = side*np.linspace(.66, .32, len(zs))
    # Keep the hanging end clear of the belt without wrapping around its lower edge.
    front = np.array([fig.outer_point(z, th, .02)[0] for z, th in zip(zs, theta)])
    dz = zs[:, None]-zs
    depth = np.min(front[:, 1] + np.maximum(.34*dz, -.06*dz), axis=1)
    # It leaves the collar close beside the neck and drifts outward to the hem.
    lean = [fig.axis[0]+(sh[0]-fig.axis[0])*(.37+.11*t) for t in np.linspace(0., 1., len(zs))]
    if younger:  # a slimmer edge, falling from the collar to hang near the centre front
        lean = [fig.axis[0]+(sh[0]-fig.axis[0])*(.16+.21*(1-t)**2.4) for t in np.linspace(0., 1., len(zs))]
        depth = np.minimum(depth, _slung_front(mesh, fig, sh, zs, lean, side, cloth=cloth, fur=fur, braid=braid) - .004)
    a = angles(12)
    for i, (z, th) in enumerate(zip(zs, theta)):
        t = i/(len(zs)-1)
        d = direction(th)
        p = [lean[i], depth[i], z]
        across = np.cross([0., 0., 1.], d)
        face.append(p + ((.0155 if younger else .0195)+.004*math.sin(t*math.pi)-.003*t**8)*np.sin(a)[:, None]*across
                    + .0075*np.cos(a)[:, None]*d)
    trim = "slung_pelisse_fur"
    mesh.add(trim, "fur", fur, *loft(face[::-1], cap_start=True, cap_end=True), pile=.012 if younger else .017,
             grizzle=0. if younger else .8)
    # The collar: over the shoulder beside the neck, riding on whatever is worn there, then along the back's top edge.
    start, end = face[0].mean(0), g[0, 0]
    t = np.linspace(0., 1., 25)
    roll = start + np.outer(t, end-start) + np.outer(np.sin(math.pi*t), [side*.022, 0., 0.])
    worn = pts[(side*(pts[:, 0]-fig.axis[0]) > .03) & (pts[:, 2] < sh[2]+.016)]
    for i, p in enumerate(roll[1:-1], 1):
        near = worn[np.linalg.norm(worn[:, :2]-p[:2], axis=1) < .017]
        if len(near):
            roll[i, 2] = max(p[2], near[:, 2].max()+.011)
    for _ in range(4):
        roll[1:-1] = (roll[2:]+2*roll[1:-1]+roll[:-2])/4
    mesh.add(trim, "fur", fur, *tube(np.vstack([roll[:-1], g[0]]), .013, 10))
    # Its three gold or silver cords lie round the foot of the collar, from behind the far shoulder to the fur.
    for k in range(3):
        mesh.add("pelisse_collar_cords", "bullion", braid, *tube(_collar_cord(fig, side, .0043*k), .0018, 6))
    # The two chart pelisses have different hems and counts of frogging.
    if younger:
        mesh.add(trim, "fur", fur, *tube(g[-1], .011))
    else:
        mesh.add("slung_pelisse_braid", "bullion", braid, *tube(g[-1], .0025))
    mesh.add("slung_pelisse_braid", "bullion", braid, *tube(g[-4] + [0., .002, 0.], .0025))
    mesh.add(trim, "fur", fur, *tube(g[:, 0], .008))

    # An empty flattened sleeve, caught under the collar and hanging free
    # beside the back. Keep its inside edge on the coat as the folds fan out.
    sleeve = []
    a = angles(16)
    for i, edge in enumerate(g[:-2, -1]):
        t = i / (len(g)-3)
        cap = math.sqrt(1-max(0., 1-i/5)**2)
        width = .006 + (.022-.009*t)*cap
        section = edge + [side*(width-.013), 0., 0.] + np.stack([
            width*np.cos(a), (.006+(.009-.006*t)*cap)*np.sin(a), -.006*side*np.cos(a)], 1)
        # The tilted ring spans the two neighbouring rows. Support it on the
        # raised folds, including the extra depth of its own fur cuff.
        behind = max(np.max(np.interp(side*section[:, 0], side*row[:, 0], row[:, 1])-section[:, 1])
                     for row in g[max(0, i-1):i+2])
        section[:, 1] += behind + .002 + .009*t**8
        sleeve.append(section)
    mesh.add("pelisse_sleeve", "cloth", cloth, *loft(sleeve[::-1], cap_start=True, cap_end=True))
    for i in (-1, -4, -5):
        loop = np.vstack([sleeve[i], sleeve[i][0]])
        if i == -1:
            mesh.add(trim, "fur", fur, *tube(loop, .007))
        else:
            mesh.add("slung_pelisse_braid", "bullion", braid, *tube(loop, .0018, 6))
    # Interpolate the loops on the same folded surface as the straight run.
    for i in range(4 if younger else 2, 29, 2):
        row = g[i, 2:20] + [0., .002, 0.]
        angle = np.linspace(0., TAU, 17)[1:]
        x = row[-1, 0] + side*.006*(1-np.cos(angle))
        y = np.interp(side*x, side*g[i, :, 0], g[i, :, 1]) + .002
        loop = np.column_stack([x, y, row[-1, 2]+.006*np.sin(angle)])
        mesh.add("slung_pelisse_braid", "bullion", braid, *tube(np.vstack([row, loop]), .002, 6))
        v, f = sphere(.0036, rings=5, sides=8)
        for button in row[[2, 9, 16]]:
            mesh.add("pelisse_studs", "bullion", braid, v+button+[0., .002, 0.], f)


FUR_COLOURS = {"brown fur": "#64503c", "black fur": "#171513", "dark brown fur": "#2a1d15", "grey fur": "#8d8579"}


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


def _draw_in(points, poly):
    """The nearest point on a closed outline to each point, and how far away it is."""
    along = np.roll(poly, -1, axis=0) - poly
    t = ((points[:, None]-poly)*along).sum(2) / np.maximum((along**2).sum(1), 1e-18)
    near = poly + np.clip(t, 0., 1.)[..., None]*along
    gap = np.linalg.norm(near - points[:, None], axis=2)
    best = gap.argmin(1)
    return near[np.arange(len(points)), best], gap.min(1)


def _strip_faces(flat, host, poly, mirror=None):
    """The part of a host panel under an applied strip: (host vertices, faces among them, their places on the board).
    Whole triangles would leave the strip's edge a sawtooth as deep as the mesh is coarse, so each corner that lies
    beyond the outline is drawn in to it. A strip marked on the drawn half of a fold covers the other half too:
    `mirror` is the sum of the panel's extreme x, which reflects one half onto the other."""
    halves = [poly] if mirror is None else [poly, np.c_[mirror - poly[:, 0], poly[:, 1]]]
    under = lambda pts: np.any([_inside(pts, half) for half in halves], axis=0)
    corner = np.zeros(len(flat), dtype=bool)
    ids = np.unique(host)
    corner[ids] = under(flat[ids])
    keep = host[corner[host].any(1) | under(flat[host].mean(axis=1))]
    used, local = np.unique(keep, return_inverse=True)
    local, at = local.reshape(-1, 3), flat[used].copy()
    beyond = ~corner[used]
    if beyond.any():
        drawn = [_draw_in(at[beyond], half) for half in halves]
        nearest = np.argmin([gap for _, gap in drawn], axis=0)
        at[beyond] = np.array([to for to, _ in drawn])[nearest, np.arange(int(beyond.sum()))]
        # and the nearest of them stands on each corner of the outline, which an edge would otherwise cut across
        ends = np.flatnonzero(beyond)
        for half in halves:
            back, on = np.roll(half, 1, axis=0) - half, np.roll(half, -1, axis=0) - half
            turn = (back*on).sum(1) / np.maximum(np.linalg.norm(back, axis=1)*np.linalg.norm(on, axis=1), 1e-18)
            for tip in half[turn > -.8]:
                gap = np.linalg.norm(at[ends] - tip, axis=1)
                if gap.min() < .008:
                    at[ends[gap.argmin()]] = tip
    a, b, c = (at[local[:, k]] for k in range(3))
    area = (b-a)[:, 0]*(c-a)[:, 1] - (b-a)[:, 1]*(c-a)[:, 0]
    return used, local[np.abs(area) > 1e-9], at


def applied_fur(mesh, drape, lift=0.0025, *, covered=(), pattern=None):
    """Every applied fur strip (a fur collar, front edges, cuffs, a hem band) as fur over exactly the host cloth it
    covers: the host's settled triangles inside the strip's outline, lifted along their normals."""
    faces = drape.faces
    normals = np.zeros_like(drape.cloth)
    tri = drape.cloth[faces]
    n = np.cross(tri[:, 1] - tri[:, 0], tri[:, 2] - tri[:, 0])
    for k in range(3):
        np.add.at(normals, faces[:, k], n)
    normals /= np.maximum(np.linalg.norm(normals, axis=1, keepdims=True), 1e-12)
    folded = {p["id"] for p in pattern["pieces"] if p.get("cut", {}).get("on_fold")} if pattern else set()
    count = 0
    for index, patch in enumerate(drape.patches):
        cloth = patch.get("cloth", "")
        if index in covered or "fur" not in cloth or patch["instance"] not in drape.panels:
            continue
        lo, hi = drape.panels[patch["instance"]]
        poly = np.asarray(patch["outline"], dtype=np.float64).reshape(-1, 2)
        host = faces[(faces[:, 0] >= lo) & (faces[:, 0] < hi)]
        # The collar and back hem bands are cut to their full lengths.
        # Their placement is marked on just the drawn half of a centre-
        # back fold. Reflect in the flat cut before lifting either side.
        whole = patch["instance"] in folded and (patch.get("piece") or "").split("::")[-1] in ("fur_collar", "fur_hem")
        mirror = drape.flat[lo:hi, 0].min() + drape.flat[lo:hi, 0].max()
        used, local, at = _strip_faces(drape.flat, host, poly, mirror if whole else None)
        if not len(local):
            continue
        base, up = drape.cloth[used].copy(), normals[used].copy()
        moved = np.linalg.norm(at - drape.flat[used], axis=1) > 1e-7
        if moved.any():
            base[moved], up[moved] = _map_flat(drape, host, at[moved])
        # Fur has body: thickest along the middle of the strip, thin at its cut edges.
        rim = _resample(poly, .004)
        if patch["instance"] in folded:
            at = np.where(_inside(at, poly)[:, None], at, np.c_[mirror - at[:, 0], at[:, 1]])
        deep = np.min(np.linalg.norm(at[:, None] - rim[None], axis=2), axis=1)
        deep[moved | ~_inside(at, poly)] = 0.
        verts = base + up * (lift + .009 * np.sqrt(np.clip(deep / .016, 0., 1.)))[:, None]
        mesh.add(f"fur_{cloth.replace(' ', '_')}", "fur", FUR_COLOURS.get(cloth, "#5b4330"), verts, local,
                 grizzle=.8 if cloth == "brown fur" else 0.)
        count += len(local)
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


def _nearest_cloth(points, cloth):
    """How far each point is from the nearest triangle of `cloth` (T, 3, 3), and which way that triangle faces."""
    a, u, v = cloth[:, 0], cloth[:, 1]-cloth[:, 0], cloth[:, 2]-cloth[:, 0]
    n = np.cross(u, v)
    area = np.maximum((n*n).sum(1), 1e-24)
    far, facing = [], []
    for p in points:
        w = p-a
        s, t = (np.cross(w, v)*n).sum(1)/area, (np.cross(u, w)*n).sum(1)/area
        inside = (s >= 0) & (t >= 0) & (s+t <= 1)
        flat = np.where(inside, np.abs((w*n).sum(1))/np.sqrt(area), np.inf)
        side = np.roll(cloth, -1, axis=1)-cloth
        along = np.clip(((p-cloth)*side).sum(2)/np.maximum((side*side).sum(2), 1e-24), 0., 1.)
        gap = np.minimum(flat, np.linalg.norm(cloth+along[..., None]*side-p, axis=2).min(1))
        k = int(np.argmin(gap))
        far.append(gap[k])
        facing.append(n[k]/np.sqrt(area[k]))
    return np.array(far), np.array(facing)


def _off_cloth(line, cloth, clear):
    """Move the points of `line` straight off the nearest triangle, by 3 mm at most, until each stands `clear` off
    `cloth`: in the hollow of a sharp fold the blended normal leans, and a cord laid by it runs into the other wall."""
    line = line.copy()
    for _ in range(24):
        far, facing = _nearest_cloth(line, cloth)
        close = far < clear
        if not close.any():
            break
        line[close] += facing[close]*.000125
    return line


def _open_runs(line, up, cloth, clear):
    """The stretches of `line` that no other cloth covers: where the back tucks up over a collar's foot it lies on the
    lace, and a thread drawn there would come out through it."""
    a, u, v = cloth[:, 0], cloth[:, 1]-cloth[:, 0], cloth[:, 2]-cloth[:, 0]
    hidden = _nearest_cloth(line, cloth)[0] < clear
    for i, (p, d) in enumerate(zip(line, up)):
        h = np.cross(d, v)
        det = (u*h).sum(1)
        det = np.where(np.abs(det) > 1e-18, det, np.nan)
        w = p-a
        x, q = (w*h).sum(1)/det, np.cross(w, u)
        y, away = (q @ d)/det, (v*q).sum(1)/det
        hidden[i] |= ((x >= 0) & (y >= 0) & (x+y <= 1) & (np.abs(away) < .006)).any()
    open_ = np.flatnonzero(~hidden)
    return [run for run in np.split(open_, np.flatnonzero(np.diff(open_) > 1)+1) if len(run) > 1]


def _resample(poly, step, *, closed=True):
    pts = []
    for i in range(len(poly) if closed else len(poly)-1):
        p, q = poly[i], poly[(i + 1) % len(poly)]
        n = max(1, int(np.ceil(np.linalg.norm(q - p) / step)))
        for t in range(n):
            pts.append(p + (q - p) * t / n)
    if not closed:
        pts.append(poly[-1])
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
        if patch.get("piece") == "sash" and "dress_sash" in mesh.parts:
            covered.append(n_patch)
            continue
        piece = (patch.get("piece") or "").split("::")[-1]
        if ((piece.startswith("epaulette_") and "epaulette_field" in mesh.parts)
                or (piece == "shoulder_board" and "board_underlay" in mesh.parts)):
            covered.append(n_patch)
            continue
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
    """Map cut mm to board metres after the solver's rest scaling and left reflection."""
    lo, hi = drape.panels[instance]
    flat = drape.flat[lo:hi]
    scale = np.array(piece.get("sim_scale") or [1., 1.], dtype=np.float64)
    if instance.endswith(".L"):
        scale[0] *= -1
    corners = np.array(list(piece["vertices"].values()), dtype=np.float64) / 1000.0 * scale
    offset = flat.min(0) - corners.min(0)
    for _ in range(3):
        moved = corners + offset
        near = flat[np.argmin(np.linalg.norm(moved[:, None, :] - flat[None, :, :], axis=2), axis=1)]
        offset = offset + np.median(near - moved, axis=0)
    return lambda pts: np.asarray(pts, dtype=np.float64) / 1000.0 * scale + offset


def dress_fastening(mesh, drape, pattern):
    """A single row on the left, with the opposite edge held by thread loops."""
    back = next(p for p in pattern["pieces"] if p["id"] == "back")
    marks = [np.asarray(m["pts"]) for m in back["internal"] if m.get("closed") and m["kind"] == "draw"]

    def locate(name, points):
        lo, hi = drape.panels[name]
        host = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
        return _map_flat(drape, host, _piece_to_board(drape, back, name)(points))

    centres = [(p.min(0)+p.max(0))/2 for p in marks]
    cb = back["vertices"]["cbn"][0]
    buttons, normals = locate("back.L", centres)
    roots, outward = locate("back.R", [[cb, y+h] for _, y in centres for h in (2., -2.)])
    for i, (point, normal, mark) in enumerate(zip(buttons, normals, marks)):
        r = np.ptp(mark[:, 0]) / 2000
        x = np.cross(normal, [0., 0., 1.])
        x /= np.linalg.norm(x)
        up = np.cross(x, normal)
        centre = point + normal*.0036
        _place(mesh, "back_buttons", "cloth", "#f2e2c4", sphere(r, 6, 16, squash=.41),
               centre, x, up, normal)
        _place(mesh, "button_shanks", "cloth", "#c69b72", cylinder(.0016, .003, 10),
               point, x, up, normal)
        a, b = (roots[2*i:2*i+2] + .0015*outward[2*i:2*i+2])
        arc = [point + normal*.0018 + .65*r*(math.sin(t)*x + math.cos(t)*up)
               for t in np.linspace(0, math.pi, 12)]
        mesh.add("back_loops", "cloth", "#ec8fb9", *tube([a, *arc, b], .00095, 6))
        mesh.add("button_stitches", "cloth", "#b1697e", *tube(
            [centre + normal*(.41*r) + up*h for h in (-.0016, .0016)], .00052, 6))


def slashes(mesh, drape, pattern, underlay):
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
            # Folded decorative cords already travel with the solver replay.
            lo, hi = drape.panels[instance]
            host = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
            for lens in lenses:
                # The drawn mark runs tip to tip and back. Join corresponding
                # points, with the relief dying away at both lips and tips.
                if len(lens)%2 == 0 or not np.allclose(lens[0], lens[-1]):
                    raise ValueError(f"expected a closed, paired slash on {instance}")
                n = len(lens)//2 + 1
                left, right = to_board(lens[:n]), to_board(lens[::-1][:n])
                w = np.linspace(0., 1., 9)
                flat = left[:, None] + w[None, :, None]*(right-left)[:, None]
                xyz, normals = _map_flat(drape, host, flat.reshape(-1, 2))
                width = np.linalg.norm(right-left, axis=1)[:, None]
                roll = .29+.07*np.sin(3*TAU*w+np.linspace(0., 3., n)[:, None])
                lift = .0013 + width*roll*np.sin(math.pi*w)**.65
                v, f = loft((xyz+normals*lift.reshape(-1, 1)).reshape(n, len(w), 3), closed=False)
                a3, b3, c3 = v[f].transpose(1, 0, 2)
                area = np.einsum("ij,ij->i", np.cross(b3-a3, c3-a3), normals[f].mean(1))
                f[area < 0] = f[area < 0, ::-1]
                mesh.add("slashes_"+c.lstrip("#"), "cloth", c, v, f[np.abs(area) > 1e-12])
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
                    if line.get("closed") and not np.allclose(pts[0], pts[-1]):
                        pts = np.vstack([pts, pts[:1]])
                    board = _resample(to_board(pts), .004, closed=False)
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


def fur_cloak(mesh, fig, pid, colour, *, cape_drop, back_lo, front_lo, pile, grizzle=0., lift=0.008, opening=(1.4, .42),
              back=(.8, 1.2), flare=0.07, reach=0.045):
    """A whole pelt worn over the right shoulder: a cape from the neck over the shoulder and the top of the arm (as far
    as `reach` past the shoulder), hanging, never tucking in, down to `cape_drop` below the neck. `opening` is the angle
    from the centre front to its left and right edges. The right front runs on to a corner at `front_lo`; behind the
    arms a long panel, reaching round by `back` to the left and right, hangs to `back_lo`. A fur roll lies round the
    neck."""
    body_cloth = np.concatenate([fig.d.body, fig.d.cloth])
    shoulder_x = max(abs(fig.shoulder(s)[0] - fig.axis[0]) for s in (-1, 1))
    near = body_cloth[np.hypot(body_cloth[:, 0] - fig.axis[0], body_cloth[:, 1] - fig.axis[1]) < shoulder_x + reach]
    n = 96
    ts = np.linspace(opening[0], TAU - opening[1], 49)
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
    mesh.add(pid, "fur", colour, *_facing_out(*loft(rows, closed=False), fig.axis), pile=pile, grizzle=grizzle)
    cape_last = widest + lift + 0.022
    # the back panel, from under the cape down behind the arms
    tb = np.linspace(math.pi - back[0], math.pi + back[1], 33)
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
    # the right front: its edge swings in towards the centre as it falls, and its hem climbs back towards the arm
    zs = np.linspace(fig.neck_z - 0.5 * cape_drop, front_lo, 14)
    rows, widest = [], None
    for i, z in enumerate(zs):
        s = i / (len(zs) - 1)
        u = np.linspace(0., 1., 17)
        tf = -(opening[1] + (.10 - opening[1]) * s ** 1.3) * (1 - u) - 1.35 * u
        r = np.interp(tf + TAU, np.arange(n) * TAU / n, fig.outer(z, n=n))
        widest = r if widest is None else np.maximum(widest, r)
        cape_front = np.interp(tf + TAU, ts, cape_last, right=0.)
        r_row = np.maximum(widest + lift + 0.01 + 0.012 * s, np.minimum(cape_front - 0.006, widest + .05))
        hem = z + (.045 * u ** 1.5 + .007 * np.sin(9.0 * tf)) * s ** 3
        d = direction(tf)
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


def _ear_clip(outline):
    """Triangles (index triples, counter-clockwise) of a simple polygon given counter-clockwise, by ear clipping."""
    pts = np.asarray(outline, dtype=np.float64)
    left, tris = list(range(len(pts))), []

    def cross(o, a, b):
        return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])
    while len(left) > 3:
        for k in range(len(left)):
            i, j, l = left[k - 1], left[k], left[(k + 1) % len(left)]
            a, b, c = pts[i], pts[j], pts[l]
            if cross(a, b, c) <= 1e-12:
                continue  # a reflex or straight corner is no ear
            if any(cross(a, b, pts[q]) >= 0 and cross(b, c, pts[q]) >= 0 and cross(c, a, pts[q]) >= 0
                   for q in left if q not in (i, j, l)):
                continue
            tris.append((i, j, l))
            left.pop(k)
            break
        else:
            raise ValueError("not a simple polygon")
    tris.append(tuple(left))
    return tris


def _plate(outline, origin, u, v, w, thickness):
    """A flat solid of any simple 2D outline (in the u, v plane) extruded `thickness` along w: _slab for outlines
    that are not star-shaped about their first point (crescent blades, hooks)."""
    outline = np.asarray(outline, dtype=np.float64)
    x, y = outline[:, 0], outline[:, 1]
    if float(np.dot(x, np.roll(y, -1)) - np.dot(np.roll(x, -1), y)) < 0:
        outline = outline[::-1]
    m = len(outline)
    flat = origin + np.outer(outline[:, 0], u) + np.outer(outline[:, 1], v)
    verts = np.concatenate([flat - w * thickness / 2, flat + w * thickness / 2])
    faces = []
    for a, b, c in _ear_clip(outline):
        faces += [(a, c, b), (m + a, m + b, m + c)]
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
    """A round shield held on the forearm on `side`: level planks with a few cracks along the grain, a flat riveted iron rim
    and a domed boss on its flange, facing out and forward; moved out until it clears the body and the cloth."""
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
    rng = np.random.default_rng(11)
    for k in range(1, planks):
        y = -radius + 2 * radius * k / planks
        h = math.sqrt(max(radius ** 2 - y ** 2, 0.0)) * 0.94
        mesh.add("shield_seams", "leather", "#5b4029", *tube([centre + normal * 0.0062 + across * x + up * y
                                                              for x in np.linspace(-h, h, 8)], 0.0010, 5))
    for y in (np.arange(3 * planks) + .5) / (3 * planks) * 2 * radius - radius:  # short cracks, wandering along the grain
        h = math.sqrt(radius ** 2 - y ** 2) * 0.86
        x0 = rng.uniform(-h, h * .4)
        x = np.linspace(x0, min(h, x0 + rng.uniform(.25, .7) * radius), 9)
        y = y + np.cumsum(rng.normal(0., .0011, 9))
        mesh.add("shield_cracks", "leather", "#4b3420", *tube(centre + normal * 0.0060 + np.outer(x, across) + np.outer(y, up),
                                                              .0007 * np.sin(np.linspace(.3, math.pi - .3, 9)), 5))
    a = angles(64)[:, None]
    spoke = np.cos(a) * across + np.sin(a) * up
    mesh.add("shield_rim", "iron", rim, *loft([centre + spoke * r + normal * z for r, z in (
        (radius - .0165, .0058), (radius - .0150, .0084), (radius - .0010, .0084), (radius + .0010, .0062),
        (radius + .0010, -.0066), (radius - .0060, -.0070))]))
    for a in angles(14):  # riveted all round, through the rim
        mesh.add("shield_rivets", "iron", boss, *_placed_sphere(centre + normal*.0086 + (radius-.008)*(math.cos(a)*across
                                                                + math.sin(a)*up), .0032))
    mesh.add("shield_boss", "iron", boss, *loft([centre + spoke * r * radius + normal * z for r, z in (
        (.34, .0058), (.335, .0086), (.235, .0092), (.225, .0120), (.205, .0190), (.165, .0258), (.105, .0302), (.04, .0320))],
        cap_end=True))
    for a in angles(6) + .3:
        mesh.add("shield_rivets", "iron", boss, *_placed_sphere(centre + normal*.0090 + .285*radius*(math.cos(a)*across
                                                                + math.sin(a)*up), .0028))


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
    sx, sy = piece.get("sim_scale") or [1., 1.]
    dy = flat[:, 1].min() - own[:, 1].min() / 1000.0 * sy

    def mapper(sign):
        return lambda pts: np.c_[middle + sign * (np.asarray(pts, dtype=np.float64)[:, 0] - fold_x) / 1000.0 * sx,
                                 np.asarray(pts, dtype=np.float64)[:, 1] / 1000.0 * sy + dy]
    return [mapper(1.0), mapper(-1.0)]


def _lace_ground(piece, marks):
    """The outline (mm, the piece's own frame) of the woven lace under a lattice: a cuff's band between its two straight
    edges; a collar's whole stand inside a narrow border of the collar cloth, running on to the fold when it has one."""
    if piece["id"].split("::")[-1] != "collar":
        rows = np.vstack([np.asarray(d["pts"], dtype=np.float64) for d in marks if len(d["pts"]) == 2])
        (x0, y0), (x1, y1) = rows.min(0), rows.max(0)
        return np.array([[x0, y0-1.5], [x1, y0-1.5], [x1, y1+1.5], [x0, y1+1.5]])
    corners = np.array(list(piece["vertices"].values()), dtype=np.float64)
    x, y = (corners - corners.mean(0)).T
    corners = corners[np.argsort(np.arctan2(y, x))]  # counter-clockwise
    rows = np.vstack([np.asarray(d["pts"], dtype=np.float64) for d in marks if len(d["pts"]) == 2])
    lines = []
    for a, b in zip(corners, np.roll(corners, -1, axis=0)):
        inward = np.array([a[1]-b[1], b[0]-a[0]]) / np.linalg.norm(b-a)
        fold = (piece.get("cut") or {}).get("on_fold") and max(a[0], b[0]) < corners[:, 0].min()+.5
        lines.append((inward, inward @ a + (0. if fold else 4.5)))
    whole = np.array([np.linalg.solve(np.array([m, n]), [p, q]) for (m, p), (n, q) in zip(lines, lines[1:]+lines[:1])])
    # Behind the lattice's end the lace stops at its upper edge and the collar cloth shows above it; in front of it the
    # lace is as high as the collar.
    x_end, y_top = rows.max(0) + [0., 1.5]
    k = int(np.argmin(whole @ [1., -1.]))  # the upper corner at the fold
    front = whole[k-1]
    t = (front[0] - x_end) / (front[0] - whole[k][0])
    return np.insert(np.delete(whole, k, axis=0), k,
                     [front + t*(whole[k]-front), [x_end, y_top], [whole[k][0], y_top]], axis=0)


def _lace_weave(marks):
    """The weave of the lace a lattice stands for: its first zigzag as pairs of threads, each triangle between two legs
    hatched along the first of them, inside doubled edges. Yields (points mm, thread width mm)."""
    zigzag = next(np.asarray(d["pts"], dtype=np.float64) for d in marks if len(d["pts"]) > 6 and not d.get("closed"))
    for a, b, c in zip(zigzag, zigzag[1:], zigzag[2:]):
        for t in (0., .1, .3, .5, .7):
            yield np.array([a + t*(c-a), b + t*(c-b)]), 1.3 if t < .2 else .9
    yield zigzag[-2:], 1.3
    edges = [np.asarray(d["pts"], dtype=np.float64) for d in marks if len(d["pts"]) == 2]
    middle = np.mean([e[:, 1].mean() for e in edges])
    for e in edges:
        yield e, 1.5
        yield e + [0., 2.2*np.sign(middle - e[0, 1])], 1.


def piece_outline(piece, n=24):
    """The piece's cut outline (mm, its own frame) with its curved edges followed (Bezier controls relative to the chord)."""
    t = np.linspace(0.0, 1.0, n, endpoint=False)[:, None]
    runs = []
    for e in piece["edges"]:
        a, b = (np.asarray(piece["vertices"][e[end]], dtype=np.float64) for end in ("from", "to"))
        left = np.array([a[1] - b[1], b[0] - a[0]])
        ctrl = [a, *(a + (b - a) * u + left * v for u, v in (e.get("curve") or {}).get("c", ())), b]
        k = len(ctrl) - 1
        runs.append(sum(math.comb(k, i) * (1 - t) ** (k - i) * t ** i * c for i, c in enumerate(ctrl)))
    return np.vstack(runs)


def embroidery(mesh, drape, pattern, colour, lift_draped=0.0014, lift_applied=0.0042, kind="embroidery", fill=True,
               min_width=1.8, ground=None, leaves=None):
    """Satin-stitched embroidery as worked in gold: each closed outline (a leaf) filled as a raised patch, each open line
    (a stem, a lace lattice) a cord at least 1.8 mm thick. On the draped pieces it lies on the cloth; on an applied
    piece (a cuff, a cuff flap) it lies over the applied layer, placed through the host's frame: the piece's own frame
    when `applied_on` gives no outline, or shifted onto the outline it gives (the same shape moved). `ground` is the
    colour of the woven lace a lattice stands on, and `leaves` that of the leaves, when they are not `colour`."""
    by_id = {p["id"]: p for p in pattern["pieces"]}
    pid = kind + "_" + colour.lstrip("#")  # (kind "soutache", fill False: braid and frogging as raised round cord)
    count = 0
    for piece in pattern["pieces"]:
        marks = [d for d in piece.get("decor") or [] if d.get("kind") == kind and len(d.get("pts") or []) >= 2]
        if not marks:
            continue
        lace = ground and any(len(d["pts"]) > 6 and not d.get("closed") for d in marks)
        targets = []
        if piece.get("sim") is not False:
            targets.append((piece, np.zeros(2), lift_draped))
        else:
            on = piece.get("applied_on")
            prefix = piece["id"].rsplit("::", 1)[0] + "::" if "::" in piece["id"] else ""
            own = piece_outline(piece)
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
                else:  # leaving it off would show the piece bare
                    raise ValueError(f"{piece['id']}: its place on {host['id']} is not its own shape moved")
        for host, shift, lift in targets:
            for instance in [k for k in drape.panels if k == host["id"] or k.startswith(host["id"] + ".")]:
                lo, hi = drape.panels[instance]
                tris = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
                for to_board in _board_maps(drape, host, instance):
                    drawn = marks
                    if lace:
                        base = _lace_ground(piece, marks)
                        overlay_polygon(mesh, drape, instance, to_board(base + shift),
                                        "embroidery_ground", "bullion", ground, lift*.72)
                        threads = list(_lace_weave(marks)) + [(np.vstack([base, base[:1]]), 1.2)]
                        others = drape.cloth[drape.faces[(drape.faces[:, 0] < lo) | (drape.faces[:, 0] >= hi)]]
                        own = drape.cloth[tris]
                        others = others[((others.max(1) > own.min((0, 1))-.01) & (others.min(1) < own.max((0, 1))+.01)).all(1)]
                        for pts, width in threads:
                            clear = width*.0005 + .0002
                            p3, n3 = _map_flat(drape, tris, _resample(to_board(pts + shift), .0015, closed=False))
                            line = p3 + n3*(lift + width*.0003)
                            laid = _off_cloth(line, own, clear)
                            runs = _open_runs(laid, n3, others, clear) if len(others) else [np.arange(len(laid))]
                            if len(runs) == 1 and len(runs[0]) == len(laid) and np.array_equal(laid, line):
                                p3, n3 = _map_flat(drape, tris, _resample(to_board(pts + shift), .003, closed=False))
                                laid, runs = p3 + n3*(lift + width*.0003), [slice(None)]
                            for run in runs:
                                mesh.add(pid, "bullion", colour, *tube(laid[run], width*.0005, 4))
                        count += len(threads)
                        drawn = [d for d in marks if d.get("closed") or 2 < len(d["pts"]) and d.get("width_mm") != 1.5]
                    for d in drawn:
                        pts = np.asarray(d["pts"], dtype=np.float64) + shift
                        closed = d.get("closed") or (len(pts) > 3 and np.allclose(pts[0], pts[-1]))
                        if closed and not fill:
                            if not np.allclose(pts[0], pts[-1]):
                                pts = np.vstack([pts, pts[:1]])
                            closed = False
                        if closed:
                            if np.allclose(pts[0], pts[-1]):
                                pts = pts[:-1]
                            tone = leaves or colour
                            if overlay_polygon(mesh, drape, instance, to_board(pts), kind + "_" + tone.lstrip("#"),
                                               "bullion", tone, lift,
                                               step=0.0012, grid=0.0016, puff=0.0012):
                                count += 1
                        else:
                            # Even a straight two-point line on the pattern
                            # can wrap almost all the way round a sewn cuff.
                            board = _resample(to_board(pts), .004, closed=False)
                            p3, n3 = _map_flat(drape, tris, board)
                            if ((n3[1:]*n3[:-1]).sum(1) < .97).any():  # over 14° a step, a 4 mm step cuts the corner of a fold
                                p3, n3 = _map_flat(drape, tris, _resample(board, .0015, closed=False))
                            width = max(float(d.get("width_mm", 1.0)), min_width) / 1000.0
                            line = p3 + n3 * (lift + width * 0.3)
                            clear = width / 2 + .0002
                            fp, fn = _map_flat(drape, tris, _resample(board, .0015, closed=False))
                            fine = fp + fn * (lift + width * 0.3)
                            if (_nearest_cloth(fine, drape.cloth[tris])[0] < clear).any():
                                line = _off_cloth(fine, drape.cloth[tris], clear)
                            mesh.add(pid, "bullion", colour, *tube(line, width / 2, 6))
                            count += 1
    return count


def chest_cord(mesh, fig, *, colour, from_side, to_theta, to_z, lift=0.009, radius=0.0022, over_pile=None, start=None):
    """A round cord (a pelisse's slung cord) from over one shoulder (side +1 the wearer's left) across the chest to a
    point at the waist, lying over the dressed surface and its braid; a tassel knot at the low end."""
    sh = fig.shoulder(from_side)
    th0 = math.atan2(sh[0] - fig.axis[0], -(sh[1] - fig.axis[1])) - from_side * 0.35
    z0 = sh[2] - 0.004
    if start is not None:  # an angle and height beside the neck instead of the shoulder's crest
        th0, z0 = start
    x0, x1 = (fig.outer_point(h, a)[0][0] for h, a in ((z0, th0), (to_z, to_theta)))
    pts = []
    for s in np.linspace(0., 1., 40):
        angle, z = th0 + (to_theta-th0)*s, z0 + (to_z-z0)*s
        if start is not None:  # drawn tight, so seen from the front it is a straight line
            for _ in range(8):
                r = np.linalg.norm(fig.outer_point(z, angle)[0][:2]-fig.axis)
                angle = .5*angle + .5*math.asin(float(np.clip((x0+(x1-x0)*s-fig.axis[0])/r, -.97, .97)))
        # The twin cords bridge the raised fur facing.
        extra = 0 if over_pile is None else .034*math.exp(-((angle-over_pile)/.39)**2)
        pts.append(fig.outer_point(z, angle, lift+extra)[0])
    pts = np.array(pts)
    for _ in range(6):
        pts[1:-1] = (pts[2:] + 2 * pts[1:-1] + pts[:-2]) / 4
    if over_pile is not None:
        for sign in (-1, 1):
            mesh.add("chest_cord", "bullion", colour, *tube(pts+[sign*.0016, 0, -sign*.0016], radius, 8))
    else:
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


def _bowed(points):
    """A closed outline through `points`, each ((x, y), bow): the edge leaving that corner bows by `bow` of its length to
    the left of its direction. Corners stay sharp."""
    line = []
    for (p, bend), (q, _) in pairwise([*points, points[0]]):
        p, q = np.array(p), np.array(q)
        normal = np.array([p[1]-q[1], q[0]-p[0]])
        line += [p+(q-p)*u+normal*bend*4*u*(1-u) for u in (np.linspace(0, 1, 7, endpoint=False) if bend else (0.,))]
    return line


def _ground_blade(mesh, part, iron, rim, middle, origin, u, v, w, half, share=.80):
    """A blade ground on both faces: a flat core (`rim` drawn in to `share` about `middle`, `half` thick each way along w)
    falling to the counter-clockwise outline `rim`, in metres along u and v. No vertex is shared, so each facet is flat."""
    core = middle+(rim-middle)*share
    after = np.roll(np.arange(len(rim)), -1)
    edge = origin+np.outer(rim[:, 0], u)+np.outer(rim[:, 1], v)
    for s in (-1, 1):
        face = origin+np.outer(core[:, 0], u)+np.outer(core[:, 1], v)+w*s*half
        facets = np.concatenate([face[np.array(_ear_clip(core))], np.stack([edge, edge[after], face[after]], axis=1),
                                 np.stack([edge, face[after], face], axis=1)])[:, ::-s]
        mesh.add(part, "forged", iron, facets.reshape(-1, 3), np.arange(3*len(facets)).reshape(-1, 3))


def halberd(mesh, fig, *, side, wood="#6b4a2f", iron="#8c8c8a"):
    """A child's halberd held upright in the hand on `side`, its butt on the floor and its blade at the collar: a tapered
    130 mm spike, a crescent axe turned outward, a down-curved beak behind and riveted straps down the shaft."""
    hand = _hand(fig, side)
    out = direction(side * math.pi / 2)
    base = np.array([hand[0], hand[1], fig.floor])
    top_z = fig.neck_z - .006
    up = np.array([0.0, 0.0, 1.0])
    mesh.add("halberd_shaft", "leather", wood, *tube([base, np.array([hand[0], hand[1], top_z])], 0.0085, 10))
    head = np.array([hand[0], hand[1], top_z])
    front = np.cross(up, out)

    # The spike is a flattened diamond in section, tapering from a 19 mm foot.
    spike = [[head + out*x*w + front*y*w*.42 + up*h for x, y in ((1, 0), (0, 1), (-1, 0), (0, -1))]
             for h, w in ((.018, .007), (.036, .0096), (.062, .0084), (.115, .0052), (.160, .0026), (.167, .0006))]
    v, f = loft(spike, cap_start=True, cap_end=True)
    mesh.add("halberd_head", "forged", iron, v[f].reshape(-1, 3), np.arange(3*len(f)).reshape(-1, 3))
    # Outlines in metres outward from the shaft and up from the blade's middle. Each corner carries the bow of the edge
    # that follows it, as a share of that edge's length.
    axe = [((.003, .031), -.10), ((.017, .035), -.16), ((.023, .054), -.12), ((.030, .042), -.07), ((.066, .055), -.12),
           ((.043, .000), -.09), ((.051, -.037), -.08), ((.034, -.023), -.10), ((.021, -.026), -.16), ((.017, -.007), -.12),
           ((.003, -.006), 0.)]
    beak = [((-.003, .031), .08), ((-.021, .030), .16), ((-.0245, .037), .14), ((-.028, .031), -.12), ((-.054, -.002), .12),
            ((-.027, .007), .14), ((-.016, -.004), .08), ((-.003, -.006), 0.)]
    axe, beak = np.array(_bowed(axe))[::-1], np.array(_bowed(beak))  # both counter-clockwise
    for rim, middle in ((axe, [.026, .008]), (beak, [-.022, .014])):
        _ground_blade(mesh, "halberd_head", iron, rim, np.array(middle), head, out, up, front, .0026)
    # The socket wraps the shaft; a strap runs down its front and back, held by round-headed rivets.
    mesh.add("halberd_head", "forged", iron, *tube([head - up*.030, head + up*.020], np.array([.0112, .0094]), 12))
    for s in (-1, 1):
        strap = [(-.0046, -.028), (.0046, -.028), (.0042, -.112), (-.0042, -.112)]
        mesh.add("halberd_head", "forged", iron, *_plate(strap, head + front*s*.0088, out, up, front, .0022))
        for z in (-.012, -.044, -.104):
            mesh.add("halberd_rivets", "iron", "#56575a", *_placed_sphere(head + front*s*(.0104 if z < -.03 else .0116) + up*z, .0024))


def drum(mesh, fig, *, side, z, radius, depth, shell, hoop, head="#efe9dc", rope="#f2eee4", strap="#151515"):
    """A side drum slung on a strap from the opposite shoulder, hanging at the hip on `side`, its head tilted up and
    out; a striped shell between deep counterhoops, and a rope hooked over both hoops and drawn into Ys by leather tugs."""
    theta = side * .68
    p, d = fig.outer_point(z, theta, 0.0)
    axis = np.array([d[0] * .26, d[1] * .52, .89])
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
        # A flat counterhoop, 16 mm deep, stands 7 mm past the head; the white flesh hoop shows at its inner edge.
        t = angles(n)
        ray = np.outer(np.cos(t), e1) + np.outer(np.sin(t), e2)
        at = lambda r, h: centre + axis * sgn * (depth / 2 + h) + ray * r
        mesh.add("drum_hoop", "leather", hoop, *loft([at(radius-.001, -.001), at(radius-.001, .007), at(radius+.005, .007),
                                                      at(radius+.005, -.009), at(radius, -.009)][::sgn]))
        mesh.add("drum_flesh_hoop", "cloth", rope, *tube(np.vstack([at(radius+.0022, -.0115), at(radius+.0022, -.0115)[:1]]), .0024, 6, cap=False))
        v, f = cylinder(radius * 0.97, 0.002, n)
        mesh.add("drum_head", "cloth", head, transform(v, centre + axis * sgn * (depth / 2 - 0.001), e1, e2, axis), f)
    spot = lambda a, r, h: centre + axis * h + (e1 * math.cos(a) + e2 * math.sin(a)) * r
    upper, lower, tug = depth / 2, -depth / 2, depth * .10
    for k in range(8):  # from a hook over the upper hoop two cords run close to a leather tug, then part to the lower hoop
        a = TAU * k / 8
        for s in (-1, 1):
            foot = a + s * TAU / 16
            mesh.add("drum_rope", "cloth", rope, *tube([
                spot(a+s*.010, radius-.002, upper-.001), spot(a+s*.012, radius+.001, upper+.0095), spot(a+s*.014, radius+.0062, upper+.0085),
                spot(a+s*.018, radius+.0074, upper-.010), spot(a+s*.045, radius+.0044, tug), spot(foot-s*.02, radius+.0074, lower+.010),
                spot(foot-s*.012, radius+.0062, lower-.0085), spot(foot-s*.010, radius+.001, lower-.0095), spot(foot-s*.008, radius-.002, lower+.001)], .0015, 6))
        rows = [[spot(b, radius+.0066, tug+h) for b in np.linspace(a-w, a+w, 7)] for h, w in ((-.009, .105), (0., .082), (.009, .064))]
        mesh.add("drum_tugs", "leather", "#1d1712", *loft(np.asarray(rows), closed=False))
    # Suspend the shell from two lugs on the tilted upper hoop. The waist
    # contour and the radius of the skirt at drum height need not coincide.
    top = centre + axis * depth / 2
    # One end of the webbing passes behind the bow. The other has to turn
    # around the skirt on its way from the back to the outer lug.
    rear, front = [top + radius*(sign*side*e1-e2)/math.sqrt(2) for sign in (-1, 1)]
    turn = [rear]
    for t in np.linspace(0., 1., 17):
        h = rear[2] + .064*t
        a = side*(1.27 + 1.15*t)
        r = _waist(fig, h, .024, cloth_only=True)[int(round(a*96/TAU)) % 96] + .012
        turn.append(np.array([*fig.axis, h]) + direction(a)*r)
    _shoulder_strap(mesh, fig, "drum_webbing", strap, -side, front, turn[-1], .014, rear_turn=turn[:-1])
    for lug in (front, rear):
        v, f = sphere(0.007, 6, 10)
        mesh.add("drum_lugs", "brass", "#b99653", v + lug, f)


def _cloth_top(cloth, points):
    """The height of the uppermost cloth triangle over each (x, y); a point off the cloth takes its neighbours' height."""
    a, b, c = cloth[:, 0], cloth[:, 1] - cloth[:, 0], cloth[:, 2] - cloth[:, 0]
    area = b[:, 0]*c[:, 1] - b[:, 1]*c[:, 0]
    flat = np.abs(area) > 1e-12
    a, b, c, area = a[flat], b[flat], c[flat], area[flat]
    top = np.full(len(points), np.nan)
    for i, (x, y) in enumerate(points):
        dx, dy = x - a[:, 0], y - a[:, 1]
        u, v = (dx*c[:, 1] - dy*c[:, 0])/area, (b[:, 0]*dy - b[:, 1]*dx)/area
        over = (u >= -1e-9) & (v >= -1e-9) & (u + v <= 1 + 1e-9)
        if over.any():
            top[i] = (a[:, 2] + u*b[:, 2] + v*c[:, 2])[over].max()
    found, at = ~np.isnan(top), np.arange(len(top))
    return np.interp(at, at[found], top[found])


def _seat_board(path, half_span, slope, cloth):
    """Clear the whole tilted underside, including seams between sparse shoulder samples."""
    y = path[0, 1]
    low, high = cloth.min(axis=1), cloth.max(axis=1)
    near = (low[:, 1] <= y + half_span) & (high[:, 1] >= y - half_span)
    lift = np.zeros(len(path))
    for i, (p, q) in enumerate(pairwise(path)):
        left, right = sorted((p[0], q[0]))
        along = (q[2] - p[2]) / (q[0] - p[0])
        for face in cloth[near & (low[:, 0] <= right) & (high[:, 0] >= left)]:
            # Cloth height minus board height is affine on each clipped triangle.
            # Its maximum occurs at a vertex, including new ones at the footprint edges.
            poly = face
            for axis, bound, sign in ((0, left, 1), (0, right, -1), (1, y-half_span, 1), (1, y+half_span, -1)):
                if not len(poly):
                    break
                out = []
                a = poly[-1]
                for b in poly:
                    if (a[axis] < bound) != (b[axis] < bound):
                        out.append(a + (b-a) * ((bound-a[axis]) / (b[axis]-a[axis])))
                    if sign * (b[axis]-bound) >= 0:
                        out.append(b)
                    a = b
                poly = out
            for x, v, z in poly:
                gap = z + .001 - (p[2] + (x-p[0])*along + (v-y)*slope)
                lift[i:i+2] = np.maximum(lift[i:i+2], gap)
    # Bridge dips without lowering a required support. Plait, button and stars share this path.
    for _ in range(3):
        lift[1:-1] = np.maximum(lift[1:-1], (lift[2:] + lift[:-2]) / 2)
    path[:, 2] += lift


def general_boards(mesh, fig, *, gold, silver, underlay, scale=1.0):
    """A general's shoulder boards: a plait of gold cord over a red underlay, along the top of each shoulder from its tip
    toward the collar, following the dressed surface; three cut silver stars on the plait and a small button at the collar
    end. Both ends are round and the underlay shows as an edge all the way about the plait."""
    # flat boards of woven gold, plain to see from the front (26 mm boards on the shoulder's crest were nearly
    # invisible on the stage): 30 mm wide, set a little forward of the crest
    length, width = 0.075 * scale, 0.030 * scale
    cloth = fig.d.cloth[fig.d.faces]
    collar = fig.d.cloth[fig.d.piece("collar")]
    for side in (-1, 1):
        sh = fig.shoulder(side)
        # Place the button outside the stand and run the full length out towards
        # the sleeve. Keep the shoulder-height probe clear of the upright collar.
        reach = 0.008
        inner = (side * collar[:, 0]).max() + reach
        path = []
        for s in np.linspace(0.0, 1.0, 24):
            q = np.array([side * (inner + length * (1 - s)), sh[1] - 0.011 * scale, 0.0])
            near = fig.dressed[(np.abs(fig.dressed[:, 0] - q[0]) < reach) & (np.abs(fig.dressed[:, 1] - q[1]) < 0.02)]
            q[2] = (near[:, 2].max() if len(near) else sh[2]) + 0.003
            path.append(q)
        path = np.array(path)
        for _ in range(3):
            path[1:-1] = (path[2:] + 2 * path[1:-1] + path[:-2]) / 4
        # tilted 35 deg to face forward and up (lying flat on the crest they were edge-on to the stage's front camera,
        # where the photo, taken from above, shows them plainly): the back edge raised, the plait's normal forward
        tilt = math.radians(35.0)
        across = np.array([0.0, math.cos(tilt), math.sin(tilt)])
        nrm = np.array([0.0, -math.sin(tilt), math.cos(tilt)])
        _seat_board(path, across[1] * width / 2, math.tan(tilt), cloth)

        def along_board(t):  # points of the ridge and the half width there, round at both ends
            ridge = np.stack([np.interp(t, np.linspace(0.0, 1.0, len(path)), path[:, k]) for k in range(3)], axis=1)
            short = np.maximum(0.0, 1.0 - np.minimum(t, 1.0 - t) * length / (width / 2))
            return ridge, width / 2 * np.sqrt(np.maximum(1.0 - short ** 2, 0.03))

        ridge, half = along_board(0.5 - 0.5 * np.cos(np.linspace(0.0, math.pi, 41)))
        rows = [np.array([p - across * h, p + across * h, p + across * h + nrm * 0.003, p - across * h + nrm * 0.003])
                for p, h in zip(ridge, half)]
        mesh.add("board_underlay", "cloth", underlay, *loft(rows, closed=True, cap_start=True, cap_end=True))
        turns = 2.6
        s = np.linspace(0.0, 1.0, 145)
        edge = 0.0045 * scale  # half a cord and the underlay's bare edge
        spine, half = along_board(edge / length + s * (1.0 - 2.0 * edge / length))
        swing = np.maximum(half - edge, 0.001)[:, None]
        along = (path[-1] - path[0]) / np.linalg.norm(path[-1] - path[0])
        for i in range(3):
            # Each strand is three cords side by side, the middle one paler, passing over and under the other strands.
            turn = (TAU * turns * s + i * TAU / 3)[:, None]
            strand = spine + across * swing * np.sin(turn) + nrm * (0.0066 + 0.0020 * np.sin(2 * turn))
            way = np.gradient(strand, axis=0)
            beside = np.cross(nrm, way / np.linalg.norm(way, axis=1, keepdims=True))
            for lane in (-1, 0, 1):
                pid, tone = ("board_gold", gold) if lane else ("board_pale_gold", "#e6cf8c")
                mesh.add(pid, "bullion", tone, *tube(strand + beside * lane * 0.0023 * scale, 0.0013 * scale, 6))
        # One star near the sleeve and a pair side by side: four long points and four short, each cut to a ridge.
        a = angles(16)
        points = scale * 0.0066 * np.where(np.arange(16) % 2, .42, np.where(np.arange(16) % 4, .74, 1.))
        rim = np.outer(points * np.cos(a), along) + np.outer(points * np.sin(a), across)
        for t, shift in ((.20, 0.), (.50, -.0062), (.50, .0062)):
            at = path[int(t * (len(path) - 1))] + across * shift * scale + nrm * 0.0102
            solid = np.vstack([at + rim, at + rim + nrm * .0008, at + nrm * .0036])
            mesh.add("board_stars", "silver", silver, solid,
                     [tri for k in range(16) for n in [(k + 1) % 16]
                      for tri in ((k, n, 16 + n), (k, 16 + n, 16 + k), (16 + k, 16 + n, 32))])
        v, f = sphere(0.0050 * scale, 7, 14, squash=0.6)
        mesh.add("board_button", "brass", gold, v + path[-1] - along * 0.004 * scale + nrm * 0.01, f)


def bullion_epaulettes(mesh, fig, *, field, metal, fringe, scale=1.0):
    """Full-dress epaulettes: a gold lace strap edged in the facing cloth, held by a keeper, and a round padded field
    lying nearly level on the point of the shoulder inside a crescent of three laid ropes, from which a fringe of
    separate twisted cords hangs over the upper arm, kept just outside the sleeve."""
    cloth = fig.d.cloth
    solid = np.concatenate([fig.d.body, cloth])
    normals = fig.d.vertex_normals()
    up = np.array([0.0, 0.0, 1.0])
    # Lean both parts a little to the front, as the general's boards are: level ones are edge-on to the stage.
    lean = math.radians(24.)
    # A strap lies on the shoulder: leave the stand collar beside it out of both its height and its seat.
    stand = np.zeros(len(cloth), dtype=bool)
    stand[fig.d.piece("collar")] = True
    ground = cloth[fig.d.faces[~stand[fig.d.faces].any(axis=1)]]
    across, face = np.array([0., math.cos(lean), math.sin(lean)]), np.array([0., -math.sin(lean), math.cos(lean)])
    for side in (-1, 1):
        tip = fig.shoulder(side)
        out = np.array([float(side), 0.0, 0.0])
        # The two chart cuts provide a rectangular strap, a round padded
        # field and a crescent between radii 1 and 1.4 times the field.
        length, width, rad = (.0668, .020, .0315) if scale == 1. else (.0551, .017, .027)
        centre = tip + out*.42*rad - [0., .006*scale, 0.]
        xs = np.linspace(centre[0]-side*length, centre[0], 21)
        # Beside the collar the shoulder ends and the next cloth down is the trousers': look only at the shoulder's own.
        crest = ground[ground[:, :, 2].min(axis=1) > tip[2]-.05]
        heights = _cloth_top(crest, np.column_stack([xs, np.full_like(xs, centre[1])]))
        for _ in range(4):
            heights[1:-1] = (heights[:-2]+2*heights[1:-1]+heights[2:])*.25
        # Walk from the field towards the collar along the dressed shoulder.
        run = np.r_[0., np.cumsum(np.hypot(np.diff(xs), np.diff(heights)))]
        stations = np.linspace(run[-1]-length, run[-1], len(xs))
        strap = np.column_stack([np.interp(stations, run, xs), np.full_like(xs, centre[1]),
                                 np.interp(stations, run, heights)+.003])
        seated = strap.copy()
        _seat_board(seated, .5*width*across[1], math.tan(lean), ground)
        strap += (seated-strap)[:, 2].max()*up
        edges = [strap+sign*width*.5*across for sign in (-1, 1)]
        mesh.add("epaulette_strap", "bullion", metal, *loft(np.stack([edges[0], edges[1],
                 edges[1]-.003*face, edges[0]-.003*face], axis=1), cap_start=True, cap_end=True))
        rim = np.concatenate([edges[0][::-1], edges[1]])
        mesh.add("epaulette_piping", "cloth", field, *tube(rim, .0013*scale, 6))
        for sign in (-1, 1):
            mesh.add("epaulette_binding", "bullion", metal, *_laid_cord(strap+sign*width*.36*across+.0006*face, .0013*scale, .006*scale))
        fine = np.linspace(0., 1., 121)
        spine = np.stack([np.interp(fine, np.linspace(0., 1., len(strap)), strap[:, k]) for k in range(3)], axis=1)
        _plait(mesh, "epaulette_lace", "bullion", metal, spine+.0012*face, across, face, width=width*.52, cord=.0014*scale, period=.0125*scale)
        mesh.add("epaulette_button", "brass", metal, *_placed_sphere(strap[2]+.0035*face, .0048*scale))
        # The keeper: three cords over the strap just inside the field, a line of the facing cloth on either side.
        along = (strap[13]-strap[11])/np.linalg.norm(strap[13]-strap[11])
        for k in range(-2, 3):
            bar = strap[11]+k*.0029*scale*along+.0030*face
            ends = np.linspace(-.56, .56, 9)[:, None]*width*across - .0045*np.abs(np.linspace(-1., 1., 9)[:, None])**6*face
            if abs(k) == 2:
                mesh.add("epaulette_stripe", "cloth", field, *tube(bar+ends, .0015*scale, 6))
            else:
                mesh.add("epaulette_keeper", "bullion", metal, *_laid_cord(bar+ends, .0018*scale, .006*scale))

        # The field and its crescent keep one plane, falling a little to the arm, raised as a whole until the ropes
        # clear the dressed shoulder.
        reach = out-.12*up
        reach /= np.linalg.norm(reach)
        lift = reach*side
        lift = np.cross(lift, across)
        lift *= np.sign(lift[2])
        centre[2] = tip[2]+.006*scale
        sweep = np.linspace(-math.pi*.60, math.pi*.60, 61)[:, None]
        arc = lambda r: centre+r*rad*(np.cos(sweep)*reach+np.sin(sweep)*across)
        short = 0.
        for q in arc(1.22)[::4]:
            k = int(np.argmin(np.linalg.norm(cloth-q, axis=1)))
            if normals[k, 2] > .3:
                short = max(short, (.17*rad-(q-cloth[k])@normals[k])/normals[k, 2])
        centre += min(short, .010*scale)*up
        pad, faces = sphere(rad, 10, 36, squash=.24)
        mesh.add("epaulette_field", "cloth", field, centre+pad@np.stack([reach, across, lift]),
                 faces if side > 0 else faces[:, ::-1])
        # A square monogram worked in crossed silver thread, and a small gold crown above it towards the collar.
        t = np.linspace(-1., 1., 9)[:, None]

        def on_field(u, v):
            return centre + rad*(u*reach + v*across + (.24*np.sqrt(1-u*u-v*v)+.02)*lift)
        for k in np.linspace(-1., 1., 6):
            mesh.add("epaulette_monogram", "bullion", "#cdc6b4", *tube(on_field(.16+.34*k*np.ones_like(t), .34*t), .0010*scale, 5))
            mesh.add("epaulette_monogram", "bullion", "#cdc6b4", *tube(on_field(.16+.34*t, .34*k*np.ones_like(t)), .0010*scale, 5))
        for k in (-1, 0, 1):
            mesh.add("epaulette_emblem", "bullion", metal, *tube(on_field(-.38-.20*(t+1)/2, (.07+.05*(t+1)/2)*k), .0011*scale, 5))
        mesh.add("epaulette_emblem", "bullion", metal, *tube(on_field(-.36*np.ones_like(t), .13*t), .0012*scale, 5))
        for r, thick, rise in ((1.04, .075, .10), (1.20, .115, .07), (1.36, .075, .0)):
            mesh.add("epaulette_crescent", "bullion", metal, *_laid_cord(arc(r)+rise*rad*lift,
                     thick*rad*(1.-.6*np.abs(sweep[:, 0]/sweep[-1, 0])**12), .30*rad))
        # The fringe: heavy twisted cords side by side under the outer rope, each hanging clear of its neighbours.
        count, t = 28, np.linspace(0., 1., 13)
        turn = np.linspace(-math.pi*.54, math.pi*.54, count)
        lifts, cords = np.zeros((count, len(t))), []
        for k, b in enumerate(turn):
            # A strand can ride outward over the raised arm, never turn
            # back up it. Project horizontally at its own height: nearest
            # vertex normals on the underside used to hook the tips back.
            normal = out*math.cos(b) + [0, math.sin(b), 0]
            tangent = np.cross(up, normal)
            pts = centre+1.30*rad*(math.cos(b)*reach+math.sin(b)*across) - np.outer(1.5*rad*t, up)
            for j, q in enumerate(pts):
                rel = solid[np.abs(solid[:, 2]-q[2]) < .006] - q
                near = rel[(np.abs(rel @ tangent) < .009) & (np.linalg.norm(rel, axis=1) < .075)]
                if len(near):
                    lifts[k, j] = max(0., (near @ normal).max() + .006*scale)
            cords.append((pts, normal, tangent))
        # Neighbours ride out together, and each bridges the narrow gaps between rows of sleeve vertices.
        for _ in range(4):
            lifts[1:-1] = np.maximum(lifts[1:-1], .5*(lifts[:-2]+lifts[2:]))
        for seq in (lifts.T, lifts.T[::-1]):
            for j in range(1, len(seq)):
                seq[j] = np.maximum(seq[j], seq[j-1] - .006*scale)
        lifts[:, 0] = 0.
        for k, (pts, normal, tangent) in enumerate(cords):
            pts = pts + np.outer(lifts[k], normal)
            pts[1:-1] = (pts[:-2] + 2*pts[1:-1] + pts[2:])*.25
            pts += np.outer(.0003*scale*np.sin(9*t+k), tangent)
            mesh.add("epaulette_fringe", "bullion", fringe, *_laid_cord(pts, .067*rad, .0105*scale))


def fur_collar(mesh, fig, colour, *, roll=0.013, rise=0.35, pile=0.016, grizzle=0.):
    """The fur on a stand collar: a padded roll on the draped collar piece itself, from its neck seam up the public side
    and over the top edge, `roll` thick and standing `rise` of the collar's height above it."""
    d = fig.d
    name = next(k for k in d.panels if k.split("::")[-1] == "collar")
    lo, hi = d.panels[name]
    host = d.faces[(d.faces[:, 0] >= lo) & (d.faces[:, 0] < hi)]
    low, high = d.flat[lo:hi].min(0), d.flat[lo:hi].max(0)
    height = high[1] - low[1]
    xs = np.linspace(low[0] + .001, high[0] - .001, 1 + math.ceil((high[0] - low[0]) / .004))

    def across(s):
        return _map_flat(d, host, np.c_[xs, np.full_like(xs, low[1] + s * height)])
    top, face = across(.97)
    upward = top - across(.55)[0]
    upward /= np.maximum(np.linalg.norm(upward, axis=1, keepdims=True), 1e-9)
    # Close the roll at the two front ends instead of cutting it off square.
    end = np.minimum(xs - xs[0], xs[-1] - xs) / .014
    full = roll * np.sqrt(np.clip(end, .04, 1.))[:, None]
    rows = [p + n * full * out for s, out in ((.03, .25), (.25, .8), (.55, 1.), (.85, 1.)) for p, n in (across(s),)]
    rows += [top + upward * rise * height * up + face * full * out
             for up, out in ((.55, .85), (.95, .35), (.95, -.15), (.4, -.45))]
    mesh.add("fur_collar", "fur", colour, *_facing_out(*loft(rows, closed=False), fig.axis), pile=pile, grizzle=grizzle)


def fur_band(mesh, fig, colour, *, theta, z_top, z_bot, width, thickness=0.012, lift=0.012, pile=0.016, grizzle=0.):
    """A broad rounded band of fur down the front (a pelisse's fur front edge) from angle `theta[0]` at z_top to
    `theta[1]` at z_bot, lying `lift` outside the dressed surface and its braid."""
    up = np.array([0.0, 0.0, 1.0])
    a = np.linspace(math.pi, 0., 9)[:, None]
    rows = []
    for t in np.linspace(0., 1., 24):
        p, d = fig.outer_point(z_top + t*(z_bot-z_top), theta[0] + t*(theta[1]-theta[0]), lift)
        rows.append(p - np.cos(a) * np.cross(up, d) * width / 2 + np.sin(a) ** .7 * d * thickness)
    mesh.add("fur_band", "fur", colour, *loft(rows, closed=True, cap_start=True, cap_end=True), pile=pile, grizzle=grizzle)


def pane_puffs(mesh, drape, colour, *, prefix, part="hose_puffs", max_radius=0.011, min_gap=0.003):
    """Slashed hose (pluderhose) or sleeves: the lining puffing out between the cloth panes. On each panel under `prefix`, the
    gaps between neighbouring pane patches (sorted across the panel) traced on the flat cut, each gap's centre line laid
    on the settled cloth as a puff of the lining, swelling in the middle and tapering to its ends."""
    by_inst = {}
    for patch in drape.patches:
        if patch["instance"].startswith(prefix) and "fur" not in patch.get("cloth", ""):
            by_inst.setdefault(patch["instance"], []).append(np.asarray(patch["outline"], dtype=np.float64).reshape(-1, 2))
    count = 0
    for inst, panes in by_inst.items():
        if inst not in drape.panels or len(panes) < 2:
            continue
        lo, hi = drape.panels[inst]
        tris = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
        panes.sort(key=lambda o: o[:, 0].mean())
        for a, b in zip(panes[:-1], panes[1:]):
            y0, y1 = max(a[:, 1].min(), b[:, 1].min()), min(a[:, 1].max(), b[:, 1].max())
            if y1 - y0 < 0.03:
                continue
            centre, radius = [], []
            for y in np.linspace(y0 + 0.004, y1 - 0.004, 22):
                xa = _edge_x(a, y, right=True)
                xb = _edge_x(b, y, right=False)
                if xa is None or xb is None or xb - xa < min_gap:
                    continue
                centre.append([(xa + xb) / 2, y])
                radius.append(min(max_radius, 0.55 * (xb - xa)))
            if len(centre) < 4:
                continue
            centre, radius = np.array(centre), np.array(radius)
            # Lining bulges between the panes and sinks back under the
            # waistband. Keep the edges down along both sides of each slit.
            u = np.linspace(0., 1., len(centre))
            across = np.linspace(-1., 1., 9)
            grid = np.repeat(centre[:, None, :], len(across), axis=1)
            grid[:, :, 0] += np.outer(radius, across)
            p3, n3 = _map_flat(drape, tris, grid.reshape(-1, 2))
            envelope = np.sin(math.pi*u)**1.45
            height = np.outer(radius*envelope, (1-across**2)**2)
            height *= .66 + .16*np.sin(29*u[:, None] + 3*across)
            surface = p3 + n3*(.0006+height.ravel())[:, None]
            mesh.add(part, "cloth", colour, *loft(surface.reshape(*grid.shape[:2], 3), closed=False))
            count += 1
    return count


def _edge_x(outline, y, *, right):
    """The x where a polygon's boundary crosses height y: its rightmost (or leftmost) crossing."""
    xs = []
    for (x1, y1), (x2, y2) in zip(outline, np.roll(outline, -1, axis=0)):
        if (y1 - y) * (y2 - y) <= 0 and y1 != y2:
            xs.append(x1 + (y - y1) * (x2 - x1) / (y2 - y1))
    if not xs:
        return None
    return max(xs) if right else min(xs)


def _section_loft(points, frames, sections, n=14):
    """A smooth solid along `points` (k, 3): at each a rounded section of half sizes (a along frames[i][0], b along
    frames[i][1]) offset by c along frames[i][0]. Capped at both ends."""
    t = angles(n)
    rings = []
    for p, (e1, e2), (c, a, b) in zip(points, frames, sections):
        cs, sn = np.cos(t), np.sin(t)
        # a superellipse reads as a carved, squarish stock rather than a round pole
        cs, sn = np.sign(cs) * np.abs(cs) ** 0.77, np.sign(sn) * np.abs(sn) ** 0.77
        rings.append(p + e1 * c + np.outer(a * cs, e1) + np.outer(b * sn, e2))
    return loft(rings, closed=True, cap_start=True, cap_end=True)


def _placed_sphere(centre, radius):
    v, f = sphere(radius, 6, 10)
    return v + centre, f


def _strap(mesh, part, material, colour, path, across, width, thickness):
    """A flat strap along `path`, `width` wide along `across` (its face turned about the path), `thickness` thick."""
    path = np.asarray(path, dtype=np.float64)
    rings = []
    for i, p in enumerate(path):
        t = path[min(i + 1, len(path) - 1)] - path[max(i - 1, 0)]
        t /= np.linalg.norm(t)
        a = across - t * (across @ t)
        a /= np.linalg.norm(a)
        n = np.cross(t, a)
        rings.append([p + a * width / 2 + n * thickness / 2, p - a * width / 2 + n * thickness / 2,
                      p - a * width / 2 - n * thickness / 2, p + a * width / 2 - n * thickness / 2])
    mesh.add(part, material, colour, *loft(rings, closed=True, cap_start=True, cap_end=True))


def musket(mesh, fig, *, side, kind="musket", wood="#5a3520", iron="#3b3b3d", fittings="#b08d48",
           sling="#4a2e1c", reach=0.07, bayonet=0.0):
    """A long arm stood at the order on `side` (+1 the wearer's left): its butt on the floor beside the foot, leaning
    out and forward to the hand that holds it near the muzzle, so what is above the hand stands in front of the cuff
    once the arm hangs. kind "musket" (a percussion rifle-musket: three brass bands, a side
    lock and hammer, a sling) or "carbine" (a bolt carbine: iron fittings, a turned-down bolt handle, a nose cap).
    `bayonet` (m) fixes a socket bayonet at the muzzle. The trigger guard faces forward, the barrel back. Returns the
    height of its top."""
    hand = _hand(fig, side)
    foot = fig.leg_centre(side, fig.ankle_z)
    base = np.array([foot[0] + 0.55 * (hand[0] - foot[0]), hand[1] - 0.02, fig.floor])
    top = np.array([hand[0], hand[1] - 0.042, hand[2] + reach])
    u = (top - base) / np.linalg.norm(top - base)
    length = float(np.linalg.norm(top - base))
    fwd = np.array([0.0, -1.0, 0.0])
    fwd = fwd - u * (fwd @ u)
    fwd /= np.linalg.norm(fwd)
    out = np.cross(fwd, u)
    k = length / 0.62  # the stock is drawn for a 0.62 m arm
    brass = kind == "musket"
    fit_kind, fit = ("brass", fittings) if brass else ("iron", iron)
    # the stock: (along, centre offset forward, half depth, half width), along as a fraction of the arm, sizes in m
    if brass:
        prof = [(0.0, 0.004, 0.034, 0.014), (0.02, 0.004, 0.034, 0.0145), (0.15, 0.002, 0.025, 0.013),
                (0.23, 0.004, 0.012, 0.011), (0.27, 0.006, 0.014, 0.012), (0.33, 0.004, 0.0125, 0.0115),
                (0.40, 0.003, 0.0105, 0.0105), (0.86, 0.002, 0.0092, 0.0095), (0.875, 0.0, 0.006, 0.007)]
    else:
        prof = [(0.0, 0.005, 0.032, 0.0135), (0.02, 0.005, 0.032, 0.014), (0.17, 0.003, 0.022, 0.012),
                (0.25, 0.006, 0.0125, 0.011), (0.29, 0.008, 0.016, 0.0115), (0.36, 0.004, 0.0115, 0.0108),
                (0.42, 0.003, 0.0102, 0.0102), (0.90, 0.002, 0.0090, 0.0092), (0.915, 0.0, 0.0065, 0.0075)]
    pts = [base + u * s * length for s, *_ in prof]
    secs = [(c * k, a * k, b * k) for _, c, a, b in prof]
    mesh.add("musket_stock", "horn", wood, *_section_loft(pts, [(fwd, out)] * len(pts), secs))
    # the barrel along the back of the stock, standing proud of it, with a lip at the muzzle
    back = -fwd * 0.0105 * k
    b0, b1 = base + u * 0.30 * length + back, top + back
    mesh.add("musket_barrel", "iron", iron, *tube([b0, b1], np.array([0.0062, 0.0052]) * k, 12))
    mesh.add("musket_barrel", "iron", iron, *tube([b1 - u * 0.004, b1 + u * 0.0015], 0.0058 * k, 12))
    mesh.add("musket_fittings", fit_kind, fit, *tube([base + fwd * (0.004 + 0.034 * t) * k for t in (-1.0, 1.0)],
                                                    0.0035 * k, 8))  # the butt plate
    for s in ((0.52, 0.68, 0.84) if brass else (0.62, 0.885)):  # the bands (the carbine's band and nose cap)
        c = base + u * s * length - fwd * 0.003 * k
        mesh.add("musket_fittings", fit_kind, fit, *tube([c - u * 0.005 * k, c + u * 0.005 * k], 0.0145 * k, 14))
    # the trigger guard, a bow on the front of the wrist, and its trigger
    g0 = base + u * 0.245 * length + fwd * 0.012 * k
    bow = [g0 + u * (0.075 * length * t) + fwd * (0.018 * k * math.sin(math.pi * t)) for t in np.linspace(0, 1, 12)]
    mesh.add("musket_fittings", fit_kind, fit, *tube(bow, 0.0022 * k, 6))
    mesh.add("musket_trigger", "iron", iron, *tube([g0 + u * 0.04 * length, g0 + u * 0.035 * length + fwd * 0.012 * k],
                                                   0.0016 * k, 6))
    lock_at = base + u * 0.31 * length
    if brass:
        # the side lock: a plate on the outer face and the hammer cocked behind the nipple
        v, f = box((0.004 * k, 0.07 * length, 0.022 * k))
        mesh.add("musket_lock", "iron", iron, transform(v, lock_at + out * 0.0125 * k, out, u, fwd), f)
        ham = [lock_at + out * 0.016 * k + u * 0.01 * length - fwd * 0.004 * k,
               lock_at + out * 0.017 * k + u * 0.045 * length - fwd * 0.013 * k,
               lock_at + out * 0.015 * k + u * 0.055 * length - fwd * 0.009 * k]
        mesh.add("musket_lock", "iron", iron, *tube(ham, 0.0032 * k, 6))
        s0, s1 = base + u * 0.68 * length + fwd * 0.012 * k, base + u * 0.12 * length + fwd * 0.03 * k
    else:
        # the bolt: the receiver behind the barrel, its handle turned down on the outer side
        mesh.add("musket_lock", "iron", iron, *tube([lock_at + back, lock_at + back + u * 0.11 * length], 0.0085 * k, 10))
        root = lock_at + back + u * 0.06 * length
        knob = root + out * 0.028 * k + fwd * 0.004 * k - u * 0.008 * length
        mesh.add("musket_lock", "iron", iron, *tube([root, knob], 0.0028 * k, 6))
        mesh.add("musket_lock", "iron", iron, *_placed_sphere(knob, 0.0062 * k))
        s0, s1 = base + u * 0.62 * length + fwd * 0.012 * k, base + u * 0.16 * length + fwd * 0.03 * k
    # the sling, from the band to the front of the butt, hanging a little forward
    path = [s0 + (s1 - s0) * t + fwd * 0.033 * math.sin(math.pi * t) for t in np.linspace(0, 1, 16)]
    _strap(mesh, "musket_sling", "leather", sling, path, out, 0.014 * k, 0.0025)
    if bayonet > 0:
        # the socket round the muzzle, its elbow out to the side, the triangular blade standing beside the barrel
        mesh.add("bayonet", "iron", "#9a9a9c", *tube([b1 - u * 0.05, b1 - u * 0.002], 0.0078 * k, 12))
        elbow = b1 - u * 0.004 + out * 0.012 * k
        mesh.add("bayonet", "iron", "#9a9a9c", *tube([b1 - u * 0.004 + out * 0.005 * k, elbow], 0.0035 * k, 6))
        blade = [elbow + u * (bayonet * t) for t in np.linspace(0, 1, 10)]
        mesh.add("bayonet_blade", "iron", "#b6b6b8", *tube(blade, np.linspace(0.0045, 0.0007, 10) * k, 3))
    return float(top[2] + bayonet)


def _hem_path(drape, instance):
    """The settled hem of a panel: its boundary edges that run across the bottom of the cut (flat x-wise, in the
    lowest third), chained and ordered by flat x; returns the vertex indices."""
    lo, hi = drape.panels[instance]
    tris = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
    edges = np.sort(np.concatenate([tris[:, [0, 1]], tris[:, [1, 2]], tris[:, [2, 0]]]), axis=1)
    uniq, count = np.unique(edges, axis=0, return_counts=True)
    rim = uniq[count == 1]
    flat = drape.flat
    y0, y1 = flat[lo:hi, 1].min(), flat[lo:hi, 1].max()
    d = flat[rim[:, 1]] - flat[rim[:, 0]]
    low = np.maximum(flat[rim[:, 0], 1], flat[rim[:, 1], 1]) < y0 + 0.33 * (y1 - y0)
    hem = rim[low & (np.abs(d[:, 0]) > 1.5 * np.abs(d[:, 1]))]
    verts = np.unique(hem)
    return verts[np.argsort(flat[verts, 0])]


def worn_hem(mesh, drape, pattern, colours, *, depth):
    """The leather tunic's hem, cut by hand and worn: an uneven lip of the tunic's own cloth, `depth` (m) at its longest,
    hanging from the settled hem of the front and the back and rounded off at each slit, where one tab ends."""
    normals = drape.vertex_normals()
    for piece in pattern["pieces"]:
        name = piece["id"]
        if name not in ("tunic::front", "tunic::back", "front", "back"):
            continue
        instance = next(k for k in drape.panels if k == name or k.startswith(name + "."))
        idx = _hem_path(drape, instance)
        if len(idx) < 4:
            continue
        # The hem end of each slit on the cutting table. The neck slit runs down from the top, not up from the hem.
        cuts = [board(m["pts"]) for m in piece.get("internal", []) if m.get("kind") == "cut" and len(m["pts"]) == 2
                for board in _board_maps(drape, piece, instance)]
        slits = np.array([a for a, b in cuts if b[1] > a[1]]).reshape(-1, 2)
        p, flat = drape.cloth[idx], drape.flat[idx]
        s = np.r_[0.0, np.cumsum(np.linalg.norm(np.diff(p, axis=0), axis=1))]
        n = normals[idx]
        n = n * np.sign((n * (p - p.mean(0)) * [1, 1, 0]).sum(1))[:, None]  # outward
        q = np.arange(0., s[-1], .002)
        top, out, at = (np.stack([np.interp(q, s, v[:, j]) for j in range(v.shape[1])], axis=1) for v in (p, n, flat))
        out /= np.maximum(np.linalg.norm(out, axis=1, keepdims=True), 1e-9)
        phase = 1.7 if name.endswith("back") else 0.
        ragged = .58 + .27*np.sin(TAU*q/.094+phase) + .12*np.sin(TAU*q/.043+2.1*phase+.8) + .03*np.sin(TAU*q/.017+phase)
        if len(slits):
            near = np.linalg.norm(at[:, None]-slits[None], axis=2).min(axis=1)
            ragged *= np.clip((near-.006)/.026, 0., 1.)**.5
        reach = depth*np.clip(ragged, 0., 1.)[:, None]
        rows = [top + [0., 0., .002] + out*.0016]
        rows += [top - [0., 0., 1.]*reach*v + out*(.0016+.04*reach*v) for v in (.33, .67, 1.)]
        cloth = piece["cut"]["material"]
        mesh.add("worn_hem", "leather" if "leather" in cloth else "cloth", colours[cloth], *loft(rows, closed=False))


def hand_tool(mesh, fig, *, side, kind, haft=0.24, back=0., thick=.009, wood="#8a5a33", iron="#55524e", tilt=0.35):
    """An axe or a hammer held in the hand on `side` (+1 the wearer's left), the head hanging `haft` below the hand and a
    little forward, `tilt` (radians) off the vertical, and `back` of the haft (radius `thick`) behind the grip. The head's
    vertices are not shared, so each ground face stays flat."""
    down = np.array([0.0, -math.sin(tilt), -math.cos(tilt)])
    grip = _hand(fig, side) + np.array([0.0, 0.0, 0.025])
    end = grip + down * haft
    out = np.array([float(side), 0.0, 0.0])
    fore = np.array([0.0, -math.cos(tilt), math.sin(tilt)])
    # The haft swells to a knob at its butt and stands a little proud of the head.
    u = np.linspace(0., 1., 15)
    butt, tip = grip - down*(back+.008), end + down*(.030 if kind == "hammer" else .034)
    mesh.add("tool_haft", "leather", wood, *tube(butt + np.outer(u, tip-butt) + np.outer(.05*thick*np.sin(TAU*u), fore),
                                                 thick*np.interp(u, [0., .03, .12, .35, 1.], [.8, 1.3, 1.12, .94, .90]), 12))
    if kind == "hammer":
        # A sledge's square block, its long axis across the haft, every edge ground off.
        rings = []
        for x, half in ((-.040, .0195), (-.033, .0245), (.033, .0245), (.040, .0195)):
            c = half-.0055
            rings.append([end + out*x + fore*a + down*(b+.004) for a, b in (
                (half, -c), (half, c), (c, half), (-c, half), (-half, c), (-half, -c), (-c, -half), (c, -half))])
        v, f = loft(rings, cap_start=True, cap_end=True)
        mesh.add("tool_head", "forged", iron, v[f].reshape(-1, 3), np.arange(3*len(f)).reshape(-1, 3))
    else:
        # A bearded axe: metres forward of the haft and down toward its end, counter-clockwise from the poll.
        blade = np.array(_bowed([((-.015, -.021), 0.), ((.015, -.019), .16), ((.062, -.058), -.15), ((.072, .040), .07),
                                 ((.015, .023), 0.), ((-.015, .023), 0.)]))
        _ground_blade(mesh, "tool_head", iron, blade, np.array([.034, -.004]), end, fore, down, out, .0042, .84)
        a = angles(10)
        eye = [end + np.outer(np.cos(a)*thick*1.36, fore) + np.outer(np.sin(a)*thick*1.30, out) + down*z for z in (-.021, .023)]
        v, f = loft(eye, cap_start=True, cap_end=True)
        mesh.add("tool_head", "forged", iron, v[f].reshape(-1, 3), np.arange(3*len(f)).reshape(-1, 3))


def _oval(path, across, wide, thick, sides=14):
    """A tube with an oval section along `path`: half-widths `wide` along `across` (square to the path) and `thick`."""
    path = np.asarray(path, dtype=np.float64)
    n = len(path)
    wide, thick = (np.broadcast_to(np.asarray(w, dtype=np.float64), (n,)) for w in (wide, thick))
    t = angles(sides)
    rings = []
    for p, along, w, h in zip(path, np.gradient(path, axis=0), wide, thick):
        along = along / np.linalg.norm(along)
        a = across - along * (across @ along)
        a /= np.linalg.norm(a)
        rings.append(p + w * np.cos(t)[:, None] * a + h * np.sin(t)[:, None] * np.cross(along, a))
    return loft(rings, closed=True, cap_start=True, cap_end=True)


def sabre(mesh, fig, *, waist, theta_hilt, theta_tip, z_tip, length, scabbard="#141414", mounts="#c9a24a",
          mount_kind="brass", hilt="#c9a24a", grip="#1a1a1a", slings="#a6161b", sling_width=.011, curve=0.085, drop=0.045,
          hem=None):
    """A light cavalry sabre in its scabbard, hung on two slings from the waist: the scabbard's throat in front of the
    hip at `theta_hilt`, `drop` below the waist, curving down to its tip at `theta_tip`, height `z_tip`, held clear of
    whatever is worn below it. It hangs flat against the wearer, so the curve and the hilt show from in front, the
    edge and the knuckle bow downward. The hilt: a ribbed black grip under a backstrap and a beaked pommel, a stirrup
    guard, a langet over the throat and a curled quillon. Two bands carry rings for the slings; a long shoe at the
    tip. `length` sizes the scabbard's section and the hilt (a 0.6 m sabre has a 0.12 m hilt). With the belt under a
    coat, the slings come out from below its `hem`."""
    z0 = waist - drop
    a, _ = fig.outer_point(z0, theta_hilt, 0.03)
    b, _ = fig.outer_point(z_tip, theta_tip, 0.03)
    chord = b - a
    span = float(np.linalg.norm(chord))
    out = np.r_[0.5 * (a + b)[:2] - fig.axis, 0.0]
    edge = np.cross(out, chord)  # square to the scabbard, along the wearer
    edge *= -np.sign(edge[2]) / np.linalg.norm(edge)
    path = np.array([a + chord * t + edge * curve * span * 4 * t * (1 - t) for t in np.linspace(0.0, 1.0, 26)])
    for _ in range(2):  # keep every point clear of the dressed surface beneath it, then smooth
        for i, p in enumerate(path):
            th = math.atan2(p[0] - fig.axis[0], -(p[1] - fig.axis[1]))
            q, d = fig.outer_point(float(p[2]), th, 0.018)
            need = float(np.linalg.norm(q[:2] - fig.axis))
            if float(np.linalg.norm(p[:2] - fig.axis)) < need:
                path[i, :2] = fig.axis + d[:2] * need
        path[1:-1] = (path[2:] + 2 * path[1:-1] + path[:-2]) / 4
    scale = length / 0.6
    wide, thick = np.linspace(0.0150, 0.0105, len(path)) * scale, np.linspace(0.0085, 0.0065, len(path)) * scale
    mesh.add("sabre_scabbard", "leather", scabbard, *_oval(path, edge, wide, thick))
    seg = np.cumsum(np.r_[0, np.linalg.norm(np.diff(path, axis=0), axis=1)])

    def at(s):
        return np.array([np.interp(s, seg, path[:, j]) for j in range(3)])

    # the throat locket, two suspension bands, the long shoe at the tip
    full = float(seg[-1])
    for s0, s1 in ((0.0, 0.15 * full), (0.245 * full, 0.275 * full), (0.545 * full, 0.575 * full), (0.84 * full, full)):
        s = np.linspace(s0, s1, 6)
        mesh.add("sabre_mounts", mount_kind, mounts, *_oval([at(x) for x in s], edge, np.interp(s, seg, wide) + 0.0018 * scale,
                                                            np.interp(s, seg, thick) + 0.0018 * scale))
    up_z = np.array([0.0, 0.0, 1.0])
    for i, s in enumerate((0.26 * full, 0.56 * full)):
        c = at(s)
        side = np.cross(at(s + 0.01 * full) - c, edge)
        side /= np.linalg.norm(side)
        ring_c = c - edge * 0.022 * scale
        loop = [ring_c + 0.008 * scale * (math.cos(t) * side + math.sin(t) * up_z) for t in np.linspace(0, TAU, 13)]
        mesh.add("sabre_mounts", mount_kind, mounts, *tube(loop, 0.0014 * scale, 6, cap=False))
        # its sling, from the waist above it down to the ring
        ring_top = ring_c + up_z * 0.008 * scale
        th = math.atan2(ring_top[0] - fig.axis[0], -(ring_top[1] - fig.axis[1])) + (0.1 if i else -0.05)
        hook, _ = fig.outer_point(waist + 0.005, th, 0.006) if hem is None else fig.outer_point(hem, th, 0.001)
        sag = [hook + (ring_top - hook) * t + np.array([0, -0.01, 0]) * math.sin(math.pi * t)
               for t in np.linspace(0, 1, 10)]
        _strap(mesh, "sabre_slings", "leather", slings, sag, np.array([1.0, 0.0, 0.0]), sling_width * scale, 0.002)
    # the hilt, rising from the throat on the scabbard's line, its pommel bending toward the knuckle bow
    up = (path[0] - path[1]) / np.linalg.norm(path[0] - path[1])
    fore = edge - up * (edge @ up)
    fore /= np.linalg.norm(fore)
    face = np.cross(fore, up)
    guard = path[0] + up * 0.006 * scale

    def on(f, u):  # f toward the knuckle bow, u up the grip, for a full-size hilt
        return guard + scale * (f * fore + u * up)
    grip_path = [on(0.010 * t * t, 0.100 * t) for t in np.linspace(0, 1, 12)]
    mesh.add("sabre_grip", "leather", grip, *_oval(grip_path, fore, 0.0125 * scale, 0.0100 * scale))
    for t in np.linspace(0.10, 0.90, 11):  # its ribs
        rib = [on(0.010 * t * t, 0.100 * t + dz) for dz in (-0.0014, 0.0014)]
        mesh.add("sabre_ribs", "leather", "#39373a", *_oval(rib, fore, 0.0135 * scale, 0.0110 * scale))
    mesh.add("sabre_hilt", mount_kind, hilt, *tube([p - fore * 0.0110 * scale for p in grip_path], 0.0046 * scale, 8))  # backstrap
    pommel = on(0.0085, 0.106)
    v, f = sphere(1.0, 8, 14)
    _place(mesh, "sabre_hilt", mount_kind, hilt, (v * np.array([0.0195, 0.0125, 0.0125]) * scale, f), pommel, fore, face, up)
    mesh.add("sabre_hilt", mount_kind, hilt, *_oval([on(x, 0.0) for x in np.linspace(-0.020, 0.048, 6)], up,
                                                    0.0050 * scale, 0.0115 * scale))  # the cross
    _place(mesh, "sabre_hilt", mount_kind, hilt, (v * np.array([0.0115, 0.0135, 0.0270]) * scale, f), guard, fore, face, up)  # langet
    t = np.linspace(0, 1, 20)[:, None]

    def curl(*corners):  # a cubic Bezier through hilt coordinates
        p = [on(*q) for q in corners]
        return (1-t)**3 * p[0] + 3*t*(1-t)**2 * p[1] + 3*t**2*(1-t) * p[2] + t**3 * p[3]
    mesh.add("sabre_hilt", mount_kind, hilt, *tube(curl((0.046, 0.0), (0.066, 0.040), (0.060, 0.098), (0.022, 0.108)),
                                                   0.0042 * scale, 8))  # the stirrup knuckle bow
    quillon = curl((-0.018, 0.0), (-0.034, 0.0), (-0.050, -0.008), (-0.047, 0.012))
    mesh.add("sabre_hilt", mount_kind, hilt, *tube(quillon, np.linspace(0.0048, 0.0034, 20) * scale, 8))
    mesh.add("sabre_hilt", mount_kind, hilt, *_placed_sphere(quillon[-1], 0.0056 * scale))
