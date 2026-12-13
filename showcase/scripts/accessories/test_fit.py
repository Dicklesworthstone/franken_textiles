"""Check the display geometry against the actual packed chart forms.

Run with python3 -m unittest discover -s scripts/accessories from showcase.
"""
import json
from pathlib import Path
import unittest

import numpy as np

from figure import Figure
from geometry import Mesh
from items import boots, gaiters, lacing, pelt, prussian_facings, _clip_strip
from package import Drape


SITE = Path(__file__).resolve().parents[2]
ENSEMBLES = json.loads((SITE / "components/wardrobe/outfit-ensembles.json").read_text())


class CostumeFit(unittest.TestCase):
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
                        self.assertAlmostEqual(np.ptp(slit[:, 2]), length, delta=.004)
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
        pelt(mesh, fig, colour="#888", head_colour="#777")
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
                        shafts = mesh.parts["gaiters"]
                    else:
                        boots(mesh, fig, colour="#111", top_z=fig.knee_z + (.02 if costume == "prussian-tunic" else -.01))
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
