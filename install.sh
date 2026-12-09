#!/usr/bin/env bash
# FrankenTextiles installer: `ftx` and `ftx-materials`, prebuilt and optimized for this machine.
#
#   curl -fsSL "https://raw.githubusercontent.com/Dicklesworthstone/franken_textiles/main/install.sh?$(date +%s)" | bash
#   curl -fsSL ".../install.sh?$(date +%s)" | bash -s -- --body-model    # plus the Anny body model drapes need
#
# Chooses the newest versioned release, else the rolling nightly build of main; the archive for this OS,
# libc and CPU (x86-64-v3 = AVX2/FMA/BMI2 when the CPU has them, apple-m1 on Apple silicon); checks its
# SHA-256 (and its Sigstore signature when cosign is installed); test-runs it here; then installs it.
# No prebuilt for this machine, or --from-source: builds with cargo and `-C target-cpu=native`.
# Linux, macOS and Windows (Git Bash/MSYS2). Native PowerShell: install.ps1.
set -euo pipefail
shopt -s lastpipe 2>/dev/null || true
umask 022

REPO="Dicklesworthstone/franken_textiles"
RELEASES="https://github.com/$REPO/releases"
MODEL_TAG="body-model-anny-0.6.1"
MODEL_NAME="anny-0.6.1-default.ftxbody"
MODEL_SHA256="8f0bb151ba19975437147d239b7ff237642a7fa63659a6fac49fa23c299a0915"   # tools/body-model/PIN.md
MODEL_BYTES=152042752
GLIBC_MIN="2.35"   # the gnu archives are built on Ubuntu 22.04; older glibc gets the static musl build

DEST="${FTX_INSTALL_DIR:-$HOME/.local/bin}"
VERSION=""; CPU=auto; BODY_MODEL=0; MODEL_ONLY=0; MODEL_PATH=""; FROM_SOURCE=0; SOURCE_DIR=""; ARCHIVE=""; SUMS=""
CHECK=0; FORCE=0; QUIET=0; DRY_RUN=0; ADD_TO_PATH=0

usage() {
  cat <<'EOF'
FrankenTextiles installer: ftx and ftx-materials, prebuilt and optimized for this machine.

Usage: install.sh [options]
  --dest DIR          install directory (default: $FTX_INSTALL_DIR or ~/.local/bin)
  --version TAG       a release tag (v0.1.0) or "nightly" (default: newest release, else nightly)
  --nightly           same as --version nightly
  --cpu auto|v3|baseline
                      x86-64 tier (default auto: v3 when the CPU has AVX2, FMA, BMI1/2, LZCNT, MOVBE, F16C)
  --body-model        also install the Anny 0.6.1 body model (145 MiB; drape, place, body, qualify need it)
  --model-path FILE   where to put it (default: $FTX_ANNY_MODEL or ~/.cache/franken_textiles/anny-0.6.1-default.ftxbody)
  --model-only        install only the body model; leave ftx as it is
  --from-source       build with cargo for this exact CPU (needs git and rustup) instead of downloading
  --source DIR        with --from-source: build this checkout instead of cloning
  --archive FILE      install this already-downloaded archive (offline); --sums SHA256SUMS checks it
  --sums FILE         SHA256SUMS for --archive
  --check             report the installed build against the newest one; install nothing
                      (exit 0 current, 10 update available, 11 not installed, 12 a source build we leave alone)
  --force             reinstall even when current; replace an ftx that has no build info (a source build)
  --add-to-path       append DEST to PATH in ~/.bashrc, ~/.zshrc and ~/.profile (those that exist)
  --dry-run           say what would be downloaded and installed, and stop
  --quiet             errors and warnings only
  -h, --help          this help
Proxies: curl honours HTTPS_PROXY / https_proxy.
Exit: 0 ok, 1 failed, 2 usage, 3 refused to replace a source build, 4 ftx ok but the body model not installed.
EOF
}

# ---------------------------------------------------------------------------------------------- output
if [ -t 2 ] && [ -z "${NO_COLOR:-}" ]; then
  C_B=$'\033[1;34m'; C_G=$'\033[0;32m'; C_Y=$'\033[1;33m'; C_R=$'\033[0;31m'; C_0=$'\033[0m'
else
  C_B=""; C_G=""; C_Y=""; C_R=""; C_0=""
fi
info() { [ "$QUIET" -eq 1 ] || printf '%s->%s %s\n' "$C_B" "$C_0" "$*" >&2; }
ok()   { [ "$QUIET" -eq 1 ] || printf '%sok%s %s\n' "$C_G" "$C_0" "$*" >&2; }
warn() { printf '%swarn%s %s\n' "$C_Y" "$C_0" "$*" >&2; }
err()  { printf '%serror%s %s\n' "$C_R" "$C_0" "$*" >&2; }
die()  { err "$*"; exit 1; }

while [ $# -gt 0 ]; do
  case "$1" in
    --dest|--version|--cpu|--model-path|--source|--archive|--sums)
      [ $# -ge 2 ] || { err "$1 needs a value"; usage >&2; exit 2; }
      case "$1" in
        --dest) DEST="$2" ;; --version) VERSION="$2" ;; --cpu) CPU="$2" ;; --model-path) MODEL_PATH="$2" ;;
        --source) SOURCE_DIR="$2" ;; --archive) ARCHIVE="$2" ;; --sums) SUMS="$2" ;;
      esac
      shift 2 ;;
    --nightly) VERSION=nightly; shift ;;
    --body-model) BODY_MODEL=1; shift ;;
    --model-only) BODY_MODEL=1; MODEL_ONLY=1; shift ;;
    --from-source) FROM_SOURCE=1; shift ;;
    --check) CHECK=1; shift ;;
    --force) FORCE=1; shift ;;
    --add-to-path) ADD_TO_PATH=1; shift ;;
    --dry-run) DRY_RUN=1; shift ;;
    --quiet|-q) QUIET=1; shift ;;
    -h|--help) usage; exit 0 ;;
    *) err "unknown option: $1"; usage >&2; exit 2 ;;
  esac
done
case "$CPU" in auto|v3|baseline) ;; *) err "--cpu must be auto, v3 or baseline"; exit 2 ;; esac
[ -z "$SOURCE_DIR" ] || FROM_SOURCE=1

TMP=""; LOCK=""
# shellcheck disable=SC2317  # run by the EXIT trap
cleanup() {
  if [ -n "$LOCK" ]; then rm -f "$LOCK/pid"; rmdir "$LOCK" 2>/dev/null || true; fi
  if [ -n "$TMP" ] && [ -d "$TMP" ]; then rm -rf -- "$TMP"; fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM
TMP="$(mktemp -d "${TMPDIR:-/tmp}/ftx-install.XXXXXX")"

# ---------------------------------------------------------------------------------------------- platform
OS=""; ARCH=""; TARGET=""; EXE=""; LIBC=""
detect_platform() {
  case "$(uname -s)" in
    Linux) OS=linux ;;
    Darwin) OS=macos ;;
    MINGW*|MSYS*|CYGWIN*) OS=windows; EXE=.exe ;;
    *) OS="$(uname -s)" ;;
  esac
  case "$(uname -m)" in
    x86_64|amd64|AMD64) ARCH=x86_64 ;;
    arm64|aarch64|ARM64) ARCH=aarch64 ;;
    *) ARCH="$(uname -m)" ;;
  esac
  # An x86-64 shell under Rosetta or Windows-on-Arm emulation still gets the native arm64 build.
  if [ "$OS" = macos ] && [ "$ARCH" = x86_64 ] && [ "$(sysctl -n sysctl.proc_translated 2>/dev/null)" = 1 ]; then
    ARCH=aarch64
  fi
  if [ "$OS" = windows ] && [ "$ARCH" = x86_64 ]; then
    case "${PROCESSOR_IDENTIFIER:-}${PROCESSOR_ARCHITEW6432:-}" in *ARM*) ARCH=aarch64 ;; esac
  fi
  case "$OS-$ARCH" in
    linux-x86_64|linux-aarch64)
      if glibc_at_least "$GLIBC_MIN"; then LIBC=gnu; else LIBC=musl; fi
      TARGET="$ARCH-unknown-linux-$LIBC" ;;
    macos-x86_64|macos-aarch64) TARGET="$ARCH-apple-darwin" ;;
    windows-x86_64|windows-aarch64) TARGET="$ARCH-pc-windows-msvc" ;;
    *) TARGET="" ;;
  esac
  if [ "$OS" = linux ] && grep -qi microsoft /proc/version 2>/dev/null; then
    info "WSL: installing the Linux build (use it from the WSL shell)"
  fi
}

glibc_at_least() {
  local v major minor want_major want_minor
  v="$(getconf GNU_LIBC_VERSION 2>/dev/null | awk '{print $2}')" || v=""
  [ -n "$v" ] || v="$(ldd --version 2>/dev/null | head -n 1 | grep -oE '[0-9]+\.[0-9]+$')" || v=""
  [ -n "$v" ] || return 1
  major="${v%%.*}"; minor="${v#*.}"; minor="${minor%%.*}"
  want_major="${1%%.*}"; want_minor="${1#*.}"
  [ "$major" -gt "$want_major" ] || { [ "$major" -eq "$want_major" ] && [ "$minor" -ge "$want_minor" ]; }
}

# x86-64-v3: AVX, AVX2, BMI1, BMI2, F16C, FMA, LZCNT, MOVBE (and OS-enabled AVX state, which the
# kernel's flag list already implies). Linux and MSYS read /proc/cpuinfo; macOS reads sysctl.
cpu_has_v3() {
  local flags=""
  case "$OS" in
    linux|windows) flags="$(grep -m 1 -i '^flags' /proc/cpuinfo 2>/dev/null || true)" ;;
    macos) flags="$(sysctl -n machdep.cpu.features machdep.cpu.leaf7_features machdep.cpu.extfeatures 2>/dev/null || true)" ;;
  esac
  flags=" $(printf '%s' "$flags" | tr 'A-Z\n\t' 'a-z  ' | sed 's/avx1\.0/avx/g') "
  local f
  for f in avx avx2 bmi1 bmi2 f16c fma movbe; do
    case "$flags" in *" $f "*) ;; *) return 1 ;; esac
  done
  case "$flags" in *" abm "*|*" lzcnt "*) return 0 ;; *) return 1 ;; esac
}

tier_for_target() {   # prints "v3" or "baseline"
  case "$TARGET" in
    x86_64-unknown-linux-gnu|x86_64-apple-darwin|x86_64-pc-windows-msvc) ;;
    *) echo baseline; return ;;
  esac
  case "$CPU" in
    v3) echo v3 ;;
    baseline) echo baseline ;;
    *) if cpu_has_v3; then echo v3; else echo baseline; fi ;;
  esac
}

asset_for() {   # tier (v3, baseline, or musl: the static Linux build) -> archive name
  local ext=tar.gz suffix="" target="$TARGET"
  [ "$OS" = windows ] && ext=zip
  [ "$1" = v3 ] && suffix="-x86-64-v3"
  [ "$1" = musl ] && target="$ARCH-unknown-linux-musl"
  echo "ftx-$target$suffix.$ext"
}

# ---------------------------------------------------------------------------------------------- tools
need() { command -v "$1" >/dev/null 2>&1 || die "$1 is required ($2)"; }

fetch() {   # url dest
  need curl "to download releases"
  curl -fsSL --proto '=https' --tlsv1.2 --retry 3 --retry-delay 2 --connect-timeout 20 -o "$2" "$1"
}

sha256_of() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1" | awk '{print $1}'
  elif command -v shasum >/dev/null 2>&1; then shasum -a 256 "$1" | awk '{print $1}'
  elif command -v openssl >/dev/null 2>&1; then openssl dgst -sha256 "$1" | awk '{print $NF}'
  else die "no sha256sum, shasum or openssl to check the download"; fi
}

verify_sum() {   # file name sums
  local want got
  want="$(awk -v n="$2" '$2 == n || $2 == "*" n {print $1; exit}' "$3")"
  [ -n "$want" ] || die "$2 is not listed in SHA256SUMS"
  got="$(sha256_of "$1")"
  [ "$want" = "$got" ] || die "SHA-256 mismatch for $2 (expected $want, got $got): not installing it"
  ok "SHA-256 verified: $2"
}

verify_signature() {   # file name tag
  command -v cosign >/dev/null 2>&1 || return 0
  if ! fetch "$RELEASES/download/$3/$2.sigstore.json" "$1.sigstore.json" 2>/dev/null; then
    warn "no Sigstore bundle for $2; relying on SHA-256"; return 0
  fi
  cosign verify-blob --bundle "$1.sigstore.json" \
    --certificate-identity-regexp "^https://github.com/$REPO/\.github/workflows/dist\.yml@" \
    --certificate-oidc-issuer https://token.actions.githubusercontent.com "$1" >/dev/null 2>&1 \
    || die "Sigstore signature check failed for $2: not installing it"
  ok "Sigstore signature verified: $2"
}

extract() {   # archive dir
  mkdir -p "$2"
  case "$1" in
    *.zip)
      if command -v unzip >/dev/null 2>&1; then unzip -q -o "$1" -d "$2"
      elif command -v powershell.exe >/dev/null 2>&1; then
        powershell.exe -NoProfile -Command "Expand-Archive -Force -LiteralPath '$(cygpath -w "$1")' -DestinationPath '$(cygpath -w "$2")'"
      else die "unzip is required to unpack $1"; fi ;;
    *) tar -xzf "$1" -C "$2" ;;
  esac
}

# Runs the binaries here, on this CPU and C library, before anything is replaced: a version check and a
# measured draft exercise the numerical code a wrong tier or a missing library would break.
test_run() {   # dir
  local d="$1" out
  out="$("$d/ftx$EXE" --version 2>&1)" || { warn "ftx --version failed here: $out"; return 1; }
  ( cd "$TMP" && "$d/ftx$EXE" measure reference --stature-mm 920 --age-months 30 \
      --out "$TMP/smoke-M.json" >/dev/null 2>&1 \
    && "$d/ftx$EXE" draft zouave_bolero --measurements "$TMP/smoke-M.json" --ws "$TMP/smoke-ws" >/dev/null 2>&1 \
    && "$d/ftx-materials$EXE" --help >/dev/null 2>&1 ) || { warn "the test draft failed with this build"; return 1; }
  printf '%s\n' "$out"
}

installed_info() {   # prints the installed ftx --version line, or nothing
  [ -x "$DEST/ftx$EXE" ] || return 0
  "$DEST/ftx$EXE" --version 2>/dev/null | head -n 1 || true
}

commit_of() {   # "ftx 0.1.0 (nightly 597ba78f1c2d 2026-12-09 …)" -> 597ba78f1c2d
  printf '%s\n' "$1" | sed -n 's/^ftx [^ ]* ([a-z]* \([0-9a-f]\{12\}\).*/\1/p'
}

# ---------------------------------------------------------------------------------------------- release
TAG=""; COMMIT=""
resolve_release() {
  if [ -n "$VERSION" ]; then
    TAG="$VERSION"
  else
    local url
    need curl "to find the newest release"
    url="$(curl -fsSL --proto '=https' --connect-timeout 20 -o /dev/null -w '%{url_effective}' "$RELEASES/latest" 2>/dev/null || true)"
    case "$url" in */tag/v*) TAG="${url##*/tag/}" ;; *) TAG=nightly ;; esac
  fi
  fetch "$RELEASES/download/$TAG/manifest.json" "$TMP/manifest.json" \
    || die "no published build '$TAG' ($RELEASES): try --from-source"
  COMMIT="$(sed -n 's/.*"commit": *"\([0-9a-f]\{40\}\)".*/\1/p' "$TMP/manifest.json" | head -n 1)"
  [ -n "$COMMIT" ] || die "the $TAG manifest names no commit"
}

lock() {   # LOCK is set only once this installer owns the lock, so cleanup never frees another's
  local path="${TMPDIR:-/tmp}/ftx-install.lock" tries=0 pid
  until mkdir "$path" 2>/dev/null; do
    pid="$(cat "$path/pid" 2>/dev/null || true)"
    if [ -n "$pid" ] && ! kill -0 "$pid" 2>/dev/null; then
      rm -f "$path/pid"; rmdir "$path" 2>/dev/null || true; continue   # stale: its installer is gone
    fi
    tries=$((tries + 1))
    [ "$tries" -le 120 ] || die "another ftx install is running (lock $path)"
    sleep 1
  done
  LOCK="$path"
  echo $$ > "$LOCK/pid"
}

install_from_dir() {   # dir
  mkdir -p "$DEST"
  [ -w "$DEST" ] || die "$DEST is not writable (choose --dest)"
  local b
  for b in ftx ftx-materials; do
    cp "$1/$b$EXE" "$DEST/.$b$EXE.new.$$"
    chmod 0755 "$DEST/.$b$EXE.new.$$"
    mv -f "$DEST/.$b$EXE.new.$$" "$DEST/$b$EXE"
  done
}

build_from_source() {   # -> prints the directory holding the built binaries
  need git "to fetch the source"
  command -v cargo >/dev/null 2>&1 || die "cargo is required for --from-source: install rustup from https://rustup.rs"
  command -v rustup >/dev/null 2>&1 || warn "no rustup: cargo must already provide the nightly pinned in rust-toolchain.toml"
  local src="$SOURCE_DIR"
  if [ -z "$src" ]; then
    src="$TMP/src"
    info "cloning $REPO ${VERSION:-main}"
    if [ -n "$VERSION" ] && [ "$VERSION" != nightly ]; then
      git clone --quiet --depth 1 --branch "$VERSION" "https://github.com/$REPO.git" "$src" >&2
    else
      git clone --quiet --depth 1 "https://github.com/$REPO.git" "$src" >&2
    fi
  fi
  [ -f "$src/Cargo.toml" ] || die "$src is not a FrankenTextiles checkout"
  local short; short="$(git -C "$src" rev-parse --short=12 HEAD 2>/dev/null || echo unknown)"   # unknown: --check leaves it
  info "building for this CPU (-C target-cpu=native, profile dist): several minutes"
  ( cd "$src" && FTX_BUILD_INFO="source $short $(date -u +%Y-%m-%d) host native" \
      RUSTFLAGS="${RUSTFLAGS:-} -C target-cpu=native" \
      cargo build --locked --profile dist --features parallel -p ftx-cli --bins >&2 )
  echo "${CARGO_TARGET_DIR:-$src/target}/dist"
}

install_model() {
  local target="${MODEL_PATH:-${FTX_ANNY_MODEL:-$HOME/.cache/franken_textiles/$MODEL_NAME}}"
  if [ -s "$target" ]; then
    if [ "$(sha256_of "$target")" = "$MODEL_SHA256" ]; then ok "body model already present: $target"; return 0; fi
    warn "$target exists but is not the admitted Anny 0.6.1 conversion; leaving it (choose --model-path)"
    return 1
  fi
  if [ "$DRY_RUN" -eq 1 ]; then info "would download $RELEASES/download/$MODEL_TAG/$MODEL_NAME -> $target"; return 0; fi
  info "downloading the Anny 0.6.1 body model (145 MiB)"
  fetch "$RELEASES/download/$MODEL_TAG/$MODEL_NAME" "$TMP/$MODEL_NAME" \
    || { warn "body model not downloadable; convert it per tools/body-model/PIN.md, or set FTX_ANNY_MODEL"; return 1; }
  local size; size="$(wc -c < "$TMP/$MODEL_NAME" | tr -d ' ')"
  [ "$size" = "$MODEL_BYTES" ] || die "body model is $size bytes, expected $MODEL_BYTES"
  [ "$(sha256_of "$TMP/$MODEL_NAME")" = "$MODEL_SHA256" ] || die "body model SHA-256 differs from tools/body-model/PIN.md"
  mkdir -p "$(dirname "$target")"
  mv -f "$TMP/$MODEL_NAME" "$target"
  ok "body model installed: $target (SHA-256 matches the pin)"
  if [ "$target" != "$HOME/.cache/franken_textiles/$MODEL_NAME" ] && [ "${FTX_ANNY_MODEL:-}" != "$target" ]; then
    warn "not the default path: export FTX_ANNY_MODEL=\"$target\" (or pass --model)"
  fi
}

add_to_path() {
  case ":$PATH:" in *":$DEST:"*) return 0 ;; esac
  if [ "$ADD_TO_PATH" -eq 1 ]; then
    local rc line="export PATH=\"$DEST:\$PATH\"  # FrankenTextiles ftx"
    for rc in "$HOME/.bashrc" "$HOME/.zshrc" "$HOME/.profile"; do
      if [ ! -f "$rc" ] || [ ! -w "$rc" ]; then continue; fi
      grep -qF "$line" "$rc" 2>/dev/null || { printf '\n%s\n' "$line" >> "$rc"; ok "added $DEST to PATH in $rc"; }
    done
    info "open a new shell (or: export PATH=\"$DEST:\$PATH\")"
  else
    warn "$DEST is not on PATH: export PATH=\"$DEST:\$PATH\" (or rerun with --add-to-path)"
  fi
}

# ---------------------------------------------------------------------------------------------- main
detect_platform
current="$(installed_info)"
current_commit="$(commit_of "$current")"
MODEL_FAILED=0
model() { [ "$BODY_MODEL" -eq 1 ] || return 0; install_model || MODEL_FAILED=1; }
finish() { if [ "$MODEL_FAILED" -eq 1 ]; then exit 4; fi; exit "${1:-0}"; }

if [ "$MODEL_ONLY" -eq 1 ]; then
  model
  finish 0
fi

if [ "$CHECK" -eq 1 ]; then
  resolve_release
  if [ -z "$current" ]; then echo "not installed in $DEST; newest: $TAG ${COMMIT:0:12}"; exit 11; fi
  if [ -z "$current_commit" ]; then echo "$current at $DEST is a source build (no build info); newest: $TAG ${COMMIT:0:12}"; exit 12; fi
  if [ "$current_commit" = "${COMMIT:0:12}" ]; then echo "current: $current"; exit 0; fi
  echo "update available: $current -> $TAG ${COMMIT:0:12}"; exit 10
fi

if [ -n "$current" ] && [ -z "$current_commit" ] && [ "$FORCE" -eq 0 ]; then
  warn "$DEST/ftx$EXE is a source build ($current, no build info): leaving it in place"
  warn "rerun with --force to replace it, or --dest DIR to install elsewhere"
  model
  exit 3
fi

lock
built_dir=""
if [ -n "$ARCHIVE" ]; then
  [ -f "$ARCHIVE" ] || die "no archive at $ARCHIVE"
  if [ -n "$SUMS" ]; then verify_sum "$ARCHIVE" "$(basename "$ARCHIVE")" "$SUMS"
  else warn "no --sums given: $ARCHIVE is installed unchecked"; fi
  [ "$DRY_RUN" -eq 0 ] || { info "would install $ARCHIVE into $DEST"; exit 0; }
  extract "$ARCHIVE" "$TMP/unpacked"
  test_run "$TMP/unpacked" >/dev/null || die "$ARCHIVE does not run on this machine"
  built_dir="$TMP/unpacked"
elif [ "$FROM_SOURCE" -eq 0 ] && [ -n "$TARGET" ]; then
  resolve_release
  if [ -n "$current_commit" ] && [ "$current_commit" = "${COMMIT:0:12}" ] && [ "$FORCE" -eq 0 ]; then
    ok "already current: $current ($DEST)"
    model
    finish 0
  fi
  if [ "$(tier_for_target)" = v3 ]; then tiers="v3 baseline"; else tiers="baseline"; fi
  # A glibc build that cannot start here (no /lib64 loader, as on NixOS) still leaves the static one.
  [ "$LIBC" != gnu ] || tiers="$tiers musl"
  for try in $tiers; do
    asset="$(asset_for "$try")"
    if [ "$DRY_RUN" -eq 1 ]; then
      info "would install $RELEASES/download/$TAG/$asset (${COMMIT:0:12}) into $DEST"
      model
      exit 0
    fi
    info "downloading $asset ($TAG, ${COMMIT:0:12}) for $OS $ARCH"
    [ -f "$TMP/SHA256SUMS" ] || fetch "$RELEASES/download/$TAG/SHA256SUMS" "$TMP/SHA256SUMS" \
      || die "SHA256SUMS missing from $TAG"
    if ! fetch "$RELEASES/download/$TAG/$asset" "$TMP/$asset"; then warn "no $asset in $TAG"; continue; fi
    verify_sum "$TMP/$asset" "$asset" "$TMP/SHA256SUMS"
    verify_signature "$TMP/$asset" "$asset" "$TAG"
    extract "$TMP/$asset" "$TMP/unpacked-$try"
    if test_run "$TMP/unpacked-$try" >/dev/null; then built_dir="$TMP/unpacked-$try"; break; fi
    warn "the $try build does not run on this machine"
  done
  [ -n "$built_dir" ] || { warn "no published build runs here; building from source"; FROM_SOURCE=1; }
else
  [ -n "$TARGET" ] || warn "no prebuilt ftx for $OS $ARCH; building from source"
  FROM_SOURCE=1
fi
if [ -z "$built_dir" ]; then
  [ "$DRY_RUN" -eq 0 ] || { info "would build from source and install into $DEST"; exit 0; }
  built_dir="$(build_from_source)"
  test_run "$built_dir" >/dev/null || die "the source build does not run on this machine"
fi

install_from_dir "$built_dir"
new="$("$DEST/ftx$EXE" --version 2>/dev/null | head -n 1)"
ok "installed $new -> $DEST/ftx$EXE and $DEST/ftx-materials$EXE"
[ -z "$current" ] || [ "$current" = "$new" ] || info "replaced: $current"
on_path="$(command -v ftx 2>/dev/null || true)"
if [ -n "$on_path" ] && [ "$on_path" != "$DEST/ftx$EXE" ] && [ "$on_path" != "$DEST/ftx" ]; then
  warn "another ftx comes first on PATH: $on_path"
fi
add_to_path
if [ "$BODY_MODEL" -eq 0 ] && [ ! -s "${FTX_ANNY_MODEL:-$HOME/.cache/franken_textiles/$MODEL_NAME}" ]; then
  info "no body model yet: flat rounds, drafts, exports and tracing work; for drapes rerun with --body-model"
fi
model
info "uninstall: rm \"$DEST/ftx$EXE\" \"$DEST/ftx-materials$EXE\" (and the body model under ~/.cache/franken_textiles)"
finish 0
