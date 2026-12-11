#!/usr/bin/env bash
# Reproducible local-Anny (+ NeDO + optional FFmpeg/OpenCV/session-timing) ignored-test runner.
#
# Pre-flights pinned external Anny assets against tools/body-model/PIN.md (fail-closed on missing
# or corrupted bytes), compiles the release test binaries, executes each binary locally against
# FTX_ANNY_MODEL and FTX_ANNY_FULL_REFERENCE with --include-ignored --test-threads=1, refuses any
# zero-run or leftover-ignored pass, and emits a structured JSON verification receipt.
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$REPO_ROOT"

EXPECTED_ANNY_SHA256="8f0bb151ba19975437147d239b7ff237642a7fa63659a6fac49fa23c299a0915"
EXPECTED_FULLREF_SHA256="8d019f3aca6597bb2be99629676fd746a0385ca33ff7ed703c05e38141a10782"

ANNY_MODEL="${FTX_ANNY_MODEL:-$HOME/.cache/franken_textiles/anny-0.6.1-default.ftxbody}"
ANNY_FULLREF="${FTX_ANNY_FULL_REFERENCE:-$HOME/.cache/franken_textiles/anny-0.6.1-full-vertices.bin}"
NEDO_WEIGHTS="${FTX_NEDO_WEIGHTS:-$REPO_ROOT/showcase/public/live/nedo-2026-12-05.ftxnedo}"
TARGET_DIR="${CARGO_TARGET_DIR:-$REPO_ROOT/target}"

WITH_NEDO=1
WITH_FFMPEG=0
WITH_OPENCV=0
WITH_SESSION_TIMING=0
PREFLIGHT_ONLY=0
NO_BUILD=0
CONTINUE_ON_FAILURE=0
FILTER=""
OUT_JSON=""
JOBS="2"

while [[ $# -gt 0 ]]; do
  case "$1" in
    --no-nedo) WITH_NEDO=0; shift ;;
    --with-nedo) WITH_NEDO=1; shift ;;
    --with-ffmpeg) WITH_FFMPEG=1; shift ;;
    --with-opencv) WITH_OPENCV=1; shift ;;
    --with-session-timing) WITH_SESSION_TIMING=1; shift ;;
    --preflight-only) PREFLIGHT_ONLY=1; shift ;;
    --no-build) NO_BUILD=1; shift ;;
    --continue-on-failure) CONTINUE_ON_FAILURE=1; shift ;;
    --filter) FILTER="${2:?missing filter value}"; shift 2 ;;
    --out) OUT_JSON="${2:?missing --out path}"; shift 2 ;;
    --target-dir) TARGET_DIR="${2:?missing --target-dir path}"; shift 2 ;;
    -j|--jobs) JOBS="${2:?missing jobs count}"; shift 2 ;;
    -h|--help)
      sed -n '2,9p' "$0"
      echo "Usage: $0 [--no-nedo] [--with-ffmpeg] [--with-opencv] [--with-session-timing] [--preflight-only] [--no-build] [--filter STR] [--out RECEIPT.json] [--target-dir DIR] [-j N]"
      exit 0
      ;;
    *)
      echo "ERROR: unknown option '$1'" >&2
      exit 2
      ;;
  esac
done

sha256_file() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | awk '{print $1}'
  else
    shasum -a 256 "$1" | awk '{print $1}'
  fi
}

verify_pinned_asset() {
  local label="$1" path="$2" expected="$3"
  if [[ ! -f "$path" ]]; then
    echo "REFUSED: missing pinned $label at '$path' (see tools/body-model/PIN.md)" >&2
    exit 1
  fi
  local actual
  actual="$(sha256_file "$path")"
  if [[ -n "$expected" && "$actual" != "$expected" ]]; then
    echo "REFUSED: $label SHA-256 mismatch at '$path': expected $expected, got $actual" >&2
    exit 1
  fi
  printf '%s' "$actual"
}

MODEL_SHA="$(verify_pinned_asset "Anny model" "$ANNY_MODEL" "$EXPECTED_ANNY_SHA256")"
FULLREF_SHA="$(verify_pinned_asset "Anny full-vertices reference" "$ANNY_FULLREF" "$EXPECTED_FULLREF_SHA256")"
NEDO_SHA=""
if [[ "$WITH_NEDO" -eq 1 ]]; then
  if [[ ! -f "$NEDO_WEIGHTS" ]]; then
    echo "REFUSED: missing NeDO weights at '$NEDO_WEIGHTS' (pass --no-nedo to skip NeDO lane)" >&2
    exit 1
  fi
  NEDO_SHA="$(sha256_file "$NEDO_WEIGHTS")"
fi

if [[ "$PREFLIGHT_ONLY" -eq 1 ]]; then
  echo "preflight OK: anny_model=$MODEL_SHA anny_full_ref=$FULLREF_SHA nedo_weights=${NEDO_SHA:-skipped}"
  exit 0
fi

# Exact verified target list: 9 Anny-backed test binaries (32 #[ignore] tests) + optional lanes.
TARGETS=(
  "ftx-body:anny_parity"
  "ftx-body:drape_poses"
  "ftx-body:fit_tape"
  "ftx-body:independent_tape_qualification"
  "ftx-body:knit_shell_anny"
  "ftx-drape:kat_elastic"
  "ftx-drape:kat_fitted"
  "ftx-cli:body_model_fit"
  "ftx-cli:round_workflow"
)
if [[ "$WITH_NEDO" -eq 1 ]]; then
  TARGETS+=("ftx-conformance:nedo_conformance")
fi
if [[ "$WITH_FFMPEG" -eq 1 ]]; then
  TARGETS+=("ftx-cli:video_decode_workflow")
fi
if [[ "$WITH_OPENCV" -eq 1 ]]; then
  TARGETS+=("ftx-cli:camera_image_workflow" "ftx-cli:photo_charuco_workflow")
fi
if [[ "$WITH_SESSION_TIMING" -eq 1 ]]; then
  TARGETS+=("ftx-wasm:session_timing")
fi

# Check free disk before building locally unless --no-build is set.
if [[ "$NO_BUILD" -eq 0 && -x "$(command -v sbh 2>/dev/null || true)" ]]; then
  if ! sbh check --need 20G >/dev/null 2>&1; then
    echo "WARNING: local free disk below 20G; proceeding with bounded cargo build into $TARGET_DIR" >&2
  fi
fi

export FTX_ANNY_MODEL="$ANNY_MODEL"
export FTX_ANNY_FULL_REFERENCE="$ANNY_FULLREF"
export FTX_NEDO_WEIGHTS="$NEDO_WEIGHTS"
export CARGO_HTTP_USER_AGENT="OpenAI File Downloader, XaiImageApiFetch/1.0"
if [[ -x "$TARGET_DIR/release/ftx" ]]; then
  export FTX_TEST_BIN="$TARGET_DIR/release/ftx"
fi

COMMIT_SHA="$(git rev-parse HEAD)"
TMP_RESULTS="$(mktemp)"
trap 'rm -f "$TMP_RESULTS"' EXIT

TOTAL_PASSED=0
TOTAL_FAILED=0
TOTAL_IGNORED=0

for spec in "${TARGETS[@]}"; do
  pkg="${spec%%:*}"
  test_name="${spec#*:}"
  echo "=== [$pkg::$test_name] ===" >&2

  bin_path=""
  if [[ "$NO_BUILD" -eq 0 ]]; then
    bin_path="$(CARGO_TARGET_DIR="$TARGET_DIR" cargo test --no-run --release --locked -j "$JOBS" \
      -p "$pkg" --test "$test_name" --message-format=json \
      | python3 -c '
import json, os, sys
target, target_dir = sys.argv[1], sys.argv[2]
found = ""
for line in sys.stdin:
    line = line.strip()
    if not line.startswith("{"): continue
    msg = json.loads(line)
    if msg.get("reason") == "compiler-artifact" and msg.get("target", {}).get("name") == target and msg.get("executable"):
        found = msg["executable"]
if found and not os.path.exists(found):
    marker = "/release/"
    idx = found.find(marker)
    if idx != -1:
        mapped = os.path.join(target_dir, "release", found[idx + len(marker):])
        if os.path.exists(mapped):
            found = mapped
print(found)
' "$test_name" "$TARGET_DIR")"
  fi
  if [[ -z "$bin_path" || ! -x "$bin_path" ]]; then
    bin_path="$(find "$TARGET_DIR/release" -maxdepth 5 -type f -executable -name "${test_name}-*" -printf '%T@ %p\n' 2>/dev/null | sort -rn | head -n 1 | awk '{print $2}' || true)"
  fi

  if [[ -z "$bin_path" || ! -x "$bin_path" ]]; then
    echo "REFUSED: executable for $pkg::$test_name not found after build" >&2
    exit 1
  fi

  bin_sha="$(sha256_file "$bin_path")"
  t0_ms="$(python3 -c 'import time; print(int(time.monotonic()*1000))')"

  test_args=(--include-ignored --test-threads=1)
  if [[ -n "$FILTER" ]]; then
    test_args=("$FILTER" "${test_args[@]}")
  fi

  set +e
  run_out="$("$bin_path" "${test_args[@]}" 2>&1)"
  rc=$?
  set -e
  t1_ms="$(python3 -c 'import time; print(int(time.monotonic()*1000))')"
  elapsed_ms=$((t1_ms - t0_ms))
  echo "$run_out" >&2

  read -r passed failed ignored < <(python3 -c '
import re, sys
txt = sys.stdin.read()
m = re.search(r"test result:\s+\w+\.\s+(\d+)\s+passed;\s+(\d+)\s+failed;\s+(\d+)\s+ignored;", txt)
if not m:
    print("0 1 0")
else:
    print(m.group(1), m.group(2), m.group(3))
' <<< "$run_out")

  TOTAL_PASSED=$((TOTAL_PASSED + passed))
  TOTAL_FAILED=$((TOTAL_FAILED + failed))
  TOTAL_IGNORED=$((TOTAL_IGNORED + ignored))

  python3 -c '
import json, sys
rec = {
    "package": sys.argv[1],
    "test_target": sys.argv[2],
    "executable_sha256": sys.argv[3],
    "exit_code": int(sys.argv[4]),
    "passed": int(sys.argv[5]),
    "failed": int(sys.argv[6]),
    "ignored": int(sys.argv[7]),
    "elapsed_ms": int(sys.argv[8]),
}
print(json.dumps(rec))
' "$pkg" "$test_name" "$bin_sha" "$rc" "$passed" "$failed" "$ignored" "$elapsed_ms" >> "$TMP_RESULTS"

  if [[ "$rc" -ne 0 || "$failed" -gt 0 ]]; then
    echo "FAILED: $pkg::$test_name exited $rc (passed=$passed failed=$failed ignored=$ignored)" >&2
    if [[ "$CONTINUE_ON_FAILURE" -eq 0 ]]; then
      exit 1
    fi
  fi
  if [[ "$ignored" -gt 0 ]]; then
    echo "REFUSED: $pkg::$test_name left $ignored ignored test(s) unexecuted" >&2
    if [[ "$CONTINUE_ON_FAILURE" -eq 0 ]]; then
      exit 1
    fi
  fi
done

# Fail-closed zero-run guard: NEVER report green if zero tests actually ran.
if [[ "$TOTAL_PASSED" -eq 0 && "$TOTAL_FAILED" -eq 0 ]]; then
  echo "REFUSED: zero-run guard triggered (total passed == 0; check --filter '$FILTER')" >&2
  exit 1
fi
if [[ -z "$FILTER" && $((TOTAL_PASSED + TOTAL_FAILED)) -lt 32 ]]; then
  echo "REFUSED: expected at least 32 Anny-lane tests executed without --filter, got $((TOTAL_PASSED + TOTAL_FAILED))" >&2
  exit 1
fi

RECEIPT="$(python3 -c '
import json, platform, sys
rows = [json.loads(line) for line in open(sys.argv[1]) if line.strip()]
receipt = {
    "schema": "ftx-anny-test-receipt/1",
    "commit_sha": sys.argv[2],
    "anny_model_sha256": sys.argv[3],
    "anny_full_reference_sha256": sys.argv[4],
    "nedo_weights_sha256": sys.argv[5] or None,
    "host_arch": platform.machine(),
    "host_os": platform.system(),
    "filter": sys.argv[6] or None,
    "total_passed": int(sys.argv[7]),
    "total_failed": int(sys.argv[8]),
    "total_ignored": int(sys.argv[9]),
    "targets": rows,
    "fit_claim": False,
}
print(json.dumps(receipt, indent=2))
' "$TMP_RESULTS" "$COMMIT_SHA" "$MODEL_SHA" "$FULLREF_SHA" "$NEDO_SHA" "$FILTER" "$TOTAL_PASSED" "$TOTAL_FAILED" "$TOTAL_IGNORED")"

if [[ -n "$OUT_JSON" ]]; then
  printf '%s\n' "$RECEIPT" > "$OUT_JSON"
fi
printf '%s\n' "$RECEIPT"

if [[ "$TOTAL_FAILED" -gt 0 || "$TOTAL_IGNORED" -gt 0 ]]; then
  echo "FAILED: Anny test suite finished with failed=$TOTAL_FAILED ignored=$TOTAL_IGNORED (passed=$TOTAL_PASSED)" >&2
  exit 1
fi
