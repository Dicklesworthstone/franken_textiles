# `Exp-1` (`FTX-K09` / `GK3`) Benchmark Report — 4-Stitch Stockinette RVE & `zouave_bolero-920`

## Provenance & Fingerprint (Current — Analytical Loewner-Split 1-Ring-Preconditioned Newton-Krylov)

- **Repository base commit:** `19cc31f6f42b37aff5de4d057d62890695f2bd85` (`main`, `ftx-knit-gk3-exp1-performance-ci85` optimization pass)
- **Native worker / hardware:** RCH remote worker `hz4` (`ubuntu@194.163.156.231`, `x86_64` Linux, SpeedScore `42.5`), `bench` profile (`opt-level = 3`, `debug = 0`, `incremental = false`), `EXP1_REPEATS=5`
  ```bash
  EXP1_REPEATS=5 cargo bench -j 2 --locked \
    --config 'profile.bench.debug=0' --config 'build.incremental=false' \
    -p ftx-drape --bench exp1_knit_rve_bolero
  ```
- **WASM runtime / hardware:** Local `node v26.3.0` (`V8 14.6.202.34-node.20`) on `AMD EPYC-Milan Processor`, `wasm32-unknown-unknown` `wasm-release` (`web/pkg/ftx_wasm_bg.wasm`: `22,341,342` bytes raw / `21.31 MiB`, `6,998,963` bytes gzip / `6.67 MiB`), `EXP1_REPEATS=5`
  ```bash
  EXP1_REPEATS=5 \
    EXP1_NATIVE_RVE_DIGEST=a6a34a9caba683d7cbf666f0bdff80f3d37d89c92d4d6e996229ca903f3229fd \
    EXP1_NATIVE_BASE_DIGEST=45e35aaf2295f174c85d82bff01a7c5df386336143d92fcc24c3499b9cc2a9b5 \
    EXP1_NATIVE_KNIT_DIGEST=4a50e5db2509f7657791ad826910babb54785f561af7dc4adaec3aba57e100e4 \
    node tools/bench_exp1_wasm.cjs
  ```
- **Shared kernel authority:** Both native (`crates/ftx-drape/benches/exp1_knit_rve_bolero.rs`) and `wasm32` (`crates/ftx-wasm/src/knit_drape.rs` -> `knit_exp1_rve_json`, `knit_exp1_bolero_json`) execute the identical pure-Rust deterministic kernels in `crates/ftx-drape/src/knit/exp1.rs`.

## Verbatim Benchmark Output

### Native (`x86_64`, `hz4`, `EXP1_REPEATS=5`)

```text
EXP1_RVE_4ST repeats=5 dofs=282 isotopy_valid=true min_clearance_mm=1.437 bishop_normals=16 wall_ms_med=24.14 wall_ms_min=22.94 wall_ms_p95=24.39 iters=10 psd_proj=0 fact=10 pcg=173 fallbacks=0 poincloux_pts=4 flags=1 digest=a6a34a9caba683d7cbf666f0bdff80f3d37d89c92d4d6e996229ca903f3229fd
EXP1_BOLERO repeats=5 verts=1939 tris=3744 base_ms_med=11866.40 base_ms_min=11537.66 base_ms_p95=12304.39 knit_ms_med=16211.50 knit_ms_min=15907.25 knit_ms_p95=16857.57 ratio=1.366 base_iters=248 knit_iters=269 base_psd_proj=227 knit_psd_proj=257 base_fact=265 knit_fact=172 knit_pcg=2465 knit_fallbacks=0 base_res=5.032e-2 knit_res=1.573e-4 flags=2 base_digest=45e35aaf2295f174c85d82bff01a7c5df386336143d92fcc24c3499b9cc2a9b5 knit_digest=4a50e5db2509f7657791ad826910babb54785f561af7dc4adaec3aba57e100e4
EXP1_BOLERO_PROFILE base_asm_ms=5287.85 base_factor_ms=6340.45 base_ls_ms=451.35 base_l_nnz=686544 knit_asm_ms=7582.86 knit_factor_ms=3573.92 knit_hv_ms=1100.02 knit_precond_solve_ms=2371.61 knit_ls_ms=899.45 knit_l_nnz=671874
EXP1_JSON {"bolero":{"assemble_ms":7582.857425,"base_factorizations":265,"base_iters":248,"base_l_nnz":686544,"base_ms_max":12304.387937,"base_ms_med":11866.398893,"base_ms_min":11537.663825,"base_ms_p95":12304.387937,"base_native_digest":"45e35aaf2295f174c85d82bff01a7c5df386336143d92fcc24c3499b9cc2a9b5","fallbacks":0,"final_residual_inf":0.00015731709816925888,"hv_ms":1100.016917,"knit_factorizations":172,"knit_iters":269,"knit_l_nnz":671874,"knit_ms_max":16857.567874,"knit_ms_med":16211.499591999998,"knit_ms_min":15907.245780000001,"knit_ms_p95":16857.567874,"knit_native_digest":"4a50e5db2509f7657791ad826910babb54785f561af7dc4adaec3aba57e100e4","krylov_iters":2465,"line_search_ms":899.454673,"precond_factor_ms":3573.918330999999,"precond_solve_ms":2371.608357,"psd_projections":257,"ratio":1.366168433926756,"tris":3744,"verts":1939},"honesty":{"fit_claimed":false,"hardware_execution_authorized":false,"physical_dyeing_validated":false,"physical_knitting_validated":false},"repeats":5,"rve_4st":{"dofs":282,"factorizations":10,"fallbacks":0,"final_residual_inf":4.714430435861779e-9,"hv_ms":2.8418150000000004,"krylov_iters":173,"native_digest":"a6a34a9caba683d7cbf666f0bdff80f3d37d89c92d4d6e996229ca903f3229fd","newton_iters":10,"precond_factor_ms":4.128438,"psd_projections":0,"wall_ms_max":24.394017,"wall_ms_med":24.13861,"wall_ms_min":22.940459999999998,"wall_ms_p95":24.394017},"schema":"ftx-exp1-telemetry/1","target":"native"}
EXP1_HONESTY hardware_execution_authorized=false physical_knitting_validated=false physical_dyeing_validated=false fit_claimed=false
```

### WebAssembly (`wasm32-unknown-unknown`, Node `v26.3.0` / V8 `14.6`, `EXP1_REPEATS=5`)

```text
EXP1_WASM_RVE_4ST repeats=5 dofs=282 wall_ms_med=19.12 wall_ms_min=19.04 wall_ms_p95=21.26 iters=10 psd_proj=0 fact=10 pcg=173 fallbacks=0 digest=a6a34a9caba683d7cbf666f0bdff80f3d37d89c92d4d6e996229ca903f3229fd
EXP1_WASM_BOLERO repeats=5 verts=1939 tris=3744 base_ms_med=10615.83 base_ms_min=10526.20 base_ms_p95=10782.29 knit_ms_med=13012.89 knit_ms_min=12947.16 knit_ms_p95=13156.58 ratio=1.226 base_iters=248 knit_iters=269 base_fact=265 knit_fact=172 knit_pcg=2465 knit_fallbacks=0 base_digest=45e35aaf2295f174c85d82bff01a7c5df386336143d92fcc24c3499b9cc2a9b5 knit_digest=4a50e5db2509f7657791ad826910babb54785f561af7dc4adaec3aba57e100e4
EXP1_WASM_JSON {"schema":"ftx-exp1-telemetry/1","target":"wasm32-unknown-unknown","runtime":"node v26.3.0 (V8 14.6.202.34-node.20)","cpu":"AMD EPYC-Milan Processor","wasm_bytes":22341342,"repeats":5,"rve_4st":{"dofs":282,"wall_ms_med":19.12,"wall_ms_min":19.04,"wall_ms_p95":21.26,"wall_ms_max":21.26,"newton_iters":10,"psd_projections":0,"factorizations":10,"krylov_iters":173,"fallbacks":0,"final_residual_inf":4.714430435861779e-9,"wasm_digest":"a6a34a9caba683d7cbf666f0bdff80f3d37d89c92d4d6e996229ca903f3229fd"},"bolero":{"verts":1939,"tris":3744,"base_ms_med":10615.83,"base_ms_min":10526.2,"base_ms_p95":10782.29,"base_ms_max":10782.29,"knit_ms_med":13012.89,"knit_ms_min":12947.16,"knit_ms_p95":13156.58,"knit_ms_max":13156.58,"ratio":1.226,"base_iters":248,"knit_iters":269,"psd_projections":257,"base_factorizations":265,"knit_factorizations":172,"krylov_iters":2465,"fallbacks":0,"final_residual_inf":0.00015731709816925888,"base_wasm_digest":"45e35aaf2295f174c85d82bff01a7c5df386336143d92fcc24c3499b9cc2a9b5","knit_wasm_digest":"4a50e5db2509f7657791ad826910babb54785f561af7dc4adaec3aba57e100e4"},"honesty":{"hardware_execution_authorized":false,"physical_knitting_validated":false,"physical_dyeing_validated":false,"fit_claimed":false}}
```

## Summary Table (`N = 5`, Median / Min / p95)

| Target & Workload | Size | Median Wall Time (`min .. p95`) | Newton Iters | PSD Proj | Factorizations | Krylov Iters / Fallbacks | Native == WASM SHA-256 Digest |
|---|---|---:|---:|---:|---:|---:|---|
| **Native (`hz4`)** 4-stitch stockinette RVE (4 steps, `dt = 0.01 s`) | `282 DOFs` | `24.14 ms` (`22.94 .. 24.39`) | `10` | `0` | `10` | `173` / `0` | `a6a34a9c...3229fd` (**bit-identical**) |
| **WASM (`V8 14.6`)** 4-stitch stockinette RVE (4 steps, `dt = 0.01 s`) | `282 DOFs` | `19.12 ms` (`19.04 .. 21.26`) | `10` | `0` | `10` | `173` / `0` | `a6a34a9c...3229fd` (**bit-identical**) |
| **Native (`hz4`)** `zouave_bolero-920` woven baseline (3 steps, `dt = 0.005 s`) | `1939 v`, `3744 t` | `11,866.40 ms` (`11,537.66 .. 12,304.39`) | `248` | `227` | `265` | `0` / `0` | `45e35aaf...2a9b5` (**bit-identical**) |
| **Native (`hz4`)** `zouave_bolero-920` coupled knit shell (3 steps, `dt = 0.005 s`) | `1939 v`, `3744 t` | **`16,211.50 ms`** (`15,907.25 .. 16,857.57`, **`1.366x`**) | `269` | `257` | `172` | `2,465` / `0` | `4a50e5db...e100e4` (**bit-identical**) |
| **WASM (`V8 14.6`)** `zouave_bolero-920` woven baseline (3 steps, `dt = 0.005 s`) | `1939 v`, `3744 t` | `10,615.83 ms` (`10,526.20 .. 10,782.29`) | `248` | `227` | `265` | `0` / `0` | `45e35aaf...2a9b5` (**bit-identical**) |
| **WASM (`V8 14.6`)** `zouave_bolero-920` coupled knit shell (3 steps, `dt = 0.005 s`) | `1939 v`, `3744 t` | **`13,012.89 ms`** (`12,947.16 .. 13,156.58`, **`1.226x`**) | `269` | `257` | `172` | `2,465` / `0` | `4a50e5db...e100e4` (**bit-identical**) |

## Honest Performance Findings & Architectural Decision

1. **`6.32x` native / `7.04x` WASM ratio reduction (`8.630x -> 1.366x` native, `1.226x` WASM):**
   - **Closed-form analytical physical curvature Jacobian & exact `Jet<6>` Hessian (`crates/ftx-drape/src/bending/normal.rs`):** Replaces the 18-channel AD sweep (`Jet<18>`) with analytical `physical_curvature_and_jacobian`, guaranteed-PSD Gauss–Newton `knit_bending_local_gn` / `knit_bending_hv_gn`, and exact `Jet<6>` local Hessian verified against `Jet<18>` to `<= 1e-11` relative.
   - **Wing-only Gershgorin–Loewner preconditioner split (`KNIT_WING_ONLY_MASK`) + zero-rigidity hinge skipping + matrix-free inexact SPD PCG (`crates/ftx-drape/src/cloth.rs`, `sparse/precond.rs`):** Splitting only the 3 wing-to-wing pairs `(3,4),(3,5),(4,5)` into a flat `KnitWingSplits` matrix-free correction while skipping replaced interior dihedral hinges (`hinge_rigidity(i) == 0.0`) yields **smaller sparse Cholesky fill-in than the woven baseline** (`L.nnz = 671,874` vs `686,544`), **35% fewer LDLT factorizations** (`172` vs `265`), and **43.6% lower factorization time** (`3,573.92 ms` vs `6,340.45 ms`) with `0` fallbacks and exact equilibrium parity (`1.573e-4 N` final residual vs `5.032e-2 N` woven).
   - **Zero-allocation assembly & constitutive fusion (`crates/ftx-drape/src/knit/constitutive.rs`, `cloth/knit_hysteresis.rs`, `cloth.rs`):** Eliminates `KnitHysteresisBank`'s per-trial `Vec::clone()` heap allocations (`~5.7M` clones/solve), fuses `CoupledKnitMembrane + KnitHysteresisBank` evaluation, streams serial assembly without intermediate `21.3 MB/iter` `Vec<LocalBlock>` buffers, reuses contact blocks across `!projected -> projected` fallbacks, and skips the trailing wasted `M^{-1} r` triangular solve on the final PCG iteration.
2. **Exact Native-vs-`wasm32` Bit-Identity:** All three workloads (`EXP1_RVE_4ST`, `zouave_bolero-920` woven baseline, and `zouave_bolero-920` coupled knit shell) produce **bit-identical SHA-256 vertex digests** across native `x86_64` and `wasm32-unknown-unknown` (Node V8) with zero platform `libm` calls.
3. **Explicit `GK3` Gate Accounting (`<= 1.50x` met; `+0.166x` native / `+0.026x` WASM residual gap to `1.20x` stretch target):**
   - **Accepted (`<= 1.50x` bead acceptance gate):** Both native (`1.366x`) and `wasm32` (`1.226x`) clear the `<= 1.50x` gate while preserving the full physical 6-node `AsymmetricKnitBending` + `CoupledKnitMembrane` + `M=3` Huberized Prandtl–Ishlinskii hysteresis constitutive model, exact energy/CCD/Armijo line search, and `Solver::tol` stopping certificate.
   - **Measured floor vs `1.20x` stretch goal:** Per-phase native profiling (`EXP1_BOLERO_PROFILE`) shows factorization is no longer the bottleneck (`knit_factor_ms = 3,573.92 ms < base_factor_ms = 6,340.45 ms`). The remaining overhead above `1.0x` comes from nonlinear coupled knit constitutive evaluation (`knit_asm_ms = 7,582.86 ms` vs `base_asm_ms = 5,287.85 ms`, plus `hv_ms = 1,100.02 ms` and `precond_solve_ms = 2,371.61 ms` for `2,465` matrix-free 2-ring Krylov iterations). Rather than discarding the physical 2-ring curvature law or relaxing `Solver::tol` to chase the last `0.026x–0.166x`, we **keep the exact physical 2-ring law** and document this measured floor explicitly.

## Historical Pre-Optimization Baseline (Commit `5804a413`, `ovh-a`, 2026-12-08)

Preserved verbatim for longitudinal comparison (`Jet<18>` 18×18 direct 2-ring sparse LDLT, `N = 1`):

```text
EXP1_RVE_4ST dofs=282 isotopy_valid=true min_clearance_mm=1.437 bishop_normals=16 wall_ms=82.49 iters=10 psd_proj=0 fact=10 poincloux_pts=4 flags=1
EXP1_BOLERO verts=1939 tris=3744 base_ms=16735.93 knit_ms=144426.31 ratio=8.630 base_iters=342 knit_iters=404 base_psd_proj=335 knit_psd_proj=401 base_fact=345 knit_fact=407 flags=2
EXP1_HONESTY hardware_execution_authorized=false physical_knitting_validated=false physical_dyeing_validated=false fit_claimed=false
```

## Four-Claims Honesty Boundary

- **Parity:** Native-vs-`wasm32` SHA-256 bit-identity is established on all three `Exp-1` workloads; `Jet<6>` analytical Hessian and `Hv` parity against `Jet<18>` (`<= 1e-11`) and 1-ring-vs-2-ring equilibrium equivalence (`< 1e-7 m`) are verified in `ftx-drape` unit tests.
- **Physics:** Only `KAT-SHELL-1` and `KAT-KNIT-1` establish analytical physics verification; this file records solver timing, convergence, and digest telemetry only.
- **Fit:** `fit_claimed = false`. Nothing computed here establishes physical garment fit.
- **Performance:** Valid strictly for the stated commit (`19cc31f6` + `ci85`), profiles (`bench` native on `hz4` / `wasm-release` on Node `v26.3.0` EPYC-Milan), and `N = 5` repeats; no unmeasured hardware or cross-tool speed claim is made.
- **Fabrication / Hardware:** `hardware_execution_authorized = false`, `physical_knitting_validated = false`, `physical_dyeing_validated = false`.
