#!/usr/bin/env python3
"""Import Wintherm conductivity with optional matched geometry and heat-capacity observations.

Offline, standard-library only. A manifest locks exact source bytes and specimen names;
volumetric capacity requires separate, matched mass and geometry observations.
"""
from __future__ import annotations

import argparse
from collections import defaultdict
from dataclasses import dataclass
import datetime as dt
from decimal import Decimal, InvalidOperation, ROUND_HALF_EVEN
from fractions import Fraction
import hashlib
import json
import math
from pathlib import Path
import re
import statistics
import sys

MAX_SOURCE = 8 * 1024 * 1024
MAX_TOTAL = 32 * 1024 * 1024
MAX_MANIFEST = 1024 * 1024
MAX_RUNS = 128
MAX_ROWS = 4096
FORMS = {"sheet", "woven", "knit", "nonwoven", "hide", "fill", "laminate"}
NUMBER = r"[+-]?(?:[0-9]+(?:\.[0-9]*)?|\.[0-9]+)(?:[eE][+-]?[0-9]+)?"


def fail(message: str):
    raise ValueError(message)


def keys(value: dict, expected: set[str], name: str) -> None:
    if not isinstance(value, dict) or set(value) != expected:
        fail(f"{name}: expected exactly {sorted(expected)}")


def text(value, name: str) -> str:
    if not isinstance(value, str) or not value.strip() or len(value) > 8192:
        fail(f"{name}: nonempty bounded text required")
    return value


def finite(value, name: str, *, positive=False) -> float:
    try:
        is_finite = type(value) in (int, float) and math.isfinite(value)
    except OverflowError:
        is_finite = False
    if not is_finite:
        fail(f"{name}: finite number required")
    if positive and value <= 0:
        fail(f"{name}: positive number required")
    return float(value)


def load_json(raw: bytes, *, parse_float=float) -> dict:
    if len(raw) > MAX_MANIFEST:
        fail("manifest exceeds 1 MiB")

    def pairs(items):
        out = {}
        for key, value in items:
            if key in out:
                fail(f"duplicate JSON key: {key}")
            out[key] = value
        return out

    try:
        return json.loads(raw, object_pairs_hook=pairs, parse_float=parse_float,
                          parse_constant=lambda value: fail(f"nonfinite JSON: {value}"))
    except (UnicodeError, RecursionError, InvalidOperation) as error:
        raise ValueError("invalid manifest encoding or nesting") from error


def decode_source(raw: bytes) -> str:
    """Wintherm UTF-16 with BOM, or an explicitly retained UTF-8 transcription."""
    if not raw or len(raw) > MAX_SOURCE:
        fail("HFM source must contain 1 byte..8 MiB")
    encoding = "utf-16" if raw.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
    try:
        decoded = raw.decode(encoding)
    except UnicodeError as error:
        raise ValueError("HFM source must be BOM-marked UTF-16 or UTF-8") from error
    if "\x00" in decoded:
        fail("NUL in HFM text; unmarked UTF-16 is not guessed")
    return decoded


def field(lines: list[str], name: str) -> str:
    matches = [line.split(":", 1)[1].strip() for line in lines
               if re.match(rf"^\s*{re.escape(name)}\s*:", line)]
    if len(matches) != 1 or not matches[0]:
        fail(f"HFM needs exactly one {name} header")
    return matches[0]


def decimal(token: str, name: str) -> Decimal:
    if len(token) > 64 or not re.fullmatch(NUMBER, token):
        fail(f"invalid {name}: {token!r}")
    try:
        value = Decimal(token)
        if not value.is_finite() or not math.isfinite(float(value)):
            fail(f"nonfinite {name}")
        # Bound exponents before arithmetic/quantization; finite subnormals are not useful data.
        if value and not -100 <= value.adjusted() <= 100:
            fail(f"unsupported magnitude for {name}")
        return value
    except InvalidOperation as error:
        raise ValueError(f"invalid {name}") from error


@dataclass(frozen=True)
class HfmRun:
    """One instrument run, not a collection of independent replicate coupons."""
    sample_name: str
    thickness_mm: Decimal
    thickness_method: str
    instrument: str
    instrument_serial: str
    # The last column is the reported conductivity or volumetric heat capacity.
    rows: tuple[tuple[float, ...], ...]
    corners_mm: tuple[tuple[str, Decimal], ...] = ()


def plate_corners(lines: list[str]) -> tuple[tuple[str, Decimal], ...]:
    """Read the optional four gauges, including Wintherm's two labels per line."""
    label = r"(Rear|Front)\s+(Left|Right)\b"
    reading = re.compile(rf"{label}\s*:\s*({NUMBER})\s*mm(?:\s+|$)", re.I)
    corners = {}
    for line in lines:
        if not re.match(rf"^\s*{label}", line, re.I):
            continue
        rest = line.strip()
        while rest:
            match = reading.match(rest)
            if not match:
                fail("each HFM corner must give one labelled thickness in mm")
            key = f"{match[1]}_{match[2]}".lower()
            gauge = decimal(match[3], "corner thickness")
            if key in corners or gauge <= 0:
                fail("HFM corner thicknesses must be unique by position and positive")
            corners[key] = gauge
            rest = rest[match.end():]
    if corners and len(corners) != 4:
        fail("HFM needs all four corner thicknesses when reported")
    return tuple(sorted(corners.items()))


def retain_corners(receipt: dict, run: HfmRun) -> None:
    if run.corners_mm:
        values = [Fraction(value) for _, value in run.corners_mm]
        receipt["corner_thickness_mm"] = {key: float(value) for key, value in run.corners_mm}
        receipt["corner_span_mm"] = float(max(values) - min(values))


def parse_run(raw: bytes, *, capacity: bool) -> HfmRun:
    lines = decode_source(raw).splitlines()
    markers = [i for i, line in enumerate(lines) if line.strip() == "Results Table -- SI Units"]
    if len(markers) != 1:
        fail("HFM needs exactly one complete SI results table")
    before, after = lines[:markers[0]], lines[markers[0] + 1:]
    if any(re.search(r"^\s*\**\s*(?:warning|error|aborted)\b|setpoint was not reached", line, re.I)
           for line in before):
        fail("instrument reports a warning/error or unreached setpoint; qualify the run before use")
    sample = field(before, "Sample Name")
    instrument = field(before, "Instrument")
    serial = field(before, "Instrument Serial Number")
    thickness = re.fullmatch(rf"({NUMBER})\s*mm", field(before, "Thickness"))
    if thickness is None:
        fail("instrument thickness must explicitly use mm")
    mm = decimal(thickness[1], "thickness")
    finite(float(mm), "instrument thickness", positive=True)
    method = field(before, "Thickness obtained")
    if method.casefold() != "from instrument":
        fail("this importer requires instrument-reported thickness, not an unqualified manual input")
    count_text = field(before, "Number of Setpoints")
    if not re.fullmatch(r"[0-9]{1,4}", count_text):
        fail("invalid setpoint count")
    count = int(count_text)
    # Wintherm's heat table reports one observation per interval between setpoints.
    count -= int(capacity)
    if not 2 <= count <= MAX_ROWS:
        fail("HFM needs 2..4096 result rows")
    table = [line.strip() for line in after if line.strip()]
    if capacity:
        if len(table) < 2 or " ".join(table[0].split()) != "Mean Temp Enthalpy Spc Heat" or (
                "".join(table[1].split()) != "[°C][J/m³][J/(m³K)]"):
            fail("expected Wintherm Mean Temp, Enthalpy and volumetric Spc Heat in °C, J/m³ and J/(m³K)")
        table = table[2:]
    elif not table or " ".join(table[0].split()) != "Mean Temp Upper Cond Lower Cond Average Cond":
        fail("expected conductivity columns, not volumetric heat capacity or an unknown table")
    else:
        table = table[1:]
    if len(table) != count:
        fail(f"truncated/extra HFM results: expected {count} rows but found {len(table)}")
    rows = []
    for line in table:
        cells = line.split()
        if capacity:
            if len(cells) != 3:
                fail("every heat-capacity result needs exactly three numeric columns")
            temperature, enthalpy, heat = [decimal(cell, "capacity result") for cell in cells]
            if temperature < Decimal("-273.15") or heat <= 0:
                fail("nonphysical volumetric heat capacity or temperature")
            rows.append((float(temperature), float(enthalpy), float(heat)))
            continue
        if len(cells) != 4:
            fail("every conductivity result needs exactly four numeric columns")
        values = [decimal(cell, "conductivity result") for cell in cells]
        if values[0] < Decimal("-273.15") or any(x <= 0 for x in values[1:]):
            fail("nonphysical conductivity observation")
        # Each printed column may have rounded its own underlying value. Check consistency using
        # only that printed precision, not an invented physical or instrument-error tolerance.
        upper, lower, average = map(Fraction, values[1:])
        rounding = [Fraction(10) ** x.as_tuple().exponent / 2 for x in values[1:]]
        allowed = rounding[2] + (rounding[0] + rounding[1]) / 2
        if abs(average - (upper + lower) / 2) > allowed:
            fail("Average Cond conflicts with the printed upper/lower conductivity")
        rows.append(tuple(float(x) for x in values))
    return HfmRun(sample, mm, method, instrument, serial, tuple(rows), plate_corners(before))


def parse_conductivity(raw: bytes) -> HfmRun:
    return parse_run(raw, capacity=False)


def grouped(run: HfmRun, tolerance_c: float) -> list[dict]:
    """Explicit nominal-degree grouping, retaining within-run counts and actual temperatures."""
    tolerance = finite(tolerance_c, "maximum_temperature_deviation_c")
    if not 0 <= tolerance < 0.5:
        fail("nominal-temperature grouping tolerance must be in [0, 0.5) C")
    maximum = Fraction(Decimal(str(tolerance)))
    groups = defaultdict(list)
    for index, row in enumerate(run.rows):
        actual = Decimal(str(row[0]))
        rounded = actual.to_integral_value(rounding=ROUND_HALF_EVEN)
        if abs(Fraction(actual) - Fraction(rounded)) > maximum:
            fail("actual temperature exceeds the explicitly admitted nominal-temperature tolerance")
        nominal = float(rounded)
        groups[nominal].append((index, row))
    if len(groups) < 2:
        fail("a bounded thermal series needs at least two distinct nominal temperatures")
    out = []
    for temperature, observations in sorted(groups.items()):
        values = [row[-1] for _, row in observations]
        out.append({"temperature_c": temperature,
                    "mean": math.fsum(values) / len(values),
                    "standard_deviation": statistics.stdev(values) if len(values) > 1 else None,
                    "reading_count": len(values), "run_count": 1,
                    "source_row_indices": [index for index, _ in observations],
                    "actual_temperatures_c": [row[0] for _, row in observations]})
    return out


def check_source(source: dict) -> None:
    keys(source, {"reference", "accessed_on", "note"}, "source")
    for key in source:
        text(source[key], f"source.{key}")
    dt.date.fromisoformat(source["accessed_on"])


def check_bytes(entry: dict, raw: bytes) -> str:
    if not re.fullmatch(r"[0-9a-f]{64}", str(entry["sha256"])):
        fail("source SHA-256 must be 64 lowercase hexadecimal characters")
    digest = hashlib.sha256(raw).hexdigest()
    if digest != entry["sha256"]:
        fail("source bytes differ from the reviewed manifest SHA-256")
    return digest


def add_geometry(material: dict, receipt: dict, run: HfmRun, source: dict, raw: bytes,
                 *, capacity_hash: str | None = None) -> dict:
    """Match a full plate stack to the exact instrument export or pair of exports."""
    entry = receipt["manifest_entry"]
    keys(source, {"path", "sha256"}, "geometry source")
    text(source["path"], "geometry path")
    geometry_hash = check_bytes(source, raw)
    geometry = load_json(raw, parse_float=Decimal)
    if not isinstance(geometry, dict):
        fail("matched geometry must be a JSON object")
    direct = "areal_density_kg_m2" in geometry
    balance = ("gross_mass_g", "tare_mass_g")
    rectangle = ("footprint_length_mm", "footprint_width_mm")
    if direct:
        mass_fields = ("areal_density_kg_m2",)
    else:
        mass_fields = ("mass_kg",) if "mass_kg" in geometry else balance
        mass_fields += ("area_m2",) if "area_m2" in geometry else rectangle
    # The weighing footprint and the plate's loaded contact area are independent observations.
    load_fields = ("normal_force_n", "loaded_area_m2")
    if "pressure_pa" in geometry:
        if any(key in geometry for key in load_fields):
            fail("supply pressure_pa or normal_force_n with loaded_area_m2, never both")
        pressure_fields = ("pressure_pa",)
    else:
        if not all(key in geometry for key in load_fields):
            fail("pressure requires pressure_pa or both normal_force_n and loaded_area_m2")
        pressure_fields = load_fields
    locks = {"conductivity_sha256": receipt["source_sha256"]}
    if capacity_hash is not None:
        locks["capacity_sha256"] = capacity_hash
    keys(geometry, {*locks, "specimen", "lot", "replicate",
                    "conditioning", "ply_count", *pressure_fields, "direction", "thickness_mm",
                    *mass_fields, "source", "retention_note", "evidence"}, "matched geometry")
    for key, digest in locks.items():
        if geometry[key] != digest:
            fail(f"geometry must identify the exact {key} of the instrument export")
    check_source(geometry["source"])
    for key in ("specimen", "lot", "replicate", "retention_note"):
        text(geometry[key], key)
    if geometry["conditioning"] != entry["conditioning"]:
        fail("conditioning differs between conductivity and geometry")
    if geometry["direction"] != "through_thickness":
        fail("the thermal layer requires through_thickness observations")
    if type(geometry["ply_count"]) is not int or geometry["ply_count"] < 1:
        fail("ply_count must be a positive integer for the complete tested stack")
    # Compare the printed gauges before converting JSON numbers to binary64.
    if geometry["thickness_mm"] != run.thickness_mm:
        fail("geometry does not match the instrument thickness")
    # Subtract the printed balance readings before rounding to binary64. Keep
    # the original observations separate from the SI conversions in the receipt.
    readings = {}
    for key in (*pressure_fields, "thickness_mm", *mass_fields):
        value = geometry[key]
        if key in balance or key in rectangle:
            readings[key] = decimal(str(value), key)
            if key == "tare_mass_g" and readings[key] < 0:
                fail("tare_mass_g must be nonnegative")
        if isinstance(value, Decimal):
            value = float(value)
        geometry[key] = finite(value, key, positive=key != "tare_mass_g")
    evidence = geometry["evidence"]
    if evidence not in ("estimate", "measured"):
        fail("use measured for matched observations or estimate for a synthetic example")

    # All quantities describe the complete plate stack. No single-ply or free-loft inference.
    converted = {}
    if direct:
        areal = geometry["areal_density_kg_m2"]
        method = "Source-reported conditioned mass per area of the complete stack"
    else:
        method = "Conditioned specimen mass divided by actual footprint area of the complete stack"
        if "gross_mass_g" in readings:
            net = Fraction(readings["gross_mass_g"]) - Fraction(readings["tare_mass_g"] or 0)
            converted["mass_kg"] = finite(float(net / 1000), "net mass", positive=True)
            method += ". Net kg from (gross_mass_g - tare_mass_g) / 1000"
        if "footprint_length_mm" in readings:
            area = Fraction(readings["footprint_length_mm"]) * Fraction(readings["footprint_width_mm"])
            converted["area_m2"] = finite(float(area / 1_000_000), "footprint area", positive=True)
            method += ". Rectangular m² from footprint_length_mm × footprint_width_mm / 1000000"
        stack = {**geometry, **converted}
        areal = finite(stack["mass_kg"] / stack["area_m2"], "areal density", positive=True)
    thickness_m = finite(float(run.thickness_mm) * 0.001, "plate thickness in metres", positive=True)
    density = finite(areal / thickness_m, "bulk density", positive=True)
    common = {key: str(geometry[key]) for key in ("specimen", "conditioning", "lot", "replicate",
              "ply_count", *pressure_fields, "direction", *mass_fields, "thickness_mm")}
    common.update({key: str(value) for key, value in {**readings, **converted}.items()})
    matched = {"geometry": geometry, "geometry_sha256": geometry_hash,
               "areal_density_kg_m2": areal, "bulk_density_kg_m3": density, **converted}
    gauge = "Full HFM specimen under plate pressure, not unloaded clearance"
    if "pressure_pa" not in geometry:
        pressure = finite(geometry["normal_force_n"] / geometry["loaded_area_m2"],
                          "mean plate pressure", positive=True)
        basis = "Mean normal pressure from normal_force_n / loaded_area_m2"
        common.update(pressure_pa=str(pressure), pressure_basis=basis)
        matched.update(pressure_pa=pressure, pressure_basis=basis)
        gauge += f". Mean pressure from {common['normal_force_n']} N over {common['loaded_area_m2']} m² of loaded contact."
    common.update(locks, geometry_sha256=geometry_hash, gauge_scope=gauge)
    response = material["thermal_response"]
    response["specimen"] = geometry["specimen"]
    for observation in (response["conductivity"], material["properties"]["thickness"]):
        observation["conditions"].pop("scope")
        observation["conditions"].update(common, sample_name=run.sample_name)
        # A measured mass record cannot turn an estimated instrument run into a measurement.
        if evidence == "estimate":
            observation["evidence"] = "estimate"
    material["structure"].update(
        identity_scope="Complete conditioned plate stack identified by the conductivity run and mass/area record",
        missing_characterization="Specific heat, unloaded loft, mechanical coefficients and physical validation",
        geometry_retention_note=geometry["retention_note"])
    material["sources"]["geometry"] = geometry["source"]
    material["properties"]["areal_density"] = {
        "value": areal, "unit": "kg/m2", "evidence": evidence, "source": "geometry",
        "method": method, "conditions": common, "bounds": None}
    return matched


def add_storage(material: dict, receipt: dict, run: HfmRun, capacity_raw: bytes, geometry_raw: bytes) -> None:
    """Only a measurement record naming both original exports can join the two runs."""
    entry = receipt["manifest_entry"]
    spec = entry["matched_capacity"]
    keys(spec, {"path", "sha256", "sample_name", "source", "conditioning", "retention_note", "geometry"},
         "matched capacity")
    text(spec["path"], "capacity path")
    check_source(spec["source"])
    text(spec["retention_note"], "capacity retention note")
    capacity_hash = check_bytes(spec, capacity_raw)
    capacity = parse_run(capacity_raw, capacity=True)
    if capacity.sample_name != text(spec["sample_name"], "capacity sample name"):
        fail("heat capacity Sample Name differs from the reviewed identity")
    if capacity.thickness_mm != run.thickness_mm:
        fail("conductivity and heat capacity require identical instrument thicknesses")
    if spec["conditioning"] != entry["conditioning"]:
        fail("conditioning differs between conductivity and capacity")
    matched = add_geometry(material, receipt, run, spec["geometry"], geometry_raw, capacity_hash=capacity_hash)
    density = matched["bulk_density_kg_m3"]
    thickness_m = float(run.thickness_mm) * 0.001
    groups = grouped(capacity, entry["temperature_grouping"]["maximum_deviation_c"])
    low = max(receipt["groups"][0]["temperature_c"], groups[0]["temperature_c"])
    high = min(receipt["groups"][-1]["temperature_c"], groups[-1]["temperature_c"])
    if low >= high:
        fail("thermal observations have no common nonzero temperature range")
    points, storage = [], []
    for g in groups:
        sd = g["standard_deviation"]
        points.append({"temperature_c": g["temperature_c"],
                       "mean": finite(g["mean"] / density, "specific heat", positive=True),
                       "standard_deviation": None if sd is None else finite(sd / density, "specific heat SD")})
        # Volumetric capacity already describes the complete stack under the plates.
        storage.append({"temperature_c": g["temperature_c"], "mean": g["mean"] * thickness_m,
                        "standard_deviation": None if sd is None else sd * thickness_m})

    material["structure"].update(
        identity_scope="Complete conditioned plate stack identified by both instrument runs and the mass/area record",
        missing_characterization="Unloaded loft, mechanical coefficients and physical validation",
        capacity_retention_note=spec["retention_note"])
    material["sources"]["capacity"] = spec["source"]
    response = material["thermal_response"]
    common = material["properties"]["areal_density"]["conditions"]
    response["specific_heat"] = {
        "unit": "J/(kg*K)", "evidence": "estimate", "source": "capacity",
        "method": "Mean volumetric Spc Heat divided by matched bulk density. SD uses the same conversion and excludes geometry uncertainty.",
        "conditions": {**common, "instrument": capacity.instrument, "instrument_serial": capacity.instrument_serial,
                       "sample_name": capacity.sample_name, "source_sha256": capacity_hash,
                       "temperature_grouping": response["conductivity"]["conditions"]["temperature_grouping"],
                       "reading_counts_by_temperature": json.dumps({str(g["temperature_c"]): g["reading_count"] for g in groups}, sort_keys=True)},
        "points": points}
    receipt["matched_capacity"] = {
        "columns": ["Mean Temp (C)", "Enthalpy (J/m³)", "Spc Heat (J/(m³K))"],
        "rows": capacity.rows, "groups": groups, **matched,
        "source_sha256": capacity_hash, "source_bytes": len(capacity_raw), "sample_name": capacity.sample_name,
        "instrument": capacity.instrument, "instrument_serial": capacity.instrument_serial,
        "thickness_mm": float(capacity.thickness_mm), "specific_heat_j_kg_k": points,
        "areal_heat_capacity_j_m2_k": storage, "common_temperature_c": [low, high]}
    retain_corners(receipt["matched_capacity"], capacity)


def convert(entry: dict, raw: bytes, *, capacity_raw: bytes | None = None,
            geometry_raw: bytes | None = None) -> tuple[dict, dict]:
    """Return a canonical Material and an acquisition receipt. Never mutate another specimen."""
    expected = {"id", "name", "form", "path", "sha256", "source", "sample_name",
                "conditioning", "temperature_grouping", "retention_note"}
    if "evidence" in entry:
        expected.add("evidence")
    if "matched_capacity" in entry:
        if capacity_raw is None or geometry_raw is None:
            fail("matched capacity requires both instrument and geometry evidence")
        expected.add("matched_capacity")
    elif capacity_raw is not None:
        fail("capacity evidence requires matched_capacity")
    elif geometry_raw is not None:
        expected.add("matched_geometry")
    keys(entry, expected, "run entry")
    evidence = entry.get("evidence", "estimate")
    if evidence not in ("estimate", "measured"):
        fail("run evidence must be estimate or measured")
    for key in ("id", "name", "path", "sample_name", "conditioning", "retention_note"):
        text(entry[key], key)
    if not isinstance(entry["form"], str) or entry["form"] not in FORMS:
        fail("HFM material must be a sheet/fill construction, not fiber or yarn")
    source = entry["source"]
    check_source(source)
    digest = check_bytes(entry, raw)
    policy = entry["temperature_grouping"]
    keys(policy, {"method", "maximum_deviation_c"}, "temperature grouping")
    if policy["method"] != "within_run_nearest_integer_c":
        fail("explicit within_run_nearest_integer_c grouping consent required")
    run = parse_conductivity(raw)
    if run.sample_name != entry["sample_name"]:
        fail("instrument Sample Name differs from the exact reviewed specimen identity")
    observations = grouped(run, policy["maximum_deviation_c"])
    conditions = {"specimen": run.sample_name, "conditioning": entry["conditioning"],
                  "gauge_scope": "Full HFM specimen between instrument contact plates; pressure and unloaded clearance unqualified",
                  "instrument": run.instrument, "instrument_serial": run.instrument_serial,
                  "source_sha256": digest,
                  "scope": "One HFM run; pressure, ply count and lot linkage are not established by this import"}
    material = {
        "id": entry["id"], "name": entry["name"], "form": entry["form"],
        "composition": [], "composition_complete": False,
        "structure": {
            "identity_scope": "Exact instrument run, not generic fiber or pooled conditioning group",
            "raw_source_sha256": digest,
            "retention_note": entry["retention_note"],
            "uncertainty_scope": "Within-run repeated-reading sample SD, not independent specimen SD, uncertainty of mean or confidence interval",
            "missing_characterization": "Matched mass/area, specific heat, ply count, pressure, lot, mechanical coefficients and physical validation",
        },
        "properties": {"thickness": {
            "value": float(run.thickness_mm), "unit": "mm", "evidence": evidence, "source": "hfm",
            "method": f"Instrument-reported full specimen thickness; {run.thickness_method}. Not inferred from density or another run",
            "conditions": conditions, "bounds": None}},
        "thermal_response": {
            "specimen": run.sample_name, "conditioning": entry["conditioning"],
            "conductivity": {
                "unit": "W/(m*K)", "evidence": evidence, "source": "hfm",
                "method": "Arithmetic mean of printed Average Cond within this run at explicitly grouped nearest-integer temperatures; interpolation remains an estimate",
                "conditions": {**conditions,
                    "temperature_grouping": json.dumps(policy, sort_keys=True, separators=(",", ":")),
                    "reading_counts_by_temperature": json.dumps({str(p["temperature_c"]): p["reading_count"] for p in observations}, sort_keys=True),
                    "variability": "Within-run sample SD (n-1); repeated setpoints are not independent specimen replicates"},
                "points": [{key: p[key] for key in ("temperature_c", "mean", "standard_deviation")}
                           for p in observations]}},
        "sources": {"hfm": source},
    }
    receipt = {"material_id": entry["id"], "source": source, "source_sha256": digest,
               "source_bytes": len(raw), "sample_name": run.sample_name,
               "instrument": run.instrument, "instrument_serial": run.instrument_serial,
               "thickness_mm": float(run.thickness_mm), "thickness_method": run.thickness_method,
               "columns": ["Mean Temp (C)", "Upper Cond (W/mK)", "Lower Cond (W/mK)", "Average Cond (W/mK)"],
               "rows": run.rows, "groups": observations, "manifest_entry": entry,
               "transient_ready": False, "mechanics_ready": False,
               "physical_validation_claimed": False}
    retain_corners(receipt, run)
    if capacity_raw is not None:
        add_storage(material, receipt, run, capacity_raw, geometry_raw)
    elif geometry_raw is not None:
        receipt["matched_geometry"] = add_geometry(material, receipt, run, entry["matched_geometry"], geometry_raw)
    return material, receipt


def prepare(manifest: dict, base: Path) -> tuple[dict, dict, dict[str, bytes]]:
    """Validate all sources before creating any output directory; no symlink/path escape."""
    keys(manifest, {"schema", "runs"}, "HFM manifest")
    if manifest["schema"] != "ftx-hfm-import/1":
        fail("unsupported HFM manifest schema")
    entries = manifest["runs"]
    if not isinstance(entries, list) or not 1 <= len(entries) <= MAX_RUNS:
        fail("manifest needs 1..128 runs")
    base = base.resolve(strict=True)
    materials, receipts, evidence = [], [], {}
    ids, samples, paths = set(), set(), set()
    total = 0
    def read_source(entry: dict) -> bytes:
        nonlocal total
        if not isinstance(entry, dict):
            fail("source entry must be an object")
        relative = Path(text(entry.get("path"), "path"))
        path = (base / relative).resolve(strict=True)
        if relative.is_absolute() or not path.is_relative_to(base) or not path.is_file():
            fail("source must be a file within the manifest directory")
        if path in paths:
            fail("duplicate source path is not another replicate")
        paths.add(path)
        with path.open("rb") as stream:
            raw = stream.read(MAX_SOURCE + 1)
        total += len(raw)
        if total > MAX_TOTAL:
            fail("source batch exceeds 32 MiB")
        digest = hashlib.sha256(raw).hexdigest()
        if digest in evidence:
            fail("duplicate source bytes are not another replicate")
        evidence[digest] = raw
        return raw

    for entry in entries:
        raw = read_source(entry)
        capacity_raw = geometry_raw = None
        if "matched_capacity" in entry:
            if "matched_geometry" in entry:
                fail("use only matched_capacity.geometry when a capacity export is supplied")
            spec = entry["matched_capacity"]
            capacity_raw = read_source(spec)
            geometry_raw = read_source(spec.get("geometry"))
        elif "matched_geometry" in entry:
            geometry_raw = read_source(entry["matched_geometry"])
        material, receipt = convert(entry, raw, capacity_raw=capacity_raw, geometry_raw=geometry_raw)
        names = {receipt["sample_name"]}
        if "matched_capacity" in receipt:
            names.add(receipt["matched_capacity"]["sample_name"])
        if material["id"] in ids or names & samples:
            fail("duplicate material, Sample Name or source bytes are not another replicate")
        ids.add(material["id"])
        samples.update(names)
        materials.append(material)
        receipts.append(receipt)
    # Catalog order never depends on filesystem enumeration or manifest order.
    materials.sort(key=lambda m: m["id"])
    receipts.sort(key=lambda r: r["material_id"])
    return ({"schema": "ftx-textile-catalog/1", "materials": materials},
            {"schema": "ftx-hfm-acquisition/1", "complete": True, "runs": receipts}, evidence)


def publish(manifest_path: Path, destination: Path, *, allow_estimates: bool = False) -> dict:
    if type(allow_estimates) is not bool:
        fail("selection estimate consent must be boolean")
    with manifest_path.open("rb") as stream:
        manifest = load_json(stream.read(MAX_MANIFEST + 1))
    catalog, receipt, evidence = prepare(manifest, manifest_path.parent)
    if allow_estimates:
        receipt["selection_allow_estimates"] = True
    # Exclusive directory creation is the publication boundary. Validation failures leave nothing;
    # I/O failures may leave an incomplete directory without the completion receipt, never replace it.
    destination.mkdir(exist_ok=False)
    (destination / "evidence").mkdir()
    (destination / "selections").mkdir()
    geometry_hashes = {r[key]["geometry_sha256"] for r in receipt["runs"]
                       for key in ("matched_capacity", "matched_geometry") if key in r}
    for digest, raw in sorted(evidence.items()):
        extension = "json" if digest in geometry_hashes else "tst"
        with (destination / "evidence" / f"{digest}.{extension}").open("xb") as stream:
            stream.write(raw)
    for material in catalog["materials"]:
        # Source hashes are bounded filenames; specimen IDs may contain path separators.
        digest = material["structure"]["raw_source_sha256"]
        selection = {"id": material["id"], "record": material, "allow_estimates": allow_estimates}
        with (destination / "selections" / f"{digest}.json").open("x", encoding="utf-8") as stream:
            json.dump(selection, stream, ensure_ascii=False, allow_nan=False, sort_keys=True, indent=2)
            stream.write("\n")
    for name, value in (("catalog.json", catalog), ("acquisition.json", receipt)):
        with (destination / name).open("x", encoding="utf-8") as stream:
            json.dump(value, stream, ensure_ascii=False, allow_nan=False, sort_keys=True, indent=2)
            stream.write("\n")
    return receipt


def main(argv=None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("manifest", type=Path)
    parser.add_argument("--out", type=Path, required=True, help="new immutable output directory")
    parser.add_argument("--allow-estimates", action="store_true",
                        help="explicitly admit estimates including interpolation in the exported selections")
    args = parser.parse_args(argv)
    try:
        receipt = publish(args.manifest, args.out, allow_estimates=args.allow_estimates)
    except (ValueError, OSError) as error:
        print(f"HFM import refused: {error}", file=sys.stderr)
        return 2
    print(json.dumps({"catalog": str(args.out / "catalog.json"), "runs": len(receipt["runs"]),
                      "selections": [{"material_id": run["material_id"],
                                      "path": str(args.out / "selections" / f'{run["source_sha256"]}.json')}
                                     for run in receipt["runs"]],
                      "mechanical_or_transient_readiness_claimed": False}, sort_keys=True))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
