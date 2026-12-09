# ftx-core contract

**Purpose.** Foundations shared by every crate: deterministic elementary functions, the exact 3D
orientation predicate, vectors and 3×3 matrices, minimum-norm least squares, the numpy/Python semantics the reference's numbers and messages
depend on, insertion-ordered Python JSON (`pyjson::PyJson`), export/trace stroke and ASCII text helpers (`text`), GEOS-compatible polygon pole of inaccessibility (`pole`), chord-relative edge curves, polyline and polygon helpers, refusals and run receipts. No domain
logic (no pieces, seams, bodies or garments).

`aruco` supplies shared, immutable row-major marker bits for printable references and image
detection. The existing OpenCV 4.13.0 capture (`calibration_sheets.json`) pins all 27 names/aliases,
bit widths and retained prefixes: 50 codes for the 4x4 family, 28 for each other family. Lookup
does not provide a complete upstream dictionary. Bits are dimensionless, 1 means white, and
integer ordering is target-independent. No rendering, detection, I/O or camera-accuracy claim
belongs to this data module; the existing trace provider tests retain the independent oracle.

**Units and frames.** Pattern geometry: millimetres, 2D, x right, y up, loops counter-clockwise.
Body and drape geometry: metres, 3D, z up. Nothing here converts between them.

**Invariants.**
- Curves: `[t, h]` control points are relative to the chord (`docs/spec/01` §4.1). Sample counts are part
  of the contract: `EDGE_DENSE` 200, `OUTLINE_DENSE` 60, `MEASURE_DENSE` 120, `TRANSFER_DENSE` 60.
- Helpers follow `docs/spec/01` §5 exactly, including clamping, repeated-abscissa and half-open rules.
- Library code does not print or read the clock. It panics only on documented caller-contract violations
  (`# Panics`: an empty polyline, mismatched slice lengths, a non-finite point given to `orient3d`),
  never on the values in a document.
- `exact::orient3d` returns the exact sign of the orientation determinant (Shewchuk's stage-A filter,
  then expansion arithmetic), lifted from frankensim `e76c9421` (`fs-ivl` predicates and expansions,
  `fs-math` error-free transformations). Exact while coordinate differences and their cubes stay in the
  normal f64 range; checked against an i128 oracle on 4,000 lattice quadruples (many exactly coplanar).
- `exact::circle_diameter_margin` reuses those expansions for the exact sign and rounded magnitude of
  `(2R)^2 - |b-a|^2` before near-diameter cancellation. Nonzero source inputs outside `[2^-300,2^300]`
  refuse the helper's certified normal-arithmetic domain. Direct integer-numerator, impossible-radius
  and exact-semicircle controls cover the circular-arc import boundary.
- `exact::orient2d_triangle_centroid` determines which side of a line contains a triangle's
  mathematical centroid without rounding a divided coordinate. It sums exact corner determinants
  in the existing normal-arithmetic domain. A shared diagonal boundary, one-ULP perturbations and
  2,000 independent integer-oracle cases cover regional whole-triangle material selection.

**Determinism class.** Bit-identical across targets. The elementary functions use only correctly rounded
IEEE operations (lifted from frankensim `fs-math/src/{det.rs,dd.rs,eft.rs}`, unchanged bodies; `det::cbrt`
uses an IEEE bit-level seed with exact power-of-two scaling and three Halley steps matching
`fs_math::det::cbrt`; trig refuses |x| > 2²⁰ with NaN instead of Payne–Hanek reduction). Sums run in fixed
orders (numpy's pairwise order for totals). Checked: frankensim's 25,000-sample golden hash and the
fixtures below pass on aarch64-apple, x86-64-linux and wasm32-wasip1 (Node WASI).

`raster::TargetRaster` is a zero-dependency POD carrying straight sRGB pixels, explicit `[0, 1]` foreground
`alpha_weight`, and `source_sha256` across the `ftx-trace` → `ftx-pattern`/`ftx-drape` seam without leaking
image decoders into numerical crates. `sparse::{SparseCoo, SparseCsr}` provides deterministic canonical CSR
assembly and an SPD-only linear solver (exact dense LDLᵀ for `n <= 256`, Jacobi-PCG for larger SPD
Laplacians) shared by `ftx-pattern` (AutoKnit harmonic time fields) and lightweight callers; indefinite
supernodal KKT LDLᵀ, fixed-pattern `CsrFill`, parallel front scheduling, and BSR/ILU/PMINRES remain owned by
`ftx-drape::sparse` with lossless CSR conversion (`Csr::from(&SparseCsr)` / `Csr::to_core_sparse`).
`receipt::canonical_json_sha256` hashes `Serialize` values with
`BTreeMap`-ordered keys and `-0.0 → 0.0` normalization, refusing non-finite values fail-closed. `RefusalCode`
includes five process-generic variants (`unqualified_process`, `opaque_proprietary_target`,
`machine_state_infeasible`, `material_process_hazard`, `verification_mismatch`).

**Parity with the reference.** Bit-exact with numpy 2.5.4 for `linspace`, `cumsum`, `sum`, `interp`,
segment norms and quadratic/linear Bézier samples. Cubic Bézier samples use a correctly rounded x³ where
numpy calls the platform `pow` (≤ 1 ULP apart; numpy itself differs between platforms there). Areas and
least-squares tangents agree to ~1e-15 relative (numpy uses BLAS/LAPACK orders we cannot reproduce).

**Fixtures.** `docs/spec/01` §14.2 F1–F6 (values from the Python reference), as unit tests in `curve.rs`
and `polyline.rs`; oracle capture into `ftx-conformance` follows with FTX-02.

**Error model.** `CurveError` carries the reference's message text (`zero-length chord`, `quad curve
needs 1 control points`, `unknown curve type 'spline'`). `Refusal` = stable `RefusalCode` + message +
ranked repairs, serialisable. Functions that cannot fail on valid input return plain values; NaN in, NaN
out, and callers refuse non-finite values with `Refusal::finite`.

**No claims.** `repr_str` escapes control, separator, format and private-use characters but not
unassigned code points (needs Unicode tables). `ulp_distance` is meaningful for finite values of the same
sign. Receipts identify bytes, not meaning: two semantically equal JSON files with different formatting
have different digests.
