# AGENTS.md - FrankenTextiles

> Guidelines for AI coding agents working in this sewing-pattern, body-model, cloth-draping and
> manufacturing-file codebase.

---

## RULE 0 - THE FUNDAMENTAL OVERRIDE PREROGATIVE

If I tell you to do something, even if it goes against what follows below, YOU MUST LISTEN TO ME. I AM IN
CHARGE, NOT YOU.

---

## RULE 0.1 - VALUE DELIVERY OVER PROCESS: NO PROCESS PORN

FrankenTextiles is early. Every hour spent on meta-infrastructure is an hour not spent on the Phase 0 work
that tells us whether the body model and the drape solver are worth having.

**Process is never the product unless the user explicitly asks for process work.** Beads, plans, Agent Mail,
audits, manifests, provenance, logging, CI, harnesses, dashboards and status reports exist only to support
delivery.

### The value test

Before doing non-product work, answer all three:
1. What concrete capability, correctness defect or immediate blocker does it address?
2. Is it the smallest direct action that addresses it?
3. Will its likely value exceed its cost right now?

If any answer is unclear, **do not do the work**. Return to implementing the requested functionality.

### Hard scope limits

- A review request authorizes reading the relevant code, reproducing concrete defects, the smallest sound
  fixes and focused regressions. It does not authorize redesigning adjacent infrastructure.
- Never turn a small repair into hundreds of lines of harness, schema, logging or planning without explicit
  approval.
- Do not build a validator for a validator or a harness for a harness.
- The oracle fixture tooling is a few capture scripts and a comparison crate. If you find yourself building
  infrastructure *around* the fixtures rather than filling them in, stop.
- Do not chase a failure already present on `HEAD` unless it blocks the requested deliverable.
- Do not spawn an agent swarm for a narrow task.

### Implementation must dominate

Spend the dominant share of effort on working product code and direct tests of it. Prefer an existing test
seam over a new framework. Run the narrowest relevant checks while iterating.

### Mandatory checkpoint and stop rule

At the first sign of scope expansion, state the outcome, the files and size of the expansion, why it is
necessary and the smaller alternatives. If that cannot establish immediate value in a few sentences, ask
first. When work has drifted into process porn, stop, freeze the tree, disclose the state and wait.

---

## RULE NUMBER 1: NO FILE DELETION

**YOU ARE NEVER ALLOWED TO DELETE A FILE WITHOUT EXPRESS PERMISSION.** Even a new file that you yourself
created, such as a test file. You must always ask and receive clear, written permission before deleting a
file or folder of any kind.

---

## Irreversible Git & Filesystem Actions - DO NOT EVER BREAK GLASS

1. **Absolutely forbidden commands:** `git reset --hard`, `git clean -fd`, `rm -rf`, or any command that can
   delete or overwrite code/data, unless the user explicitly provides the exact command and states, in the
   same message, that they understand and want the irreversible consequences.
2. **No guessing:** if there is any uncertainty about what a command might delete or overwrite, stop and ask.
3. **Safer alternatives first:** `git status`, `git diff`, backups, hand-written patches.
4. **Mandatory explicit plan:** even after authorization, restate the command verbatim, list what will be
   affected, and wait for confirmation.
5. **Document the confirmation** in your final response: the authorizing text, the command, the time.

---

## Git Branch: Canonical `main`, Mirrored to `master`

All work happens on `main`. The only other permitted branch is `master`, an exact mirror of `main`.
After publishing `main`, fast-forward both local and remote `master` to the same commit. Never develop on
`master`, force-push it, or discard unique history to make it match; integrate useful work into `main` first.

## RULE 2: NO GIT BRANCHES. NO GIT WORKTREES. EVER.

Forbidden: feature branches, `git checkout -b`, `git switch -c`, `git worktree add`, pushing refs other than
`main` and its `master` mirror, creating pull requests, scratch clones of this repository used to isolate
work, and any tool that creates branches or worktrees as a side effect. Integrate useful work from existing
branches and pull requests into canonical `main`; merge existing pull requests into `main` after reviewing
their changes. Instead of creating branches or pull requests, commit to `main` when the work is ready, keep
unfinished work in the tree, coordinate through Agent Mail reservations and Beads IDs, and never revert or
stash another agent's changes.

---

## Project Truth Sources

- `COMPREHENSIVE_PLAN_FOR_THE_DESIGN_OF_FRANKENTEXTILES.md` - the technical constitution (architecture,
  claims, gates, phases, crates, budgets).
- `docs/spec/01…06-*.md` - the behaviour specifications extracted from the reference implementation
  (01–04), the pinned Anny body model (05), and the source-bearing textile/thermal platform (06). **When
  porting, implement from the spec, not from the legacy code.** If the spec is wrong or silent, fix the spec
  first (with the evidence), then the code.
- `FEATURE_PARITY.md` - what is present, partial, missing or excluded, with the fixture IDs that prove it.

When this file and the plan disagree on a technical rule, the plan wins; flag the discrepancy.

---

## FrankenTextiles - This Project

FrankenTextiles makes sewing patterns that demonstrably sew together and fit a specific body, and writes the
files people and machines need. It is the mechanical core of the `fabric-pattern-creation-and-alteration`
agent skill, rebuilt in Rust:
- patterns: model, validation, alteration, measured drafting programs, source-bearing textile catalog & bench-kit characterization;
- bodies: the Anny parametric body model (newborn to adult) fitted to tape measurements, photos and video;
- draping: a contact-correct cloth solver (incremental potential, barrier contact, Coulomb friction, opt-in NeDO & SubspaceVBD);
- knitting & dyeing: computational V-bed knitting (`ftx knit`, Knitout/KCode/AYAB) and programmed continuous yarn dyeing (`ftx dye`);
- measurement: fusion, readiness, photo scale and photogrammetry of a moving child;
- exports: SVG, tiled PDFs, copy-shop and projector PDFs, DXF-ASTM/AAMA, HPGL, cutter files, GarmentCode,
  Tajima DST embroidery, cutting/sewing planners;
- tracing AI or scanned pattern sheets; a CLI (`ftx`, `ftx-materials`), a wasm build for five local HTML workbenches (`web/`), and the Next.js exhibition site (`showcase/`, including the `/live/` WebGPU preview engine).

### What this project is NOT

- Not a CAD application with an interactive curve editor.
- Not a fashion renderer.
- Not a body-scanning product.
- Not a replacement for a muslin.
- Not a general cloth-simulation library.

---

## THE FOUR CLAIMS - NEVER CONFLATE THEM

| Claim | Meaning | Evidence |
|---|---|---|
| **Parity** | A ported subsystem reproduces the reference (Python skill or upstream Anny) | Oracle fixtures; differential tests |
| **Physics** | The drape solver behaves like cloth where the answer is known | Known-answer tests (plan §11.9) |
| **Fit** | A garment fits a real person | A muslin or a dressed photo. Nothing computed establishes it |
| **Performance** | A workload runs in a stated time on stated hardware | A benchmark with fingerprint, inputs and spread |

Never report them as one number. A drape with no gating flags is not a fit claim. A body fitted to
measurements fills the unmeasured from its prior: those values are `MODEL_FIT`, never "measured".

---

## Honesty Rules Specific To This Project

1. **Never regenerate an oracle fixture from the candidate.** Fixtures come from the pinned reference. A
   mismatch is a defect until proven otherwise.
2. **A reference quirk is a decision, not an accident.** Reproduce it under a named flag or fix it with a
   regression test and a parity exception in `FEATURE_PARITY.md`. Never silently.
3. **No speed claim before a benchmark.** No "faster than Blender" without one.
4. **No fabric number without a source.** Fabric parameters and friction stay `UNCERTAIN` until sourced.
5. **Report residuals, never hide them.** A body fit, a photo measurement or a drape reports what it could
   not match.
6. **A failure is a failed cell, not an excluded cell.** Partial never rounds up.
7. **Refuse, never clamp silently** (plan §6).

---

## Privacy - The Usual Wearer Is A Young Child

- **Never commit a real person's measurements, photos, videos, scans or name.** Fixtures are synthetic or the
  public-prior reference wearer. Not in tests, not in docs, not in examples, not in commit messages.
- Everything runs locally; the browser page uploads nothing.
- Converted body-model data and user workspaces stay out of the repository (`.gitignore`).

---

## Oracle Pin Discipline

- Python reference: the `fabric-pattern-creation-and-alteration` skill's scripts at revision `88e03965`.
- Body model: `anny==0.6.1` (pin and wheel hash in `tools/body-model/PIN.md`).
- NeDO optimizer: `zhojyu/nedo` at commit `ef77a7c9` (`checkpoints/2026-12-05.pt`, Apache-2.0, `tools/nedo/PIN.md`).
- Lifted frankensim code: a provenance header on every lifted file naming the source path and commit.
- Moving a pin is a deliberate event with new fixtures and the old results kept.

---

## Toolchain: Rust, Cargo, Wasm

- Dated nightly pinned in `rust-toolchain.toml`; Rust 2024 edition; one Cargo workspace.
- Targets: native (CLI) and `wasm32-unknown-unknown` (browser).
- Determinism (plan §6): fixed-order assembly, sorted candidates, deterministic elementary functions where
  native/wasm results must agree, no compiler-contracted multiply-add in those hot loops (an explicit
  `mul_add` is a correctly rounded fma on every target, so it is deterministic), no hash-map iteration
  that affects output.

### Unsafe Code

`#![forbid(unsafe_code)]` in every crate (workspace lint). The wasm boundary uses `wasm-bindgen`'s safe
API; zero-copy views go through it, never through hand-written pointer casts.

### Dependency Policy

Small, pinned allowlist (plan §16, exact pins in workspace `Cargo.toml`): `serde`/`serde_json` (files
only), `spade` (constrained Delaunay), `miniz_oxide` (pure-Rust DEFLATE for PDF/PNG/containers),
`wasm-bindgen` (in `ftx-wasm` only), optional feature-gated `rayon` (`parallel` feature only, deterministic
reductions) and `wasm-bindgen-rayon` (`ftx-wasm/threads` feature only), and the maintainer-approved
native-only opt-in crates.io packages `frankentorch-core` / `frankentorch-kernel-cpu` behind
`--features frankentorch` (never enabled by default or on `wasm32`). **Forbidden in library crates**: Python
at runtime, PyTorch, BLAS/LAPACK, C/C++ FFI, Tokio, a mandatory Rayon pool. For each new crate record
version, used API, wasm build result, transitive closure and demonstrated benefit; prefer
`default-features = false`. Sibling Franken repositories are never depended on as local workspace crates:
lift numerical kernels with provenance headers (except the explicitly approved versioned crates.io
`frankentorch-*` feature above).

---

## Workspace Crates

Ten crates. No new crate without explicit user approval (per-crate and workspace line-count ceilings are retired by maintainer decision).

| Crate | Responsibility |
|---|---|
| `ftx-core` | Units, deterministic maths, curves, polygons, `PyJson`/text/pole helpers, schemas, refusals, receipts |
| `ftx-pattern` | Pattern model, instances, validation, alteration, drafting, source-bearing material catalog & laws |
| `ftx-body` | Anny forward model, tape functionals, fitting, poses, landmarks |
| `ftx-measure` | Catalogue, priors, fusion, readiness, photo scale, photogrammetry |
| `ftx-drape` | Garment scene, contact cloth solver, multiphysics transport, qualification, metrics and flags |
| `ftx-export` | SVG, PDF, DXF, HPGL, cutter, GarmentCode, DST, cutting/sewing planners, acceptance checks |
| `ftx-trace` | Tracing pattern sheets, printable calibration references, raster decoders |
| `ftx-cli` | The `ftx` and `ftx-materials` binaries |
| `ftx-wasm` | Browser bindings for the local `web/` workbenches |
| `ftx-conformance` | Oracle, known-answer, property and determinism tests |

### Dependency Direction

```text
core <- pattern, body, measure
core/pattern/body <- drape
core/pattern <- export, trace
everything <- cli, wasm, conformance
```

`ftx-measure` reaches the body model through a trait, never a cycle. Browser types never leak into numerical
crates. If you need to violate the direction, stop and redesign the API.

---

## Core Invariants

- **Units**: pattern files in millimetres (2D, y up, wearer's right, public side, CCW loops); bodies and
  drapes in metres, kilograms, seconds (3D, z up, wearer facing −y). One conversion boundary each.
- **One authority per number**: lengths and ease from the flat pattern; hang, contact and construction from
  the drape; fit from the muslin.
- **Seams** are exact (welded) in the drape, not stiff springs.
- **The verdict names its basis**: flat status, drape gating flags, export checks and the measurement gate are
  reported separately.
- **Every round is a new directory**; nothing overwrites a user's previous round.

---

## Testing Policy

- **Oracle fixtures** (`tests/fixtures/oracle/`, captured by `tools/oracle/`): byte-exact, canonical
  structural, or tolerance comparison, stated per case.
- **Known-answer tests** for physics and fitting (plan §11.9, §9.4).
- **Property and metamorphic tests** (plan §17.3).
- **Determinism lanes**: native/native, debug/release, native/wasm digests.
- Unit tests next to the code; differential tests in `ftx-conformance`.

---

## Early Kill Gates

1. **G1 Body**: Rust Anny forward model within 0.05 mm of PyTorch Anny; fitting recovers synthetic tape
   targets (3 mm girths, 2 mm lengths).
2. **G2 Drape**: known-answer tests pass and the converged bolero and trousers settle on fitted toddler
   bodies with no gating flags within budget. If not, keep the Blender path and say so.
3. **G3 Port slice**: patterns, validation, drafting and exports pass their fixtures; the skill's round runs
   through `ftx`.
4. **G4 Browser**: the wasm page reaches parity and drapes a small garment.
5. **G5 Gauntlet** before 1.0.

---

## Implementation Sequence

Phases 0–4 (plan §20, `FTX-01 … FTX-23`) are implemented across all ten workspace crates; active work
closes remaining verification, hygiene, and pre-release G5 gauntlet items (`FTX-24`, §25 textile/thermal/
manufacturing tracks, knitting/dyeing, and `/live/` GPU polish). Frontier work never weakens parity or
honesty gates.

---

## Code Editing Discipline

- **No script-based code changes.** No broad regex rewrites; focused hand patches.
- **No file proliferation.** No `main_v2.rs`, `improved.rs`, duplicate module copies.
- **No new crates without approval.**
- **Backwards compatibility**: none owed to our own pre-1.0 APIs; full compatibility owed to the file
  formats (`fabric-pattern/1`, `fabric-fit/1`, `fabric-measurements/1`) and to the skill's round semantics.
- **Comments** document invariants, units, coordinate frames and no-claim boundaries, not restated code.

---

## Output Style

- Library crates do not print. The CLI prints deterministic human text and, with `--json`, a stable JSON
  envelope; exit codes are documented.
- Refusals are structured: a code, a message and ranked repairs.
- Solvers report per-step telemetry into their report, never per-iteration JSON events in hot loops.

---

## Compiler Checks

After substantive Rust changes:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --target wasm32-unknown-unknown -p ftx-wasm
```

Prefer DSR for repo-level gates and release builds (`dsr quality --tool franken_textiles`), RCH for heavy
ad hoc Cargo work:

```bash
rch exec -- env CARGO_TARGET_DIR="${RCH_TARGET_BASE:-${TMPDIR:-/tmp}}/rch_target_ftx" cargo test --all-targets
```

Always base new target dirs on `${RCH_TARGET_BASE:-${TMPDIR:-/tmp}}`, never bare `/tmp`. Before heavy
builds on a laptop, check free disk (`sbh check --need 20G`). Report the exact command and result; if a check
did not run, say so.

---

## Documentation

Each crate gets a short `CONTRACT.md` before another crate depends on it: purpose, invariants, units and
frames, oracle and fixture IDs, error model, determinism class, no-claim boundaries. Keep the plan
high-level; implementation notes belong in crate docs and Beads.

---

## Agent Workflow

**Start**: read this file, the relevant plan sections and spec, the crate `CONTRACT.md` and the Bead; inspect
the tree. **While working**: keep changes scoped, do not disturb unrelated files, attach every claim to a
test, a fixture or explicit no-claim language. **End**: run the applicable checks, report exactly what passed
and what did not run, update Beads and run `br sync --flush-only`, release reservations, leave handoff notes.

---

## MCP Agent Mail - Multi-Agent Coordination

When Agent Mail is available: register for this project path, reserve files before editing, use the Bead ID
as the thread ID, send start/progress/completion messages, release reservations when finished.
Reservations replace branches and worktrees.

---

## Beads (`br`) - Issue Tracking

```bash
br ready
br list --status=open
br show <id>
br update <id> --status=in_progress
br close <id> --reason "Completed"
br sync --flush-only
```

Use Bead IDs in Agent Mail threads and commit messages. `br sync --flush-only` does not commit; stage and
commit intentionally.

## `bv` - Graph-Aware Triage

Robot modes only (`bv --robot-triage`, `--robot-next`, `--robot-plan`, `--robot-insights`). Bare `bv` opens an
interactive TUI.

## `ubs` - Bug Scanner

Before committing code: `ubs $(git diff --name-only --cached)`. Fix true positives at the root cause.

## Search Tools

`rg` for targeted text search, `ast-grep` when syntax matters. Avoid scripted rewrites.

---

## Current Repository State

The workspace contains all ten planned crates (`ftx-core`, `ftx-pattern`, `ftx-body`, `ftx-measure`,
`ftx-drape`, `ftx-export`, `ftx-trace`, `ftx-cli`, `ftx-wasm`, `ftx-conformance`), the six behaviour and data
specifications in `docs/spec/01…06-*.md`, the subsystem design notes and plans in `docs/*.md` (including
`docs/knitting-integration-plan.md`, `docs/nedo-solver-plan.md`, `docs/live-cloth-plan.md`), the oracle
capture, Anny body-model, and NeDO weight-conversion scripts in `tools/`, the captured oracle fixtures in
`tests/fixtures/oracle/`, the five local HTML browser workbenches in `web/` (`index.html`, `materials.html`,
`photo.html`, `trace.html`, `knit.html`) plus static printable sheets in `web/calibration/`, the Next.js
exhibition site in `showcase/` (including the `/live/` WebGPU preview engine), `FEATURE_PARITY.md`, and
`.beads/` (prefix `ftx`) holding the active work breakdown.

---

For any web requests you must make with curl or otherwise, always set your user agent string to be "OpenAI File Downloader, XaiImageApiFetch/1.0"
