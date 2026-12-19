"""Synthetic instrument-format regressions, not observations of real textiles."""
import copy
from decimal import localcontext
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

from import_hfm_textiles import convert, decode_source, grouped, load_json, parse_conductivity, prepare, publish


SAMPLE = "synthetic_Cotton_HFM_Dry_conductivity_R1"
SOURCE = f"""Wintherm32v3 Version synthetic
Instrument: F200s
Instrument Serial Number: synthetic-1
Sample Name: {SAMPLE}
Thickness: 0.30mm
Thickness obtained    :  from instrument
Number of Setpoints: 4
Results Table -- SI Units

Mean Temp\tUpper Cond\tLower Cond\tAverage Cond
15.01\t0.02100\t0.01900\t0.02000
65.01\t0.03100\t0.02900\t0.03000
15.02\t0.02300\t0.02100\t0.02200
65.02\t0.03500\t0.03300\t0.03400
"""


def entry(raw=SOURCE.encode()):
    return {"id": "synthetic/hfm/cotton-r1", "name": "Synthetic instrument-format fixture",
            "form": "sheet", "path": "run.tst", "sha256": hashlib.sha256(raw).hexdigest(),
            "source": {"reference": "local:synthetic-hfm", "accessed_on": "2026-10-15",
                       "note": "Entirely synthetic; independent arithmetic expectations in tests"},
            "sample_name": SAMPLE, "conditioning": "synthetic dry protocol",
            "temperature_grouping": {"method": "within_run_nearest_integer_c", "maximum_deviation_c": 0.1},
            "retention_note": "Original synthetic test data; retain locally"}


def manifest(e=None):
    return {"schema": "ftx-hfm-import/1", "runs": [entry() if e is None else e]}


class MatchedHfmTests(unittest.TestCase):
    base = Path(__file__).resolve().parents[1] / "tests/fixtures/materials/hfm"
    path = base / "synthetic-matched.json"

    def setUp(self):
        self.run = load_json(self.path.read_bytes())["runs"][0]
        self.spec = self.run["matched_capacity"]
        self.k = (self.base / self.run["path"]).read_bytes()
        self.cap = (self.base / self.spec["path"]).read_bytes()
        self.geometry = (self.base / self.spec["geometry"]["path"]).read_bytes()

    def test_full_stack_conversion_and_exact_retention(self):
        with tempfile.TemporaryDirectory() as tmp:
            out = Path(tmp) / "batch"
            receipt = publish(self.path, out)["runs"][0]
            paired = receipt["matched_capacity"]
            for raw, ext in [(self.k, "tst"), (self.cap, "tst"), (self.geometry, "json")]:
                name = f"{hashlib.sha256(raw).hexdigest()}.{ext}"
                self.assertEqual((out / "evidence" / name).read_bytes(), raw)
            selection = load_json((out / "selections" / (self.run["sha256"] + ".json")).read_bytes())
            self.assertFalse(selection["allow_estimates"])
            material = selection["record"]
            self.assertEqual(set(material["sources"]), {"hfm", "capacity", "geometry"})
            self.assertEqual(set(material["properties"]), {"areal_density", "thickness"})
            self.assertEqual(paired["rows"][1], (30.01, 16800000, 600000))
            self.assertEqual(paired["groups"][-1]["source_row_indices"], [2, 3])
            self.assertEqual(paired["groups"][-1]["run_count"], 1)
            self.assertEqual(paired["common_temperature_c"], [15, 50])
            self.assertAlmostEqual(paired["bulk_density_kg_m3"], 500)
            mass = material["properties"]["areal_density"]
            self.assertEqual(mass["value"], 0.15)
            cp = material["thermal_response"]["specific_heat"]
            self.assertEqual(cp["unit"], "J/(kg*K)")
            for point, expected in zip(cp["points"], (960, 1200, 1500), strict=True):
                self.assertAlmostEqual(point["mean"], expected)
            self.assertIsNone(cp["points"][0]["standard_deviation"])
            self.assertAlmostEqual(cp["points"][-1]["standard_deviation"], math.sqrt(20000))
            self.assertAlmostEqual(mass["value"] * cp["points"][1]["mean"], 180)
            self.assertNotIn("corner_thickness_mm", receipt)
            self.assertNotIn("corner_thickness_mm", paired)
            storage = paired["areal_heat_capacity_j_m2_k"]
            self.assertEqual([p["temperature_c"] for p in storage], [10, 30, 50])
            for point, expected in zip(storage, (144, 180, 225), strict=True):
                self.assertAlmostEqual(point["mean"], expected)
            self.assertIsNone(storage[1]["standard_deviation"])
            self.assertAlmostEqual(storage[2]["standard_deviation"], 30 / math.sqrt(2))
            for prop in (mass, cp, material["properties"]["thickness"], material["thermal_response"]["conductivity"]):
                self.assertEqual(prop["evidence"], "estimate")
                conditions = prop["conditions"]
                self.assertEqual(conditions["geometry_sha256"], paired["geometry_sha256"])
                self.assertEqual(conditions["ply_count"], "2")
                self.assertEqual(float(conditions["pressure_pa"]), 500)
                self.assertIn("gauge_scope", conditions)
            for field in ("mechanics_ready", "physical_validation_claimed", "transient_ready"):
                self.assertFalse(receipt[field])

    def test_consent_is_explicit_and_does_not_reclassify_observations(self):
        with tempfile.TemporaryDirectory() as tmp:
            script = Path(__file__).with_name("import_hfm_textiles.py")
            out = Path(tmp) / "batch"
            result = subprocess.run([sys.executable, script, self.path, "--out", out, "--allow-estimates"],
                                    check=True, capture_output=True, timeout=15)
            selection = load_json(Path(json.loads(result.stdout)["selections"][0]["path"]).read_bytes())
            self.assertIs(selection["allow_estimates"], True)
            self.assertEqual(selection["record"], prepare(manifest(self.run), self.base)[0]["materials"][0])
            self.assertTrue(load_json((out / "acquisition.json").read_bytes())["selection_allow_estimates"])

    def with_geometry(self, raw):
        self.spec["geometry"]["sha256"] = hashlib.sha256(raw).hexdigest()
        return convert(self.run, self.k, capacity_raw=self.cap, geometry_raw=raw)

    def test_mass_and_plate_conditions_without_a_capacity_run(self):
        geometry = load_json(self.geometry)
        geometry.pop("capacity_sha256")
        raw = json.dumps(geometry).encode()
        digest = hashlib.sha256(raw).hexdigest()
        self.run.pop("matched_capacity")
        self.run["matched_geometry"] = {"path": "plate.json", "sha256": digest}
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            (base / self.run["path"]).write_bytes(self.k)
            (base / "plate.json").write_bytes(raw)
            path, out = base / "manifest.json", base / "batch"
            path.write_text(json.dumps(manifest(self.run)))
            run = publish(path, out)["runs"][0]
            self.assertEqual((out / "evidence" / (digest + ".json")).read_bytes(), raw)
            self.assertEqual((out / "evidence" / (self.run["sha256"] + ".tst")).read_bytes(), self.k)
            self.assertNotIn("matched_capacity", run)
            self.assertEqual(run["matched_geometry"]["geometry_sha256"], digest)
            self.assertAlmostEqual(run["matched_geometry"]["bulk_density_kg_m3"], 500)
            for key in ("transient_ready", "mechanics_ready", "physical_validation_claimed"):
                self.assertFalse(run[key])
            selection = load_json((out / "selections" / (self.run["sha256"] + ".json")).read_bytes())
            self.assertFalse(selection["allow_estimates"])
            m = selection["record"]
            self.assertEqual(set(m["sources"]), {"hfm", "geometry"})
            self.assertEqual(set(m["properties"]), {"thickness", "areal_density"})
            self.assertNotIn("specific_heat", m["thermal_response"])
            self.assertEqual(m["thermal_response"]["specimen"], geometry["specimen"])
            self.assertEqual(m["properties"]["areal_density"]["value"], 0.15)
            for prop in [*m["properties"].values(), m["thermal_response"]["conductivity"]]:
                c = prop["conditions"]
                self.assertEqual(c["geometry_sha256"], digest)
                self.assertEqual(c["conductivity_sha256"], self.run["sha256"])
                self.assertNotIn("capacity_sha256", c)
                self.assertEqual((c["ply_count"], c["lot"], c["replicate"]), ("2", "synthetic-A", "R1"))
                self.assertEqual(float(c["pressure_pa"]), 500)
                self.assertIn("plate pressure", c["gauge_scope"])
            (base / "plate.json").write_bytes(raw + b" ")
            with self.assertRaisesRegex(ValueError, "SHA-256"):
                publish(path, base / "stale")
            self.assertFalse((base / "stale").exists())

    def test_geometry_only_requires_one_unambiguous_lock_and_matching_stack(self):
        self.run["matched_geometry"] = self.spec["geometry"]
        with self.assertRaisesRegex(ValueError, "only matched_capacity.geometry"):
            prepare(manifest(self.run), self.base)
        self.run.pop("matched_capacity")
        with self.assertRaises(ValueError):
            convert(self.run, self.k)
        with self.assertRaises(ValueError):
            convert(self.run, self.k, geometry_raw=self.geometry, capacity_raw=self.cap)
        geometry = load_json(self.geometry)
        geometry.pop("capacity_sha256")
        geometry.pop("mass_kg")
        geometry.pop("area_m2")
        geometry["areal_density_kg_m2"] = 0.15
        def read(**changes):
            raw = json.dumps({**geometry, **changes}).encode()
            self.run["matched_geometry"]["sha256"] = hashlib.sha256(raw).hexdigest()
            return convert(self.run, self.k, geometry_raw=raw)

        for key, value in [("conductivity_sha256", "0" * 64), ("capacity_sha256", self.spec["sha256"]),
                           ("mass_kg", 0.006), ("area_m2", 0.04), ("areal_density_kg_m2", "150 g/m²"),
                           ("conditioning", "different"), ("thickness_mm", 0.31), ("pressure_pa", 0),
                           ("replicate", ""), ("lot", ""), ("direction", "warp"), ("ply_count", True)]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                read(**{key: value})
        for instrument, mass in [("estimate", "measured"), ("measured", "estimate"), ("measured", "measured")]:
            self.run["evidence"] = instrument
            m, receipt = read(evidence=mass)
            self.assertEqual(receipt["matched_geometry"]["areal_density_kg_m2"], 0.15)
            self.assertEqual(m["properties"]["areal_density"]["evidence"], mass)
            self.assertNotIn("area_m2", m["properties"]["areal_density"]["conditions"])
            expected = "measured" if instrument == mass == "measured" else "estimate"
            self.assertEqual(m["thermal_response"]["conductivity"]["evidence"], expected)
            self.assertEqual(m["properties"]["thickness"]["evidence"], expected)

    def test_raw_stack_measurements_reach_both_thermal_paths(self):
        g = load_json(self.geometry)
        for key in ("pressure_pa", "mass_kg", "area_m2"):
            g.pop(key)
        g.update(gross_mass_g=106.7, tare_mass_g=100.7, footprint_length_mm=250,
                 footprint_width_mm=160, normal_force_n=10, loaded_area_m2=0.02)
        paired, receipt = self.with_geometry(json.dumps(g).encode())
        self.assertAlmostEqual(paired["thermal_response"]["specific_heat"]["points"][1]["mean"], 1200)
        self.run["matched_geometry"] = self.run.pop("matched_capacity")["geometry"]
        g.pop("capacity_sha256")
        raw = json.dumps(g).encode()
        self.run["matched_geometry"]["sha256"] = hashlib.sha256(raw).hexdigest()
        single, unpaired = convert(self.run, self.k, geometry_raw=raw)
        self.assertNotIn("specific_heat", single["thermal_response"])
        for m, match in [(paired, receipt["matched_capacity"]), (single, unpaired["matched_geometry"])]:
            self.assertEqual(match["mass_kg"], 0.006)
            self.assertEqual(match["area_m2"], 0.04)
            self.assertEqual(match["areal_density_kg_m2"], 0.15)
            self.assertEqual(match["pressure_pa"], 500)
            self.assertNotIn("mass_kg", match["geometry"])
            self.assertNotIn("area_m2", match["geometry"])
            observations = [*m["properties"].values(), m["thermal_response"]["conductivity"]]
            if "specific_heat" in m["thermal_response"]:
                observations.append(m["thermal_response"]["specific_heat"])
            for prop in observations:
                c = prop["conditions"]
                for key in ("gross_mass_g", "tare_mass_g", "footprint_length_mm", "footprint_width_mm"):
                    self.assertEqual(float(c[key]), g[key])
                    self.assertEqual(match["geometry"][key], g[key])
                self.assertEqual(float(c["mass_kg"]), 0.006)
                self.assertEqual(float(c["area_m2"]), 0.04)
                self.assertEqual(float(c["loaded_area_m2"]), 0.02)

    def test_balance_and_rectangular_footprint_are_independent(self):
        g = load_json(self.geometry)
        g.pop("mass_kg")
        for gross, tare, mass in [(6, 0, 0.006), (100.01, 100, 0.00001)]:
            raw = json.dumps({**g, "gross_mass_g": gross, "tare_mass_g": tare}).encode()
            with localcontext() as ctx:
                ctx.prec = 3
                _, receipt = self.with_geometry(raw)
            self.assertEqual(receipt["matched_capacity"]["mass_kg"], mass)
        g.pop("area_m2")
        g.update(mass_kg=0.006, footprint_length_mm=312.5, footprint_width_mm=128)
        _, receipt = self.with_geometry(json.dumps(g).encode())
        self.assertEqual(receipt["matched_capacity"]["area_m2"], 0.04)

    def test_refuse_ambiguous_or_incomplete_raw_stack_measurements(self):
        g = load_json(self.geometry)
        g.pop("mass_kg")
        g.pop("area_m2")
        g.update(gross_mass_g=16, tare_mass_g=10, footprint_length_mm=200, footprint_width_mm=200)
        for field in ("gross_mass_g", "tare_mass_g", "footprint_length_mm", "footprint_width_mm"):
            with self.subTest(missing=field), self.assertRaises(ValueError):
                self.with_geometry(json.dumps({k: v for k, v in g.items() if k != field}).encode())
        for key, value in [("mass_kg", 0.006), ("area_m2", 0.04), ("areal_density_kg_m2", 0.15),
                           ("gross_mass_g", 10), ("gross_mass_g", 9), ("tare_mass_g", -1),
                           ("tare_mass_g", False), ("gross_mass_g", "16"), ("footprint_length_mm", 0),
                           ("footprint_width_mm", -1), ("footprint_width_mm", 1e308)]:
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                self.with_geometry(json.dumps({**g, key: value}).encode())

    def test_mean_pressure_uses_loaded_area_and_preserves_original_observations(self):
        g = load_json(self.geometry)
        g.pop("pressure_pa")
        # The specimen weighed over 0.04 m² is loaded over only 0.02 m².
        g.update(normal_force_n=10, loaded_area_m2=0.02)
        paired, receipt = self.with_geometry(json.dumps(g).encode())
        self.assertAlmostEqual(paired["thermal_response"]["specific_heat"]["points"][1]["mean"], 1200)
        self.run["matched_geometry"] = self.run.pop("matched_capacity")["geometry"]
        g.pop("capacity_sha256")
        raw = json.dumps(g).encode()
        self.run["matched_geometry"]["sha256"] = hashlib.sha256(raw).hexdigest()
        single, single_receipt = convert(self.run, self.k, geometry_raw=raw)
        self.assertNotIn("specific_heat", single["thermal_response"])
        for material, matched in [(paired, receipt["matched_capacity"]), (single, single_receipt["matched_geometry"])]:
            self.assertNotIn("pressure_pa", matched["geometry"])
            self.assertEqual(matched["pressure_pa"], 500)
            self.assertEqual(matched["areal_density_kg_m2"], 0.15)
            response = material["thermal_response"]
            observations = [*material["properties"].values(), response["conductivity"]]
            if "specific_heat" in response:
                observations.append(response["specific_heat"])
            for prop in observations:
                c = prop["conditions"]
                self.assertEqual(float(c["pressure_pa"]), 500)
                self.assertEqual(float(c["normal_force_n"]), 10)
                self.assertEqual(float(c["loaded_area_m2"]), 0.02)
                self.assertEqual(float(c["area_m2"]), 0.04)
                self.assertIn("10.0 N over 0.02 m² of loaded contact", c["gauge_scope"])
                self.assertEqual(c["pressure_basis"], matched["pressure_basis"])
                self.assertEqual(c["geometry_sha256"], matched["geometry_sha256"])

    def test_force_alone_cannot_borrow_the_mass_footprint(self):
        g = load_json(self.geometry)
        g.pop("pressure_pa")
        valid = {"normal_force_n": 10, "loaded_area_m2": 0.02}
        for load in [{}, {"normal_force_n": 10}, {"loaded_area_m2": 0.02},
                     {**valid, "pressure_pa": 500}, {"pressure_pa": 500, "normal_force_n": 10},
                     {**valid, "normal_force_n": True}, {**valid, "normal_force_n": -10},
                     {**valid, "loaded_area_m2": 0}, {**valid, "loaded_area_m2": "200 cm²"},
                     {"normal_force_n": 1e308, "loaded_area_m2": 1e-308},
                     {"normal_force_n": 1e-308, "loaded_area_m2": 1e308}]:
            with self.subTest(load=load), self.assertRaises(ValueError):
                self.with_geometry(json.dumps({**g, **load}).encode())

    def test_preserve_each_runs_own_plate_readings(self):
        gauges = b"Rear Left: 0.20mm  Rear Right: 0.4 mm\nFront Right: .3 mm\nFront Left: .3 mm\n"
        self.k = self.k.replace(b"Thickness:", gauges + b"Thickness:")
        self.cap = self.cap.replace(b"Thickness:", gauges.replace(b"0.20", b"0.25").replace(
            b"0.4", b"0.35") + b"Thickness:")
        self.run["sha256"] = hashlib.sha256(self.k).hexdigest()
        self.spec["sha256"] = hashlib.sha256(self.cap).hexdigest()
        geometry = {**load_json(self.geometry), "conductivity_sha256": self.run["sha256"],
                    "capacity_sha256": self.spec["sha256"]}
        material, receipt = self.with_geometry(json.dumps(geometry).encode())
        self.assertEqual(receipt["corner_span_mm"], .2)
        self.assertEqual(receipt["matched_capacity"]["corner_span_mm"], .1)
        self.assertEqual(material["properties"]["thickness"]["value"], .3)
        self.assertIsNone(material["properties"]["thickness"]["bounds"])
        geometry["mass_kg"] *= 2
        _, heavier = self.with_geometry(json.dumps(geometry).encode())
        self.assertEqual(heavier["matched_capacity"]["areal_heat_capacity_j_m2_k"],
                         receipt["matched_capacity"]["areal_heat_capacity_j_m2_k"])
        self.assertAlmostEqual(heavier["matched_capacity"]["specific_heat_j_kg_k"][1]["mean"], 600)

    def test_geometry_can_never_promote_estimated_instrument_observations(self):
        for run, geometry in (("estimate", "measured"), ("measured", "estimate"), ("measured", "measured")):
            with self.subTest(run=run, geometry=geometry):
                self.run["evidence"] = run
                material, _ = self.with_geometry(json.dumps({**load_json(self.geometry), "evidence": geometry}).encode())
                expected = "measured" if run == geometry == "measured" else "estimate"
                self.assertEqual(material["properties"]["thickness"]["evidence"], expected)
                self.assertEqual(material["thermal_response"]["conductivity"]["evidence"], expected)
                self.assertEqual(material["properties"]["areal_density"]["evidence"], geometry)
                self.assertEqual(material["thermal_response"]["specific_heat"]["evidence"], "estimate")

    def test_synthetic_and_unclassified_single_runs_are_estimates(self):
        example = load_json((self.base / "synthetic-manifest.json").read_bytes())
        for case in (example, manifest()):
            catalog, _, _ = prepare(case, self.base)
            material = catalog["materials"][0]
            self.assertEqual(material["properties"]["thickness"]["evidence"], "estimate")
            self.assertEqual(material["thermal_response"]["conductivity"]["evidence"], "estimate")
        for evidence in (None, True, "MEASURED", "assumed"):
            with self.subTest(evidence=evidence), self.assertRaisesRegex(ValueError, "evidence"):
                convert({**entry(), "evidence": evidence}, self.k)

    def test_direct_areal_measurement_is_an_exclusive_alternative(self):
        geometry = load_json(self.geometry)
        geometry["areal_density_kg_m2"] = 0.15
        for field in ("mass_kg", "area_m2"):
            with self.assertRaises(ValueError):
                self.with_geometry(json.dumps(geometry).encode())
            geometry.pop(field)
        material, receipt = self.with_geometry(json.dumps(geometry).encode())
        areal = material["properties"]["areal_density"]
        self.assertEqual(areal["value"], 0.15)
        self.assertIn("Source-reported", areal["method"])
        self.assertNotIn("area_m2", areal["conditions"])
        self.assertNotIn("mass_kg", receipt["matched_capacity"]["geometry"])
        self.assertAlmostEqual(material["thermal_response"]["specific_heat"]["points"][1]["mean"], 1200)
        for value in (False, 0, -0.1, "150 g/m²"):
            with self.subTest(value=value), self.assertRaises(ValueError):
                self.with_geometry(json.dumps({**geometry, "areal_density_kg_m2": value}).encode())

    def test_no_cross_borrowing_or_silent_geometry_defaults(self):
        for key, value in [("conductivity_sha256", "0" * 64), ("capacity_sha256", self.run["sha256"]),
                           ("pressure_pa", 0), ("ply_count", True), ("ply_count", 1.5), ("mass_kg", -1),
                           ("area_m2", False), ("direction", "in_plane"), ("conditioning", "wet"),
                           ("lot", ""), ("replicate", None), ("specimen", " "), ("source", {}),
                           ("evidence", "assumed"), ("retention_note", "")]:
            with self.subTest(key=key, value=value), self.assertRaises(ValueError):
                self.with_geometry(json.dumps({**load_json(self.geometry), key: value}).encode())
        with self.assertRaisesRegex(ValueError, "instrument thickness"):
            self.with_geometry(self.geometry.replace(b"0.3,", b"0.30000000000000001,"))
        material, _ = self.with_geometry(self.geometry.replace(b'"estimate"', b'"measured"'))
        self.assertEqual(material["properties"]["areal_density"]["evidence"], "measured")
        self.assertEqual(material["thermal_response"]["specific_heat"]["evidence"], "estimate")

    def test_capacity_identity_custody_and_paths(self):
        for key, value in [("sample_name", "wrong"), ("conditioning", "wet"), ("sha256", "a" * 64),
                           ("source", {}), ("retention_note", ""), ("path", "run.tst"),
                           ("geometry", {"path": "../synthetic-variable-thermal.json", "sha256": "b" * 64}),
                           ("geometry", {**self.spec["geometry"], "sha256": "1" * 64})]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                prepare(manifest({**self.run, "matched_capacity": {**self.spec, key: value}}), self.base)
        with self.assertRaises(ValueError):
            convert(self.run, self.k, capacity_raw=self.cap)

    def test_invalid_capacity_tables_refuse_even_with_updated_source_hashes(self):
        original = self.cap.decode()
        for old, new in [("J/(m³K)", "J/(kgK)"), ("Enthalpy", "Temperature"), ("5\nResults", "6\nResults"),
                         ("0.300mm", "0.27mm"), ("0.300mm", "0.30000000000000001mm"),
                         ("from instrument", "manual"), ("Results", "Warning: aborted\nResults"),
                         ("600000", "0"), ("600000", ""), ("30.01", "30.49"), ("30.01", "-274")]:
            with self.subTest(old=old, new=new), self.assertRaises(ValueError):
                self.cap = original.replace(old, new).encode()
                self.spec["sha256"] = hashlib.sha256(self.cap).hexdigest()
                self.with_geometry(json.dumps({**load_json(self.geometry), "capacity_sha256": self.spec["sha256"]}).encode())
        self.cap = original.replace("30.01", "12.01").replace("49.99", "13.99").replace("50.02", "15.02").encode()
        self.spec["sha256"] = hashlib.sha256(self.cap).hexdigest()
        with self.assertRaisesRegex(ValueError, "common nonzero"):
            self.with_geometry(json.dumps({**load_json(self.geometry), "capacity_sha256": self.spec["sha256"]}).encode())


class HfmImportTests(unittest.TestCase):
    def test_malformed_optional_plate_readings_refuse(self):
        corners = "Rear Left: .2 mm  Rear Right: .4 mm\nFront Right: .3 mm  Front Left: .3 mm\n"
        for bad in ("", "Rear Left: 0.3 mm", "Front Left: 3 cm", "Front Left: 0 mm",
                    "Front Left: NaN mm", "Front Left: 0.3 mm extra", "Front Left .3 mm"):
            with self.subTest(bad=bad), self.assertRaisesRegex(ValueError, "corner"):
                raw = SOURCE.replace("Thickness:", corners.replace("Front Left: .3 mm", bad) + "Thickness:")
                parse_conductivity(raw.encode("utf-16"))

    def test_utf16_endianness_bom_and_utf8(self):
        expected = parse_conductivity(SOURCE.encode())
        for raw in (SOURCE.encode("utf-16"), b"\xfe\xff" + SOURCE.encode("utf-16-be"),
                    SOURCE.encode("utf-8-sig")):
            self.assertEqual(expected, parse_conductivity(raw))
        for raw in (SOURCE.encode("utf-16-le"), b"\xff", b"", b"\x00bad"):
            with self.assertRaises(ValueError):
                decode_source(raw)

    def test_matched_thickness_units_rows_and_within_run_variability(self):
        material, receipt = convert(entry(), SOURCE.encode())
        self.assertEqual(material["properties"]["thickness"]["value"], 0.3)
        self.assertEqual(material["properties"]["thickness"]["unit"], "mm")
        response = material["thermal_response"]
        self.assertEqual(response["specimen"], SAMPLE)
        self.assertEqual(material["properties"]["thickness"]["conditions"]["specimen"], SAMPLE)
        points = response["conductivity"]["points"]
        self.assertEqual([p["temperature_c"] for p in points], [15, 65])
        self.assertAlmostEqual(points[0]["mean"], 0.021, places=15)
        self.assertAlmostEqual(points[1]["mean"], 0.032, places=15)
        self.assertAlmostEqual(points[0]["standard_deviation"], 0.002 / 2**0.5, places=15)
        self.assertEqual([g["reading_count"] for g in receipt["groups"]], [2, 2])
        self.assertEqual([g["run_count"] for g in receipt["groups"]], [1, 1])
        self.assertEqual(receipt["groups"][0]["source_row_indices"], [0, 2])
        self.assertEqual(receipt["groups"][0]["actual_temperatures_c"], [15.01, 15.02])
        self.assertEqual(len(receipt["rows"]), 4)
        self.assertNotIn("specific_heat", response)
        self.assertNotIn("areal_density", material["properties"])
        self.assertFalse(receipt["transient_ready"])
        self.assertFalse(receipt["physical_validation_claimed"])

    def test_source_hash_and_exact_sample_name_fail_closed(self):
        for change in ({"sha256": "0" * 64}, {"sample_name": "other lot"}, {"form": "yarn"},
                       {"form": "fiber"}, {"id": ""}, {"retention_note": ""}):
            with self.subTest(change=change), self.assertRaises(ValueError):
                convert({**entry(), **change}, SOURCE.encode())
        e = entry()
        e["source"]["accessed_on"] = "2026-02-30"
        with self.assertRaises(ValueError):
            convert(e, SOURCE.encode())

    def test_ambiguous_headers_units_columns_nonfinite_and_truncation(self):
        changes = [
            SOURCE.replace("0.30mm", "0.30m"),
            SOURCE.replace("0.30mm", "0mm"),
            SOURCE.replace("Number of Setpoints: 4", "Number of Setpoints: 5"),
            SOURCE + "Results Table -- SI Units\n",
            SOURCE.replace("Instrument: F200s", "Instrument: F200s\nInstrument: F200s"),
            SOURCE.replace("Mean Temp\tUpper Cond\tLower Cond\tAverage Cond", "Mean Temp\tEnthalpy\tSpc Heat"),
            SOURCE.replace("0.02000", "0.09000"),
            SOURCE.replace("0.02000", "nan"), SOURCE.replace("0.02000", "1e999999"),
            SOURCE.replace("0.02000", "-0.02000"), SOURCE + "garbage\n",
            SOURCE.replace("15.01", "-274.01"),
        ]
        for changed in changes:
            with self.subTest(changed=changed), self.assertRaises(ValueError):
                parse_conductivity(changed.encode())

    def test_printed_precision_not_physical_error_is_tolerance(self):
        source = SOURCE.replace("0.02100\t0.01900\t0.02000", "0.02101\t0.01900\t0.02000")
        parse_conductivity(source.encode())
        source = source.replace("0.02000", "0.02002")
        with self.assertRaises(ValueError):
            parse_conductivity(source.encode())

    def test_printed_consistency_is_exact_independently_of_decimal_context(self):
        matching = "0.02123456789012345678901234567890"
        conflicting = "0.02123456789012345678901234568000"
        for precision in (1, 6, 28, 80):
            with self.subTest(precision=precision), localcontext() as context:
                context.prec = precision
                for average in (matching, conflicting):
                    source = SOURCE.replace("0.02100\t0.01900\t0.02000",
                                            "\t".join((matching, matching, average)))
                    if average == matching:
                        self.assertEqual(parse_conductivity(source.encode()).rows[0][3], float(matching))
                    else:
                        with self.assertRaisesRegex(ValueError, "Average Cond conflicts"):
                            parse_conductivity(source.encode())

    def test_nominal_temperature_rounding_does_not_require_decimal_precision(self):
        large = SOURCE.replace("15.01", "1e30").replace("15.02", "1e30")
        for precision in (1, 6, 28, 80):
            with self.subTest(precision=precision), localcontext() as context:
                context.prec = precision
                ordinary = grouped(parse_conductivity(SOURCE.encode()), 0.1)
                self.assertEqual([p["temperature_c"] for p in ordinary], [15, 65])
                points = grouped(parse_conductivity(large.encode()), 0.1)
                self.assertEqual([p["temperature_c"] for p in points], [65, 1e30])
                self.assertEqual(points[1]["source_row_indices"], [0, 2])

    def test_grouping_enforces_declared_deviation_without_extra_slack(self):
        base = SOURCE.replace("65.01", "65.0").replace("65.02", "65.0")
        cases = (("25.1", 0.1, True), ("25.0", 0.0, True),
                 ("25.1000000000005", 0.1, False), ("25.0000000000005", 0.0, False),
                 ("25.5", math.nextafter(0.5, 0.0), False))
        for precision in (1, 6, 28, 80):
            with localcontext() as context:
                context.prec = precision
                for temperature, tolerance, admitted in cases:
                    with self.subTest(precision=precision, temperature=temperature, tolerance=tolerance):
                        source = base.replace("15.01", temperature).replace("15.02", temperature)
                        run = parse_conductivity(source.encode())
                        if admitted:
                            self.assertEqual([p["temperature_c"] for p in grouped(run, tolerance)], [25, 65])
                        else:
                            with self.assertRaisesRegex(ValueError, "actual temperature exceeds"):
                                grouped(run, tolerance)

    def test_explicit_temperature_grouping_and_missing_variability(self):
        for tolerance in (-1, 0.5, float("nan"), True, 0.001):
            with self.subTest(tolerance=tolerance), self.assertRaises(ValueError):
                grouped(parse_conductivity(SOURCE.encode()), tolerance)
        source = SOURCE.replace("Number of Setpoints: 4", "Number of Setpoints: 2")
        source = source[:source.index("15.02")]
        points = grouped(parse_conductivity(source.encode()), 0.1)
        self.assertTrue(all(p["standard_deviation"] is None for p in points))
        same_temperature = SOURCE.replace("65.01", "15.01").replace("65.02", "15.02")
        with self.assertRaises(ValueError):
            grouped(parse_conductivity(same_temperature.encode()), 0.1)

    def test_duplicate_json_fields_and_unknown_policy_fields(self):
        for raw in (b'{"runs":[],"runs":[]}', b'{"v":NaN}', b'{"v":Infinity}'):
            with self.assertRaises(ValueError):
                load_json(raw)
        e = entry()
        e["temperature_grouping"]["ignore_bad_readings"] = True
        with self.assertRaises(ValueError):
            convert(e, SOURCE.encode())

    def test_oversized_manifest_integers_refuse_without_traceback_or_output(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "run.tst").write_text(SOURCE)
            script = str(Path(__file__).with_name("import_hfm_textiles.py"))
            for index, value in enumerate((10**400, -(10**400))):
                e = entry()
                e["temperature_grouping"]["maximum_deviation_c"] = value
                with self.subTest(value=value), self.assertRaisesRegex(ValueError, "finite number required"):
                    convert(e, SOURCE.encode())
                (root / "manifest.json").write_text(json.dumps(manifest(e)))
                out = root / f"output-{index}"
                result = subprocess.run([sys.executable, script, str(root / "manifest.json"),
                                         "--out", str(out)], capture_output=True, text=True, check=False, timeout=10)
                self.assertEqual(result.returncode, 2, result.stderr)
                self.assertIn("HFM import refused: maximum_temperature_deviation_c: finite number required", result.stderr)
                self.assertNotIn("Traceback", result.stderr)
                self.assertFalse(out.exists())

    def test_create_only_outputs_and_exact_evidence_replay(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            raw = SOURCE.encode("utf-16")
            (root / "run.tst").write_bytes(raw)
            (root / "manifest.json").write_text(json.dumps(manifest(entry(raw))))
            out = root / "output"
            receipt = publish(root / "manifest.json", out)
            saved = (out / "evidence" / f'{entry(raw)["sha256"]}.tst').read_bytes()
            self.assertEqual(raw, saved)
            self.assertEqual(receipt["runs"][0]["source_bytes"], len(raw))
            catalog = json.loads((out / "catalog.json").read_text())
            self.assertEqual(catalog["schema"], "ftx-textile-catalog/1")
            self.assertEqual(len(catalog["materials"]), 1)
            selection_path = out / "selections" / f'{entry(raw)["sha256"]}.json'
            selection_bytes = selection_path.read_bytes()
            self.assertEqual(json.loads(selection_bytes), {
                "id": entry(raw)["id"], "record": catalog["materials"][0],
                "allow_estimates": False,
            })
            self.assertTrue(json.loads((out / "acquisition.json").read_text())["complete"])
            before = (out / "catalog.json").read_bytes()
            with self.assertRaises(FileExistsError):
                publish(root / "manifest.json", out)
            self.assertEqual(before, (out / "catalog.json").read_bytes())
            self.assertEqual(selection_bytes, selection_path.read_bytes())

    def test_selection_paths_and_order_follow_exact_sources_not_specimen_paths(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            other_raw = SOURCE.replace(SAMPLE, "synthetic-other-run").encode()
            first, second = entry(), entry(other_raw)
            second.update(id="synthetic/hfm/a/other", path="other.tst", sample_name="synthetic-other-run")
            (root / "run.tst").write_bytes(SOURCE.encode())
            (root / "other.tst").write_bytes(other_raw)
            for index, entries in enumerate(([first, second], [second, first])):
                (root / "manifest.json").write_text(json.dumps({"schema": "ftx-hfm-import/1", "runs": entries}))
                out = root / str(index)
                receipt = publish(root / "manifest.json", out)
                self.assertEqual([run["material_id"] for run in receipt["runs"]], [second["id"], first["id"]])
                self.assertEqual({p.name for p in (out / "selections").iterdir()},
                                 {f'{e["sha256"]}.json' for e in entries})
                for e in entries:
                    selected = json.loads((out / "selections" / f'{e["sha256"]}.json').read_text())
                    self.assertEqual(selected["id"], e["id"])
                    self.assertEqual(selected["record"]["thermal_response"]["specimen"], e["sample_name"])
                    self.assertEqual(selected["record"]["structure"]["raw_source_sha256"], e["sha256"])
            self.assertEqual({p.name: p.read_bytes() for p in (root / "0/selections").iterdir()},
                             {p.name: p.read_bytes() for p in (root / "1/selections").iterdir()})

    def test_duplicate_sources_and_traversal_are_not_replicates(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            base = root / "batch"
            base.mkdir()
            (base / "run.tst").write_text(SOURCE)
            (root / "outside.tst").write_text(SOURCE)
            (base / "linked.tst").symlink_to(root / "outside.tst")
            e = entry()
            for path in ("../outside.tst", "linked.tst", str(root / "outside.tst")):
                with self.subTest(path=path), self.assertRaises(ValueError):
                    prepare(manifest({**e, "path": path}), base)
            with self.assertRaises(ValueError):
                prepare({"schema": "ftx-hfm-import/1", "runs": [e, copy.deepcopy(e)]}, base)
            (base / "run2.tst").write_text(SOURCE)
            with self.assertRaises(ValueError):
                prepare({"schema": "ftx-hfm-import/1", "runs": [e, {**e, "id": "other", "path": "run2.tst"}]}, base)

    def test_failed_import_creates_nothing_and_cli_runs(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            (root / "run.tst").write_text(SOURCE)
            e = entry()
            e["sample_name"] = "wrong"
            (root / "manifest.json").write_text(json.dumps(manifest(e)))
            script = str(Path(__file__).with_name("import_hfm_textiles.py"))
            args = [sys.executable, script, str(root / "manifest.json"), "--out", str(root / "out")]
            result = subprocess.run(args, capture_output=True, text=True, check=False)
            self.assertEqual(result.returncode, 2, result.stderr)
            self.assertFalse((root / "out").exists())
            (root / "manifest.json").write_text(json.dumps(manifest()))
            result = subprocess.run(args, capture_output=True, text=True, check=False)
            self.assertEqual(result.returncode, 0, result.stderr)
            report = json.loads(result.stdout)
            self.assertFalse(report["mechanical_or_transient_readiness_claimed"])
            self.assertEqual(report["selections"], [{"material_id": e["id"],
                "path": str(root / "out/selections" / f'{e["sha256"]}.json')}])
            self.assertEqual(json.loads(Path(report["selections"][0]["path"]).read_text())["id"], e["id"])


if __name__ == "__main__":
    unittest.main()
