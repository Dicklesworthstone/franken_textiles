"""Check the display geometry against the actual packed chart forms.

Run with python3 -m unittest discover -s scripts/accessories from showcase.
"""
import json
from pathlib import Path
import unittest

import numpy as np

from figure import Figure
from geometry import Mesh, TAU, angles
from items import (_draw_in, _inside, _strip_faces, aiguillette, applied_fur, beret, boots, bow, bullion_epaulettes, closed_vest, cotton_shirt, dress_fastening, dress_waist, drum, embroidery,
                   frills, gaiters, general_boards, lacing, medal, parade_belt, pelt,
                   prussian_facings, sash, shoes, slung_pelisse, waistband, zouave_buttonholes, zouave_waist,
                   jaeger_shako, pickelhaube, shako, slashes, stage_egg, tellerbarett, turban_fez,
                   _clip_strip, _egg_band, _map_flat, _piece_to_board, _sections)
from package import Drape


SITE = Path(__file__).resolve().parents[2]
ENSEMBLES = json.loads((SITE / "components/wardrobe/outfit-ensembles.json").read_text())


def crosses(a, b):
    """Transverse triangle crossings only. Test both sets of edges against
    the opposite faces, independently of the generator's section probes."""
    def pierces(edges, faces):
        p, q, r = faces.transpose(1, 0, 2)
        direction = np.roll(edges, -1, axis=1)-edges
        along = edges-p[:, None]
        u, v = (q-p)[:, None], (r-p)[:, None]
        h, k = np.cross(direction, v), np.cross(along, u)
        det = (u*h).sum(2)
        det = np.where(np.abs(det) > 1e-18, det, np.nan)
        x, y = (along*h).sum(2)/det, (direction*k).sum(2)/det
        t = (v*k).sum(2)/det
        return ((x>=0) & (y>=0) & (x+y<=1) & (t>0) & (t<1)).any()

    lo, hi = b.min(1), b.max(1)
    keep = ((lo <= a.max((0, 1))) & (hi >= a.min((0, 1)))).all(1)
    b, lo, hi = b[keep], lo[keep], hi[keep]
    for start in range(0, len(a), 128):
        part = a[start:start+128]
        i, j = np.where(((part.min(1)[:, None]<=hi) & (part.max(1)[:, None]>=lo)).all(2))
        if len(i) and (pierces(part[i], b[j]) or pierces(b[j], part[i])):
            return True
    return False


def part_faces(part):
    return np.array(part["positions"]).reshape(-1, 3)[np.array(part["indices"]).reshape(-1, 3)]


def garment_faces(drape, garment):
    """The recorded faces of one garment's body panels, without its sleeves."""
    first = drape.faces[:, 0]
    spans = [span for k, span in drape.panels.items() if k.startswith(garment+"::") and "sleeve" not in k]
    return drape.cloth[drape.faces[np.any([(first >= lo) & (first < hi) for lo, hi in spans], axis=0)]]


def room_between(fig, inner, outer, points):
    """The least distance from the `inner` cloth out to the `outer` one near each point, along rays from the trunk's
    axis: negative where the outer cloth lies inside, infinite where either is missing."""
    level = np.rint(points[:, 2]*500).astype(int)
    ray = np.rint(np.mod(np.arctan2(points[:, 0]-fig.axis[0], fig.axis[1]-points[:, 1]), TAU)/TAU*96).astype(int) % 96
    room = np.empty(len(points))
    for z in np.unique(level):
        a, b = (np.vstack([_sections(fig, tris, (z+k)/500+1e-6) for k in (-2, -1, 0, 1, 2)]) for tris in (inner, outer))
        most, least = np.where(np.isnan(a), -np.inf, a).max(0, initial=-np.inf), np.where(np.isnan(b), np.inf, b).min(0, initial=np.inf)
        most = np.maximum(most, np.maximum(np.roll(most, 1), np.roll(most, -1)))
        least = np.minimum(least, np.minimum(np.roll(least, 1), np.roll(least, -1)))
        room[level == z] = (least-most)[ray[level == z]]
    return room


class CostumeFit(unittest.TestCase):
    def test_local_triangle_cannot_address_another_strip(self):
        mesh = Mesh()
        vertices = [[0, 0, 0], [1, 0, 0], [0, 1, 0]]
        mesh.add("stripe", "cloth", "#fff", vertices, [[0, 1, 2]])
        for index in (-1, .75, 3):
            with self.assertRaisesRegex(ValueError, "invalid local face"):
                mesh.add("stripe", "cloth", "#fff", vertices, [[0, 1, index]])

    def test_packed_trim_keeps_the_smallest_triangle_but_rejects_a_lost_part(self):
        mesh = Mesh()
        mesh.add("fold", "cloth", "#fff", [[0, 0, 0], [.0001, 0, 0], [0, .0001, 0], [0, .00004, 0]],
                 [[0, 2, 1], [0, 1, 3]])
        self.assertEqual(mesh.document()[0]["indices"], [0, 2, 1])
        mesh.add("lost", "cloth", "#fff", [[0, 0, 0], [.0001, 0, 0], [.0002, .00004, 0]], [[0, 1, 2]])
        with self.assertRaisesRegex(ValueError, "lost"):
            mesh.document()

    def test_packed_hat_details_survive_rounding(self):
        for outfit in ("hussar-dolman", "prussian-tunic"):
            for entry in ENSEMBLES[outfit].values():
                path = str(SITE / "public")+entry["accessories"]
                for part in json.loads(Path(path).read_text())["parts"]:
                    if not part["id"].startswith(("helmet_", "shako_")):
                        continue
                    points = np.array(part["positions"]).reshape(-1, 3)
                    a, b, c = points[np.array(part["indices"]).reshape(-1, 3)].transpose(1, 0, 2)
                    self.assertGreater(np.linalg.norm(np.cross(b-a, c-a), axis=1).min(), 1e-13, part["id"])

    def test_prussian_plates_follow_the_marked_size_and_crown(self):
        for size, entry in ENSEMBLES["prussian-tunic"].items():
            older = size == "child-5y"
            fig = Figure(Drape(str(SITE / "public")+entry["source"]), 1.1 if older else .87)
            m = Mesh()
            # The display spreads the 110 × 60 mm relief over the crown with
            # different horizontal and vertical scales for the two hats.
            if older:
                jaeger_shako(m, fig, felt="#173", band_colour="#111", piping="#911", height=.112)
                crown, plate = "shako_body", "shako_eagle"
                width, height, bottom = .110*1.08, .060*1.12, .056-.030*1.12
            else:
                pickelhaube(m, fig, leather="#111", brass="#fb0")
                crown, plate = "helmet_skull", "helmet_eagle"
                width, height, bottom = .110*.96, .060*.90, .051-.030*.90
                strap = m.parts["helmet_chin_strap"]["v"]
                self.assertEqual(len(strap), 2)
                for side in strap:
                    np.testing.assert_allclose(side.reshape(5, -1, 3)[2, :, 2]-side.reshape(5, -1, 3)[1, :, 2], .015)
            relief = np.vstack(m.parts[plate]["v"])
            packed = json.loads(Path(str(SITE/"public")+entry["accessories"]).read_text())["parts"]
            self.assertEqual(next(p for p in packed if p["id"] == plate)["positions"],
                             next(p for p in m.document() if p["id"] == plate)["positions"])
            np.testing.assert_allclose(np.ptp(relief[:, [0, 2]], axis=0), [width, height], atol=.001)
            rings = m.parts[crown]["v"][0][:-1].reshape(-1, 96, 3)
            self.assertAlmostEqual(relief[:, 2].min()-rings[0, 0, 2], bottom, delta=.0005)
            # Both wing tips must turn towards the temples with the crown.
            for sign in (-1, 1):
                edge = relief[(relief[:, 0]-rings[0, 0, 0])*sign > .45*width]
                self.assertGreater(edge[:, 1].min()-relief[:, 1].min(), .007)

    def test_headwear_cords_stay_outside_the_crown(self):
        for size, entry in ENSEMBLES["hussar-dolman"].items():
            older = size == "child-5y"
            fig = Figure(Drape(str(SITE / "public")+entry["source"]), 1.1 if older else .87)
            height, flare = (.145, 1.12) if older else (.112, 1.10)
            m = Mesh()
            shako(m, fig, felt="#111", trim="#fc0", height=height, flare=flare)
            centre, base, z = _egg_band(fig, .52, .004)
            self.assertEqual(len(m.parts["shako_swag"]["v"]), 3)
            for cord in m.parts["shako_swag"]["v"]:
                x, y = (cord[:, :2]-centre).T
                r = np.interp(np.arctan2(x, -y), angles(len(base)), base, period=TAU)
                clearance = np.hypot(x, y)-r*(1+(flare-1)*(cord[:, 2]-z)/height)
                self.assertGreater(clearance.min(), .001)
                self.assertLess(clearance.max(), .0135)
        entry = ENSEMBLES["zouave-turban"]["toddler-2y"]
        fig, m = Figure(Drape(str(SITE / "public")+entry["source"]), .87), Mesh()
        turban_fez(m, fig, fez_colour="#900", turban="#123", spray="#fc0")
        self.assertEqual(len(m.parts["fez_spray"]["v"]), 6)
        spray = np.vstack(m.parts["fez_spray"]["v"])
        wrap = np.vstack(m.parts["turban"]["v"])
        # The cap leans back, so its cordwork clears the wrap along the cap's own axis: the normal of its open edge.
        fez = m.parts["fez"]["v"][0]
        edge = fez[:96] - fez[:96].mean(0)
        axis = np.linalg.svd(edge)[2][2]
        axis *= np.sign(axis[2])
        self.assertGreater(axis[1], .3)
        self.assertGreater((spray @ axis).min(), (wrap[np.abs(wrap[:, 0]-fig.axis[0])<.036] @ axis).max())
        self.assertLess((spray @ axis).max(), (fez @ axis).max())

    def test_slashed_crowns_meet_their_linings(self):
        data = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        dress = data["renaissance-dress"]["toddler-2y"]["dress"]["drape"]
        for older, entry in [(False, dress), (True, ENSEMBLES["landsknecht"]["child-5y"])]:
            fig, m = Figure(Drape(str(SITE / "public")+entry["source"]), 1.1 if older else .87), Mesh()
            if older:
                tellerbarett(m, fig, segments=["#000"]*8, puffs=["#fff"]*2, ring_colour="#000",
                             band_colour="#000", plumes=["#fd0", "#f00"], depth=.42)
            else:
                beret(m, fig, crown="#123", band_colour="#456", piping="#789", puffs="#fff")
            centre, axes = stage_egg(fig)
            for name in ([f"bonnet_top_{k}" for k in range(8)] if older else ["beret_crown"]):
                shell = m.parts[name]["v"]
                lining = m.parts[name+"_lining"]["v"]
                self.assertEqual(len(lining), 2 if older else 10)
                for j, panel in enumerate(lining):
                    # Every station on both lips must meet the lining, including the slit tips.
                    for half, side, lip in [(2*j, 0, -1), (2*j+1, -1, 0)]:
                        cloth = shell[half].reshape(-1, 7, 3)[:, lip]
                        edge = panel.reshape(-1, 7, 3)[:, side]
                        gaps = np.linalg.norm(cloth[:, None]-edge, axis=2).min(0)
                        self.assertLess(gaps.max(), 1e-9)
                        if not older:
                            # Use the uninterrupted meridian at the same stations.
                            # The opened lips themselves take a longer path.
                            ray = shell[half].reshape(-1, 7, 3)[:, 0 if lip == -1 else -1]
                            distance = np.r_[0., np.cumsum(np.linalg.norm(np.diff(ray, axis=0), axis=1))]
                            tips = np.linalg.norm(cloth[:, None]-edge[[0, -1]], axis=2).argmin(0)
                            np.testing.assert_allclose(distance[[*tips, -1]], [.096, .136, .145], atol=.00025)
                for part in (m.parts[name], m.parts[name+"_lining"]):
                    tri = np.vstack(part["v"])[np.vstack(part["f"])]
                    probes = np.concatenate([tri, (tri+np.roll(tri, 1, axis=1))/2, tri.mean(1, keepdims=True)], axis=1)
                    self.assertGreater(np.linalg.norm((probes-centre)/axes, axis=2).min(), 1.)

    def test_shirt_bands_enclose_both_wrists_and_join_the_yoke(self):
        for name in ("zouave", "zouave-turban", "landsknecht"):
            for size, entry in ENSEMBLES[name].items():
                with self.subTest(name=name, size=size):
                    d = Drape(str(SITE / "public")+entry["source"])
                    older = size == "child-5y"
                    fig, m = Figure(d, 1.1 if older else .87), Mesh()
                    frills(m, fig, "#fff", shirt=True, collar=older or name=="zouave", depth=.014 if name=="landsknecht" else .009,
                           wrist_frill=.022 if name=="landsknecht" else None, plain_collar=True, vest=name=="zouave" and older)
                    self.assertEqual(len(m.parts["shirt_buttons"]["v"]), 2)
                    if older or name == "zouave":
                        gathers = m.parts["gathered_frill"]["v"]
                        self.assertEqual(len(gathers), 3 if name=="landsknecht" else 1)
                        np.testing.assert_allclose(gathers[0][:65], m.parts["shirt"]["v"][0][-65:])
                    tri = d.body[d.body_faces]
                    points = np.vstack([d.body, ((tri+np.roll(tri, 1, axis=1))/2).reshape(-1, 3)])
                    for v in m.parts["shirt_band"]["v"]:
                        rings = v.reshape(-1, 40, 3)
                        lo, hi = rings[0], rings[-1]
                        height = .024 if older else .019
                        normal = np.cross(lo[10]-lo[0], lo[20]-lo[0])
                        normal /= np.linalg.norm(normal)
                        np.testing.assert_allclose((hi-lo)@normal, height)
                        delta = points-lo.mean(0)
                        h = delta@normal
                        near = (h>=0)&(h<=height)&(np.linalg.norm(delta, axis=1)<.06)
                        self.assertGreater(near.sum(), 80)
                        for a, b in zip(rings, rings[1:]):
                            slab = points[near & (h >= (a[0]-lo[0])@normal) & (h <= (b[0]-lo[0])@normal)]
                            for row in (a, b):
                                sides = np.cross(normal, np.roll(row, -1, axis=0)-row)
                                self.assertTrue(np.all(np.einsum("ijk,jk->ij", slab[:, None]-row, sides) > 0))

    def test_packed_wrist_waist_and_shoulder_trim_clears_the_recording(self):
        singles = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        for name in ("zouave", "zouave-turban", "landsknecht"):
            for size, outfit in ENSEMBLES[name].items():
                shirt = singles[name][size].get("shirt", {}).get("drape")
                for entry in (outfit, shirt):
                    if entry is None:
                        continue
                    d = Drape(str(SITE / "public")+entry["source"])
                    doc = json.loads(Path(str(SITE / "public")+entry["accessories"]).read_text())
                    parts = {p["id"]: p for p in doc["parts"]}
                    # The studio draws the linen form inset 2.5 mm along
                    # area-weighted normals. Check the retained neck separately
                    # from the sewn outer layer and the wrist underneath it.
                    body = d.body[d.body_faces]
                    a, b, c = body.transpose(1, 0, 2)
                    face = np.cross(b-a, c-a)
                    normal = np.zeros_like(d.body)
                    for corner in d.body_faces.T:
                        np.add.at(normal, corner, face)
                    normal /= np.maximum(np.linalg.norm(normal, axis=1, keepdims=True), 1e-20)
                    neck = Figure(d, 1.10 if size == "child-5y" else .87).neck_z
                    retained = d.body_faces[body[:, :, 2].max(1) <= neck+.004]
                    form = (d.body-.0025*normal)[retained]
                    names = {"shirt_band", "shirt_turn", "shirt_buttons"}
                    if entry is shirt and "wrist_band.R" in d.panels:
                        # Folded bands are part of the solver mesh. Only the
                        # buttons, binding, facing and frills are applied.
                        self.assertNotIn("shirt_band", parts)
                        names = {"shirt_buttons", "button_thread"}
                        if name == "zouave-turban":
                            names.update({"neck_binding", "back_slit", "back_facing"})
                        else:
                            names.update({"placket_buttons", "placket_thread", "buttonholes", "buttonhole_stitches"})
                            if size == "child-5y":
                                names.update({"collar_frill", "collar_turn"})
                    if name == "landsknecht":
                        names.update({"gathered_frill", "frill_edge"})
                    if entry is outfit:
                        if name == "zouave-turban" or name == "zouave" and size == "toddler-2y":
                            # The undershirt's cuffs stay up inside the jacket sleeves;
                            # the younger Zouave's vest is closed to the neck over no shirt.
                            self.assertFalse(names & parts.keys())
                            names = set()
                        if name == "zouave-turban":
                            names.add("sash")
                        if name == "zouave":
                            names.update({"cross_strap", "strap_binding"})
                            if size == "child-5y":
                                names.update({"collar_frill", "collar_turn", "vest_back"})
                        if size == "child-5y":
                            names.update({"neck_binding", "shirt", "gathered_frill", "frill_edge"})
                    for key in sorted(names):
                        with self.subTest(name=name, size=size, solo=entry is shirt, part=key):
                            p = parts[key]
                            triangles = np.array(p["positions"]).reshape(-1, 3)[np.array(p["indices"]).reshape(-1, 3)]
                            self.assertFalse(crosses(triangles, d.cloth[d.faces]))
                            if key in ("gathered_frill", "frill_edge", "neck_binding", "shirt",
                                       "collar_frill", "collar_turn", "vest_back"):
                                self.assertFalse(crosses(triangles, form))
                            if key.startswith(("shirt_", "strap_")) or key == "cross_strap" or entry is shirt:
                                self.assertFalse(crosses(triangles, d.body[d.body_faces]))

    def test_younger_vest_closes_to_the_neck_without_piercing_the_jacket(self):
        entry = ENSEMBLES["zouave"]["toddler-2y"]
        d = Drape(str(SITE/"public")+entry["source"])
        fig, m = Figure(d, .87), Mesh()
        closed_vest(m, fig, "#27436f")
        parts = {p["id"]: p for p in json.loads(Path(str(SITE/"public")+entry["accessories"]).read_text())["parts"]}
        jacket = garment_faces(d, "jacket")
        for p in m.document():
            self.assertEqual(parts[p["id"]], p)
            self.assertFalse(crosses(part_faces(p), jacket), p["id"])
        self.assertNotIn("shirt", parts)
        # Three rows down each front, 4 mm across the cloth, and one round the neck.
        rows = [v.reshape(-1, 7, 3) for v in m.parts["vest_braid"]["v"]]
        self.assertEqual(len(rows), 7)
        for strip in rows:
            np.testing.assert_allclose(np.linalg.norm(strip[:, -1]-strip[:, 0], axis=1), .004, atol=2e-4)
        cut = json.loads(Path(str(SITE/"public")+json.loads((SITE/"components/wardrobe/outfit-data.json").read_text())
                              ["zouave"]["toddler-2y"]["vest"]["drape"]["source"]+"-pattern.json").read_text())
        front = next(p for p in cut["pieces"] if p["id"] == "front")
        top = m.parts["vest"]["v"][0].reshape(-1, 97, 3)[-1]
        self.assertAlmostEqual((top[48, 2]-fig.waist_z)*1000, front["vertices"]["cfn"][1], places=2)

    def test_zouave_jacket_hangs_over_the_sash_and_belt(self):
        for size, entry in ENSEMBLES["zouave"].items():
            d = Drape(str(SITE/"public")+entry["source"])
            fig = Figure(d, 1.1 if size == "child-5y" else .87)
            parts = {p["id"]: p for p in json.loads(Path(str(SITE/"public")+entry["accessories"]).read_text())["parts"]}
            jacket, trousers = garment_faces(d, "jacket"), garment_faces(d, "trousers")
            # A settled hem can lie against the trousers, or inside them. A sash and belt need 6 mm: with less than 5
            # between the two cloths they cover the hem, and everywhere else they stay under the jacket.
            for name in ("sash", "belt", "belt_welting", "belt_plate"):
                with self.subTest(size=size, under=name):
                    faces = part_faces(parts[name])
                    clear = room_between(fig, trousers, jacket, faces.mean(1)) > .005
                    self.assertGreater(clear.mean(), .6)
                    self.assertFalse(crosses(faces[clear], jacket))
            for name in ("cross_strap", "strap_sling", "pouch", *(("collar_frill", "collar_turn") if size == "child-5y" else ())):
                with self.subTest(size=size, over=name):
                    self.assertFalse(crosses(part_faces(parts[name]), d.cloth[d.faces]))
            with self.subTest(size=size):
                # The rounded fronts reach down over the belt, whose top is above their lowest point.
                belt = part_faces(parts["belt"])[:, :, 2]
                for side in "RL":
                    lo, hi = d.panels["jacket::front."+side]
                    self.assertLess(d.cloth[lo:hi, 2].min(), belt.max() - .004)
                # Below the hem the sash shows, and the trousers stay inside it.
                hem = min(d.cloth[lo:hi, 2].min() for k, (lo, hi) in d.panels.items()
                          if k.startswith("jacket::") and "sleeve" not in k)
                low = part_faces(parts["sash"])
                low = low[(low[:, :, 2].max(1) < min(hem, belt.min()) - .001) & (low[:, :, 2].min(1) > low[:, :, 2].min() + .002)]
                self.assertGreater(len(low), 300)
                self.assertFalse(crosses(low, trousers))

    def test_zouave_shirt_is_one_front_from_the_sash_to_the_stand(self):
        entry = ENSEMBLES["zouave"]["child-5y"]
        d = Drape(str(SITE/"public")+entry["source"])
        m, fig = Mesh(), Figure(d, 1.1)
        frills(m, fig, "#f3f0e8", shirt=True, depth=.009, plain_collar=True, vest=True)
        front, = m.parts["shirt"]["v"]
        rows = front.reshape(-1, 65, 3)
        self.assertTrue(np.all(rows[0, :, 2] < fig.waist_z))
        np.testing.assert_allclose(rows[-1], m.parts["gathered_frill"]["v"][0][:65])
        back = m.parts["shirt_back"]["v"][0].reshape(-1, 81, 3)
        np.testing.assert_allclose(back[:, [0, -1]], rows[:len(back), [-1, 0]])
        left, right = m.parts["vest_front"]["v"]
        sides = m.parts["vest_back"]["v"][0].reshape(-1, 81, 3)
        np.testing.assert_allclose(sides[:, 0], right.reshape(len(rows)-3, -1, 3)[:len(sides), -1])
        np.testing.assert_allclose(sides[:, -1], left.reshape(len(rows)-3, -1, 3)[:len(sides), 0])
        # One of the vest's five fastenings and two of the shirt's are out of sight below the sash.
        for name, count, radius in (("vest_buttons", 4, .0065), ("placket_buttons", 3, .005)):
            self.assertEqual(len(m.parts[name]["v"]), count)
            for v in m.parts[name]["v"]:
                self.assertAlmostEqual(np.linalg.norm(v-v.mean(0), axis=1).max(), radius)
        self.assertEqual(len(m.parts["vest_holes"]["v"]), 4)
        for v in m.parts["vest_holes"]["v"]:
            slit = v[:-2].reshape(-1, 6, 3).mean(1)
            self.assertAlmostEqual(np.linalg.norm(np.diff(slit, axis=0), axis=1).sum(), .016, places=5)
        packed = json.loads(Path(str(SITE/"public")+entry["accessories"]).read_text())
        parts = {p["id"]: p for p in packed["parts"]}
        triangles = {}
        for part in m.document():
            name = part["id"]
            self.assertEqual(part, parts[name])
            triangles[name] = np.array(part["positions"]).reshape(-1, 3)[np.array(part["indices"]).reshape(-1, 3)]
        # Exact coordinates on the packed 0.1 mm grid avoid treating shared
        # seam endpoints as transverse crossings through the other panel.
        shirt, back = (np.rint(triangles[k]*10000).astype(np.int64) for k in ("shirt", "shirt_back"))
        self.assertFalse(crosses(shirt, back))
        for key in ("sash", "cross_strap", "strap_binding"):
            p = parts[key]
            triangles[key] = np.array(p["positions"]).reshape(-1, 3)[np.array(p["indices"]).reshape(-1, 3)]
        for name in ("shirt", "shirt_back", "vest_front", "vest_back", "vest_turn", "vest_buttons",
                     "vest_holes", "vest_stitches", "placket_buttons", "placket_edge", "placket_thread"):
            with self.subTest(part=name):
                self.assertFalse(crosses(triangles[name], d.cloth[d.faces]))
                if name.startswith("vest") or name in ("placket_buttons", "placket_thread"):
                    self.assertFalse(crosses(triangles[name], triangles["shirt"]))
                    self.assertFalse(crosses(triangles[name], triangles["shirt_back"]))
                for layer in ("sash", "cross_strap", "strap_binding"):
                    self.assertFalse(crosses(triangles[name], triangles[layer]), layer)

    def test_gathered_bands_are_sewn_into_the_recording(self):
        data = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        for name, size, width, height in [("zouave-turban", "toddler-2y", 137, 19),
                                          ("zouave", "child-5y", 148, 24),
                                          ("landsknecht", "child-5y", 148, 24)]:
            with self.subTest(name=name, size=size):
                entry = data[name][size]["shirt"]["drape"]
                base = str(SITE / "public")+entry["source"]
                d = Drape(base)
                pat = json.loads(Path(base+"-pattern.json").read_text())
                summary = json.loads(Path(base+"-summary.json").read_text())
                self.assertTrue(summary["settled"] and summary["selfContact"])
                self.assertEqual(summary["gating"], [])
                self.assertEqual(summary["fabric"]["areal_kg_m2"], .12)
                self.assertEqual({g["seam"] for g in summary["gatherRelief"]}, {"gather_R", "gather_L"})
                band = next(p for p in pat["pieces"] if p["id"] == "wrist_band")
                for side in ("R", "L"):
                    panel = "wrist_band."+side
                    board = _piece_to_board(d, band, panel)
                    corners = board(list(band["vertices"].values()))
                    np.testing.assert_allclose(np.ptp(corners, axis=0)*1000, [width, height], atol=.001)
                    lo, hi = d.panels[panel]
                    flat = d.flat[lo:hi]
                    self.assertLess(np.linalg.norm(corners[:, None]-flat, axis=2).min(1).max(), 1e-6)
                    top = np.flatnonzero(abs(flat[:, 1]-flat[:, 1].max()) < 1e-6)
                    seam = d.cloth[lo+top[np.argsort(flat[top, 0])]]
                    self.assertGreater(len(seam), 10)
                    sleeve = d.cloth[d.piece("sleeve."+side)]
                    self.assertLess(np.linalg.norm(seam[:, None]-sleeve, axis=2).min(1).max(), 1e-6)
                    self.assertAlmostEqual(1000*np.linalg.norm(np.diff(seam, axis=0), axis=1).sum(), width, delta=2)
                if size == "toddler-2y":
                    m = Mesh()
                    cotton_shirt(m, Figure(d, .87), pat)
                    self.assertEqual(len(m.parts["shirt_buttons"]["v"]), 3)
                    self.assertEqual(len(m.parts["back_facing"]["v"]), 2)
                    packed = json.loads(Path(str(SITE / "public")+entry["accessories"]).read_text())
                    self.assertEqual(packed["parts"], m.document())

    def test_separate_shirts_use_their_own_gathers_and_both_plackets(self):
        data = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        for name in ("zouave", "landsknecht"):
            with self.subTest(name=name):
                entry = data[name]["child-5y"]["shirt"]["drape"]
                base = str(SITE / "public")+entry["source"]
                d, m = Drape(base), Mesh()
                cotton_shirt(m, Figure(d, 1.1), json.loads(Path(base+"-pattern.json").read_text()))
                self.assertEqual(len(m.parts["shirt_buttons"]["v"]), 2)
                self.assertEqual("gathered_frill" in m.parts, name == "landsknecht")
                for part in ("placket_buttons", "buttonholes"):
                    centres = np.array([v.mean(0) for v in m.parts[part]["v"]])
                    self.assertEqual(len(centres), 5)
                    self.assertTrue(np.all(np.diff(centres[:, 2]) < -.06))
                collar = m.parts["collar_frill"]["v"][0].reshape(4, -1, 3)
                self.assertGreater(np.ptp(collar[0, :, 1]), .09)
                self.assertTrue(np.all(collar[-1, :, 2] > collar[0, :, 2]+.006))
                for part in m.document():
                    if part["id"] in ("collar_turn", "collar_frill"):
                        faces = np.asarray(part["indices"]).reshape(-1, 3)
                        trim = np.asarray(part["positions"]).reshape(-1, 3)[faces]
                        self.assertFalse(crosses(trim, d.body[d.body_faces]), part["id"])
                        self.assertFalse(crosses(trim, d.cloth[d.faces]), part["id"])
                packed = json.loads((SITE / "public" / entry["accessories"].lstrip("/")).read_text())
                self.assertEqual(packed["parts"], m.document())

    def test_separate_garments_use_their_own_trim_without_outfit_gear(self):
        data = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        for name, size, garment, expected in [
            ("zouave", "child-5y", "vest", {"buttonholes", "placket_buttons"}),
            ("zouave", "child-5y", "zouave_bolero", {"applied_red_wool"}),
            ("zouave-turban", "toddler-2y", "jacket", {"buttonholes"}),
            ("viking", "toddler-2y", "tunic", {"eyelets", "neck_tie", "worn_hem"}),
            ("landsknecht", "child-5y", "doublet", {"doublet_loops", "slashes_e2bd45", "slashes_cbb892", "sleeve_puffs"}),
            ("prussian-tunic", "child-5y", "tunic", {"cuff_flap_buttons", "shoulder_strap"}),
            ("dress-tunic", "child-5y", "tunic", {"epaulette_field", "epaulette_fringe", "parade_belt"}),
            ("generals-tunic", "toddler-2y", "tunic", {"board_underlay", "aiguillette_tips", "parade_belt"}),
        ]:
            with self.subTest(outfit=name, garment=garment):
                e = data[name][size][garment]["drape"]
                self.assertEqual(Path(e["source"]).parent, Path(e["accessories"]).parent)
                packed = json.loads(Path(str(SITE/"public")+e["accessories"]).read_text())
                parts = {p["id"]: p for p in packed["parts"]}
                self.assertTrue(expected <= parts.keys())
                self.assertFalse({"sole", "shoes", "boots", "medal", "pelt"} & parts.keys())
                if garment == "vest":
                    buttons = np.array(parts["placket_buttons"]["positions"]).reshape(5, -1, 3)
                    centres = buttons.mean(1)
                    self.assertTrue(np.all(np.diff(centres[:, 2]) < -.035))
                    np.testing.assert_allclose(np.linalg.norm(buttons-centres[:, None], axis=2).max(1), .0065, atol=.0001)
                    self.assertEqual(len(parts["buttonholes"]["positions"]), 5*(7*6+2)*3)

    def test_fur_continues_across_both_halves_of_the_folded_collar_and_hem(self):
        data = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        for outfit in ("hussar-dolman", "hussar-pelisse"):
            for size, pieces in data[outfit].items():
                entry = pieces["pelisse"]["drape"]
                base = str(SITE/"public")+entry["source"]
                d, mesh = Drape(base), Mesh()
                pattern = json.loads(Path(base+"-pattern.json").read_text())
                applied_fur(mesh, d, pattern=pattern)
                packed = json.loads(Path(str(SITE/"public")+entry["accessories"]).read_text())
                self.assertEqual(packed["parts"], mesh.document())
                fur = next(iter(mesh.parts.values()))
                for i, patch in enumerate(d.patches):
                    if patch["instance"] not in ("collar", "back"):
                        continue
                    xyz = fur["v"][i]
                    self.assertLess(xyz[:, 0].min(), -.035, (outfit, size))
                    self.assertGreater(xyz[:, 0].max(), .035, (outfit, size))

    def test_an_applied_strip_ends_on_its_outline_not_on_the_mesh(self):
        data = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        for size in ("child-5y", "toddler-2y"):
            d = Drape(str(SITE/"public")+data["hussar-pelisse"][size]["pelisse"]["drape"]["source"])
            cuffs = [p for p in d.patches if (p.get("piece") or "").endswith("fur_cuff")]
            self.assertEqual(len(cuffs), 2)
            for patch in cuffs:
                lo, hi = d.panels[patch["instance"]]
                host = d.faces[(d.faces[:, 0] >= lo) & (d.faces[:, 0] < hi)]
                poly = np.array(patch["outline"]).reshape(-1, 2)
                _, faces, at = _strip_faces(d.flat, host, poly)
                out = ~_inside(at, poly)
                self.assertLess(_draw_in(at[out], poly)[1].max(), 1e-6, size)
                edges = np.sort(np.concatenate([faces[:, [0, 1]], faces[:, [1, 2]], faces[:, [2, 0]]]), axis=1)
                edge, uses = np.unique(edges, axis=0, return_counts=True)
                rim = at[edge[uses == 1]].mean(1)     # the middle of every edge with fur on one side only
                self.assertLess(_draw_in(rim, poly)[1].max(), .001, size)

    def test_forearm_slashes_taper_to_the_lips_and_the_stomacher_unfolds_once(self):
        data = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        base = str(SITE / "public")+data["renaissance-dress"]["toddler-2y"]["dress"]["drape"]["source"]
        d, m = Drape(base), Mesh()
        pattern = json.loads(Path(base+"-pattern.json").read_text())
        # Eight on the stomacher and five on each forearm, as the pattern's labels say.
        self.assertEqual(slashes(m, d, pattern, {"stomacher": "#123", "sleeve_lower": "#456"}), 8 + 2*5)
        self.assertEqual(len(m.parts["slashes_123"]["v"]), 8)
        self.assertNotIn("fold_trim", m.parts)
        for panel in m.parts["slashes_456"]["v"]:
            rows = panel.reshape(-1, 9, 3)
            for tip in (rows[0], rows[-1]):
                self.assertLess(np.ptp(tip, axis=0).max(), 1e-8)
            rise = np.linalg.norm(rows[:, 4]-(rows[:, 0]+rows[:, -1])/2, axis=1)
            self.assertGreater(rise.max(), .001)
            self.assertLess(rise.max(), .004)

    def test_zouave_opening_follows_the_shirt_and_left_front_marks(self):
        base = str(SITE / "public") + ENSEMBLES["zouave-turban"]["toddler-2y"]["source"]
        drape = Drape(base)
        fig, mesh = Figure(drape, .87), Mesh()
        zouave_waist(mesh, fig)
        top = mesh.parts["shirt"]["v"][0][-33:]
        self.assertLess(top[16, 2], min(top[0, 2], top[-1, 2])-.015)
        neck = mesh.parts["neck_binding"]["v"][0][:-2].reshape(-1, 7, 3)
        np.testing.assert_allclose(neck.mean(1), top, atol=1e-9)
        pattern = json.loads(Path(base+"-pattern.json").read_text())
        zouave_buttonholes(mesh, drape, pattern)
        slits = mesh.parts["buttonholes"]["v"]
        self.assertEqual(len(slits), 6)
        self.assertEqual(len(mesh.parts["buttonhole_stitches"]["v"]), len(slits))
        front = next(p for p in pattern["pieces"] if p["id"] == "jacket::front")
        board = _piece_to_board(drape, front, "jacket::front.L")
        lo, hi = drape.panels["jacket::front.L"]
        host = drape.faces[(drape.faces[:, 0] >= lo) & (drape.faces[:, 0] < hi)]
        for slit, mark in zip(slits, front["internal"][6:12], strict=True):
            self.assertGreater(slit[:, 0].mean(), fig.axis[0])
            # The 14 mm flat length is not the chord across the folded neck.
            # Each end must stay on its own mark at the stitch relief.
            flat = board(mark["pts"])
            self.assertAlmostEqual(np.linalg.norm(flat[1]-flat[0]), .014)
            placed, normals = _map_flat(drape, host, flat)
            np.testing.assert_allclose(slit[-2:], placed+.0015*normals, atol=1e-9)

    def test_dress_fastens_once_at_each_mark_and_keeps_both_sling_ends(self):
        data = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        dress = data["renaissance-dress"]["toddler-2y"]["dress"]["drape"]
        path = str(SITE / "public") + dress["source"]
        fig, m = Figure(Drape(path), .87), Mesh()
        pattern = json.loads(Path(path+"-pattern.json").read_text())
        dress_fastening(m, fig.d, pattern)
        buttons = m.parts["back_buttons"]["v"]
        self.assertEqual(len(buttons), 5)
        self.assertEqual(len(m.parts["back_loops"]["v"]), 5)
        for button in buttons:
            self.assertAlmostEqual(np.linalg.norm(button-button.mean(0), axis=1).max(), .0055)
        self.assertTrue(np.all(np.diff(np.mean(buttons, axis=1)[:, 2]) < -.025))
        dress_waist(m, fig, colour="#ec8fb9")
        band = m.parts["dress_sash"]["v"][0]
        self.assertAlmostEqual(np.ptp(band[:, 2]), .03)
        # The belt rides on the bodice even if a forearm is close enough
        # to bridge the gap the dress form uses to find its trunk.
        waist = fig.dressed[np.abs(fig.dressed[:, 2]-np.median(band[:, 2])) < .024]
        self.assertLess(np.ptp(band[:, 0]), np.ptp(waist[:, 0])+.02)
        self.assertEqual(len(m.parts["bow_selvedge"]["v"]), 10)
        for loop, tail in zip(m.parts["bow"]["v"][::2], m.parts["bow"]["v"][1::2]):
            # The sash piece asks for loops of about 70 mm and tails of about 140 mm.
            self.assertAlmostEqual(np.ptp(loop[:, 0]), .07, delta=.007)
            self.assertLess(np.ptp(loop[:, 2]), .065)
            rows = tail.reshape(-1, 13, 3)
            self.assertAlmostEqual(np.linalg.norm(np.diff(rows[:, 6], axis=0), axis=1).sum(), .145, delta=.014)
            self.assertLess(np.abs(np.diff(rows[:, 6, 0], n=2)).max(), .0001)
        drum(m, fig, side=1, z=fig.waist_z-.099, radius=.083, depth=.107,
             shell=["#68311c"], hoop="#2a1d14")
        strap = m.parts["drum_webbing"]["v"][0][:-2].reshape(-1, 4, 3)
        np.testing.assert_allclose(np.linalg.norm(strap[:, 0]-strap[:, 3], axis=1), .014)
        path = strap.mean(1)
        np.testing.assert_allclose(path[[-1, 0]], np.mean(m.parts["drum_lugs"]["v"], axis=1), atol=1e-8)
        self.assertLess(abs(path[:, 2].max()-fig.shoulder(-1)[2]), .024)
        self.assertGreater(path[:, 1].max(), fig.axis[1]+.05)

    def test_renaissance_tails_bridge_the_gathered_skirt(self):
        data = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        dress = data["renaissance-dress"]["toddler-2y"]["dress"]["drape"]
        fig = Figure(Drape(str(SITE / "public") + dress["source"]), .87)
        m = Mesh()
        bow(m, fig, colour="#d88", centre=fig.waist_z+.03)
        for ribbon in m.parts["bow"]["v"][1:4:2]:
            rows = ribbon.reshape(-1, 13, 3)
            self.assertLess(rows[-1, 6, 2], rows[0, 6, 2]-.1)
            checked = 0
            for row in rows:
                local = fig.dressed[(fig.dressed[:, 0] >= row[:, 0].min()) &
                                    (fig.dressed[:, 0] <= row[:, 0].max()) &
                                    (np.abs(fig.dressed[:, 2]-row[6, 2]) < .006)]
                if len(local):
                    self.assertLess(row[:, 1].max(), local[:, 1].min())
                    checked += len(local)
            self.assertGreater(checked, 50)

    def test_belt_clears_each_turn_and_follows_the_taper(self):
        for name in ("zouave", "zouave-turban"):
            for size, entry in ENSEMBLES[name].items():
                with self.subTest(outfit=name, size=size):
                    d = Drape(str(SITE / "public") + entry["source"])
                    older = size == "child-5y"
                    fig = Figure(d, 1.1 if older else .87)
                    m = Mesh()
                    under = sash(m, fig, colour="#123", centre=fig.waist_z-.005,
                                 width=.075 if older else .06)
                    z = fig.waist_z + (.002 if name == "zouave" else 0.)
                    width = .034 if older or name == "zouave-turban" else .028
                    waistband(m, fig, "belt", "leather", "#432", centre=z, width=width,
                              lift=.003, under=under)
                    inside = m.parts["belt"]["v"][0].reshape(15, 96, 3)[-2:6:-1]
                    h, turns = under
                    radii = np.linalg.norm(inside[:, :, :2] - fig.axis, axis=2)
                    self.assertGreater(np.ptp(radii, axis=0).max(), .002)
                    for r, layers, k in zip(radii.T, np.array(turns).T, range(96)):
                        # The minimum of a difference of piecewise linear functions
                        # occurs at an endpoint or a knot of either function.
                        levels = inside[:, k, 2]
                        at = np.r_[levels, h[(h > levels[0]) & (h < levels[-1])]]
                        gap = np.interp(at, levels, r) - np.interp(at, h, layers)
                        self.assertGreaterEqual(gap.min(), .0008-1e-10)

    def test_parade_straps_match_the_cut_and_cords_gather_at_the_second_button(self):
        for name in ("generals-tunic", "dress-tunic"):
            for size, entry in ENSEMBLES[name].items():
                base = str(SITE / "public")+entry["source"]
                d, m = Drape(base), Mesh()
                older = size == "child-5y"
                fig = Figure(d, 1.1 if older else .87)
                aiguillette(m, fig, colour="#fc0")
                self.assertEqual(len(m.parts["aiguillette_tips"]["v"]), 2)
                self.assertEqual(len(m.parts["aiguillette"]["v"]), 6)  # two plaits of three strands
                # Find the nearest drawn button on the visible front, independent
                # of the order of its two marks per level in the packed file.
                marks = [b["anchor"] for b in d.buttons if b["instance"] == "tunic::front.L"]
                points = np.array([[u, v, 1-u-v] @ d.cloth[d.faces[t]] for t, u, v in marks])
                lowest = []
                for pid in ("aiguillette_loops", "aiguillette"):
                    for cord in m.parts[pid]["v"]:
                        gaps = np.linalg.norm(points-cord[-1], axis=1)
                        self.assertEqual(np.argsort(-points[:, 2]).tolist().index(gaps.argmin())//2+1, 2)
                        self.assertLess(gaps.min(), .028 if older else .024)
                        lowest.append(cord[:, 2].min())
                # The round cords hang inside the plaits, and each plait below the last.
                self.assertGreater(min(lowest[:2]), max(lowest[2:5])+.012)
                self.assertGreater(min(lowest[2:5]), max(lowest[5:])+.008)
                hook, = m.parts["aiguillette_hook"]["v"]
                self.assertLess(np.linalg.norm(points-hook[-1], axis=1).min(), .0065)
                if name == "dress-tunic":
                    bullion_epaulettes(m, fig, field="#b00", metal="#dc8", fringe="#dc8", scale=1 if older else .8)
                    cut = json.loads(Path(base+"-pattern.json").read_text())
                    piece = next(p for p in cut["pieces"] if p["id"] == "tunic::epaulette_strap")
                    self.assertEqual(len(m.parts["epaulette_strap"]["v"]), piece["cut"]["qty"])
                    shoulders = np.delete(d.cloth, d.piece("collar"), axis=0)
                    for v in m.parts["epaulette_strap"]["v"]:
                        strap = v[:-2].reshape(-1, 4, 3)
                        for p in strap.mean(1)[::5]:  # on the shoulder, not floating over the collar
                            near = shoulders[np.hypot(*(shoulders[:, :2]-p[:2]).T) < .016]  # (a 15 mm mesh)
                            self.assertLess(p[2]-near[:, 2].max(), .012)
                        length = np.linalg.norm(np.diff(strap.mean(1), axis=0), axis=1).sum()
                        width = np.linalg.norm(strap[0, 0]-strap[0, 1])
                        np.testing.assert_allclose(np.array([length, width])*1000, piece["vertices"]["tr"], atol=.2)

    def test_bullion_hangs_down_and_the_medals_stay_on_the_bar(self):
        d = Drape(str(SITE / "public") + ENSEMBLES["generals-tunic"]["child-5y"]["source"])
        fig, mesh = Figure(d, 1.1), Mesh()
        bullion_epaulettes(mesh, fig, field="#b00", metal="#dc8", fringe="#dc8")
        strands = [v[:-2].reshape(-1, 6, 3).mean(1) for v in mesh.parts["epaulette_fringe"]["v"]]
        cord = np.linalg.norm(mesh.parts["epaulette_fringe"]["v"][0][0]-strands[0][0])*2
        self.assertEqual(len(strands), 56)
        for rings in strands:
            self.assertTrue((np.diff(rings[:, 2]) < 0).all())
        for a, b in (pair for half in (strands[:28], strands[28:]) for pair in zip(half, half[1:])):
            gap = np.linalg.norm(a[:, None]-b[None], axis=2).min()
            self.assertGreater(gap, cord)  # separate cords, not one sheet
        medal(mesh, fig, "bar", "ribbons", [[("#123", 1.)]]*5, z=fig.neck_z-.078, theta=.87, size=.067)
        parts = {k: iter(v["v"]) for k, v in mesh.parts.items()}
        hung = ("bar_gold_cross", "bar_silver_disc", "bar_silver_cross", "bar_gold_disc", "bar_gold_disc")
        for ribbon, name in zip(mesh.parts["bar_123"]["v"], hung, strict=True):
            offset = next(parts[name]).mean(0) - ribbon.mean(0)
            self.assertLess(np.linalg.norm(offset[:2]), .006)
            self.assertLess(offset[2], -.01)

    def test_prussian_flaps_and_pointed_straps_stay_on_their_own_side(self):
        for size, entry in ENSEMBLES["prussian-tunic"].items():
            base = str(SITE / "public") + entry["source"]
            mesh = Mesh()
            prussian_facings(mesh, Drape(base), json.loads(Path(base + "-pattern.json").read_text()), {})
            for name, count in (("cuff_flap", 3), ("shoulder_strap", 1)):
                with self.subTest(size=size, piece=name):
                    piece = mesh.parts[name]
                    buttons = mesh.parts[name + "_buttons"]["v"]
                    self.assertEqual(len(buttons), count*2)
                    self.assertEqual(len(mesh.parts[name + "_piping"]["v"]), 2)
                    offset = 0
                    for i, sign in enumerate((-1, 1)):
                        v = piece["v"][i]
                        self.assertTrue((sign*v[:, 0] > 0).all())
                        # Mapping one half to the opposite back puts a long bridge across the neck.
                        triangles = v[piece["f"][i] - offset]
                        offset += len(v)
                        edges = triangles - np.roll(triangles, 1, axis=1)
                        self.assertLess(np.linalg.norm(edges, axis=2).max(), .012)
                        for button in buttons[i*count:(i+1)*count]:
                            self.assertLess(np.linalg.norm(v - button.mean(0), axis=1).min(), .004)

    def test_viking_slits_and_eyelets_follow_both_folds(self):
        for size, length in (("toddler-2y", .100), ("child-5y", .150)):
            with self.subTest(size=size):
                base = str(SITE / "public") + ENSEMBLES["viking"][size]["source"]
                mesh = Mesh()
                lacing(mesh, Drape(base), json.loads(Path(base + "-pattern.json").read_text()))
                slits = mesh.parts["applied_hem_slit"]["v"]
                self.assertEqual(len(slits), 4)
                self.assertEqual(len(mesh.parts["tab_edges"]["v"]), 8)
                # Each of the two sides must have one front and one rear slit.
                for sign in (-1, 1):
                    side = [s for s in slits if sign*s[:, 0].mean() > 0]
                    self.assertEqual(len(side), 2)
                    self.assertGreater(abs(side[0][:, 1].mean() - side[1][:, 1].mean()), .1)
                    for slit in side:
                        # The opening's two corners stand on the slanting hem, either side of the slit's own end.
                        across = slit[:, 0]
                        foot = (slit[across.argmin(), 2]+slit[across.argmax(), 2])/2
                        self.assertAlmostEqual(slit[:, 2].max()-foot, length, delta=.004)
                eyes = mesh.parts["eyelets"]["v"]
                ties = mesh.parts["neck_tie"]["v"]
                self.assertEqual((len(eyes), len(ties)), (8, 2))
                # Both cords must reach every alternating eye, even where the chest curves.
                for i, ring in enumerate(eyes):
                    tie = ties[(i + i//2) % 2]
                    self.assertLess(np.linalg.norm(tie - ring.mean(0), axis=1).min(), .002)

    def test_pelt_hangs_outside_both_tunics(self):
        entry = ENSEMBLES["viking"]["toddler-2y"]
        d = Drape(str(SITE / "public") + entry["source"])
        fig = Figure(d, .87)
        mesh = Mesh()
        pelt(mesh, fig, colour="#888", head_colour="#777", saddle="#444")
        # The fur shader grows hairs along the normals. Check the exposed
        # strip faces against the direction from the lining to the pile.
        strip = mesh.parts["pelt"]
        v = strip["v"][-1]
        triangles = strip["f"][-1] - (strip["n"] - len(v))
        a, b, c = v[triangles[4:-4:8]].transpose(1, 0, 2)
        self.assertTrue(((np.cross(b-a, c-a) * (v[2:-4:4]-v[1:-4:4])).sum(axis=1) > 0).all())

        rows = mesh.parts["pelt_back"]["v"][0].reshape(-1, 25, 3)
        points = np.vstack((d.cloth, d.body))
        tested = 0
        for high, low in zip(rows, rows[1:]):
            top, bottom = high[0, 2], low[0, 2]
            for x, y, z in points[(points[:, 2] <= top) & (points[:, 2] > bottom)]:
                row = high + (low-high) * ((top-z)/(top-bottom))
                if row[0, 0] <= x <= row[-1, 0]:
                    self.assertGreater(np.interp(x, row[:, 0], row[:, 1]), y)
                    tested += 1
        self.assertGreater(tested, 1000)
        tail = mesh.parts["pelt_tail"]["v"][0]
        np.testing.assert_allclose(tail[:10].mean(0), rows[-1, 12], atol=1e-9)
        self.assertTrue(fig.floor < tail[:, 2].min() < fig.knee_z)
        leg = mesh.parts["pelt_foreleg"]["v"][0][:-2].reshape(-1, 12, 3).mean(1)
        self.assertGreater(leg[0, 2]-leg[-1, 2], .15)
        self.assertLess(np.linalg.norm(leg[:, None] - v, axis=2).min(), .016)
        for toe in mesh.parts["pelt_paw"]["v"]:
            self.assertLess(np.linalg.norm(toe.mean(0)-leg[-1]), .016)

    def test_slung_coat_hangs_behind_the_arm_with_the_empty_sleeve_outside(self):
        for size, entry in ENSEMBLES["hussar-dolman"].items():
            with self.subTest(size=size):
                d = Drape(str(SITE / "public") + entry["source"])
                mesh = Mesh()
                slung_pelisse(mesh, Figure(d, 1.1 if size == "child-5y" else .87),
                              cloth="#111", fur="#222", braid="#333", younger=size == "toddler-2y")
                self.assertEqual(len(mesh.parts["pelisse_studs"]["v"]), 3*(13 if size == "toddler-2y" else 14))
                rows = mesh.parts["slung_pelisse"]["v"][0].reshape(-1, 33, 3)
                # At the armpit the old radial section made an 84–99 mm shelf.
                step = np.diff(rows, axis=0)
                self.assertTrue((np.linalg.norm(step[:, :, :2], axis=2) < -step[:, :, 2]).all())
                sleeve = mesh.parts["pelisse_sleeve"]["v"][0]
                for points, sign in ((np.vstack((d.body, d.cloth)), -1), (sleeve, 1)):
                    gaps = []
                    for high, low in zip(rows, rows[1:]):
                        top, bottom = high[0, 2], low[0, 2]
                        for x, y, z in points[(points[:, 2] <= top) & (points[:, 2] > bottom)]:
                            row = high + (low-high)*((top-z)/(top-bottom))
                            if row[0, 0] <= x <= row[-1, 0]:
                                gaps.append(sign*(y-np.interp(x, row[:, 0], row[:, 1])))
                    self.assertGreater(len(gaps), 80)
                    self.assertGreater(min(gaps), .001)
                # Its cords lie on the coat round the collar: they once left the shoulder and ended in the air.
                cloth = d.cloth[d.faces]
                cords = mesh.parts["pelisse_collar_cords"]
                self.assertEqual(len(cords["v"]), 3)
                for v, f in zip(cords["v"], cords["f"]):
                    self.assertFalse(crosses(v[f-f.min()], cloth))
                    behind = v[v[:, 1] > d.cloth[d.piece("collar"), 1].mean()]
                    self.assertLess(np.linalg.norm(behind[:, None]-d.cloth, axis=2).min(1).max(), .012)

    def test_zouave_waist_stays_between_the_draped_fronts(self):
        entry = ENSEMBLES["zouave-turban"]["toddler-2y"]
        drape = Drape(str(SITE / "public")+entry["source"])
        fig, mesh = Figure(drape, .87), Mesh()
        zouave_waist(mesh, fig)
        packed = json.loads((SITE / "public" / entry["accessories"].lstrip("/")).read_text())
        parts = {p["id"]: p for p in packed["parts"]}
        cloth = drape.cloth[drape.faces]
        triangles = {}
        for piece in mesh.document():
            name = piece["id"]
            self.assertEqual(parts[name], piece, name)
            xyz = np.array(piece["positions"]).reshape(-1, 3)
            triangles[name] = xyz[np.array(piece["indices"]).reshape(-1, 3)]
            self.assertFalse(crosses(triangles[name], cloth), name)
        for name in ("sash", "belt", "belt_welting"):
            band = triangles[name].reshape(-1, 3)
            self.assertLess(band[:, 1].max(), fig.axis[1])
            self.assertFalse(crosses(triangles[name], triangles["shirt"]), name)
        self.assertFalse(crosses(triangles["belt"], triangles["sash"]))
        # Each keeper ends on the curved front, including after packing.
        belt_xyz = triangles["belt"].reshape(-1, 3)
        keepers = np.array(parts["ring_keeper"]["positions"]).reshape(2, -1, 3)
        for end in keepers[:, -3:]:
            gap = np.linalg.norm(end[:, None] - belt_xyz, axis=2)
            self.assertEqual(gap.min(axis=1).max(), 0)
        middle = belt_xyz[np.abs(belt_xyz[:, 2]-(belt_xyz[:, 2].min()+belt_xyz[:, 2].max())/2) < .0002, 0]
        self.assertLess(middle.min(), fig.axis[0]-.040)
        self.assertGreater(middle.max(), fig.axis[0]+.040)

    def test_zouave_ring_clears_the_folded_strap(self):
        entry = ENSEMBLES["zouave-turban"]["toddler-2y"]
        fig, m = Figure(Drape(str(SITE / "public")+entry["source"]), .87), Mesh()
        zouave_waist(m, fig)
        self.assertEqual(len(m.parts["ring_keeper"]["v"]), 2)
        parts = {p["id"]: p for p in m.document()}
        centre = np.array(parts["belt_ring"]["positions"]).reshape(49, 10, 3)[:-1].mean((0, 1))
        tail = parts["belt_tail"]
        v = np.array(tail["positions"]).reshape(-1, 3) - centre
        tri = v[np.array(tail["indices"]).reshape(-1, 3)]
        probes = np.concatenate([tri, (tri+np.roll(tri, 1, axis=1))/2, tri.mean(1, keepdims=True)], axis=1)
        x, y, z = probes.reshape(-1, 3).T
        self.assertGreater(np.hypot(np.hypot(x, z)-.022, y).min(), .0047)
        self.assertGreater(v[-2, 1], .007)
        self.assertLess(v[-1, 2], -.10)
        self.assertLess(y[np.abs(z+.022)<.003].max(), -.005)

    def test_stockings_stay_inside_both_shoe_openings(self):
        entry = ENSEMBLES["landsknecht"]["child-5y"]
        parts = {p["id"]: p for p in json.loads(Path(str(SITE/"public")+entry["accessories"]).read_text())["parts"]}
        upper = np.array(parts["shoes"]["positions"]).reshape(2, -1, 48, 3)
        self.assertIn("shoe_buckle", parts)
        for colour in (0, 1):
            stripes = np.array(parts[f"stockings_{colour}"]["positions"]).reshape(2, 6, -1, 5, 3)
            for shoe, sock in zip(upper, stripes, strict=True):
                # The shoe's topline dips over the toes, so each side of it is compared only up to its own height.
                checked = 0
                for k, strip in enumerate(sock):
                    for column in range(5):
                        at = ((2*k+colour)*4+column) % 48
                        # Both endpoints and the midpoint of each vertical strip edge.
                        line = strip[:, column]
                        for p in np.concatenate([line, (line[1:]+line[:-1])/2]):
                            for i in (at-1, at):
                                wall = shoe[:, [i, (i+1) % 48]]
                                if p[2] > wall[-1, :, 2].min():
                                    continue
                                a, b = (np.array([np.interp(p[2], w[:, 2], w[:, axis]) for axis in (0, 1)])
                                        for w in wall.transpose(1, 0, 2))
                                inward = np.array([a[1]-b[1], b[0]-a[0]])/np.linalg.norm(b-a)
                                self.assertGreater((p[:2]-a) @ inward, .0005)
                                checked += 1
                self.assertGreater(checked, 400)

    def test_fastened_shoes_at_both_scales(self):
        for outfit in ("generals-tunic", "zouave"):
            for size, entry in ENSEMBLES[outfit].items():
                with self.subTest(outfit=outfit, size=size):
                    self.check_fastened_shoes(size, entry, low=outfit=="generals-tunic")

    def check_fastened_shoes(self, size, entry, low):
        fig = Figure(Drape(str(SITE/"public")+entry["source"]), 1.1 if size=="child-5y" else .87)
        self.assertEqual(fig.d.cloth[:, 2].min() < fig.ankle_z + .015, low, "trouser hem clearance")
        m = Mesh()
        shoes(m, fig, colour="#111", hose="#222")
        # The low quarter has room for three pairs of eyelets per foot.
        pairs = 3 if low else 4
        self.assertEqual("shoe_lining" in m.parts, low)
        for part, count in (("vamp_seam", 2), ("shoe_eyelets", 4*pairs), ("shoe_lacing", 4*pairs-2), ("hose", 2)):
            self.assertEqual(len(m.parts[part]["v"]), count)
        centres = np.array([v.mean(0) for v in m.parts["shoe_eyelets"]["v"]]).reshape(4, pairs, 3)
        self.assertGreater(np.linalg.norm(np.diff(centres, axis=1), axis=2).min(), .0057)
        for part in m.document():
            points = np.array(part["positions"]).reshape(-1, 3)
            a, b, c = points[np.array(part["indices"]).reshape(-1, 3)].transpose(1, 0, 2)
            self.assertGreater(np.linalg.norm(np.cross(b-a, c-a), axis=1).min(), 1e-13, part["id"])

    def test_parade_belt_stays_on_the_tunic_when_the_arms_draw_near(self):
        entry = ENSEMBLES["generals-tunic"]["toddler-2y"]
        d = Drape(str(SITE/"public")+entry["source"])
        fig, before, after = Figure(d, .87), Mesh(), Mesh()
        parade_belt(before, fig, silver=True)
        band = before.parts["parade_belt"]["v"][0]
        # The forearms can come within the trunk probe's 30 mm gap during a bend.
        # Move their samples inwards while keeping the tunic and the waist axis fixed.
        arms = (np.abs(d.body[:, 2]-np.median(band[:, 2])) < .025) & (np.abs(d.body[:, 0]-fig.axis[0]) > .13)
        self.assertTrue(arms.any())
        d.body[arms, 0] -= .025*np.sign(d.body[arms, 0]-fig.axis[0])
        parade_belt(after, fig, silver=True)
        for name, part in before.parts.items():
            np.testing.assert_array_equal(np.vstack(part["v"]), np.vstack(after.parts[name]["v"]), err_msg=name)

    def test_cuff_flaps_carry_all_their_gold_work(self):
        for size, entry in ENSEMBLES["generals-tunic"].items():
            source = str(SITE / "public")+entry["source"]
            pieces = {p["id"]: p for p in json.loads(Path(source+"-pattern.json").read_text())["pieces"]}
            flap = pieces["tunic::cuff_flap"]
            pattern = {"pieces": [flap, pieces["tunic::sleeve"]]}
            with self.subTest(size):
                self.assertEqual(embroidery(Mesh(), Drape(source), pattern, "#d9b45a"), 2*len(flap["decor"]))
                # A place that is not the flap's own shape must not leave the flap bare.
                flap["applied_on"]["outline"] = [[x, 1.2*y] for x, y in flap["applied_on"]["outline"]]
                with self.assertRaises(ValueError):
                    embroidery(Mesh(), Drape(source), pattern, "#d9b45a")

    def test_general_boards_fit_each_published_shoulder(self):
        data = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        for size, outfit in ENSEMBLES["generals-tunic"].items():
            older = size == "child-5y"
            for entry in (outfit, data["generals-tunic"][size]["tunic"]["drape"]):
                d = Drape(str(SITE/"public")+entry["source"])
                m = Mesh()
                general_boards(m, Figure(d, 1.1 if older else .87), gold="#d4b25c", silver="#c9cbd0",
                               underlay="#b3171d", scale=1 if older else .8)
                parts = json.loads(Path(str(SITE/"public")+entry["accessories"]).read_text())["parts"]
                packed = {p["id"]: p for p in parts if p["id"].startswith("board_")}
                self.assertEqual(set(packed), {"board_underlay", "board_gold", "board_pale_gold", "board_stars", "board_button"})
                self.assertEqual(len(m.parts["board_underlay"]["v"]), 2)
                collar = d.cloth[d.piece("collar")]
                for side, board in zip((-1, 1), m.parts["board_underlay"]["v"], strict=True):
                    # Clearing the mesh by folding up the collar is still a broken board.
                    self.assertGreater((side * board[:, 0]).min(), (side * collar[:, 0]).max())
                    ridge = board[:-2].reshape(-1, 4, 3).mean(axis=1)
                    dx, dz = np.diff(ridge[:, [0, 2]], axis=0).T
                    self.assertTrue(np.all(np.abs(dz) < np.abs(dx)), "board turns upright")
                for part in m.document():
                    with self.subTest(source=entry["source"], part=part["id"]):
                        self.assertEqual(packed[part["id"]], part)
                        points = np.array(part["positions"]).reshape(-1, 3)
                        faces = np.array(part["indices"]).reshape(-1, 3)
                        self.assertFalse(crosses(points[faces], d.cloth[d.faces]))

    def test_single_tunic_uses_its_own_shoulders_for_the_decoration(self):
        data = json.loads((SITE / "components/wardrobe/outfit-data.json").read_text())
        for outfit in ("dress-tunic", "generals-tunic"):
            for size, items in data[outfit].items():
                e = items["tunic"]["drape"]
                d = Drape(str(SITE/"public")+e["source"])
                parts = json.loads(Path(str(SITE/"public")+e["accessories"]).read_text())["parts"]
                tri = {p["id"]: np.array(p["positions"]).reshape(-1, 3)[np.array(p["indices"]).reshape(-1, 3)]
                       for p in parts}
                shoulder = "epaulette_fringe" if outfit == "dress-tunic" else "board_underlay"
                for part in (shoulder, "aiguillette", "aiguillette_loops", "aiguillette_tips", "tip_rings",
                             "embroidery_d9b45a"):
                    with self.subTest(outfit=outfit, size=size, part=part):
                        self.assertFalse(crosses(tri[part], d.cloth[d.faces]))

    def test_packed_cords_and_shoes_clear_the_recorded_cloth(self):
        for outfit in ("dress-tunic", "generals-tunic", "hussar-pelisse", "zouave", "prussian-tunic"):
            for size, entry in ENSEMBLES[outfit].items():
                if outfit == "prussian-tunic" and size == "child-5y":
                    continue  # tall boots with tucked cuffs
                d = Drape(str(SITE/"public")+entry["source"])
                parts = json.loads(Path(str(SITE/"public")+entry["accessories"]).read_text())["parts"]
                triangles = {p["id"]: np.array(p["positions"]).reshape(-1, 3)[np.array(p["indices"]).reshape(-1, 3)]
                             for p in parts}
                names = ["hose", "shoes", "shoes_binding", "shoe_ties", "shoe_lacing", "shoe_quarters"]
                if "shoe_lining" in triangles:
                    names.append("shoe_lining")
                    self.assertFalse(crosses(triangles["shoe_lining"], triangles["hose"]))
                if outfit in ("dress-tunic", "generals-tunic"):
                    names.extend(["aiguillette", "aiguillette_loops", "aiguillette_tips", "tip_rings",
                                  "embroidery_d9b45a"])
                    self.assertFalse(crosses(triangles["aiguillette"], triangles["aiguillette_loops"]))
                    self.assertGreater(triangles["aiguillette_tips"][:, :, 2].min(), triangles["parade_belt"][:, :, 2].max())
                if outfit == "dress-tunic":
                    names.append("epaulette_fringe")
                for name in names:
                    with self.subTest(outfit=outfit, size=size, part=name):
                        self.assertFalse(crosses(triangles[name], d.cloth[d.faces]))

    def test_lower_leg_and_tucked_cuff_stay_inside_footwear(self):
        for costume in ("hussar-dolman", "zouave-turban", "prussian-tunic"):
            for size, entry in ENSEMBLES[costume].items():
                if costume == "prussian-tunic" and size == "toddler-2y":
                    continue  # straight trousers with shoes
                with self.subTest(costume=costume, size=size):
                    d = Drape(str(SITE / "public") + entry["source"])
                    fig = Figure(d, 1.1 if size == "child-5y" else .87)
                    mesh = Mesh()
                    if costume == "zouave-turban":
                        gaiters(mesh, fig, colour="#fff")
                        self.assertEqual(len(mesh.parts["gaiter_buttons"]["v"]), 10)
                        for trim in ("gaiter_turn", "gaiter_placket"):
                            self.assertEqual(len(mesh.parts[trim]["v"]), 2)
                        shafts = mesh.parts["gaiters"]
                    else:
                        boots(mesh, fig, colour="#111", top_z=fig.knee_z + (.02 if costume == "prussian-tunic" else -.01))
                        for trim in ("boot_top", "boot_seam", "boot_vamp", "vamp_seam", "heel_counter", "welt"):
                            self.assertEqual(len(mesh.parts[trim]["v"]), 2)
                        shafts = mesh.parts["boots"]
                    for side, vertices in zip((-1, 1), shafts["v"], strict=True):
                        # Cross each original body edge at its midpoint too. Sparse
                        # regions can be missed by a vertices-only containment check.
                        edges = d.body_faces
                        mids = (d.body[edges] + d.body[np.roll(edges, 1, axis=1)]) / 2
                        mids = mids.reshape(-1, 3)
                        pts = np.vstack([fig.leg(side), mids[(mids[:, 0]-fig.axis[0])*side > 0],
                                         d.cloth[d.piece("cuff.L" if side > 0 else "cuff.R")]])
                        sections = vertices.reshape(-1, 48, 3)
                        tested = 0
                        for low, high in zip(sections, sections[1:]):
                            band = pts[(pts[:, 2] >= low[0, 2]) & (pts[:, 2] < high[0, 2])]
                            if not len(band):
                                continue
                            u = (band[:, 2] - low[0, 2]) / (high[0, 2] - low[0, 2])
                            loop = low + u[:, None, None] * (high - low)
                            delta = np.roll(loop, -1, axis=1) - loop
                            rel = band[:, None, :] - loop
                            area = delta[:, :, 0]*rel[:, :, 1] - delta[:, :, 1]*rel[:, :, 0]
                            self.assertGreaterEqual(area.min(), -1e-10)
                            tested += len(band)
                        self.assertGreater(tested, 100)

    def test_strip_ends_at_side_seam(self):
        # A wide waist placement intersects two triangles. No vertices should
        # accumulate along the edges outside the host, even on a sparse cut.
        d = Drape.__new__(Drape)
        d.flat = np.array([[0., 0.], [.1, 0.], [.1, .2], [0., .2]])
        d.faces = np.array([[0, 1, 2], [0, 2, 3]])
        d.cloth = np.column_stack([d.flat, np.zeros(4)])
        strip = np.array([[-2., .08], [2., .08], [2., .09], [-2., .09]])
        for poly in (strip, strip[::-1]):
            mesh = Mesh()
            self.assertTrue(_clip_strip(mesh, d, d.faces, poly, "gold lace", "#fe0", .003))
            part = mesh.parts["applied_gold_lace"]
            self.assertEqual(part["n"], 6)
            a, b, c = part["v"][0][part["f"][0]].transpose(1, 0, 2)
            signed = np.cross(b-a, c-a)[:, 2] / 2
            self.assertTrue((signed > 0).all())
            self.assertAlmostEqual(signed.sum(), .001)
