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

while [[ $# -gt 0 ]]; do
  case "$1" in
    --bin) FTX_BIN="${2:?missing --bin}"; shift 2 ;;
    --warmups) WARMUPS="${2:?missing --warmups}"; shift 2 ;;
    --runs) RUNS="${2:?missing --runs}"; shift 2 ;;
    --garments) GARMENTS="${2:?missing --garments}"; shift 2 ;;
    --out) OUT_JSON="${2:?missing --out}"; shift 2 ;;
    -h|--help)
      echo "Usage: $0 [--bin PATH] [--warmups N] [--runs N] [--garments bolero,trousers] [--out BENCH.json]"
      exit 0
      ;;
    *) echo "ERROR: unknown option '$1'" >&2; exit 2 ;;
  esac
done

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

TMP_WORK="$(mktemp -d)"
trap 'rm -rf "$TMP_WORK"' EXIT

export FTX_ANNY_MODEL="$ANNY_MODEL"
"$FTX_BIN" measure reference --stature-mm 920 --age-months 30 --out "$TMP_WORK/ref920.json" >/dev/null

python3 - "$FTX_BIN" "$TMP_WORK" "$WARMUPS" "$RUNS" "$GARMENTS" "$MODEL_SHA" "$OUT_JSON" <<'PY'
import json, math, os, platform, subprocess, sys, time

ftx_bin, work, warmups_s, runs_s, garments_s, model_sha, out_json = sys.argv[1:]
warmups = int(warmups_s)
runs = int(runs_s)
garments = [g.strip() for g in garments_s.split(",") if g.strip()]
if runs < 1 or warmups < 0:
    raise SystemExit("REFUSED: --runs must be >= 1 and --warmups >= 0")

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
commit_sha = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()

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
    pat_files = [f for f in os.listdir(out_dir) if f.endswith(".json") and "fit" not in f]
    fit_files = [f for f in os.listdir(out_dir) if f.endswith(".json") and "fit" in f]
    pat_path = os.path.join(out_dir, "pattern.json") if os.path.exists(os.path.join(out_dir, "pattern.json")) else os.path.join(out_dir, sorted(pat_files)[0])
    fit_path = os.path.join(out_dir, "fit_spec.json") if os.path.exists(os.path.join(out_dir, "fit_spec.json")) else (os.path.join(out_dir, sorted(fit_files)[0]) if fit_files else None)
    return pat_path, fit_path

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
            "--self-contact-mm", "2",
            "--out", drape_out,
            "--json",
        ]
        if fit_spec:
            cmd.extend(["--fit", fit_spec])
        t0 = time.monotonic()
        proc = subprocess.run(cmd, capture_output=True, text=True)
        dt = time.monotonic() - t0
        if proc.returncode != 0:
            raise SystemExit(f"REFUSED: {g} run {tag} exited {proc.returncode}: {proc.stderr or proc.stdout}")
        payload = json.loads(proc.stdout)
        rep = payload.get("result", payload)
        gating = rep.get("gating_flags", rep.get("gating", []))
        settled = rep.get("settled", True)
        if gating or not settled:
            raise SystemExit(f"REFUSED: {g} run {tag} failed drape gate (settled={settled}, gating={gating})")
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
    "anny_model_sha256": model_sha,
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
    with open(out_json, "w") as f:
        f.write(encoded + "\n")
print(encoded)
PY
