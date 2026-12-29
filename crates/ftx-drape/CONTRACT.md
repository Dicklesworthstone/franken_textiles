# ftx-drape contract

The ordinary self-contact drape audits paths of garment vertices against the static displayed
body between solved endpoints. The path is linear between PC2-precision endpoints of each
accepted physical step, including internal bisections. The body's BVH supplies candidate faces;
an exact segment/face predicate rejects only a transverse piercing of a face interior.
Touching an edge, arriving on a face and sliding in its plane remain legal. Four million
candidate checks are shared by all substeps of one nominal interval. The refusal identifies the
source cloth vertex, incident cloth face and body face, and retains a pose interpolated at the
volume-ratio crossing time. Existing endpoint checks still cover cloth faces and self-crossings.
A clean vertex sweep does not certify moving cloth edges, face interiors or swept cloth self-contact.
The sweep is for what the body has and the solver's contact surface leaves out: outer fingers, feet and
folds pressed apart. A body face that surface has too, corner for corner, is passed over
(`ReplayContact::for_drape`): collision detection on every Newton step already keeps each point's own path
outside it. Three adults' trousers were refused in the first sewing step because a cuff slid 50 to 90 mm
round the calf and its straight line cut the calf (`ftx-jn89`). So a viewer that draws straight lines between
frames can show such a corner cut. Solved poses are still checked against every face.
When the solved end is clear and only the straight line to it pierces the body, the interval is repeated
from its start in 2, 4, 8, then 16 equal parts, each converged and audited the same way and 1 µm past its
end, so cloth that lands on the skin cannot leave from the far side. The first division that is clear
throughout replaces the step and `numerical.shortened_steps` reports it. An interval whose solve stalls
(`NotConverged`) is bisected instead, to 256ths at most and in at most 32 attempts, with every part converged
and audited; `stalled_intervals` counts these. Bisection also divides a part whose end is clear and whose
line is not, and it takes over when no equal division works (`ftx-jn89`): a step can both stall and pass
close round the body. If a part still fails, the original refusal stands. Runs with `time_subdivision` keep
their own policy, with the same two reasons to divide a part.
Where contact cut short every Newton iteration of the whole step, its smallest part (a 256th) is tried first. If
contact cuts short every iteration of that too, or if bisection fails, the step is taken again with the default
`AdaptiveBarrierPolicy`, whole and then bisected, before the drape is refused. The policy stays on for the rest of
the drape, as if it had been asked for, and `numerical.stiffened_contact` names the phase and step (`ftx-obvp`). A
tight elastic can press cloth almost onto the skin at the fixed 100 N/m, where dividing the step does not always
help. Bisection tries every size of its first part from that same state, the smallest last, so trying the smallest
first saves the hours of the sizes in between. The trial is counted in `trials` and otherwise discarded.

**FrankenSim-lifted solver, integrator, geometry, adjoint, and microclimate extensions.**
Five deterministic, `#![forbid(unsafe_code)]`, zero-`libm`, zero-`mul_add` modules adapted from
FrankenSim (`source_root` `f6c2ec6714e374fa3253654042d5ce3aed56e19dffc166f7e212617b226751b3`)
extend `ftx-drape` without altering default `ProjectedNewton` / `ImplicitEuler` behavior or the
pinned `kat` / `kat_contact` digests:
- `winding` + `Body::is_inside` / `Body::winding_number_approx`: Barill et al. dipole octree
  (`beta = 2.5`) with zero-allocation bottom-up `refit` for moving closed bodies and exact
  Van Oosterom–Strackee fallback within `|w| ∈ [0.45, 0.55]`, wired into `Contact::first_intersection`.
- `sparse::advanced` + `NewtonStrategy`: `Bsr`, `Precond` (`IdentityPrecond`, `Jacobi`, `Chebyshev`,
  `Ilu0`, `ilu0_shifted`, `ilu0_spd_shifted`), `CsrF32` + `mixed_cg_refine`, fail-closed `pminres`
  with true Euclidean residual and Rigal–Gaches backward-error certification, `eisenstat_walker`,
  and `steihaug_cg`. **Sparse boundary with `ftx-core::sparse`:** `ftx-core::sparse` owns the small
  dependency-free canonical CSR + SPD-only solver (used by `ftx-pattern` AutoKnit Laplacians without
  crate cycles), whereas `ftx-drape::sparse` owns indefinite supernodal KKT LDLᵀ (with 2×2 pivots,
  fixed-pattern `CsrFill`, parallel wavefront scheduling, and optional FrankenTorch `dgemm_bt`) and
  iterative preconditioners, connected via lossless `Csr::from(&SparseCsr)` / `Csr::to_core_sparse`
  (bit-exact `spmv` and SPD solve equivalence checked in `sparse::tests`). `Solver::newton_strategy` / `DrapeOptions::newton_strategy` adds opt-in
  `AdaptiveIlu` (SPD-shifted `ILU(0)`-PCG with Eisenstat–Walker forcing) and factorization-free
  `TrustRegionSteihaug` (unprojected exact Hessian with negative-curvature boundary escape and
  contact CCD); defaults omit the field from `report["numerical"]` and `DrapeOptions` JSON.
- `integrator` + `TimeIntegrator`: opt-in second-order Chung–Hulbert `GeneralizedAlpha { rho_inf }`
  wired through `DrapeOptions::integrator` in variational incremental-potential form with automatic
  consistent initial acceleration (recomputed on phase gravity changes via `Solver::reset_acceleration`,
  transactional on step refusal), generalized-midpoint elastic internal forces `x_{n+1-α_f}` and
  end-of-step IPC barrier + lagged Coulomb friction + CCD at `x_{n+1}`; refuses backward-Euler material
  history fields fail-closed. Verified at `1.0 ± 0.2` (`ImplicitEuler`) and `2.0 ± 0.2`
  (`GeneralizedAlpha` at `rho_inf ∈ {1.0, 0.5, 0.0}`) by `ftx-conformance/tests/time_order.rs` using
  `ftx_conformance::mms::OrderGate`. Operating domain for stiff contact (`ftx-xd85`, 30 mm cylinder
  sewn band, 40 ms sew + 60 ms drape): `rho_inf = 0.0` completes at `10 ms`, whereas `rho_inf = 0.8`
  refuses honestly at `10 ms`/`5 ms` (unresolved `sew[0]` post-impact bounce) and converges, settles
  with zero gating flags, agrees between `AdaptiveIlu` and `ProjectedNewton`, and passes independent
  `ReplayContact` across all physical frames at `1 ms` (`40 × 60`, and also completes at `2 ms`/`0.5 ms`).
- `adjoint`: IFT static-equilibrium adjoint (`Solver::equilibrium_adjoint`,
  `Solver::equilibrium_adjoint_with_reactions`, reusing verified cached `LdltFactor` or factoring
  exact `H(x*)` once), `Solver::nodal_reactions`, `Solver::constitutive_gradient`,
  `Solver::reaction_gradient`, `Solver::constitutive_gradient_with_reactions` (exact
  `d/d[Q11, Q22, Q12, Q33]` and `d/dB` for homogeneous elastic cloth),
  `Solver::membrane_parameter_gradient_with_reactions` and `area_response_stress_derivatives`
  (exact dynamic-length analytical pullbacks for memoryless nonlinear `TabulatedMembrane` and
  `AreaResponse` laws, including compression softening and `H_{FD}` reaction coupling, refusing
  heterogeneous overrides, panel bending, active friction, or material history fail-closed),
  `orthotropic_chain_rule`, and fail-closed `verify_gradient`. Wired into `strip::fit` (refactored
  off fixed `const N` onto dynamic `Vec<f64>`) via opt-in
  `Policy::sensitivity = SensitivityMode::Adjoint` (omitted when default `FiniteDifference`,
  preserving legacy reports) together with `strip::measurement::gradient_dx` across `force_n`,
  `mid_width`, and all four extensometer operators for scalar orthotropic, `response_family`,
  `nonlinear`, and `area_response` (`Preserve` and `Identify`) models, reporting
  `Report::adjoint_solves`.
- `thermal::microclimate`: USSA-1976 dry air / NIST water-vapor `MoistAirState` (Buck 1996
  saturation), 12 validity-gated Nusselt correlations with `NusseltResult::to_exterior` producing
  explicit `Evidence::Estimate` records (never promoted to measured film data), N-patch
  `GrayDiffuseEnclosure` radiosity with row-sum and reciprocity admission, and strict bounded JSON
  evaluator `evaluate_json` (`ftx-microclimate/1` → `ftx-microclimate-report/1`, 16 MiB cap).
These tests establish numerical behavior, convergence order, derivative accuracy, and conservation
only — never runtime speedup (unbenchmarked), empirical material qualification, or physical fit.

**Neural Deformable Optimizer (`nedo`, `NewtonStrategy::Nedo`, `docs/nedo-solver-plan.md`).**
Pure-Rust, `#![forbid(unsafe_code)]`, zero-new-dependency integration of Zhou et al. (2026)
`LearnedOptimizer` pinned to `https://github.com/zhojyu/nedo` commit
`ef77a7c9738d705e24c7d5644e4ef968ea6f485a` (Apache-2.0; `tools/nedo/PIN.md`,
`checkpoints/2026-12-05.pt` `W=96, D=1`, `113,574` `f32` params, payload SHA-256
`1e6d969912ff353553ab3ba1c70fde08852c9ce65ae355d7df5b08499a390e09`).
- **Containers (`nedo::weights`)**: `.ftxnedo` (`FTXNEDO1`, raw or `miniz_oxide` DEFLATE) and
  upstream `NEDW` v1 (raw or pure-Rust RFC 1952 gzip with IEEE CRC32/ISIZE), verified fail-closed
  on magic, schema, parameter count, SHA-256, and finiteness. External weights are never committed
  to git (`*.ftxnedo`, `*.pt` in `.gitignore`).
- **Deterministic mega-fused inference (`nedo::{graph, packed_gemm, model, ft_facade}`)**:
  canonical self-loop sorted 1-ring CSR `MeshGraph`; **2-stage L1-resident vertex-tile pipeline**
  (`TILE_V = 16` vertices/tile, collapsing 12 per-layer passes into `1 + D` parallel dispatches,
  eliminating the `[N, 4W]` heap buffer, and keeping the `16 × 4W` MLP tile `24 KiB` at `W = 96`
  in L1d cache); bounds-check-free pre-packed `MR=4, NR=8` register-tiled `f32` `PackedLinear`
  with `f64`-exact pre-folded `LayerNorm` affine weights and fused in-register `SiLU` / `GELU` /
  residual-add epilogues; branchless pure-IEEE-754 `f32` `exp_neg_f32_det` / `silu_f32` /
  `gelu_f32` / `tanh_f32_det` (`<= 1–3 ULP`, zero `libm`/`rintf`, NaN-preserving, auto-vectorized)
  and native `f32` `LayerNorm` / CSR neighbor mean (matching PyTorch `float32`); exact `SO(3)`
  `AxisFrame::YUpCanonical` `(x,y,z)_ftx <-> (x,z,-y)_nedo`; and Paper Algorithm 1 per-component
  `NedoHistory` ranges (auto-populated for `outfit.rs`). Default and `--features parallel` /
  `wasm32` builds remain 100% bit-identical across thread counts and targets.
  - *Opt-in FrankenTorch backend (`--features frankentorch`, `nedo::ft_facade` single chokepoint)*:
    routes both the 5 heavy NeDO tile GEMMs (`k, n >= 32`, 98.9% of FLOPs) via
    `frankentorch-kernel-cpu` (`ft_kernel_cpu::matmul_tensor_contiguous_f32_into`, pinned `=0.1.1`)
    AND supernodal sparse LDLT right-looking blocked elimination (`FT_BLOCK_NB = 16`, aligned `4 × 4`
    with `pack_one_pivots_4x4`, stack-buffered 1×1 micro-panel pivots) plus lower-trapezoidal
    trailing/Schur-complement updates (rectangular bottom `FT_RECT_BLOCK_COLS = 64` + triangular
    top `FT_SCHUR_BLOCK_COLS = 24`, `FT_SCHUR_MIN_K = 8`, `FT_SCHUR_MIN_WORK = 4096`, 4-pivot
    register-tiled transpose packer, top-of-tree `allow_parallel` heavy-light symmetric triangular
    pairing at `>= PANEL_PARALLEL_WORK` with zero nested Rayon inside leaf subtrees) via
    `ft_kernel_cpu::matmul_rhs_transposed_contiguous_f64_into` (`dgemm_bt`). All builds (default,
    `wasm32`, `parallel`, `frankentorch`) also share worker-local reusable `FrontScratch`
    (`pos`, lower-triangle-zeroed dense `f` up to 8 MiB/thread, child `map`, panic-safe `PosReset`,
    eliminating per-front `mmap`/`munmap` churn — verified with an upper-triangle `f64::NAN`-poison
    unit test), packed lower-triangle `Update` buffers (`remaining * (remaining + 1) / 2`, halving
    Schur stack memory and `extend-add` traffic), lower-triangle-only original-`a` scatter,
    4-column unrolled `rank1_update_block`, 3-pivot fused `apply_deferred_column`, 3-column fused
    `forward_step` panel GEMV, contiguous `L` harvest, and (`--features parallel`) chain-compressed
    bottom-up upper-tree wavefront scheduling (`factor_upper_tree`) — all 0-ULP bit-identical on
    default builds (and `1T == 3T == 4T` bit-identical under `frankentorch`). Also features
    AVX2 8×8 blocked pre-transposed `[K, N]` weights (`ft_kernel_cpu::transpose_2d_f32`), early
    physical-core Rayon pool auto-configuration (`ft_kernel_cpu::pool::configure_global_pool()`,
    avoiding SMT hyperthread contention on both NeDO and `ProjectedNewton` while honoring
    `RAYON_NUM_THREADS` / `FT_RAYON_WIDTH`), bounded worker-local buffer reuse (`with_worker_tile`,
    `with_schur_pack_f64_scratch`, capacity-reserved `with_schur_f64_scratch`, `<= 2 MiB/thread`,
    separate full + uneven tail output buffers and cached `TensorMeta` so `reused_output == true`
    on 100% of steady-state calls with zero heap allocs or zero-fills), load-balanced tiling
    (`choose_ft_tile_v`, up to `432` rows at `W=96` keeping 121–1728v meshes at 1 tile/thread and
    `MAX_WIDTH = 512` strictly below `PAR_MIN_FLOPS`), 8-lane SIMD-friendly LayerNorm reductions +
    read-only final-block residual LayerNorm (mirroring `add_layer_norm_forward_f32`, eliminating
    dead `scratch.hidden` writeback), 0-ULP register-tiled `csr_neighbor_mean_tile_f32` (all
    builds), runtime-dispatched AVX2+FMA (`KernelFmaAvx2`), and automatic MXCSR `0x1F80`
    restoration — keeping `ftx-drape` `#![forbid(unsafe_code)]` and zero extra deps on default /
    `wasm32` builds. Hardware FMA stays bit-for-bit thread-count-invariant (`1T == 3T == 4T`
    verified on 25,600+ DOF saddle-point KKT with 2×2 and delayed pivots) and within `<= 1e-5` of
    pinned PyTorch `2026-12-05.pt` (`~1e-6` ULP difference from non-FMA SSE2/WASM).
- **Thickness-aware DAT & gradient-only path (`nedo::dat`, `Contact::gradient`, `Solver::gradient_ctx`)**:
  per-vertex separating-plane truncation with half-space margin `m = 0.5 * thickness + separation_eps`
  (exact upstream DAT at `thickness == 0`, strict positive IPC barrier gap `distance' > thickness`
  for `thickness > 0`), re-enforcing partial fixed-axis Dirichlet constraints before exact
  `Contact::step_bound` ACCD + dihedral branch guard, and gradient-only evaluation verified
  bit-identical to `assemble_ctx` (refusing penetrating contact `NonFinite` fail-closed).
- **Solver & polish (`NewtonStrategy::Nedo`, `NedoPolish`, `NedoTruncation`)**: default
  `ProjectedNewton` / `ImplicitEuler` paths and non-NeDO `sim_report.json` bytes stay bit-identical.
  `Solver::run_transactional_trial` transfers live `NedoScratch` buffers without copying or
  reallocating per step while preserving exact rollback on failure. `NedoPolish::{ProjectedNewton,
  TrustRegion}` certify FrankenTextiles's exact `Solver::tol` gate; opt-in
  `NedoPolish::FixedIterations` sets `SolveReport::nedo_fixed_budget = true`, excludes fixed-budget
  steps from `consecutive_quiet_steps` / `quiet_gravity_steps` and `settled`, adds gating flag
  `nedo_fixed_budget_not_newton_converged` to both woven (`run.rs`) and knit (`knit/drape.rs`,
  re-sealing `DrapeUncertaintyReceipt`) reports alongside exact final residual and explicit
  `no_claim`, and refuses `static_solve` fail-closed (`run.rs` upgrades optional
  `static_equilibrium` comparisons to `ProjectedNewton`).
- **Four-Claims evidence**:
  - *Parity:* `crates/ftx-conformance/tests/nedo_conformance.rs` passes `<= 1e-5` NN and `<= 1e-12`
    DAT against pinned PyTorch oracles `tests/fixtures/oracle/nedo/nedo-synthetic-v1.json` (unconditional)
    and `nedo-2026-12-05-reference.json` (`--include-ignored` with converted `2026-12-05.ftxnedo`: 8/8 passed
    on both default pure-safe and `--features frankentorch` at 1T/4T/8T).
  - *Physics:* Free fall, hanging cloth equilibrium (`<= 1e-5 m` vs `ProjectedNewton`), body+self
    contact with thickness (`0` intersections, `min_z > thickness`), `DiscreteShells` 60° crease,
    multi-component bit-isolation, failed-step transactional rollback + resume equivalence, MXCSR
    `0x1F80` invariant, and repeated-run + `--features parallel` determinism digests.
  - *Fit:* Never claimed.
  - *Performance (`benches/nedo_vs_newton.rs`, `x86_64` Linux, AMD EPYC-Milan Zen 3 8-vCPU, release,
    pinned `2026-12-05.ftxnedo`, `W=96, D=1`, `113,574` params)*:
    - Pure `forward_step` neural kernel (4 threads vs pinned PyTorch 2.13.0 CPU at its strongest 4T setting):
      - `N=121`: Baseline Rust `2.762 ms` → Pure-Safe portable `0.409 ms` (`x86-64-v3`: `0.243 ms`) → **FrankenTorch portable `0.181 ms`** (`15.3×` vs baseline, `2.25×` faster than PyTorch `0.408 ms`).
      - `N=441`: Baseline Rust `5.550 ms` → Pure-Safe portable `1.179 ms` (`x86-64-v3`: `0.664 ms`) → **FrankenTorch portable `0.534 ms`** (`10.4×` vs baseline, `1.52×` faster than PyTorch `0.810 ms`).
      - `N=961`: Baseline Rust `11.942 ms` → Pure-Safe portable `2.071 ms` (`x86-64-v3`: `1.387 ms`) → **FrankenTorch portable `1.165 ms`** (`10.3×` vs baseline, `1.24×` faster than PyTorch `1.450 ms`).
      - `N=2500`: Baseline Rust `29.119 ms` → Pure-Safe portable `5.924 ms` (`x86-64-v3`: `2.547 ms`) → **FrankenTorch portable `2.808 ms`** (`10.4×` vs baseline, `2.15×` faster than PyTorch `6.046 ms`).
    - End-to-end cloth solve (`--features frankentorch`, quiet CPU `load 0.64..1.64`, 1T / 4T /
      auto-pool, `h=1/24 s`, `E=200 N/m`):
      - Blocked AVX2+FMA `dgemm_bt` supernodal LDLT (rectangular bottom `FT_RECT_BLOCK_COLS=64` +
        triangular top `FT_SCHUR_BLOCK_COLS=24` with heavy-light pairing) + chain-compressed
        `factor_upper_tree` bottom-up wavefront parallelism + reusable `FrontScratch` + packed
        lower-triangle `Update` + reciprocal 1×1 column scaling (with subnormal guard) + 4-col
        unrolled `rank1_update_block` + 3-pivot fused `apply_deferred_column` + 3-col fused
        `forward_block_and_panel` / `dot4_triple` `backward_panel_and_block` solves + lazy-AABB
        deterministic parallel DAT accelerates `ProjectedNewton` and `Nedo(PN)` across every size
        vs the pre-blocked Pass-4 baseline:
        `hang_10x10` `4.065 ms/step` (auto-pool; 4T `4.105`, `-33.4%` vs `6.159 ms`; 1T `4.469 ms`),
        `contact_10x10` `3.517 ms/step` (auto-pool, `-17.9%` vs `4.285 ms`; 4T `3.644 ms`; 1T `4.099 ms`),
        `hang_20x20` `16.771 ms/step` (auto-pool, `-36.9%` / `1.59×` vs `26.597 ms` and `-19.6%` vs
        Pass 7 `20.852 ms`; 4T `17.180 ms`; 1T `24.052` vs `37.553 ms`, `-36.0%` / `1.56×`),
        `contact_20x20` `12.403 ms/step` at 4T (`-24.5%` / `1.32×` vs `16.424 ms`; auto-pool
        `13.957 ms`; 1T `18.030` vs `23.764 ms`, `-24.1%` / `1.32×`),
        `hang_30x30` `43.803 ms/step` on auto-pool (`-39.4%` / `1.65×` vs Pass 4 `72.342 ms` and
        `-16.4%` vs Pass 7 `52.368 ms`) / `45.637 ms/step` at 4T (min `42.189 ms`, `-36.9%` /
        `1.59×`; 1T `73.432` vs `111.252 ms`, min `69.487 ms`, `-34.0%` / `1.52×`), and
        `hang_30x30 Nedo(PN, k=4, DAT)` `49.154 ms/step` on auto-pool (`-37.2%` / `1.59×` vs Pass 4
        `78.322 ms`; 4T `54.339 ms`; 1T `92.314` vs `133.988 ms`, `-31.1%` / `1.45×`, exact
        `1.13e-11` residual, `39` vs `41` Newton iters).
      - `Nedo(Fixed, k=4, DAT)` runs in `1.443 ms/step` at 121v (4T, `2.8×` vs `ProjectedNewton`),
        `3.407 ms/step` at 441v (4T, `5.0×` vs `17.180 ms`), `12.294 ms/step` on `contact_20x20`
        (4T, `0` intersections, `2.87e-4 N` residual), and `7.640 ms/step` at 961v (auto-pool,
        `5.7×` vs `43.803 ms`, `0` intersections, `1.99e-3 N` residual). Pure `forward_step` reaches
        `0.217 / 0.612 / 1.110 / 2.658 ms` (`121/441` 4T, `961/2500` auto-pool; up to `2.27×`
        faster than PyTorch 2.13 CPU 4T at `N=2500`).

**Browser live figure (outside this crate, `ftx-ruyy`).** `showcase/public/live/engine/` is a separate WebGPU
port, in f32, of FrankenTextiles's cloth energy (orthotropic axis-aligned & principal softening, quadratic &
Discrete Shells bending, waistband elastics — checked against `live_elastic_gradient`) and opt-in NeDO forward
pass (checked against PyTorch oracles), driven by the cloth model `ftx-wasm` exports
(`WebDrapeSession::live_export`). Its default solver is Vertex Block Descent (`VBD`, 10 Gauss–Seidel sweeps per
substep + 3-DOF rigid coarse translation correction + 10/s velocity damping, with NeDO opt-in via `/live/?solver=nedo`),
and its body and default cloth-cloth contacts are lagged pair-force plane penalties with rest-gap exclusion rather
than this crate's IPC log barrier. It claims nothing this contract claims: it is a fixed-budget preview. A pose is
certified only by `WebDrapeSession::certify`, i.e. by this crate's admission checks and projected Newton. See
`docs/live-cloth-plan.md`. Within this crate (`ftx-drape::vbd`, `NewtonStrategy::SubspaceVbd`), a deterministic
pure-Rust multilevel smoothed-aggregation coarse-subspace VBD solver (`k <= 32` dense Cholesky + colored `3×3` VBD
sweeps) and optional Jacobi `3×3` diagonal-Hessian whitening for NeDO (`Solver::set_nedo_diagonal_whitening`) are
available opt-in; see `docs/nedo-solver-plan.md` §8 for 441v–4,225v and `10,000 N/m` stiff-cloth native/`wasm32`
benchmarks and bit-identical native-vs-`wasm32` digests (`tools/check_nedo_wasm.cjs`).

**Physics and draping realism extensions (`FTX-27`).** Opt-in physical, meshing, start-state,
contact, and rendering upgrades preserve bit-identical legacy defaults (every new option is omitted
from JSON reports and `DrapeOptions` / `FoldSettings` when at its legacy default):
- **Finite-angle Discrete Shells dihedral bending & authored creases (`FTX-27a`)**:
  `BendingModel::DiscreteShells` evaluates `½·B·w_d·(θ − θ₀)²` via deterministic `Jet::atan2`,
  eliminating in-plane stretch pollution and quadratic hairpin torque collapse. Patterns may declare
  optional `crease_angle_deg ∈ (−180, 180)` on piece `internal` polylines (inserted as pinned CDT
  constraints in `garment::build_garment_with_options`) or on seams; `scene` binds their signed `θ₀`
  onto matching welded hinges, and `Solver::check_bending_model` refuses non-zero rest angles under
  `BendingModel::Quadratic` or characterized panel bending fail-closed. Exact hairpins, degenerate
  faces and invalid rest metrics refuse before assembly. A conservative bound on each incident
  face normal admits the entire trial segment, preventing an apparent energy decrease across the
  signed `atan2` branch or an intermediate face collapse. Projected Newton, Adaptive ILU and trust
  region steps share this bound; Generalized Alpha checks both endpoint and elastic midpoint paths.
  Unadmitted warm guesses are bypassed. Failed steps preserve accepted state and `ccd_limited`
  continues to count contact restrictions only. Direct regressions live in `elements::tests` and
  `cloth::strategy_and_integrator_tests`; these numerical safeguards do not qualify fabric or fit.
- **Anisotropic aerodynamic drag & SE(3)-invariant Rayleigh damping (`FTX-27b`, `ftx-aero-wind`)**:
  `damping::AirDrag` (variational strictly convex PSD normal/tangential crossflow and skin-friction
  drag on relative velocity `v_cloth − v_air` with optional prescribed uniform world-space ambient
  air velocity `air_velocity_m_s`, supporting both `ImplicitEuler` and `GeneralizedAlpha`) and
  stiffness-proportional Green-strain-rate / dihedral-rate Rayleigh damping (`DampingOptions`).
  Stationary air (`air_velocity_m_s = [0, 0, 0]`) bypasses subtraction and omits the JSON key so
  omitted and explicit-zero wind have identical arithmetic and receipts. An active
  wind load refuses both the conservative static solve and its adjoint, including material and
  reaction gradients. Still air, zero density, and zero drag coefficients exert no steady load.
  Rayleigh damping also vanishes at equilibrium and permits the same static sensitivities.
  Drag coefficients remain uncalibrated reference defaults and prescribed wind does not claim
  measured airflow or real garment fit. Internal damping also follows characterized panel curvature:
  normal-projected patches use signed raw curvature increments; vector-Hessian patches use a
  differentiated corotating source-triangle frame. Both preserve the source tensor and reference
  area, ignore preferred-curvature offsets, and dissipate no rigid translation or rotation.
  Replaced scalar hinges are not counted again. Internal rates use endpoint backward differences
  under both integrators; this is not a second-order Kelvin–Voigt discretization under GeneralizedAlpha.
  Colored SubspaceVBD vertex sweeps include the same source-panel rate forces and projected
  tangent blocks as the full and coarse assemblies. Isolated flattening and single-coordinate
  response tests cover both panel laws, including the endpoint rate scaling under both integrators.
  `AirDrag.air_velocity_m_s` optionally prescribes one finite world-space `[x, y, z]` air velocity
  in m/s (z up). Both the variational drag terms and consistent initial acceleration use cloth
  velocity relative to that air. Omission or an all-zero vector preserves the original still-air
  arithmetic and JSON. Moving air can supply mechanical energy; it is not a thermal-convection
  boundary, a spatial flow solve or measured fabric drag. Nonzero prescribed wind refuses the
  optional static comparison because its gravity-only potential cannot balance that load;
  the accepted dynamic result remains available. Analytical forces, common-velocity invariance,
  both integrators' derivatives and actual resting/comoving cloth are covered by focused tests
  in `damping::tests` and `tests/kat_realism.rs` (`ftx-aero-wind`).
  Enabled drag uses positive three-point degree-two area quadrature of the linear triangle
  velocity field, retaining rotational/flapping resistance when the centroid is stationary.
  Barycentric force and Hessian assembly share the potential's weights and existing triangle
  sparsity; consistent initial acceleration uses the same distributed nodal forces. The linear
  low-speed tangent is the consistent triangle area matrix, not a centroid rank-three reduction.
  Active nonuniform-velocity trajectories change from the former center-only rule. The default
  disabled law is unchanged; nonlinear drag still needs spatial refinement and is not an airflow,
  shielding or empirical fabric model. See `docs/motion-wind.md`.
- **Principal-strain tension-field softening (`FTX-27c`)**: `CompressionModel::Principal` applies
  the `C²` `tanh` blend to Green-strain eigenvalues through a shared spectral transform for linear
  and characterized nonlinear membranes, Maxwell histories, and homogeneous elastic adjoints.
  Projector divided differences provide consistent forces and exact Hessians at repeated and nearly
  repeated eigenvalues; source stiffness stays in its authored grain frame. Physical strain and
  effective response domains remain enforced, and area responses use the raw physical metric.
  Histories retain the selected transform from initialization and refuse a changed selector.
  Plastic return maps still require axis-aligned compression. This numerical softening is not an
  empirically qualified anisotropic tension-field constitutive law.
- **Folded-hem & seam-allowance construction mechanics (`FTX-27d`)**: `ConstructionMechanicsOptions`
  and `compute_construction_field` apply uncalibrated area/bending multipliers on open hem bands and
  sewn seam allowances (refused on characterized material records and panel bending).
- **Adaptive IPC barrier & stick-slip friction (`FTX-27e`)**: `AdaptiveBarrierPolicy` (Li et al.
  2020 initial scaling + between-step gap escalation, transactional rollback on refused trials) and
  smooth Stribeck `StickSlipFriction` (`μ_s ≥ μ_k`, refused on characterized material records).
- **Adaptive meshing & interior Lloyd CVT smoothing (`FTX-27f`)**: `MeshOptions` /
  `build_garment_with_options` with curvature/gather-graded refinement and bounded CVT smoothing;
  `study::Session` charges `mesh_bound` at `min_spacing_mm` when active.
- **Self-repelling start-state relaxation (`FTX-27g`)**: `SelfRepulsionOptions` /
  `start_state_with_repulsion` / `relax_with_repulsion` with deterministic VT/EE separation
  impulses preserved through backtrack checkpoint replay. Existing BVH queries stream candidates
  in fixed order without materializing a quadratic edge-pair list or an oversized-edge Cartesian
  product. Start queries use one primitive per leaf, so the allowance covers overlapping
  closed boxes without charging unrelated neighbours in the same leaf. Larger trees cost
  extra linear storage. `max_candidate_checks` bounds the complete call (default 32 million, supported range
  1–128 million, omitted from JSON at its default); primary relaxation and every body, self-contact
  and displayed-body recovery checkpoint in a scene share one allowance. Standalone public
  relaxation calls retain independent allowances. Exhaustion returns
  `BudgetExceeded`, non-finite separation geometry refuses, and no partial start is returned.
  Body, seam and final exact contact admission remain authoritative; this is a bounded start
  heuristic, not a general untangling guarantee or empirical layer-order qualification.
  The same opt-in pass now queries cloth edges against body faces and body edges against cloth
  faces. Exact segment/face witnesses catch an interior piercing even when all vertices and
  endpoint/edge proximity checks miss it. Body-feature corrections use the requested body clearance
  and outward normals, move welded members together, and share the existing candidate allowance.
  Immutable welded topology and body query trees are prepared once and reused across the scene's
  primary and fallback relaxation blocks. A complete sweep validates
  every finite corrected position before publishing; zero body clearance is a no-op. The ordinary
  exact contact audit can still refuse symmetric, infeasible or unresolved starts. The existing
  native `--start-self-repulsion` and portable option reach this path without a new schema.
  Earlier-checkpoint recovery also admits the actual source-qualified per-piece contact offsets.
  A triangle-clear start that overlaps a selected material's physical thickness can therefore
  recover through the same bounded relaxation history. Every candidate retains its material IDs,
  welds and full offsets; invalid source/domain inputs still refuse. Explicit checkpoints are not
  replaced, and an unsuccessful search leaves the caller's start and positions unchanged.
  Homogeneous and legacy offset-ramp admission retain their existing behavior.
- **Offline stills & 3D viewer shading (`FTX-27h`)**: deterministic 2×2 MSAA, grazing sheen, and
  16-sample AO in `render`, plus physical fabric sheen, 3-point shadow rig, legible toggle, wireframe
  overlay, and named camera views in `assets/fold_viewer_template.html`.
Honesty boundary (Four Claims): KATs in `tests/kat_realism.rs` and crate unit tests establish
numerical/physical laws, determinism, and fail-closed refusals only — never calibrated textile
constants, runtime speedups, or physical garment fit.

**Drafting and flat checks on a selected body (plan §8).**
`drafting::PreparedPatternBody` resolves an optional intact accepted report through
the existing `FittedBody` authority, or fits the supplied tape evidence when the
report is absent. Initial drafts and later validation use one `FlatFitBody` in the
source measurement pose. Tape fits straighten the elbows at 35 degrees. Accepted
reports keep their 35-degree A-pose. `draft_on_selected_model` supplies it to all three programs;
the accepted-only `draft_on_model` wrapper remains available. Dimensions,
landmarks, section radii and placement frames use that same selected shape. Missing
required anatomy refuses; separate explicit hand/foot passage evidence supplies only
the selected program's opening requirement. PRIOR_ONLY and MODEL_FIT passage sources
refuse. Flat validation uses the same body; prediction uncertainty is not invented.
The returned `ftx-body-draft/1` evidence records model readings, residuals,
reference/model identity, original passage records and, when supplied, the exact
accepted source-text hash. An initial pattern binds that identity; later validation
returns separate evidence without changing existing geometry or drafting metadata.
Trouser body rise is the reference vertical waist-to-crotch distance, without an
inferred seated allowance. Original measurements and readiness remain independent.
No model fallback, image-pose reuse or physical-fit qualification is introduced.
`PreparedPatternBody::from_fitted` gives material/design studies the same passage
admission on their already selected `FittedBody`, with no second shape fit.
`flat_fit_identity` retains the existing canonical model identity and adds only
required independent passage evidence under `supplemental_measurements`.
Unrelated measurement names cannot supplement or replace model dimensions.

**Body-contact start recovery (ftx-jnqs).** If the final kinematic start remains intersecting
after the existing exact body untangler, scene construction now tries earlier relaxation checkpoints
before refusing. Complete 200-iteration blocks take precedence, followed by the existing 25-iteration
push-out checkpoints. Each candidate retains the original pre-sewn state, welds, rest geometry,
material assignments and gather weights; its strain receipt is recomputed from its actual replay.
Both pre- and post-untangle material-domain admission remain required. Non-contact refusals propagate,
failed searches publish no candidate, and explicit caller-supplied checkpoints are never replaced.
Body, self-contact and displayed-body recovery share this replay policy. Every complete and partial
block's strain receipt is measured on the actual candidate, including non-divisor repulsion periods.
Only contact refusals permit another checkpoint; source, material-domain, non-finite and work-budget
failures stop the whole search, even if an earlier candidate passed or leg separation is attempted.
The scene-owned relaxation context carries one monotone candidate counter through initial work,
coarse replay, fine replay and later contact recovery; explicit checkpoints cannot renew it.
Focused tests cover exhaustion after an admissible incumbent and exact cached/uncached replay.
Any selected start must still pass physical contact, self-contact and displayed-body admission before
dynamics. The original rejected iteration count survives subsequent self-contact or leg-start repair.
The synthetic closed-body regression verifies this formerly unreachable recovery path; it does not
qualify the unchanged 385 mm sleeve on Anny or establish physical garment fit.

**Local sewn folds (ftx-upyp).** After the other start repairs fail, a single garment with
self-contact can clear the nearby displayed skin and relax locally crossed faces (at most four mesh
edges apart along the sewn cloth), the cloth between them and their immediate neighbours. The shared candidate budget covers the skin and cloth queries.
At most eight half-steps are allowed, with displacement bounded by two mesh spacings.
The replacement must pass the same scene, material and contact checks. The report gives
the actual start strain and `start_local_repair` gives the number of welded vertices moved
and largest move in mm. When that fails and parting the legs was refused, the same repair runs once
more from the parted legs, for the folds that parting leaves at the crotch fork. There a leg may lie up
to one mesh spacing past the middle before the clearance is added. The local repair's limit is measured
from the parted legs, and the leg move keeps its own entry in the report. Last, the legs of each earlier
relaxation checkpoint are parted, latest admitted first (`ftx-wmic`). This changes initial placement
only. Sewing, trajectory admission and numerical settling can still fail.

When those half-steps leave nothing crossed but layers still closer than the cloth is thick, more
smoothing only draws them closer. The repair then goes back to the first positions with nothing crossed
and pushes such layers apart along the line between them, in at most eight sweeps toward the contact
thickness plus `dhat` (`part_layers`; `ftx-y2sp`, `ftx-jn89`). With nothing crossed, each layer lies on
a known side of the next and stays there. The first start admitted is taken, the limit is still one mesh
spacing, and a start with cloth still crossed is never treated this way. Nor is one where two layers touch
(within 1 µm, as two copies of a piece in one place do): nothing says which lies outside, so it is refused.
Declared outfit layers are lifted into their order before this step. A start admitted by any repair
above is unchanged. One that used to need the relaxation with its layers held apart (next) can now be
admitted here instead, and then drapes with other frames.

**A start relaxed with its layers held apart.** When the start still crosses itself after every repair
above, `start_scene` relaxes it once more with `start_self_repulsion` at its defaults, or at the
contact thickness plus `dhat` when that is larger, and with twice the default allowance (64 million
candidate checks). A start that was admitted before is untouched, bit
for bit. The replacement passes the same admission, and the report gives `start_repulsion_repair`. It
is not tried on a recorded start, on an outfit of two or more garments, or after a lapped front was
refused: such a start could be free of crossings with that cloth on the wrong side.

**Optional convergence-driven subdivision.** `DrapeOptions.time_subdivision` connects the existing
transactional `Solver::step_subdivided` to ordinary sewing, gravity and settling. Explicit
`max_halvings` and `max_trials` bound the whole run; every requested base interval needs at least
one available trial. Two things cause deterministic chronological bisection: `NotConverged`, and a part that
ends clear of the displayed body on a straight line that cuts it. No source
domain, tolerance, thickness, contact law or elapsed interval is relaxed. A complete nominal
interval, its contact-offset ramp, caches, friction and material histories publish together, or
refuse with no partial frame. Output geometry keeps the original equally spaced nominal clock.
Optional per-interval receipts retain all accepted physical durations, solver reports, endpoint
contact diagnostics and instantaneous speeds; energy values are never summed across step sizes.
Quietness and declared-hold speed checks include every accepted physical endpoint. Scenario
reservation charges the full trial allowance before running alternatives. Omission preserves the
original path and report fields. Synthetic production-phase retry/rollback, ordinary sewn-frame
replay and scenario-budget checks support numerical behavior; this is neither a time-discretization
error controller nor a continuous-contact, material-validation or garment-fit claim.

**Active-contact source requirements.** Uniform and per-piece drapes require body friction but
do not require absent same-sheet friction when self-contact is disabled. Missing observations stay
null in the source-bound mechanical report; no inactive interface is filled with zero. Supplied
friction retains its original evidence and physical checks, and enabling self-contact still
requires all diagonal and pair observations before solver work. Liquid binding/replay uses the
same active contact policy and exact source checks. Real sewn-band regressions compare positions,
velocities, masses and frames against complete records with identical active physics. These tests
establish numerical admission/equivalence, not empirical material or fit qualification.

**Simulation scope and material ownership.** Explicit `sim: false` pieces keep their validated
source snapshots without compiling unused mechanical laws. An unused pattern default is also a
source record, not a requirement that every active override share its characterization. Only active
source pieces contribute material fields, thickness envelopes and required contact pairs. Missing
placement does not imply exclusion: ordinary garment admission still requires placement on every
active piece. All supplied source records and interface observations remain validated, including
dormant ones; no unknown material is replaced by a fabricated mechanical default. Liquid replay
checks the same active source identities and reconstructs contact coefficients from their retained
observations. Manufacturing keeps every authored cut piece regardless of the drape-only exclusion.
Actual sewn-drape regressions and native/portable binding/BOM checks cover these separate consumers.

**Authored initial temperatures on moving body coverage.** Optional
`motion.transient_coverage.initial_instance_temperatures_c` resolves exact retained physical
instances against the explicit scalar fallback. Covered layer cells and exposed source remainders
start at the same source-qualified temperature without merging pieces that share a material.
The existing reference-mass enthalpy remapper carries those states through coverage, pose and
depth-discretization changes. Present-only receipts bind source model, initial frame, owner map,
resolved values and actual extrema; omitted maps preserve the original scalar path and wire output.
Unknown/unretained names, empty maps, uncharacterized temperatures and dissipation-heating
combinations refuse independently of other scenario consumers. No initial depth profile, measured
conditioning, wet law or physical garment validation is inferred. Known-answer checks in
`thermal_motion`, `study::heat::coverage` and `material_scenario` cover enthalpy, ownership and replay.

**Source-qualified vapor potentials** (`thermal::vapor`, `ftx-vc1`). Characterized drapes retain an
independent material/ownership/geometry frame without requiring dry conductivity or heat capacity.
Explicit vapor conditions reuse `ftx-pattern::material_vapor` per source-locked material column,
then integrate potential heat and mass flux over current cloth triangles once, with piece totals.
Nonuniform conditions require the exact column-model identity; stale geometry/material receipts,
unadmitted source protocols and missing Ret refuse independently of mechanical/dry-heat results.
Optional study evaluation uses each freshly draped alternative and each actual motion endpoint.
Frozen replay preserves exact source policy and current/reference area distinctions. Independent
sheet sums are not covered-body evaporation, water availability, latent heat feedback or a warmth/
comfort/physical-validation claim. See `docs/vapor-resistance.md`; analytical/source-only tests and
`material_scenario` exercise canonical consumer equality and real sewn geometry.

Complete positive source Ret endpoints also propagate through these same current-area sheets,
covered-body regions and positive-duration motion samples. Each optional range is conditional on
the fixed geometry, boundary inputs and retained integration rule. A missing or unrepresentable
contribution keeps the aggregate range unavailable while preserving nominal results. Source repeats
do not require an independence assumption; no SD/CV conversion, confidence level, unsampled-motion
error bound, moisture supply or latent cooling follows from these ranges.

**Qualified parallel material memory.** `Solver::with_membrane_histories` atomically binds matching
per-triangle elastoplastic/Maxwell branches from one qualified complete material. The original
individual binders refuse a joint half-law; absent joint declarations retain mutual rejection.
The existing incremental potential, exact derivative chain and reactions add Maxwell response to
the elastoplastic equilibrium branch once. Both histories and their separate physical dissipation
ledgers commit with accepted geometry/velocity/contact state; failed steps roll back both. Unit
compression and original grain/rest ownership are required. Canonical sewn scenes and timed strips
use the same binder. `tests/parallel_membrane.rs`, `tests/strip_history.rs`, `tests/relaxation.rs` and
the internal geometric derivative test cover known answers, source/domain refusal, independent
ledgers, real sewn ownership and rollback. This is a declared parallel network, not same-branch
viscoplasticity or measured textile acceptance; see `docs/material-parallel-memory.md`.

**Purpose.** The cloth solver that replaces Blender's (plan §11): an orthotropic Green-strain membrane
rotated to the grain, quadratic hinge bending, lumped inertia, and implicit Euler solved by Newton on a
sparse LDLᵀ with an Armijo line search; a static solve; and contact with a static body (IPC barrier on the
thickness-offset gap, additive CCD, lagged smoothed Coulomb friction); and the garment mesh of spec 04 §2
(`garment.rs`). Placement, pre-sew, the drape schedule and the reference's metrics are described below.
Optional cloth self-contact adds moving cloth–cloth barriers and independent friction.

**Anny clothing collider.** CLI, portable fold and fitted studies share `ftx_body::clothing_collider`, which is `ftx_body::clothing_skin_with_limbs`
(defaulting to `HandCollider::Wrist` and `FootCollider::Ankle` in `ftx-scenario-body/1`, which is `ftx_body::clothing_skin`):
dominant-bone wrist/foot regions (or finger bases/first phalanges under opt-in `palm`/`knuckle`; under opt-in `full` no hand region is capped) and paired `levator05` facial details are replaced by centroid caps.
The complete detailed source can self-intersect; that negative must still fail `audit_surface`.
No audit exclusion or tolerance relaxation is applied to the proxy. Retained source coordinates
are unchanged unless the posed surface crosses itself: then shallow skin folds are pressed apart by at
most 12 mm and reported (`body_contact_proxy.skin_folds`, `ftx-body` CONTRACT), and a deeper crossing is
still refused. Measurement/display geometry remains complete. Reports retain the selected
roots, synthetic cap count, and rest-to-posed volume diagnostics (`rest_volume_m3`, `posed_volume_m3`,
`volume_change_fraction`, `lbs_volume_loss_advisory`) in `body_contact_proxy` (inside the study body
report for studies).
This supports the scoped clothing calculation, not facial/hand/foot contact or physical fit.

**Nappy occupancy on selected bodies.** An explicit `wearer.nappies: true` invokes the shared body
calibration against fused `seat_over_nappy` in the fixed 35-degree measurement pose. Collision,
display and every motion endpoint reuse the derived parameters; the fitted/accepted source shape,
its mass and residuals retain their original identity. Reports separately identify the occupied
shape and reference geometry, and immutable flat-fit context adds only its computed
`seat_over_nappy` value alongside bare anatomical measurements. Missing or unreachable required
occupancy refuses before simulation. Target source/uncertainty is retained without promoting chart
priors to measurements or adding nappy material, friction, mass, thermal or vapor properties.

**Selected-body posture.** Scenario bodies can select initial `legs`
(`standing`, `seated`, `squat`), finite `leg_fraction` in 0..1, `skinning` (`lbs` or `dqs`),
`hand_collider` (`wrist`, `convex`, `palm`, `knuckle`, `full`), and `foot_collider` (`ankle` or
`convex`) independently of straight-arm abduction. Defaults (`standing`, `1`, `lbs`, `wrist`,
`ankle`) remain omitted from serialization, preserving the original standing workflows and
identities, and motion endpoints reuse the same skinning, hand collider and foot collider. The
source shape, reference measurements and calibrated nappy
occupancy stay fixed while the initial garment placement uses the requested posture. The existing
surface and collision gates still decide whether that setup can run. No implicit standing substitute,
anatomical correction or empirical rise/seat-fit claim is introduced.

**Changing prescribed wind.** A motion request may supply `air_velocity_schedule_m_s`, exactly
one finite world-space velocity vector per original authored keyframe interval. Scenario admission
requires existing aerodynamic drag and validates every vector against its actual coefficients
before model work. Initial draping retains its ordinary wind; each motion interval holds its
prescribed vector through source-pose and mechanical subdivisions. A changed vector refreshes
cached generalized-alpha acceleration while preserving positions, velocities and material/contact
history. Unchanged vectors keep that acceleration history. The whole-solver motion transaction
restores forcing as well as cloth state after failure; after success, the final wind remains active.
Optional initial, accepted-sample and endpoint receipts identify the applied velocities, while the
complete request continues to bind the motion path identity. Omission preserves constant wind.
No turbulence, shielding, thermal convection or measured drag calibration is inferred. See
`docs/motion-wind.md` for the original JSON and guided authoring workflow.

**Starting motion from a recorded garment.** `run::restart_from_cache` reads the final
gravity frame in metres from a native PC2 fold-up and its mesh map. It checks the phase
counts, rebuilt panel ranges, sampled edges, corners, seam indices and exact agreement of
welded copies before the same contact and material-history checks as `run::resume`.
This starts a new motion at rest. The PC2 has single-precision positions and cannot restore
velocities or barrier history. The mesh map alone cannot authenticate the cut or wearer.

The `seated` example checks the two wardrobe chart heights, original body, cut triangulation,
recorded endpoint, mass and material assignment. It drives only a prescribed leg proxy
under gravity, with fixed arms and no chair or floor. It checks each accepted cloth sample
against the displayed body. Its local `progress.jsonl` stores welded positions, velocities,
and the quiet count after each completed request for this history-free implicit Euler
configuration. Each line also records that request's `accepted_samples`, including physical
times, peak speeds and solve residuals. Restart ignores those diagnostics and accepts
older lines without them. The default bend runs linearly for 48 steps over one second. Appending
`--slow-bend` uses a two-second cubic ramp with zero endpoint slopes over 96 steps.
Either schedule normally allows 48 additional settling steps. If this second ends without
three consecutive quiet samples, a new directory and the last checkpoint allow a diagnostic
continuation. Request an explicit absolute `LAST_STEP` up to 48 steps beyond that checkpoint.
For example, after slow step 144 request step 192 with the same `--slow-bend` setting.
The body stays still and the quiet count carries over. Even if the cloth later quiets,
`motion_gating` retains the missed one-second deadline. A partial hold cannot skip that
deadline and a completed quiet run cannot be resumed.

For matched continuations from one saved state, `--substeps N` caps the duration
of each accepted step at 1/(48 N) seconds, including during a stationary hold.
The original body chords and checkpoint times stay fixed. Further subdivision
can still occur within the motion trial budget. Independently, `--newton-tol-m-s V`
sets a positive correction tolerance no larger than the original standing value.
Checkpoints and `motion.json` record the effective `resolution`. Both settings
carry over on restart unless explicitly supplied. Older checkpoints start with
N = 1 and the original tolerance. Changing either setting or the face-turn limit
restarts the quiet count. Compare position and speed at matching physical times.
Three quiet samples can span different durations and do not certify force balance.

For local mesh sensitivity, use `--refine-vertex V` on the seated example. Choose
one zero-based interior vertex in the **original unwelded garment**, using the
standing mesh map and OBJ. The default bisects each edge from V to a neighbour.
`--refine-levels 2` puts the outer ring at 0.7405361848863923 of the way
from V and the inner ring halfway to that ring. For equilateral sectors
this balances the smaller triangle heights measured perpendicular to the
diagonals in both rings. With an even number of neighbours, the diagonals
alternate around the rim so that the two next to a fold meet on its spoke.
An odd cycle or a single ring keeps the shorter flat diagonal in each
sector. Folded edges still have to clear the full contact offset. The rim and
seam samples stay fixed. Boundary, welded and crease vertices refuse.

Both fractions and the faces are part of the checkpoint identity. If a
two-ring trial used a different layout, restart from the coarse checkpoint.
Single-ring and unrefined checkpoints keep their original identities.

`run::restart_refined_from_cache` first admits the original standing state.
The fine model uses the same flat panels and material assignment. The new rest
points (mm), standing positions (m) and any coarse checkpoint positions and
velocities (m/s) interpolate along the original edges. The solver rebuilds the
element masses, hinges and contact geometry. It binds crease offsets at the
original pre-sewing placement before restoring and checking the standing frame.
Rebinding at the settled frame could change clearances outside the patch.
A transfer starts a new quiet count. It preserves the initial piecewise
linear surface, but changes lumped
inertia and can change local bending forces. It does not reproduce a garment
sewn on the finer mesh from the beginning.

To isolate that transfer effect, first run the seated example with
`--sew-refined --refine-vertex V --refine-levels 2`. Supply the original
standing directory, chart, model and a new directory. Leave off the bend
options and checkpoint. The example writes a separate `fold.pc2`,
`mesh_map.json` and `sim_report.json` for the fine standing trial.
Check its drift, contact, numerical settling and advisories independently.

`run::refined_placement_from_cache` reconstructs the original wrap, relaxation
and start repairs. It inserts the rings into that admitted placement.
`RefinedPlacement::sew` runs the ordinary zero-gravity and gravity solves
on those triangles, with the rebuilt masses and hinges. The example uses
the recorded time step, nominal phase lengths, subdivision policy and
settling budget. Any extra settling steps in the source are subtracted
from the recorded gravity count before scheduling the new solve.
The pre-sewing relaxation itself is still coarse. The example uses the
chart outfit's empty fit-point list and projected Newton solver.

For motion, supply the **original** four arguments with another fresh
output directory and repeat the refinement flags. Add `--sewn-start DIR`
pointing at the fine standing trial. Keep that argument on every resume.
The fine recording must match the source, patch, schedule and start at
PC2 precision, and pass both settling checks and the drape gates.
`RefinedPlacement::restart_sewn` checks the final seam copies and contact,
then starts at rest just like the coarse PC2 path. A later checkpoint
must belong to that fine recording. A transferred checkpoint cannot
substitute for the missing interval between sewing and bending.

Repeat the same vertex and level when resuming a refined checkpoint. In
`motion.json`, `local_refinement.mesh` gives the new indices. For comparison
with the original, skip the new block at `patch.insert_at`, of length
`patch.levels` times the number of `patch.neighbours`. Compare at matching
times. The trial always retains a motion gate, even if every solve converges.
The `local_refinement.mechanics` entries compare the coarse and fine standing
states at rest, then the actual start and end of this motion segment. Only
`centre_mass_kg` is local to V. Hinge and panel bending energies and kinetic
energy are separate whole-garment sums in joules. Changing triangulation can
redistribute the mass and alter the discrete bending energy of the same fold.

The example carries forward
the standing report's air drag and Rayleigh damping, disabled when absent.
It also reuses recorded hinge bending, compression law and factor, construction
bands, mesh options, stick-slip friction and Newton tolerance. Nondefault values
appear in `motion_mechanics` and contribute to checkpoint identity. Earlier runs
using the defaults keep their keys. The example refuses reports that specify
another integrator or adaptive barriers because its checkpoint omits acceleration
and barrier history.
`--rayleigh-membrane-s S` and `--rayleigh-bending-s S` independently override the
respective time in seconds for uncalibrated experiments. `motion.json` records the
source, overrides and effective settings. Continue into a fresh directory using the
same schedule, mechanics and effective damping as the checkpoint. Appending `--split-next` samples the next
bend interval in eighths, changing the time discretization and saving progress within the
interval. The checkpoint counts whole intervals plus elapsed eighths. A restart inside an
interval completes its remaining eighths automatically. For finer sampling of fast folds,
`--max-cloth-turn-deg D` sets `MotionOptions::max_cloth_turn_deg` for this segment
(strictly between 0° and 90°, absent by default). This checks each cloth face's normal
against its substep start along the entire linear chord. If the quadratic normal's
control vectors cannot establish the bound, the solver retries a shorter physical step
on the same prescribed body path, subject to the existing work and sample budgets.
This can introduce extra solves even for a smooth turn. It changes time resolution,
leaving material parameters unchanged. Each checkpoint and segment records the option.
Material studies accept the same optional `max_cloth_turn_deg` in `ftx-drape-motion/1`.
It participates in the path identity and appears in the motion result only when supplied.
Each segment's `motion.pc2` begins at its own initial pose. The schedule and following
frame times are in `motion.json`.
Run `ftx render NEW_DIR` for the endpoint seam and strain views. Both OBJs use
the same final positions and faces. Strain uses the flat cut as its reference.
In `motion.json`, standing and final edge strain include signed `min` and `max`
beside the percentiles. Each identifies one unwelded vertex pair, its instance,
the named boundary if present, and the flat and current lengths in millimetres.
These are local mesh readings. The separate change count compares against
standing and counts shared edges once per incident triangle.
Partial poses and insufficient rest are reported
separately from the source garment's flags. No anatomical, static equilibrium or fit claim.

**Articulated garment continuation.** A material-study motion keyframe may add
`leg_pose: {posture: "seated" | "squat", fraction: 0..1}` or independent
`leg_joint_pose: {left_hip_deg, left_knee_deg, left_ankle_deg, right_hip_deg, right_knee_deg, right_ankle_deg[, left_hip_abduction_deg, right_hip_abduction_deg]}`
(finite degrees in −180..=180; flexion about the source rest body's +X axis and optional hip abduction
about world −Y / +Y, default 0 and omitted from JSON when zero; mutually exclusive with `leg_pose` on
the same endpoint). Either drives the existing body model's leg-joint rotations independently of the stated
arm angle, on the same selected occupied shape. Each endpoint is absolute; omitting both restores standing.
Existing arm-only requests retain their serialized form. Reports and comparison admission bind the exact
requested posture/fraction or independent six-joint leg pose. Intermediate accepted steps follow the existing
checked linear vertex chords; short authored pose increments approximate articulation, without an anatomical
trajectory or chair/floor contact claim. Full body-surface, continuous collision and rollback checks remain
mandatory.
Motion trials retain body topology and refit their geometry query indices using the bottom-up
FrankenSim `fs-query` algorithm pinned in `bvh.rs`; geometry and all indices publish together.
Brute-force/rebuilt-body equivalence and actual sewn-cloth continuation tests cover this reuse;
no runtime speedup or physical fit is inferred.

Optional motion `carry_radius_m` in `(0, 0.1]` metres uses the existing nearest-body carried
Newton start in ordinary material studies, including source-pose subdivisions and accepted-step
liquid/thermal coupling. The nearest body's barycentric displacement supplies only a starting
guess, with the existing distance fade and fixed-DOF handling; it neither prescribes cloth motion
nor changes mass, forces or physical velocity. The same body/cloth continuous contact, endpoint,
material-domain and convergence gates remain mandatory. `ImplicitEuler` uses the guess with
supported Maxwell relaxation, membrane plasticity and bending plasticity, advancing each memory
once after convergence. Inertia, damping and friction remain anchored at the accepted state;
the accepted-to-guess path cannot cross a finite-angle or Rayleigh-bending branch.
`GeneralizedAlpha` also uses the guess, with both endpoint and elastic-midpoint branch guards;
its cold acceleration uses the accepted body pose, and initialized acceleration stays unchanged.
The accepted-body force boundary applies to plain moving-body steps too, including after wind
or coupled-liquid resets. Generalized-alpha still refuses material-history fields.
Captured material dissipation comes
only from accepted solves, and a late mechanical or coupled refusal restores the complete initial
solver and histories. The exact opt-in radius is retained at the motion result's top level and
in its source identity. Omission preserves the existing policy and output; explicit null, zero,
negative, nonfinite or excessive values refuse before model work. This numerical policy does not
establish physical garment fit or a general speedup.

Optional `arm_pose: {left_abduction_deg, right_abduction_deg}` supplies a complete pair of finite
absolute angles in `0..180` degrees, overriding the endpoint's required common arm angle.
Omission/null means that endpoint's symmetric angle, never an inherited earlier pair. The shared
body pose law applies each named side on its existing source axis; source-pose sampling interpolates
those rotations independently. Initial static placement stays symmetric. Optional serialization
preserves legacy request bytes and geometry; receipts retain explicit pairs, and comparison
admission rejects changed, swapped, missing or inherited endpoint pairs. Source-direction and
one-side-isolation checks exercise the law without asserting anatomical reach or garment fit.

Optional `root_translation_m: [x, y, z]` supplies the endpoint's absolute world-space displacement
in metres from the selected body's fixed origin, after source posing. It transforms the complete
source surface before collider extraction; initial collision/display geometry and body evidence
remain the time-zero authority. Omitted/null offsets mean zero independently at each endpoint;
explicit zero is retained and returns to the origin. The existing moving-body solver alone advances
cloth, friction and constitutive history. Retained samples drive endpoint heat and coverage, and
comparison admission checks the exact requested translation. Finite-vector admission, fixed-origin
source replay, actual sewn-contact continuation/rollback, coverage recomputation and native/portable
whole-report equality are covered by the existing motion/scenario test seams (`ftx-mv1`). No measured
trajectory, floor support, anatomical movement or garment-fit truth is inferred from these inputs.

Optional `root_rotation_rad: [rx, ry, rz]` supplies an absolute axis-times-angle rotation vector
in radians, with norm at most π. The deterministic Rodrigues matrix rotates the fully posed source
surface about its root-relative origin before the existing world translation and collider extraction.
Omitted/null and explicit zero preserve the original geometry arithmetic; an omitted later rotation
returns to the unrotated source pose, never carrying a prior turn forward. A scaled vector norm
retains representable nonzero subnormal angles and rejects nonfinite or excessive inputs. Endpoint
receipts and comparison admission bind the exact requested vector alongside translation and
local-joint posture. Intermediate motion remains the same checked linear vertex chords, not a
rotational arc. World gravity, fixed cloth constraints and authored environments are unchanged.
Analytic principal-axis/source-geometry controls and occupied-shape continuation exercise the shared
pose/contact path without establishing anatomical motion or measured garment response.

**Declared simulation coverage.** `garment::simulation_scope` validates all instance and seam
references and requires explicit placement on each instance whose `sim` is not false. Missing
placement refuses before production meshing, including disconnected panels. Explicit exclusions
remain legal: the report retains source-ordered simulated and excluded identities, affected seams,
and a `declared_subset` advisory. The native command and portable fold check before body fitting;
studies check before charging mesh work. The low-level `build_garment` keeps reference selection.
This establishes coverage of the authored document, not completeness of an actual garment.

Requested girth metrics require every named contributor, a finite level and sampled ring edges
from each. An unavailable contributor produces an `UNMEASURABLE` landmark with reasons and a
gating flag; no partial circumference reading is published. This gate is independent of tightness
qualification and also applies to deliberately excluded contributors. Complete-ring arithmetic
and fields are unchanged. Explicit physical limb sides select the same landmark frame as placement
and flat validation. Direct synthetic regressions live in `garment.rs`, `metrics.rs`, `run.rs`
and the native CLI tests; none establishes physical fit.

**Numerical acceptance** (`ftx-6en`). Every Newton solve, including friction lag rounds, must converge;
iteration exhaustion or a failed line search returns `not_converged` with the residual (N), last
correction (m), iteration count and repair suggestions. A refused step or static solve preserves
positions, velocities, contact lag and linear-solver caches. `PhaseReport.samples` retains the accepted
steps' Newton diagnostics and instantaneous maximum vertex speeds. A gradient descent fallback after
failed Newton factorization cannot satisfy the Newton distance criterion by having a small force;
an exactly zero free gradient still permits stationarity with a singular Hessian. Direct unsupported
and supported light-sheet regressions live in `cloth::line_search_tests`. A singular projected system
may recover a compatible Newton direction through at most 32 unpreconditioned CG iterations, with
the recomputed residual checked at the direct solver's relative rank tolerance. No rigid mode is pinned.
Static solves apply that strict residual check to cached preconditioners too, so a dynamic factor
cannot hide an unsupported rigid load behind the looser inexact dynamic Newton policy.
If those unshifted solves fail, a static-only search may factor the projected Hessian with a
diagonal shift of `sqrt(EPSILON) * max(abs(diagonal))`. This lets a free garment reach its support
without coupling rigid travel to the stiffest elastic mode's gradient-descent step. The shift
changes only the search direction, never the potential, physical stiffness, constraints or time;
the existing CCD and Armijo checks still govern every trial. A shifted direction cannot satisfy
the Newton-distance convergence criterion. Free-sheet contact-support and unsupported-load
controls include both cold solves and a prior dynamic factorization; the actual sewn cone-band
comparison retains its original tolerance, cap and exact dynamic-state/continuation checks.
Native drape reports expose these diagnostics under `numerical`; gravity draping additionally requires
three consecutive accepted steps at at most 1 mm/s, otherwise a numerical-settling gating flag propagates
to CLI, round and browser consumers.
Body-offset continuation tries up to eight successively smaller increments, bounded by 0.25 mm per
accepted step, using the relative clearance rule previously used only for the final increment.
Every increment retains more than a tenth of each pre-increment body gap, as CCD does; the query
covers that guard even beyond the activation band. A fixed band margin can exceed a loaded contact's
equilibrium gap and prevent further offset growth. Partial safe increments remain available when
the exact requested offset is not yet clear; they never complete or waive the full-offset gate.
Solver acceptance still requires convergence and positive gaps. An unfinished requested body offset
also gates an ordinary quiet run; paired checks retain that failure without duplicating its flag.
Accepted phase reports retain the achieved offset, separately from the requested contact offset.
The fixed phase schedule remains unchanged unless `max_settle_steps` explicitly requests up to
256 additional gravity steps. The tail continues the same sewn solver, source material, inertia,
contact state and fixed time step; it stops when the existing three-endpoint quiet window and the
requested body offset are both complete and the report's own drift rule calls the garment settled
(`metrics::drift_settled`, `ftx-ttyd`), or at its cap. That rule compares means up to 30 frames apart, so
it still sees movement that has just ended: stopping at the third quiet step reported two surveyed
adults' boleros "not settled" with most of the tail unused.
The tail runs with an eighth of the friction smoothing speed, on the body and between layers, and with a Newton
tolerance of at most an eighth of that, and the three quiet steps have to be its own: a garment quiet on schedule
still takes three (`ftx-ghzk`). `numerical.settling` names both numbers; `mu` is unchanged. There are three reasons.
Newton accepts a step unmoved when it expects to move less than its tolerance, and at the schedule's, equal to the
smoothing speed, cloth can stay put under up to about twice the pull that friction allows, at a speed of exactly
0. In the tail a ring on a cylinder already slides at 1.1 times its limit
(`ring_on_a_cylinder_slides_above_two_pi_mu_t_at_the_settling_tails_own_tolerance`).
A body offset waits for the cloth to ease off the skin, and cloth held that way can wait, unmoved, for the offset
(`ftx-jn89`). And cloth that friction holds creeps at up to the smoothing speed, which is also the speed that counts
as rest, while a corner hanging from it swings several times faster, so some boleros crept for hundreds of steps.
So a tail of n steps is not the same motion as a schedule n steps longer. The returned scene has the schedule's own
friction and tolerance again. Without a tail, or with one capped below three steps, quiet steps show only that the
cloth is slow. Material relaxation and permanent membrane/bending histories refuse
automatic stopping before sewing, using the same admission as `Solver::settle`; a speed threshold
cannot choose their constitutive duration or loading path. The accepted tail remains part of the
gravity phase in diagnostics, contact samples, animation, thermal source geometry and casing windows.
`numerical.settling` retains the requested cap, accepted extra steps, extra/total gravity durations,
`quiet_window` (all three conditions met) or `step_limit` stop reason and cap exhaustion. Exhaustion retains each unmet gate:
speed-only numerical settledness and body-offset completion remain separate report decisions.
Scenario work reserves the full tail before starting, within the existing 256-step total limit;
two-start comparisons apply the same cap independently and retain both actual schedules. Zero omits
the new option and report block, preserving existing schedules and wire output. Sewing-only
qualification without a tail reports numerical settledness as unavailable. The reference's top-level
`settled` and other oracle metrics retain their
legacy window-mean definition; they do not override the numerical gate. Neither criterion certifies
static stress equilibrium, material-history relaxation or real-person fit. Historical timings and
verdicts below predate this stricter acceptance boundary and require fresh production-model checks.

At unresolved floating-point energy differences, a failed Armijo trial may use approximate Wolfe
slopes only for a full, domain- and CCD-admitted step. Both the predicted decrement and absolute
energy discrepancy must be at most `16 * EPSILON * max(abs(old_energy), abs(new_energy), inertia_coord_scale, membrane_coord_scale)`
(where dynamic steps include `sum_i c_m m_i max(||x_i - xt_i||, ||trial_i - xt_i||) max(||x_i||, ||trial_i||, ||xt_i||)`
to bound world-coordinate quantization of `0.5 c_m m ||x - xt||^2`, and active membrane elements
include per-branch `sum_e sum_a |dW_e/dx_a| |x_a|` summed before opposing branch and neighbor forces
cancel at shared vertices), an explicit numerical error estimate. Finite free-gradient infinity norm
must strictly decrease. This admits
another Newton iterate, never early convergence or a looser correction tolerance; timed strips
retain their separate force gate. `SolveReport.roundoff_steps` counts these steps through lag rounds,
and actual energy values remain visible. Scalar rejection tests, nominal-density 4%/8% cyclic strip
regressions and existing contact/history rollback tests cover the correction. See
`docs/material-parallel-memory.md` for the primary reference and limitations.

**Optional static comparison** (`run::StaticEquilibriumOptions`). An explicitly requested
`static_equilibrium` solves a clone of the final dynamic garment using the existing conservative
static solver: normal contact and elastic/gravity energy, no friction or simulated duration.
The report retains an independent available/refused outcome, bounded distance tolerance/iteration
policy, exact initial/solved welded geometry and source identities. History laws and incomplete
physical contact offsets refuse without changing the completed dynamic state, metrics, frames,
flags or subsequent motion. Scenario reservations include the additional bounded work. This is
not a friction-supported hold, uniqueness or physical-fit claim. Usage and output semantics:
`docs/fold-inspection.md`; regressions: `materials`, `material_scenario`, `relaxation`.

**Accepted contact observations** (`ftx-onn.17`). Every accepted phase endpoint retains separate
body/self primitive-pair counts, the minimum active thickness-offset gap with its pair and effective
offset (m), and frozen friction-lag counts. Disabled domains and absent active gaps remain unavailable.
The initial endpoint and final sampled running minima are retained; these are activation-range samples,
not an exact minimum over continuous motion. A failed step publishes no sample. The final indexed
welded-vertex map contains barrier reactions in N from the existing exact energy gradient, including
edge mollifiers and excluding Coulomb friction. Geometry/topology, active policy and material-report
identities accompany it. No physical contact area is inferred, so pressure in Pa remains unavailable.
Each elastic casing also reports signed and peak sampled mean-height displacement relative to the
static body during the declared gravity phase, with duration and sample count. This window includes
settling; it is not contact-point slip or a stationary hold experiment. The ideal-ring grip estimate
remains separate. These outputs establish no measured pressure, comfort or real-person fit.
An explicit `elastic_hold_steps` (CLI `--elastic-hold-steps`, also forwarded by `round --sim`)
selects the last N accepted gravity intervals without adding steps or changing physics. N may not
exceed the declared base `drape_steps`; zero requests no hold window and is omitted from serialized
scenario options. With a settling tail, the window uses the last N actually accepted gravity steps.
The report retains duration, step indices, sampled displacement, maximum vertex speed and whether
every accepted endpoint is at most 1 mm/s. A moving window remains visible with false quietness;
it cannot become a stationary hold, stress-equilibrium or fit claim by selecting it.

**Attached trim/accessory mass** (`attached_mass`). Optional source-qualified total groups bind named
physical pattern corners through the actual seam weld map. Explicit shares add once to sheet masses,
entering both gravitational load and implicit inertia in sewn drape, static solves and prescribed
motion. The receipt separates simulated cloth, attached and total inertial mass and retains exact
source/target mappings and arithmetic residuals. Sheet thermal storage remains source/reference-area
based; no accessory geometry, thermal properties, contact or attachment strength is inferred. Stale
inertia/reference/topology refuses before accepted state or receipt publication. Absent/empty input
preserves the existing path and wire output. Contract: `docs/attached-mass.md`; tests:
`tests/attached_mass.rs` (independent static/dynamic balances, welded/mirrored mapping, substitution,
thermal separation, deterministic replay and motion rollback).

**Fixed retained-liquid inertia** (`ftx-vc2.2`). The canonical material mechanical mass consumer
qualifies and sums dry substrate plus closed co-moving liquid per reference area. Existing source
piece triangle assembly distributes each contribution once through the real weld map; static
gravity, implicit inertia, casing loads and prescribed body motion retain that constant mass.
Timed clamped strips use the same consumer and report the separate source densities. Accessory
mass remains additive once. Dry thermal/vapor and changing-water histories cannot silently reuse
the wet state. No variable mass, liquid slip or unmeasured wet constitutive change is inferred.
The same mass authority admits source-qualified coupled knit membrane, asymmetric bending and
hysteresis in both sewn panels and source-loop `KnitDoc` drapes. Every active law and contact
observation must qualify the exact retained loading and conditioning. KnitDoc reports preserve
dry/liquid/total source densities and the weakest active evidence; unselected liquid observations
leave dry behavior unchanged. Tests: `attached_mass`, `coupled_knit_materials`, `knit_doc_drape` and
native/portable `accepted_body_workflow::knit_draping`; source contract: `docs/attached-mass.md`.

**Evaporating liquid inertia** (`liquid_mass`, bounded `ftx-vc2.3` slice). An independent
`ftx-evaporating-liquid-mechanics/1` qualification binds the complete material/interface report
and every retained instance's exact material and temperature/loading domain. Reference triangle
liquid distributes once through the real weld map on top of dry sheet and attached accessory mass.
`Solver::evaporate_liquid` removes only nonincreasing co-moving liquid: velocity is preserved,
while exported momentum, bulk kinetic energy and signed gravitational energy retain separate
transfer residuals. Those mechanical terms are not latent or sensible thermal energy. Source,
mass, topology, constraints and frozen-law mutations refuse before changing state; pinned DOFs,
already-fixed retained liquid and incoming/draining liquid are outside this closure. Numerical
cache invalidation preserves symbolic structure and accepted contact/material histories. Tests
cover analytic mass/momentum/energy transfer, free-fall invariance, variable-mass spring time-step
convergence and actual sewn accessory ownership. These establish numerical behavior, not a
measured wet law or garment fit.

Optional `motion.transient_surface.mechanical_coupling` integrates this ledger with initial-only
surface water `/1`. Each fully accepted mechanical interval evolves heat/water on its accepted
geometry, removes co-moving vapor, then uses the new mass for the next interval. The qualification
must cover the full thermal loading and pressure-table temperature domains. Initial liquid is
co-moving at the end of the dry drape, not a silently inferred wet equilibrium. The first-order
split requires mechanical time-step refinement independently of thermal subdivision. Heat failure
refuses coupled motion and restores the pre-admission solver; it cannot publish a dry fallback.
Native/portable named-case studies and comparison admission preserve exact source, initial/final
inventory and every accepted transfer, with bulk mechanical energy separate from thermal enthalpy.
See `docs/textile-surface-water.md`, `tests/material_scenario/liquid_mass.rs`, the private
late-failure rollback test and the CLI accepted-body surface-water workflow.

Changing-liquid binding also accepts source-qualified coupled knit on ordinary sewn panels,
including heterogeneous knit/woven garments. The canonical source replay checks the complete
nonlinear membrane and fitted strain domain, scalar seam and asymmetric panel bending, and
each active yarn-slip hysteresis bank before changing any mass. The existing implicit-Euler
accepted-state history continues through the same mass/momentum transfers; no origin-tangent
substitution or history reset is allowed. Frozen-mechanics identity includes the knit history
kind, and the existing complete motion transaction restores it on failure. Fixed retained liquid
cannot be combined with this changing inventory. This adds neither a water-dependent material
law nor a motion-study entry point for standalone KnitDoc drapes. Software coverage is in
`coupled_knit_materials`; source-qualified wet behavior and empirical fit remain separate
requirements.

The separate `ftx-coupled-liquid-mechanics/1` / `co_moving_mass_exchange_frozen_mechanics/1`
qualification extends the SAME frozen binding and accepted-step seam to water `/1`, `/2` and `/3`.
Exact thermal supplied/condensed/evaporated triangle increments update reference-owned lumped
inertia and gravity for the next solve. Both incoming and outgoing mean velocity equal local
accepted cloth velocity; no impulse from an unspecified jet, rain or vapor speed is inferred.
Per-triangle balance, complete source/interface invariance, domain containment, unconstrained DOFs,
attachment integrity and representable positive transfers are required before atomic acceptance.
`exchange` receipts add initial and incoming momentum, bulk kinetic and signed gravitational
energy to the existing outgoing ledger. Dry cloth and accessory receipts remain unchanged, with
`exchanging_liquid_mass_kg` separately accounting for water. Full-path failures restore cloth,
thermal/water state, material histories and numerical caches together. Tests cover growing-mass
analytic convergence, simultaneous nonuniform flow, next-substep feedback, condensation/re-evaporation,
late failure with attached trim, and actual native/portable named-case objective admission.
Relative outgoing flow velocity, noninvariant wet laws and measured wet-garment qualification
remain outside this bounded coupling.

`ftx-coupled-liquid-mechanics/2` additionally qualifies one finite incoming world velocity per
retained instance. The same accepted thermal flows mix inelastically with previous welded mass
before outgoing evaporation leaves at the mixed velocity. Actual solver velocity and inertia
therefore change even for equal-net throughflow. Incoming momentum/kinetic energy, outgoing bulk
energy and nonnegative `mixing_dissipation_j` remain separately conserved; no mixing work is
deposited into the thermal sensible/latent ledger. Initial liquid stays co-moving after dry drape,
and dry/accessory ownership, exact source laws, domain checks and whole-motion rollback remain
mandatory. Older models reject the velocity field and preserve their existing behavior.
Independent control-volume accretion/refinement, welded multiple-stream conservation, Galilean
invariance and sewn/accessory replay tests cover this bounded numerical capability. Prescribed
velocity applies to all incoming phases for an instance.

`ftx-coupled-liquid-mechanics/4` instead requires separate constant finite `supply` and
`condensation` world velocities in each binding's `incoming_stream_velocities_world_m_s`.
The shared version-2 velocity field is forbidden, and older versions reject the new field.
Accepted thermal increments retain their phase identities until lumped at welded vertices; both
streams mix once with all previous dry/accessory/liquid inertia before evaporation leaves.
Phase mass must reconcile to aggregate incoming mass before mutation. Opposing momentum does
not cancel incoming kinetic energy or nonnegative mixing loss. Result schema `/4` retains the
qualification and existing separate mechanical ledger. Independent known answers, Galilean and
whole-motion rollback tests and native/portable named-case replay cover this numerical closure.
Pinned-coordinate impulses, heat deposition and empirical wet-garment claims remain open.

Published schema `ftx-coupled-liquid-mechanics/3`, model `scheduled_incoming_velocity_mass_exchange_frozen_mechanics/1`,
qualifies an explicit common incoming world velocity for every
mechanical keyframe interval and retained instance. Each accepted substep uses its enclosing
interval's vector, including after thermal event subdivision. Exact schedule coverage, finite
vectors and exclusive constant/scheduled fields are required before admission. The same welded
mixing law and mass, momentum, energy, source and rollback checks remain authoritative. Changing
directions affects actual solver velocity and the next cloth step. Complete schedules survive
native/portable study receipts, comparison protocols and browser reports. No interpolation,
rain direction, separate liquid/vapor velocities or new wet-material qualification is inferred.
Phase-specific streams stay on schema `/4` and result `/4`. Scheduled intervals stay on schema `/3` and result `/3`. Their fields cannot be combined. Each result retains the full exact qualification.

All four incoming exchange models additionally admit explicitly qualified water `/4` drainage.
Accepted thermal increments preserve evaporation and liquid drainage separately while their sum
updates reference-owned inertia and exports co-moving momentum, kinetic and gravitational energy
after incoming mixing. Optional `drained_liquid_mass_kg` (full) and `drained_liquid_kg` (summary)
include initialization zero only when drainage is admitted. Evaporation fields retain vapor mass;
`exchange.outgoing_mass_kg` includes both outgoing phases. Missing/malformed phase ledgers refuse
atomically. Evaporation-only qualification still rejects drainage. Independent conservation and
whole-motion late-refusal replay cover the numerical closure, including scheduled and separate
liquid/vapor incoming velocities; these are not measured wet-textile qualifications.

Version `/5` schedules separately qualified supply and condensation world velocities for every
retained instance and keyframe interval. Version `/6` additionally schedules evaporation and
drainage velocities relative to the post-incoming-mixing cloth. Exact accepted thermal phase
masses drive one welded incoming mixture and the retained-mass recoil; earlier schemas reject
the newer fields. The `/6` receipt adds nonnegative cumulative `outgoing_separation_work_j`,
subtracted in the mechanical kinetic residual and never deposited as thermal heat. Outgoing
kinetic energy is accumulated from each phase's actual world velocity to avoid cancellation
when the stream is stationary in the declared frame. Complete source, schedule, transfer and
thermal ledgers remain subject to ordinary material-study admission and whole-motion rollback.
No inferred runoff direction, pressure thrust or wet constitutive law is introduced.

**Scenario transient heat** (`study::heat`, plan §25.10). Optional independent-sheet and geometric
body/layer consumers follow every accepted prescribed-motion sample through the existing Surface
and conservative Frame/remap APIs. Time-zero temperatures and spatially uniform interval films are
explicit. Heat storage follows reference mass; changing coverage preserves covered/exposed material
enthalpy, with remap residual separated from physical heat. Without the explicit liquid
mechanical coupling above, thermal failures preserve complete mechanics and other consumers.
Complete histories retain time/geometry/source identities and final
fields; coverage includes a restorable checkpoint. Per-history/session work is bounded. Prescribed
films, qualified exterior exchange and independently opted-in membrane-yield/Maxwell-dashpot/bending-yield heating retain
separate source ledgers. Both thermal domains qualify their own conversion observations and sum selected
source heat once; mechanical work arrays are captured once per channel across the domains. Exact sample
admission uses retained sewn triangles, while conservative session reservations include all selected channels.
Bending work is integrated once over each source triangle's reference area, not its six-node stencil
extent; accepted per-triangle arrays retain explicit zeros for inactive triangles. Initial drape work
is excluded from every motion heat source. `docs/bending-heat.md` and `tests/relaxation_heating.rs`
cover source qualification, shared capture, covered/exposed conservation and independent refusal.
There is no inferred ambient state, moisture, thermal feedback, human
thermoregulation or empirical warmth claim. Schemas, accounting and
limits are in `docs/material-scenario-studies.md`; production regressions in `material_scenario.rs`
compare every sample against direct solvers and independent reference-mass heat accounting.

Independent-sheet motion may additionally author `initial_instance_temperatures_c`: a nonempty
map of exact retained physical-instance IDs to finite temperatures at or above absolute zero.
The required scalar initial temperature remains the explicit fallback for unlisted instances.
Overrides follow retained triangle ownership, including pieces sharing the same material column;
each patch starts uniform through thickness and must fit its own material temperature domain.
The `initial_condition` receipt binds the model, canonical instances, triangle owners, resolved
instance temperatures and actual initial extrema. An unused fallback does not enlarge those extrema
or require admission against an unused material domain. Qualified water, liquid mechanics and
dissipation heating use the actual applied cells and retain their independent source requirements.
Omission preserves the uniform request and result shape.

Alternatively, `initial_instance_temperature_profiles_c` supplies every retained physical instance
with exactly `cells_per_layer` temperatures ordered inside to outside. It is exclusive with scalar
instance overrides; the required finite scalar is unused. Missing/extra owners or cells, nonphysical
temperatures and any material/water/heating domain escape refuse. `Surface::initial_profiles` keeps
the original reference mass and column identity without interpolation. Receipt
`ftx-motion-surface-initial-condition/2` retains the keyed profiles, exact owners/model, explicit cell
order and extrema across actual cells. Dry storage uses each cell's source enthalpy integral; initial
liquid sensible storage uses only its inside cell. Comparison independently reconstructs these
energies and ownership before admission. Existing native and portable scenario routes share the
same initializer, phase exchange, mass/momentum coupling and transactional failure behavior.
Known-answer two-cell relaxation, variable-Cp/liquid conservation and native/portable replay cover
this numerical capability. No profile remapping onto body coverage, measured preparation state,
thermal restart, new material law or empirical garment qualification is inferred.

**Garment mesh** (`build_garment`, spec 04 §2). Simulated instances (`sim` not false, a placement),
matched seam samples at `spacing` (12 mm), boundary samples, the hex interior, constrained Delaunay inside
the outline, sewing pairs, seam records, corner and edge-index maps, then `sim_scale`. Triangulation is
`spade` 2.15.1 (allowlisted; closure hashbrown, foldhash, allocator-api2, equivalent, num-traits, robust,
smallvec; builds for wasm32-unknown-unknown); faces are kept by constraint parity from the outer face,
not by centroid (centroids of slivers along straight edges round onto the line). Against the reference
(Blender's `delaunay_2d_cdt`; `tests/fixtures/oracle/drape/garment_mesh.json`, seven garments): owners,
ranges, sewing pairs, seam records, corners and index lists exact; vertices 99.0 % bit-exact, worst
3.8e-15 relative (cubic samples, ftx-core); all 42,003 triangles identical. A self-crossing outline is
refused (`degenerate_geometry`); exactly coincident points merge (the reference merges within 1e-6 mm).
The digest of a two-piece mesh is identical native and wasm.

**Start state** (`start.rs`, `nearest.rs`; spec 04 §3–4). Isometric wrap per instance from a
`WrapPlacement` (part frame, anchor height, radius, anchor column; mirrored instances and the leg
own-side rule), gather weights, sewing groups, pre-sew (group means pushed 8 mm outside the body,
harmonic spreading, push-out to 4.8 mm) and blockwise relaxation to p95 plain-edge strain ≤ 12 %, against
any body given as a `NearestTree` (an AABB tree; equidistant crease triangles resolve to the
best-aligned normal). Against `tests/fixtures/oracle/drape/start_state.json` (92 cm bolero and trousers,
the reference's dress form as triangles): the wrap with the reference's frames and gather weights to
1.1e-15 relative (91 % bit-exact); pre-sew, relaxation and the whole start state agree with the
reference's own functions run in float64 with an exact nearest-point query to 1e-14–1.9e-12 m, with the
same relaxation blocks. A scene also passes the arms its sleeves are wrapped about (`LimbWrap`): a one-piece
sleeve that pre-sew closed beside its arm is laid round it as rings first (§4.2, `ftx-jn89`); `presew` and
`start_state` themselves stay the reference's. Blender's float32 BVH (the reference as shipped) breaks crease ties its own way
(2 of 128 bolero groups, 5 of 295 trouser groups); there the start differs by up to 19 mm and the bolero
relaxes for two blocks instead of one.

An opt-in fluted start (§3.3.1) uses equal-length arcs around the torso or arm.
It changes the initial placement and roll only. Gather targets, rest lengths,
contact and admission rules remain unchanged.

**Physical limb placement** (native extension to spec 04 §3.4). Explicit `placement.side: R|L`
on a quantity-one, non-folded arm/leg panel selects that side's frame, landmarks and section radii.
Flat geometry and grain are unchanged; no generated-instance reflection is applied. A properly
handed frame preserves public normals through both wrap and partial roll. Completed leg wraps
retain the own-side rule, with x ≤ −1 mm on the right and x ≥ +1 mm on the left; partial rolls
remain unclamped. The new `WrapPlacement::own_side_left` is false on all legacy placements.
Material-study receipts retain it when true. Existing pair, fold and absent-side behavior is
unchanged. Direct scene tests cover asymmetric frame providers, selected anchors/radii, actual
imported sewn geometry, public normals, roll endpoints and both leg constraints.

The `BodyFrames` adapter uses each explicit limb's actual posed joints and skinned region. Left
arm shoulder/wrist offsets and radius, and left leg axis, ankle/calf/knee levels and section radii,
are independent of the right limb. Both frames retain `lat = up × front`. Generated mirror pairs
continue to use the reference's right-then-reflect convention. Synthetic posed-model controls
exercise unequal left/right angles, positions, lengths and radii through the ordinary mesher,
placement and roll, plus a symmetric case and unchanged generated-pair output. These establish
geometric side selection, not anatomical landmark, convergence or physical-fit qualification.

**Authored wrap-axis adjustments** (native extension to spec 04 §3.4).
`placement.frame_offset_mm: [front, lat, up]` and
`placement.frame_rotation: {"axis": [front, lat, up], "angle_deg": angle}` explicitly
translate and tilt the existing cylinder without changing the flat garment. Rotation uses
the normalized nonzero axis, a signed angle in `[-180, 180]`, and the centerline at the
selected `y0_landmark` as its pivot. Translation follows in the original part axes.
Both wrap and partial roll use the resolved frame; original radius queries, anchors,
mirroring, physical sides and leg midline constraints retain their existing rules.
Malformed/nonfinite requests, unsupported rotation fields and unrepresentable frames refuse.
Omitted or zero adjustments preserve the original arithmetic. Direct scene tests establish
rigid geometry, anchoring, mirroring and synthetic obstacle clearance; they do not establish
full-model sleeve convergence, anatomical accuracy or physical fit.

**Closures** (native extension, spec 04 §2.8; `garment.rs` `authored_closures`). The pattern's root
`closures` pair a point on one instance with a point on another, one pair per button or hook. Each
point becomes a mesh vertex at exactly the authored place: a pinned interior vertex, or a sample of
an unsewn edge. Each pair is appended to `GarmentMesh::pairs` after the seam pairs and welds as a
seam pair does, so a buttoned front drapes closed. Points on sewn edges or outside the outline
refuse. Two closure pairs whose points are mesh neighbours on both pieces would weld an edge into
more than two triangles; they refuse with the closure named. Hooks on both unsewn edges weld like a
seam and pass. `GarmentMesh::closure_pairs` counts them (the last entries of `pairs`). In pre-sew a
closure's group moves to its mean but drives no harmonic spreading, so a row of buttons pinches a lap
at the buttons instead of drawing its two layers into one surface. Without `closures` the mesh and the
start are bit-identical (the two-rectangle mesh digest is unchanged). The report's `closure_pairs`
counts them. A closure is a weld of one vertex per button: it does not model a button's shank, a
buttonhole's slip or a hook's play.

**Level placement** (native extension, spec 04 §3.7). `placement.plane: true` on the torso lays a
piece flat and level, public side up, `rise_mm` above its `y0_landmark`, its point (`x0`, `y0`) on the
axis, turned `theta_deg`: a hat's crown or a beret's disc, which no cylinder wrap can place
(`WrapPlacement::plane_y0`). It is never a lapped torso pair and its roll is the level piece. Arm or
leg `plane` and `rise_mm` without `plane` refuse. Hats still need their own drapes: this places a
start; it establishes no hat fit or stiffness.

**Scene** (`scene.rs`; plan §11.3–11.4). A pattern meshed, placed with a body's part frames (any
`PartFrames`; `ftx_body::BodyFrames` reads them off a posed Anny body), started (wrap, pre-sew, relax
against the drape body), welded, untangled and handed to the solver with contact over the body:

Explicit `meta.solved.elastic_casings` retain 1–64 independent casing instances, positive relaxed
lengths in metres and physical `load_instances`. Joint composition namespaces these declarations
from each source's original cut-minus-overlap length without changing source geometry or metadata.
Each casing keeps two existing tension-only rings and its own gathered compression. Its grip report
uses that instance's body friction and unique welded load-domain mass, including attached inertia;
capacities are not summed and load sharing is not inferred. Frozen composed patterns replay through
ordinary drape and study meshing. Unselected bands retain the caller's assumed EA; an optional frozen
band selection supplies its own source-qualified stiffness (see `docs/elastic-band-materials.md`).
Ambiguous legacy/explicit metadata, duplicate/inactive targets and malformed load scopes refuse.
EA zero validates explicit declarations but disables rings and cut-length restoration. The original
single-waistband convention and singular `elastic` report remain unchanged; explicit cases report
`elastics` separately. Tests: `outfit` (two actual sewn casings, analytic mass/rest lengths, independent
friction, attached weight, disabled behavior, frozen replay and drafted jacket/trouser composition).

- Rest coordinates per piece in metres with the grainline along +u; welding merges each sewing group into
  one vertex and keeps every triangle's own rest coordinates, so eased and gathered seams are strained,
  not rewritten. Fabric from `pattern.fabric` over the reference's defaults (spec 04 §5.3); membrane
  E1 = E2 = tensile, ν = 0, G = 0.2·tensile; compression as stiff as tension by default (the reference's
  `tension = compression = E_t·L`, spec 04 §5.3) and in gather zones softer, down to 3 % at a gathered
  seam (the reference's `GATHER_COMPRESSION`), linearly in each element's mean gather weight
  (`ClothModel::set_compression`, the reference's vertex-weighted structural stiffness). An earlier
  default softened compression to 5 % everywhere: against it, on the tape-fitted toddler, the bolero
  took 436 Newton iterations instead of 808 (none unconverged) with every fit reading within 3 mm and the
  same verdict, and the trousers 838 instead of 924 with their bands within 3 mm and the two crotch-seam
  "distorted" advisories gone (p90 strain 4.8–4.9 % instead of 9–10 %: crowding of near-free
  compression). Two native options change this and are named in the report when used
  (`compression_factor`, `gather_relief`): `DrapeOptions::compression` (`ftx drape --compression`) lowers
  the factor outside gather zones, and a gathered seam may declare its own band of pleats
  (`gather_relief_mm`, `gather_compression`; spec 04 §5.4), which holds its floor for the declared depth
  before the 50 mm ramp. The band applies to the cloth model only: the start state and its relaxation keep
  the reference's weights. A band on a seam whose ratio is within 0.15 of 1 is refused, because the solver
  would not gather that seam and the band would be ignored.
- Untangling: crossings the exact audit still finds after relaxation are removed by moving the crossing
  cloth edge's ends (or the pierced cloth triangle) 2 mm above the crossed body triangle (or ridge), in
  rounds of up to 50; a piece wholly inside the body is refused.
  The last zip frame, initial strain and girth-line travel use the welded, untangled start.
  Corner drop and elastic-band travel use the last sewing endpoint, or that same start when
  gravity acts from the first step. Hem rise uses the original wrapped pattern level.
- Contact start recovery: when self-contact is requested, if the final relaxed start fails cloth
  contact admission or the full displayed-body crossing audit, the
  resolved pipeline first replays earlier complete 200-iteration blocks, retaining existing recoveries.
  If none passes, it replays intermediate 25-iteration push-out checkpoints and selects the latest
  one passing the ordinary scene builder, actual contact policy and the same f32 displayed-body
  audit used for the trajectory. Fingers omitted from the proxy cannot qualify a replacement
  that crosses the displayed surface. Rebuilding retains body
  clearance, rest/material domains, welds and source-owned contact; constitutive histories bind only
  after selection. Earlier-block recovery records rejected and accepted iteration counts in
  `start_repair` with basis `earlier_contact_clear_relaxation`, and
  `initial_strain_pct`, `relax_iters` and the advisory describe the accepted start, with the actual
  p95 strain for a partial final block, even above the reference's
  12% strain heuristic. The chart-trouser regression uses production tape uncertainties, runs actual
  2 mm self-contact and retains a 50 mm offset refusal control. This is start admission, not settling,
  independent anatomy, measured fabric or physical-fit qualification.
  If no replacement passes, the original selected state remains available to the existing refusal
  observer; the full-display check is not suppressed. Successful primary body-only starts preserve
  their original initialization; a primary body-untangling refusal now reaches the earlier-start
  recovery described above before solver creation. `tests/outfit.rs` exercises a final-state displayed protrusion with an
  earlier clear checkpoint, unchanged rest geometry/mass, and initial/later refusal snapshots.
- After all relaxation checkpoints fail, a leg crossing the centre plane can recover its own-side
  placement. Only welds owned exclusively by the same leg move, by at most one mesh spacing.
  The rebuilt start passes the same body, material and cloth-contact checks. The report records
  how many welded vertices moved and their maximum displacement in millimetres.
- Layered outfit start (`outfit::Input::layered`: garments listed from the innermost out, each composed
  piece carrying `outfit_layer`): after the leg and lapped-front repairs fail, each outer garment's torso
  panels are lifted radially outside the inner garments' cloth across their overlap and inner torso cloth
  ahead of them is tucked behind (the lapped-front separation in the outer panel's torso frame, innermost
  layer first); each outer sleeve is likewise lifted outside the inner sleeves on its own arm, in that arm's
  frame (`ftx-q1pf`), and no torso panel is lifted over an inner sleeve, which hangs beside it; each outer
  trouser leg is likewise lifted outside a torso garment tucked into it, about the torso, leaving the leg's cloth
  that has a thigh outside it where it is, and that garment's torso panels are drawn in with their seams;
  then each lapped front is lifted outside its mirror without tucking it. This is tried on the legs as they
  lie and on each leg-separation candidate, on the relaxed start and then on every earlier
  relaxation checkpoint, the latest admitted winning; every candidate passes the same body, material,
  cloth-contact and displayed-body checks. The report records `start_layer_repair` (welded-vertex moves
  summed over the passes, the largest displacement in mm), any leg separation and checkpoint under their own
  receipts, and the advisory "outfit garments separated into their declared layers in the starting
  placement". When those are all refused, each outer garment is relaxed again over the garments inside it
  (`relaxed_over_inner_layers`, `ftx-nqwd`): lifted outside them, then relaxed for one push-out interval while
  their cloth stays where it is, twelve times, from the innermost outer garment out. It is tried on the relaxed
  start and each leg-separation candidate, then on every earlier checkpoint, under the same checks and receipts.
  When every attempt is refused, the start's refusal says so among its repairs. Without `layered` nothing
  changes: overlapping garment starts refuse rather than invent an order.
- A layered outfit's start must also be in its declared order (`reversed_outfit_layer`, `ftx-w8q2`):
  relaxing can pull a close jacket through the fuller trousers it is worn over without leaving a crossing,
  and contact would then hold it there. Each torso vertex of an outer garment level with an inner garment's
  cloth (inner sleeves left out), in the outer panel's torso frame, counts as under it when some of that cloth
  lies farther out; each outer sleeve is judged the same way against the inner sleeves on its own arm, and each
  outer trouser leg, about the torso, against the inner torso cloth. More than a quarter under, on the torso
  or on either arm, is the wrong order. Such a start takes the same repairs as a crossing one and is refused
  (`intersecting_start`, naming the two garments and the counts) when none puts it right. A recorded start is
  resumed as it is.
- A start refused because an arm piece and a torso piece cross, with the arms under 45° from vertical, says first
  to raise them (`raise_arms`, `ftx-r8cd`). At 35° a broad wearer's arm lies against the chest; at 45° both broad
  babies refused for this settled, and so did two broad adults (`ftx-jn89`). It is advice only: the arm angle
  is never changed on its own. A sleeved garment that comes to rest with less than the cloth's full offset from
  the skin (the gating flag `body thickness ramp did not reach its target`) gets the same advice as an advisory
  flag (`pinched_under_arm`): both babies it was seen on came clear at 45°.
- A start refused because pieces of opposite legs cross says to stand the legs apart (`spread_legs`,
  `ftx-jn89`). Between thighs that touch there is no room for two layers of cloth: no start repair helped one broad
  man's trousers with straight legs, and at `--hip-abduction-deg 6` the same repairs gave a start that settled. At
  10 the start was admitted and the first sewing step did not converge. Trousers that come to rest short of the
  cloth's full offset get the same advice as an advisory flag (`pinched_between_legs`). One invented adult's thighs
  left 2.92 mm at the crotch seam, less than 1.5 mm on both sides, so the offset stopped at 1.45 mm however long the
  tail ran and however stiff the barrier was; at 6 it was complete in 5 steps. Advice only: 6 settled three of the
  six adults it was tried on. A fourth, the heaviest man, settled at 10 and was refused at 3, 6, 8 and 12, so the
  refusal names 10 as the second try. The refusal does not know the pose, so it also says to compare the fitted body
  with the tape if the legs already stand that far apart.
- Ankle cuffs (`ftx-y2sp`; the rules are in spec 04 §3.4). A cuff starts above the foot, so it cannot come down to a
  leg cut to hang over it: the leg's start is squeezed below the crotch instead (`HemLift`), or pre-sew would turn the
  cuff inside out. The cuff is wrapped about the middle of the leg (`PartFrames::section_middle`), not about the leg's
  axis, which passes the ankle 16–23 mm in front of its middle. At the default cut (`blouse_drop` 40) all 16 invented
  children settle with no gating flags (on `811ec4ff`; before, none of 8 did).
- Drafted trousers with ankle cuffs and any blousing, refused at the start, are told first to draft with
  `blouse_drop` -15 (`blouse_less`). That settled the 5 children it was tried on. This is advice, not a repair: the
  pattern is never changed.
- A start refused because cloth crosses says why undoing its local folds did not help (`start_fold_refused`).
- Offset ramp: when an edge of the start passes closer to the body than the cloth offset ξ, contact
  starts at half the smallest distance. `run_phase` tries up to eight increments bounded by 0.25 mm,
  retaining more than a tenth of each preceding gap, including for partial increments. Unsafe final
  increments wait for the barrier to move the cloth out; the exact requested offset remains a gate.
- Elastic casing: a drafted casing (the one-instance `waistband` piece) is simulated at its cut length
  (`sim_scale` 1, gathered: compression at 3 %) and drawn up by two rings of `ElasticSegment`s, along its
  fold (`top`) and along its seam line, each with half of EA = `ELASTIC_EA` (15 N,
  `DrapeOptions::elastic_ea`; 0 simulates the casing at its finished size as the reference does), each
  relaxed at `meta.solved.elastic_cut_mm` − the overlap: an elastic in a narrow channel gathers the whole
  channel (a ring on the fold alone left the seam line near its cut length, 639 of 704 mm on the 92 cm
  trousers). The report's `elastic` field gives the relaxed and worn length (the mean of the rings, and each
  ring), stretch, tension (the rings' sum), grip `2πμT` (KAT 4's law), the garment's weight and `holds`
  (grip ≥ weight); an elastic that does not hold is an advisory flag. `holds` is an estimate over both rings,
  gathers included, and does not predict sliding: with 15 N the bands of synthetic wearers of 1400 and
  1650 mm slid 29 and 40 mm at an estimated grip three to four times the weight, and with 45 N moved 0.1 and
  0.4 mm (18 mm mesh); the 15 N band of a 1780 mm wearer held. When a band slides on an assumed stiffness an
  advisory flag says so. On a body over 1.30 m the run also names an assumed elastic of 15 N or less in a
  progress line before it solves (`soft_elastic_hint`); that line changes no number. A historical KAT 7 run
  (`tests/kat_elastic.rs`) draped the 92 cm trousers (1.08 N) on the tape-fitted toddler with the elastic
  at 0.85, 0.95, 1.0 and 1.2 × the 530 mm waist, at μ 0.3 and 0.5. It ended 22.9 %, 12.9 % and
  9.1 % stretched with a grip of 6.7, 3.8 and 2.7 N at μ 0.3 (11.1, 6.4 and 4.6 N at 0.5)
  and the waistband 12–15 mm below where it was drafted; at 1.2
  it grips 0.13 N (0.21 N; flagged) and the waistband rests 14 mm down on the hips and crotch, within a
  millimetre of the snug 1.0 elastic (the test allows 1 mm: there the hips, not the grip, stop it). Without
  the elastic the waistband sits 6.5 mm down: a casing gathered from its cut length hangs lower than one cut
  to the finished size. With three sewing friction refreshes, the chart trousers pass every grip,
  slip and height check. The loosest waistband sits 0.5 mm above the preceding rung at μ 0.3
  and 1.0 mm above it at μ 0.5, exactly the allowed difference.
- `run_phase` runs implicit steps under a gravity (the reference's sew then drape).
The drape body (`ftx_body::trimmed_skin`) leaves out the hands and feet; with Anny's bent elbows a
straight sleeve crossed the forearm, so the drape pose straightens the arms (`Pose::drape`). The drafted
92 cm bolero builds a clean start on the 92 cm Anny toddler (no crossings, 600 relaxation iterations,
p95 strain 0.115). Speed is the open problem. The first sewing steps take up to 100 projected Newton
iterations per solve (full steps creeping through soft wrinkle modes after the CCD-bounded first
twenty); profiled on 4 sewing steps, the numeric factorization took 36 % of the time, the Jacobi
eigendecompositions of the PSD projection 31 %, contact queries 8 % and assembly 9 %. Two changes
since, measured interleaved against the previous build on 6 sewing steps of the bolero (same 347
iterations): skipping the projection of element Hessians that are PSD by construction (66–75 s → 56 s)
and deferring the factorization's panel updates (→ 45–50 s); assembly now fills the fixed pattern in
place (bit-identical, no triplet sort). With compression at the reference's stiffness (above) the whole
bolero drape takes about 70 s and the trousers about 7.5 minutes; on the body fitted to 15 tape
measurements (ftx-body), 50 s and 5.4 minutes; without the friction lag round while sewing
(`DrapeOptions::lag_rounds` = [0, 1], the former default) 29 s and 2.4 minutes: the bolero 312 Newton
iterations instead of 448, the trousers 318 instead of 680, the same verdicts (no flag, settled),
readings within a few millimetres (bands within 3.7 mm, hem rise within 6 mm, hem balance −2.2 → 6.0 mm,
seam strain p90 within 1 %) — the run-to-run spread the reference itself shows. With that setting,
contacts made during a sewing step get friction from the next step on. On the body fitted to 21 measurements (neck, head,
shoulders, crotch length and outseam added) the verdicts are unchanged (no flag, settled) and the work
grows: the bolero 374 Newton iterations, the trousers 563 (one sewing step unconverged, the drape
converged). Newton to 1e-3 m/s with the inexact Newton below (the defaults since 2026-10-13) brings them
to 11 and 83 CPU-seconds on an M4 Pro (bolero 175 iterations, 41 factorizations; trousers 334, 108;
measured as CPU time on a heavily loaded machine), the same verdicts and readings within 0.3 mm; the
vectorized factorization (below) then 8.3 and 59 s, bit for bit the same drape; the translation-free
projection and the backward solve by partial sums 6.7 and 36 s, the same iterations and every reading
equal at the report's precision. In the browser build (wasm32-wasip1 under node, one thread) the
solver's multiply-adds are what cost: wasm has no fused multiply-add, so every `f64::mul_add` was a call to
the software `fma`, 68 % of a bolero's time (plus 7 % in its `scalbn`). With the kernels written as a
multiply then an add, `ftx drape` takes 14.7 CPU-seconds for the bolero (was 62) and 53 for the trousers
(was 454; §11.7's browser budget is five minutes), the same Newton iterations; native 9.8 and 37 s, unchanged.

**Threads.** The optional `parallel` feature (rayon; off by default, so no pool unless asked) evaluates
independent work in parallel through `par.rs`: element locals and their PSD projections, per-element
energies, per-pair barrier terms, the reused candidate list's box test, the thickness ramp's gaps, the
Hessian's membrane and hinge entries (gathered slot by slot in scatter order), and the sparse LDLT (whole
assembly subtrees as tasks, a large front's later pivot columns and panel columns, and the triangular solves
of subtrees with at least 2^16 entries of L, whose forward products to ancestors are applied in supernode
order). Every result lands in an index-ordered vector or a disjoint slice and every reduction (energy sums, the first
penetrating pair, the first smallest gap, a refusal) is the serial pass's, in its order, so the output is
bit for bit the serial build's at any thread count. The serial parts bound the gain: in the posing room's
browser sew (ftx-wasm `threads`, 8-core EPYC) 17.3 s became 12.1 s on 6 threads; the solve work
outside subtrees of at least 2^16 entries of L (the supernodes near the root and the small subtrees)
stays serial. Those recorded timings predate the ordinary CCD extension below.

Ordinary line-search CCD now also uses bounded contiguous ranges when `parallel` is enabled, at
least 2048 candidate pairs are present and more than one worker is available. A 256-pair serial
prefix tightens the cap, followed by at most four range tasks per worker. Each range keeps the
original running-minimum loop; the final minimum is exactly the serial bound because ordinary
ACCD probes do not depend on the cap. Invalid pairs retain the same zero bound. Small sets and
single-worker/default builds keep the serial path. Motion chord CCD remains serial because its
last probe does depend on the cap. New tests cover all five pair types, rounded cap boundaries,
1/2/4-worker equality and invalid motion; a separate ignored timing case uses a layered patch.
These new tests and timings remain unexecuted after compiler SIGKILL and executor loss. No
incremental speedup or compiled-WASM verification is claimed for this extension.

**Units and frames.** Metres, kilograms, seconds; z up. Rest coordinates are the flat piece in its material
frame (+u along the grain).

**Energy.** `E(x) = ½h⁻²(x − x̃)ᵀM(x − x̃) + Ψ_membrane + Ψ_bend + Ψ_elastic + B + D`, `x̃ = xₙ + h vₙ + h² g`
(B, D: contact barrier and friction, below; the static solve drops inertia and friction).
- Membrane: StVK on Green strain with plane-stress resultants Q (N/m): warp E1, weft E2, Poisson ν12,
  bias G12. Each normal strain is softened under compression by
  `φ(e) = r·e + (1 − r)·δ·tanh(e/δ)` (r = √s, δ = 1e-3): C² at zero strain (a plain kink made Newton cycle
  100 iterations a step on a sagging sheet; the blend converges in 1–2) and stiffness → s·Q in compression.
- Bergou's quadratic bending hinges use weight `3a/(A₀+A₁)²` and a constant PSD Hessian. Each triangle
  contributes its own rest area and endpoint cotangents, including at a weld with unequal cut lengths.
  Across an eased seam the two cross-edge derivatives use the common length
  `2(A₀+A₁)/(altitude₀+altitude₁)`. Pure seam-direction stretch of a flat sheet produces zero bending energy.
  Equal-length welds retain the original rigid map between panel coordinates. The cyclic coverage
  compression and convection tests exercise the resulting garment positions in a moving thermal study.
  Each triangle's area is distributed among its interior hinges.
- Elastic (`ElasticSegment`): a tension-only spring per segment, `(EA/r)·g(l − r)` with g zero below
  −δ, cubic across [−δ, 0] and `e²/2 + δe/2 + δ²/6` above (δ = `ELASTIC_ONSET` = 0.1 mm): C², no force
  when slack, so a casing's elastic only ever pulls it in; PSD Hessian.

**Solver.** Exact Hessian first; when the LDLᵀ inertia shows a negative eigenvalue, element blocks are
projected to PSD (negative eigenvalues zeroed), re-probing the exact Hessian with exponential backoff
(after 4, 8, 16 consecutive full-step projected iterations) so buckled or wrinkled equilibria
recover quadratic convergence once inside a locally convex basin without wasting a second assembly on
every indefinite garment iteration; steepest descent if even
that is singular. A block that is PSD by construction is not projected (`Local::psd`): every hinge (a
Gram matrix), and a membrane whose geometric stress matrix [[σ₁φ₁', σ₁₂], [σ₁₂, σ₂φ₂']] is PSD with no
negative softening term σᵢφᵢ''. Projecting those had only rebuilt them from Jacobi eigenvectors after a
rounding-level negative eigenvalue: the change moved the bolero's positions by at most 9e-13 m, left its
report identical and re-pinned the contact digest (native and wasm agree). Tried on the bolero and not kept: flipping negative eigenvalues instead of zeroing them
(more iterations), and a membrane Hessian with its stress clamped to the non-negative part instead of
eigen-projection (cheaper iterations, 2.7× as many in the drape, slower overall). Element blocks
(membranes, hinges, elastic segments) depend on their vertices only through differences, so every
rigid translation is in their null space: they are projected on its complement (`eigen::
project_psd_translation_free`: a Helmert basis ⊗ I₃, a 6 × 6 Jacobi for a triangle instead of 9 × 9),
the same projection in exact arithmetic (a unit test compares the two) at about a third of the cost;
contact blocks, whose body side is fixed, keep the full projection. For body-only contact the symbolic analysis is computed once,
ordered by AMD on the vertex graph and expanded to the free DOFs (the pattern never changes: every
element block is always assembled). Per-DOF constraints (rollers, pins). Convergence: `‖p‖∞/h < tol`
(step) or `‖p‖∞ < tol` (static); a garment's default `tol` is 1e-3 m/s (`DrapeOptions`; 42 µm per step):
at 1e-4 Newton chased the cloth's tiny buckling modes on projected Hessians for twice the factorizations
(the 92 cm bolero 374 → 180 iterations, the trousers 563 → 334) with hems and bands within 0.3 mm and seam
strains within 0.05 % (the casing's 1 %). `SolveReport` and the drape's `PhaseReport` count the
factorizations, the iterations the CCD bound cut and the line-search halvings: on the trousers almost every
iteration is a full projected-Newton step (CCD cut 18 of 563, 32 halvings), and the factorization is 78 %
of the time (a samply profile), the eigen projection 11 %, contact queries 3 %.

**Inexact Newton** (`Solver::pcg_iters`, `DrapeOptions::pcg_iters`, default 20; 0 in `Solver::new`, so the
solver KATs factorize every iteration). The last positive-definite factorization is kept and preconditions
conjugate gradients (`sparse/precond.rs`) on later iterations and steps, to a relative residual of 1e-4
within the cap; only a failure factorizes anew. A search direction of non-positive curvature in the exact
Hessian means it is indefinite, so the solve goes straight to the projected Hessian without the
factorization that would have shown it; a converged direction is a descent direction (CG from zero on
positive curvature) even where the Hessian is indefinite elsewhere. A factorization costs about 250 CG
iterations: on the 92 cm trousers 349 factorizations become 108 plus 5,639 CG iterations, CPU 164 → 83 s
(cap 10: 116 s; 40: 87 s; 80: 91 s), and the bolero's 186 become 41, 18.7 → 11.4 s, every hem, band and
seam reading within 0.2 mm. Sewing still factorizes on about half its iterations: consecutive sewing
Hessians differ too much for a stale factor.

**Contact** (`contact.rs`, `distance.rs`, `ad.rs`; plan §11.2, §11.5). The body is a static triangle mesh
(closed for a real body; open surfaces are accepted for tests). Pairs: cloth vertex–body triangle, body
vertex–cloth triangle, cloth edge–body edge; each touches only cloth vertices that share an element, so the
Hessian's pattern never changes.
- Barrier `b(g) = −κ(g − ĝ)² ln(g/ĝ)` on the gap `g = distance − ξ` (ξ = half the cloth thickness), so
  clearance is measured to the cloth's real surface and no collider inset is needed. Edge–edge pairs are
  mollified near parallel (IPC's `(2 − c/ε)c/ε`, ε = 1e-3·|e_c|²·|e_b|² at rest).
- Derivatives: exact gradient everywhere; Gauss–Newton Hessian `b''∇g∇gᵀ` (PSD, exact for a point
  against a plane) for ordinary pairs; the full Hessian (second-order forward AD, `Jet<12>`) for
  mollified pairs, projected to PSD per block.
- Broad phase: a dense uniform grid in CSR form over the body's bounding cells (cell ≈ the body's mean
  edge length), queried per cloth primitive with sorted, deduplicated results, then an exact box-overlap
  test; no BVH. It replaced cells in `BTreeMap`s with the same candidates in the same order (both digests
  unchanged, the bolero's drape identical), about 15 % faster on the bolero in an interleaved A/B on a
  shared machine (25–30 s against 28–36 s).
- CCD: additive CCD (Li et al. 2021, Algorithm 1) caps each Newton step so no gap falls below a tenth of
  its value (C-IPC's s = 0.1).
- Friction: IPC's smoothed Coulomb `μλ f₀(|u|)`, ε = ε_v·h, with normal forces, tangent bases and
  contact weights frozen; a step solves once with the pairs of its start state, then re-solves after
  refreshing them at the new iterate (`friction_rounds`, default 1), so a contact made during the step has
  friction in the same step.
- Start audit: `with_contact` refuses a start with a non-positive gap, an edge of either mesh through a
  triangle of the other (exact orientation predicates, `ftx_core::exact`; coplanar cases fall to the
  gap check), or a cloth piece wholly inside a closed body (winding number above ½ at one vertex per
  piece).

**Self-contact** (`Solver::with_self_contact`, `DrapeOptions::self_contact`; FTX-12b / `ftx-d0h`).
Non-incident cloth vertex–triangle and edge–edge pairs use the same barrier and mollifier, with all
four vertices moving. A bounding-volume hierarchy over swept boxes (lifted from frankensim fs-query;
every overlapping pair, sorted, so the tree's shape never reaches the result) includes both surfaces'
trajectories; shared vertices (including welded seams) are excluded, edge pairs are unique, and CCD
uses relative motion on both sides. Self-contact has its own thickness (the sum of both layers'
half-thicknesses), coefficient of friction and smoothing. Body `min_gap` / `closest_pair` stay body-only;
`min_self_gap` uses the cloth–cloth offset, unaffected by the body's offset ramp.

**Start creases.** A garment's start has pairs one edge apart that already sit inside the thickness:
where a welded seam meets at a sharp angle (a back vertex 0.57 mm from the sleeve triangles at the
armhole) or where a gathered hem pulls a cuff into a crease (both trouser cuffs). Their barrier could not
be satisfied, and ignoring them outright let a seam crease fold through itself while sewing. So a
one-ring pair (joined by a cloth edge, not sharing a vertex) inside the thickness when self-contact is
enabled keeps its barrier at half its start distance: it cannot cross and needs no motion. Every other
pair keeps the full thickness, and the exact crossing audit covers every non-incident pair. On the
92 cm toddler at 2 mm (Blender's `self_distance_min` in the reference): the bolero has 14 start creases
(the smallest offset 0.007 mm), settles with no flag and every solver-state audit passed, closest final
cloth–cloth gap 1.8 mm, 21.8 CPU-seconds (9.8 without self-contact); the trousers 62 creases, settled,
no flag, audits passed, closest gap 0.09 mm, 56 s (37 without). `sim_report.json`'s `self_contact`
records `start_creases` and `start_crease_min_offset_mm`.

Self-contact assemblies use triplets; symbolic LDLᵀ analysis and the contact-aware vertex ordering
are rebuilt when the actual sparse pattern changes. Body-only runs keep the original fixed-pattern
assembly. Enabling self-contact audits the start for exact edge-through-triangle crossings and
non-positive thickness gaps (including coplanar overlaps). Every implicit/static solve audits before
and after; a failed solve/audit restores positions before returning a refusal. There is no automatic
cloth–cloth untangler. Self-contact-only simulations use `Body::empty()` through the solver API.

Physical CLI drapes and simulated rounds enable contact on the welded solver mesh at 2 mm by
default. `--self-contact-mm MM` sets the thickness, including zero, and `--self-mu MU` sets
friction. Library callers can select a body-only run. The report explicitly distinguishes
`self_contact.audit = not_simulated` from an enabled, audited run, and records thickness, friction and
nearby final clearance. The kinematic fold/zip animation is outside that audit. Synthetic tests cover
brute-force candidate equivalence, two moving layers, force balance and relative friction, dynamic
couplings, cloth-on-cloth support, invalid starts and a connected guided folded strip (which crosses
in the no-contact control). Repeated folded-strip runs are bit-identical on the same build. These are
mechanics regressions, not calibrated fabric, real-garment fit, cross-target digest or performance evidence.

**Fold-up animation and files** (`animation.rs`; spec 04 §9). The pattern board (instances left to
right, 40 mm apart, on y = −0.55 m); per instance a staggered rigid flight off the board (slerp from the
identity to the rotation onto its k = 0 roll, centroid on a raised path) then the isometric roll-up
(`start::roll_points`, §3.6) to its wrap; the 18-frame zip from wrap to the sewn start; then the solver's
frames. Rotations use Horn's quaternion method with the deterministic Jacobi solver where the reference
uses numpy's SVD Kabsch. Written as `fold.pc2` (float32 point cache), `mesh_map.json`, seam and strain
colours, and the `fabric-fold-viewer/1` payload embedded in `assets/fold_viewer_template.html` (the
skill's page with offline module packaging). The page's verdict line shows the run's own gating
and advisory flags from `metrics`.

**Stills.** `render` is a deterministic ray caster for looking at a drape: `stills` returns the six
views as PNGs (four in the seam colours, two in the strain colours) and `pick_still` names the cloth
triangle under a pixel. Every pixel is its own arithmetic, so the bytes do not depend on the thread count, and a
checksum test holds the standard still to its pixels. `Shading::Legible` (`still`, `stills_shaded`) is a
second drawing of the same geometry through the same cameras, for reading folds and edges by eye:
four rays a pixel averaged in linear light, 16 stratified ambient rays a ray, and on cloth in the seam
colours a grazing highlight (the Charlie sheen distribution at one fixed roughness) and a dark line
inside every hem and opening (an edge of the cloth mesh with no other edge at the same welded
positions, so a seam gets none and keeps its colour). No claim: the highlight and the line are drawing
constants fixed in `render.rs`. They come from no material record, are the same for every cloth, and
say nothing about a fabric's sheen, weight or hand; a still of either kind is a picture of solver
output and never evidence of fit. The strain views take the extra rays only.

**Offline panel inspection.** `viewer_panels` joins unwelded mesh ranges and ordered boundary
indices to the physical and source edge names, including reversed mirrors and unfolded halves.
The board can translate each panel and uses the simulated, scaled shape. Corner positions must
agree within 0.01 mm for PC2 rounding. Missing correspondence omits the optional panel data.
Rebuilding with `ftx viewer` needs an explicit pattern or a verified effective snapshot for
editing labels. An explicit path is a caller assertion about the original draft. Corner checks
cannot authenticate an archive or detect every change to a curve between unchanged endpoints.
The viewer raycasts against the displayed form and cloth, compares sampled segments of the
hit panel and interpolates the hit onto its quantized board triangle. The diagram is neither
a dimensioned pattern nor a diagnosis. Inspection leaves the solver, cache and flags untouched.

**Offline viewer dependency.** `viewer_html` embeds the existing Three.js 0.160.0 renderer and
OrbitControls as base64 data-URL imports, with the complete MIT notice in each HTML file. The
template requires exactly one payload, renderer, controls and license marker. It is shared by
native draping, `ftx viewer` and browser fold-up; numerical payloads and controls are unchanged.
No JavaScript loader API or external resource is used by this view. The unmodified primary-source
files live in `assets/three-r160/`, pinned to the upstream `mrdoob/three.js` **r160** tag:

| File | Primary source | SHA-256 |
|---|---|---|
| `three.module.min.js` (670,681 bytes) | [build](https://raw.githubusercontent.com/mrdoob/three.js/r160/build/three.module.min.js) | `3e690ac7d180b0aadf0891bea39eec643e29e2d3e75c99b18689518665f69ba6` |
| `OrbitControls.js` (29,868 bytes) | [controls](https://raw.githubusercontent.com/mrdoob/three.js/r160/examples/jsm/controls/OrbitControls.js) | `5a44a9e86a2a0fb11933eed69bc2cd33c76a496854c1aed6ed776efa87d7b064` |
| `LICENSE` (1,081 bytes) | [notice](https://raw.githubusercontent.com/mrdoob/three.js/r160/LICENSE) | `852e0e8699169bf9f6fdc6bda3e682d078dcbc738b5d33e74df594721bff271d` |

Used APIs include buffer geometry/attributes, meshes, lines, points, raycasting, triangle
coordinates, lights, camera, WebGL renderer and orbit
controls. The module closure is those two files: OrbitControls imports only `three`; the core module
has no imports. This removes demonstrated offline failure without adding a crate or changing the
renderer version. `tools/check_web.cjs --viewer HTML` executes offline file rendering, frame changes
and controls. Native/WASM build outcomes and actual artifact execution are recorded in the reality-check
follow-through; this dependency change is not numerical or empirical cloth evidence.

**Metrics and flags** (`metrics.rs`; spec 04 §6). From the baked frames, the wrapped start and the true
body: seam gaps after sewing and at the end, seam strain; ring strain, contact and clearance at each
fit-spec girth level (TIGHT, SNUG or EASY); contact, penetration and corner slip per piece; hem heights,
rises and balance; band shifts; drift-based settledness; global strain; with the reference's exact flag
texts, their order and the gating, advisory and tightness-gating split. Against
`tests/fixtures/oracle/drape/metrics.json` (the reference's `metrics()` on four synthetic sequences built
from the exact start states, rebuilt bit for bit in the test): 443 numbers bit-exact, all 51 flags
identical. On a body other than the reference's dress form the level heights come from `BodyFrames`
(`examples/drape_drafted.rs`), and the true body is the drape body the cloth collided with (no hands
or feet).

**Qualification and tightness gating** (`qualify.rs`; spec 04 §7). `qualification_basis` binds the exact
posed collision mesh, arm angle, torso frame and the bands' chest level (`body_sha256`), plus either `material_sha256`
for uniform garments or sorted `piece_material_sha256s` across all active simulated piece materials (`piece.fabric`).
`check_qualification` separates collider band separation (`collider_pass`) from wearer-blocking tightness
promotion (`pass`): when `|posed_chest_girth_mm − input_chest_mm| > 5.0` mm (or `input_chest_mm` is absent),
`collider_pass` stays `true` while `pass` becomes `false` so tightness flags stay `advisory` with an explicit
residual note. `gate_tightness_with_spec` also demotes any `tightness_gating` flag at a landmark whose fitted
or compared body girth residual exceeds `±5.0` mm or comes from an unmeasured `MODEL_FIT` prior.

**Meshes.** Use `hex_grid` (near-equilateral) for anything that bends: hinge bending on it is isotropic
(cylinder energy 0.98–1.02 of theory at 0°/30°/45°/90°). Right-triangle grids (`grid`) have a zig-zag mode
along clamped edges that made a cantilever ~25 % too soft; they are fine for in-plane tests.

**Known answers** (`tests/kat.rs`, plan §11.9): bending scale on a cylinder (0.99 at 2.5 mm spacing,
O(h)); KAT 2 membrane anisotropy (uniaxial moduli along warp, weft, 30° and 45° within 4e-5; compression
law exact to 1e-6 across the blend; rigid rotation stores nothing); KAT 3 Peirce cantilever (tip within
1.5 % of l of the exact heavy elastica at 1 mm spacing, ASTM droop 42.6° vs 41.5°, B recovered +1.4 %;
release only); KAT 9 for a small drape (identical SHA-256 native debug, native release and wasm32-wasip1
under Node). Element gradients and Hessians are checked against finite differences.
Contact (`tests/kat_contact.rs`; welded `hex_tube` bands on surfaces of revolution, ĝ = 0.2 mm,
ξ = 0.5 mm): KAT 1 barrier (zero with zero slope at ĝ, every pair type's gradient and Hessian incl. the
mollified one against central differences; unit test); KAT 6 ease sweep on an 80 mm tube (−10 and −20 mm
ease rest within ĝ + 0.15 mm of the offset surface, min gap > 0, hoop strain within 0.003 of
(2π(R + ξ) − C)/C; +30 mm keeps its clearance to 0.014 mm); KAT 4 ring on a cylinder (2πμT = 2.53 N
at μ = 0.4: at 0.9 of it the ring moves 0.012 mm, at 1.1 it slides 3.0 mm in 20 ms); KAT 5 ring on a
cone (tan α = μ/2 holds, +0.11 mm; tan α = 2μ slides 42 mm); KAT 9 for contact (a frictional band
digest, identical native debug, release and wasm32-wasip1). KATs 4–6 are release only (26 s; 140 s
unoptimised). Bodies and bands are built with `det::sin_cos`: the platform's `sin`/`cos` made the wasm
digest differ.

Fitted bodies (`tests/kat_fitted.rs`; synthetic bodies conditioned on the reference's 21 nominal chart
targets at the fitter's fixed per-functional scales, release, needs the Anny model). This is the
original KAT body recipe, before production fitting began honoring reported sigmas in `80efc68`.
The chart's broad uncertainty defines a different inferred body: at 92 cm honoring its sigmas gives
a 21.0 mm maximum hem rise, while the restored nominal KAT has 10.5 mm. The KAT fixes its
body-conditioning inputs; production fitting retains supplied uncertainty and its residual reports.
These synthetic controls establish no measured-body accuracy. The earlier KAT 8 armpit-wedge run
failed at 80 cm with only 1.413734 mm of the requested 1.5 mm body offset. The final-only continuation
rule above now completes that target: all 80/92/116 cm cases settle with no gating flags under the
original schedule. Three friction refreshes per sewing step and one under gravity give new contacts
tangential resistance on touchdown. The 116 cm left front hem rise drops from 17.4 to 8.0 mm.
All three sizes pass the ±15 mm bound. Independent anatomy and empirical garment qualification remain open.
In KAT 10 the 92 cm bolero sewn in 12 and 18 steps has equal final hem heights, landmark
clearances and seam strains at the report's precision. Fitted KAT 9 hashes the body parameters
and final garment positions after three sewing and three gravity steps; its re-certified pin
(`c12ba17b...`, 2026-12-25, after the neck tape of `ftx-or5d` changed the fitted body) matches
bit-identically across native debug and native release (`wasm32-wasip1` was not run in that pass).
See `FEATURE_PARITY.md` for the digests and prior pins.

**Lifted code** (frankensim `93fc9b26`, MIT + rider, provenance headers): `sparse/` (CSR assembly and the
multifrontal LDLᵀ with AMD and inertia; adds `analyze_with_permutation`; assembly orders triplets by a
row-bucket pass instead of a global stable sort, the same order; the numeric factorization applies the
panel block's Schur updates after the fully-summed columns, column by column and in pivot order, keeping
only its lower triangle: bit-identical, both KAT digests unchanged; the dense kernels then became slice
loops over disjoint columns, which the compiler vectorizes, and the fully-summed block's upper triangle
is mirrored from the lower one only when the pivot search goes past the current column: factorization
2.9× and solve 1.3× faster, bit-identical on positive definite and shifted indefinite systems with 2×2
and delayed pivots, every KAT digest unchanged; then the backward solve sums each column's panel rows
first by four partial sums, 2.1× faster with different rounding: the three KAT 9 digests re-pinned,
each identical native debug, release and wasm32-wasip1), `eigen.rs` (`jacobi_eigh`);
`sparse/precond.rs` (`pcg`, from fs-sparse at `6eb72a0c`: any preconditioner closure, starts from zero,
stops with the reason on non-positive curvature or the cap). The lifted kernels' `mul_add`s (LDLᵀ updates
and solves, `dot4`, SpMV, PCG, the Jacobi rotations) are now a multiply then an add, the same on every
target and 8.5× faster in wasm (above): the three KAT 9 digests re-pinned again, each identical native
debug, release and wasm32-wasip1; KATs 1–8 and 10 pass unchanged. `ftx_core::det` keeps its fused
multiply-adds, which its correctly rounded functions need.

**Error model.** `Refusal`: `degenerate_geometry` (bad triangles, non-manifold edges), `out_of_range`
(non-positive density or step), `non_finite` (state blew up), `not_converged` (symbolic analysis failed),
`intersecting_start` (the cloth starts on or through the body or another cloth layer). A stalled
Newton step refuses with `not_converged` and leaves the accepted geometry, velocity, contact and
material history unchanged. Accepted `SolveReport` diagnostics remain in the phase report;
the separate numerical settling gate is described above.

Self-contact's digest (the folded strip after twelve steps, `tests/self_contact.rs`) is identical native
debug, native release and wasm32-wasip1.

**No claims.** Self-contact matching Blender's self-collision response (only its distance is mirrored);
a moving body; an elastic's own mass or its friction in the casing; fabric parameters (they are inputs;
plan §11, research 07 §2.7). The §11.7 budgets are measured above, on one machine (native and node's
wasm), not on a browser's.

**Standalone thermal requests** (`thermal::request`). Source-qualified point evaluation and dry
layer heating/cooling use one request authority for both native commands and portable/browser APIs.
Successful transient results retain `replay_request_json`, serialized by Rust from the exact settings
and canonical frozen layer selections. Initial temperature, independent estimate policies, interfaces,
films, exterior observations and integration/trace controls survive empty-catalog replay, including
negative zero. Expanded frozen input over 64 MiB refuses before integration. This adds no solver,
coefficient, temperature extrapolation or physical validation claim. Tests: portable
`transient_thermal`, actual native `nist_thermal_workflow` and the generated-WASM workbench regression.

**Adaptive compressed thermal holds** (`thermal::compression`, `ftx-cp2.1`). Optional explicit
time-integration tolerances reuse `thermal::adaptive` in both monotone and qualified cyclic histories.
Actual accepted-half-step boundary heats enter the separate thermal ledger; final fluxes remain
instantaneous. One request-wide budget charges attempted/rejected solves across holds and reversals,
at most 262144 cell solves. Physical-state rollback does not refund an external adaptive budget.
Omission preserves original fixed-step serialization/arithmetic and source qualification. Local
temperature/heat error estimates are not global/spatial error bounds, empirical material evidence,
mechanical heating, a recovery law or garment/comfort qualification. Tests: `compressed_thermal`
and `compressed_thermal_path`; consumer contract: `docs/compressed-thermal-history.md`.

**Prescribed pressure reaches loft and heat** (`thermal::compression`, history schema `/3`). Each
hold explicitly selects pressure or clearance while sharing the existing conditioned materials,
reference-mass cells, conservative heat step and source-qualified branch joins. The forward pressure
path admits thickness plateaus without inventing an inverse; its preload clearance is checked and
the final loft is an output. All accepted temperatures/work/heat histories and one adaptive budget
continue through mixed controls and qualified reversals. A failure rolls back the full physical
state. Reports distinguish prescribed pressure, including zero, from inferred pressure and preserve
ordinary frozen layer selections. Original `/1` and `/2` behavior is retained. Analytical layer/work
and RC tests, plateau/direction/source refusals, rollback and actual native/portable consumer replay
cover the software composition; no inferred garment contact pressure, physical compression recovery,
mechanical heating or empirical clothing warmth follows. See `docs/compressed-thermal-history.md`.

**Prescribed compression on moving sheets** (`study::heat::compression`, bounded `ftx-cp2` / `ftx-tm5`
slice). Optional `motion.transient_surface.prescribed_compression` binds exact original material
records and physical instance IDs to complete pressure acquisitions and monotone interval schedules.
The existing pressure conditioner/stack authority supplies each actual thermal column; the checked
`Surface` transition preserves temperature cells, constant cell capacity and reference areal mass.
Current accepted triangle area drives boundary exchange and the separately reported instantaneous
normal branch work; reference area owns stored sensible heat. Per-instance pressure states remain
independent even for the same original material. A failed pressure or later thermal advance rolls
back the entire trial, and repeated samples within one interval do not count compression twice.
Original source receipts, initial/final conditioned models and interval hashes support frozen replay
and the ordinary motion heat objectives. All versions admit dry films or separately qualified
convection and opaque-gray radiation; actual pressure-conditioned transport reaches the same heat solver.
Radiation requires retained, pressure-qualified optical observations. Explicit face selection
remains available; automatic source-side selection additionally requires the original map's complete
`invariants.optical_faces` qualification. Independent/exposed sheets preflight the positive side,
while covered automatic exchange preflights both sides before changing geometry can expose them.
Every retained column is qualified even before exposure; branch changes repeat the same checks. Exterior consent,
temperature domains and zero-film/air consistency remain required. Comparisons reconcile signed
convection and radiation energy/power independently with outside-boundary heat. Wet and
dissipation-heating combinations still require compatible pressure-conditioned laws; no
contact-derived pressure, geometry feedback,
work-to-heat conversion or physical compression claim follows. Tests: `study::heat::compression`;
consumer contract: `docs/material-scenario-studies.md#prescribed-compression-during-moving-sheet-heat`.

Version `/2` adds explicit acquired loading/unloading/reloading joins before authored intervals.
The canonical material-stack authority verifies source links, actual pressure and each layer's
thickness, unchanged material/specimen/conditioning/consent and zero entry work; the surface still
owns invariant reference mass and cell heat capacity. Each interval retains its exact branch
transition and zero-work entry receipt. Null schedule entries continue the current branch; missing
or stale sources, malformed version/schedule fields and late heat failures refuse transactionally.
Version `/1` retains its original fields and result identity. This extends declared path support,
not time-dependent recovery, geometric squeeze feedback or empirical garment qualification.

Version `/3` replaces the legacy pressure array with one explicit pressure or rigid-face clearance
control per interval, with optional source-qualified branch changes. The same `stack::at_pressure`
or `stack::close` authority computes each state; controls never infer contact pressure or separation.
Updates retain the exact control, solved pressure/thickness and closure residual for independent
comparison replay. Cross-schema fields, simultaneous controls, nonunique inverse pressure,
unattainable gaps and unqualified reversal refuse. Temperature/storage, signed normal work and
whole-interval rollback retain the preceding contracts; source/pressure fields in versions `/1`
and `/2` preserve their original serialized form.

Version `/4` replaces whole-instance bindings with named regions, each retaining its physical
instance, a shared convex `whole_triangle_centroid` selector and the existing `/3` binding.
Flat coordinates come from the original mirrored/scaled mesh before grain rotation, wrapping or
welding. The retained-face mapping must agree with the mechanical topology and reference areas.
Each selected triangle belongs to one fixed region throughout motion; overlapping or empty
selections refuse. Separate regions on one physical instance own independent conditioned columns
and acquired histories. Every unselected triangle belongs to that owner's original-material
remainder, whose own thermal properties must qualify without borrowing a compression acquisition.
Physical layer/stack identities, reference mass, initial owner temperatures and heat-cell capacities
remain unchanged. Source `/2` retains flat triangles and column-to-region ownership; result `/4`
retains region states, selected triangles and remainders. Both heat modes reuse the existing solvers,
projection and rollback. Current selected area scales normal work; whole-triangle selection is an
explicit mesh approximation, with no geometric clipping, force-to-pressure inference or empirical
compression claim. See `docs/material-scenario-studies.md` and `ftx-cp2.regions`.

**Prescribed compression on moving layered coverage** (`study::heat::coverage`). Optional
`motion.transient_coverage.prescribed_compression` uses the same source-qualified pressure,
clearance and acquired-branch authority independently of sheet heat. The conditioned source reaches
current-geometry projection, including layer thickness and qualified stagnant-gas gaps. A narrowly
qualified remap preserves reference mass and specific heat independently and transfers covered and
exposed enthalpy in material coordinates; ordinary remapping still refuses changed source identities.
Bound instances retain independent histories even when their original material is shared. Work occurs
once per authored interval and remains separate from heat. A late failure rolls back the whole interval,
including branch state, projection, thermal state and counters. Final `model` and checkpoint source
agree; comparisons independently rebuild projection identities and retained material storage.
This coverage consumer accepts dry film boundaries, explicit adiabatic exposed cloth and separately
qualified convection/radiation covered/exposed schedules. Every declared exterior source and domain
is admitted even when its active area is zero; covered exchange requires explicit bare-body films.
Pressure-conditioned thickness enters the same exterior solver after conservative remapping. Optional
`outside_energy_paths` and `outside_power_paths` distinguish covered/exposed convection, covered/exposed
films and bare-body films through mixed intervals. Radiation histories additionally retain
`covered_radiative_j|w` and `exposed_radiative_j|w`, including after a final film interval.
Normal work remains separate from heat. Film/convection-only histories retain their original report
shape. Thermal bridges and dissipation heating still require compatible pressure qualifications and
remain refused within this coverage history.
Separate wet-sheet or mechanical histories retain their established domains. Tests cover gap changes,
cover/expose/re-cover transfer, independent film/RC answers, signed exterior paths, rollback and
native/portable pressure, cycle and clearance replay.

**Explicit thermal coverage** (`thermal::surface::coverage`, plan §25.6 / `ftx-tmb`).
`Coverage` composes the existing source-locked independent-sheet `Surface` into declared disjoint
body-area fractions and inside-to-outside layers. It checks both body and cloth allocation budgets,
consistent layer identities and acyclic layer order. Uncovered body fractions use explicitly supplied
films; unallocated cloth is reported and excluded. Temperature state follows allocated reference
cloth mass while resistance uses current cloth area; films/interfaces use covered body area. The
existing constant and temperature-dependent column solvers are reused without modifying material
observations. Native field calculations are in metres, watts and joules. Snapshot replay has no
catalog lookup; material/topology edits invalidate state, while pose changes do not. Tests:
`thermal_coverage` (analytic series/parallel networks, independent enthalpy and moving-area answers,
partition invariance, input refusals, source-locked replay). The added direct `serde` dependency is
the already pinned workspace 1.0.229 with std/derive, used only for layout/report serialization;
no additional package/version or transitive dependency is introduced.
For authored layouts alone, there is no claim of geometry-derived overlap or spatial disjointness.
Neither layout mode establishes air-gap transport, in-plane conduction, tissue storage, human comfort
or measured garment validation.
The `ftx-materials thermal-coverage` consumer verifies saved drape/frame identity before reading
indices, retains declared body geometry and mapping, and emits regional/bare heat and bounded
transient histories. See `docs/thermal-coverage.md` and the actual sewn-drape CLI regressions in
`crates/ftx-cli/tests/thermal_coverage_workflow.rs`.

**Geometry-derived vapor coverage** (`vapor::coverage`, `tests/vapor_coverage.rs`). Frozen retained
material selections and current body/cloth geometry feed the same projection/order/allocation kernel
without requiring dry resistance or heat capacity. Each disjoint covered region invokes canonical Ret
transport with actual allocated layer areas and explicitly supplied vapor interfaces and films.
Covered potential-flow subtotals exclude unknown uncovered body fractions; no sweat, latent-heat
coupling, comfort or measured garment claim is made. Complete source geometry and exact offline replay
are bounded; missing Ret refuses only this consumer. See `docs/vapor-coverage.md`.

**Finite body wet film** (`vapor::coverage::history`, `ftx-wf1`). Optional, sourced initial liquid
and constant supply bind to the exact initial selected-body mesh. Canonical regional Ret demand is
summed per stable body triangle before the declared interval quadrature; available liquid caps modeled
covered evaporation without duplicating water across regions or layers. Step and cumulative receipts
retain supply, evaporation, unmet demand, remaining mass, prescribed-body-reservoir latent energy and
signed mass/demand residuals. Invalid inputs or failed numerical/retention checks refuse the history
transactionally, preserving independent mechanics and endpoints. Exact replay includes the water
declaration. No textile-temperature feedback, textile moisture storage, inter-triangle water transport,
bare-body evaporation, uncertainty propagation, physiology or empirical garment claim follows.

**Textile-owned initial free liquid** (`study::heat::surface_water`, bounded `ftx-vc2` slice).
Optional `motion.transient_surface.surface_water` binds every cloth instance to its exact frozen
material and explicit kg/m² reference-area loading, including dry zeros. Independently admitted
source evidence qualifies the authored liquid capacity, latent heat, pressure/temperature table,
vapor films and retention of constant dry thermal/Ret observations over the complete temperature
and [0, maximum loading] domains. Missing evidence or Ret refuses this heat consumer; when explicit
mechanical coupling is selected it also refuses the dependent motion.
The inner thermal cell and its free liquid share temperature. Each substep samples pressure and
vapor sensible outflow at the old temperature using the canonical retained Ret flux authority.
The earliest exact mass-depletion time splits the step. Patch events within 64 machine epsilons
relative to the event time from the accepted mechanical interval's start share that dryout.
Their complete inventories enter the outgoing mass, latent/sensible heat and selected mechanical
ledgers. A genuinely later event remains wet. For pure evaporation from an initially resolvable
film on a constant-capacity column, a residual capacity too small to add to the dry cell can
be accounted for separately only if including its sensible energy leaves the preloaded cell
temperature exactly unchanged. Otherwise the step refuses.
The implicit heat/exterior solver advances with remaining-liquid capacity and signed latent energy. Its
dry remainder uses the same solver. Dry storage + liquid storage change + exported vapor sensible
energy + latent energy balances signed boundary input plus separately opted-in mechanical heat.
Reference material area owns water and current area conducts vapor. Cumulative and per-triangle
receipts retain initial/remaining/evaporated water, dryout counts and signed mass/energy residuals.
Any late domain, arithmetic or work-budget failure rolls back the whole accepted heat interval.
Replenishment must be explicitly zero. Raw temperature-domain departure and condensation refuse;
there is no sorption, wicking, wet-property inference, body-water transfer or empirical validation.
Added mechanical mass requires the separate liquid coupling above. Explicit mass transfer needs time/space
refinement; numerical conservation alone does not establish accuracy. Nominal comparison admission
independently checks this complete mass/energy ownership through canonical material and Ret replay;
thermal and water uncertainty bounds remain unsupported. Native/portable scenario JSON carries the
same policy. Analytic/refinement/rollback
tests live with the module; sewn-garment and portable study tests exercise the actual moving solver.
Complete request and ledger definitions: `docs/textile-surface-water.md`.

**Source-qualified textile liquid delivery** (`study::heat::surface_water`, `ftx-vc2`).
Request version 2 replaces the initial-only zero replenishment declaration with independently
sourced per-instance, per-keyframe-interval reference-area delivery rates and incoming liquid
temperatures. Complete instance bindings include explicit zero rates; missing qualification,
unadmitted estimates or temperatures outside the material/liquid domain refuse. Version 1 keeps
its original input/output semantics. Current area conducts evaporation while reference area owns
initial liquid and supplied mass. The net depletion rate defines exact dryout events; dry patches
can evaporate delivered liquid at the lesser of supply and potential demand, or rewet under excess
delivery. A qualified maximum-loading crossing refuses the whole interval without inferred drainage.
The existing implicit thermal solver uses remaining liquid capacity and signed source
`mechanical heat - latent + supplied mass * cp * (incoming temperature - old cell temperature)`.
Final/sample/patch receipts retain supplied mass and incoming sensible enthalpy. The full energy
ledger subtracts that incoming enthalpy; the mass ledger includes initial plus supplied inventory.
Supply shares complete accepted-interval rollback with liquid, heat, source work and trace.
Analytic tests cover hot/cold feed, interval changes, dryout/rewetting, source/domain refusal,
reference invariance, time refinement and late overflow rollback; a moving sewn-garment regression
checks actual reference-area delivery, Maxwell coexistence, unchanged mechanics and exact replay.
No body transfer, absorption, capillary transport, inferred wet-property law or empirical
fabric/comfort claim is supplied by this boundary condition. Mechanical liquid mass requires the
separately qualified incoming/outgoing coupling above.

**Source-qualified condensation and re-evaporation** (`study::heat::surface_water`, `ftx-vc2`).
Version 3 independently qualifies reverse use of the locked canonical Ret, wet/dry phase transfer,
incoming vapor temperature and the existing constant-latent/effective liquid-sensible enthalpy
convention. Signed current-area flux condenses onto reference-owned liquid when ambient vapor
pressure exceeds the film pressure. The same implicit solver adds latent release and incoming
sensible mixing, then can re-evaporate that inventory after a boundary reversal. Condensed mass,
incoming vapor sensible energy and released latent energy remain separate from liquid supply and
evaporative removal. Maximum-loading/domain failure rolls back the complete accepted interval;
there is no drainage, source default, sorption or whole-layer/wearer claim. Mechanical mass uses
only the separate qualified incoming/outgoing coupling above.
Comparison admission checks the complete source/material/patch inventory and reconstructs incoming
enthalpy from each interval's condensed mass and declared vapor temperature. Existing v1/v2
positive-only semantics remain unchanged. Analytic warming, dry/wet reversals, reference-area
accounting, time refinement, rollback and native/portable scenario replay qualify software only.

**Finite shared textile vapor reservoir** (`study::heat::surface_water::reservoir`, `ftx-vc2`).
Version 5 independently qualifies one well-mixed isothermal inventory with an explicit constant
vapor capacitance, pressure domain and initial mass. Supplied liquid and reverse transfer remain
independently qualified; drainage is optional. Prescribed outside pressure is absent, and all
incoming vapor temperatures equal the reservoir temperature. Every tentative pressure retries the
same accepted liquid and thermal owners, using one common earliest-dryout duration for all patches.
An ordered, bounded search preserves the first admissible dryout root when duration depends on
pressure. Accepted actual evaporation minus condensation balances reservoir storage before the
existing implicit heat solve runs. Pressure probes consume the existing whole-history cell-step
budget even when discarded or followed by rollback. Loose caller tolerances cannot create vapor.
Trace and final result `/5` retain the complete liquid ledger plus reservoir mass, pressure, signed
enthalpy receipts, isothermal heat removal, clock, probe count and residuals. Comparison admission
checks those owners and source domains independently. The thermostat exchange explicitly closes
the effective constant-latent/cp_liquid energy model; no gas heat capacity, fog, sorption or body
water source is inferred. The accepted-state probe and compensated sum mechanisms are adapted
filewise from FrankenSim commit `d1aea97c310fa4b6767e975af8c126f450e9f71f`, with provenance in the
module. Existing versions 1–4 keep their arithmetic and prescribed-pressure semantics.

Optional `ambient_exchange` independently qualifies constant ambient pressure/temperature and a
nonnegative linear mass conductance. The same pressure/dryout solve adds
`k * (p_ambient - p_trial) * accepted_seconds`; no failed probe changes either inventory. Incoming
vapor carries ambient-temperature effective enthalpy, outgoing vapor carries reservoir-temperature
enthalpy, and both enter the signed thermostat ledger. Trace/final receipts keep ambient mass,
enthalpy and accepted pressure integrals separate from the existing textile exchange fields.
Omission preserves the sealed model; zero conductance preserves its physical solution. Independent
pressure/enthalpy equations, event clocks, negative reference-relative enthalpy, source/domain
refusals and all-owner rollback exercise this boundary. No airflow, varying ambient schedule or
empirical microclimate qualification is inferred. See `docs/textile-surface-water.md`.

**Source-qualified prescribed drainage** (`study::heat::surface_water`, `ftx-vc2`).
Version 4 requires separately sourced liquid supply and drainage, and optionally admits the same
condensation qualification as version 3. Per-instance, per-keyframe drainage demand uses reference
area; evaporation still uses current area. Evaporation and drainage share incoming flow in their
potential-rate ratio at empty stock, and joint dryout splits the complete available inventory
without inventing or losing a positive phase. Remaining liquid capacity enters the actual implicit
thermal solve. Drained liquid exports sensible enthalpy at the old inner-cell temperature and
declared reference, with no latent term. Final/sample/patch result `/4` adds drained mass and liquid
sensible export, preserving vapor and condensation ledgers. Insufficient drainage still refuses
qualified maximum-loading overflow; it never invents runoff. Full rollback, independent phase and
energy balances, source admission, and the `textile_water_drained_mass_kg` decision metric cover
this prescribed numerical capability. Gravity runoff, capillarity, wet constitutive changes and
empirical whole-garment fit remain outside it. Water `/1`–`/3` reject drainage fields and retain
their published behavior.

**Conditional convection ranges** (`thermal::steady::exterior`, `ftx-ms2.18`). Positive
prescribed convection without radiation propagates complete constant material-resistance endpoints
through the existing series-network authority, using the fixed outside film `(model area / outer
cloth area) / h`. Both endpoint surface temperatures must remain in the coefficient's qualified
domain. Missing intervals, unsupported laws, endpoint escape or convection-only zero coefficients retain
the nominal exterior solution with an explicit unavailable-range reason. Current-area sheet powers
and layered covered-body powers use ordinary signed range accumulation. Coverage refers each layer
to its covered body area, applies convection only to allocated outer cloth area, and adds uncovered
body power through separately declared bare films as fixed contributions. A completely bare domain
does not consume textile-convection ranges. Consumed thickness-dependent stagnant gaps withhold
ranges in both retained conduction copies; unused gap declarations do not. Thermal-bridge totals
remain outside these ranges. Boundary values, coefficient, interfaces and geometry stay fixed:
these are material-source intervals, not weather uncertainty, confidence intervals or measured
garment performance. `tests/thermal_exterior.rs` checks fixed-film equivalence in both heat-flow
directions and at equal reservoirs, plus independent range refusal.

Opaque-gray radiation additionally admits complete source intervals for the actual outer-face
emissivity. The shared `ConductionLaw::reported_radiation_bounds` evaluates all four constant
resistance/emissivity corners, including signed, opposing and pure-radiative exchange. Root trials
stay inside the joint optical/convection domain; an unqualified corner withholds the range.
Its explicit `exterior` receipt identifies the optical interval, enclosing face temperatures and
resistance basis excluding the nonlinear boundary. Actual source orientation selects the covered
outer face; inner layers require no unused optical observation. Existing films and convection-only
numerics retain their previous path. Synthetic manufactured, area/face and source-refusal tests
establish numerical behavior, not measured textile performance.

**Qualified centerline thermal bridges** (`thermal::steady::coverage::bridges`).

The existing steady coverage request additionally accepts `thermal_bridges`, a qualified centerline
excess over the unchanged unbridged network. Exact source-surface models, local ordered material
hashes, interfaces/films and authored temperature/length/area-ratio domains admit each observation.
Current mesh-edge lengths are partitioned through the same projection footprints; shared boundaries
choose a deterministic owner only when their exact physical qualification and reservoir conditions
agree. Prescribed temperatures and films may differ per body triangle; each projected interval uses
its local boundary and uniquely matched qualification before signed contributions are summed.
Simple closed paths repeat the first vertex only at the end, with at least three distinct vertices;
their closing edge contributes once. Open paths have no implicit closure. Repeated or
coincident paths, uncovered intervals, stale sources and incompatible domains refuse without partial
power. Baseline, signed excess and total remain distinct globally and per body patch. Ordinary
scenario/motion-endpoint coverage uses the same authority; omitted policies preserve legacy output.
No transient bridge storage, generic heterogeneous seam
microgeometry or exterior-radiation closure is inferred. Synthetic core, native/portable and actual
material-frontier regressions are described in `docs/steady-thermal-coverage.md`.

**Geometry-derived thermal correspondence** (`thermal::surface::projection`, `ftx-tmb`).
`project` partitions body triangles by local-normal cloth projection using bounded convex clipping,
retains inverse-mapped cloth subpolygons and mid-surface distance ranges, and emits the existing
`coverage::Layout`. It enforces ordering over complete polygons and rejects grazing/crossing sheets,
unresolved folds, horizon cuts and spatially duplicated cloth allocations even below scalar budgets.
Physical layer identities and directed interface resistances remain explicit. The caller supplies an
outward non-self-intersecting boundary; edge consistency is checked, not global body validity. Fixed
ordering, the existing BVH and geometry/output budgets bound the calculation. Numerical partition
residuals, tiny unresolved footprints and bounded allocation-roundoff corrections are reported.
`ftx-materials thermal-map` accepts saved drape + triangular body OBJ + instance-to-layer settings;
`thermal-coverage` recomputes generated projection receipts before reporting geometric verification
under this closure. Tests: `thermal_projection` and the actual sewn-drape CLI workflow above. No
automatic interface physics, true surface air-gap construction, general concave/folded correspondence,
temperature remapping, wearer thermoregulation, measured material/fit or browser execution-parity claim.

**Resumable thermal motion** (`thermal::surface::coverage::motion`, `ftx-tmb`).
`Frame::checkpoint` and `Frame::from_checkpoint` retain/rebuild the complete material and
geometric frame and exact cell temperatures. Restoration reruns projection and enforces
cell shape, source identity and characterized domains; a digest is not authentication.
`ftx-materials thermal-motion` chains prescribed timed poses through instantaneous
material-polygon/depth-cell enthalpy remap and the existing heat solver, without resetting
heat at a new pose. Physical heat and remap numerical residuals remain distinct. The
complete source-cloth material domain is conserved while body coverage may change. Each
source triangle retains one first-order uncovered through-thickness temperature profile;
covered/exposed transfers preserve reference-mass enthalpy. Uncovered cloth is adiabatic
unless the caller supplies explicit canonical-face boundaries; no ambient condition is
inferred. Body/depth discretization may change, while material substitution and cloth
remeshing still refuse. A bounded
convexification removes only roundoff-scale inward polygon corners, reports the reference
area correction and leaves original projection snapshots unchanged. Genuine nonconvexity
and unmatched donors still refuse. Tests: `thermal_motion`, motion polygon unit cases,
and actual saved-drape/production-CLI restart/exposure cases in `thermal_coverage_workflow`.
See `docs/thermal-motion.md` for timing, checkpoint schemas, budgets and no-claim boundaries.

`Frame::advance_with_exchange_and_heat` accepts nonnegative joules in retained source-triangle
order and partitions them over covered/exposed reference area and depth. The same bounded enthalpy
kernel preserves distinct layer capacities and heats adiabatic exposed cloth without heating bare
body. Source allocation and inversion residuals remain in the physical balance; remap residuals
stay separate. Invalid sources or temperatures leave input checkpoints unchanged. Production
coverage reuses the independent-sheet material conversion authority and accepted-work capture,
excluding initial drape work, rejected trials, reversible storage and numerical spring loss.
Plastic-yield and Maxwell-dashpot conversion each need independent source-qualified fractions and
temperature domains. Their whole-triangle heat is summed once before covered/exposed depth allocation;
either source can be selected independently, including in coverage-only motion. Both histories may
consume the same motion without duplicating retained work; their energy totals remain separate model
domains. `tests/relaxation_heating.rs` checks sewn-garment work capture, independent reference-mass
enthalpy, mixed-source conservation and independent source/temperature/budget refusals. Tests in
`thermal_motion` integrate enthalpy independently through coverage transitions, and the native
accepted-body workflow compares conversion-only substitutions and coverage-only source capture.
That supported workflow also exercises fully covered overlap roundoff: only a positive retained
covered stencil within the existing allocation tolerance can avoid a nonexistent exposed donor.
Weights are not inflated; area and material-local enthalpy residuals remain reported. A reduced
real-geometry regression checks nonuniform variable-capacity heat and changed depth resolution;
finite missing wedges and empty microscopic stencils still refuse.

**Clamped-strip experiments and inverse identification** (`strip`, `strip::fit`).
The production membrane and static Newton solver model declared full-width ideal grips, prescribed
axial separation, free in-plane interior displacement and a planar constraint. Reactions are total
newtons; grip extension is never substituted for an element strain. Scalar, tabulated and explicitly
selected `coupled_knit_shell/1` forward laws retain source/estimate admission, material form and
characterized domains. Coupled knit coupons use the same nonlinear Green-strain polynomial and
jamming barrier as ordinary garment draping, in the authored wale/course basis; the origin tangent
does not replace the selected energy. Both static coupon APIs refuse a selected yarn-slip bank and
direct it to the timed history path rather than erase its state. No mass, bending,
friction, slip, rate or out-of-plane behavior is identified by this experiment.

`ftx-strip-calibration/1` fits the four scalar orthotropic coefficients through three deterministic
bounded local searches. Whole acquisitions belong to FIT or CHECK; CHECK never selects coefficients,
minima or strain bounds. Publication requires stationary starts, interior coefficients, independent
local sensitivity, no discovered equivalent separated minima, held-out residuals, doubled-mesh
agreement and actual production replay inside the final FIT-only domain. Every attempted forward
solve, including sensitivities, rejected candidates, refinement and domain replay, consumes one
aggregate budget. Failed gates preserve candidate diagnostics with null material/selection; malformed
inputs, exhausted work and failed forward solves refuse. Returned coefficients remain estimates with
an explicit selection admission policy and exact `selection_json` for source-stable browser reuse.

`tests/strip_experiment.rs` includes independent analytical Green-strain force/energy answers and a
virtual-work check under nonuniform contraction. `tests/strip_identification.rs` checks synthetic
coefficient recovery, held-out isolation, mesh refusal, bounded work and fitted-domain replay. These
establish mechanics/software properties for the declared model, not real-knit adequacy, global
uniqueness, confidence intervals, missing downstream material properties or garment validation.

Replacement identification retains any prior fitted Green-strain domain. It constrains every
candidate, probe, coarse/refined FIT/CHECK evaluation and final replay; published FIT support is
intersected with that prior authority and includes the pristine reference. A refit cannot silently
widen previously characterized response. `strip_identification_limits` checks both refused narrow
support and accepted replacement with identical actual states under original and published domains.

Optional `area_response` identification policy (`ftx-ai1`, `ftx-ai4`) explicitly preserves qualified
fixed area coefficients or appends two nonnegative N/m coordinates to the scalar, declared-shape or
signed-interval base. Fresh Identify mode needs explicit positive J trial support and matched
specimen/conditioning but no prefilled coefficient observations. Explicit J intersects any inherited
area interval. Scalar bases additionally require signed Green-strain trial support and convert their
exact base Q to canonical curves/coupling; the physical-area term stays separate. Scalar coordinates
are labeled as base coefficients, and publication carries the complete area-augmented response.
The existing production compiler evaluates every trial and clipped publication; no second optimizer
or constitutive implementation is used. All coordinates participate in the same bounded starts,
excitation and aggregate solve accounting. Common source conditions and the prior J interval remain
authoritative; fixed fitted/CHECK-derived priors refuse. Only FIT states set the final strain support,
and complete published-law replay precedes selection. Omitted policy retains the original refusal.
`strip_nonlinear_identification` checks synthetic recovery, fixed-source preservation, actual frozen
replay, CHECK isolation, insufficient excitation, source/domain failures and complete work budgets.
These are conditional numerical tests, not independent empirical knit or garment validation.

**Explicit strip extensometers** (`strip::measurement`, plan §25.50). Optional bounded observation
channels declare either a reference side-edge station or two distinct normalized reference material
points, and measure their Euclidean chord or signed end-minus-start projection on an explicit
strip-frame unit axis. Interior axial/diagonal/local markers use barycentric interpolation on the
actual production grid's alternating triangles; boundary markers use the material edges. These are
current separations, not inferred local strain or image-wide statistics. The same evaluator uses
actual production positions in fitting, sensitivities, refinement, CHECK and published-law replay.
Reference coordinates remain fixed through refinement. Nonfinite/out-of-range or coincident reference
markers, invalid axes, incompatible meshes, duplicate IDs and invalid scales refuse. Chord lengths
must be positive; signed projections may be negative or zero. The original edge/midpoint arithmetic
and omitted-field serialization remain unchanged. Force remains required; unknown source operators
are not guessed. `strip_measurements` checks independent affine/interpolation answers, both triangle
diagonals, actual inverse recovery, sensitivity, held-out isolation and exact frozen forward replay.
Numerical recovery does not qualify a measured coupon or supply missing material properties.

**Timed clamped-strip history** (`strip::history`, `ftx-sh1`). `ftx-strip-history/1` loads, holds and
unloads a planar, fully gripped sheet through the existing implicit dynamic solver. Canonical membrane
observations and real reference areal mass are required; unrelated bending/contact/thermal evidence
is not fabricated. The pristine stationary initialization, explicit increasing clock, piecewise-linear
grip motion and globally bounded subdivisions preserve accepted Maxwell, permanent-strain, explicitly
qualified parallel-network or coupled-knit Prandtl-Ishlinskii yarn-slip histories throughout. A knit
bank advances only on accepted steps; report reactions use the same pre-step return map as Newton.
Its recoverable play-spring storage and cumulative yarn-slip work are separate, and every retained
triangle's accepted back-strains and dissipation remain available in `knit_hysteresis`. PI state counts
toward the complete-path history budget. Same-triangle Maxwell/permanent-set combinations remain
refused by the canonical knit admission policy. Every accepted step reports membrane reactions, interior momentum residuals,
stored/kinetic energy and separate existing physical viscous/plastic work. A failed complete request
publishes no partial success. Frozen inputs replay offline. Synthetic analytical Green-strain bar
reactions/work, continuous Maxwell ramp/hold refinement, mass-dependent dynamics and refusal tests
are in `tests/strip_history.rs`. This is constrained planar dynamics, not buckling, parameter fitting,
measured coupon qualification, inferred heat or actual garment fit.

`tests/coupled_knit_strips.rs` checks both static coupon routes against independent nonlinear
force/energy answers in wale and course directions, finite-grip nonuniform contraction and virtual
work, accepted timed yarn-slip reactions/storage/work, ordinary finite-mass bias loading, exact frozen
replay and source/history/mass/jamming/budget refusals. Optional knit bending is outside this planar
experiment; no curl or out-of-plane conclusion is inferred. Optional `strip::fit::Input.coupled_knit`
identifies 1..8 selected N/m coefficients of the same production quartic/barrier law, conditional on
an explicit source-bearing prior and fixed jamming geometry. Every other coefficient is unchanged.
Exact IFT stress pullbacks or finite differences share the existing bounded starts, excitation,
CHECK isolation, mesh and FIT-only domain-replay gates. Estimated priors require independent consent;
changed or omitted prior qualifiers, previously fitted or CHECK-derived priors, mixed families and
selected history refuse. Every source KnitDoc triangle retains the canonical fitted membrane domain;
initialization and solver trials cannot extrapolate beyond it.
Publication remains `Estimate`, retains prior sources and independently qualified bending, and puts
the final FIT-only domain into the ordinary material authority. The complete candidate and fitted
coordinate names are reported separately. `tests/coupled_knit_identification.rs` and the finite-grip
adjoint test establish conditional numerical recovery and replay, not measured acceptance or the
full spline/prior/physical-coupon requirements of `FTX-K11`, `ftx-ki1` and `ftx-ki4`.

**Source-bound knitted surfaces** (`knit::surface`, `knit::drape`). Source KnitDoc panels and declared
torso and anatomical sleeve tubes retain one vertex per original stitch, source course/wale coordinates, actual parent edges
and gauge-derived intrinsic charts. Same-bed one-wale outward panel splits/increases add an explicit
boundary cell from the original retained parent through the split to its next-course descendant.
The two new-course loops share only that declared split anchor; the old loop keeps its identity.
Repeated outward edge splits can retain that same parent through successive explicit cells. Both
descendants must be represented at the declared needles in the next course; omitted, reused, merged,
misplaced or longer-held split descendants refuse. Interior, opposite-bed, multi-wale and tubular
splits, cables, anchored short rows and branched joins remain outside this surface pathway.
No virtual stitches, filled bounding rectangle, source-coordinate rescaling or budget decimation
is introduced. The ordinary manifold, oriented-boundary and shared-metric audits remain mandatory.
The existing coupled-material drape consumer uses these same source cells, including their reference
area and selected areal mass. Hand-derived split-wedge triangles/areas, both edges/beds, repeated
retained identities, source-order invariance and unsupported cases are in `tests/knit_surface.rs`;
`tests/knit_doc_drape.rs` exercises a measured-draft-shaped synthetic connected panel through the
selected-material solver. These are continuum software checks, not independent yarn mechanics,
empirical material qualification, physical knitting or wearer-fit evidence.

Upper panel branches may finish at different source courses. Each early bind-off must complete an
entire contiguous arc with one retiring carrier, one same-wale previous-course fabric parent per
loop, and a complete endpoint-to-endpoint chain. Shared or returning carriers, missing chain links,
dropped live loops and reuse of a bound-off loop refuse. All terminal source vertices remain on the
actual free boundary while the other branches continue; no gap fill, cap, extra support or gauge
resizing is introduced. `tests/knit_surface.rs` contains mirrored mitten and three/five-prong crown
regressions, including a branch ending on its first split course, exact source edges and area,
source-order invariance and malformed ownership. `tests/knit_doc_drape.rs` contains the small
source-outline integration through material mass, body placement and requested gravity intervals.

AutoKnit sleeves require an exact same-side wrist-cuff/armhole boundary pair and matching
proximal/distal growth. The surface records `left_sleeve` or `right_sleeve` placement; draping
uses the selected body's actual `arm_L`/`arm_R` frame and wrist landmark, preserving the source
gauge radius and axial spacing with two fixed proximal source loops. Horizontal and differently
posed arms retain their own anatomy; missing frames or ambiguous metadata refuse. This is an
annular straight-arm initial placement, without bent-elbow dressing, radius/length resizing or
a physical shoulder attachment. Source-shell drafting, both arms/directions, outward normals,
material mass and native/portable receipt agreement have focused regressions.

Measured beanies retain the source half-gauge annulus and its small open crown, including every
bound-off loop. `Head` placement uses the actual posed head frame and its head-skin crown coordinate;
the source-gauge intrinsic relaxation aligns only the initial crown height plus contact clearance.
Every beanie degree of freedom remains free during preparation and gravity. The report retains
crown loop identities, geometric anchor identities, and the required manual permanent crown finish;
it never infers a cap, sewn crown closure or head attachment. Reference area, mass and material
domains remain the same source-bound authorities. Missing head anatomy, undeclared finishing and
intersecting or out-of-domain starts refuse, including negative-ease cases without an admissible
initial placement. The mesh and synthetic posed-head regressions are in `tests/knit_surface.rs` and
`tests/knit_doc_drape.rs`; their execution status is reported separately. Physical knitting, closed-seam
behavior, anatomical accuracy and wearer fit remain unqualified.

**Cylindrical-holder forward experiment** (`cylinder`, `ftx-tm2.1` software core). `ftx-cylinder-experiment/1`
evaluates a characterized 3D sheet wrapped on an isometric chord-radius welded cylinder (`R_mesh` such that
`n_theta` chords sum to `2π R`, facet apothem `R_mesh cos(π / n_theta)`) between rigid coaxial lower/upper
holder rings. Actual holder separation is `L_0 + Δz_pre + axial_displacement_m - clamp_slip_m` (never
`Δz / L_0`); history-bearing runs must start at pristine unstretched `L_0` and integrate pretension, twist,
compression and stretch-slip explicitly via backward Euler. Axial compression below `L_0` requires sourced
`bending_rigidity` or `BendingTensor`; `self_contact` requires unloaded `thickness` (refusing presser-foot
`reported_thickness`). Every accepted step reports `[N]` axial forces, `[N·m]` axial torques, tare-corrected
channels, interior/global linear and angular momentum residuals, stored/kinetic energies, Maxwell and
membrane/panel-bending plastic dissipation, and `ProtocolAudit` discrepancies against optional nominal
rates/travel. `mechanics_readiness_promoted`, `fit_claim`, and `empirical_validation_claim` remain `false`.

**Cylindrical-holder inverse identification** (`cylinder::fit`, `ftx-tm2.1` software core).
`ftx-cylinder-calibration/1` identifies caller-selected canonical scalar moduli (`warp_stiffness`,
`weft_stiffness`, `poisson_warp_weft`, `shear_stiffness`, `bending_rigidity`) inside explicit positive-definite
bounds by solving the actual 3D `cylinder` forward model across `FIT` experiments with 3-start projected
Levenberg-Marquardt. Each coarse solution initializes a search on the doubled prediction mesh, sharing
the same per-start iteration and aggregate forward-solve limits. Final stationarity, objective values and
sensitivity use that doubled mesh, so fitted coefficients cannot merely compensate for a coarse-grid
error that is absent from the reported predictions. Publication of `Evidence::Estimate` properties and a hash-locked `Selection` requires
interior convergence of all 3 starts, normalized sensitivity Gram pivot `>= min_excitation_pivot`, coarse-to-2x
mesh stability `<= max_mesh_scaled`, independent held-out `CHECK` residuals within policy and inside
`fitted_green_strain_range`, and a final `StrainDomain::Box` replay. Presser-foot `reported_thickness` is never
promoted to unloaded contact `thickness`; `fit_claim` and `empirical_validation_claim` remain `false`, and
empirical calibration against external raw Fabric-101 curve archives and physical coupons remains open under `ftx-tm2.1`.

Opt-in `ftx-cylinder-calibration/2` retains this optimizer and adds exact-branch
`maxwell_stiffness_ratio` and `maxwell_relaxation_time` targets, with one to five total scalar/branch
coordinates. A source-qualified Maxwell law, matching specimen/conditioning, explicit replacement
permission and pristine timed start are required; orthotropic branches admit recovery-time fitting
without replacing their tensors. Every waypoint and hold advances the production history kernel.
Non-contact Maxwell cylinders may seed Newton with an affine holder-motion guess; the prior physical
state, inertia and accepted memory remain unchanged until convergence, with transactional refusal.
Finite-difference sensitivity and positive `max_time_scaled` are mandatory. On the doubled spatial
mesh, each original interval's step count is doubled, including short intervals, under the existing
step, vertex-state and forward-solve caps. The report records this temporal comparison separately
from residual and mesh gates. FIT-only support constrains the replaced estimate quantities and
intersects independently fitted equilibrium support; CHECK cannot widen it. Full frozen-law replay
precedes publication. `history_calibration`, `history_warm_guess`, material-domain unit tests and
the native/portable `strip_experiment_workflow` exercise analytic ramp/hold recovery, exact physical
memory replay, rollback and held-out rejection. `/1` remains the existing elastic contract; plastic
identification and empirical Fabric-101 qualification remain outside this extension.

The explicit parallel-network schemas retain that same solver and all numerical acceptance gates.
`/3` fits named Maxwell coefficients with fixed plasticity; `/4` fits selected directional
yield/hardening with fixed Maxwell recovery. `/5` jointly fits two to five existing coefficients,
requiring at least one from each family. Equilibrium elasticity, unselected observations, original
strain/accumulation limits and the independently qualified parallel network remain fixed.
Every trial recompiles the complete material so both histories share one lock. Accepted `/5`
quantities become estimates under one joint source receipt and equal FIT-only domains; the
ordinary material resolver rejects missing, altered or inconsistent receipt metadata.
Later `/3` or `/4` refits preserve the other family's receipt and intersect the inherited support.
The browser retains the explicit model version, mixed branch identities and separate dissipation.
`joint_cylinder` regressions cover analytic cyclic acquisitions, both families' reaction influence,
four-parameter recovery, CHECK isolation, unexcited plasticity, source admission and subsequent
single-family refits; their execution is separate evidence. Empirical specimen/garment validation,
missing laws, damage and inside-clamp mechanics remain outside these schemas.

Opt-in `ftx-cylinder-calibration/6` identifies selected `bending_warp`, `bending_weft`,
`bending_coupling` and `bending_twist` coefficients of an existing complete source-qualified panel
tensor. One to five coordinates may include scalar membrane moduli; scalar seam rigidity and
history coefficients are not targets of this schema. The entire declared parameter box must be
positive definite, including signed coupling bounds. Every finite-difference trial preserves the
original vector-Hessian or normal-projected kinematics, preferred curvature, unselected bending
observations and scalar seam rigidity, and uses the ordinary production forward model. The existing
three-start, excitation, residual, doubled-mesh and held-out CHECK gates remain required.
Selected bending observations become estimates under a shared panel-bending receipt; jointly fitted
scalar membrane coefficients retain the same FIT-only Green-strain domain. The ordinary material
resolver rejects missing or inconsistent receipt metadata and intersects independently fitted
support. These strain bounds do not qualify a curvature range. Synthetic independent torque
recovery, source/parameter-box refusal and exact public-forward replay are separate software checks;
they supply neither empirical bending calibration nor a garment-fit claim.

**Material-frame strain consumer** (`study::strain`, `ftx-ds2`). Optional scenario `material_strain`
requests raw `[E11, E22, 2E12]` on explicitly selected retained instances or the whole retained garment.
The ordinary production membrane gradients and welded triangle ownership define material axes;
no edge-percentage, global percentile or softened strain is substituted. Dimensionless signed extrema
retain the responsible source triangle, instance, exact material and earliest accepted sample. The
initial state and every accepted motion state contribute, with exact geometry/time identities and
one aggregate bounded triangle-sample reservation across alternatives. An unavailable or exhausted
strain consumer preserves independent drape, motion and thermal outputs. Full source snapshots,
fitted/tabulated strain boxes and any physical-area support remain visible; their characterization
domains are not rupture limits or safe-fit thresholds. Comparison bands are authored design
requirements, never an inferred comfort criterion or continuous-time bound. Analytic frame/shear,
deterministic witness and transactional checks accompany actual sewn static/motion replay and
source/scope/budget refusal tests in `tests/material_scenario/strain.rs`.

Version `/2` selects 1–256 named disjoint regions within retained physical instances using the
shared exact whole-triangle-centroid selector in mirrored, simulation-scaled flat millimetres.
Selectors stay fixed through motion; altered designs recompute membership on their actual flat
mesh, without inferring an anatomical or vertex-following region. Every region must be nonempty;
exact boundary overlaps refuse. Complete retained flat triangles permit independent partition
reconstruction. The report adds per-region extrema/witnesses, selected reference areas and source
triangle IDs; existing metrics cover their union. All selected samples share the ordinary budget,
and preparation separately bounds polygon-edge work. Version `/1` omits all regional fields and
preserves its output. Neither spatial scope nor an authored limit supplies new material evidence.

**Named operating cases.** `study::matrix` admits `ftx-drape-scenario-matrix/1` through the existing
scenario adapters. The common body is selected once; each case owns a fresh ordinary session and
each material evaluation starts with independent cloth, constitutive and thermal state. Every case
must prepare the same exact original pattern/outfit under its own options. Declared vertex-frame
allocations sum to 64000000 and active motion-trial allocations to 32768; the export layer separately
reserves at most 64 case/alternative callbacks. Thermal/vapor work and retained motion geometry
share the existing session limits across cases, including refusals. Only work counters cross session
boundaries. Case environments and motion paths are explicit sensitivity inputs, not a probability
distribution or a claim about untested operating conditions. The native/file-free adapters retain
identical descriptors and independent consumer refusals; existing single-case behavior is preserved.

**Opt-in membrane stiffness degradation** (`cloth::membrane_plasticity`, `strip::history`, `cylinder`, `ftx-ps1`). When any bound
`PlasticMembrane` opts into `isotropic_accumulated_damage/1`, accepted steps transactionally accumulate
per-triangle `damage_dissipated_j` alongside `plastic_dissipation_j` (rolling back atomically on failed
steps), expose `Solver::membrane_damage_dissipation_j()`, emit `damage_model`,
`damage_dissipation_j`, and per-element `damage` / `stiffness_factor` / `damage_dissipation_j` in
`Solver::membrane_plasticity_report()`, and record opt-in `strip::history::State::damage_dissipation_j`
and `cylinder::State::membrane_damage_dissipation_j` with matching degradation scope text. Because
damage updates explicitly on step acceptance (`d_n -> d_{n+1}` after Newton), `Solver::checked_step_forces_from`
verifies step-time momentum balance against the exact step-active `(1 - d_n)` reactions in `strip::history`
and `cylinder` while keeping undamaged laws byte-identical.
Tests: `tests/membrane_plasticity.rs`, `tests/strip_history.rs`, `cylinder::tests`.

**Non-Euclidean knit shell bending & lifted FrankenSim codim/contact kernels (`FTX-K09`).**
- `MembraneElement::tri_rest_from_metric_g0`, `from_metric_g0`, and `tri_rest_from_3d` construct
  per-triangle isometric 2D rest coordinates from arbitrary SPD 2×2 rest metrics `G_0` (via the
  singularity-free Cayley–Hamilton polar square root `G_0^{1/2}`) or curved 3D rest triangles,
  refusing non-SPD/non-finite metrics fail-closed (`RefusalCode::OutOfRange` / `NonFinite`).
- `BendingPatch::build_local_isometric` and `ClothModel::set_non_euclidean_knit_panel_bending`
  build local isometric 1-ring tangent charts via exact shared-edge hinge unfolding and validate
  per-triangle `tri_rest` edge-length and area equivalence against `self.membranes`, allowing
  intrinsically curved shells (non-zero Gaussian curvature) without a global flat `source_rest`.
- `ClothModel::apply_knit_panel_zone_multipliers` applies opt-in per-triangle positive finite
  flexural multipliers on bound `AsymmetricKnitBending` patches while re-validating strict global
  convexity (`min(D11) * min(D22) > D12^2`), leaving legacy scalar construction mechanics untouched.
- `cloth::lifted_codim` and `cloth::lifted_codim_ipc` lift the pure-kernel leaves from
  `/dp/frankensim/crates/{fs-codim,fs-contact}/src/kernel/` (`FS-K05` / `FS-K04`,
  `#![forbid(unsafe_code)]`, zero platform `libm`, zero hot-loop `mul_add`, `FtxDetMath -> ftx_core::det`)
  with pinned upstream golden digests (`CODIM_KERNEL_GOLDEN_FNV64 = 0x14cb_fef4_d2b6_5e84`,
  `CONTACT_KERNEL_GOLDEN_FNV64 = 0x3f46_0900_947c_535f`).
- Verified: `ftx-drape::cloth::knit_hysteresis::tests` (4/4 passing, including `KAT-SHELL-1` and
  `non_euclidean_spherical_cap_metric_g0_and_local_isometric_bending_are_exact`, with `h = 1e-7`
  central-FD `Jet<18>` check), `ftx-conformance::knit_codim_lift` (3/3 passing, including pinned
  upstream digests, elastic IFT adjoint, and strict contact clearance), `cargo build --target
  wasm32-unknown-unknown -p ftx-wasm` (0 errors/warnings), and the fingerprinted `Exp-1` benchmark
  (`cargo bench -p ftx-drape --bench exp1_knit_rve_bolero` on `ovh-a`; verbatim report in
  `docs/exp1-knit-rve-bolero-bench.md`: `EXP1_RVE_4ST` `82.49 ms` / `282 DOFs` / `0` PSD
  projections / `isotopy_valid=true`; `EXP1_BOLERO` `base_ms=16735.93` vs `knit_ms=144426.31`,
  `ratio=8.630`, `404/342` Newton iters).
  Four-Claims boundary: these numerical laws, lifts, and timings never claim empirical yarn
  qualification, cross-tool speedup, hardware authorization, or physical fit.
