"""Build the modelled pieces an outfit is worn with: hats and helmets, belts, sashes and pouches, boots, gaiters and
stockings, braid ornaments, medals, fur, a shirt or vest seen in an open jacket. They are solid shapes placed on the
settled drape of the outfit (its body and its cloth), not cloth draped by the solver; the site says so.

usage: python3 -I scripts/outfit-accessories.py OUTFIT SIZE PACKAGE_BASE OUT.json [COLOURS.json [GARMENT]]
GARMENT selects trim only, on a recording of a single piece of the outfit.
PACKAGE_BASE is a packed drape without its extension (public/exhibits/.../drape-<hash>). COLOURS.json maps each cloth
label to its colour (the stage's); with it, every applied piece is laid on its host as a smooth-edged layer. Prints a JSON summary
({"parts", "crown", "head"}) for the staging script: `crown` is the top of the tallest piece above the floor as a
fraction of the stature, `head` "smooth" when the figure wears a hat or helmet.
"""
import json
import math
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent / "accessories"))

import items as it  # noqa: E402
from figure import Figure  # noqa: E402
from geometry import Mesh  # noqa: E402
from package import Drape  # noqa: E402

STATURE = {"toddler-2y": 0.87, "child-5y": 1.10}
GOLD, BRASS, SILVER = "#d4b25c", "#c9a24a", "#c9cbd0"
BROWN, TAN, BLACK = "#3b2517", "#8c5d36", "#141414"


def zouave(m, f, size):
    w = f.waist_z
    # Both fronts of the older vest hang open over one continuous shirt front.
    if size == "child-5y":
        it.frills(m, f, "#f3f0e8", shirt=True, depth=.009, plain_collar=True, vest=True)
        top = it.fez(m, f, colour="#962120", height=0.158, taper=0.88, tassel="#7d141b")
        # The jacket hangs over the sash and belt; the box and the strap are outside it.
        inner, hold = it.under_jacket(m, f, ("shirt", "shirt_back", "vest_front", "vest_back"))
        sash = it.sash(m, inner, colour="#b8241f", centre=w - 0.005, width=0.075, hold=hold, over=(w + 0.002, 0.034))
        it.belt(m, inner, colour=BROWN, centre=w + 0.002, width=0.034, buckle="oval", plate=(0.07, 0.045), under=sash, hold=hold)
        seat = it.jacket_seat(f, w + 0.002, 0.034)
        it.pouch(m, f, colour=BROWN, centre=w + 0.002, theta=-0.65, size=(0.125, 0.042, 0.09), seat=seat)
        # The strap goes from the right shoulder to the left hip, where the bayonet hangs in its frog.
        it.cross_strap(m, f, colour=BROWN, from_side=-1, to_theta=0.8, to_z=w, width=0.02, seat=seat)
        it.scabbard(m, f, theta=.72, waist=w, length=0.34, leather=BROWN, metal=BRASS)
        # photo: the rifle-musket with its bayonet fixed, stood at the order in the right hand
        it.musket(m, f, side=-1, kind="musket", bayonet=0.13)
        it.shoes(m, f, colour=BLACK, hose="#19191c")
    else:
        top = it.fez(m, f, colour="#962120", height=0.124, taper=0.88)
        it.closed_vest(m, f, "#27436f")  # closed to the base of the neck, so no shirt shows
        inner, hold = it.under_jacket(m, f, ("vest",))
        sash = it.sash(m, inner, colour="#24395f", centre=w - 0.005, width=0.06, hold=hold, over=(w + 0.002, 0.028))
        it.belt(m, inner, colour=BROWN, centre=w + 0.002, width=0.028, buckle="oval", plate=(0.058, 0.038), under=sash, hold=hold)
        seat = it.jacket_seat(f, w + 0.002, 0.028)
        it.pouch(m, f, colour=TAN, centre=w - 0.012, theta=.9, size=(0.076, 0.034, 0.070), hung=.026, seat=seat)
        it.cross_strap(m, f, colour=TAN, from_side=-1, to_theta=.9, to_z=w, width=0.018, seat=seat)
        it.musket(m, f, side=-1, kind="musket", sling=TAN)  # photo: a rifle-musket in both hands
        it.shoes(m, f, colour=BLACK, hose="#eee8dc")
    return top


def zouave_turban(m, f, size):
    # The undershirt's cuffs stay up inside the jacket sleeves.
    top = it.turban_fez(m, f, fez_colour="#7a4234", turban="#1f2a52", spray="#e1bf3a")  # photo: brown cap, navy wrap
    it.zouave_waist(m, f)
    it.gaiters(m, f, colour="#ece8df")
    it.shoes(m, f, colour=BLACK, style="gaiter")
    return top


def hussar_dolman(m, f, size):
    w = f.waist_z
    # the belt is worn under the dolman: the slings show from just inside its front hem down
    fronts = [f.d.cloth[lo:hi, 2] for k, (lo, hi) in f.d.panels.items() if k.split("::")[-1].startswith("front.")]
    hem = min(float(z.min()) for z in fronts) + .002
    if size == "child-5y":
        top = it.shako(m, f, felt="#151515", trim=GOLD, height=0.145, flare=1.12, plume=["#dfbb55", "#19191b", "#c99b3c", "#19191b"])
        # photo: the sword belt is worn under the hip-length dolman; only its red slings show below the hem (a red
        # belt drawn over the dolman read as a sash the photo does not have)
        it.sabretache(m, f, colour="#a6161b", lace=GOLD, slings="#a6161b", centre=w+.017, straps=5, hem=hem)
        # photo: a brass-hilted sabre in a black scabbard, slung forward from the left hip across to the left knee
        it.sabre(m, f, waist=w, theta_hilt=-0.36, theta_tip=1.2, z_tip=f.knee_z - 0.055, length=0.66, drop=0.165, hem=hem)
        fur = it.FUR_COLOURS["brown fur"]
    else:
        top = it.shako(m, f, felt="#14697a", trim=SILVER, height=0.112, flare=1.10, rise=.034, band_colour=BLACK, emblem="trefoil",
                       stone="#0f7a5a", cockade=(.0185, .0235), tassels=(1, 1))
        # photo: a steel-hilted sabre on the left hip, its scabbard angled out and back
        it.sabre(m, f, waist=w, theta_hilt=0.22, theta_tip=1.35, z_tip=f.knee_z + 0.005, length=0.48, drop=0.11, hem=hem,
                 mounts=SILVER, mount_kind="silver", hilt=SILVER, slings="#241d18", sling_width=.0065)
        fur = "#141313"
    it.boots(m, f, colour=BLACK, top_z=f.knee_z - 0.01)
    # the pelisse worn slung over the left shoulder
    it.slung_pelisse(m, f, cloth="#141414" if size == "child-5y" else "#14697a", fur=fur,
                     braid=GOLD if size == "child-5y" else SILVER, younger=size == "toddler-2y", side=1)
    return top


def hussar_pelisse(m, f, size):
    w = f.waist_z
    if size == "child-5y":
        # The belt sits at the natural waist, so the skirt spreads below it from where its gold cords begin.
        belt = w + .030
        it.brocade(m, f, belt, GOLD)
        it.sabretache(m, f, colour="#a6161b", lace=GOLD, slings="#a6161b", centre=belt)
        # photo: a gold cord from the left shoulder across the chest to the right hip
        it.chest_cord(m, f, colour=GOLD, from_side=1, to_theta=-1.2, to_z=belt + .02, over_pile=.3, start=(1.05, f.neck_z - .004))
        # a brown fur collar rising to the ears and a broad fur band down the left front edge to the hem
        it.fur_collar(m, f, it.FUR_COLOURS["brown fur"], grizzle=.8)
        it.fur_band(m, f, it.FUR_COLOURS["brown fur"], theta=(.24, .44), z_top=f.neck_z-.022, z_bot=w-.09, width=.035,
                    grizzle=.8)
    else:
        # the fronts are edged in dark fur too (the pattern's applied fur carries the edges)
        it.fur_collar(m, f, it.FUR_COLOURS["dark brown fur"])
    it.shoes(m, f, colour=BLACK, hose="#212022")
    return None


def prussian(m, f, size):
    w = f.waist_z
    if size == "child-5y":
        top = it.jaeger_shako(m, f, felt="#182a23", band_colour=BLACK, piping="#b3171d", height=.112)
        edge = it.belt(m, f, colour="#442813", centre=w + 0.015, width=0.038, metal="#a8925c", lift=0.003, welt="#5c3b22")
        it.pouch(m, f, colour="#4a2a14", centre=w + 0.015, theta=0.82, size=(0.088, 0.042, 0.078), belt_edge=edge)
        it.boots(m, f, colour=BLACK, top_z=f.knee_z + 0.02)
    else:
        top = it.pickelhaube(m, f, leather="#141414", brass=BRASS)
        it.belt(m, f, colour="#38200f", centre=w + 0.01, width=0.032, metal="#a8925c", lift=0.003, welt="#4d301b")
        it.shoes(m, f, colour=BLACK, hose="#212022")
    # photo: each holds a bolt carbine at the order in the right hand, its muzzle just above the hand
    it.musket(m, f, side=-1, kind="carbine", wood="#7a4526", reach=0.05)
    return top


def parade_trim(m, f, size, *, general):
    """The belt, shoulder pieces and cords have their own cuts on the tunic sheet."""
    s = 1.0 if size == "child-5y" else 0.8
    it.parade_belt(m, f, silver=general)
    if general:
        it.aiguillette(m, f, colour=GOLD, side=-1)
        it.general_boards(m, f, gold=GOLD, silver=SILVER, underlay="#b3171d", scale=s)
    else:
        it.bullion_epaulettes(m, f, field="#b3171d", metal=GOLD, fringe=GOLD, scale=s)
        it.aiguillette(m, f, colour=GOLD, side=-1)
    return s


def generals(m, f, size):
    s = parade_trim(m, f, size, general=True)
    # The gold cross hangs in the collar's opening, the blue one from its foot, and the bar of medals begins beside them.
    # Its medals cover the second button of the inside row, and its ribbons stay below the first.
    chest = f.neck_z - .070 * s
    neck = f.neck_z - .042 * s
    it.medal(m, f, "cross", "cross", ["#3d2a12", GOLD], z=neck, theta=0., size=.0145*s)
    it.medal(m, f, "pour_le_merite", "cross", ["#3558a8", GOLD], z=neck-.032*s, theta=0., size=.0225*s)
    white, navy, yellow = "#eeeae0", "#23304f", "#e3b23c"
    it.medal(m, f, "ribbon_bar", "ribbons", [
        [(white, .1), ("#1a1a1a", .6), (white, .12), ("#a8873c", .18)],
        [(white, .24), ("#2f4fa8", .3), (white, .1), ("#8fa8dc", .36)],
        [("#b3202c", .46), (white, .24), ("#4a2c5e", .3)],
        [("#e09a24", .7), (navy, .3)],
        [(navy, .14), (white, .1), ("#7a1f2b", .1), (yellow, .46), (white, .08), ("#2c4a34", .12)],
    ], z=neck-.0215*s, theta=.52, size=.070*s)
    it.medal(m, f, "breast_star", "star", [SILVER, "#7a1f2b"], z=chest-.064*s, theta=.95, size=.029*s)
    it.medal(m, f, "iron_cross", "cross", ["#151515"], z=chest-.119*s, theta=.87, size=.018*s)
    it.shoes(m, f, colour=BLACK, hose="#212022")
    return None


def dress_tunic(m, f, size):
    s = parade_trim(m, f, size, general=False)
    if size == "child-5y":
        it.medal(m, f, "medal", "medal", [GOLD, "#c4262d", "#e2b233"], z=f.neck_z - 0.1 * s, theta=.77, size=0.024 * s)
    it.shoes(m, f, colour=BLACK, hose="#212022")
    return None


def landsknecht(m, f, size):
    # From the centre front round by the wearer's left: yellow slashed over red, red and black over yellow, with black
    # meeting yellow at the front.
    yellow, black, red = "#dba51f", "#14151a", "#74111b"
    segments = [yellow, red, black, yellow, black, red, yellow, black]
    under = {yellow: "#a5182a", black: "#dfa91f", red: "#dfa91f"}
    top = it.tellerbarett(m, f, segments=segments, puffs=[under[c] for c in segments],
                          ring_colour="#151515", band_colour="#151515",
                          plumes=["#e6b92c", "#dc3526"], radius=.16, depth=.25)
    it.stockings(m, f, colours=["#22357c", "#c8923f"], z_hi=f.knee_z + 0.03, stripes=12, foot=True)
    it.garters(m, f)
    it.shoes(m, f, colour=BLACK, style="open")
    # The shirt shows as a narrow standing edge inside the doublet.
    it.frills(m, f, "#f3f0e8", shirt=True, depth=.014, wrist_frill=.022, plain_collar=True)
    it.halberd(m, f, side=-1, wood="#43261a", iron="#77787b")  # held upright in the right hand
    # photo: the yellow lining puffs out between the hose's panes
    it.pane_puffs(m, f.d, "#e8c050", prefix="hose::")
    return top


def renaissance(m, f, size):
    # photo: a big soft beret worn on the back of the head, the band framing the face, the crown fanned out behind
    top = it.beret(m, f, crown="#1c3570", band_colour="#1c5842", piping="#e0677f", puffs="#e0677f", tilt=0.96,
                   radius=.19, height=.056)
    it.dress_waist(m, f, colour="#e0677f")
    it.frills(m, f, "#e0677f", collar=False, cuff=.015)
    # photo: a side drum on a black strap from the right shoulder, at the left hip
    it.drum(m, f, side=1, z=f.waist_z - .134, radius=.082, depth=.122,
            shell=["#5e2a1a", "#8f5f1f", "#6b3420", "#8a4a26", "#54201c", "#7a4a1c"], hoop="#2a1d14")
    it.shoes(m, f, colour="#3b2a20", style="strap", hose="#f2e8d7")
    return top


def viking(m, f, size):
    w = f.waist_z
    if size == "child-5y":
        # The helmet comes down to the brows, with big horns. One whole bear pelt lies over the right shoulder: its
        # head ends the front corner above the belt, and the rest hangs behind the arms to the ankles.
        top = it.viking_helmet(m, f, dome="#4e3220", metal="#55514d", horn="#b79c74", depth=0.47, horns=1.12)
        # Dark brown with golden tips (#5b4330 rendered a ruddy blanket brown).
        it.fur_cloak(m, f, "cloak", "#3f3122", cape_drop=0.22, back_lo=f.ankle_z + 0.04, front_lo=w + .055,
                     pile=0.045)
        it.hand_tool(m, f, side=-1, kind="axe", haft=0.24, back=0.06, thick=0.0118, wood="#6d452b", iron="#4d4a47", tilt=0.3)
        it.belt(m, f, colour="#2a1b12", centre=w + 0.006, width=0.056, buckle="star", metal="#8b867c", lift=0.012,
                welt="#1f130c")
        it.bracer(m, f, colour="#6d6961", side=-1)  # on the right forearm, the axe hand
        it.bear_mask(m, f, w + .115, -.40, "#3f3122", "#463624")
    else:
        # The younger tunic has no belt to carry suspended accessories.
        # photo: a gunmetal dome with a copper-brown crest and band
        top = it.viking_helmet(m, f, dome="#66645f", metal="#76563a", horn="#b79c74", depth=0.45, horns=1.08, steel=True)
        it.pelt(m, f, colour="#8a7b62", head_colour="#6f6049", saddle="#4a4033")
        it.round_shield(m, f, side=1, radius=0.13, wood="#a27a55", rim="#6b6762", boss="#7d7973")
        it.hand_tool(m, f, side=-1, kind="hammer", haft=0.115, back=0.022, thick=0.0088, wood="#6d452b", iron="#4a4743")
    it.shoes(m, f, colour="#3a2617", style="hide")
    return top


def TAU_M(a):
    return 2 * math.pi - a


# The underlay seen through each slashed piece (the right and left cloth of a pair cut in two): from the patterns'
# underlay pieces and the photos.
SLASH_UNDERLAYS = {
    "landsknecht": {"doublet::front": ("#e2bd45", "#cbb892"), "doublet::sleeve_lower": ("#e2bd45", "#efe7d2")},
    "renaissance-dress": {"dress::stomacher": "#e88da0", "dress::sleeve_lower": "#e88da0"},
}

OUTFITS = {"zouave": zouave, "zouave-turban": zouave_turban, "hussar-dolman": hussar_dolman,
           "hussar-pelisse": hussar_pelisse, "prussian-tunic": prussian, "generals-tunic": generals,
           "dress-tunic": dress_tunic, "landsknecht": landsknecht, "renaissance-dress": renaissance, "viking": viking}


def main():
    if len(sys.argv) not in (5, 6, 7):
        raise SystemExit(__doc__)
    outfit, size, base, out = sys.argv[1:5]
    colours = {}
    garment = sys.argv[6] if len(sys.argv) == 7 else None
    if len(sys.argv) >= 6:
        try:
            colours = json.loads(Path(sys.argv[5]).read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as e:
            raise SystemExit(f"cannot read the cloth colours {sys.argv[5]}: {e}") from e
    if (outfit not in OUTFITS and outfit != "shirt") or size not in STATURE:
        raise SystemExit(f"unknown outfit or size: {outfit} {size}")
    drape = Drape(base)
    fig = Figure(drape, STATURE[size])
    mesh = Mesh()
    top = None if garment or outfit == "shirt" else OUTFITS[outfit](mesh, fig, size)
    # The closed pelisse has one exposed facing over the braid. The two
    # flat allowances underneath would cover the entire row of fasteners.
    covered = []
    if not garment and outfit == "hussar-pelisse" and size == "child-5y":
        covered = [i for i, p in enumerate(drape.patches)
                   if "fur" in p["cloth"] and "::front." in p["instance"]]
    under = SLASH_UNDERLAYS.get(outfit) if garment in (None, "doublet", "dress") else None
    pattern = None
    if garment or under or outfit in ("viking", "prussian-tunic", "zouave-turban", "shirt", "hussar-pelisse") or colours:
        try:
            pattern = json.loads(Path(base + "-pattern.json").read_text(encoding="utf-8"))
        except (OSError, json.JSONDecodeError) as e:
            raise SystemExit(f"cannot read the packed pattern {base}-pattern.json: {e}") from e
    it.applied_fur(mesh, drape, covered=covered, pattern=pattern)
    if garment == "tunic" and outfit in ("dress-tunic", "generals-tunic"):
        parade_trim(mesh, fig, size, general=outfit == "generals-tunic")
    if outfit == "shirt" or garment == "shirt":
        it.cotton_shirt(mesh, fig, pattern)
    if outfit == "zouave" and garment == "vest" and size == "child-5y":
        it.zouave_buttonholes(mesh, drape, pattern)
        front = next(p for p in pattern["pieces"] if p["id"] == "front")
        it.placket_buttons(mesh, drape, front, brass=True)
    if outfit == "viking" and garment in (None, "tunic"):
        it.lacing(mesh, drape, pattern, colours.get("dark brown wool", "#2c2119"))
        # The leather tunic's worn hem hangs in four rounded tabs over the long undertunic.
        it.worn_hem(mesh, drape, pattern, colours, depth=.020 if size == "child-5y" else .014)
    if outfit == "zouave-turban" and garment in (None, "jacket"):
        it.zouave_buttonholes(mesh, drape, pattern)
    if outfit == "prussian-tunic" and garment in (None, "tunic"):
        it.prussian_facings(mesh, drape, pattern, colours)
    if under:
        it.slashes(mesh, drape, pattern, under)
        if outfit == "landsknecht":
            it.doublet_loops(mesh, drape, pattern)
            it.pane_puffs(mesh, drape, "#e8c050", prefix=("doublet::sleeve.", "sleeve."), part="sleeve_puffs")
        if outfit == "renaissance-dress":
            it.dress_fastening(mesh, drape, pattern)
            if colours:
                it.sleeve_panes(mesh, drape, pattern, colours)
    if colours:
        trims = colours.pop("__trims", {})
        covered.extend(it.applied_overlays(mesh, drape, colours))
        it.applied_decor(mesh, drape, pattern, trims)
        lace = {"ground": "#b98f3c", "leaves": "#e3dcc4"} if outfit == "dress-tunic" else {}
        it.embroidery(mesh, drape, pattern, trims.get("embroidery", "#d9b45a"), **lace)
        # SolverDrape carries the raised soutache tubes on the actual faces throughout the replay.
    parts = mesh.document()
    doc = {"schema": "ftx-outfit-accessories/1", "units": "m",
           "frame": "the packed drape's (z up, the wearer facing -y)",
           "basis": "modelled solid shapes placed on the settled drape; not draped by the cloth solver",
           "coveredPatches": covered, "parts": parts}
    Path(out).write_text(json.dumps(doc, separators=(",", ":")), encoding="utf-8")
    tall = fig.top - fig.floor
    crown = None if top is None else round((top - fig.floor) / tall, 3)
    print(json.dumps({"parts": len(parts), "crown": crown, "head": "smooth" if top is not None else None}))


if __name__ == "__main__":
    main()
