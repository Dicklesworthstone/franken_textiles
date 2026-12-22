#!/usr/bin/env bash
# Fingerprinted native G2 cloth-drape benchmark harness (Plan §11.7).
#
# Runs N warmups + M retained runs of the flagship 92 cm reference toddler bolero and trousers
# with --self-contact-mm 2, verifies gating: [] and settled: true on every retained run, computes
# p50/p95/min/max/IQR, and explicitly labels whether the host is Apple-Silicon M4-class hardware
# (never conflating x86_64/EPYC timings with the Plan §11.7 M4 < 60 s native budget).
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

EXPECTED_ANNY_SHA256="8f0bb151ba19975437147d239b7ff237642a7fa63659a6fac49fa23c299a0915"
FTX_BIN="${FTX_BIN:-$REPO_ROOT/target/release/ftx}"
ANNY_MODEL="${FTX_ANNY_MODEL:-$HOME/.cache/franken_textiles/anny-0.6.1-default.ftxbody}"
WARMUPS=3
RUNS=20
GARMENTS="bolero,trousers"
OUT_JSON=""
KEEP_WORK=""

while [[ $# -gt 0 ]]; do
  case "$1" in
    --bin) FTX_BIN="${2:?missing --bin}"; shift 2 ;;
    --warmups) WARMUPS="${2:?missing --warmups}"; shift 2 ;;
    --runs) RUNS="${2:?missing --runs}"; shift 2 ;;
    --garments) GARMENTS="${2:?missing --garments}"; shift 2 ;;
    --out) OUT_JSON="${2:?missing --out}"; shift 2 ;;
    --keep-work) KEEP_WORK="${2:?missing --keep-work directory}"; shift 2 ;;
    -h|--help)
      echo "Usage: $0 [--bin PATH] [--warmups N] [--runs N] [--garments bolero,trousers] [--out BENCH.json] [--keep-work NEW_DIR]"
      exit 0
      ;;
    *) echo "ERROR: unknown option '$1'" >&2; exit 2 ;;
  esac
done

if [[ -n "$OUT_JSON" && ( -e "$OUT_JSON" || -L "$OUT_JSON" ) ]]; then
  echo "REFUSED: benchmark report already exists at '$OUT_JSON'. Choose a new output path." >&2
  exit 1
fi
if [[ ! -x "$FTX_BIN" ]]; then
  echo "REFUSED: ftx binary not executable at '$FTX_BIN'" >&2
  exit 1
fi
if [[ ! -f "$ANNY_MODEL" ]]; then
  echo "REFUSED: missing Anny model at '$ANNY_MODEL'" >&2
  exit 1
fi
MODEL_SHA="$(sha256sum "$ANNY_MODEL" 2>/dev/null | awk '{print $1}' || shasum -a 256 "$ANNY_MODEL" | awk '{print $1}')"
if [[ "$MODEL_SHA" != "$EXPECTED_ANNY_SHA256" ]]; then
  echo "REFUSED: Anny model SHA-256 mismatch: expected $EXPECTED_ANNY_SHA256, got $MODEL_SHA" >&2
  exit 1
fi

if [[ -n "$KEEP_WORK" ]]; then
  mkdir -- "$KEEP_WORK"
  TMP_WORK="$KEEP_WORK"
else
  TMP_WORK="$(mktemp -d)"
  trap 'rm -rf "$TMP_WORK"' EXIT
fi

export FTX_ANNY_MODEL="$ANNY_MODEL"
"$FTX_BIN" measure reference --stature-mm 920 --age-months 30 --out "$TMP_WORK/ref920.json" >/dev/null

python3 - "$FTX_BIN" "$TMP_WORK" "$WARMUPS" "$RUNS" "$GARMENTS" "$MODEL_SHA" "$OUT_JSON" <<'PY'
import hashlib, json, math, os, platform, subprocess, sys, time

ftx_bin, work, warmups_s, runs_s, garments_s, model_sha, out_json = sys.argv[1:]
ftx_bin = os.path.abspath(ftx_bin)
warmups = int(warmups_s)
runs = int(runs_s)
garments = [g.strip() for g in garments_s.split(",") if g.strip()]
if runs < 1 or warmups < 0 or not garments or len(set(garments)) != len(garments):
    raise SystemExit("REFUSED: need distinct garments, --runs >= 1 and --warmups >= 0")

def cpu_model():
    if os.path.exists("/proc/cpuinfo"):
        for line in open("/proc/cpuinfo"):
            if line.lower().startswith("model name"):
                return line.split(":", 1)[1].strip()
    try:
        return subprocess.check_output(["sysctl", "-n", "machdep.cpu.brand_string"], text=True).strip()
    except Exception:
        return platform.processor() or platform.machine()

cpu = cpu_model()
is_m4 = ("Apple M4" in cpu) or (platform.system() == "Darwin" and platform.machine() == "arm64" and "M4" in cpu)
# A released binary is measured outside a checkout: name the commit it was built from.
commit_sha = os.environ.get("FTX_BENCH_COMMIT") or subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
with open(ftx_bin, "rb") as binary:
    digest = hashlib.sha256()
    for chunk in iter(lambda: binary.read(1024 * 1024), b""):
        digest.update(chunk)

def percentile(sorted_xs, p):
    if len(sorted_xs) == 1:
        return sorted_xs[0]
    idx = (len(sorted_xs) - 1) * p
    lo = math.floor(idx)
    hi = math.ceil(idx)
    return sorted_xs[lo] + (idx - lo) * (sorted_xs[hi] - sorted_xs[lo])

def draft_garment(g):
    out_dir = os.path.join(work, f"draft_{g}")
    if g == "bolero":
        prog = "zouave_bolero"
    elif g == "trousers":
        prog = "zouave_trousers"
    else:
        raise SystemExit(f"REFUSED: unsupported garment '{g}' (expected bolero or trousers)")
    cmd = [ftx_bin, "draft", prog, "--measurements", os.path.join(work, "ref920.json"), "--out", out_dir]
    subprocess.run(cmd, check=True, stdout=subprocess.DEVNULL)
    return os.path.join(out_dir, "pattern.json"), os.path.join(out_dir, "fit_spec.json")

with open(os.path.join(work, "ref920.json"), "rb") as measurements:
    measurements_sha = hashlib.sha256(measurements.read()).hexdigest()

def check_drape(payload, directory, label, pattern):
    if (payload.get("schema") != "ftx-cli/1" or payload.get("command") != "drape"
            or payload.get("ok") is not True or payload.get("exit") != 0):
        raise SystemExit(f"REFUSED: {label} missing successful drape envelope")
    with open(os.path.join(directory, "sim_report.json")) as f:
        saved = json.load(f)
    result = payload["result"]
    if (result.get("out") != directory or saved.get("pattern") != pattern
            or saved.get("measurements_sha256") != measurements_sha):
        raise SystemExit(f"REFUSED: {label} output, pattern or measurement identity mismatch")
    for source, report in (("CLI", result), ("sim_report.json", saved)):
        contact = report.get("self_contact") or {}
        numerical = report.get("numerical") or {}
        # Null means no nearby pair. A signed gap already accounts for both layers' thickness.
        gap = contact.get("nearby_min_final_gap_mm", math.nan)
        if (report.get("settled") is not True or report.get("gating") != []
                or numerical.get("settled") is not True or contact.get("enabled") is not True
                or (gap is not None and (type(gap) not in (float, int) or not math.isfinite(gap) or gap <= 0))
                or contact.get("audit") != "passed" or contact.get("thickness_mm") != 2):
            raise SystemExit(f"REFUSED: {label} failed {source} gate (settled={report.get('settled')}, "
                             f"numerical={numerical.get('settled')}, gating={report.get('gating')}, contact={contact})")
    if any(result[key] != saved[key] for key in ("numerical", "self_contact")):
        raise SystemExit(f"REFUSED: {label} CLI and saved solver reports disagree")
    # Outside the timed interval, check the native OBJ's one-based triangles and finite v xyz [rgb].
    count = 0
    faces, used = set(), set()
    with open(os.path.join(directory, "garment.obj")) as f:
        for number, line in enumerate(f, 1):
            fields = line.split()
            if not fields or fields[0].startswith("#"):
                continue
            kind, *values = fields
            if kind == "v":
                if len(values) not in (3, 6) or not all(math.isfinite(float(v)) for v in values):
                    raise SystemExit(f"REFUSED: {label} invalid garment vertex on line {number}")
                count += 1
            elif kind == "f":
                if len(values) != 3 or not all(v.isascii() and v.isdecimal() for v in values):
                    raise SystemExit(f"REFUSED: {label} invalid garment face on line {number}")
                face = tuple(sorted(map(int, values)))
                if not 1 <= face[0] < face[1] < face[2] <= count or face in faces:
                    raise SystemExit(f"REFUSED: {label} invalid or duplicate triangle on line {number}")
                faces.add(face)
                used.update(face)
            else:
                raise SystemExit(f"REFUSED: {label} unexpected garment record on line {number}")
    if not count or type(saved.get("vertices")) is not int or count != saved["vertices"]:
        raise SystemExit(f"REFUSED: {label} exported {count} of {saved.get('vertices')} garment vertices")
    if not faces or type(saved.get("faces")) is not int or len(faces) != saved["faces"]:
        raise SystemExit(f"REFUSED: {label} exported {len(faces)} of {saved.get('faces')} garment faces")
    if len(used) != count:
        raise SystemExit(f"REFUSED: {label} {count - len(used)} garment vertices have no face")

results = {}
for g in garments:
    pat, fit_spec = draft_garment(g)
    samples = []
    for i in range(warmups + runs):
        tag = f"w{i}" if i < warmups else f"r{i - warmups}"
        drape_out = os.path.join(work, f"drape_{g}_{tag}")
        cmd = [
            ftx_bin, "drape", pat,
            "--measurements", os.path.join(work, "ref920.json"),
            "--fit", fit_spec,
            "--self-contact-mm", "2",
            "--out", drape_out,
            "--json",
        ]
        t0 = time.monotonic()
        proc = subprocess.run(cmd, capture_output=True, text=True)
        dt = time.monotonic() - t0
        if proc.returncode != 0:
            raise SystemExit(f"REFUSED: {g} run {tag} exited {proc.returncode}: {proc.stderr or proc.stdout}")
        try:
            check_drape(json.loads(proc.stdout), drape_out, f"{g} run {tag}", pat)
        except (OSError, ValueError, KeyError, TypeError, AttributeError) as error:
            raise SystemExit(f"REFUSED: {g} run {tag} invalid drape output: {error}") from error
        if i >= warmups:
            samples.append(dt)
    xs = sorted(samples)
    q25 = percentile(xs, 0.25)
    q50 = percentile(xs, 0.50)
    q75 = percentile(xs, 0.75)
    q95 = percentile(xs, 0.95)
    results[g] = {
        "warmups": warmups,
        "retained_runs": runs,
        "samples_s": [round(x, 4) for x in samples],
        "min_s": round(xs[0], 4),
        "p50_s": round(q50, 4),
        "p95_s": round(q95, 4),
        "max_s": round(xs[-1], 4),
        "iqr_s": round(q75 - q25, 4),
        "plan_11_7_m4_budget_s": 60.0,
        "m4_budget_comparison_valid_on_this_host": is_m4,
        "under_60s_on_this_host": q50 < 60.0,
    }

report = {
    "schema": "ftx-native-g2-benchmark/1",
    "commit_sha": commit_sha,
    "ftx_binary_sha256": digest.hexdigest(),
    "anny_model_sha256": model_sha,
    "measurements_sha256": measurements_sha,
    "hardware_fingerprint": {
        "cpu_model": cpu,
        "logical_cores": os.cpu_count(),
        "os": platform.system(),
        "arch": platform.machine(),
        "is_m4_class_apple_silicon": is_m4,
        "hardware_class_label": "apple_silicon_m4_class" if is_m4 else "non_m4_host_do_not_conflate_with_plan_11_7_m4_budget",
    },
    "garments": results,
    "fit_claim": False,
}
encoded = json.dumps(report, indent=2)
if out_json:
    with open(out_json, "x") as f:
        f.write(encoded + "\n")
print(encoded)
PY
