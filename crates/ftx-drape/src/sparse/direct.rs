//! Provenance: lifted from frankensim `crates/fs-sparse/src/direct.rs` at commit
//! `93fc9b26f618bea6ebac6534f1d33c715d8a1c92` (same author, MIT + OpenAI/Anthropic rider). Changes:
//! import paths, and [`SymbolicLdlt::analyze_with_permutation`] so the cloth solver can order the
//! vertex graph and expand it to three DOFs per vertex (5–9× faster analysis, same fill); the panel
//! block's Schur updates deferred until the fully-summed columns are done; slice kernels the compiler
//! vectorizes and an upper triangle mirrored only when the full pivot search needs it (factorization
//! 2.9×, solve 1.3× faster on a 10,800-DOF cloth system; every result bit-identical, positive definite
//! or shifted indefinite with 2×2 and delayed pivots); and a backward solve that sums each column's
//! panel rows first, by four partial sums ([`dot4`]), instead of one serial chain from the diagonal
//! (solve 2.1× faster again; different rounding, the same on every target); and, with the crate's
//! `parallel` feature, independent assembly subtrees factored as tasks, a large front's panel
//! columns updated at once, and the solves' large subtrees run as tasks too (each front's and each
//! solve step's arithmetic unchanged, so bit-identical to the serial pass, refusals and statistics
//! included); and the minimum-degree ordering without its stale heap entries and recounts, the symbolic
//! analysis once per vertex instead of per coordinate, and 1×1 pivots applied in register tiles, a block
//! of them at a time in the fully-summed columns too (on a 32,448-DOF cloth system: ordering 3.6×,
//! analysis 3.3×, factorization 1.1× faster on one thread and 1.3× on six; the same permutation,
//! supernodes and bits). The original module documentation follows.
//!
//! Sparse symmetric direct factorization: supernodal multifrontal LDLᵀ with
//! AMD fill-reducing ordering, restricted (within-supernode) 1×1/2×2
//! threshold pivoting, and Sylvester inertia (bead
//! frankensim-fsim-sparse-direct-4a38j, musical-acoustics program).
//!
//! WHY THIS EXISTS — shift-invert modal analysis factors (K − σM), which is
//! symmetric INDEFINITE for interior shifts, and the inertia of D is exactly
//! the eigenvalue count below σ that spectrum-slicing certification needs
//! (Sylvester's law). Cholesky alone cannot serve that consumer; iterative
//! solvers cannot produce inertia at all.
//!
//! DESIGN — three explicit stages with separate cost models:
//! 1. [`amd_order`]: approximate-minimum-degree ordering (Amestoy–Davis–Duff
//!    quotient-graph algorithm; v1 without supervariable merging — an
//!    ordering-QUALITY boundary, never a correctness one).
//! 2. [`SymbolicLdlt::analyze`]: elimination tree, postorder, per-column L
//!    structure, and fundamental supernodes (exact structure-match test, so
//!    within-supernode column exchanges provably preserve the symbolic
//!    factorization). Reusable across every matrix with the SAME pattern —
//!    each shift σ in (K − σM) refactors numerically but never re-analyzes.
//! 3. [`SymbolicLdlt::factor`]: multifrontal numeric factorization. Each
//!    supernode assembles a dense frontal matrix (original entries plus
//!    children's Schur updates), factors its fully-summed block with
//!    threshold pivoting restricted to that block (Duff–Reid growth test,
//!    1×1 and symmetric 2×2 pivots), and passes the Schur complement to its
//!    assembly-tree parent.
//!
//! DELAYED PIVOTS make restricted pivoting complete: a fully-summed column
//! with no acceptable pivot migrates inside the update matrix to its parent
//! front, where more of the matrix has accumulated and 2×2 partners exist
//! (the MA57/MUMPS mechanism). Width-1 supernodes with exactly zero
//! diagonals — e.g. (K − σM) at a shift that zeroes the diagonal — factor
//! correctly this way. Only a column that remains unpivotable at a ROOT
//! front refuses with a named error instead of perturbing: a perturbed
//! factorization would silently corrupt the inertia count that downstream
//! certification treats as authority (refusal-not-clamp, workspace law).
//!
//! Determinism: every stage is sequential with index-ordered tie-breaking —
//! repeat factorization of the same matrix is bitwise identical (tested). The
//! `parallel` feature only changes which thread computes a front, never its
//! operations or their order.

use std::cell::RefCell;
use std::sync::Arc;

use super::{Csr, CsrPattern};

/// Fill-reducing ordering strategy for [`SymbolicLdlt::analyze`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectOrdering {
    /// Identity permutation — the fill-comparison baseline and the debug aid.
    Natural,
    /// Approximate minimum degree ([`amd_order`]). The default.
    Amd,
}

/// Options for the numeric factorization stage.
#[derive(Debug, Clone, Copy)]
pub struct LdltOptions {
    /// Relative pivot threshold `u` in (0, 0.5] (Duff–Reid). A 1×1 pivot
    /// `a_kk` is accepted only when `|a_kk| ≥ u·γ_k` (γ_k = largest
    /// off-diagonal magnitude in the candidate column within the front); a
    /// 2×2 pivot must bound the multiplier growth by `1/u`. Larger `u` is
    /// more stable, smaller `u` accepts more pivots. Default `0.01`.
    pub pivot_threshold: f64,
    /// Permit symmetric 2×2 pivots (required for saddle-point/zero-diagonal
    /// indefinite matrices). Default `true`; disabling exists so tests can
    /// prove the 2×2 path is load-bearing.
    pub allow_2x2: bool,
    /// Relative zero-pivot floor: a pivot (or 2×2 block determinant, squared
    /// scale) below `zero_pivot_rel · max|A|` (resp. its square) refuses as
    /// numerically singular. Default `256·ε ≈ 5.7e-14`.
    pub zero_pivot_rel: f64,
}

impl Default for LdltOptions {
    fn default() -> LdltOptions {
        LdltOptions {
            pivot_threshold: 0.01,
            allow_2x2: true,
            zero_pivot_rel: 256.0 * f64::EPSILON,
        }
    }
}

/// Sylvester inertia of the factored matrix: eigenvalue sign counts of D
/// (equal to those of A by Sylvester's law of inertia). `zero` is always 0
/// here — a numerically singular pivot refuses instead of recording a zero
/// eigenvalue claim.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Inertia {
    /// Number of positive eigenvalues.
    pub positive: usize,
    /// Number of negative eigenvalues.
    pub negative: usize,
}

/// Work/memory/pivot accounting for one numeric factorization.
#[derive(Debug, Clone, Copy)]
pub struct FactorStats {
    /// Matrix dimension.
    pub n: usize,
    /// Stored nonzeros of the input matrix (both triangles as given).
    pub nnz_a: usize,
    /// Nonzeros of L including the unit diagonal.
    pub nnz_l: usize,
    /// `nnz_l / nnz_a` (1.0 when `nnz_a` is 0).
    pub fill_ratio: f64,
    /// Approximate floating-point operation count of the numeric phase.
    pub flops: u64,
    /// Peak bytes of live frontal + update-matrix storage when the fronts are factored one at a time
    /// in supernode order. With the `parallel` feature the same figure is reported (it is replayed in
    /// that order, so it does not depend on the thread count), but several fronts, and each subtree
    /// task's scatter map, are live at once, so the real peak is higher.
    pub peak_front_bytes: usize,
    /// Number of supernodes.
    pub supernodes: usize,
    /// Count of 1×1 pivots taken.
    pub pivots_1x1: usize,
    /// Count of 2×2 pivots taken.
    pub pivots_2x2: usize,
    /// Column-delay events: a fully-summed column with no acceptable pivot
    /// migrated to its parent front and was eliminated there (a column
    /// delayed through several ancestors counts once per hop).
    pub pivots_delayed: usize,
    /// Largest frontal matrix dimension encountered (delays widen ancestor
    /// fronts, so this can exceed the symbolic prediction).
    pub max_front_dim: usize,
}

/// Typed refusals of the direct-factorization stages. Display strings carry
/// stable `FS-SPARSE-DIRECT-*` codes for log matching.
#[derive(Debug, Clone, PartialEq)]
pub enum LdltError {
    /// The matrix is not square.
    NotSquare {
        /// Rows of the offending matrix.
        nrows: usize,
        /// Columns of the offending matrix.
        ncols: usize,
    },
    /// The sparsity pattern is not structurally symmetric; `(row, col)` is a
    /// witness entry whose mirror is absent.
    StructurallyAsymmetric {
        /// Witness row.
        row: usize,
        /// Witness column.
        col: usize,
    },
    /// A stored value is NaN or infinite. Non-finite input would contaminate
    /// every downstream claim, so it fails closed here.
    NonFiniteEntry {
        /// Row of the non-finite entry.
        row: usize,
        /// Column of the non-finite entry.
        col: usize,
    },
    /// `factor` was called with a matrix whose pattern differs from the one
    /// this symbolic analysis was computed for.
    PatternMismatch,
    /// Invalid [`LdltOptions`] field (threshold outside (0, 0.5], or a
    /// non-positive zero-pivot floor).
    InvalidOptions {
        /// Name of the offending option field.
        field: &'static str,
    },
    /// No acceptable 1×1 or 2×2 pivot exists in a ROOT front's fully-summed
    /// block after delayed-pivot migration: the matrix is numerically
    /// singular (or beyond the threshold's reach). The factorization
    /// REFUSES rather than perturbs.
    PivotBreakdown {
        /// Column in the ORIGINAL index space where elimination stopped.
        orig_col: usize,
        /// The same column in elimination (permuted) order.
        permuted_col: usize,
        /// Best candidate pivot magnitude seen in the block.
        best_abs: f64,
        /// The magnitude the threshold test demanded.
        required: f64,
        /// Whether 2×2 pivots were permitted during the search.
        two_by_two_enabled: bool,
    },
}

impl core::fmt::Display for LdltError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            LdltError::NotSquare { nrows, ncols } => {
                write!(f, "FS-SPARSE-DIRECT-NOT-SQUARE: {nrows}x{ncols} matrix")
            }
            LdltError::StructurallyAsymmetric { row, col } => write!(
                f,
                "FS-SPARSE-DIRECT-ASYMMETRIC-PATTERN: entry ({row},{col}) has no stored mirror"
            ),
            LdltError::NonFiniteEntry { row, col } => write!(
                f,
                "FS-SPARSE-DIRECT-NON-FINITE: entry ({row},{col}) is NaN or infinite"
            ),
            LdltError::PatternMismatch => write!(
                f,
                "FS-SPARSE-DIRECT-PATTERN-MISMATCH: matrix pattern differs from the analyzed one"
            ),
            LdltError::InvalidOptions { field } => {
                write!(f, "FS-SPARSE-DIRECT-INVALID-OPTIONS: {field}")
            }
            LdltError::PivotBreakdown {
                orig_col,
                permuted_col,
                best_abs,
                required,
                two_by_two_enabled,
            } => write!(
                f,
                "FS-SPARSE-DIRECT-PIVOT-BREAKDOWN: no acceptable pivot at original column \
                 {orig_col} (elimination position {permuted_col}); best |candidate| {best_abs:.3e} \
                 < required {required:.3e}; 2x2 pivots {}",
                if *two_by_two_enabled {
                    "enabled"
                } else {
                    "disabled"
                }
            ),
        }
    }
}

impl std::error::Error for LdltError {}

// ---------------------------------------------------------------------------
// AMD ordering
// ---------------------------------------------------------------------------

/// Approximate minimum degree ordering (Amestoy–Davis–Duff) on the symmetric
/// pattern of `a` (the pattern is symmetrized internally; values are
/// ignored). Returns `perm` with `perm[k]` = the original index eliminated
/// k-th. Deterministic: minimum approximate degree with smallest-index
/// tie-breaking.
///
/// v1 boundary: no supervariable (indistinguishable-node) merging and no
/// dense-row special case — both affect ordering quality and speed on some
/// graphs, never correctness. Panics on a non-square matrix (programmer
/// error; [`SymbolicLdlt::analyze`] refuses with a typed error first).
#[must_use]
#[allow(clippy::needless_range_loop)] // index-parallel arrays throughout
pub fn amd_order(a: &Csr) -> Vec<usize> {
    assert_eq!(a.nrows(), a.ncols(), "amd_order: matrix must be square");
    let n = a.nrows();
    if n == 0 {
        return Vec::new();
    }
    // Symmetrized adjacency without the diagonal.
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    for r in 0..n {
        let (cols, _) = a.row(r);
        for &c in cols {
            if c != r {
                adj[r].push(c);
            }
        }
    }
    for r in 0..n {
        let (cols, _) = a.row(r);
        for &c in cols {
            if c != r && !a_contains(a, c, r) {
                adj[c].push(r);
            }
        }
    }
    amd_symmetric_graph(adj)
}

/// The cloth solver already has an undirected vertex graph. It needs no
/// numerical matrix to order it. Repeated neighbours and loops are allowed.
#[allow(clippy::too_many_lines)]
pub(crate) fn amd_symmetric_graph(mut adj: Vec<Vec<usize>>) -> Vec<usize> {
    let n = adj.len();
    for (i, l) in adj.iter_mut().enumerate() {
        l.retain(|&v| v != i);
        l.sort_unstable();
        l.dedup();
    }

    // Quotient graph state. Element ids reuse the pivot variable's id.
    let mut elems_of: Vec<Vec<usize>> = vec![Vec::new(); n]; // elements adjacent to variable
    let mut elem_vars: Vec<Vec<usize>> = vec![Vec::new(); n]; // element -> boundary variables
    let mut elem_alive = vec![false; n];
    let mut var_alive = vec![true; n];

    // The degrees as the leaves of a tournament tree: node `t` holds the least of `2t` and `2t + 1`, so
    // a walk from the root that prefers the left child finds the lowest index of least degree.
    let leaves = n.next_power_of_two();
    let mut least = vec![usize::MAX; 2 * leaves];
    for (slot, l) in least[leaves..].iter_mut().zip(&adj) {
        *slot = l.len();
    }
    for t in (1..leaves).rev() {
        least[t] = least[2 * t].min(least[2 * t + 1]);
    }
    let set_degree = |least: &mut [usize], i: usize, d: usize| {
        let mut t = leaves + i;
        least[t] = d;
        while t > 1 {
            t /= 2;
            let m = least[2 * t].min(least[2 * t + 1]);
            if least[t] == m {
                break;
            }
            least[t] = m;
        }
    };

    let mut perm = Vec::with_capacity(n);
    let mut marked = vec![usize::MAX; n]; // stamp array for Lp membership
    let mut w_stamp = vec![usize::MAX; n]; // stamp array for |Le \ Lp| counters
    let mut w_val = vec![0usize; n];

    for step in 0..n {
        let mut t = 1;
        while t < leaves {
            let left = 2 * t;
            t = if least[left] == least[t] {
                left
            } else {
                left + 1
            };
        }
        let p = t - leaves;
        set_degree(&mut least, p, usize::MAX);
        var_alive[p] = false;
        perm.push(p);

        // Lp = (adj[p] ∪ ⋃_{e ∈ E_p} Le) \ {p}, live variables only, in no particular order: degrees
        // count members and ties go to the lowest index, so its order decides nothing.
        let mut lp: Vec<usize> = Vec::new();
        marked[p] = step;
        for &v in &adj[p] {
            if var_alive[v] && marked[v] != step {
                marked[v] = step;
                lp.push(v);
            }
        }
        for e in std::mem::take(&mut elems_of[p]) {
            if elem_alive[e] {
                for v in std::mem::take(&mut elem_vars[e]) {
                    if marked[v] != step {
                        debug_assert!(var_alive[v], "a live element holds only live variables");
                        marked[v] = step;
                        lp.push(v);
                    }
                }
                elem_alive[e] = false; // absorbed into the new element p
            }
        }

        // |Le \ Lp| for every live element touching Lp, via the classic
        // decrement pass (i ∈ E_e ∩ Lp ⇔ e ∈ E_i for i ∈ Lp). Every variable of a live element is
        // live, because eliminating one absorbs all its elements: |Le| is the list's length.
        for &i in &lp {
            for &e in &elems_of[i] {
                if elem_alive[e] {
                    if w_stamp[e] != step {
                        w_stamp[e] = step;
                        w_val[e] = elem_vars[e].len();
                    }
                    w_val[e] -= 1;
                }
            }
        }

        let remaining = n - step - 1;
        for &i in &lp {
            // Prune variable adjacency: members of Lp now reach i through
            // element p; dead variables drop.
            adj[i].retain(|&v| var_alive[v] && marked[v] != step);
            // Approximate external degree (ADD bound). An element inside Lp (nothing left outside) is
            // absorbed: every variable that lists it is in Lp and drops it here.
            let mut d = adj[i].len() + (lp.len() - 1);
            elems_of[i].retain(|&e| {
                let outside = if elem_alive[e] { w_val[e] } else { 0 };
                d += outside;
                outside > 0
            });
            elems_of[i].push(p);
            set_degree(&mut least, i, d.min(remaining));
        }
        elem_vars[p] = lp;
        elem_alive[p] = true;
    }
    perm
}

fn a_contains(a: &Csr, r: usize, c: usize) -> bool {
    let (cols, _) = a.row(r);
    cols.binary_search(&c).is_ok()
}

// ---------------------------------------------------------------------------
// Symbolic analysis
// ---------------------------------------------------------------------------

const NONE: usize = usize::MAX;

#[derive(Debug, Clone)]
struct SnodeSym {
    /// First column (elimination order) of this supernode.
    col_start: usize,
    /// Number of columns.
    width: usize,
    /// Below-block row structure (elimination-order ids, ascending) — shared
    /// by every column of the supernode (exact-match certified).
    panel: Vec<usize>,
    /// Assembly-tree parent supernode, or `NONE`.
    parent: usize,
    /// Children supernodes (ascending).
    children: Vec<usize>,
}

/// Reusable symbolic factorization of a symmetric sparsity pattern:
/// permutation, elimination tree, supernode partition, and L structure.
/// One `analyze` serves every numeric [`SymbolicLdlt::factor`] with the
/// same pattern — the shift ladder (K − σᵢM) analyzes once and factors per
/// shift.
#[derive(Debug, Clone)]
pub struct SymbolicLdlt {
    n: usize,
    /// `perm[k]` = original index eliminated k-th (AMD ∘ etree postorder).
    perm: Vec<usize>,
    /// Inverse of `perm`.
    iperm: Vec<usize>,
    snodes: Vec<SnodeSym>,
    /// nnz(L) including the unit diagonal.
    nnz_l: usize,
    /// Exact pattern the analysis was computed for (mismatch guard).
    pattern: Arc<CsrPattern>,
}

impl SymbolicLdlt {
    /// Analyze the symmetric pattern of `a`: validate squareness and
    /// structural symmetry, order (AMD or natural), build the elimination
    /// tree and its postorder, compute per-column L structures, and certify
    /// fundamental supernodes by EXACT structure comparison.
    pub fn analyze(a: &Csr, ordering: DirectOrdering) -> Result<SymbolicLdlt, LdltError> {
        if a.nrows() != a.ncols() {
            return Err(LdltError::NotSquare {
                nrows: a.nrows(),
                ncols: a.ncols(),
            });
        }
        let base_perm = match ordering {
            DirectOrdering::Natural => (0..a.nrows()).collect::<Vec<usize>>(),
            DirectOrdering::Amd => amd_order(a),
        };
        Self::analyze_with_permutation(a, base_perm)
    }

    /// [`SymbolicLdlt::analyze`] with a caller-supplied fill-reducing permutation (`perm[k]` = the
    /// original index eliminated k-th). The elimination-tree postorder is still applied on top.
    ///
    /// # Errors
    /// As [`SymbolicLdlt::analyze`].
    ///
    /// # Panics
    /// If `perm` is not a permutation of `0..n`.
    pub fn analyze_with_permutation(
        a: &Csr,
        base_perm: Vec<usize>,
    ) -> Result<SymbolicLdlt, LdltError> {
        if a.nrows() != a.ncols() {
            return Err(LdltError::NotSquare {
                nrows: a.nrows(),
                ncols: a.ncols(),
            });
        }
        let n = a.nrows();
        // Rows arrive in order, so each mirror search continues where the
        // previous one stopped. Preserve the first missing (row, column).
        let mut next = vec![0; n];
        for r in 0..n {
            let (cols, _) = a.row(r);
            for &c in cols {
                let mirror = a.pattern().columns(c);
                let k = &mut next[c];
                while *k < mirror.len() && mirror[*k] < r {
                    *k += 1;
                }
                if mirror.get(*k) != Some(&r) {
                    return Err(LdltError::StructurallyAsymmetric { row: r, col: c });
                }
                *k += 1;
            }
        }
        assert_eq!(
            base_perm.len(),
            n,
            "permutation length must equal the matrix dimension"
        );
        let mut base_iperm = vec![usize::MAX; n];
        for (k, &o) in base_perm.iter().enumerate() {
            assert!(
                o < n && base_iperm[o] == usize::MAX,
                "not a permutation: index {o}"
            );
            base_iperm[o] = k;
        }
        // Runs of consecutive columns with one and the same row pattern, such as a vertex's coordinates.
        // Every other column of L holds all of a run's rows or none, and inside a run each column's
        // parent is the next, so the tree, its postorder and the structures are found once per run:
        // they expand to exactly what the single columns give.
        let mut runs: Vec<(usize, usize)> = Vec::new(); // first column and width, in elimination order
        for k in 0..n {
            let same = k > 0 && {
                let (r, before) = (base_perm[k], base_perm[k - 1]);
                a.row(r).0 == a.row(before).0 && a_contains(a, before, r)
            };
            match runs.last_mut() {
                Some((_, width)) if same => *width += 1,
                _ => runs.push((k, 1)),
            }
        }
        let mut run_of = vec![0usize; n]; // original index -> run
        for (g, &(first, width)) in runs.iter().enumerate() {
            for &o in &base_perm[first..first + width] {
                run_of[o] = g;
            }
        }
        let row_of = |&(first, _): &(usize, usize)| a.row(base_perm[first]).0;
        // Lower-triangular adjacency in base elimination order.
        let ladj = build_lower_adj(runs.iter().map(row_of), &run_of);
        let post = postorder(&etree(&ladj));
        // Compose: final elimination order. `start[g]` is the first column of its g-th run.
        let mut perm: Vec<usize> = Vec::with_capacity(n);
        let mut start: Vec<usize> = Vec::with_capacity(runs.len() + 1);
        for (g, &before) in post.iter().enumerate() {
            let (first, width) = runs[before];
            start.push(perm.len());
            for &o in &base_perm[first..first + width] {
                run_of[o] = g;
                perm.push(o);
            }
        }
        start.push(n);
        let mut iperm = vec![0usize; n];
        for (k, &o) in perm.iter().enumerate() {
            iperm[o] = k;
        }
        let ladj = build_lower_adj(post.iter().map(|&g| row_of(&runs[g])), &run_of);
        let parent = etree(&ladj); // relabeled tree, recomputed for simplicity
        let structs = col_structs(&ladj, &parent);

        // Fundamental supernodes, certified by exact structure match:
        // run g may join run g+1's supernode iff struct(g) = {g+1} ∪ struct(g+1).
        let mut snodes: Vec<SnodeSym> = Vec::new();
        let mut snode_of = vec![NONE; runs.len()];
        let mut last_run: Vec<usize> = Vec::new();
        let mut nnz_l = 0usize;
        let mut g = 0usize;
        while g < runs.len() {
            let first = g;
            while g + 1 < runs.len()
                && parent[g] == g + 1
                && structs[g].len() == structs[g + 1].len() + 1
                && structs[g].first() == Some(&(g + 1))
                && structs[g][1..] == structs[g + 1][..]
            {
                g += 1;
            }
            let width = start[g + 1] - start[first];
            let panel: Vec<usize> = structs[g]
                .iter()
                .flat_map(|&h| start[h]..start[h + 1])
                .collect();
            nnz_l += width * (width + 1) / 2 + width * panel.len();
            snode_of[first..=g].fill(snodes.len());
            last_run.push(g);
            snodes.push(SnodeSym {
                col_start: start[first],
                width,
                panel,
                parent: NONE,
                children: Vec::new(),
            });
            g += 1;
        }
        for (id, &last) in last_run.iter().enumerate() {
            let p = parent[last];
            if p != NONE {
                let ps = snode_of[p];
                snodes[id].parent = ps;
                snodes[ps].children.push(id);
            }
        }
        Ok(SymbolicLdlt {
            n,
            perm,
            iperm,
            snodes,
            nnz_l,
            pattern: Arc::clone(a.pattern()),
        })
    }

    /// Dimension of the analyzed pattern.
    #[must_use]
    pub fn n(&self) -> usize {
        self.n
    }

    /// nnz(L) including the unit diagonal (a pure function of the pattern
    /// and ordering — available before any numeric work, so callers can
    /// budget memory).
    #[must_use]
    pub fn nnz_l(&self) -> usize {
        self.nnz_l
    }

    /// Number of supernodes.
    #[must_use]
    pub fn supernode_count(&self) -> usize {
        self.snodes.len()
    }

    /// The elimination permutation (`perm[k]` = original index eliminated
    /// k-th).
    #[must_use]
    pub fn permutation(&self) -> &[usize] {
        &self.perm
    }

    /// Numeric multifrontal factorization of `a` (which must carry exactly
    /// the analyzed pattern) as P·A·Pᵀ = L·D·Lᵀ with unit-lower L and D of
    /// 1×1/2×2 blocks. Refuses (never perturbs) on pivot breakdown.
    #[allow(clippy::too_many_lines)] // one coherent numeric pipeline; splitting obscures the data flow
    pub fn factor(&self, a: &Csr, opts: &LdltOptions) -> Result<LdltFactor, LdltError> {
        #[cfg(feature = "frankentorch")]
        crate::nedo::ft_facade::ensure_pool_configured();
        // NaN thresholds fail the finiteness test, so both gates fail closed.
        if !opts.pivot_threshold.is_finite()
            || opts.pivot_threshold <= 0.0
            || opts.pivot_threshold > 0.5
        {
            return Err(LdltError::InvalidOptions {
                field: "pivot_threshold must be in (0, 0.5]",
            });
        }
        if !opts.zero_pivot_rel.is_finite() || opts.zero_pivot_rel <= 0.0 {
            return Err(LdltError::InvalidOptions {
                field: "zero_pivot_rel must be positive",
            });
        }
        if a.pattern() != &self.pattern {
            return Err(LdltError::PatternMismatch);
        }
        let n = self.n;
        let mut max_abs = 0.0f64;
        for r in 0..n {
            let (cols, vals) = a.row(r);
            for (&c, &v) in cols.iter().zip(vals) {
                if !v.is_finite() {
                    return Err(LdltError::NonFiniteEntry { row: r, col: c });
                }
                max_abs = max_abs.max(v.abs());
            }
        }
        let zero_tol = opts.zero_pivot_rel * max_abs.max(f64::MIN_POSITIVE);
        let fronts = self.factor_fronts(a, opts, zero_tol)?;

        let mut stats = FactorStats {
            n,
            nnz_a: a.nnz(),
            nnz_l: self.nnz_l,
            fill_ratio: if a.nnz() == 0 {
                1.0
            } else {
                self.nnz_l as f64 / a.nnz() as f64
            },
            flops: 0,
            peak_front_bytes: 0,
            supernodes: self.snodes.len(),
            pivots_1x1: 0,
            pivots_2x2: 0,
            pivots_delayed: 0,
            max_front_dim: 0,
        };
        let mut nnz_l_actual = 0usize;
        let mut inertia = Inertia {
            positive: 0,
            negative: 0,
        };
        let mut snodes_num: Vec<SnodeNum> = Vec::with_capacity(self.snodes.len());
        // The live frontal and update storage of one pass in supernode order, whatever order the
        // fronts were factored in: each front is allocated while its children's updates are alive.
        let mut update_bytes = vec![0usize; self.snodes.len()];
        let mut live_update_bytes = 0usize;
        for (sid, (num, work)) in fronts.into_iter().enumerate() {
            stats.max_front_dim = stats.max_front_dim.max(work.m);
            stats.peak_front_bytes = stats
                .peak_front_bytes
                .max(work.m * work.m * 8 + live_update_bytes);
            for &ch in &self.snodes[sid].children {
                live_update_bytes -= update_bytes[ch];
            }
            inertia.positive += work.positive;
            inertia.negative += work.negative;
            stats.pivots_1x1 += work.pivots_1x1;
            stats.pivots_2x2 += work.pivots_2x2;
            stats.pivots_delayed += work.delayed;
            stats.flops += work.flops;
            nnz_l_actual += work.nnz_l;
            if work.update_len > 0 {
                update_bytes[sid] = work.update_len * 8;
                live_update_bytes += update_bytes[sid];
                stats.peak_front_bytes = stats.peak_front_bytes.max(live_update_bytes);
            }
            snodes_num.push(num);
        }

        stats.nnz_l = nnz_l_actual;
        stats.fill_ratio = if a.nnz() == 0 {
            1.0
        } else {
            stats.nnz_l as f64 / a.nnz() as f64
        };
        #[cfg(feature = "parallel")]
        let tasks = {
            // A solve touches each entry of L about twice, and runs far more often than the
            // factorization, so its subtrees are coarser: about one per thread, by entries of L. A
            // subtree with fewer than SOLVE_TASK_ENTRIES finishes sooner than a thread wakes for it
            // (WebAssembly workers especially), so it stays in the serial part of the solves, which is
            // always correct: only ancestors and earlier supernodes are read, whichever thread runs a
            // subtree.
            let threads = rayon::current_num_threads();
            let ranges = if threads < 2 {
                Vec::new()
            } else {
                self.subtree_ranges(|sid| snodes_num[sid].l.len() as f64, threads)
            };
            let tasks: Vec<SolveTask> = ranges
                .into_iter()
                .filter(|&(_, _, entries)| entries >= SOLVE_TASK_ENTRIES as f64)
                .map(|(first, last, _)| SolveTask {
                    sids: (first, last),
                    vars: (
                        self.snodes[first].col_start,
                        self.snodes[last].col_start + self.snodes[last].width,
                    ),
                })
                .collect();
            if tasks.len() < 2 { Vec::new() } else { tasks }
        };
        #[cfg(not(feature = "parallel"))]
        let tasks = Vec::new();
        Ok(LdltFactor {
            n,
            perm: self.perm.clone(),
            snodes: snodes_num,
            inertia,
            stats,
            tasks,
        })
    }

    /// Every supernode's numeric front, in supernode order. Each front depends only on the matrix
    /// and its children's updates, added in child order, so it is the same whichever thread factors
    /// it and whenever: with the `parallel` feature, independent subtrees run as tasks (see
    /// [`SymbolicLdlt::subtree_tasks`]) and the supernodes above them follow in order. A refusal is
    /// the one a single pass in supernode order meets first.
    fn factor_fronts(
        &self,
        a: &Csr,
        opts: &LdltOptions,
        zero_tol: f64,
    ) -> Result<Vec<(SnodeNum, FrontWork)>, LdltError> {
        let ns = self.snodes.len();
        let mut updates: Vec<Option<Update>> = vec![None; ns];
        let mut out: Vec<Option<(SnodeNum, FrontWork)>> = (0..ns).map(|_| None).collect();
        #[cfg(feature = "parallel")]
        let (mut failed, done) = self.factor_subtrees(a, opts, zero_tol, &mut updates, &mut out);
        #[cfg(not(feature = "parallel"))]
        let (failed, done): (Option<(usize, LdltError)>, Vec<bool>) = (None, Vec::new());
        #[cfg(feature = "parallel")]
        if rayon::current_num_threads() >= 2 {
            self.factor_upper_tree(
                a,
                opts,
                zero_tol,
                &done,
                &mut failed,
                &mut updates,
                &mut out,
            );
        } else {
            // Single-threaded fast path: zero wavefront overhead, reusing one FrontScratch.
            with_front_scratch(self.n, |scratch| {
                for sid in (0..ns).filter(|&sid| !done.get(sid).copied().unwrap_or(false)) {
                    if failed.as_ref().is_some_and(|(first, _)| *first < sid) {
                        break;
                    }
                    let children = self.snodes[sid]
                        .children
                        .iter()
                        .map(|&ch| updates[ch].take().expect("child update consumed twice"))
                        .collect();
                    match self.factor_front(sid, a, opts, zero_tol, scratch, children, true) {
                        Ok((num, update, work)) => {
                            updates[sid] = update;
                            out[sid] = Some((num, work));
                        }
                        Err(err) => {
                            if failed.as_ref().is_none_or(|(first, _)| sid < *first) {
                                failed = Some((sid, err));
                            }
                            break;
                        }
                    }
                }
            });
        }
        #[cfg(not(feature = "parallel"))]
        with_front_scratch(self.n, |scratch| {
            for sid in (0..ns).filter(|&sid| !done.get(sid).copied().unwrap_or(false)) {
                // A task failed below this supernode: a serial pass would have stopped there.
                if failed.as_ref().is_some_and(|(first, _)| *first < sid) {
                    break;
                }
                let children = self.snodes[sid]
                    .children
                    .iter()
                    .map(|&ch| updates[ch].take().expect("child update consumed twice"))
                    .collect();
                let (num, update, work) =
                    self.factor_front(sid, a, opts, zero_tol, scratch, children, true)?;
                updates[sid] = update;
                out[sid] = Some((num, work));
            }
            Ok(())
        })?;
        if let Some((_, error)) = failed {
            return Err(error);
        }
        Ok(out
            .into_iter()
            .map(|front| front.expect("every supernode is factored"))
            .collect())
    }

    /// Factors the remaining upper assembly tree above [`Self::factor_subtrees`] using
    /// chain-compressed bottom-up wavefront parallelism: independent branches (e.g. the 2, 4, 8
    /// upper subtrees of a 2D garment mesh) run in parallel without waiting on a serial loop,
    /// single-child spines stay fused on one thread for L2 cache locality, and solo root spines
    /// run with `allow_parallel = true` so intra-front `dgemm_bt` uses all cores.
    ///
    /// Bit-identical to the serial postorder pass across all thread counts (`1T == 3T == 4T`),
    /// including exact lowest-`sid` refusal ordering when multiple subtrees refuse.
    #[cfg(feature = "parallel")]
    #[allow(clippy::too_many_arguments, clippy::type_complexity)]
    fn factor_upper_tree(
        &self,
        a: &Csr,
        opts: &LdltOptions,
        zero_tol: f64,
        done: &[bool],
        failed: &mut Option<(usize, LdltError)>,
        updates: &mut [Option<Update>],
        out: &mut [Option<(SnodeNum, FrontWork)>],
    ) {
        let ns = self.snodes.len();
        let mut rem_children = vec![0usize; ns];
        for sid in 0..ns {
            if !done[sid] {
                let p = self.snodes[sid].parent;
                if p != NONE && !done[p] {
                    rem_children[p] += 1;
                }
            }
        }
        let mut ready: Vec<usize> = (0..ns)
            .filter(|&sid| !done[sid] && rem_children[sid] == 0)
            .collect();
        let threads = rayon::current_num_threads();
        while !ready.is_empty() {
            let limit = failed.as_ref().map_or(usize::MAX, |(first, _)| *first);
            ready.retain(|&sid| sid < limit);
            if ready.is_empty() {
                break;
            }
            // Compress single-child spines (`rem_children[parent] == 1`) into coarse chains.
            // Merge nodes have `rem_children >= 2`, so distinct ready roots produce disjoint chains.
            let mut chains: Vec<(u64, Vec<usize>)> = Vec::with_capacity(ready.len());
            for &start in &ready {
                let mut chain = vec![start];
                let mut work = snode_symbolic_work(&self.snodes[start]);
                let mut cur = start;
                loop {
                    let p = self.snodes[cur].parent;
                    if p == NONE || done[p] || rem_children[p] != 1 || p >= limit {
                        break;
                    }
                    chain.push(p);
                    work = work.saturating_add(snode_symbolic_work(&self.snodes[p]));
                    cur = p;
                }
                chains.push((work, chain));
            }
            ready.clear();

            if chains.len() == 1 {
                let (_, chain) = chains.pop().expect("single chain");
                let mut prev_update: Option<Update> = None;
                let mut prev_sid = NONE;
                let mut chain_ok = true;
                with_front_scratch(self.n, |scratch| {
                    for sid in chain {
                        if failed.as_ref().is_some_and(|(first, _)| *first < sid) {
                            chain_ok = false;
                            break;
                        }
                        let children = self.snodes[sid]
                            .children
                            .iter()
                            .map(|&ch| {
                                if ch == prev_sid {
                                    prev_update
                                        .take()
                                        .expect("chain child update consumed twice")
                                } else {
                                    updates[ch].take().expect("child update consumed twice")
                                }
                            })
                            .collect();
                        match self.factor_front(sid, a, opts, zero_tol, scratch, children, true) {
                            Ok((num, update, work)) => {
                                out[sid] = Some((num, work));
                                prev_update = update;
                                prev_sid = sid;
                            }
                            Err(err) => {
                                if failed.as_ref().is_none_or(|(first, _)| sid < *first) {
                                    *failed = Some((sid, err));
                                }
                                chain_ok = false;
                                break;
                            }
                        }
                    }
                });
                if chain_ok && prev_sid != NONE {
                    updates[prev_sid] = prev_update;
                    let p = self.snodes[prev_sid].parent;
                    if p != NONE && !done[p] {
                        rem_children[p] -= 1;
                        if rem_children[p] == 0 {
                            ready.push(p);
                        }
                    }
                }
            } else {
                // Longest-processing-time (LPT) scheduling across threads; results are keyed back
                // by `sid`, so scheduling order cannot alter any bit of the factorization.
                chains.sort_unstable_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1[0].cmp(&b.1[0])));
                let tasks: Vec<(Vec<usize>, Vec<Vec<Update>>)> = chains
                    .into_iter()
                    .map(|(_, chain)| {
                        let mut chain_inputs = Vec::with_capacity(chain.len());
                        let mut prev = NONE;
                        for &sid in &chain {
                            let mut ext = Vec::with_capacity(self.snodes[sid].children.len());
                            for &ch in &self.snodes[sid].children {
                                if ch != prev {
                                    ext.push(
                                        updates[ch].take().expect("child update consumed twice"),
                                    );
                                }
                            }
                            chain_inputs.push(ext);
                            prev = sid;
                        }
                        (chain, chain_inputs)
                    })
                    .collect();
                let allow_inner_par = tasks.len() == 2 && threads >= 4;
                let results = crate::par::map_owned(tasks, |_, (chain, chain_inputs)| {
                    let mut produced: Vec<(usize, SnodeNum, FrontWork)> =
                        Vec::with_capacity(chain.len());
                    let mut prev_update: Option<Update> = None;
                    let mut prev_sid = NONE;
                    let err = with_front_scratch(self.n, |scratch| {
                        for (sid, ext_updates) in chain.into_iter().zip(chain_inputs) {
                            let mut ext_iter = ext_updates.into_iter();
                            let children: Vec<Update> = self.snodes[sid]
                                .children
                                .iter()
                                .map(|&ch| {
                                    if ch == prev_sid {
                                        prev_update
                                            .take()
                                            .expect("chain child update consumed twice")
                                    } else {
                                        ext_iter.next().expect("external child update present")
                                    }
                                })
                                .collect();
                            match self.factor_front(
                                sid,
                                a,
                                opts,
                                zero_tol,
                                scratch,
                                children,
                                allow_inner_par,
                            ) {
                                Ok((num, update, work)) => {
                                    produced.push((sid, num, work));
                                    prev_update = update;
                                    prev_sid = sid;
                                }
                                Err(e) => return Some((sid, e)),
                            }
                        }
                        None
                    });
                    (produced, prev_sid, prev_update, err)
                });
                for (produced, last_sid, last_update, err) in results {
                    for (sid, num, work) in produced {
                        out[sid] = Some((num, work));
                    }
                    if let Some((sid, e)) = err {
                        if failed.as_ref().is_none_or(|(first, _)| sid < *first) {
                            *failed = Some((sid, e));
                        }
                    } else if last_sid != NONE {
                        updates[last_sid] = last_update;
                        let p = self.snodes[last_sid].parent;
                        if p != NONE && !done[p] {
                            rem_children[p] -= 1;
                            if rem_children[p] == 0 {
                                ready.push(p);
                            }
                        }
                    }
                }
                ready.sort_unstable();
            }
        }
    }

    /// Factors the [`SymbolicLdlt::subtree_tasks`] on rayon's pool, storing their fronts in `out` and
    /// the updates they pass up in `updates`. Returns the first (lowest-numbered) refusing supernode
    /// with its refusal, and which supernodes were factored.
    #[cfg(feature = "parallel")]
    #[allow(clippy::type_complexity)]
    fn factor_subtrees(
        &self,
        a: &Csr,
        opts: &LdltOptions,
        zero_tol: f64,
        updates: &mut [Option<Update>],
        out: &mut [Option<(SnodeNum, FrontWork)>],
    ) -> (Option<(usize, LdltError)>, Vec<bool>) {
        let tasks = self.subtree_tasks();
        let mut done = vec![false; self.snodes.len()];
        let mut failed: Option<(usize, LdltError)> = None;
        if tasks.is_empty() {
            return (failed, done);
        }
        let results = crate::par::map_tasks(tasks.len(), |t| {
            let (start, end) = tasks[t];
            let mut local: Vec<Option<Update>> = vec![None; end + 1 - start];
            let mut fronts = Vec::with_capacity(end + 1 - start);
            with_front_scratch(self.n, |scratch| {
                for sid in start..=end {
                    let children = self.snodes[sid]
                        .children
                        .iter()
                        .map(|&ch| {
                            local[ch - start]
                                .take()
                                .expect("child update consumed twice")
                        })
                        .collect();
                    let (num, update, work) = self
                        .factor_front(sid, a, opts, zero_tol, scratch, children, false)
                        .map_err(|e| (sid, e))?;
                    local[sid - start] = update;
                    fronts.push((num, work));
                }
                Ok(())
            })?;
            // What is left is what the roots pass up to supernodes outside the task.
            let passed: Vec<(usize, Update)> = local
                .into_iter()
                .enumerate()
                .filter_map(|(k, update)| update.map(|u| (start + k, u)))
                .collect();
            Ok((fronts, passed))
        });
        for (&(start, end), result) in tasks.iter().zip(results) {
            done[start..=end].fill(true);
            match result {
                Ok((fronts, passed)) => {
                    for (k, front) in fronts.into_iter().enumerate() {
                        out[start + k] = Some(front);
                    }
                    for (sid, update) in passed {
                        updates[sid] = Some(update);
                    }
                }
                Err((sid, error)) => {
                    if failed.as_ref().is_none_or(|(first, _)| sid < *first) {
                        failed = Some((sid, error));
                    }
                }
            }
        }
        (failed, done)
    }

    /// Consecutive supernode ranges `(first, last)` that are unions of whole subtrees of the assembly
    /// tree, each about a quarter of the factorization's work per thread or less, in order (see
    /// [`SymbolicLdlt::subtree_ranges`]). Empty on a single thread. Work is each front's elimination
    /// count `Σ (m − k)²` from the symbolic structure (delays not foreseen).
    #[cfg(feature = "parallel")]
    fn subtree_tasks(&self) -> Vec<(usize, usize)> {
        let threads = rayon::current_num_threads();
        if threads < 2 {
            return Vec::new();
        }
        self.subtree_ranges(
            |sid| {
                let s = &self.snodes[sid];
                let (w, m) = (s.width as f64, (s.width + s.panel.len()) as f64);
                w * m * m - m * w * (w - 1.0) + (w - 1.0) * w * (2.0 * w - 1.0) / 6.0
            },
            4 * threads,
        )
        .into_iter()
        .map(|(start, end, _)| (start, end))
        .collect()
    }

    /// Consecutive supernode ranges `(first, last, work)` that are unions of whole subtrees of the
    /// assembly tree, each with at most `1/parts` of the total of `own(sid)` (a supernode's own work),
    /// in order. Every supernode outside them heads a subtree too heavy for one range; no range depends
    /// on one, so they run after the ranges, in supernode order. Empty when fewer than two ranges result.
    #[cfg(feature = "parallel")]
    fn subtree_ranges(&self, own: impl Fn(usize) -> f64, parts: usize) -> Vec<(usize, usize, f64)> {
        let ns = self.snodes.len();
        if parts < 2 || ns < 2 {
            return Vec::new();
        }
        let mut first: Vec<usize> = (0..ns).collect();
        let mut subtree = vec![0.0f64; ns];
        for (sid, s) in self.snodes.iter().enumerate() {
            subtree[sid] += own(sid);
            if s.parent != NONE {
                subtree[s.parent] += subtree[sid];
                first[s.parent] = first[s.parent].min(first[sid]);
            }
        }
        let roots: Vec<usize> = (0..ns).filter(|&s| self.snodes[s].parent == NONE).collect();
        let total: f64 = roots.iter().map(|&r| subtree[r]).sum();
        let target = total / parts as f64;
        let mut whole = Vec::new();
        let mut stack = roots;
        while let Some(s) = stack.pop() {
            if subtree[s] <= target {
                whole.push(s);
            } else {
                stack.extend(&self.snodes[s].children);
            }
        }
        whole.sort_unstable();
        // Adjacent subtrees with nothing between them merge while the task stays within the target.
        let mut tasks: Vec<(usize, usize, f64)> = Vec::new();
        for root in whole {
            match tasks.last_mut() {
                Some((_, end, work))
                    if *end + 1 == first[root] && *work + subtree[root] <= target =>
                {
                    *end = root;
                    *work += subtree[root];
                }
                _ => tasks.push((first[root], root, subtree[root])),
            }
        }
        if tasks.len() < 2 {
            return Vec::new();
        }
        tasks
    }

    /// One supernode's front: assembly of its original entries and its children's updates (in
    /// `children`, child order), restricted-pivot elimination, the deferred panel update, L, and the
    /// update it passes to its parent.
    #[allow(clippy::too_many_lines)] // one coherent numeric pipeline; splitting obscures the data flow
    #[allow(clippy::too_many_arguments)]
    fn factor_front(
        &self,
        sid: usize,
        a: &Csr,
        opts: &LdltOptions,
        zero_tol: f64,
        scratch: &mut FrontScratch,
        children: Vec<Update>,
        #[allow(unused_variables)] allow_parallel: bool,
    ) -> Result<(SnodeNum, Option<Update>, FrontWork), LdltError> {
        let sym = &self.snodes[sid];
        let mut work = FrontWork::default();
        {
            let w = sym.width;
            // DELAYED PIVOTS: fully-summed columns of this front are the
            // supernode's own block columns PLUS any columns a descendant
            // failed to pivot and passed upward inside its update matrix
            // (recognizable as update vars below `col_start` — every
            // non-delayed update row is a struct row, which is ≥ col_start).
            // A delayed column is fully summed here because its remaining
            // structure was contained in the child front, which the assembly
            // tree embeds in this one.
            let mut delayed: Vec<usize> = Vec::new();
            for up in &children {
                delayed.extend(up.vars.iter().copied().filter(|&v| v < sym.col_start));
            }
            delayed.sort_unstable();
            let wf = delayed.len() + w;
            let m = wf + sym.panel.len();
            work.m = m;
            // Local layout: fully-summed columns first, then panel rows.
            let mut front_local: Vec<usize> = Vec::with_capacity(m);
            front_local.extend_from_slice(&delayed);
            front_local.extend(sym.col_start..sym.col_start + w);
            front_local.extend(sym.panel.iter().copied());

            let FrontScratch {
                pos,
                f: f_buf,
                map,
                pack,
            } = scratch;
            let f_len = m * m;
            let mut overflow_f: Vec<f64> = Vec::new();
            let f: &mut [f64] = if f_len <= MAX_FRONT_CACHED_F64 {
                if f_buf.len() < f_len {
                    f_buf.resize(f_len, 0.0);
                }
                let slice = &mut f_buf[..f_len];
                // Zero only the lower triangle (plus diagonal). Every operation in `factor_front`
                // reads strictly from the lower triangle until `mirror_block` overwrites
                // `k..wf × k..wf`'s upper triangle before full pivoting; strict upper-triangle
                // entries outside that block are never read.
                for c in 0..m {
                    slice[c * m + c..(c + 1) * m].fill(0.0);
                }
                slice
            } else {
                overflow_f.resize(f_len, 0.0);
                &mut overflow_f[..f_len]
            };

            for (idx, &v) in front_local.iter().enumerate() {
                pos[v] = idx;
            }
            {
                let pos_guard = PosReset {
                    pos: &mut pos[..],
                    vars: &front_local,
                };
                // Scatter original entries of the OWN block columns into the lower triangle
                // (values read from the row of the eliminated column; the input contract is a
                // numerically symmetric matrix). Delayed columns are NOT rescattered: their
                // original entries already entered the descendant front and travel here inside its
                // update matrix.
                for j in sym.col_start..sym.col_start + w {
                    let c = pos_guard.pos[j];
                    let orig = self.perm[j];
                    let (cols, vals) = a.row(orig);
                    for (&oc, &v) in cols.iter().zip(vals) {
                        let pi = self.iperm[oc];
                        if pi >= j {
                            let li = pos_guard.pos[pi];
                            assert!(
                                li != usize::MAX,
                                "symbolic invariant: neighbor outside front"
                            );
                            debug_assert!(li >= c, "front_local ordering: pi >= j implies li >= c");
                            f[li + c * m] += v;
                        }
                    }
                }
                // Extend-add the children's packed lower-triangle Schur updates into the lower
                // triangle of `f` (delayed rows/columns included — their labels are in this front
                // by construction; upper triangle is never read before `mirror_block`).
                for up in children {
                    map.clear();
                    map.extend(up.vars.iter().map(|&v| {
                        let li = pos_guard.pos[v];
                        assert!(
                            li != usize::MAX,
                            "assembly invariant: child var outside parent front"
                        );
                        li
                    }));
                    let q = map.len();
                    let mut src_off = 0usize;
                    if map.windows(2).all(|w| w[0] < w[1]) {
                        for cj in 0..q {
                            let col_len = q - cj;
                            let src_col = &up.data[src_off..src_off + col_len];
                            src_off += col_len;
                            let dst_col = &mut f[map[cj] * m..];
                            for (&dst_r, &val) in map[cj..q].iter().zip(src_col) {
                                dst_col[dst_r] += val;
                            }
                        }
                    } else {
                        for cj in 0..q {
                            let col_len = q - cj;
                            let src_col = &up.data[src_off..src_off + col_len];
                            src_off += col_len;
                            let mc = map[cj];
                            for (&mr, &val) in map[cj..q].iter().zip(src_col) {
                                let (r, c) = if mr >= mc { (mr, mc) } else { (mc, mr) };
                                f[r + c * m] += val;
                            }
                        }
                    }
                    debug_assert_eq!(src_off, up.data.len());
                }
            }

            // Factor the fully-summed block with restricted pivoting.
            let mut local2var = front_local;
            let mut dblocks: Vec<DBlock> = Vec::with_capacity(wf);
            let mut deferred: Vec<Deferred> = Vec::with_capacity(wf);
            let mut k = 0usize;
            // The pivots not yet applied to the fully-summed columns past `block_end`.
            let mut block_pivots = [(0usize, 0.0_f64); BLOCK_PIVOTS];
            let mut block_len = 0usize;
            let mut block_end = next_block_end(0, wf);
            while k < wf {
                // The eliminations keep only the lower triangle current. The usual pivot, the current
                // column, reads only that; the full search and its swaps also read the upper one, so it
                // is copied over first: the values the eager mirror held, bit for bit.
                let (choice, used_diagonal_fast_path) =
                    match diagonal_pivot(f, m, k, opts, zero_tol) {
                        Some(choice) => (choice, true),
                        None => {
                            if block_len > 0 && block_end < wf {
                                flush_fully_summed_block(
                                    f,
                                    m,
                                    wf,
                                    block_end,
                                    &block_pivots[..block_len],
                                    allow_parallel,
                                    pack,
                                );
                                block_len = 0;
                                block_end = next_block_end(k, wf);
                            }
                            mirror_block(f, m, k, wf);
                            (choose_pivot(f, m, wf, k, opts, zero_tol), false)
                        }
                    };
                match choice {
                    PivotChoice::One(q) => {
                        if q != k {
                            swap_sym(f, m, k, q);
                            local2var.swap(k, q);
                        }
                        let d = f[k + k * m];
                        if d > 0.0 {
                            work.positive += 1;
                        } else {
                            work.negative += 1;
                        }
                        work.pivots_1x1 += 1;
                        dblocks.push(DBlock::Single(d));
                        #[cfg(feature = "frankentorch")]
                        {
                            let col = &mut f[k * m + k + 1..(k + 1) * m];
                            let inv_d = 1.0 / d;
                            if inv_d.is_finite() && inv_d.abs() >= f64::MIN_POSITIVE {
                                for x in col {
                                    *x *= inv_d;
                                }
                            } else {
                                for x in col {
                                    *x /= d;
                                }
                            }
                        }
                        #[cfg(not(feature = "frankentorch"))]
                        for x in &mut f[k * m + k + 1..(k + 1) * m] {
                            *x /= d;
                        }
                        // Fully-summed columns now (their lower triangle: see `mirror_block`); the
                        // panel block after the loop. On wide fronts a fast-path diagonal pivot
                        // updates only the columns of its own block, `k+1..block_end`, and the block
                        // updates `block_end..wf` in one pass when it ends.
                        let inner_end = if used_diagonal_fast_path {
                            block_end
                        } else {
                            wf
                        };
                        rank1_update_block(f, m, k, d, inner_end);
                        deferred.push(Deferred::One { col: k, d });
                        work.flops += ((m - k) as u64) * ((m - k) as u64);
                        let pivot_col = k;
                        k += 1;
                        if !used_diagonal_fast_path {
                            block_len = 0;
                            block_end = next_block_end(k, wf);
                        } else if block_end < wf {
                            block_pivots[block_len] = (pivot_col, d);
                            block_len += 1;
                            if k == block_end {
                                flush_fully_summed_block(
                                    f,
                                    m,
                                    wf,
                                    block_end,
                                    &block_pivots[..block_len],
                                    allow_parallel,
                                    pack,
                                );
                                block_len = 0;
                                block_end = next_block_end(k, wf);
                            }
                        }
                    }
                    PivotChoice::Two(pq, qq) => {
                        if pq != k {
                            swap_sym(f, m, k, pq);
                            local2var.swap(k, pq);
                        }
                        // After the first swap, the partner may have moved.
                        let qq = if qq == k { pq } else { qq };
                        if qq != k + 1 {
                            swap_sym(f, m, k + 1, qq);
                            local2var.swap(k + 1, qq);
                        }
                        let e11 = f[k + k * m];
                        let e21 = f[(k + 1) + k * m];
                        let e22 = f[(k + 1) + (k + 1) * m];
                        let det = e11 * e22 - e21 * e21;
                        if det < 0.0 {
                            work.positive += 1;
                            work.negative += 1;
                        } else if e11 + e22 > 0.0 {
                            work.positive += 2;
                        } else {
                            work.negative += 2;
                        }
                        work.pivots_2x2 += 1;
                        dblocks.push(DBlock::Pair(e11, e21, e22));
                        let inv11 = e22 / det;
                        let inv21 = -e21 / det;
                        let inv22 = e11 / det;
                        let acol = f[k * m + k + 2..(k + 1) * m].to_vec();
                        let bcol = f[(k + 1) * m + k + 2..(k + 2) * m].to_vec();
                        for (idx, i) in (k + 2..m).enumerate() {
                            let l1 = acol[idx] * inv11 + bcol[idx] * inv21;
                            let l2 = acol[idx] * inv21 + bcol[idx] * inv22;
                            f[i + k * m] = l1;
                            f[i + (k + 1) * m] = l2;
                        }
                        for (jdx, jc) in (k + 2..wf).enumerate() {
                            let aj = acol[jdx];
                            let bj = bcol[jdx];
                            let (left, right) = f.split_at_mut(jc * m);
                            let sa = &left[k * m + jc..(k + 1) * m];
                            let sb = &left[(k + 1) * m + jc..(k + 2) * m];
                            for ((x, &u), &w) in right[jc..m].iter_mut().zip(sa).zip(sb) {
                                *x -= u * aj + w * bj;
                            }
                        }
                        // the panel rows' pre-scaling column values, for the deferred update
                        deferred.push(Deferred::Two {
                            col: k,
                            a: acol[wf - (k + 2)..].to_vec(),
                            b: bcol[wf - (k + 2)..].to_vec(),
                        });
                        work.flops += 2 * ((m - k) as u64) * ((m - k) as u64);
                        // The intra-pair coupling lives in D, not L: the
                        // 2×2 block is eliminated jointly, so L's strict
                        // lower entry inside the pair is exactly zero.
                        f[(k + 1) + k * m] = 0.0;
                        f[k + (k + 1) * m] = 0.0;
                        k += 2;
                        block_len = 0;
                        block_end = next_block_end(k, wf);
                    }
                    PivotChoice::Fail { best_abs, required } => {
                        if sym.parent == NONE {
                            // No parent front exists to absorb the columns:
                            // the matrix is numerically singular (or beyond
                            // the threshold's reach). Refuse, never perturb.
                            return Err(LdltError::PivotBreakdown {
                                orig_col: self.perm[local2var[k]],
                                permuted_col: local2var[k],
                                best_abs,
                                required,
                                two_by_two_enabled: opts.allow_2x2,
                            });
                        }
                        // Delay every remaining fully-summed column to the
                        // parent front (no further mass can arrive in THIS
                        // front, so re-scanning here cannot succeed).
                        break;
                    }
                }
            }
            debug_assert_eq!(block_len, 0, "pivots not applied past their block");
            let k_elim = k;
            work.delayed = wf - k_elim;

            // The panel block's Schur updates, deferred from the pivots above. Nothing read the
            // block during the elimination (the pivot search and the swaps stay in the fully-summed
            // columns) and each entry still receives its updates in pivot order with the same
            // operands, so the result is bit-identical to updating it pivot by pivot with its mirror,
            // without the strided upper-triangle writes and one column at a time. Only its lower
            // triangle is kept; the update below reads that.
            // (Pivot columns lie left of every panel column, so splitting the front after the pivot
            // columns gives disjoint slices the compiler vectorizes; the arithmetic is unchanged.)
            // Each panel column reads only the pivot columns, so the columns are independent: with
            // the `parallel` feature a large front updates runs of them at once, the same arithmetic
            // per entry.
            let (left, right) = f.split_at_mut(wf * m);
            let left = &*left;
            let panel = m - wf;
            #[cfg(feature = "frankentorch")]
            let ran_ft_schur = if panel >= FT_SCHUR_MIN_COLS
                && k_elim >= FT_SCHUR_MIN_K
                && panel.saturating_mul(panel).saturating_mul(k_elim) >= FT_SCHUR_MIN_WORK
            {
                schur_trailing_update_frankentorch(
                    left,
                    right,
                    m,
                    wf,
                    panel,
                    panel,
                    &deferred,
                    allow_parallel,
                );
                true
            } else {
                false
            };
            // All but the narrowest runs of 1×1 pivots go in tiles, with the same bits. A 2×2 pivot has
            // its own arithmetic, so a front that holds one keeps the column loop.
            #[cfg(not(feature = "frankentorch"))]
            let ran_ft_schur = panel > 0 && k_elim >= TILE_MIN_PIVOTS && {
                let ones: Vec<(usize, f64)> = deferred
                    .iter()
                    .map_while(|p| match p {
                        Deferred::One { col, d } => Some((*col, *d)),
                        Deferred::Two { .. } => None,
                    })
                    .collect();
                let every = ones.len() == deferred.len();
                if every {
                    let columns = columns_per_task(panel, panel, k_elim, allow_parallel);
                    trailing_update(left, right, m, wf, &ones, columns, pack);
                }
                every
            };
            if !ran_ft_schur {
                let columns = columns_per_task(panel, panel, k_elim, allow_parallel);
                crate::par::for_each_chunk_mut(right, m * columns, |c, run| {
                    for (idx, column) in run.chunks_mut(m).enumerate() {
                        let jc = wf + c * columns + idx;
                        apply_deferred_column(&deferred, left, m, wf, jc, &mut column[jc..m]);
                    }
                });
            }

            // Harvest L: unit-diagonal dense trapezoid, col-major m×k_elim.
            let mut l = vec![0.0f64; m * k_elim];
            for c in 0..k_elim {
                let src = &f[c * m + c + 1..(c + 1) * m];
                if !src.iter().all(|v| v.is_finite()) {
                    return Err(LdltError::PivotBreakdown {
                        orig_col: self.perm[local2var[c]],
                        permuted_col: local2var[c],
                        best_abs: f64::INFINITY,
                        required: zero_tol,
                        two_by_two_enabled: opts.allow_2x2,
                    });
                }
                l[c + c * m] = 1.0;
                l[c * m + c + 1..(c + 1) * m].copy_from_slice(src);
                work.nnz_l += m - c;
            }
            // Remaining rows: delayed columns (if any) then panel.
            let remaining = m - k_elim;
            // Schur complement (plus any delayed rows/columns) → parent
            // update (packed lower triangle, col-major, `remaining * (remaining + 1) / 2` entries).
            // A root supernode provably has an empty panel, and its delay path returned above,
            // so remaining == 0 there.
            debug_assert!(
                sym.parent != NONE || remaining == 0,
                "root left residual rows"
            );
            let update = if sym.parent != NONE && remaining > 0 {
                let mut data = Vec::with_capacity(remaining * (remaining + 1) / 2);
                for cj in 0..remaining {
                    data.extend_from_slice(
                        &f[(k_elim + cj) * m + k_elim + cj..(k_elim + cj) * m + m],
                    );
                }
                work.update_len = data.len();
                Some(Update {
                    vars: local2var[k_elim..].to_vec(),
                    data,
                })
            } else {
                None
            };
            Ok((
                SnodeNum {
                    block_vars: local2var[..k_elim].to_vec(),
                    panel_vars: local2var[k_elim..].to_vec(),
                    l,
                    d: dblocks,
                },
                update,
                work,
            ))
        }
    }
}

/// Maximum cached dense frontal-matrix size per worker thread (`1_048_576` `f64`s = 8 MiB,
/// covering every front up to `m = 1024` without heap allocation or `mmap`/`munmap` churn).
const MAX_FRONT_CACHED_F64: usize = 1 << 20;

/// Reusable per-worker dense-front workspace for [`SymbolicLdlt::factor`].
struct FrontScratch {
    /// Var → local-front-index map, maintained at `usize::MAX` between fronts.
    pos: Vec<usize>,
    /// Reusable dense frontal-matrix backing buffer (up to `MAX_FRONT_CACHED_F64` entries).
    f: Vec<f64>,
    /// Reusable child-var → parent-local-index map during `extend-add`.
    map: Vec<usize>,
    /// Reusable strips of pivot columns for [`trailing_update`] (unused under `frankentorch`, which
    /// packs into its own buffers).
    pack: Vec<[f64; 4]>,
}

impl FrontScratch {
    fn new() -> Self {
        Self {
            pos: Vec::new(),
            f: Vec::new(),
            map: Vec::new(),
            pack: Vec::new(),
        }
    }

    fn ensure_pos(&mut self, n: usize) {
        if self.pos.len() < n {
            self.pos.resize(n, usize::MAX);
        }
    }
}

/// Panic-safe RAII guard that resets stamped `pos` slots back to `usize::MAX` on exit.
struct PosReset<'a> {
    pos: &'a mut [usize],
    vars: &'a [usize],
}

impl Drop for PosReset<'_> {
    fn drop(&mut self) {
        for &v in self.vars {
            self.pos[v] = usize::MAX;
        }
    }
}

thread_local! {
    static FRONT_SCRATCH_CACHE: RefCell<FrontScratch> = RefCell::new(FrontScratch::new());
}

fn with_front_scratch<R>(n: usize, op: impl FnOnce(&mut FrontScratch) -> R) -> R {
    FRONT_SCRATCH_CACHE.with(|cell| {
        if let Ok(mut guard) = cell.try_borrow_mut() {
            guard.ensure_pos(n);
            op(&mut guard)
        } else {
            let mut fallback = FrontScratch::new();
            fallback.ensure_pos(n);
            op(&mut fallback)
        }
    })
}

/// Rank-1 lower-triangle update `F[jc..m, jc] -= L[jc..m, k] * (d * L[jc, k])` for
/// `jc in k + 1..inner_end`, 4-column unrolled so `L[jc..m, k]` is loaded once per 4 columns
/// with bit-identical IEEE-754 arithmetic (`0 ULP` vs the 1-column loop).
#[inline]
fn rank1_update_block(f: &mut [f64], m: usize, k: usize, d: f64, inner_end: usize) {
    let mut jc = k + 1;
    while jc + 4 <= inner_end {
        let (left, right) = f.split_at_mut(jc * m);
        let src = &left[k * m + jc..(k + 1) * m];
        let s0 = src[0];
        let s1 = src[1];
        let s2 = src[2];
        let s3 = src[3];
        let c0 = d * s0;
        let c1 = d * s1;
        let c2 = d * s2;
        let c3 = d * s3;
        let (col0, rest) = right.split_at_mut(m);
        let (col1, rest) = rest.split_at_mut(m);
        let (col2, rest) = rest.split_at_mut(m);
        let col3 = &mut rest[..m];
        // Upper 3×3 lower-triangle corner of the 4-column block.
        col0[jc] -= s0 * c0;
        col0[jc + 1] -= s1 * c0;
        col0[jc + 2] -= s2 * c0;
        col1[jc + 1] -= s1 * c1;
        col1[jc + 2] -= s2 * c1;
        col2[jc + 2] -= s2 * c2;
        // Shared contiguous tail rows `jc + 3..m` across all 4 columns.
        let tail_start = jc + 3;
        let tail_len = m - tail_start;
        let st = &src[3..3 + tail_len];
        let t0 = &mut col0[tail_start..][..tail_len];
        let t1 = &mut col1[tail_start..][..tail_len];
        let t2 = &mut col2[tail_start..][..tail_len];
        let t3 = &mut col3[tail_start..][..tail_len];
        for i in 0..tail_len {
            let s = st[i];
            t0[i] -= s * c0;
            t1[i] -= s * c1;
            t2[i] -= s * c2;
            t3[i] -= s * c3;
        }
        jc += 4;
    }
    while jc < inner_end {
        let (left, right) = f.split_at_mut(jc * m);
        let src = &left[k * m + jc..(k + 1) * m];
        let cj = d * src[0];
        for (x, &s) in right[jc..m].iter_mut().zip(src) {
            *x -= s * cj;
        }
        jc += 1;
    }
}

/// Applies a front's deferred pivot updates to panel column `jc` (`dst = &mut col[jc..m]`),
/// fusing consecutive triples of 1×1 pivots into a single register-resident pass over `dst`
/// (matching 3-DOF cloth supernodes) with exact left-to-right IEEE-754 arithmetic (`0 ULP`).
#[inline]
fn apply_deferred_column(
    deferred: &[Deferred],
    left: &[f64],
    m: usize,
    wf: usize,
    jc: usize,
    dst: &mut [f64],
) {
    let len = dst.len();
    let mut i = 0;
    while i < deferred.len() {
        if i + 3 <= deferred.len()
            && let (
                Deferred::One { col: k0, d: d0 },
                Deferred::One { col: k1, d: d1 },
                Deferred::One { col: k2, d: d2 },
            ) = (&deferred[i], &deferred[i + 1], &deferred[i + 2])
        {
            let s0 = &left[*k0 * m + jc..*k0 * m + jc + len];
            let s1 = &left[*k1 * m + jc..*k1 * m + jc + len];
            let s2 = &left[*k2 * m + jc..*k2 * m + jc + len];
            let c0 = *d0 * s0[0];
            let c1 = *d1 * s1[0];
            let c2 = *d2 * s2[0];
            for r in 0..len {
                let mut x = dst[r];
                x -= s0[r] * c0;
                x -= s1[r] * c1;
                x -= s2[r] * c2;
                dst[r] = x;
            }
            i += 3;
            continue;
        }
        match &deferred[i] {
            Deferred::One { col, d } => {
                let k = *col;
                let src = &left[k * m + jc..k * m + jc + len];
                let cj = *d * src[0];
                for (x, &s) in dst.iter_mut().zip(src) {
                    *x -= s * cj;
                }
            }
            Deferred::Two { col, a, b } => {
                let k = *col;
                let (aj, bj) = (a[jc - wf], b[jc - wf]);
                let sa = &left[k * m + jc..k * m + jc + len];
                let sb = &left[(k + 1) * m + jc..(k + 1) * m + jc + len];
                for ((x, &u), &w) in dst.iter_mut().zip(sa).zip(sb) {
                    *x -= u * aj + w * bj;
                }
            }
        }
        i += 1;
    }
}

/// Rows of a register tile of [`trailing_update`] (a packed strip of the pivot columns).
#[cfg(not(feature = "frankentorch"))]
const TILE_ROWS: usize = 4;
/// Columns of a register tile; divides [`TILE_ROWS`].
#[cfg(not(feature = "frankentorch"))]
const TILE_COLS: usize = if cfg!(all(target_arch = "wasm32", not(target_feature = "simd128"))) {
    2
} else {
    4
};
/// Pivots per pass of [`trailing_update`]: a packed strip of this many (8 KiB) stays in the L1 cache.
#[cfg(not(feature = "frankentorch"))]
const TILE_PIVOTS: usize = 256;
/// Fewest pivots worth packing for [`trailing_update`]; fewer go column by column.
#[cfg(not(feature = "frankentorch"))]
const TILE_MIN_PIVOTS: usize = 6;
/// Pivots eliminated from a wide fully-summed block before its later columns are updated together.
#[cfg(not(feature = "frankentorch"))]
const BLOCK_PIVOTS: usize = 32;
#[cfg(feature = "frankentorch")]
const BLOCK_PIVOTS: usize = FT_BLOCK_NB;

/// The end of the pivot block that starts at `k` in a fully-summed block `0..wf`; `wf` itself when the
/// columns left are too few to put off their update.
fn next_block_end(k: usize, wf: usize) -> usize {
    if wf.saturating_sub(k) >= 2 * BLOCK_PIVOTS {
        k + BLOCK_PIVOTS
    } else {
        wf
    }
}

/// Columns per task of an update of `cols` columns of about `rows` entries by `pivots` pivots: about
/// 2^16 multiply-adds, whole tiles; all of them for a small front, or in a leaf subtree's worker
/// (`allow_parallel == false`).
fn columns_per_task(cols: usize, rows: usize, pivots: usize, allow_parallel: bool) -> usize {
    let column = rows.saturating_mul(pivots).max(1);
    if allow_parallel && cols.saturating_mul(column) >= PANEL_PARALLEL_WORK {
        (PANEL_TASK_WORK / column)
            .clamp(1, cols)
            .next_multiple_of(4)
    } else {
        cols.max(1).next_multiple_of(4)
    }
}

/// Applies a block's 1×1 diagonal pivots `(col, d)` to the later fully-summed columns `block_end..wf`.
fn flush_fully_summed_block(
    f: &mut [f64],
    m: usize,
    wf: usize,
    block_end: usize,
    pivots: &[(usize, f64)],
    allow_parallel: bool,
    #[allow(unused_variables, clippy::ptr_arg)] pack: &mut Vec<[f64; 4]>,
) {
    #[cfg(feature = "frankentorch")]
    flush_ft_fully_summed_block(f, m, wf, block_end, pivots, allow_parallel);
    #[cfg(not(feature = "frankentorch"))]
    {
        let (left, right) = f.split_at_mut(block_end * m);
        let columns = columns_per_task(wf - block_end, m - block_end, pivots.len(), allow_parallel);
        let right = &mut right[..(wf - block_end) * m];
        trailing_update(left, right, m, block_end, pivots, columns, pack);
    }
}

/// `F[r, c] -= L[r, k]·(d·L[c, k])` for every pivot `(k, d)` in order, over the columns `c` from `lo`
/// that `right` holds and the rows `r` in `c..m`. `left` holds the pivot columns; every column is `m`
/// long, and entries above the diagonal are left alone.
///
/// Each entry gets the products [`rank1_update_block`] and [`apply_deferred_column`] would give it, in
/// the same order and each rounded before it is subtracted, so the bits are theirs. Only the walk
/// differs: a small tile of entries stays in registers across the pivots, where those pass whole columns
/// through memory for every one or three. `columns` (a multiple of [`TILE_COLS`]) is how many columns one
/// task takes.
#[cfg(not(feature = "frankentorch"))]
fn trailing_update(
    left: &[f64],
    right: &mut [f64],
    m: usize,
    lo: usize,
    pivots: &[(usize, f64)],
    columns: usize,
    pack: &mut Vec<[f64; TILE_ROWS]>,
) {
    let strips = (m - lo).div_ceil(TILE_ROWS);
    for pivots in pivots.chunks(TILE_PIVOTS) {
        let np = pivots.len();
        pack.clear();
        for t in 0..strips {
            let r0 = lo + t * TILE_ROWS;
            if r0 + TILE_ROWS <= m {
                pack.extend(pivots.iter().map(|&(k, _)| {
                    let at = k * m + r0;
                    [left[at], left[at + 1], left[at + 2], left[at + 3]]
                }));
            } else {
                pack.extend(pivots.iter().map(|&(k, _)| {
                    let mut s = [0.0; TILE_ROWS];
                    s[..m - r0].copy_from_slice(&left[k * m + r0..(k + 1) * m]);
                    s
                }));
            }
        }
        let pack = &pack[..];
        crate::par::for_each_chunk_mut(right, m * columns, |chunk, run| {
            let mut scaled = [[0.0f64; TILE_COLS]; TILE_PIVOTS];
            for (group, cols) in run.chunks_mut(m * TILE_COLS).enumerate() {
                let c0 = chunk * columns + group * TILE_COLS;
                let (first, inset) = (c0 / TILE_ROWS, c0 % TILE_ROWS);
                let width = cols.len() / m;
                for ((c, s), &(_, d)) in scaled.iter_mut().zip(&pack[first * np..]).zip(pivots) {
                    for j in 0..TILE_COLS {
                        c[j] = d * s[inset + j];
                    }
                }
                for t in first..strips {
                    let r0 = lo + t * TILE_ROWS;
                    let rows = TILE_ROWS.min(m - r0);
                    let mut tile = [[0.0f64; TILE_ROWS]; TILE_COLS];
                    for (x, col) in tile.iter_mut().zip(cols.chunks(m)) {
                        x[..rows].copy_from_slice(&col[r0..r0 + rows]);
                    }
                    for (s, c) in pack[t * np..(t + 1) * np].iter().zip(&scaled) {
                        for j in 0..TILE_COLS {
                            for r in 0..TILE_ROWS {
                                tile[j][r] -= s[r] * c[j];
                            }
                        }
                    }
                    for (j, (x, col)) in tile.iter().zip(cols.chunks_mut(m)).enumerate().take(width)
                    {
                        // The first strip holds the diagonal: keep to the lower triangle.
                        let from = if t == first { inset + j } else { 0 };
                        if from < rows {
                            col[r0 + from..r0 + rows].copy_from_slice(&x[from..rows]);
                        }
                    }
                }
            }
        });
    }
}

/// Below this many panel multiply-adds (`panel² · pivots`) a front's panel update is one task.
const PANEL_PARALLEL_WORK: usize = 1 << 18;
/// Multiply-adds per task of a large front's panel update.
const PANEL_TASK_WORK: usize = 1 << 16;
/// Minimum multiply-adds (`n_cols · n_rows · b_k`) to fan out a top-of-tree FrankenTorch `dgemm_bt`
/// trailing/Schur update across Rayon workers (`allow_parallel == true` only; subtree workers stay
/// serial so there is never nested Rayon contention). Kept at `PANEL_PARALLEL_WORK` (`262,144`
/// FMAs, ~20 µs on AVX2+FMA) so tiny micro-panels never pay Rayon fork-join overhead.
#[cfg(feature = "frankentorch")]
const FT_SCHUR_PARALLEL_WORK: usize = PANEL_PARALLEL_WORK;
/// Micro-panel width for right-looking blocked elimination of wide fully-summed supernode fronts
/// (`wf >= FT_BLOCK_NB + FT_SCHUR_MIN_COLS`) under `frankentorch`. `16 = 4 × 4` aligns exactly
/// with [`pack_one_pivots_4x4`], eliminating scalar remainder packing and starting blocking at
/// `wf >= 32`.
#[cfg(feature = "frankentorch")]
const FT_BLOCK_NB: usize = 16;
/// Minimum trailing column count routed to FrankenTorch AVX2+FMA `dgemm_bt` Schur/trailing updates.
#[cfg(feature = "frankentorch")]
const FT_SCHUR_MIN_COLS: usize = 16;
/// Minimum eliminated pivot columns routed to FrankenTorch AVX2+FMA `dgemm_bt` Schur/trailing updates
/// (aligned so 3-vertex / 9-DOF cloth supernodes with medium/large panels unlock AVX2+FMA `dgemm_bt`).
#[cfg(feature = "frankentorch")]
const FT_SCHUR_MIN_K: usize = 8;
/// Minimum multiply-adds (`n_cols · n_rows · b_k`) routed to FrankenTorch `dgemm_bt`, avoiding
/// transpose-pack overhead on tiny blocks (`16 × 16 × 8 = 2048`) while capturing `24 × 24 × 9 = 5184`+.
#[cfg(feature = "frankentorch")]
const FT_SCHUR_MIN_WORK: usize = 4096;
/// Fixed column-block width (`6 * MR = 3 * NR`, aligned with 3-DOF cloth vertices) for
/// lower-triangular `dgemm_bt` updates. Keeping this constant independent of thread count makes
/// `1T == 3T == 4T` bit-for-bit identical while cutting `B`-panel repacking and `ldmxcsr` calls
/// by 33–50% on 24–96-DOF fronts.
#[cfg(feature = "frankentorch")]
const FT_SCHUR_BLOCK_COLS: usize = 24;
/// Fixed column-block width (`16 * MR`) for the rectangular bottom block (`r in n_cols..n_rows`)
/// of wide trailing updates (`n_rows > n_cols && n_cols > FT_SCHUR_BLOCK_COLS`), packing panel
/// rows once instead of once per triangular column strip.
#[cfg(feature = "frankentorch")]
const FT_RECT_BLOCK_COLS: usize = 64;

#[cfg(feature = "parallel")]
#[inline]
fn snode_symbolic_work(s: &SnodeSym) -> u64 {
    let w = s.width as u64;
    let m = (s.width + s.panel.len()) as u64;
    w.saturating_mul(m).saturating_mul(m)
}

/// 4-pivot register-tiled transpose packer for contiguous 1×1 pivots `(col, d)` with zero
/// inner branching: streams `0..n_cols` into both `l_rm` and `w_rm` (4-wide contiguous stores),
/// and `n_cols..n_rows` into `l_rm` only.
#[cfg(feature = "frankentorch")]
#[allow(clippy::too_many_arguments)]
fn pack_one_pivots_4x4(
    left: &[f64],
    m: usize,
    col_offset: usize,
    n_cols: usize,
    n_rows: usize,
    pivots: &[(usize, f64)],
    l_rm: &mut [f64],
    w_rm: &mut [f64],
) {
    let b_k = pivots.len();
    let p4_end = (b_k / 4) * 4;
    // Part A: rows 0..n_cols write both l_rm and w_rm.
    for i0 in (0..n_cols).step_by(32) {
        let i1 = (i0 + 32).min(n_cols);
        let mut p0 = 0;
        while p0 < p4_end {
            let (c0, d0) = pivots[p0];
            let (c1, d1) = pivots[p0 + 1];
            let (c2, d2) = pivots[p0 + 2];
            let (c3, d3) = pivots[p0 + 3];
            let s0 = &left[c0 * m + col_offset + i0..c0 * m + col_offset + i1];
            let s1 = &left[c1 * m + col_offset + i0..c1 * m + col_offset + i1];
            let s2 = &left[c2 * m + col_offset + i0..c2 * m + col_offset + i1];
            let s3 = &left[c3 * m + col_offset + i0..c3 * m + col_offset + i1];
            for off in 0..(i1 - i0) {
                let (v0, v1, v2, v3) = (s0[off], s1[off], s2[off], s3[off]);
                let base = (i0 + off) * b_k + p0;
                let l_dst = &mut l_rm[base..base + 4];
                l_dst[0] = v0;
                l_dst[1] = v1;
                l_dst[2] = v2;
                l_dst[3] = v3;
                let w_dst = &mut w_rm[base..base + 4];
                w_dst[0] = d0 * v0;
                w_dst[1] = d1 * v1;
                w_dst[2] = d2 * v2;
                w_dst[3] = d3 * v3;
            }
            p0 += 4;
        }
        for (p, &(c, d)) in pivots[p4_end..].iter().enumerate() {
            let col_l = &left[c * m + col_offset + i0..c * m + col_offset + i1];
            let p_idx = p4_end + p;
            for (off, &lv) in col_l.iter().enumerate() {
                let idx = (i0 + off) * b_k + p_idx;
                l_rm[idx] = lv;
                w_rm[idx] = d * lv;
            }
        }
    }
    // Part B: rows n_cols..n_rows (rectangular trailing block) write l_rm only.
    for i0 in (n_cols..n_rows).step_by(32) {
        let i1 = (i0 + 32).min(n_rows);
        let mut p0 = 0;
        while p0 < p4_end {
            let c0 = pivots[p0].0;
            let c1 = pivots[p0 + 1].0;
            let c2 = pivots[p0 + 2].0;
            let c3 = pivots[p0 + 3].0;
            let s0 = &left[c0 * m + col_offset + i0..c0 * m + col_offset + i1];
            let s1 = &left[c1 * m + col_offset + i0..c1 * m + col_offset + i1];
            let s2 = &left[c2 * m + col_offset + i0..c2 * m + col_offset + i1];
            let s3 = &left[c3 * m + col_offset + i0..c3 * m + col_offset + i1];
            for off in 0..(i1 - i0) {
                let base = (i0 + off) * b_k + p0;
                let l_dst = &mut l_rm[base..base + 4];
                l_dst[0] = s0[off];
                l_dst[1] = s1[off];
                l_dst[2] = s2[off];
                l_dst[3] = s3[off];
            }
            p0 += 4;
        }
        for (p, &(c, _)) in pivots[p4_end..].iter().enumerate() {
            let col_l = &left[c * m + col_offset + i0..c * m + col_offset + i1];
            let p_idx = p4_end + p;
            for (off, &lv) in col_l.iter().enumerate() {
                l_rm[(i0 + off) * b_k + p_idx] = lv;
            }
        }
    }
}

/// Core lower-trapezoidal `trailing -= W * L^T` driver backed by FrankenTorch `dgemm_bt`.
///
/// When `allow_parallel` is true and the front is large enough (`>= FT_SCHUR_PARALLEL_WORK` across
/// `>= 2` column blocks), dispatches balanced heavy-light triangular pairs `(0, nb-1), (1, nb-2), …`
/// (when `nb >= 2 * threads`) or individual blocks (`2 <= nb < 2 * threads`) so every Rayon core
/// receives nearly equal triangular work while keeping `1T == 3T == 4T` 100% bit-for-bit identical.
#[cfg(feature = "frankentorch")]
#[allow(clippy::too_many_arguments)]
fn run_ft_trailing_dgemm(
    l_ro: &[f64],
    w_ro: &[f64],
    trailing: &mut [f64],
    m: usize,
    col_offset: usize,
    n_cols: usize,
    n_rows: usize,
    b_k: usize,
    allow_parallel: bool,
) {
    let threads = rayon::current_num_threads();
    let split_rect = n_rows > n_cols && n_cols > FT_SCHUR_BLOCK_COLS;
    if split_rect {
        // Phase 1: full rectangular bottom (`r in n_cols..n_rows`, `c in 0..n_cols`).
        // Packing `l_ro[n_cols..n_rows]` once per 64-col wide strip avoids repacking the entire
        // panel tail once per triangular strip and eliminates triangle-boundary branches.
        let rect_rows = n_rows - n_cols;
        let update_rect_block = |block_idx: usize, run: &mut [f64]| {
            let j0 = block_idx * FT_RECT_BLOCK_COLS;
            let bw = run.len() / m;
            let w_block = &w_ro[j0 * b_k..(j0 + bw) * b_k];
            let bh_cap = ((14_000_000 / (bw * b_k).max(1)) / 4 * 4).max(4);
            let max_bh = rect_rows.min(bh_cap);
            crate::nedo::ft_facade::with_schur_f64_scratch(bw * max_bh, |buf| {
                let mut r0 = n_cols;
                while r0 < n_rows {
                    let r1 = (r0 + bh_cap).min(n_rows);
                    let chunk_bh = r1 - r0;
                    let l_rows = &l_ro[r0 * b_k..r1 * b_k];
                    crate::nedo::ft_facade::dgemm_bt_into(buf, bw, b_k, chunk_bh, w_block, l_rows);
                    for col in 0..bw {
                        let dst = &mut run[col * m + col_offset + r0..col * m + col_offset + r1];
                        let src = &buf[col * chunk_bh..(col + 1) * chunk_bh];
                        for (x, &s) in dst.iter_mut().zip(src) {
                            *x -= s;
                        }
                    }
                    r0 = r1;
                }
            });
        };
        let rect_nb = n_cols.div_ceil(FT_RECT_BLOCK_COLS);
        if allow_parallel
            && threads >= 2
            && rect_nb >= 2
            && n_cols.saturating_mul(rect_rows).saturating_mul(b_k) >= FT_SCHUR_PARALLEL_WORK
        {
            let blocks: Vec<(usize, &mut [f64])> = trailing
                .chunks_mut(m * FT_RECT_BLOCK_COLS)
                .enumerate()
                .collect();
            crate::par::map_owned(blocks, |_, (idx, run)| {
                update_rect_block(idx, run);
            });
        } else {
            for (block_idx, run) in trailing.chunks_mut(m * FT_RECT_BLOCK_COLS).enumerate() {
                update_rect_block(block_idx, run);
            }
        }
    }

    // Phase 2: lower-triangular top `0..tri_rows` (`tri_rows == n_cols` when split, else `n_rows`).
    let tri_rows = if split_rect { n_cols } else { n_rows };
    let update_block = |block_idx: usize, run: &mut [f64]| {
        let j0 = block_idx * FT_SCHUR_BLOCK_COLS;
        let bw = run.len() / m;
        let w_block = &w_ro[j0 * b_k..(j0 + bw) * b_k];
        // Keep every dgemm_bt call strictly below ft-kernel-cpu PAR_MIN_FLOPS (1 << 24 = 16.78M)
        // so both row and column internal parallelism stay off (zero nested Rayon, thread-invariant).
        let bh_cap = ((14_000_000 / (bw * b_k).max(1)) / 4 * 4).max(4);
        let max_bh = (tri_rows - j0).min(bh_cap);
        crate::nedo::ft_facade::with_schur_f64_scratch(bw * max_bh, |buf| {
            let mut r0 = j0;
            while r0 < tri_rows {
                let r1 = (r0 + bh_cap).min(tri_rows);
                let chunk_bh = r1 - r0;
                let l_rows = &l_ro[r0 * b_k..r1 * b_k];
                crate::nedo::ft_facade::dgemm_bt_into(buf, bw, b_k, chunk_bh, w_block, l_rows);
                for col in 0..bw {
                    let r_start = r0.max(j0 + col);
                    if r_start >= r1 {
                        continue;
                    }
                    let dst = &mut run[col * m + col_offset + r_start..col * m + col_offset + r1];
                    let src = &buf[col * chunk_bh + (r_start - r0)..(col + 1) * chunk_bh];
                    for (x, &s) in dst.iter_mut().zip(src) {
                        *x -= s;
                    }
                }
                r0 = r1;
            }
        });
    };

    let nb = n_cols.div_ceil(FT_SCHUR_BLOCK_COLS);
    if allow_parallel
        && threads >= 2
        && nb >= 2
        && n_cols.saturating_mul(tri_rows).saturating_mul(b_k) >= FT_SCHUR_PARALLEL_WORK
    {
        let blocks: Vec<(usize, &mut [f64])> = trailing
            .chunks_mut(m * FT_SCHUR_BLOCK_COLS)
            .enumerate()
            .collect();
        if nb >= 2 * threads {
            let mut pairs = Vec::with_capacity(nb.div_ceil(2));
            let mut iter = blocks.into_iter();
            while let Some(front) = iter.next() {
                pairs.push((front, iter.next_back()));
            }
            crate::par::map_owned(pairs, |_, ((hi_idx, hi_run), lo)| {
                update_block(hi_idx, hi_run);
                if let Some((lo_idx, lo_run)) = lo {
                    update_block(lo_idx, lo_run);
                }
            });
        } else {
            crate::par::map_owned(blocks, |_, (idx, run)| {
                update_block(idx, run);
            });
        }
    } else {
        for (block_idx, run) in trailing.chunks_mut(m * FT_SCHUR_BLOCK_COLS).enumerate() {
            update_block(block_idx, run);
        }
    }
}

/// Flushes a micro-panel of fast-path 1×1 diagonal pivots `(col, d)` onto trailing fully-summed
/// columns `block_end..wf` (covering all rows `jc..m`), routing large blocks through AVX2+FMA
/// `dgemm_bt` and tiny early-interrupted blocks through the direct scalar rank-1 loop.
#[cfg(feature = "frankentorch")]
fn flush_ft_fully_summed_block(
    f: &mut [f64],
    m: usize,
    wf: usize,
    block_end: usize,
    pivots: &[(usize, f64)],
    allow_parallel: bool,
) {
    let n_cols = wf - block_end;
    let n_rows = m - block_end;
    let b_k = pivots.len();
    let (left, rest) = f.split_at_mut(block_end * m);
    let trailing = &mut rest[..n_cols * m];
    if n_cols >= FT_SCHUR_MIN_COLS
        && b_k >= FT_SCHUR_MIN_K
        && n_cols.saturating_mul(n_rows).saturating_mul(b_k) >= FT_SCHUR_MIN_WORK
    {
        crate::nedo::ft_facade::with_schur_pack_f64_scratch(
            n_rows * b_k,
            n_cols * b_k,
            |l_rm, w_rm| {
                pack_one_pivots_4x4(left, m, block_end, n_cols, n_rows, pivots, l_rm, w_rm);
                run_ft_trailing_dgemm(
                    l_rm,
                    w_rm,
                    trailing,
                    m,
                    block_end,
                    n_cols,
                    n_rows,
                    b_k,
                    allow_parallel,
                );
            },
        );
    } else {
        for (idx, column) in trailing.chunks_mut(m).enumerate() {
            let jc = block_end + idx;
            let dst = &mut column[jc..m];
            let len = dst.len();
            let mut p = 0;
            while p + 3 <= pivots.len() {
                let (k0, d0) = pivots[p];
                let (k1, d1) = pivots[p + 1];
                let (k2, d2) = pivots[p + 2];
                let s0 = &left[k0 * m + jc..k0 * m + jc + len];
                let s1 = &left[k1 * m + jc..k1 * m + jc + len];
                let s2 = &left[k2 * m + jc..k2 * m + jc + len];
                let c0 = d0 * s0[0];
                let c1 = d1 * s1[0];
                let c2 = d2 * s2[0];
                for r in 0..len {
                    let mut x = dst[r];
                    x -= s0[r] * c0;
                    x -= s1[r] * c1;
                    x -= s2[r] * c2;
                    dst[r] = x;
                }
                p += 3;
            }
            for &(k, d) in &pivots[p..] {
                let src = &left[k * m + jc..k * m + jc + len];
                let cj = d * src[0];
                for (x, &s) in dst.iter_mut().zip(src) {
                    *x -= s * cj;
                }
            }
        }
    }
}

/// Blocked lower-trapezoidal panel Schur-complement update `trailing -= L * D * L_cols^T` backed
/// by FrankenTorch's runtime-dispatched AVX2+FMA `dgemm_bt` (with automatic MXCSR `0x1F80`
/// restore) and zero-alloc worker-local scratch buffers.
#[cfg(feature = "frankentorch")]
#[allow(clippy::too_many_arguments)]
fn schur_trailing_update_frankentorch(
    left: &[f64],
    trailing: &mut [f64],
    m: usize,
    col_offset: usize,
    n_cols: usize,
    n_rows: usize,
    deferred_slice: &[Deferred],
    allow_parallel: bool,
) {
    debug_assert!(n_rows >= n_cols);
    debug_assert_eq!(col_offset + n_rows, m);
    debug_assert_eq!(trailing.len(), n_cols * m);
    let mut all_one = true;
    let mut b_k = 0usize;
    for p in deferred_slice {
        match p {
            Deferred::One { .. } => b_k += 1,
            Deferred::Two { .. } => {
                all_one = false;
                b_k += 2;
            }
        }
    }
    if b_k == 0 || n_cols == 0 {
        return;
    }

    crate::nedo::ft_facade::with_schur_pack_f64_scratch(
        n_rows * b_k,
        n_cols * b_k,
        |l_rm, w_rm| {
            if all_one {
                // Fast path (99.9% of SPD cloth panels): 4-pivot tiled transpose packing with
                // zero heap allocation up to 256 pivots per front.
                if b_k <= 256 {
                    let mut stack_pivots = [(0usize, 0.0_f64); 256];
                    for (dst, p) in stack_pivots.iter_mut().zip(deferred_slice) {
                        if let Deferred::One { col, d } = p {
                            *dst = (*col, *d);
                        }
                    }
                    pack_one_pivots_4x4(
                        left,
                        m,
                        col_offset,
                        n_cols,
                        n_rows,
                        &stack_pivots[..b_k],
                        l_rm,
                        w_rm,
                    );
                } else {
                    let pivots: Vec<(usize, f64)> = deferred_slice
                        .iter()
                        .filter_map(|p| match *p {
                            Deferred::One { col, d } => Some((col, d)),
                            Deferred::Two { .. } => None,
                        })
                        .collect();
                    pack_one_pivots_4x4(left, m, col_offset, n_cols, n_rows, &pivots, l_rm, w_rm);
                }
            } else {
                for i0 in (0..n_rows).step_by(32) {
                    let i1 = (i0 + 32).min(n_rows);
                    let w_end = i1.min(n_cols).saturating_sub(i0);
                    let mut p_idx = 0usize;
                    for p in deferred_slice {
                        match p {
                            Deferred::One { col, d } => {
                                let c = *col;
                                let col_l = &left[c * m + col_offset + i0..c * m + col_offset + i1];
                                let d = *d;
                                for (off, &lv) in col_l[..w_end].iter().enumerate() {
                                    let idx = (i0 + off) * b_k + p_idx;
                                    l_rm[idx] = lv;
                                    w_rm[idx] = d * lv;
                                }
                                for (off, &lv) in col_l[w_end..].iter().enumerate() {
                                    l_rm[(i0 + w_end + off) * b_k + p_idx] = lv;
                                }
                                p_idx += 1;
                            }
                            Deferred::Two { col, a, b } => {
                                debug_assert_eq!(n_rows, n_cols);
                                let c = *col;
                                let col_l0 =
                                    &left[c * m + col_offset + i0..c * m + col_offset + i1];
                                let col_l1 = &left
                                    [(c + 1) * m + col_offset + i0..(c + 1) * m + col_offset + i1];
                                let a_sub = &a[i0..i1];
                                let b_sub = &b[i0..i1];
                                for off in 0..(i1 - i0) {
                                    let idx = (i0 + off) * b_k + p_idx;
                                    l_rm[idx] = col_l0[off];
                                    l_rm[idx + 1] = col_l1[off];
                                    w_rm[idx] = a_sub[off];
                                    w_rm[idx + 1] = b_sub[off];
                                }
                                p_idx += 2;
                            }
                        }
                    }
                    debug_assert_eq!(p_idx, b_k);
                }
            }
            run_ft_trailing_dgemm(
                l_rm,
                w_rm,
                trailing,
                m,
                col_offset,
                n_cols,
                n_rows,
                b_k,
                allow_parallel,
            );
        },
    );
}
/// Entries of L below which a subtree's share of a solve is not worth a task of its own.
#[cfg(feature = "parallel")]
const SOLVE_TASK_ENTRIES: usize = 1 << 16;

/// One front's share of [`FactorStats`] and [`Inertia`], and the size of the update it passes up.
#[derive(Debug, Clone, Copy, Default)]
struct FrontWork {
    m: usize,
    flops: u64,
    pivots_1x1: usize,
    pivots_2x2: usize,
    delayed: usize,
    positive: usize,
    negative: usize,
    nnz_l: usize,
    update_len: usize,
}

/// Lower-triangular adjacency in elimination order: for the i-th run of columns, whose row pattern is
/// the i-th of `rows`, the sorted runs `j < i` it touches (`run_of`: original index -> run).
fn build_lower_adj<'a>(
    rows: impl Iterator<Item = &'a [usize]>,
    run_of: &[usize],
) -> Vec<Vec<usize>> {
    rows.enumerate()
        .map(|(i, cols)| {
            let mut l: Vec<usize> = cols.iter().map(|&c| run_of[c]).filter(|&j| j < i).collect();
            l.sort_unstable();
            l.dedup();
            l
        })
        .collect()
}

/// Elimination tree (Liu's algorithm with path compression).
fn etree(ladj: &[Vec<usize>]) -> Vec<usize> {
    let n = ladj.len();
    let mut parent = vec![NONE; n];
    let mut ancestor = vec![NONE; n];
    for (i, lower) in ladj.iter().enumerate() {
        for &j in lower {
            let mut t = j;
            while ancestor[t] != NONE && ancestor[t] != i {
                let next = ancestor[t];
                ancestor[t] = i;
                t = next;
            }
            if ancestor[t] == NONE {
                ancestor[t] = i;
                parent[t] = i;
            }
        }
    }
    parent
}

/// Iterative etree postorder with ascending-child determinism.
fn postorder(parent: &[usize]) -> Vec<usize> {
    let n = parent.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut roots = Vec::new();
    for j in 0..n {
        if parent[j] == NONE {
            roots.push(j);
        } else {
            children[parent[j]].push(j);
        }
    }
    let mut post = Vec::with_capacity(n);
    let mut stack: Vec<(usize, usize)> = Vec::new();
    for &r in &roots {
        stack.push((r, 0));
        while let Some(&(node, next)) = stack.last() {
            if next < children[node].len() {
                stack.last_mut().expect("nonempty stack").1 += 1;
                stack.push((children[node][next], 0));
            } else {
                post.push(node);
                stack.pop();
            }
        }
    }
    post
}

/// Per-column below-diagonal L structure via the row-wise etree traversal
/// (each row i is added to the structure of every column on the path from
/// its lower neighbors up to i). Rows arrive in ascending order, so each
/// structure vector is sorted.
fn col_structs(ladj: &[Vec<usize>], parent: &[usize]) -> Vec<Vec<usize>> {
    let n = ladj.len();
    let mut cs: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut stamp = vec![NONE; n];
    for i in 0..n {
        stamp[i] = i;
        for &j in &ladj[i] {
            let mut t = j;
            while t != i && stamp[t] != i {
                cs[t].push(i);
                stamp[t] = i;
                let p = parent[t];
                if p == NONE {
                    break;
                }
                t = p;
            }
        }
    }
    cs
}

enum PivotChoice {
    One(usize),
    Two(usize, usize),
    Fail { best_abs: f64, required: f64 },
}

/// Largest off-diagonal magnitude of local column `c` among rows `k..m`.
/// `Σ aᵢbᵢ` by four interleaved partial sums combined as `(s₀ + s₁) + (s₂ + s₃)`, then the tail: one
/// fixed order on every target, without a single serial chain of multiply-adds.
fn dot4(a: &[f64], b: &[f64]) -> f64 {
    let mut s = [0.0f64; 4];
    let ((ca, ta), (cb, tb)) = (a.as_chunks::<4>(), b.as_chunks::<4>());
    for (x, y) in ca.iter().zip(cb) {
        for j in 0..4 {
            s[j] += x[j] * y[j];
        }
    }
    let mut t = (s[0] + s[1]) + (s[2] + s[3]);
    for (x, y) in ta.iter().zip(tb) {
        t += x * y;
    }
    t
}

/// Three simultaneous [`dot4`] inner products against a shared vector `b`, streaming `b` once
/// per three columns while preserving the exact four-lane reduction order of three separate
/// [`dot4`] calls (`0 ULP` bit-identical on every target).
fn dot4_triple(a0: &[f64], a1: &[f64], a2: &[f64], b: &[f64]) -> (f64, f64, f64) {
    let mut s0 = [0.0f64; 4];
    let mut s1 = [0.0f64; 4];
    let mut s2 = [0.0f64; 4];
    let (ca0, ta0) = a0.as_chunks::<4>();
    let (ca1, ta1) = a1.as_chunks::<4>();
    let (ca2, ta2) = a2.as_chunks::<4>();
    let (cb, tb) = b.as_chunks::<4>();
    for (((x0, x1), x2), y) in ca0.iter().zip(ca1).zip(ca2).zip(cb) {
        for j in 0..4 {
            let yj = y[j];
            s0[j] += x0[j] * yj;
            s1[j] += x1[j] * yj;
            s2[j] += x2[j] * yj;
        }
    }
    let mut t0 = (s0[0] + s0[1]) + (s0[2] + s0[3]);
    let mut t1 = (s1[0] + s1[1]) + (s1[2] + s1[3]);
    let mut t2 = (s2[0] + s2[1]) + (s2[2] + s2[3]);
    for (((&x0, &x1), &x2), &y) in ta0.iter().zip(ta1).zip(ta2).zip(tb) {
        t0 += x0 * y;
        t1 += x1 * y;
        t2 += x2 * y;
    }
    (t0, t1, t2)
}

/// [`choose_pivot`]'s first candidate, the current column `k`, which reads only the lower triangle.
fn diagonal_pivot(
    f: &[f64],
    m: usize,
    k: usize,
    opts: &LdltOptions,
    zero_tol: f64,
) -> Option<PivotChoice> {
    let dk = f[k + k * m].abs();
    let gk = gamma_of(f, m, k, k);
    (dk.is_finite() && gk.is_finite() && dk > zero_tol && dk >= opts.pivot_threshold * gk)
        .then_some(PivotChoice::One(k))
}

/// Copies the lower triangle of the trailing fully-summed block `k..w` onto its upper triangle, for the
/// full pivot search and the symmetric swaps (the eliminations update only the lower triangle).
fn mirror_block(f: &mut [f64], m: usize, k: usize, w: usize) {
    for c in k..w {
        for r in c + 1..w {
            f[c + r * m] = f[r + c * m];
        }
    }
}

fn gamma_of(f: &[f64], m: usize, k: usize, c: usize) -> f64 {
    let mut g = 0.0f64;
    for i in k..m {
        if i != c {
            let v = f[i + c * m].abs();
            if !v.is_finite() {
                return f64::NAN;
            }
            g = g.max(v);
        }
    }
    g
}

/// Deterministic restricted pivot search inside the fully-summed block
/// `k..w` of an m×m front: first acceptable 1×1 (current column, then
/// ascending scan), else the lexicographically first acceptable 2×2 under
/// the Duff–Reid growth bound, else a typed failure report.
fn choose_pivot(
    f: &[f64],
    m: usize,
    w: usize,
    k: usize,
    opts: &LdltOptions,
    zero_tol: f64,
) -> PivotChoice {
    let u = opts.pivot_threshold;
    let mut best_abs = 0.0f64;
    let mut required = zero_tol;
    for q in k..w {
        let dq = f[q + q * m].abs();
        let gq = gamma_of(f, m, k, q);
        if dq.is_finite() {
            best_abs = best_abs.max(dq);
        }
        if gq.is_finite() {
            required = required.max(u * gq).max(zero_tol);
        }
        if dq.is_finite() && gq.is_finite() && dq > zero_tol && dq >= u * gq {
            return PivotChoice::One(q);
        }
    }
    if opts.allow_2x2 && w - k >= 2 {
        let det_tol = zero_tol * zero_tol;
        for p in k..w {
            for q in p + 1..w {
                let e11 = f[p + p * m];
                let e21 = f[q + p * m];
                let e22 = f[q + q * m];
                if !(e11.is_finite() && e21.is_finite() && e22.is_finite()) {
                    continue;
                }
                let det = e11 * e22 - e21 * e21;
                if !det.is_finite() || det.abs() <= det_tol {
                    continue;
                }
                let inv11 = e22 / det;
                let inv21 = -e21 / det;
                let inv22 = e11 / det;
                if !(inv11.is_finite() && inv21.is_finite() && inv22.is_finite()) {
                    continue;
                }
                let gp = gamma_pair(f, m, k, p, q);
                let gq = gamma_pair(f, m, k, q, p);
                if !(gp.is_finite() && gq.is_finite()) {
                    continue;
                }
                let g1 = (e22.abs() * gp + e21.abs() * gq) / det.abs();
                let g2 = (e21.abs() * gp + e11.abs() * gq) / det.abs();
                if g1.is_finite() && g2.is_finite() && g1.max(g2) <= 1.0 / u {
                    return PivotChoice::Two(p, q);
                }
            }
        }
    }
    PivotChoice::Fail { best_abs, required }
}

/// Largest magnitude in local column `c` among rows `k..m` excluding both
/// pivot-pair rows.
fn gamma_pair(f: &[f64], m: usize, k: usize, c: usize, other: usize) -> f64 {
    let mut g = 0.0f64;
    for i in k..m {
        if i != c && i != other {
            let v = f[i + c * m].abs();
            if !v.is_finite() {
                return f64::NAN;
            }
            g = g.max(v);
        }
    }
    g
}

/// Symmetric row+column swap of a full col-major m×m matrix.
fn swap_sym(f: &mut [f64], m: usize, a: usize, b: usize) {
    if a == b {
        return;
    }
    for r in 0..m {
        f.swap(r + a * m, r + b * m);
    }
    for c in 0..m {
        f.swap(a + c * m, b + c * m);
    }
}

#[derive(Debug, Clone)]
struct Update {
    vars: Vec<usize>,
    data: Vec<f64>,
}

/// A pivot's update of the panel block, applied after the fully-summed columns are eliminated.
enum Deferred {
    /// 1×1 pivot at local column `col` with value `d` (L's column holds the scaled entries).
    One { col: usize, d: f64 },
    /// 2×2 pivot at `col`, `col + 1`: the panel rows' entries of both columns before scaling.
    Two {
        col: usize,
        a: Vec<f64>,
        b: Vec<f64>,
    },
}

#[derive(Debug, Clone, Copy)]
enum DBlock {
    Single(f64),
    Pair(f64, f64, f64), // (d11, d21, d22)
}

#[derive(Debug, Clone)]
struct SnodeNum {
    /// Block columns in PIVOT order (elimination-order ids).
    block_vars: Vec<usize>,
    /// Panel rows (elimination-order ids, ascending).
    panel_vars: Vec<usize>,
    /// Dense unit-diagonal trapezoid, col-major (block+panel) × width.
    l: Vec<f64>,
    /// D blocks in pivot order.
    d: Vec<DBlock>,
}

/// Numeric LDLᵀ factorization: P·A·Pᵀ = L·D·Lᵀ. Produced by
/// [`SymbolicLdlt::factor`]; serves any number of right-hand sides via
/// [`LdltFactor::solve`] and exposes the Sylvester [`Inertia`] that
/// spectrum-slicing certification consumes.
#[derive(Debug, Clone)]
pub struct LdltFactor {
    n: usize,
    perm: Vec<usize>,
    snodes: Vec<SnodeNum>,
    inertia: Inertia,
    stats: FactorStats,
    /// Subtrees the solves run on separate threads (`parallel` feature; empty otherwise).
    tasks: Vec<SolveTask>,
}

impl LdltFactor {
    /// Sylvester inertia of A (sign counts of D). `zero` is structurally
    /// absent: singular pivots refuse during factorization.
    #[must_use]
    pub fn inertia(&self) -> Inertia {
        self.inertia
    }

    /// Work/memory/pivot accounting of the factorization.
    #[must_use]
    pub fn stats(&self) -> &FactorStats {
        &self.stats
    }

    /// Solve A·x = b. Panics on length mismatch (programmer error).
    #[must_use]
    pub fn solve(&self, b: &[f64]) -> Vec<f64> {
        assert_eq!(b.len(), self.n, "solve: rhs length must equal n");
        // y indexed by elimination-order id.
        let mut y = vec![0.0f64; self.n];
        for (k, &o) in self.perm.iter().enumerate() {
            y[k] = b[o];
        }
        // Forward: L z = P b. (One gather buffer for every supernode; slice loops, same arithmetic.)
        let mut v: Vec<f64> = Vec::new();
        if self.tasks.is_empty() {
            for s in &self.snodes {
                forward_step(s, &mut y, &mut v);
            }
        } else {
            self.forward_in_tasks(&mut y, &mut v);
        }
        // Diagonal: D w = z.
        for s in &self.snodes {
            let mut k = 0usize;
            for blk in &s.d {
                match *blk {
                    DBlock::Single(d) => {
                        y[s.block_vars[k]] /= d;
                        k += 1;
                    }
                    DBlock::Pair(d11, d21, d22) => {
                        let det = d11 * d22 - d21 * d21;
                        let z1 = y[s.block_vars[k]];
                        let z2 = y[s.block_vars[k + 1]];
                        y[s.block_vars[k]] = (d22 * z1 - d21 * z2) / det;
                        y[s.block_vars[k + 1]] = (d11 * z2 - d21 * z1) / det;
                        k += 2;
                    }
                }
            }
        }
        // Backward: Lᵀ x = w.
        if self.tasks.is_empty() {
            for s in self.snodes.iter().rev() {
                backward_step(s, &mut y, &mut v);
            }
        } else {
            self.backward_in_tasks(&mut y, &mut v);
        }
        // Un-permute.
        let mut x = vec![0.0f64; self.n];
        for (k, &o) in self.perm.iter().enumerate() {
            x[o] = y[k];
        }
        x
    }

    /// The tasks' own variables as disjoint pieces of `y`, in task order.
    fn task_pieces<'y>(&self, y: &'y mut [f64]) -> Vec<(&SolveTask, &'y mut [f64])> {
        let mut pieces = Vec::with_capacity(self.tasks.len());
        let mut rest = y;
        let mut at = 0;
        for task in &self.tasks {
            let (_, tail) = std::mem::take(&mut rest).split_at_mut(task.vars.0 - at);
            let (own, tail) = tail.split_at_mut(task.vars.1 - task.vars.0);
            pieces.push((task, own));
            rest = tail;
            at = task.vars.1;
        }
        pieces
    }

    /// The forward substitution with each task's subtree on its own thread. A subtree's variables
    /// are updated only by its own supernodes, so each task finishes its own; the products it would
    /// subtract from variables above it are recorded in order instead, and subtracted in supernode
    /// order between the remaining supernodes: every variable receives the serial pass's
    /// subtractions in the serial order.
    fn forward_in_tasks(&self, y: &mut [f64], v: &mut Vec<f64>) {
        let records = crate::par::map_owned(self.task_pieces(y), |_, (task, own)| {
            let (mut v, mut outside, mut out) = (Vec::new(), Vec::new(), Vec::new());
            for s in &self.snodes[task.sids.0..=task.sids.1] {
                forward_step_within(s, own, task.vars.0, &mut v, &mut outside, &mut out);
            }
            out
        });
        let (mut sid, mut t) = (0, 0);
        while sid < self.snodes.len() {
            if self.tasks.get(t).is_some_and(|task| task.sids.0 == sid) {
                for &(i, product) in &records[t] {
                    y[i] -= product;
                }
                sid = self.tasks[t].sids.1 + 1;
                t += 1;
            } else {
                forward_step(&self.snodes[sid], y, v);
                sid += 1;
            }
        }
    }

    /// The backward substitution: the supernodes outside the tasks first, last to first (each reads
    /// only its ancestors, none of them in a task), then each task's subtree on its own thread,
    /// reading the variables above it from a copy of the finished ones.
    fn backward_in_tasks(&self, y: &mut [f64], v: &mut Vec<f64>) {
        let (mut sid, mut t) = (self.snodes.len(), self.tasks.len());
        while sid > 0 {
            if t > 0 && self.tasks[t - 1].sids.1 + 1 == sid {
                sid = self.tasks[t - 1].sids.0;
                t -= 1;
            } else {
                sid -= 1;
                backward_step(&self.snodes[sid], y, v);
            }
        }
        let finished = y.to_vec();
        crate::par::map_owned(self.task_pieces(y), |_, (task, own)| {
            let mut v = Vec::new();
            for s in self.snodes[task.sids.0..=task.sids.1].iter().rev() {
                backward_step_within(s, own, task.vars.0, &finished, &mut v);
            }
        });
    }
}

/// A subtree task of the solves: supernodes `sids.0..=sids.1` and the variables (elimination-order
/// ids) `vars.0..vars.1` their symbolic columns span, which only they and their ancestors touch.
#[derive(Debug, Clone)]
#[cfg_attr(not(feature = "parallel"), allow(dead_code))] // only the `parallel` feature makes tasks
struct SolveTask {
    sids: (usize, usize),
    vars: (usize, usize),
}

/// Shared in-block lower-triangular solve and 3-column fused panel update for forward
/// substitution (`0 ULP` bit-identical to 1-column left-to-right subtraction).
fn forward_block_and_panel(s: &SnodeNum, v: &mut [f64]) {
    let w = s.block_vars.len();
    let m = w + s.panel_vars.len();
    // 1. In-block lower-triangular solve on `v[0..w]`.
    for k in 0..w {
        let vk = v[k];
        let col = &s.l[k * m + k + 1..k * m + w];
        for (vi, &l) in v[k + 1..w].iter_mut().zip(col) {
            *vi -= l * vk;
        }
    }
    // 2. Panel update `v[w..m] -= L_panel * v[0..w]`, 3-column fused (aligned with 3-DOF cloth
    //    supernodes) in exact left-to-right subtraction order (`0 ULP` bit-identical to 1-col).
    let panel = m - w;
    if panel > 0 {
        let (v_block, v_panel) = v.split_at_mut(w);
        let v_panel = &mut v_panel[..panel];
        let mut k = 0;
        while k + 3 <= w {
            let (v0, v1, v2) = (v_block[k], v_block[k + 1], v_block[k + 2]);
            let l0 = &s.l[k * m + w..(k + 1) * m];
            let l1 = &s.l[(k + 1) * m + w..(k + 2) * m];
            let l2 = &s.l[(k + 2) * m + w..(k + 3) * m];
            for r in 0..panel {
                let mut x = v_panel[r];
                x -= l0[r] * v0;
                x -= l1[r] * v1;
                x -= l2[r] * v2;
                v_panel[r] = x;
            }
            k += 3;
        }
        while k < w {
            let vk = v_block[k];
            let lk = &s.l[k * m + w..(k + 1) * m];
            for (vi, &l) in v_panel.iter_mut().zip(lk) {
                *vi -= l * vk;
            }
            k += 1;
        }
    }
}

/// Shared 3-column fused panel inner products (`dot4_triple`) and reverse in-block upper-triangular
/// solve for backward substitution (`0 ULP` bit-identical to per-column `dot4`).
fn backward_panel_and_block(s: &SnodeNum, v: &mut [f64]) {
    let w = s.block_vars.len();
    let m = w + s.panel_vars.len();
    // 1. Panel inner products `v[k] -= dot4(L_panel[:, k], v[w..m])`, 3 columns at a time so
    //    `v[w..m]` is streamed once per 3 columns (bit-identical to per-column `dot4`).
    if m > w {
        let (v_block, v_panel) = v.split_at_mut(w);
        let mut k = 0;
        while k + 3 <= w {
            let l0 = &s.l[k * m + w..(k + 1) * m];
            let l1 = &s.l[(k + 1) * m + w..(k + 2) * m];
            let l2 = &s.l[(k + 2) * m + w..(k + 3) * m];
            let (d0, d1, d2) = dot4_triple(l0, l1, l2, v_panel);
            v_block[k] -= d0;
            v_block[k + 1] -= d1;
            v_block[k + 2] -= d2;
            k += 3;
        }
        while k < w {
            let lk = &s.l[k * m + w..(k + 1) * m];
            v_block[k] -= dot4(lk, v_panel);
            k += 1;
        }
    }
    // 2. In-block upper-triangular solve `v[k] -= sum_{i=k+1..w} L[i, k] * v[i]` in reverse order.
    for k in (0..w).rev() {
        let col = &s.l[k * m + k + 1..k * m + w];
        let mut acc = v[k];
        for (&l, &vi) in col.iter().zip(&v[k + 1..w]) {
            acc -= l * vi;
        }
        v[k] = acc;
    }
}

/// One supernode of the forward substitution on the whole of `y`.
fn forward_step(s: &SnodeNum, y: &mut [f64], v: &mut Vec<f64>) {
    let w = s.block_vars.len();
    v.clear();
    v.extend(s.block_vars.iter().map(|&i| y[i]));
    v.extend(s.panel_vars.iter().map(|&i| y[i]));
    forward_block_and_panel(s, v);
    for (k, &i) in s.block_vars.iter().enumerate() {
        y[i] = v[k];
    }
    for (k, &i) in s.panel_vars.iter().enumerate() {
        y[i] = v[w + k];
    }
}

/// [`forward_step`] on a task's own variables `own` (ids from `r0`): a panel variable outside them
/// gets no value here; each product the serial step would subtract from it is pushed to `out`, in
/// the serial step's order. (`outside` is scratch.)
fn forward_step_within(
    s: &SnodeNum,
    own: &mut [f64],
    r0: usize,
    v: &mut Vec<f64>,
    outside: &mut Vec<usize>,
    out: &mut Vec<(usize, f64)>,
) {
    let w = s.block_vars.len();
    let m = w + s.panel_vars.len();
    let end = r0 + own.len();
    let inside = |i: usize| (r0..end).contains(&i);
    outside.clear();
    outside.extend((0..s.panel_vars.len()).filter(|&p| !inside(s.panel_vars[p])));
    v.clear();
    v.extend(s.block_vars.iter().map(|&i| own[i - r0]));
    v.extend(
        s.panel_vars
            .iter()
            .map(|&i| if inside(i) { own[i - r0] } else { 0.0 }),
    );
    forward_block_and_panel(s, v);
    if !outside.is_empty() {
        for k in 0..w {
            let vk = v[k];
            let col = &s.l[k * m + w..(k + 1) * m];
            for &p in outside.iter() {
                out.push((s.panel_vars[p], col[p] * vk));
            }
        }
    }
    for (k, &i) in s.block_vars.iter().enumerate() {
        own[i - r0] = v[k];
    }
    for (k, &i) in s.panel_vars.iter().enumerate() {
        if inside(i) {
            own[i - r0] = v[w + k];
        }
    }
}

/// One supernode of the backward substitution on the whole of `y`.
fn backward_step(s: &SnodeNum, y: &mut [f64], v: &mut Vec<f64>) {
    v.clear();
    v.extend(s.block_vars.iter().map(|&i| y[i]));
    v.extend(s.panel_vars.iter().map(|&i| y[i]));
    backward_panel_and_block(s, v);
    for (k, &i) in s.block_vars.iter().enumerate() {
        y[i] = v[k];
    }
}

/// [`backward_step`] on a task's own variables `own` (ids from `r0`), reading every other variable
/// from `finished`.
fn backward_step_within(
    s: &SnodeNum,
    own: &mut [f64],
    r0: usize,
    finished: &[f64],
    v: &mut Vec<f64>,
) {
    let end = r0 + own.len();
    let value = |own: &[f64], i: usize| {
        if (r0..end).contains(&i) {
            own[i - r0]
        } else {
            finished[i]
        }
    };
    v.clear();
    v.extend(s.block_vars.iter().map(|&i| own[i - r0]));
    v.extend(s.panel_vars.iter().map(|&i| value(own, i)));
    backward_panel_and_block(s, v);
    for (k, &i) in s.block_vars.iter().enumerate() {
        own[i - r0] = v[k];
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::sparse::Coo;

    fn lcg(seed: &mut u64) -> f64 {
        *seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((*seed >> 11) as f64) / (1u64 << 53) as f64 - 0.5
    }

    /// tridiag(-1, 2, -1): eigenvalues 2 − 2cos(kπ/(n+1)), k = 1..n.
    fn tridiag(n: usize) -> Csr {
        let mut coo = Coo::new(n, n);
        for i in 0..n {
            coo.push(i, i, 2.0);
            if i > 0 {
                coo.push(i, i - 1, -1.0);
            }
            if i + 1 < n {
                coo.push(i, i + 1, -1.0);
            }
        }
        coo.assemble()
    }

    fn shifted(a: &Csr, sigma: f64) -> Csr {
        let n = a.nrows();
        let mut coo = Coo::new(n, n);
        for r in 0..n {
            let (cols, vals) = a.row(r);
            for (&c, &v) in cols.iter().zip(vals) {
                coo.push(r, c, v);
            }
        }
        for i in 0..n {
            coo.push(i, i, -sigma);
        }
        coo.assemble()
    }

    /// The block-diagonal matrix of `parts`, in order.
    #[cfg(feature = "parallel")]
    fn block_diagonal(parts: &[&Csr]) -> Csr {
        let n: usize = parts.iter().map(|p| p.nrows()).sum();
        let mut coo = Coo::new(n, n);
        let mut base = 0;
        for p in parts {
            for r in 0..p.nrows() {
                let (cols, vals) = p.row(r);
                for (&c, &v) in cols.iter().zip(vals) {
                    coo.push(base + r, base + c, v);
                }
            }
            base += p.nrows();
        }
        coo.assemble()
    }

    /// `[[v, v], [v, v]]`: singular, refused when its second unknown is eliminated.
    #[cfg(feature = "parallel")]
    fn singular_pair(v: f64) -> Csr {
        let mut coo = Coo::new(2, 2);
        for (r, c) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
            coo.push(r, c, v);
        }
        coo.assemble()
    }

    /// `a` with one more unknown, a copy of unknown `p` (its row, its column and its diagonal). The
    /// copy's entries receive exactly the updates `p`'s do, so once `p` is eliminated its pivot is
    /// exactly zero: the matrix is singular and refused at the root of the copy's subtree.
    #[cfg(feature = "parallel")]
    fn with_twin(a: &Csr, p: usize) -> Csr {
        let n = a.nrows();
        let mut coo = Coo::new(n + 1, n + 1);
        for r in 0..n {
            let (cols, vals) = a.row(r);
            for (&c, &v) in cols.iter().zip(vals) {
                coo.push(r, c, v);
                if c == p {
                    coo.push(r, n, v);
                }
                if r == p {
                    coo.push(n, c, v);
                }
                if r == p && c == p {
                    coo.push(n, n, v);
                }
            }
        }
        coo.assemble()
    }

    /// Random sparse symmetric matrix with a stored diagonal.
    fn random_sym(n: usize, extra_per_row: usize, seed: u64) -> Csr {
        let mut s = seed;
        let mut coo = Coo::new(n, n);
        for i in 0..n {
            coo.push(i, i, 4.0 + lcg(&mut s));
        }
        for i in 0..n {
            for _ in 0..extra_per_row {
                let j = ((lcg(&mut s) + 0.5) * n as f64) as usize % n;
                if i != j {
                    let v = lcg(&mut s);
                    coo.push(i, j, v);
                    coo.push(j, i, v);
                }
            }
        }
        coo.assemble()
    }

    fn factor(a: &Csr, ordering: DirectOrdering, opts: &LdltOptions) -> LdltFactor {
        let sym = SymbolicLdlt::analyze(a, ordering).expect("analyze");
        sym.factor(a, opts).expect("factor")
    }

    fn max_abs(a: &Csr) -> f64 {
        let mut m = 0.0f64;
        for r in 0..a.nrows() {
            let (_, vals) = a.row(r);
            for &v in vals {
                m = m.max(v.abs());
            }
        }
        m
    }

    /// Residual gate ‖A·x − b‖∞ ≤ tol·‖A‖·(‖x‖∞ + ‖b‖∞-ish).
    fn check_solve(a: &Csr, f: &LdltFactor, seed: u64, tol_scale: f64) {
        let n = a.nrows();
        let mut s = seed;
        let x_true: Vec<f64> = (0..n).map(|_| lcg(&mut s)).collect();
        let mut b = vec![0.0; n];
        a.spmv(&x_true, &mut b);
        let x = f.solve(&b);
        let mut ax = vec![0.0; n];
        a.spmv(&x, &mut ax);
        let xin: f64 = x.iter().fold(0.0f64, |m, &v| m.max(v.abs()));
        let tol = tol_scale * (n as f64) * f64::EPSILON * max_abs(a) * xin.max(1.0);
        for i in 0..n {
            assert!(
                (ax[i] - b[i]).abs() <= tol,
                "solve residual row {i}: {} vs tol {tol}",
                (ax[i] - b[i]).abs()
            );
        }
    }

    #[test]
    fn etree_matches_hand_example() {
        // Davis, Direct Methods, ch. 4 style: pattern chosen so the tree is
        // hand-checkable. Lower entries: (1,0),(2,1),(3,0),(3,2).
        let mut coo = Coo::new(4, 4);
        for i in 0..4 {
            coo.push(i, i, 4.0);
        }
        for (r, c) in [(1usize, 0usize), (2, 1), (3, 0), (3, 2)] {
            coo.push(r, c, -1.0);
            coo.push(c, r, -1.0);
        }
        let a = coo.assemble();
        let iperm: Vec<usize> = (0..4).collect();
        let ladj = build_lower_adj((0..4).map(|r| a.row(r).0), &iperm);
        let parent = etree(&ladj);
        // col 0: first lower neighbor is row 1 → parent 1; col 1 → 2; col 2 → 3.
        assert_eq!(parent, vec![1, 2, 3, NONE]);
    }

    /// Random undirected graphs with a few hubs, so elements overlap and degrees tie.
    fn random_graph(n: usize, seed: u64) -> Vec<Vec<usize>> {
        let mut s = seed;
        let mut pick = |k: usize| (((lcg(&mut s) + 0.5) * k as f64) as usize).min(k - 1);
        let mut g = vec![Vec::new(); n];
        for i in 0..n {
            for _ in 0..3 {
                let j = if pick(8) == 0 {
                    pick(n.min(4))
                } else {
                    pick(n)
                };
                g[i].push(j);
                g[j].push(i);
            }
        }
        g
    }

    /// The order every published drape was solved in: least approximate degree, then lowest index, with
    /// the quotient graph's sets written out.
    #[test]
    fn the_ordering_is_minimum_approximate_degree_with_ties_to_the_lowest_index() {
        use std::collections::BTreeSet;
        for (n, seed) in [(1, 1), (2, 2), (9, 3), (64, 4), (150, 5), (331, 6)] {
            let graph = random_graph(n, seed);
            let mut adj: Vec<BTreeSet<usize>> =
                graph.iter().map(|l| l.iter().copied().collect()).collect();
            let mut elements: Vec<BTreeSet<usize>> = Vec::new();
            let mut degree: Vec<usize> = Vec::new();
            for (i, l) in adj.iter_mut().enumerate() {
                l.remove(&i);
                degree.push(l.len());
            }
            let mut live: BTreeSet<usize> = (0..n).collect();
            let mut want = Vec::new();
            while let Some(p) = live.iter().copied().min_by_key(|&i| (degree[i], i)) {
                live.remove(&p);
                want.push(p);
                let mut lp = adj[p].clone();
                for e in elements.iter().filter(|e| e.contains(&p)) {
                    lp.extend(e);
                }
                lp.remove(&p);
                elements.retain(|e| !e.contains(&p) && !e.is_subset(&lp));
                for &i in &lp {
                    adj[i].retain(|v| *v != p && !lp.contains(v));
                    let outside: usize = elements
                        .iter()
                        .filter(|e| e.contains(&i))
                        .map(|e| e.difference(&lp).count())
                        .sum();
                    degree[i] = (adj[i].len() + lp.len() - 1 + outside).min(live.len());
                }
                for a in &mut adj {
                    a.remove(&p);
                }
                elements.push(lp);
            }
            assert_eq!(amd_symmetric_graph(graph), want, "n = {n}");
        }
    }

    /// Supernodes, tree and fill against an elimination written out on a dense pattern, for vertices of
    /// three, two or one free coordinates.
    #[test]
    fn the_analysis_of_vertex_blocks_matches_elimination_column_by_column() {
        for (vertices, seed) in [(1, 1), (12, 2), (40, 3), (90, 4)] {
            let graph = random_graph(vertices, seed);
            let mut first = vec![0];
            for v in 0..vertices {
                first.push(first[v] + [3, 3, 2, 3, 1][v % 5]);
            }
            let n = first[vertices];
            let mut coo = Coo::new(n, n);
            for v in 0..vertices {
                for &w in graph[v].iter().chain([&v]) {
                    for r in first[v]..first[v + 1] {
                        for c in first[w]..first[w + 1] {
                            coo.push(r, c, 1.0);
                        }
                    }
                }
            }
            let a = coo.assemble();
            let base = amd_symmetric_graph(graph)
                .into_iter()
                .flat_map(|v| first[v]..first[v + 1])
                .collect();
            let s = SymbolicLdlt::analyze_with_permutation(&a, base).unwrap();
            let mut full = vec![vec![false; n]; n]; // full[c][r], in elimination order
            for c in 0..n {
                for &r in a.row(s.perm[c]).0 {
                    full[c][s.iperm[r]] = true;
                }
            }
            let mut below: Vec<Vec<usize>> = Vec::new();
            for c in 0..n {
                let rows: Vec<usize> = (c + 1..n).filter(|&r| full[c][r]).collect();
                for &r in &rows {
                    for &q in &rows {
                        full[r][q] = true;
                    }
                }
                below.push(rows);
            }
            assert_eq!(s.nnz_l, n + below.iter().map(Vec::len).sum::<usize>());
            let joins =
                |c: usize| below[c].first() == Some(&(c + 1)) && below[c][1..] == below[c + 1][..];
            let mut at = 0;
            for (id, sn) in s.snodes.iter().enumerate() {
                assert_eq!(sn.col_start, at);
                at += sn.width;
                assert!((sn.col_start..at - 1).all(joins) && (at == n || !joins(at - 1)));
                assert_eq!(sn.panel, below[at - 1]);
                let parent = sn.panel.first().map_or(NONE, |&r| {
                    s.snodes
                        .iter()
                        .position(|p| (p.col_start..p.col_start + p.width).contains(&r))
                        .unwrap()
                });
                assert_eq!(sn.parent, parent);
                assert!(parent == NONE || s.snodes[parent].children.contains(&id));
            }
            assert_eq!(at, n);
        }
    }

    /// `trailing_update` gives every entry of the lower triangle the bits of one subtraction per pivot in
    /// pivot order, for every shape of tile, strip and task, and touches nothing above the diagonal.
    #[cfg(not(feature = "frankentorch"))]
    #[test]
    fn a_tiled_update_has_the_bits_of_one_pivot_at_a_time() {
        let mut s = 41;
        for (m, lo, hi, np) in [
            (9, 1, 9, 1),
            (23, 6, 23, 6),
            (31, 8, 14, 7),
            (61, 17, 58, 13),
            (300, 270, 300, 263),
        ] {
            let mut f: Vec<f64> = (0..m * m).map(|_| lcg(&mut s)).collect();
            for c in lo..hi {
                f[c * m..c * m + c].fill(f64::NAN);
            }
            let pivots: Vec<(usize, f64)> = (0..np).map(|k| (k, 1.0 + 3.0 * lcg(&mut s))).collect();
            let mut want = f.clone();
            for c in lo..hi {
                for &(k, d) in &pivots {
                    let cj = d * f[k * m + c];
                    for r in c..m {
                        want[c * m + r] -= f[k * m + r] * cj;
                    }
                }
            }
            for columns in [4, 8, (hi - lo).next_multiple_of(4)] {
                let mut got = f.clone();
                let (left, right) = got.split_at_mut(lo * m);
                let right = &mut right[..(hi - lo) * m];
                trailing_update(left, right, m, lo, &pivots, columns, &mut Vec::new());
                assert!(
                    got.iter()
                        .zip(&want)
                        .all(|(a, b)| a.to_bits() == b.to_bits()),
                    "m {m}, columns {lo}..{hi}, {np} pivots, {columns} a task"
                );
            }
        }
    }

    /// A dense front wide enough for several pivot blocks has the bits of the textbook right-looking
    /// elimination; one whose blocks are interrupted by 2×2 and searched pivots still solves.
    #[test]
    fn a_wide_front_eliminated_in_blocks_matches_one_pivot_at_a_time() {
        let n = 150;
        // `paired(r)`: unknowns `r`, `r + 1` hold nothing on the diagonal and little but each other.
        let dense = |paired: &dyn Fn(usize) -> bool| {
            let in_pair = |r: usize| paired(r) || r > 0 && paired(r - 1);
            let mut coo = Coo::new(n, n);
            let mut s = 9;
            for r in 0..n {
                let sign = if r % 7 == 3 { -40.0 } else { 40.0 };
                coo.push(r, r, if in_pair(r) { 0.0 } else { sign });
                for c in 0..r {
                    let small = if in_pair(r) || in_pair(c) { 1e-6 } else { 1.0 };
                    let mate = r == c + 1 && paired(c);
                    let v = if mate { 1.0 } else { small * lcg(&mut s) };
                    coo.push(r, c, v);
                    coo.push(c, r, v);
                }
            }
            coo.assemble()
        };
        let opts = LdltOptions::default();
        #[cfg(not(feature = "frankentorch"))]
        {
            let a = dense(&|_| false);
            let f = factor(&a, DirectOrdering::Natural, &opts);
            assert_eq!((f.snodes.len(), f.stats().pivots_1x1), (1, n));
            let mut w: Vec<Vec<f64>> = (0..n).map(|c| a.row(c).1.to_vec()).collect();
            for k in 0..n {
                let d = w[k][k];
                for x in &mut w[k][k + 1..] {
                    *x /= d;
                }
                let column = w[k].clone();
                for (c, target) in w.iter_mut().enumerate().skip(k + 1) {
                    let cj = d * column[c];
                    for r in c..n {
                        target[r] -= column[r] * cj;
                    }
                }
                assert!(
                    matches!(f.snodes[0].d[k], DBlock::Single(p) if p.to_bits() == d.to_bits())
                );
                let l = &f.snodes[0].l[k * n..(k + 1) * n];
                assert!((k + 1..n).all(|r| l[r].to_bits() == column[r].to_bits()));
            }
        }
        let a = dense(&|r| [5, 40, 63, 101].contains(&r));
        let f = factor(&a, DirectOrdering::Natural, &opts);
        assert_eq!((f.stats().pivots_2x2, f.stats().pivots_1x1), (4, n - 8));
        check_solve(&a, &f, 17, 64.0);
    }

    #[test]
    fn amd_is_a_permutation_on_assorted_graphs() {
        for a in [
            tridiag(17),
            random_sym(40, 3, 7),
            crate::sparse::tests::laplacian_2d(8),
        ] {
            let p = amd_order(&a);
            let n = a.nrows();
            let mut seen = vec![false; n];
            for &v in &p {
                assert!(v < n && !seen[v], "amd emitted a non-permutation");
                seen[v] = true;
            }
        }
    }

    #[test]
    fn amd_beats_natural_ordering_on_the_arrow_matrix() {
        // Arrow pointing the WRONG way: dense first row/column. Natural
        // ordering eliminates column 0 first and fills completely; any
        // minimum-degree ordering eliminates the pendant nodes first and
        // keeps L linear in n.
        let n = 200;
        let mut coo = Coo::new(n, n);
        for i in 0..n {
            coo.push(i, i, 4.0);
        }
        for j in 1..n {
            coo.push(0, j, -1.0);
            coo.push(j, 0, -1.0);
        }
        let a = coo.assemble();
        let nat = SymbolicLdlt::analyze(&a, DirectOrdering::Natural).unwrap();
        let amd = SymbolicLdlt::analyze(&a, DirectOrdering::Amd).unwrap();
        assert!(
            nat.nnz_l() > n * (n - 1) / 4,
            "natural ordering should fill catastrophically (got {})",
            nat.nnz_l()
        );
        assert!(
            amd.nnz_l() < 4 * n,
            "amd must keep the arrow sparse (got {})",
            amd.nnz_l()
        );
        println!(
            "{{\"suite\":\"fs-sparse-direct\",\"case\":\"amd-vs-natural-arrow\",\"nnz_l_natural\":{},\"nnz_l_amd\":{},\"verdict\":\"pass\"}}",
            nat.nnz_l(),
            amd.nnz_l()
        );
    }

    #[test]
    fn spd_tridiagonal_solve_and_inertia() {
        let n = 50;
        let a = tridiag(n);
        let f = factor(&a, DirectOrdering::Amd, &LdltOptions::default());
        assert_eq!(
            f.inertia(),
            Inertia {
                positive: n,
                negative: 0
            }
        );
        assert_eq!(f.stats().pivots_2x2, 0, "SPD must factor with 1x1 pivots");
        check_solve(&a, &f, 11, 8.0);
    }

    #[test]
    fn zero_diagonal_indefinite_needs_the_2x2_path() {
        // [[0,1],[1,0]] — eigenvalues ±1; no 1×1 pivot exists.
        let mut coo = Coo::new(2, 2);
        coo.push(0, 1, 1.0);
        coo.push(1, 0, 1.0);
        let a = coo.assemble();
        let f = factor(&a, DirectOrdering::Natural, &LdltOptions::default());
        assert_eq!(
            f.inertia(),
            Inertia {
                positive: 1,
                negative: 1
            }
        );
        assert_eq!(f.stats().pivots_2x2, 1);
        check_solve(&a, &f, 3, 8.0);

        // MUTATION CONTROL: with 2×2 pivots disabled, the same matrix must
        // REFUSE with the named breakdown — proving the 2×2 path is
        // load-bearing, not decorative.
        let sym = SymbolicLdlt::analyze(&a, DirectOrdering::Natural).unwrap();
        let opts = LdltOptions {
            allow_2x2: false,
            ..LdltOptions::default()
        };
        let err = sym.factor(&a, &opts).unwrap_err();
        assert!(
            matches!(err, LdltError::PivotBreakdown { .. }),
            "expected pivot breakdown, got {err}"
        );
        assert!(err.to_string().contains("FS-SPARSE-DIRECT-PIVOT-BREAKDOWN"));
    }

    #[test]
    fn saddle_point_kkt_inertia() {
        // [[A, Bᵀ],[B, 0]] with A = 2·I₃ SPD, B = [[1,0,0],[0,1,0]] full
        // row rank → inertia (3, 2) by the standard KKT result.
        let mut coo = Coo::new(5, 5);
        for i in 0..3 {
            coo.push(i, i, 2.0);
        }
        for (bi, &c) in [0usize, 1usize].iter().enumerate() {
            coo.push(3 + bi, c, 1.0);
            coo.push(c, 3 + bi, 1.0);
        }
        let a = coo.assemble();
        let f = factor(&a, DirectOrdering::Amd, &LdltOptions::default());
        assert_eq!(
            f.inertia(),
            Inertia {
                positive: 3,
                negative: 2
            }
        );
        check_solve(&a, &f, 5, 8.0);
    }

    #[test]
    fn inertia_certifies_analytic_eigenvalue_counts_across_shifts() {
        // THE spectrum-slicing seed property: for K = tridiag(-1,2,-1) the
        // eigenvalues are λ_k = 2 − 2cos(kπ/(n+1)), so the inertia of
        // K − σI must equal the analytic counts on both sides of σ.
        let n = 60;
        let k_mat = tridiag(n);
        let sym = SymbolicLdlt::analyze(&k_mat, DirectOrdering::Amd).unwrap();
        for sigma in [0.1, 0.5, 1.0, 2.0, 3.7] {
            let a = shifted(&k_mat, sigma);
            let f = sym.factor(&a, &LdltOptions::default()).expect("factor");
            let below = (1..=n)
                .filter(|&k| {
                    2.0 - 2.0 * (k as f64 * std::f64::consts::PI / (n as f64 + 1.0)).cos() < sigma
                })
                .count();
            assert_eq!(
                f.inertia(),
                Inertia {
                    positive: n - below,
                    negative: below
                },
                "inertia mismatch at sigma={sigma}"
            );
        }
        println!(
            "{{\"suite\":\"fs-sparse-direct\",\"case\":\"inertia-vs-analytic\",\"shifts\":5,\"verdict\":\"pass\"}}"
        );
    }

    #[test]
    fn reconstruction_and_solve_on_random_symmetric_matrices() {
        for (n, extra, seed) in [(12usize, 2usize, 1u64), (40, 3, 2), (80, 5, 3)] {
            let a = random_sym(n, extra, seed);
            let f = factor(&a, DirectOrdering::Amd, &LdltOptions::default());
            assert_eq!(f.inertia().positive + f.inertia().negative, n);
            check_solve(&a, &f, seed ^ 0xABCD, 64.0);
        }
    }

    #[test]
    fn indefinite_random_matrices_solve_within_gate() {
        // Indefinite: flip diagonal signs on alternating rows.
        for (n, seed) in [(30usize, 21u64), (70, 22)] {
            let base = random_sym(n, 3, seed);
            let mut coo = Coo::new(n, n);
            for r in 0..n {
                let (cols, vals) = base.row(r);
                for (&c, &v) in cols.iter().zip(vals) {
                    if r == c && r % 2 == 1 {
                        coo.push(r, c, -v);
                    } else {
                        coo.push(r, c, v);
                    }
                }
            }
            let a = coo.assemble();
            let f = factor(&a, DirectOrdering::Amd, &LdltOptions::default());
            assert!(f.inertia().negative >= n / 4, "should be indefinite");
            check_solve(&a, &f, seed ^ 0x77, 64.0);
        }
    }

    #[test]
    fn factorization_is_bitwise_deterministic() {
        let a = random_sym(60, 4, 0xDE7);
        let sym = SymbolicLdlt::analyze(&a, DirectOrdering::Amd).unwrap();
        let f1 = sym.factor(&a, &LdltOptions::default()).unwrap();
        let f2 = sym.factor(&a, &LdltOptions::default()).unwrap();
        assert_eq!(f1.perm, f2.perm);
        for (s1, s2) in f1.snodes.iter().zip(&f2.snodes) {
            assert_eq!(s1.block_vars, s2.block_vars);
            assert!(
                s1.l.iter()
                    .zip(&s2.l)
                    .all(|(x, y)| x.to_bits() == y.to_bits()),
                "L values must be bitwise identical"
            );
        }
        let b: Vec<f64> = (0..60).map(|i| f64::from(i) - 30.0).collect();
        let x1 = f1.solve(&b);
        let x2 = f2.solve(&b);
        assert!(x1.iter().zip(&x2).all(|(a, b)| a.to_bits() == b.to_bits()));
        println!(
            "{{\"suite\":\"fs-sparse-direct\",\"case\":\"bitwise-determinism\",\"verdict\":\"pass\"}}"
        );
    }

    #[test]
    fn mirror_walk_reports_the_first_missing_entry_even_with_empty_rows() {
        for bits in 0..512 {
            let mut entries = Coo::new(3, 3);
            let present = |i: usize| (bits & (1 << i)) != 0;
            for i in (0..9).filter(|&i| present(i)) {
                entries.push(i / 3, i % 3, 1.);
            }
            let a = entries.assemble();
            let result = SymbolicLdlt::analyze(&a, DirectOrdering::Natural);
            let missing = (0..9).find(|&i| present(i) && !present(i % 3 * 3 + i / 3));
            if let Some(i) = missing {
                assert_eq!(
                    result.unwrap_err(),
                    LdltError::StructurallyAsymmetric {
                        row: i / 3,
                        col: i % 3
                    }
                );
            } else {
                assert!(Arc::ptr_eq(&result.unwrap().pattern, a.pattern()));
            }
        }
    }

    #[test]
    fn symbolic_reuse_rejects_pattern_mismatch() {
        let a = tridiag(10);
        let sym = SymbolicLdlt::analyze(&a, DirectOrdering::Amd).unwrap();
        // Same pattern, different values (a shift) → accepted.
        let shifted_a = shifted(&a, 0.25);
        assert!(sym.factor(&shifted_a, &LdltOptions::default()).is_ok());
        // Different pattern → typed refusal.
        let b = tridiag(11);
        assert_eq!(
            sym.factor(&b, &LdltOptions::default()).unwrap_err(),
            LdltError::PatternMismatch
        );
        // An unused trailing column changes the domain, but neither index array.
        let identity = Csr::identity(2);
        let sym = SymbolicLdlt::analyze(&identity, DirectOrdering::Natural).unwrap();
        let wide = Csr::from_parts(2, 3, vec![0, 1, 2], vec![0, 1], vec![1., 1.]);
        assert!(matches!(
            sym.factor(&wide, &LdltOptions::default()),
            Err(LdltError::PatternMismatch)
        ));
    }

    #[test]
    fn named_refusals_fire() {
        // Not square.
        let mut coo = Coo::new(2, 3);
        coo.push(0, 0, 1.0);
        let rect = coo.assemble();
        assert!(matches!(
            SymbolicLdlt::analyze(&rect, DirectOrdering::Amd),
            Err(LdltError::NotSquare { nrows: 2, ncols: 3 })
        ));
        // Structurally asymmetric.
        let mut coo = Coo::new(2, 2);
        coo.push(0, 0, 1.0);
        coo.push(1, 1, 1.0);
        coo.push(0, 1, 1.0);
        let asym = coo.assemble();
        assert!(matches!(
            SymbolicLdlt::analyze(&asym, DirectOrdering::Amd),
            Err(LdltError::StructurallyAsymmetric { row: 0, col: 1 })
        ));
        // Non-finite entry.
        let mut coo = Coo::new(2, 2);
        coo.push(0, 0, 1.0);
        coo.push(1, 1, f64::NAN);
        let nan = coo.assemble();
        let sym = SymbolicLdlt::analyze(&nan, DirectOrdering::Amd).unwrap();
        assert!(matches!(
            sym.factor(&nan, &LdltOptions::default()),
            Err(LdltError::NonFiniteEntry { row: 1, col: 1 })
        ));
        // Numerically singular (an exactly zero matrix with stored pattern).
        let mut coo = Coo::new(3, 3);
        for i in 0..3 {
            coo.push(i, i, 0.0);
        }
        let zero = coo.assemble();
        let sym = SymbolicLdlt::analyze(&zero, DirectOrdering::Amd).unwrap();
        assert!(matches!(
            sym.factor(&zero, &LdltOptions::default()),
            Err(LdltError::PivotBreakdown { .. })
        ));
        // Invalid options.
        let a = tridiag(3);
        let sym = SymbolicLdlt::analyze(&a, DirectOrdering::Amd).unwrap();
        let bad = LdltOptions {
            pivot_threshold: 0.9,
            ..LdltOptions::default()
        };
        assert!(matches!(
            sym.factor(&a, &bad),
            Err(LdltError::InvalidOptions { .. })
        ));
        // Intermediate Schur complement overflow must refuse instead of accepting ±inf as a pivot.
        let mut coo = Coo::new(2, 2);
        coo.push(0, 0, 1e305);
        coo.push(0, 1, 1e307);
        coo.push(1, 0, 1e307);
        coo.push(1, 1, 1e305);
        let schur_overflow = coo.assemble();
        let sym_so = SymbolicLdlt::analyze(&schur_overflow, DirectOrdering::Natural).unwrap();
        assert!(matches!(
            sym_so.factor(&schur_overflow, &LdltOptions::default()),
            Err(LdltError::PivotBreakdown { .. })
        ));
        // Overflowing 2x2 determinant must refuse instead of dividing by ±inf into zeroed L/D⁻¹.
        let mut coo = Coo::new(2, 2);
        coo.push(0, 1, 1e200);
        coo.push(1, 0, 1e200);
        let det_overflow = coo.assemble();
        let sym_do = SymbolicLdlt::analyze(&det_overflow, DirectOrdering::Natural).unwrap();
        assert!(matches!(
            sym_do.factor(&det_overflow, &LdltOptions::default()),
            Err(LdltError::PivotBreakdown { .. })
        ));
    }

    #[test]
    fn empty_and_singleton_matrices() {
        let empty = Coo::new(0, 0).assemble();
        let f = factor(&empty, DirectOrdering::Amd, &LdltOptions::default());
        assert_eq!(f.solve(&[]), Vec::<f64>::new());
        assert_eq!(
            f.inertia(),
            Inertia {
                positive: 0,
                negative: 0
            }
        );

        let mut coo = Coo::new(1, 1);
        coo.push(0, 0, -3.0);
        let one = coo.assemble();
        let f = factor(&one, DirectOrdering::Natural, &LdltOptions::default());
        assert_eq!(
            f.inertia(),
            Inertia {
                positive: 0,
                negative: 1
            }
        );
        let x = f.solve(&[6.0]);
        assert!((x[0] + 2.0).abs() < 1e-15);
    }

    /// With the `parallel` feature, independent subtrees are factored as tasks and large panel
    /// updates are split; on one thread the pass is serial. Every thread count gives the same bits:
    /// L, D, inertia, statistics, solves, and the refusal a serial pass meets first.
    #[cfg(feature = "parallel")]
    #[test]
    fn thread_count_changes_no_bit_of_a_factorization_or_its_refusal() {
        let on = |threads: usize, run: &(dyn Fn() -> String + Sync)| {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(run)
        };
        // Two singular 2×2 blocks in different subtrees: the serial pass refuses at the first.
        let grid = crate::sparse::tests::laplacian_2d(20);
        let cases = [
            crate::sparse::tests::laplacian_2d(60),
            shifted(&crate::sparse::tests::laplacian_2d(40), 0.37),
            random_sym(2000, 3, 0xBEEF),
            block_diagonal(&[&grid, &singular_pair(1.0), &grid, &singular_pair(2.0)]),
            // Large enough for subtree tasks in the solves too (each of at least SOLVE_TASK_ENTRIES).
            crate::sparse::tests::laplacian_2d(160),
        ];
        let solve_tasks = on(4, &|| {
            let a = &cases[4];
            let sym = SymbolicLdlt::analyze(a, DirectOrdering::Amd).unwrap();
            format!(
                "{}",
                sym.factor(a, &LdltOptions::default()).unwrap().tasks.len()
            )
        });
        assert_ne!(
            solve_tasks, "0",
            "the large grid's solves run subtree tasks"
        );
        let large = SymbolicLdlt::analyze(&cases[4], DirectOrdering::Amd).unwrap();
        assert!(
            large
                .snodes
                .iter()
                .any(|s| s.panel.len() * s.panel.len() * s.width >= PANEL_PARALLEL_WORK),
            "the large grid has a front whose panel update is split"
        );
        let mut split = 0;
        for (case, a) in cases.iter().enumerate() {
            let sym = SymbolicLdlt::analyze(a, DirectOrdering::Amd).unwrap();
            let b: Vec<f64> = (0..a.nrows()).map(|i| (i % 17) as f64 - 8.0).collect();
            let run = || match sym.factor(a, &LdltOptions::default()) {
                Ok(f) => {
                    let x: Vec<u64> = f.solve(&b).iter().map(|v| v.to_bits()).collect();
                    format!("{:?} {:?} {:?} {x:?}", f.snodes, f.inertia, f.stats)
                }
                Err(e) => format!("refused: {e:?}"),
            };
            let serial = on(1, &run);
            assert_eq!(serial, on(4, &run), "case {case}");
            assert_eq!(serial, on(3, &run), "case {case}");
            assert_eq!(serial.starts_with("refused"), case == 3, "case {case}");
            split += usize::from(on(4, &|| format!("{}", sym.subtree_tasks().len())) != "0");
        }
        assert!(split >= 3, "subtree tasks ran in {split} cases");
    }

    /// What the test above does not reach. With natural ordering each block of a block-diagonal
    /// matrix keeps its place in the assembly tree, so a singular block is refused where it is put: a
    /// singular pair (light) inside a subtree task, a grid with a twin unknown (heavy) at its root,
    /// outside the tasks. Every thread count must report the refusal a serial pass meets first: the
    /// lower of two task failures, a failure outside the tasks before a task's, and a task's before
    /// one outside. A saddle-point system (its constraints have no diagonal) needs delayed and 2×2
    /// pivots and is large enough for subtree tasks in its solves; it must give the same bits too.
    #[cfg(feature = "parallel")]
    #[test]
    fn thread_count_keeps_the_first_refusal_and_delayed_pivots_to_the_bit() {
        fn on<T: Send>(threads: usize, run: impl FnOnce() -> T + Send) -> T {
            rayon::ThreadPoolBuilder::new()
                .num_threads(threads)
                .build()
                .unwrap()
                .install(run)
        }
        let small = crate::sparse::tests::laplacian_2d(4);
        let grid = crate::sparse::tests::laplacian_2d(20);
        let twin = with_twin(&grid, grid.nrows() - 1);
        let pair = singular_pair(1.0);
        // The blocks (a small positive definite one first, so no refusal is at supernode 0), and
        // whether blocks 1 and 3 (both singular) are refused inside a task.
        let cases = [
            ([&small, &pair, &grid, &pair, &grid], [true, true]),
            ([&small, &twin, &grid, &pair, &grid], [false, true]),
            ([&small, &pair, &grid, &twin, &grid], [true, false]),
        ];
        for (case, (parts, inside)) in cases.iter().enumerate() {
            let a = block_diagonal(parts);
            let sym = SymbolicLdlt::analyze(&a, DirectOrdering::Natural).unwrap();
            let starts: Vec<usize> = parts
                .iter()
                .scan(0, |at, p| {
                    *at += p.nrows();
                    Some(*at - p.nrows())
                })
                .collect();
            // The supernode holding a block's last unknown: the root of its subtree.
            let root = |block: usize| {
                let col = sym.iperm[starts[block] + parts[block].nrows() - 1];
                sym.snodes
                    .iter()
                    .position(|s| (s.col_start..s.col_start + s.width).contains(&col))
                    .unwrap()
            };
            let tasks = on(4, || sym.subtree_tasks());
            let task = |sid: usize| {
                tasks
                    .iter()
                    .position(|&(first, last)| (first..=last).contains(&sid))
            };
            let (first, second) = (root(1), root(3));
            assert!(
                first > 0 && first < second,
                "case {case}: {first}, {second}"
            );
            assert_eq!(
                [task(first).is_some(), task(second).is_some()],
                *inside,
                "case {case}: roots {first}, {second} in {tasks:?}"
            );
            if *inside == [true, true] {
                assert_ne!(task(first), task(second), "case {case}: two tasks fail");
            }
            let run = || {
                let e = sym
                    .factor(&a, &LdltOptions::default())
                    .expect_err("a singular block is refused");
                format!("{e:?}")
            };
            let serial = on(1, run);
            let column =
                (starts[1]..starts[2]).any(|c| serial.contains(&format!("orig_col: {c},")));
            assert!(
                column,
                "case {case}: the first singular block is refused: {serial}"
            );
            assert_eq!(serial, on(3, run), "case {case}");
            assert_eq!(serial, on(4, run), "case {case}");
        }

        // A saddle point on a grid of n unknowns. Constraints between neighbouring unknowns, with no
        // diagonal, are delayed until a neighbour is eliminated. Pairs of unknowns coupled to each
        // other with no diagonal, and only weakly (1e-3) to the grid, admit no 1×1 pivot and need a
        // 2×2 one. Inertia (n + pairs, constraints + pairs).
        let k = 160;
        let h = crate::sparse::tests::laplacian_2d(k);
        let n = h.nrows();
        let edges = |offset: usize| -> Vec<usize> {
            (offset..n - 1)
                .step_by(8)
                .filter(|i| (i + 1) % k != 0)
                .collect()
        };
        let (constraints, pairs) = (edges(0), edges(4));
        let size = n + constraints.len() + 2 * pairs.len();
        let mut coo = Coo::new(size, size);
        for r in 0..n {
            let (cols, vals) = h.row(r);
            for (&c, &v) in cols.iter().zip(vals) {
                coo.push(r, c, v);
            }
        }
        let mut couple = |r: usize, c: usize, v: f64| {
            coo.push(r, c, v);
            coo.push(c, r, v);
        };
        for (j, &i) in constraints.iter().enumerate() {
            couple(n + j, i, 1.0);
            couple(n + j, i + 1, -1.0);
        }
        let base = n + constraints.len();
        for (j, &i) in pairs.iter().enumerate() {
            let (p, q) = (base + 2 * j, base + 2 * j + 1);
            couple(p, q, 1.0);
            couple(p, i, 1e-3);
            couple(q, i + 1, 1e-3);
        }
        let kkt = coo.assemble();
        let sym = SymbolicLdlt::analyze(&kkt, DirectOrdering::Amd).unwrap();
        let b: Vec<f64> = (0..kkt.nrows()).map(|i| (i % 13) as f64 - 6.0).collect();
        let run = || {
            let f = sym.factor(&kkt, &LdltOptions::default()).unwrap();
            let x: Vec<u64> = f.solve(&b).iter().map(|v| v.to_bits()).collect();
            let bits = format!("{:?} {:?} {:?} {x:?}", f.snodes, f.inertia, f.stats);
            (bits, f.inertia(), f.stats, f.tasks.len())
        };
        let serial = on(1, run);
        assert_eq!(
            serial.1,
            Inertia {
                positive: n + pairs.len(),
                negative: constraints.len() + pairs.len()
            }
        );
        assert!(
            serial.2.pivots_delayed > 0 && serial.2.pivots_2x2 > 0,
            "{:?}",
            serial.2
        );
        let four = on(4, run);
        assert!(
            four.3 >= 2,
            "the saddle point's solves run {} tasks",
            four.3
        );
        assert_eq!(serial.0, four.0);
        assert_eq!(serial.0, on(3, run).0);
    }

    #[test]
    fn grid_laplacian_factors_under_both_orderings_with_fill_recorded() {
        let a = crate::sparse::tests::laplacian_2d(16); // 256 unknowns
        let nat = SymbolicLdlt::analyze(&a, DirectOrdering::Natural).unwrap();
        let amd = SymbolicLdlt::analyze(&a, DirectOrdering::Amd).unwrap();
        let f = amd.factor(&a, &LdltOptions::default()).unwrap();
        assert_eq!(f.inertia().negative, 0, "grid Laplacian is SPD");
        check_solve(&a, &f, 31, 64.0);
        println!(
            "{{\"suite\":\"fs-sparse-direct\",\"case\":\"grid-fill\",\"n\":256,\"nnz_l_natural\":{},\"nnz_l_amd\":{},\"supernodes\":{},\"max_front\":{},\"verdict\":\"pass\"}}",
            nat.nnz_l(),
            amd.nnz_l(),
            f.stats().supernodes,
            f.stats().max_front_dim
        );
    }

    #[cfg(feature = "frankentorch")]
    #[test]
    fn frankentorch_schur_update_matches_scalar_across_1x1_2x2_and_delayed_pivots() {
        let k_elim = 17;
        let wf = 20; // 3 delayed columns sit between k_elim and wf
        let panel = 45; // non-multiple of FT_SCHUR_BLOCK_COLS (32)
        let m = wf + panel;
        let mut left = vec![0.0_f64; wf * m];
        for c in 0..k_elim {
            for r in wf..m {
                left[c * m + r] = (((r * 37 + c * 19) % 101) as f64 - 50.0) * 0.02;
            }
        }
        let mut deferred = Vec::new();
        let mut c = 0;
        while c < k_elim {
            if c + 1 < k_elim && (c == 3 || c == 9 || c == 14) {
                let a: Vec<f64> = (0..panel)
                    .map(|i| (((i * 23 + c * 11) % 89) as f64 - 44.0) * 0.03)
                    .collect();
                let b: Vec<f64> = (0..panel)
                    .map(|i| (((i * 41 + c * 13) % 97) as f64 - 48.0) * 0.03)
                    .collect();
                deferred.push(Deferred::Two { col: c, a, b });
                c += 2;
            } else {
                let d = if c % 3 == 0 { -2.5 } else { 1.75 } + 0.1 * c as f64;
                deferred.push(Deferred::One { col: c, d });
                c += 1;
            }
        }

        let initial_right: Vec<f64> = (0..panel * m)
            .map(|i| (((i * 17) % 113) as f64 - 56.0) * 0.05)
            .collect();
        let mut expected = initial_right.clone();
        for idx in 0..panel {
            let jc = wf + idx;
            let dst = &mut expected[idx * m + jc..idx * m + m];
            for p in &deferred {
                match p {
                    Deferred::One { col, d } => {
                        let k = *col;
                        let src = &left[k * m + jc..(k + 1) * m];
                        let cj = d * src[0];
                        for (x, &s) in dst.iter_mut().zip(src) {
                            *x -= s * cj;
                        }
                    }
                    Deferred::Two { col, a, b } => {
                        let k = *col;
                        let (aj, bj) = (a[idx], b[idx]);
                        let sa = &left[k * m + jc..(k + 1) * m];
                        let sb = &left[(k + 1) * m + jc..(k + 2) * m];
                        for ((x, &u), &w) in dst.iter_mut().zip(sa).zip(sb) {
                            *x -= u * aj + w * bj;
                        }
                    }
                }
            }
        }

        let mut actual_serial = initial_right.clone();
        schur_trailing_update_frankentorch(
            &left,
            &mut actual_serial,
            m,
            wf,
            panel,
            panel,
            &deferred,
            false,
        );
        let mut actual = initial_right;
        schur_trailing_update_frankentorch(
            &left,
            &mut actual,
            m,
            wf,
            panel,
            panel,
            &deferred,
            true,
        );
        assert_eq!(
            actual.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            actual_serial
                .iter()
                .map(|v| v.to_bits())
                .collect::<Vec<_>>(),
            "parallel and serial schur_trailing_update_frankentorch must be bit-identical"
        );

        // Upper triangle and rows < wf must remain bit-for-bit untouched; lower triangle matches <= 1e-12.
        let mut max_lower_err = 0.0_f64;
        for idx in 0..panel {
            let jc = wf + idx;
            for r in 0..jc {
                assert_eq!(
                    actual[idx * m + r].to_bits(),
                    expected[idx * m + r].to_bits(),
                    "untouched entry ({r}, {jc}) modified"
                );
            }
            for r in jc..m {
                let err = (actual[idx * m + r] - expected[idx * m + r]).abs();
                max_lower_err = max_lower_err.max(err);
            }
        }
        assert!(
            max_lower_err < 1e-12,
            "schur_trailing_update_frankentorch (square panel) max_lower_err {max_lower_err} >= 1e-12"
        );

        // Rectangular mid-front flush (n_rows > n_cols, nb = 9 >= 2*4 triggers heavy-light pairing)
        // with shifted pivot slice `block_start..block_end` and non-multiple-of-4 pivot count (17).
        let block_start = 5usize;
        let block_end = 22usize; // 17 fast-path 1x1 pivots (4x4 + 1 tail)
        let rect_wf = 157usize; // 135 trailing fully-summed cols (9 blocks -> heavy-light pairing)
        let rect_m = 182usize; // 160 trailing rows (135 fully-summed + 25 panel rows below)
        let mut f_rect: Vec<f64> = (0..rect_m * rect_m)
            .map(|i| (((i * 29) % 107) as f64 - 53.0) * 0.02)
            .collect();
        let rect_pivots: Vec<(usize, f64)> = (block_start..block_end)
            .map(|col| {
                (
                    col,
                    if col % 2 == 0 { 1.5 } else { -2.25 } + 0.05 * col as f64,
                )
            })
            .collect();
        let mut f_expected = f_rect.clone();
        for jc in block_end..rect_wf {
            let (l, r) = f_expected.split_at_mut(jc * rect_m);
            let dst = &mut r[jc..rect_m];
            for &(col, d) in &rect_pivots {
                let src = &l[col * rect_m + jc..(col + 1) * rect_m];
                let cj = d * src[0];
                for (x, &s) in dst.iter_mut().zip(src) {
                    *x -= s * cj;
                }
            }
        }
        let mut f_rect_serial = f_rect.clone();
        flush_ft_fully_summed_block(
            &mut f_rect_serial,
            rect_m,
            rect_wf,
            block_end,
            &rect_pivots,
            false,
        );
        flush_ft_fully_summed_block(&mut f_rect, rect_m, rect_wf, block_end, &rect_pivots, true);
        assert_eq!(
            f_rect.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            f_rect_serial
                .iter()
                .map(|v| v.to_bits())
                .collect::<Vec<_>>(),
            "heavy-light paired parallel flush must be bit-identical to serial flush"
        );
        let mut max_rect_err = 0.0_f64;
        for c in 0..rect_m {
            for r in 0..rect_m {
                let in_target = c >= block_end && c < rect_wf && r >= c;
                if in_target {
                    max_rect_err = max_rect_err
                        .max((f_rect[r + c * rect_m] - f_expected[r + c * rect_m]).abs());
                } else {
                    assert_eq!(
                        f_rect[r + c * rect_m].to_bits(),
                        f_expected[r + c * rect_m].to_bits(),
                        "rectangular flush modified untouched entry ({r}, {c})"
                    );
                }
            }
        }
        assert!(
            max_rect_err < 1e-12,
            "flush_ft_fully_summed_block max_rect_err {max_rect_err} >= 1e-12"
        );
    }

    #[test]
    fn front_scratch_ignores_nan_poisoned_upper_triangle_and_packed_updates_match() {
        // Build an indefinite KKT saddle-point matrix that triggers 1×1 pivots, 2×2 pivots, AND
        // delayed pivots (including unsorted child extend-add maps).
        let n_primal = 18usize;
        let n_dual = 6usize;
        let n = n_primal + n_dual;
        let mut coo = Coo::new(n, n);
        // Zero-diagonal blocks in the primal/dual coupling force 2×2 and delayed pivots.
        for i in 0..n_primal {
            let diag = if i % 5 == 0 {
                0.0
            } else {
                4.0 + 0.1 * (i as f64)
            };
            if diag != 0.0 {
                coo.push(i, i, diag);
            }
            if i + 1 < n_primal {
                coo.push(i, i + 1, -1.25);
                coo.push(i + 1, i, -1.25);
            }
            if i + 3 < n_primal {
                coo.push(i, i + 3, 0.45);
                coo.push(i + 3, i, 0.45);
            }
        }
        for c in 0..n_dual {
            let row = n_primal + c;
            for k in 0..3 {
                let col = (c * 3 + k) % n_primal;
                let w = 1.0 + 0.25 * (k as f64);
                coo.push(row, col, w);
                coo.push(col, row, w);
            }
            // Extra cross-coupling so multiple supernodes delay into a common ancestor.
            let col2 = (c * 3 + 5) % n_primal;
            coo.push(row, col2, -0.7);
            coo.push(col2, row, -0.7);
        }
        let a = coo.assemble();
        let sym = SymbolicLdlt::analyze(&a, DirectOrdering::Amd).unwrap();
        let opts = LdltOptions::default();
        let rhs: Vec<f64> = (0..n).map(|i| ((i as f64) * 0.37).sin()).collect();

        // Clean zeroed scratch factorization.
        FRONT_SCRATCH_CACHE.with(|cell| {
            let mut g = cell.borrow_mut();
            g.f.clear();
            g.f.resize(n * n, 0.0);
        });
        let fac_clean = sym.factor(&a, &opts).expect("clean saddle-point factor");
        assert!(
            fac_clean.stats().pivots_2x2 > 0 || fac_clean.stats().pivots_delayed > 0,
            "test matrix must exercise 2×2 or delayed pivots"
        );
        let x_clean = fac_clean.solve(&rhs);

        // Pre-poison the thread-local dense front buffer with NaN so ANY unguarded read of a
        // strict upper-triangle slot (including during scatter, packed extend-add, mirror_block,
        // swap_sym, rank1_update_block, apply_deferred_column, L harvest, or Update harvest)
        // immediately poisons the factorization or solution.
        FRONT_SCRATCH_CACHE.with(|cell| {
            let mut g = cell.borrow_mut();
            g.f.clear();
            g.f.resize(n * n, f64::NAN);
        });
        let fac_poison = sym
            .factor(&a, &opts)
            .expect("NaN-poisoned upper triangle must never leak into factorization");
        let x_poison = fac_poison.solve(&rhs);

        assert_eq!(fac_poison.inertia(), fac_clean.inertia());
        assert_eq!(
            x_poison.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            x_clean.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "NaN-poisoned scratch must yield bitwise-identical solution to clean scratch"
        );
        let mut ax = vec![0.0_f64; n];
        a.spmv(&x_poison, &mut ax);
        let rel_res = ax
            .iter()
            .zip(&rhs)
            .map(|(u, v)| (u - v).abs())
            .fold(0.0_f64, f64::max);
        assert!(rel_res < 1e-12, "residual {rel_res} >= 1e-12");
    }
}
