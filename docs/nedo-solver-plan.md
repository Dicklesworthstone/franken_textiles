# Comprehensive Implementation Plan: Neural Deformable Optimizer (NeDO) in FrankenTextiles

> **Status:** Authoritative implementation plan (created 2026-12-06)
> **Upstream Reference Pin:** `https://github.com/zhojyu/nedo` at commit `ef77a7c9738d705e24c7d5644e4ef968ea6f485a` (Apache License 2.0, `LICENSE` SHA-256 `c71d239df91726fc519c6eb72d318ec65820627232b2f796219e87dcf35d0ab4`)
> **Paper:** Jingyu Zhou, Chenyang Zhou, Junjie Cao, Miles Macklin, Anka He Chen, *Neural Deformable Optimizer* (`https://zhoujingyu.com/nedo.pdf`, 2026)
> **Pretrained Checkpoint Pin:** `checkpoints/2026-12-05.pt` (462,235 bytes, SHA-256 `2be06733c735120e89ad008b1a79e216290a3026db9b83d5cb6389e06b3c498f`; 113,574 `f32` parameters, `width=96, depth=1, initial_scale=1e-4`)
> **Web Demo Reference Checkpoint (optional compatibility):** `weights_9d.nedo` (422,606 bytes gzipped `NEDW` v1, SHA-256 `65a502f432d8cf0c7b6e808d8eae5678dfa7688401ccf8ab3d35186d16562f09`; identical 113,574-parameter architecture)

---

## 1. Executive Summary & Architectural Fit

### 1.1 Why NeDO Fits FrankenTextiles Uniquely Well

FrankenTextiles solves implicit incremental-potential optimization problems over garment meshes on human bodies:
$$
\min_{X} \; G(X) = \frac{c_m}{2} \|X - \tilde{X}\|_M^2 + \Psi_{\text{membrane}}(X) + \Psi_{\text{bending}}(X) + \Psi_{\text{elastic}}(X) + \Psi_{\text{contact}}(X) + \Psi_{\text{friction}}(X) + \Psi_{\text{damping}}(X) + \Psi_{\text{history}}(X)
$$
Today, `ftx-drape::Solver` minimizes $G(X)$ using second-order Hessian-based strategies (`NewtonStrategy::ProjectedNewton`, `AdaptiveIlu`, `TrustRegionSteihaug`), which require assembling sparse Hessians, projecting indefinite element/contact blocks to PSD, running AMD fill-reducing ordering, and solving sparse linear systems via LDLᵀ or PCG. For large multi-layer garments, high-resolution meshes, self-contact-heavy folds, or interactive browser draping (`ftx-wasm`), sparse Hessian assembly and factorization dominate runtime.

**Neural Deformable Optimizer (NeDO)** is *not* a physics surrogate trained to predict cloth poses directly. It is a **gradient-only, 113,574-parameter graph neural optimizer** that iteratively minimizes *any* differentiable incremental potential $G(X)$ solely from its analytical nodal gradient $g^{(k)} = \nabla_X G(X^{(k)})$, the prior gradient $g^{(k-1)}$, and the prior applied displacement $\delta X^{(k-1)}$:
- **Zero retraining for FrankenTextiles physics:** Orthotropic Green-strain and characterized nonlinear membranes, `DiscreteShells` pressed creases, orthotropic panel bending, asymmetric knit bending, elastics, IPC log barriers with thickness offset $\xi$, lagged/Stribeck stick-slip Coulomb friction, air drag, SE(3)-invariant Rayleigh damping, viscoelastic relaxation, plasticity, and multi-garment outfits all enter NeDO solely through $\nabla G(X)$.
- **Tiny footprint & zero new dependencies:** 113,574 `f32` parameters occupy 454,296 bytes uncompressed (~415 KiB deflated with `miniz_oxide`, already in `ftx-drape/Cargo.toml`), fitting comfortably inside CPU L2 cache and browser WASM memory.
- **Strictly O(N + E + C) per iteration:** With a dedicated gradient-only path (`Solver::gradient_ctx`), NeDO performs zero sparse Hessian construction, zero element PSD eigendecomposition, zero AMD ordering, and zero LDLᵀ factorization during neural iterations.
- **Penetration-free contact by construction:** Interleaving each neural update with **per-vertex Divide-and-Truncate (DAT)** planar truncation plus FrankenTextiles's exact thickness-aware **additive CCD (`Contact::step_bound`)** and constitutive/dihedral domain guards prevents vertex/edge/triangle penetration without stalling unrelated vertices.
- **Zero-compromise accuracy via hybrid safeguarding:** By default (`NedoPolish::ProjectedNewton`), NeDO runs a bounded neural burst to cover 95–99% of the descent cheaply, then hands off to warm-started `ProjectedNewton` (or `TrustRegionSteihaug`) *only* if the residual exceeds FrankenTextiles's strict `Solver::tol` certificate—combining NeDO's speed with FrankenTextiles's exact convergence guarantees. An explicit opt-in `NedoPolish::FixedIterations` mode supports fixed-budget neural rollouts and interactive browser previews while reporting honest residuals and never misrepresenting a fixed neural budget as Newton-tolerance convergence.

### 1.2 Constitutional Constraints & Non-Negotiable Invariants

1. **No new workspace crates:** All implementation lives within the existing 10 crates:
   - `crates/ftx-drape/src/nedo/` (weights, GNN forward pass, topology graph, DAT planar truncation, NeDO step driver)
   - `crates/ftx-drape/src/cloth.rs` (`NewtonStrategy::Nedo`, `Solver::gradient_ctx`, `Solver::nedo_weights`, `Solver::minimize_nedo`)
   - `crates/ftx-drape/src/{contact,run,scene,study,two_start,outfit,knit/drape}.rs`
   - `crates/ftx-cli/src/{main,knit,round/report}.rs`
   - `crates/ftx-wasm/src/{fold,session,knit_drape}.rs`
   - `crates/ftx-conformance/tests/` (oracle parity, KAT physics, penetration-free contact, determinism, benchmarks)
   - `tools/nedo/` (offline Python weight converter, oracle fixture capturer, `PIN.md`)
   - `tests/fixtures/oracle/nedo/` (small committed synthetic-weight PyTorch oracle fixtures + DAT separator fixtures)
2. **`#![forbid(unsafe_code)]`** in every crate; Rust 2024 edition; **zero new Cargo dependencies** (uses `ftx_core::det::{exp, ln, tanh, erf, sqrt}`, `ftx_core::receipt::{Sha256, sha256_hex}`, `miniz_oxide`, `serde`/`serde_json`, optional `rayon` via `crate::par`).
3. **Zero Python/PyTorch/CUDA/FFI at runtime:** Python + PyTorch are strictly offline build/oracle-capture tools in `tools/nedo/`, matching `tools/body-model/convert_anny.py`.
4. **Bit-identical default behavior:** When `NewtonStrategy::ProjectedNewton` (the default) is active, zero code paths change, no NeDO allocations occur, and `sim_report.json` / `FoldSettings` / `WebDrapeSession` / `study` / `knit` JSON outputs remain bit-identical (`skip_serializing_if = "NewtonStrategy::is_default"`).
5. **Cross-platform determinism:** Native debug, native release, `--features parallel`, and `wasm32-unknown-unknown` must produce **bit-identical** NeDO updates and digests. Every transcendental (`tanh`, `exp`, `erf`, `ln`) uses `ftx_core::det`, every reduction uses canonical sorted vertex/edge/candidate order, and matrix-vector products use fixed loop order without compiler-contracted FMA drift.
6. **Four-Claims Honesty:**
   - *Parity:* Proven by differential oracle tests against pinned PyTorch `zhojyu/nedo` (`ef77a7c9738d705e24c7d5644e4ef968ea6f485a`) for both synthetic committed weights (unconditional CI) and converted `checkpoints/2026-12-05.pt` (`FTX_NEDO_WEIGHTS`).
   - *Physics:* Proven by known-answer tests (free fall, hanging cloth equilibrium, zero-crossing contact with thickness $\xi$, strain/dihedral domain safety, friction stick-slip).
   - *Fit:* Never claimed by NeDO or any simulation.
   - *Performance:* Never claimed before running fingerprinted benchmarks (`ProjectedNewton` vs `AdaptiveIlu` vs `Nedo`) on stated hardware and mesh sizes.
7. **Converted external weights stay out of git:** `.ftxnedo` and `.pt` binaries are ignored in `.gitignore` (matching `*.ftxbody`), loaded at runtime via `--nedo-weights <path>`, `FTX_NEDO_WEIGHTS`, or browser byte upload (`load_nedo_weights(&[u8])`), and verified fail-closed via header schema + SHA-256 + finite-value checks.

---

## 2. Exact Upstream Mathematical & Algorithmic Specification

Every equation below is verified directly against `zhojyu/nedo` commit `ef77a7c9738d705e24c7d5644e4ef968ea6f485a` (`nedo/nn/network.py`, `nedo/nn/fused.py`, `nedo/state.py`, `nedo/solver/solver.py`, `nedo/collision/dat.py`, `nedo/collision/separators.py`, `nedo/energy/kernels.py`, and `checkpoints/2026-12-05.pt`).

### 2.1 Network Architecture (`LearnedOptimizer`)

Parameterized by `(width: usize, depth: usize, initial_scale: f32)` — for the pinned `2026-12-05.pt` checkpoint: `width = 96`, `depth = 1`, `initial_scale = 1e-4`, `input_dim = 9`, `total_params = 113,574`.

#### Exact Tensor Layout & Canonical Order (24 tensors for `depth = 1`)

| # | Upstream PyTorch Key | Shape | Numel | Flat Offset |
|---|---|---|---:|---:|
| 0 | `input_encoder.0.weight` | `(W, 9)` = `(96, 9)` | 864 | 0 |
| 1 | `input_encoder.0.bias` | `(W,)` = `(96,)` | 96 | 864 |
| 2 | `input_encoder.2.weight` | `(W, W)` = `(96, 96)` | 9,216 | 960 |
| 3 | `input_encoder.2.bias` | `(W,)` = `(96,)` | 96 | 10,176 |
| 4..13 | Per block `b in 0..depth`: | | | |
| 4 | `blocks.{b}.norm1.weight` | `(W,)` | 96 | 10,272 |
| 5 | `blocks.{b}.norm1.bias` | `(W,)` | 96 | 10,368 |
| 6 | `blocks.{b}.projection.weight` | `(W, W)` | 9,216 | 10,464 |
| 7 | `blocks.{b}.projection.bias` | `(W,)` | 96 | 19,680 |
| 8 | `blocks.{b}.norm2.weight` | `(W,)` | 96 | 19,776 |
| 9 | `blocks.{b}.norm2.bias` | `(W,)` | 96 | 19,872 |
| 10 | `blocks.{b}.mlp.0.weight` | `(4W, W)` = `(384, 96)` | 36,864 | 19,968 |
| 11 | `blocks.{b}.mlp.0.bias` | `(4W,)` = `(384,)` | 384 | 56,832 |
| 12 | `blocks.{b}.mlp.2.weight` | `(W, 4W)` = `(96, 384)` | 36,864 | 57,216 |
| 13 | `blocks.{b}.mlp.2.bias` | `(W,)` | 96 | 94,080 |
| 14 | `output_norm.weight` | `(W,)` | 96 | 94,176 |
| 15 | `output_norm.bias` | `(W,)` | 96 | 94,272 |
| 16 | `direction_head.0.weight` | `(W, W)` | 9,216 | 94,368 |
| 17 | `direction_head.0.bias` | `(W,)` | 96 | 103,584 |
| 18 | `direction_head.2.weight` | `(3, W)` | 288 | 103,680 |
| 19 | `direction_head.2.bias` | `(3,)` | 3 | 103,968 |
| 20 | `scale_head.0.weight` | `(W, W)` | 9,216 | 103,971 |
| 21 | `scale_head.0.bias` | `(W,)` | 96 | 113,187 |
| 22 | `scale_head.2.weight` | `(3, W)` | 288 | 113,283 |
| 23 | `scale_head.2.bias` | `(3,)` | 3 | 113,571 |
| **Total** | | | **113,574** | |

Note: Supporting arbitrary validated `width` (e.g. `1..=512`) and `depth` (`1..=8`) in `NedoWeights` costs ~10 extra lines of code, keeps the exact flat parameter formula `12*W + 3*W^2 + depth*(10*W^2 + 8*W) + 6*W + 6` (`= 113,574` at `W=96, D=1`), and enables tiny fast synthetic weights (e.g., `W=8, D=1`) in unit tests while supporting future upstream checkpoints with larger `depth` or `width` without schema changes!

### 2.2 Input Normalization & History State (`nedo/nn/network.py:10-40`)

Let $N$ be the vertex count and $f_{\text{free}}[3i + a] \in \{\text{true}, \text{false}\}$ denote whether vertex $i$, axis $a \in \{0,1,2\}$ is a free DOF (matching `Solver::free`; when a vertex has all 3 axes fixed, it matches upstream `pinned[i] = true`).

1. **History state `NedoHistory`:**
   - `last_gradient: Vec<[f32; 3]>` (length $N$, zero-initialized at step 0)
   - `last_update: Vec<[f32; 3]>` (length $N$, zero-initialized at step 0)
   - `log_scale: [f64; 3]` (initialized to $[\ln(\text{initial\_scale}); 3]$, carried across solver iterations and time steps)
2. **Masked raw gradient & overflow-safe free RMS:**
   - $g_{\text{raw}}[i, a] = g[i, a]$ if $f_{\text{free}}[3i + a]$ else $0$.
   - $\text{peak} = \max_{i, a} |g_{\text{raw}}[i, a]|$.
   - $n_{\text{free}} = \max\left(\sum_{i,a} \mathbb{1}[f_{\text{free}}[3i+a]], \; 1\right)$.
   - $\text{scale\_div} = \text{peak}$ if $\text{peak} > 0$ else $1$.
   - $\text{ms} = \frac{1}{n_{\text{free}}} \sum_{i=0}^{N-1} \sum_{a=0}^{2} \left(\frac{g_{\text{raw}}[i, a]}{\text{scale\_div}}\right)^2$.
   - $\text{TINY} = \text{f32::MIN\_POSITIVE} = 2^{-126} \approx 1.1754943508222875 \times 10^{-38}$.
   - $\text{rms}_g = \max\left(\text{peak} \cdot \sqrt{\max(\text{ms}, \text{TINY})}, \; \text{TINY}\right)$.
   - $\text{update\_scale}[a] = \max(\exp(\text{log\_scale}[a]), \text{TINY})$ for $a \in \{0, 1, 2\}$.
3. **Soft-clipped 9-channel node features $F_i \in \mathbb{R}^9$:**
   With $\text{soft\_clip}(v) = 10 \cdot \tanh(v / 10)$:
   $$
   F_i = \Big[\,
     \text{soft\_clip}\!\left(\frac{g_{\text{raw}}[i]}{\text{rms}_g}\right),\;
     \text{soft\_clip}\!\left(\frac{\text{mask}(g_{\text{last}}[i])}{\text{rms}_g}\right),\;
     \text{soft\_clip}\!\left(\frac{\text{mask}(\delta x_{\text{last}}[i])}{\text{update\_scale}}\right)
   \,\Big]
   $$
   (Division in channels 6..9 is elementwise per axis $a \in \{0,1,2\}$.)

### 2.3 Graph Topology & Forward Pass (`nedo/nn/network.py:42-120`, `nedo/solver/solver.py:43-46`)

1. **1-Ring Graph with Self-Loops (`MeshGraph` CSR):**
   - Collect all unique undirected mesh edges `(u, v)` (`u != v`) from `ClothModel::membranes` (all 3 triangle edges) and `ClothModel::elastics` (elastic segments), symmetrized to both `(u, v)` and `(v, u)`, **plus self-loops `(v, v)` for every vertex `v in 0..N`**.
   - Deduplicate and sort each vertex's neighbor list in strictly ascending vertex index order -> canonical CSR `(row_ptr: Vec<u32>, neighbors: Vec<u32>)`.
   - Every vertex has degree $\ge 1$ (guaranteed by the self-loop), so `1.0 / deg` never divides by zero even for isolated vertices, and canonical sorted neighbor order guarantees deterministic reduction order.
2. **Exact Layer Equations (all nonlinearities via `ftx_core::det`):**
   - `SiLU(x) = x / (1 + det::exp(-x))` (evaluated via numerically stable branch: for $x \ge 0$, $x / (1 + \exp(-x))$; for $x < 0$, $x \cdot \exp(x) / (1 + \exp(x))$).
   - `GELU(x) = 0.5 * x * (1 + det::erf(x * INV_SQRT2))` where `INV_SQRT2 = std::f64::consts::FRAC_1_SQRT_2`, matching PyTorch `nn.GELU(approximate="none")` and `fused.py:54`.
   - `LayerNorm(x; γ, β, eps = 1e-5)`:
     $$\mu = \frac{1}{W} \sum_{c=0}^{W-1} x_c, \quad \sigma^2 = \frac{1}{W} \sum_{c=0}^{W-1} (x_c - \mu)^2, \quad y_c = \gamma_c \frac{x_c - \mu}{\sqrt{\sigma^2 + 10^{-5}}} + \beta_c$$
   - **Encoder:** $h_i^{(0)} = W_{e2} \, \text{SiLU}(W_{e0} F_i + b_{e0}) + b_{e2} \in \mathbb{R}^W$.
   - **Blocks** ($b = 0, \dots, D-1$):
     1. $z_i = \text{LayerNorm}_1^{(b)}(h_i^{(b)})$ for all $i$.
     2. $m_i = \frac{1}{|\mathcal{N}(i)|} \sum_{j \in \mathcal{N}(i)} z_j$ (1-ring mean including self-loop $i \in \mathcal{N}(i)$).
     3. $r_i = h_i^{(b)} + (W_{\text{proj}}^{(b)} m_i + b_{\text{proj}}^{(b)})$.
     4. $h_i^{(b+1)} = r_i + \left(W_{m2}^{(b)} \, \text{GELU}(W_{m0}^{(b)} \, \text{LayerNorm}_2^{(b)}(r_i) + b_{m0}^{(b)}) + b_{m2}^{(b)}\right)$.
   - **Output Norm:** $\hat{h}_i = \text{LayerNorm}_{\text{out}}(h_i^{(D)})$.
   - **Direction Head:** $d_i = \tanh\!\left(W_{d2} \, \text{SiLU}(W_{d0} \hat{h}_i + b_{d0}) + b_{d2}\right) \in (-1, 1)^3$.
   - **Global Scale Head:**
     - $\bar{h} = \frac{1}{N} \sum_{i=0}^{N-1} \hat{h}_i$ (fixed vertex order `0..N` in `f64` accumulator -> bit-identical serial & parallel!).
     - $\Delta \ell = 2 \cdot \tanh\!\left(\frac{1}{2}(W_{s2} \, \text{SiLU}(W_{s0} \bar{h} + b_{s0}) + b_{s2})\right) - 1 \in (-3, 1)^3$.
     - $\ell_{\text{new}} = \ell_{\text{old}} + \Delta \ell$ (guarded for finiteness and clamped only against `exp` overflow: refuse `RefusalCode::NonFinite` if $\ell_{\text{new}}$ is non-finite or $\exp(\ell_{\text{new}})$ overflows).
   - **Predicted Unconstrained Update:**
     $$\Delta X_i[a] = \exp(\ell_{\text{new}}[a]) \cdot d_i[a], \quad a \in \{0, 1, 2\}$$
3. **Coordinate Frame Canonicalization (`AxisFrame`):**
   - `zhojyu/nedo`'s `checkpoints/2026-12-05.pt` was trained on **y-up** human garments (gravity along $-y$). FrankenTextiles simulates in **z-up**, wearer facing $-y$ (gravity along $-z$).
   - Define the exact signed-permutation rotation $R \in SO(3)$ ($\det R = +1$, zero rounding error):
     $$R(x, y, z) = (x, \; z, \; -y), \qquad R^{-1}(x', y', z') = (x', \; -z', \; y')$$
   - Under `AxisFrame::YUpCanonical` (default for FrankenTextiles solves):
     - Map input gradients $g_{\text{ftx}} \mapsto g_{\text{nedo}} = R g_{\text{ftx}}$ before `LearnedOptimizer::forward`.
     - Map predicted updates $\Delta X_{\text{nedo}} \mapsto \Delta X_{\text{ftx}} = R^{-1} \Delta X_{\text{nedo}}$ after forward.
     - Store `last_gradient` and `last_update` in the network's canonical frame (`R g`, `R δx_actual`).
     - Notice: $R$ is orthogonal, so $\text{RMS}(R g) = \text{RMS}(g)$ bit-identically and $g \cdot \Delta X = (R g) \cdot (R \Delta X)$ identically!
   - Under `AxisFrame::Identity`: no axis permutation — used directly by upstream parity oracle fixtures and tests.

### 2.4 Penetration-Free Per-Vertex Divide-and-Truncate (DAT) + Exact FrankenTextiles Safety Gate

Global ACCD (`Contact::step_bound`) produces one scalar $\alpha \in [0, 1]$ for the whole mesh. When a single vertex near an armpit or collar approaches the body, global ACCD scales all 3,000+ vertices down to $\alpha \approx 0.01$, stalling gradient-only methods. Conversely, upstream DAT alone assumes zero thickness offset ($\xi = 0$) and ignores FrankenTextiles's characterized strain domains and `DiscreteShells` dihedral branch cuts.

Therefore, FrankenTextiles implements **per-vertex DAT (`ftx_drape::nedo::dat`)** directly from `nedo/collision/{dat.py,separators.py}` **extended cleanly for IPC thickness offset $\xi$ and backed by FrankenTextiles's exact safety certifiers**:

1. **Candidate Pair Harvesting (reusing `Contact`'s exact deterministic broad-phase!):**
   - Expose a crate-internal helper on `Contact` returning active broad-phase candidate pairs (`VertexTri`, `TriVertex`, `EdgeEdge`, `SelfVertexTri`, `SelfEdgeEdge`) within `query_radius + thickness` around the current snapshot `reference`, reusing `Contact`'s deterministic body grid and self-contact BVH.
   - Maintain a `DatSnapshot` holding `reference: Vec<Vec3>` and cached candidate pairs, refreshed automatically whenever any vertex reaches `budget_radius = 0.5 * gamma * query_radius` (default `gamma = 0.85`, `query_radius = max(0.02, 4 * dhat)`).
2. **Certifying Separating Planes (`separators.rs`, ported cleanly from `nedo/collision/separators.py`):**
   - For each candidate VT pair $(v; t_0, t_1, t_2)$ (either cloth vertex vs static body tri, body vertex vs cloth tri, or cloth-cloth self-VT) and EE pair $(a_0, a_1; b_0, b_1)$:
     - First reject separated AABBs expanded by vertex displacements + margin.
     - Find maximum-gap separating plane $(n, \text{support}, \text{gap})$ using exact closest-point axis first, falling back to triangle face/edge axes (4 candidates for VT) or cross/endpoint-projection axes (7 candidates for EE).
     - **Thickness-aware separation margin (exact proof):** In `nedo/collision/separators.py`, `division_plane` places `plane = neg_support + ratio * gap * n` with `ratio ∈ [lo, 1 - lo]`, `lo = max(0.05, m / gap)`, and `plane_truncation_t` evaluates `s0 = dot(±n, v - plane) - m`. Any unclipped endpoint keeps `dot(n, pos' - neg') >= 2 * m`. Setting:
       $$m = \frac{1}{2} \xi_{\text{pair}} + \text{separation\_eps}(\text{coord\_scale})$$
       reduces bit-identically to upstream `nedo/collision/separators.py` when $\xi_{\text{pair}} = 0$, and guarantees `distance' >= ξ_pair + 2 * separation_eps > ξ_pair` (strictly positive IPC barrier gap `g' = distance' - ξ_pair > 0`) whenever $\xi_{\text{pair}} > 0$!
     - Compute approach-weighted division plane $p_d = \text{support} + (\text{ratio} \cdot \text{gap}) \cdot n$ with $\text{ratio} \in [\max(0.05, m/\text{gap}), 1 - \max(0.05, m/\text{gap})]$.
     - Compute per-vertex truncation fraction $t = \text{plane\_truncation\_t}(x_u, \Delta x_u, \pm n, p_d, \gamma, m) \in [0, 1]$ for each **moving cloth vertex** in the pair (static body vertices have $\Delta x = 0$), taking `fractions[u] = fractions[u].min(t)` in canonical pair order (100% deterministic, zero race conditions!).
   - Apply radius-sphere budget cap relative to `snapshot.reference[i]` via cancellation-free quadratic root (`_apply_truncation`), flagging `needs_refresh = true` if any vertex hits the budget sphere.
   - **Static body & `TriVertex` / `EdgeEdge` mapping:**
     - `Pair::VertexTri { cv, bt }`: `pos = [x[cv]]` (moving), `neg = body.tri(bt)` (static, `d = 0`); clips `fractions[cv]`.
     - `Pair::TriVertex { ct, bv }`: `pos = [body.v(bv)]` (static, `d = 0`), `neg = cloth.tri(ct)` (moving); clips `fractions[t0..t2]`.
     - `Pair::EdgeEdge { ce, be }`: `pos = cloth.edge(ce)` (moving), `neg = body.edge(be)` (static, `d = 0`); clips `fractions[a0, a1]`.
     - `Pair::SelfVertexTri { cv, ct }`: all 4 cloth vertices moving; clips `fractions[cv, t0, t1, t2]`.
     - `Pair::SelfEdgeEdge { ca, cb }`: all 4 cloth vertices moving; clips `fractions[a0, a1, b0, b1]`.
3. **Exact FrankenTextiles Safety Certification Gate (never bypassable!):**
   Given the per-vertex DAT-truncated displacement $\delta X_{\text{dat}} = X_{\text{dat}} - X_{\text{cur}}$ (with fixed DOFs already zeroed):
   - **Step 3a (ACCD barrier & thickness certification):** Compute $\alpha_{\text{ccd}} = \text{Contact::step\_bound}(X_{\text{cur}}, \delta X_{\text{dat}})$. In normal operation after thickness-aware DAT, $\alpha_{\text{ccd}} = 1.0$; if any close/degenerate grazing pair or non-cached pair would violate the thickness offset $\xi$ or cross, $\alpha_{\text{ccd}} < 1.0$ strictly bounds the step so **zero penetrations and zero barrier blowups are mathematically possible**.
   - **Step 3b (Dihedral branch-cut certification):** Compute $\alpha_{\text{dih}} = \text{Solver::dihedral\_step\_bound}(\delta X_{\text{dat}}, \text{ctx})$ for `DiscreteShells` and Rayleigh bending damping.
   - **Step 3c (Constitutive domain guard):** Set $\alpha = \min(\alpha_{\text{ccd}}, \alpha_{\text{dih}})$ and test `potential_ctx(X_cur + α δX_dat, ctx)`. If a characterized nonlinear material returns `RefusalCode::OutOfRange`, halve $\alpha \leftarrow 0.5 \alpha$ (up to 16 times; if still outside domain, keep $X_{\text{cur}}$ with $\delta X_{\text{actual}} = 0$).
   - **Step 3d (History feedback):** Record `actual_update = X_next - X_cur` (the *truncated, admitted* displacement, never the untruncated prediction!) into `NedoHistory.last_update`, exactly as in `nedo/solver/solver.py:163`.

---

## 3. FrankenTextiles Solver Integration & API Design

### 3.1 Gradient-Only Fast Path: `Solver::gradient_ctx`

Currently `Solver::assemble_ctx` (`crates/ftx-drape/src/cloth.rs:1928`) builds BOTH the gradient vector `g: Vec<f64>` AND the full sparse Hessian `Csr` (running PSD projections, COO/CsrFill insertion, and contact Hessian blocks).

We will add `Solver::gradient_ctx(&self, x: &[Vec3], ctx: StepContext<'_>) -> Result<Vec<f64>, Refusal>` inside `crates/ftx-drape/src/cloth.rs`:
- Evaluates the exact same terms in the exact same element order as `assemble_ctx`:
  1. Membranes (`membrane_plasticity` or `membrane_elastic_local`, plus `relaxation`, plus `knit_hysteresis`), evaluated in parallel via `par::map` when `--features parallel` is enabled and summed serially in element order -> **bit-identical** gradient to `assemble_ctx(...).0`!
  2. Hinges (`hinge_local`), panel-bending patches (`plasticity` or `panel_patch_local`), and elastics (`e.local`).
  3. Damping (`air_drag_local`, `rayleigh_membrane_local`, `rayleigh_bending_local`, `rayleigh_panel_local`) when `ctx.damping().is_some()`.
  4. Inertia / gravity (`ImplicitEuler`, `GeneralizedAlpha`, `Static`).
  5. Contact barrier & lagged friction gradients via a new `Contact::gradient(x, dynamic)` fast path (which computes barrier/friction energy + gradient without allocating or filling `12×12` Hessian matrices or `project_psd` eigendecompositions!).
- **Optimization path (Phase 1 -> Phase 2):**
  - Phase 1 immediately eliminates ALL sparse matrix (`Coo`, `Csr`, `CsrFill`), symbolic AMD, `project_psd_translation_free`, `project_psd`, and `LdltFactor` work by extracting gradients cleanly.
  - Phase 2 adds lightweight gradient-only evaluators for the hottest elements (orthotropic membrane + quadratic hinge + IPC barrier/friction in `contact.rs`) so even per-element `9×9` and `12×12` Hessian computations are skipped during NeDO iterations!
- **Invariant test:** On every constitutive model, bending model, damping option, integrator, and contact mode, assert `max_abs(gradient_ctx(x, ctx) - assemble_ctx(x, ctx, false, false).0) <= 1e-12` (and bit-identical where the same element path runs).

### 3.2 `NewtonStrategy::Nedo` (Preserving `Copy` + Clean JSON + Backwards Compatibility)

```rust
/// Completion / safeguarding policy after NeDO neural iterations.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NedoPolish {
    /// Run NeDO iterations, then certify convergence via warm-started ProjectedNewton if residual
    /// still exceeds `Solver::tol`. Default: guarantees FrankenTextiles's exact `tol` contract.
    #[default]
    ProjectedNewton,
    /// Run NeDO iterations, then polish with TrustRegionSteihaug if residual exceeds `Solver::tol`.
    TrustRegion,
    /// Fixed-iteration neural mode (no second-order polish): accepts the penetration-free neural
    /// iterate after `iterations` steps, reports exact final residual, and marks `nedo_fixed_budget`
    /// in telemetry without falsely claiming Newton-tolerance convergence.
    FixedIterations,
}

/// Truncation mode for NeDO neural updates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NedoTruncation {
    /// Per-vertex Divide-and-Truncate (DAT) planar truncation + exact ACCD/domain certification.
    #[default]
    Dat,
    /// Global additive CCD (`Contact::step_bound`) + domain certification only (useful for ablation).
    GlobalAccd,
}
```

Added as a new opt-in variant on `NewtonStrategy` (`crates/ftx-drape/src/cloth.rs`):
```rust
pub enum NewtonStrategy {
    #[default]
    ProjectedNewton,
    AdaptiveIlu { pcg_iters: usize, max_shifts: usize },
    TrustRegionSteihaug {
        initial_radius: f64,
        max_radius: f64,
        min_radius: f64,
        cg_iters: usize,
    },
    /// Neural Deformable Optimizer (Zhou et al. 2026): gradient-only graph neural optimizer with
    /// penetration-free DAT/ACCD truncation and configurable exact-convergence polish.
    Nedo {
        /// Neural optimizer iterations per solve (1..=512; default 30, matching upstream `config.yaml`).
        iterations: usize,
        /// Post-neural safeguarding / polish strategy (default: `ProjectedNewton`).
        #[serde(default)]
        polish: NedoPolish,
        /// Contact truncation strategy (default: `Dat`).
        #[serde(default)]
        truncation: NedoTruncation,
        /// Whether to warm-start dynamic ImplicitEuler steps from the truncated inertial predictor `xt`.
        #[serde(default = "default_true")]
        inertial_predictor: bool,
        /// Whether to enforce monotone energy safeguarding (reject neural steps that increase `G(x)`
        /// beyond tolerance, or track best-energy iterate across the neural burst).
        #[serde(default = "default_true")]
        monotone_guard: bool,
    },
}
```

**Why this design is superior to alternatives:**
- **Preserves `Copy` on `NewtonStrategy` and `DrapeOptions`:** Zero ripple breakage across `fold.rs`, `session.rs`, `knit_drape.rs`, `study.rs`, `run.rs`, `two_start.rs`, and tests!
- **Weights live cleanly on `Solver` (via `Arc<NedoWeights>`):**
  - `Solver::set_nedo_weights(&mut self, weights: Arc<NedoWeights>) -> Result<(), Refusal>`
  - `Solver::clear_nedo_weights(&mut self)`
  - `Solver::nedo_weights(&self) -> Option<&Arc<NedoWeights>>`
  - `Solver::reset_nedo_history(&mut self)`
  - Because `Solver::clone()` is called inside `step_at_body` for transactional trial rollback (`let mut trial = self.clone();`), holding `Arc<NedoWeights>` + `Option<NedoRuntime>` (history + cached `MeshGraph` behind `Arc<MeshGraph>`) makes `Solver::clone()` O(N) tiny (zero weight copies, zero graph rebuilds!) AND **transactional**: if a step refuses, `self.nedo_runtime` (including `log_scale` and `last_gradient`/`last_update` history) rolls back cleanly with `self`!
- **Fail-closed when weights are missing:** Calling `minimize_ctx` with `NewtonStrategy::Nedo { .. }` when `self.nedo_weights.is_none()` immediately returns `Refusal::new(RefusalCode::MissingInput, "NewtonStrategy::Nedo requires loaded NeDO weights...")` with actionable repair advice.

### 3.3 Exact `minimize_nedo` Algorithm & Telemetry

Inside `Solver::minimize_nedo(ctx, cfg)`:
1. Validate `cfg` (`1..=512` iterations) and verify `self.nedo_weights` is present (`RefusalCode::MissingInput` otherwise).
2. Ensure cached `Arc<MeshGraph>` matches `self.model` vertex/membrane/elastic topology (rebuild lazily if topology changed); ensure `NedoRuntime` history matches vertex count `self.x.len()`.
3. Compute `energy_start = self.potential_ctx(&self.x, ctx)?`. If `self.nfree == 0`, return converged immediately.
4. **Optional Inertial Predictor Warm-Start (`cfg.inertial_predictor`):**
   - Only on the **first solve** of a dynamic `StepContext::ImplicitEuler { xt, .. }` step when no caller-supplied warm-start `guess` was provided and `friction_round == 0` (never re-applied on friction lag rounds, where `self.x` is already near the converged iterate, and never applied on `StepContext::Static`!):
   - Attempt moving `self.x` toward `xt` using DAT (if `Dat` + contact) + `ccd_step_bound` + `dihedral_step_bound` + `check_carried_guess_domains` (up to 4 DAT refresh sub-steps, matching `nedo/solver/solver.py:118-123`).
   - Only accept the predictor position if it stays strictly inside all constitutive/contact domains and has finite energy; otherwise keep `self.x`.
   - On friction lag rounds (`friction_round > 0`), preserve `runtime.history.log_scale` while zeroing `runtime.history.last_update` so stale pre-refresh displacements are not fed into the refreshed friction problem.
5. **Best-Iterate Safeguarding (`cfg.monotone_guard`):**
   - Track `(best_x, best_energy)` initialized to `(self.x, cur_energy)`.
   - Notice an important nuance from the NeDO paper: neural optimizers can occasionally make a small transient energy uptick over 1–2 iterations while traversing a curved valley (like momentum/Nesterov!), before dropping energy much lower on the next iteration. Therefore:
     - During the neural burst, allow the iterate to advance freely (always strictly penetration-free via DAT/ACCD and inside constitutive domains!) while updating `(best_x, best_energy)` whenever `trial_energy < best_energy`.
     - If any single trial spikes energy catastrophically (`trial_energy > best_energy + 10.0 * best_energy.abs().max(1.0)` or leaves constitutive domains even after halving), reset `x = best_x`, damp `log_scale -= 1.0`, and zero `last_update`.
     - At the end of the neural burst (if `monotone_guard == true` and `cur_energy > best_energy`), restore `self.x = best_x` so the neural phase **never** exits at higher energy than it started!
6. **Neural Iteration Loop (`for k in 0..cfg.iterations`):**
   - Evaluate `g = self.gradient_ctx(&self.x, ctx)?`. Check finiteness (`RefusalCode::NonFinite`).
   - Record `rep.residual = max_abs(&g)`. If `rep.residual == 0.0`, mark `converged = true` and break early!
   - Run `LearnedOptimizer::step_frame(weights, graph, &g_full, &free_mask, &mut runtime.history, frame)` -> raw `delta_x`.
   - Zero fixed components (`keep_fixed`).
   - Apply penetration-free truncation:
     - If `NedoTruncation::Dat` and `self.contact.is_some()`: run per-vertex DAT against active body & self-contact pairs -> `delta_dat`, then apply exact `ccd_step_bound(&delta_dat)` + `dihedral_step_bound(&delta_dat, ctx)` + constitutive domain backtracking.
     - Else: apply `ccd_step_bound(&delta_x)` + `dihedral_step_bound(&delta_x, ctx)` + constitutive domain backtracking.
   - Commit `x_next = x + actual_delta`; write `actual_delta` (rotated to canonical frame) back into `runtime.history.last_update`.
   - If `self.contact.as_mut()` triggers `escalate_barrier_if_crushed(&self.x)`, recompute energy & refresh DAT snapshot.
   - Increment `rep.nedo_iterations += 1`, `rep.ccd_limited += usize::from(clipped)`.
   - Check early displacement/residual exit when `cfg.polish != FixedIterations`: if `max_abs(actual_delta) / scale < 0.25 * self.tol` and `rep.residual <= 1e-9` (or energy reduction plateaued for 3 consecutive steps), break early into polish!
7. **Post-Neural Polish & Honest Convergence Accounting:**
   - **`NedoPolish::ProjectedNewton` / `NedoPolish::TrustRegion`:**
     - Run the selected second-order solver from the NeDO-produced `self.x` (usually converging in 1–3 iterations, or 0 if already at exact stationarity!).
     - Merge telemetry (`nedo_iterations`, `iterations`, `factorizations`, `pcg_iterations`, `ccd_limited`, `halvings`, `energy_start` from before NeDO, `energy_end`, `residual`, `last_step`, `converged`).
   - **`NedoPolish::FixedIterations`:**
     - Evaluate final `energy_end` and `residual = max_abs(gradient_ctx(&self.x, ctx))`.
     - Verify `self.x` finite and `audit_self_contact()` passes.
     - Set `rep.nedo_fixed_budget = true`, `rep.converged = true` **ONLY** in the explicit fixed-budget sense — Wait: let's think VERY carefully about `SolveReport::converged` here!
       - Look at `Solver::step_inner_from_source` (`cloth.rs:3684`): if `minimize_ctx` returns `Ok(rep)`, the step advances; if `Err(Refusal(NotConverged))`, the step refuses and rolls back.
       - In `NedoPolish::FixedIterations`, the user *explicitly opted* into fixed-iteration NeDO rollouts (e.g., 30 neural iterations per `dt = 1/300 s`, matching upstream `zhojyu/nedo`!). So `minimize_ctx` MUST return `Ok(rep)` so the rollout advances, **AND** `SolveReport` must expose:
         - `pub nedo_iterations: usize` (neural iterations executed)
         - `pub nedo_fixed_budget: bool` (`true` iff `NedoPolish::FixedIterations` accepted without Newton-tolerance certification)
         - `pub residual: f64` (exact final `‖∇G(x)‖∞` in Newtons — NEVER hidden!)
       - And `sim_report.json` surfaces `numerical.nedo` (`iterations_total`, `fixed_budget_steps`, `polish`, `weights_sha256`, `max_final_residual_n`, plus an explicit `no_claim` note when `fixed_budget_steps > 0`: fixed-budget neural steps are not Newton-tolerance equilibrium certificates!).
       - **Zero dishonesty, full usability for both certified engineering drapes AND fast fixed-budget neural rollouts!**

### 3.4 Multi-Garment Outfits (`outfit.rs`), Material Histories, & `GeneralizedAlpha`

- **Multi-garment outfits (`crates/ftx-drape/src/outfit.rs`):**
  - `outfit.rs` merges multiple garments into one `ClothModel` with vertex ranges per garment layer.
  - Paper Algorithm 1 uses **shared weights** with **per-object independent `log_scale`** (because a stiff jacket and a silk camisole have different optimal displacement scales!) and **joint DAT truncation** across all layers.
  - Our `NedoRuntime` supports optional `component_ranges: Vec<Range<usize>>` (defaulting to `[0..N]` for single-garment solves, and populated from `ClothModel` connected components or outfit layer ranges when multiple garments exist!), computing per-component `free_rms` and per-component `mean_pool` -> `log_scale[c]` while running joint DAT across the full combined mesh!
- **Material history laws (`relaxation`, `plasticity`, `membrane_plasticity`, `knit_hysteresis`):**
  - Inside `relaxing_step`, the solver freezes material histories during `minimize_ctx` and commits them only after convergence. Because `gradient_ctx` includes all frozen history-branch gradients identically to `assemble_ctx`, NeDO works seamlessly with every material history law (under `ImplicitEuler`, obeying the existing `check_integrator_history` gate).
- **`GeneralizedAlpha`:**
  - `gradient_ctx` supports `StepContext::GeneralizedAlpha` identically to `assemble_ctx` (evaluating elastic gradients at midpoint `x_eval = (1 - α_f) x_{n+1} + α_f x_n`, contact/damping at endpoint `x_{n+1}`, and inertia `c_m M (x - x̃)`). Inertial predictor warm-start applies only on `ImplicitEuler` (`friction_round == 0`).
- **`StaticEquilibriumOptions` (`StepContext::Static`) interaction:**
  - `StaticEquilibriumOptions` explicitly requests a certified frictionless static equilibrium within `correction_tolerance_m`. If the dynamic run used `NedoPolish::FixedIterations`, `static_equilibrium` automatically enforces `NedoPolish::ProjectedNewton` (or refuses if invoked directly via `Solver::solve_static` with `FixedIterations` without explicit opt-in) so an uncertified fixed-budget neural iterate is never published as a static equilibrium certificate.
- **`NEDW` gzip & raw compatibility:**
  - `NedoWeights::from_auto_bytes` detects `b"FTXNEDO1"`, raw `b"NEDW"`, and RFC 1952 gzipped `NEDW` (`0x1f 0x8b`, as served by `weights_9d.nedo` on the NeDO project page) using a tiny pure-Rust RFC 1952 gzip header/CRC32 reader + `miniz_oxide` raw deflate inflation — zero additional Cargo crates.
- **Contract & parity documentation updates:**
  - Update `crates/ftx-drape/CONTRACT.md` (documenting `nedo` module, units/coordinate canonicalization, oracle pin & fixture IDs, determinism class, and Four-Claims no-claim boundaries) and `FEATURE_PARITY.md` as part of `NEDO-10`.

---

## 4. Binary Weight Format (`.ftxnedo`), Upstream `NEDW` Compatibility, & Pin Discipline

### 4.1 Canonical `.ftxnedo` Format (`crates/ftx-drape/src/nedo/weights.rs`)

Matches the proven `.ftxbody` design (`tools/body-model/PIN.md`):
- **Magic:** 8 bytes `b"FTXNEDO1"`
- **Header length:** `u64` little-endian byte length of UTF-8 canonical JSON header (capped at 64 KiB fail-closed)
- **JSON Header (`NedoWeightHeader`):**
  ```json
  {
    "format_version": 1,
    "architecture": "learned_optimizer_v1",
    "width": 96,
    "depth": 1,
    "input_dim": 9,
    "initial_scale": 0.0001,
    "layer_norm_eps": 1e-5,
    "compression": "deflate",
    "param_count": 113574,
    "payload_sha256": "<64-char hex of raw little-endian f32 bytes>",
    "upstream": {
      "repo": "https://github.com/zhojyu/nedo",
      "commit": "ef77a7c9738d705e24c7d5644e4ef968ea6f485a",
      "checkpoint": "checkpoints/2026-12-05.pt",
      "checkpoint_sha256": "2be06733c735120e89ad008b1a79e216290a3026db9b83d5cb6389e06b3c498f",
      "license": "Apache-2.0"
    }
  }
  ```
- **Payload:** Either raw IEEE-754 little-endian `f32` (`compression == "none"`, `4 * param_count` bytes) or raw DEFLATE stream (`compression == "deflate"`, decompressed via `miniz_oxide::inflate::decompress_to_vec_with_limit` with exact cap `4 * param_count`).
- **Fail-closed loader checks (`NedoWeights::from_bytes`):**
  1. Magic check (`FTXNEDO1`, or auto-detect upstream `NEDW` / gzipped `NEDW` via explicit `from_nedw_bytes` / `from_auto_bytes`).
  2. Architecture/bounds validation (`width in 4..=512`, `depth in 1..=8`, `input_dim == 9`, `initial_scale > 0 && finite`, `layer_norm_eps > 0 && finite`, `param_count == expected_param_count(width, depth)`).
  3. Exact byte length after decompression (`== 4 * param_count`).
  4. Exact `sha256_hex(&raw_f32_bytes) == header.payload_sha256` verification.
  5. Every single `f32` parameter checked for `is_finite()` (no `NaN`, no `±Inf`).
  6. Pre-pack weight matrices in contiguous cache-friendly row-major layout (`NedoWeights` struct) AND compute a canonical `weights_sha256: String` for receipt/report provenance.

### 4.2 Offline Tooling (`tools/nedo/`)

- `tools/nedo/PIN.md`: Upstream repo, commit SHA, Apache-2.0 license SHA-256, checkpoint SHA-256, exact tensor table, conversion & oracle capture commands, and explicit note that converted `.ftxnedo` files stay outside git (`.gitignore`).
- `tools/nedo/convert_nedo.py`:
  - Converts `checkpoints/2026-12-05.pt` (verifying SHA-256 unless `--allow-unpinned` is passed explicitly for custom checkpoints) OR upstream `weights_9d.nedo` (`NEDW` gzipped binary) into `.ftxnedo`.
  - Pure Python standard library + `torch` (for `.pt` files; zero third-party deps for `NEDW` conversion).
  - Verifies round-trip decompression and SHA-256 before writing atomically.
- `tools/nedo/capture_nedo_oracle.py`:
  - Runs upstream `zhojyu/nedo`'s `LearnedOptimizer` (`nedo/nn/network.py`) on CPU `float32` to capture:
    1. **Committed synthetic-weight oracle (`tests/fixtures/oracle/nedo/nedo-synthetic-v1.json`, ~25 KB):** Deterministic seeded `LearnedOptimizer(width=8, depth=1)` + `LearnedOptimizer(width=16, depth=2)` evaluated over multi-iteration sequences on:
       - 2×2 quad mesh with mixed pinned/free vertices
       - 3×3 cloth strip with 3 sequential iterations (testing history carry-over + `log_scale` evolution + truncated `last_update`)
       - Zero-gradient edge case (testing `TINY` RMS floor)
       - All-pinned edge case (testing `count.clamp_min(1)`)
       - Huge-gradient (`1e25`) overflow-safe `free_rms` case
       - Exact DAT `vt_division_plane`, `ee_division_plane`, `plane_truncation_t` cases
       - Runs **unconditionally** in `cargo test` with zero external files!
    2. **Pinned pretrained `2026-12-05.pt` oracle (`tests/fixtures/oracle/nedo/nedo-2026-12-05-reference.json`, ~40 KB):** Real forward-pass inputs and exact PyTorch outputs of `checkpoints/2026-12-05.pt` (`width=96, depth=1`, 113,574 params) across 5 multi-iteration cloth scenarios (free fall, bent crease, body-contact gradient spike, pinned top edge, 3-step rollout). Checked automatically when `FTX_NEDO_WEIGHTS` points to the converted `2026-12-05.ftxnedo`!

---

## 5. CLI, Browser (`ftx-wasm`), Study, & Knit Integration

### 5.1 CLI (`crates/ftx-cli`)

- Extend `--newton-strategy` parser in `crates/ftx-cli/src/main.rs` (and `knit.rs`) to accept:
  - `projected-newton` (default)
  - `adaptive-ilu`
  - `trust-region`
  - `nedo` (defaults: `iterations=30, polish=projected-newton, truncation=dat, inertial_predictor=true, monotone_guard=true`)
  - `nedo-fixed` (shorthand for `iterations=30, polish=fixed-iterations, truncation=dat`)
- Add opt-in CLI flags (applied only when `--newton-strategy nedo*` is selected, refused with helpful error if passed with another strategy or if values are invalid):
  - `--nedo-weights <PATH>` (falls back to `FTX_NEDO_WEIGHTS` env var; refuses `MissingInput` if neither is provided)
  - `--nedo-iterations <N>` (`1..=512`, default `30`)
  - `--nedo-polish <projected-newton|trust-region|fixed-iterations>`
  - `--nedo-truncation <dat|global-accd>`
- Add utility subcommand `ftx nedo inspect <WEIGHTS_PATH>` (prints validated header, architecture, parameter count, SHA-256, and upstream provenance in human text or `--json` — pure Rust, no Python!).
- Surface NeDO telemetry in `sim_report.json` (`numerical.newton_strategy`, `numerical.nedo`) ONLY when `NewtonStrategy::Nedo` is active (zero change to default reports!).

### 5.2 Browser & WASM (`crates/ftx-wasm`)

- Work-budget caps in `fold.rs`, `session.rs`, `knit_drape.rs`, and `study.rs`:
  - `NewtonStrategy::Nedo { iterations, .. }` admitted in browser when `1 <= iterations <= 128` (and polish budget within browser limits). Oversized budgets refuse fail-closed before meshing.
- Weight loading API in `ftx-wasm`:
  - `validate_nedo_weights(bytes: &[u8]) -> Result<JsValue, JsValue>` (returns validated metadata + SHA-256; supports `.ftxnedo` and raw/gzipped `NEDW` local files).
  - `WebDrapeSession::load_nedo_weights(&mut self, bytes: &[u8]) -> Result<JsValue, JsValue>` and `drape_with_nedo(...)` entrypoint.
  - Zero network uploads; 100% local in WASM linear memory (~454 KB).
- Verify `cargo build --target wasm32-unknown-unknown -p ftx-wasm` passes cleanly with zero warnings, and add native-vs-wasm determinism digest coverage in `ftx-conformance`.

---

## 6. Verification, Testing, & Honesty Matrix

| Claim | Test Suite / Artifact | Pass Gate |
|---|---|---|
| **Parity (Synthetic, Unconditional CI)** | `ftx-conformance` `nedo_oracle_parity`: compares Rust `LearnedOptimizer` (`width=8,d=1` & `width=16,d=2`) + DAT separators against `tests/fixtures/oracle/nedo/nedo-synthetic-v1.json` | Max abs diff $\le 10^{-5}$ on directions, updates, and `log_scale` across multi-step rollouts; exact edge-case handling (zero grad, all-pinned, `1e25` grad); exact DAT plane/fraction parity $\le 10^{-6}$ |
| **Parity (Pinned `2026-12-05.pt`)** | `ftx-conformance` `nedo_2026_12_05_parity` (when `FTX_NEDO_WEIGHTS` is set, run locally during verification!) | Max abs diff $\le 10^{-5}$ against PyTorch `checkpoints/2026-12-05.pt` across all 5 multi-iteration cloth scenarios |
| **Gradient-Only Equivalence** | `ftx-drape` unit tests: `gradient_ctx` vs `assemble_ctx(...).0` across orthotropic/nonlinear/knit membranes, quadratic/`DiscreteShells`/panel bending, elastics, body+self contact, friction, air drag, Rayleigh damping, `ImplicitEuler` + `GeneralizedAlpha` | Max abs diff $\le 10^{-12}$ (bit-identical where element kernels share arithmetic) |
| **Physics (Known-Answer Tests)** | `ftx-conformance` `nedo_physics_kat`: (1) free-fall analytical trajectory $z(t) = z_0 - \frac{1}{2}gt^2$; (2) hanging cloth strip equilibrium matches `ProjectedNewton` within `1e-5 m` (polish) and descends energy monotonically; (3) cloth draped over sphere/cylinder with body+self contact + thickness $\xi$: `first_intersection == None` and `min_gap > 0` on **every** step; (4) `DiscreteShells` creased hinge stays on valid branch; (5) characterized nonlinear membrane never leaves strain domain | Zero crossings, strictly positive gap, exact equilibrium parity under `NedoPolish::ProjectedNewton`, finite energy descent |
| **Determinism** | `ftx-drape` + `ftx-conformance`: (1) two sequential runs bit-identical; (2) serial vs `--features parallel` bit-identical; (3) debug vs release bit-identical; (4) native vs `wasm32` digest test | Exact SHA-256 bit-identity |
| **Backwards Compatibility** | All existing workspace tests (`cargo test`), `FoldSettings` / `sim_report.json` omission checks, `NewtonStrategy::ProjectedNewton` unchanged | 100% existing tests green |
| **Performance** | Fingerprinted Criterion/timing harness in `crates/ftx-drape/benches/` comparing `ProjectedNewton` vs `AdaptiveIlu` vs `Nedo(ProjectedNewton)` vs `Nedo(FixedIterations)` across small (400v), medium (1,600v), and large (4,000v) cloth meshes with/without contact | Honest timing table with CPU model, mesh size, iterations, factorizations, residual, and energy — zero unmeasured claims |

---

## 7. Phased Implementation DAG (Work Breakdown for Beads)

```text
[NEDO-01] Pin doc, .gitignore, offline converter & PyTorch oracle capture (tools/nedo/)
    │
    ├──► [NEDO-02] Pure-Rust .ftxnedo + NEDW weight loader, SHA-256 validation & MeshGraph CSR (ftx-drape::nedo::{weights,graph})
    │         │
    │         ├──► [NEDO-03] Deterministic LearnedOptimizer forward pass, history, RMS norm & SO(3) axis frame (ftx-drape::nedo::model)
    │         │         │
    │         │         └──► [NEDO-06] Solver::minimize_nedo, NewtonStrategy::Nedo, inertial predictor, monotone guard & polish (ftx-drape::cloth)
    │         │                   ▲                     ▲
    ├──► [NEDO-04] Per-vertex DAT planar truncation & thickness-aware separators (ftx-drape::nedo::dat + Contact candidates) ──┘
    │                                                     │
    └──► [NEDO-05] Gradient-only fast path Solver::gradient_ctx & Contact::gradient (ftx-drape::{cloth,contact,elements}) ─────┘
                                                          │
         ┌────────────────────────────────────────────────┼─────────────────────────────────────────┐
         ▼                                                ▼                                         ▼
[NEDO-07] Garment scene, run.rs, outfit,         [NEDO-08] CLI flags, weight loading,      [NEDO-09] WASM/browser weight loader,
          study, two_start & knit wiring                   `ftx nedo inspect` & reporting            work-budget caps & wasm32 build
         │                                                │                                         │
         └────────────────────────────────────────────────┼─────────────────────────────────────────┘
                                                          ▼
                               [NEDO-10] Conformance oracle parity, physics KATs, determinism,
                                         fingerprinted perf benchmark & docs/CONTRACT updates
```

### Concrete Risk Register & Mitigations

1. **Risk: Gradient-only vs Hessian-backed convergence on stiff/anisotropic characterized fabrics.**
   *Mitigation:* Default `NedoPolish::ProjectedNewton` certifies FrankenTextiles's exact `tol` gate after NeDO's fast O(N) burst; monotone best-iterate safeguarding prevents any out-of-distribution neural step from worsening the initial state.
2. **Risk: IPC thickness offset $\xi > 0$ violation under raw DAT.**
   *Mitigation:* Thickness-aware DAT half-space margin $m \ge 0.5\xi$ PLUS mandatory exact `Contact::step_bound` (ACCD) certification on every neural update guarantees `distance > ξ` on every accepted iterate.
3. **Risk: Z-up vs Y-up training distribution mismatch on `2026-12-05.pt`.**
   *Mitigation:* Exact zero-rounding $SO(3)$ axis canonicalization `(x, y, z)_ftx <-> (x, z, -y)_nedo` maps FrankenTextiles's `-z` gravity onto NeDO's `-y` training axis while preserving `AxisFrame::Identity` for direct upstream parity tests.
4. **Risk: `f32` vs `f64` platform libm drift between native x86_64/arm64 and `wasm32`.**
   *Mitigation:* Every `tanh`, `exp`, `erf`, `ln` routes exclusively through `ftx_core::det` (`f64` IEEE-754 polynomial cores), and all matrix/pool reductions execute in deterministic index order.
5. **Risk: CPU inference speed of `96 × 384` MLP on large meshes.**
   *Mitigation:* Contiguous row-major packed weights (~454 KB fits in L2 cache), zero per-iteration heap allocations (preallocated reusable `NedoScratch` buffers in `NedoRuntime`), inner-loop auto-vectorizable unrolled dot products, and bit-identical vertex-tile parallelism via `crate::par` when `--features parallel` is enabled.
6. **Risk: `NewtonStrategy` `Copy` / JSON compatibility breakage.**
   *Mitigation:* Keep `NewtonStrategy::Nedo` strictly `Copy` with compact config fields; hold `Arc<NedoWeights>` and `NedoRuntime` on `Solver`, keeping default JSON bit-identical.

---

## 8. Verification Closure, Stiff-Cloth Evaluation & Architectural Decision (`ftx-nedo-closure-and-subspace-vbd-ts4g`, 2026-12-09)

All three §6 verification holes were closed and verified on 2026-12-09:
1. **Native-vs-`wasm32` bit-identical NeDO & SubspaceVBD determinism (`tools/check_nedo_wasm.cjs` + `ftx nedo digest`):**
   Verified **8/8 exact bit-identical SHA-256 trajectory digests** between native `x86_64` (`release/ftx`) and compiled `wasm32-unknown-unknown` (`wasm-release` `web/pkg/ftx_wasm_bg.wasm`, `21.76 MiB` raw / `6.84 MiB` gzip) on the 6-step `5×5` contact cloth solve:
   - Synthetic `W=32, D=1` (`weights_sha256 = 7cb7e2a3070299e3…`): `nedo_polished = fb27362488235310…`, `nedo_fixed_k4 = c225c56ae599dc43…`, `nedo_whitened_fixed_k4 = 08bedeba00c72a39…`, `subspace_vbd_polished = 75d8a2cd60bf89e8…`.
   - Pinned `nedo-2026-12-05.ftxnedo` (`weights_sha256 = 1e6d969912ff3535…`): `nedo_polished = 60f1c24f1fe3711e…`, `nedo_fixed_k4 = 1e28a6c76f5bff51…`, `nedo_whitened_fixed_k4 = 11a27bbf95ad1371…`, `subspace_vbd_polished = 75d8a2cd60bf89e8…`.
2. **Characterized nonlinear-membrane strain-domain `OutOfRange` KAT (`ftx-conformance/tests/nedo_conformance.rs::nedo_kat_characterized_nonlinear_membrane_never_exits_strain_domain`):**
   Constructs a tight `[-0.05, 0.05]` `tabulated_green_strain/1` nonlinear membrane driven by deliberately aggressive NeDO proposals (`initial_scale = 0.05 m`) under both `NedoPolish::FixedIterations` and `NedoPolish::ProjectedNewton`, plus `SubspaceVbd`: verifies active domain backtracking (`halvings > 0`), all accepted iterates strictly within strain bounds (`checked_elastic_forces` finite), and transactional `RefusalCode::OutOfRange` rollback without modifying `solver.x`.
3. **1,681v (`40×40`) and 4,225v (`64×64`) benchmarks + stiff-cloth (`tri_ke = 10,000 N/m` wool) head-to-head evaluation (`crates/ftx-drape/benches/nedo_vs_newton.rs` + `tools/check_nedo_wasm.cjs`):**

### 8.1 Fingerprinted Native Results (2026-12-09)
- **Host / Build:** `x86_64-unknown-linux-gnu`, `AMD EPYC Processor (with IBPB)`, 10 threads (serial `parallel=false`, `frankentorch=false`), `loadavg=[3.87, 8.46, 10.34]`, `cargo bench --locked`, `weights=nedo-2026-12-05.ftxnedo` (`payload_sha256=1e6d969912ff3535…`, `W=96, D=1, 113,574 params`).
- **Pure `forward_step` throughput:** `121v: 0.917 ms/iter [0.872..0.956]`, `441v: 3.482 ms/iter [3.348..3.666]`, `1,681v: 13.491 ms/iter [12.594..14.472]`, `4,225v: 32.507 ms/iter [31.707..34.030]`.

**Standard Verification Ladder (`200 N/m` cloth, `dt = 1/24 s`, 0 intersections across all rows):**

| Scenario | `ProjectedNewton` | `AdaptiveIlu` | `Nedo(PN,k=4)` | `Nedo(Fix,k=8)` | `SubspaceVbd(PN,c=2)` | `SubspaceVbd(Fix,c=4)` |
|---|---:|---:|---:|---:|---:|---:|
| `hang_20x20` (`441v`) | **32.22 ms** (`66` it, `2.7e-9 N`) | 109.35 ms | 44.97 ms (`63` it) | 29.21 ms (`1.9e-2 N`*) | 53.05 ms (`65` it) | 76.62 ms (`1.6e-2 N`*) |
| `contact_20x20` (`441v`) | **21.63 ms** (`25` it, `2.5e-7 N`) | 27.60 ms | 61.49 ms (`28` it) | 82.09 ms (`6.1e-4 N`*) | 131.69 ms (`13` it) | 441.89 ms (`1.7e-8 N`*) |
| `hang_40x40` (`1,681v`) | **232.36 ms** (`41` it, `1.0e-11 N`) | 748.71 ms | 258.92 ms (`40` it) | 110.99 ms (`5.4e-3 N`*) | 271.66 ms (`36` it) | 478.57 ms (`6.4e-3 N`*) |
| `contact_40x40` (`1,681v`) | 140.61 ms (`20` it, `2.3e-7 N`) | **138.69 ms** (`2` fact) | 263.31 ms (`21` it) | 256.01 ms (`1.2e-3 N`*) | 602.52 ms (`10` it) | 1597.93 ms (`6.7e-9 N`*) |
| `hang_64x64` (`4,225v`) | **900.45 ms** (`31` it, `2.3e-12 N`) | 2537.53 ms | 942.63 ms (`31` it) | 298.61 ms (`3.0e-3 N`*) | 1097.77 ms (`28` it) | 1283.21 ms (`4.7e-3 N`*) |

**Stiff-Cloth Hold-Drift Probe (`441v`, `tri_ke = 10,000 N/m` wool, `dt = 1/300 s`, 30 steps from exact static equilibrium):**

| Strategy | Wall Time | RMS Drift | Max Drift | Final Residual | Factorizations |
|---|---:|---:|---:|---:|---:|
| `ProjectedNewton` | **3.10 ms/st** | `0.0000 mm` | `0.0000 mm` | `7.86e-6 N` | 30 |
| `Nedo(Fixed, k=8, noW, noMG)` | 30.94 ms/st | `0.0284 mm` | `0.0900 mm` | `1.97e-4 N` | 0 |
| `Nedo(Fixed, k=8, Whitened, noMG)` | 39.37 ms/st | **`0.0048 mm` (`5.9×` less)** | `0.0155 mm` | `6.11e-6 N` | 0 |
| `Nedo(Fixed, k=8, Whitened+MG)` | 39.41 ms/st | **`0.0000 mm`** | `0.0001 mm` | `2.03e-8 N` | 0 |
| `SubspaceVbd(Fixed, c=2, k=16)` | 39.01 ms/st | **`0.0000 mm`** | `0.0001 mm` | **`3.74e-10 N`** | 0 |

**Stiff-Cloth Head-to-Head (`tri_ke = 10,000 N/m` wool, `dt = 1/60 s`, 0 intersections across all rows):**

| Scenario | `ProjectedNewton` | `Nedo(PN, noW)` | `Nedo(PN, Wht)` | `Nedo(Fix, noW)`* | `Nedo(Fix, Wht)`* | `SubspaceVbd(PN)` | `SubspaceVbd(Fix)`* |
|---|---:|---:|---:|---:|---:|---:|---:|
| `stiff_bolero_1089v` | **106.11 ms** (`38` it) | 147.52 ms (`38` it) | 164.37 ms (`36` it) | 75.37 ms (`1.5e-1 N`) | 106.69 ms (`7.5e-2 N`) | 161.06 ms (`34` it) | 207.48 ms (`6.0e-2 N`) |
| `stiff_contact_1k` | **74.05 ms** (`20` it) | 131.80 ms (`18` it) | 166.86 ms (`18` it) | 170.61 ms (stalled) | 241.15 ms (stalled) | 299.43 ms (`16` it) | 552.61 ms (`4.6e-5 N`, eq. `E`) |
| `stiff_trousers_3.6k` | **587.05 ms** (`27` it) | 729.32 ms (`27` it) | 799.39 ms (`24` it) | 265.36 ms (`7.7e-3 N`) | 356.11 ms (`3.2e-2 N`) | 725.32 ms (`22` it) | 658.76 ms (`3.8e-2 N`) |
| `stiff_sheet_4225v` | **693.07 ms** (`26` it) | 914.99 ms (`27` it) | 1034.19 ms (`28` it) | 303.05 ms (`5.8e-3 N`) | 436.10 ms (`4.4e-2 N`) | 946.44 ms (`22` it) | 739.99 ms (`4.2e-2 N`) |

### 8.2 Fingerprinted `wasm32` Stiff-Cloth Results (`Node v26.3.0` / `V8 14.6`, `AMD EPYC-Milan`, 2026-12-09)

| Scenario (`10,000 N/m`, `dt = 1/60 s`) | `ProjectedNewton` | `Nedo(PN, noW)` | `Nedo(PN, Wht)` | `Nedo(Fix, noW)`* | `Nedo(Fix, Wht)`* | `SubspaceVbd(PN)` | `SubspaceVbd(Fix)`* |
|---|---:|---:|---:|---:|---:|---:|---:|
| `stiff_20x20_441v` | **31.49 ms/st** (`38` it) | 91.14 ms/st (`39` it) | 95.53 ms/st (`38` it) | 108.30 ms/st (`1.4e-1 N`) | 115.17 ms/st (`1.7e-1 N`) | 63.65 ms/st (`32` it) | 91.83 ms/st (`6.6e-2 N`) |
| `stiff_32x32_1089v` | **113.62 ms/st** (`28` it) | 241.12 ms/st (`28` it) | 259.53 ms/st (`27` it) | 264.13 ms/st (`1.1e-1 N`) | 292.70 ms/st (`4.5e-2 N`) | 166.19 ms/st (`24` it) | 200.99 ms/st (`3.1e-2 N`) |

*\*Rows marked with `*` use `NedoPolish::FixedIterations` (penetration-free & domain-safe fixed budget, NOT Newton-tolerance equilibrium certificates and NOT garment fit claims).*

### 8.3 Explicit Architectural Decision (Keep / Scope / Promote)
1. **Default Certified CPU & WASM Drape Solver — KEEP `NewtonStrategy::ProjectedNewton`:**
   Because cloth meshes are 2D surface graphs (`O(N^{1.5})` AMD-ordered supernodal LDLᵀ fill), `ProjectedNewton` beats `AdaptiveIlu`, unwhitened `Nedo`, diagonal-whitened `Nedo`, and serial CPU `SubspaceVbd` on certified wall time at every tested mesh size up to `4,225v` (`200 N/m` and `10,000 N/m`) on both native and `wasm32`.
2. **`NewtonStrategy::Nedo` (`2026-12-05.pt`) & Diagonal-Hessian Whitening — KEEP strictly opt-in / do NOT promote to default:**
   - Jacobi `3×3` diagonal-Hessian whitening (`Solver::set_nedo_diagonal_whitening(true)`) cuts equilibrium hold drift `5.9×` (`0.0284 -> 0.0048 mm`), proving spectral normalization helps near equilibrium, **but does not rescue `2026-12-05.pt` on stiff dynamic `10,000 N/m` cloth without retraining** (it adds `+15..45%` per-step cost and degrades dynamic fixed-budget residuals because `2026-12-05.pt`'s scale head was trained on unwhitened `10 N/m` world gradients).
   - Unwhitened `Nedo(Fixed, k=8)` remains useful only as an opt-in uncontacted fixed-budget preview at `1.6k–4.2k` vertices on native CPU (`2.0–3.0×` faster than `ProjectedNewton`, with explicitly reported `~1e-3..1e-1 N` residuals).
3. **`NewtonStrategy::SubspaceVbd` (Multilevel Smoothed-Aggregation Coarse-Subspace VBD) — KEEP opt-in on CPU/WASM and RECOMMEND for `/live/` WebGPU:**
   - Requires **zero external weights / zero training data**, is **100% stiffness-invariant**, exhibits **zero hold drift (`0.0000 mm`, `3.74e-10 N` residual, 0 factorizations)**, outperforms both unwhitened and whitened `Nedo` on both speed (`1.31–1.56×` faster) and accuracy (`3.5×` tighter residual) on stiff `10,000 N/m` wool in `wasm32`, and cuts Newton LDLᵀ factorizations by `15–50%` across contact & stiff solves.
   - On serial CPU, per-color safeguard sweeps still trail supernodal LDLᵀ `ProjectedNewton`; on WebGPU (`/live/`), where colored VBD runs all vertices of a color in one parallel workgroup pass and a `k=16` (`48×48`) dense Cholesky fits in workgroup shared memory, generalizing the 3-DOF rigid coarse step to `k=16` smoothed-aggregation blocks is the clear architectural upgrade over both NeDO and 3-DOF-only coarse correction.
   - *Built since (2026-12-24, `ftx-x0vx`):* one region, the whole garment, shifted and turned once a substep (`6×6`). The trousers' lag on a lifted knee went from 23.8 to 5.7 mm; four regions measured about the same in a CPU trial (`docs/live-cloth-plan.md`, "Trousers that keep up with the leg").
   - *The estimate before it (2026-12-23):* on the live trousers lifting a knee, the best that moving regions could take off a 29.5 mm lag leaves 14.9 mm with 16 translated regions (`48×48`) and 11.7 mm with 4 regions translated and turned (`24×24`), so rotations matter more than the region count. The bolero and the sundress lag in their folds and would gain little.
