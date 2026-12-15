//! Sparse assembly and the symmetric direct solver.
//!
//! Provenance: `Coo` and `Csr` are lifted from frankensim `crates/fs-sparse/src/lib.rs` at commit
//! `93fc9b26f618bea6ebac6534f1d33c715d8a1c92` (MIT + rider), without the BSR/SELL formats, the x86 FMA
//! dispatch (the portable loop is bit-identical) or the interop features; [`direct`] is that crate's
//! LDLᵀ. Assembly orders triplets as a stable sort by (row, col) would, duplicates summed in insertion
//! order, so the matrix is a pure function of the logical insertion sequence. (Changed from the lift:
//! the global stable sort is two stable counting passes, by column then by row, the same order in linear
//! time; a garment's assembly spent a quarter of its time sorting, and with self-contact the pattern
//! changes almost every Newton iteration.)

pub mod advanced;
pub mod direct;
pub mod precond;

use std::sync::Arc;

pub use direct::{
    DirectOrdering, FactorStats, Inertia, LdltError, LdltFactor, LdltOptions, SymbolicLdlt,
    amd_order,
};

/// Triplet staging buffer; duplicate (row, col) entries accumulate.
#[derive(Debug, Clone, Default)]
pub struct Coo {
    nrows: usize,
    ncols: usize,
    rows: Vec<usize>,
    cols: Vec<usize>,
    vals: Vec<f64>,
}

impl Coo {
    /// Empty staging buffer with fixed dimensions.
    #[must_use]
    pub fn new(nrows: usize, ncols: usize) -> Coo {
        Coo {
            nrows,
            ncols,
            rows: Vec::new(),
            cols: Vec::new(),
            vals: Vec::new(),
        }
    }

    /// Stages one contribution.
    ///
    /// # Panics
    /// On an out-of-range index (a mis-indexed element is a programmer error).
    pub fn push(&mut self, row: usize, col: usize, val: f64) {
        assert!(
            row < self.nrows && col < self.ncols,
            "coo push ({row},{col}) outside {}x{}",
            self.nrows,
            self.ncols
        );
        self.rows.push(row);
        self.cols.push(col);
        self.vals.push(val);
    }

    /// Number of staged triplets.
    #[must_use]
    pub fn staged(&self) -> usize {
        self.vals.len()
    }

    /// Canonical deterministic assembly into CSR.
    #[must_use]
    pub fn assemble(&self) -> Csr {
        let nnz_staged = self.vals.len();
        // A stable counting pass by column, then one by row: the order of a stable sort by (row, col),
        // in linear time.
        let by_col = counting_pass(&self.cols, self.ncols, 0..nnz_staged);
        let order = counting_pass(&self.rows, self.nrows, by_col.iter().copied());
        let mut row_ptr = vec![0usize; self.nrows + 1];
        let mut col_idx = Vec::new();
        let mut vals = Vec::new();
        let mut i = 0;
        while i < nnz_staged {
            let (r, c) = (self.rows[order[i]], self.cols[order[i]]);
            let mut acc = self.vals[order[i]];
            i += 1;
            while i < nnz_staged && self.rows[order[i]] == r && self.cols[order[i]] == c {
                acc += self.vals[order[i]];
                i += 1;
            }
            row_ptr[r + 1] += 1;
            col_idx.push(c);
            vals.push(acc);
        }
        for r in 0..self.nrows {
            row_ptr[r + 1] += row_ptr[r];
        }
        Csr {
            pattern: Arc::new(CsrPattern {
                nrows: self.nrows,
                ncols: self.ncols,
                row_ptr,
                col_idx,
            }),
            vals,
        }
    }
}

/// The staged indices of `input`, stably reordered by `keys[i]` (each `< nkeys`).
fn counting_pass(
    keys: &[usize],
    nkeys: usize,
    input: impl ExactSizeIterator<Item = usize> + Clone,
) -> Vec<usize> {
    let mut next = vec![0usize; nkeys + 1];
    for i in input.clone() {
        next[keys[i] + 1] += 1;
    }
    for k in 0..nkeys {
        next[k + 1] += next[k];
    }
    let mut out = vec![0usize; input.len()];
    for i in input {
        out[next[keys[i]]] = i;
        next[keys[i]] += 1;
    }
    out
}

/// A fixed CSR pattern filled in place. Each value goes straight to its slot; a slot starts at −0.0
/// (the identity of IEEE addition: −0.0 + v = v for every v) and sums its contributions in insertion
/// order, so the result equals [`Coo::assemble`] of the same insertion sequence bit for bit, without
/// staging or sorting triplets. Every slot of the pattern must receive at least one contribution for
/// that equality (an untouched slot stays −0.0 where `Coo` would have no entry).
#[derive(Debug, Clone)]
pub struct CsrFill {
    csr: Csr,
}

impl CsrFill {
    /// The pattern of `pattern`, every value −0.0.
    #[must_use]
    pub fn new(pattern: &Csr) -> CsrFill {
        Self::from_pattern(&pattern.pattern)
    }

    pub(crate) fn from_pattern(pattern: &Arc<CsrPattern>) -> CsrFill {
        CsrFill {
            csr: Csr {
                pattern: Arc::clone(pattern),
                vals: vec![-0.0; pattern.col_idx.len()],
            },
        }
    }

    /// Adds `val` at (row, col).
    ///
    /// # Panics
    /// When (row, col) is not in the pattern (a mis-indexed element is a programmer error).
    pub fn add(&mut self, row: usize, col: usize, val: f64) {
        assert!(
            self.try_add(row, col, val),
            "csr fill: ({row},{col}) is not in the pattern"
        );
    }

    /// Accumulate an existing entry, leaving a missing coupling for late insertion.
    pub(crate) fn try_add(&mut self, row: usize, col: usize, val: f64) -> bool {
        let Some(slot) = self.csr.position(row, col) else {
            return false;
        };
        self.add_at(slot, val);
        true
    }

    /// Adds `val` at `slot`, the position of an entry in the pattern's value array (as returned by
    /// [`Csr::position`] on a matrix of the same structure). The same addition as [`CsrFill::add`]
    /// at that entry, without searching its row.
    ///
    /// # Panics
    /// When `slot` is outside the pattern.
    pub fn add_at(&mut self, slot: usize, val: f64) {
        self.csr.vals[slot] += val;
    }

    /// Extend a partially filled matrix after the last indexed addition. Previously
    /// cached slot numbers no longer apply, and new sums start at negative zero.
    pub(crate) fn include_entries(&mut self, extra: &mut Vec<(usize, usize)>) {
        self.csr.insert_entries(extra);
    }

    /// The value array, in slot order, for filling slots directly. Each slot must still receive its
    /// contributions in insertion order for the [`Coo::assemble`] equality.
    pub fn values_mut(&mut self) -> &mut [f64] {
        &mut self.csr.vals
    }

    /// The filled matrix.
    #[must_use]
    pub fn finish(self) -> Csr {
        self.csr
    }
}

/// Compressed sparse row; within each row, column indices are strictly ascending.
#[derive(Debug, Clone, PartialEq)]
pub struct Csr {
    pattern: Arc<CsrPattern>,
    vals: Vec<f64>,
}

// Slots and symbolic factors depend only on these indices. New contacts
// replace the pattern in one matrix without changing any other assembly.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CsrPattern {
    nrows: usize,
    ncols: usize,
    row_ptr: Vec<usize>,
    col_idx: Vec<usize>,
}

impl CsrPattern {
    pub(crate) fn columns(&self, row: usize) -> &[usize] {
        &self.col_idx[self.row_ptr[row]..self.row_ptr[row + 1]]
    }
}

impl Csr {
    pub(crate) fn pattern(&self) -> &Arc<CsrPattern> {
        &self.pattern
    }

    /// Builds from raw parts, validating the canonical invariant.
    ///
    /// # Panics
    /// On a malformed or non-canonical structure.
    #[must_use]
    pub fn from_parts(
        nrows: usize,
        ncols: usize,
        row_ptr: Vec<usize>,
        col_idx: Vec<usize>,
        vals: Vec<f64>,
    ) -> Csr {
        assert_eq!(
            row_ptr.len(),
            nrows + 1,
            "row_ptr must have nrows+1 entries"
        );
        assert_eq!(row_ptr[0], 0, "row_ptr must start at 0");
        assert_eq!(row_ptr[nrows], col_idx.len(), "row_ptr end must equal nnz");
        assert_eq!(col_idx.len(), vals.len(), "col_idx/vals length mismatch");
        for r in 0..nrows {
            assert!(
                row_ptr[r] <= row_ptr[r + 1],
                "row_ptr must be monotone (row {r})"
            );
            let cols = &col_idx[row_ptr[r]..row_ptr[r + 1]];
            for w in cols.windows(2) {
                assert!(w[0] < w[1], "row {r}: columns must be strictly ascending");
            }
            if let Some(&last) = cols.last() {
                assert!(last < ncols, "row {r}: column {last} out of range {ncols}");
            }
        }
        Csr {
            pattern: Arc::new(CsrPattern {
                nrows,
                ncols,
                row_ptr,
                col_idx,
            }),
            vals,
        }
    }

    /// The n × n identity.
    #[must_use]
    pub fn identity(n: usize) -> Csr {
        Csr {
            pattern: Arc::new(CsrPattern {
                nrows: n,
                ncols: n,
                row_ptr: (0..=n).collect(),
                col_idx: (0..n).collect(),
            }),
            vals: vec![1.0; n],
        }
    }

    /// Rows.
    #[must_use]
    pub fn nrows(&self) -> usize {
        self.pattern.nrows
    }

    /// Columns.
    #[must_use]
    pub fn ncols(&self) -> usize {
        self.pattern.ncols
    }

    /// Stored nonzeros.
    #[must_use]
    pub fn nnz(&self) -> usize {
        self.vals.len()
    }

    /// Where (row, col) is stored in the value array, or `None` when it is not in the pattern.
    #[must_use]
    pub fn position(&self, row: usize, col: usize) -> Option<usize> {
        if row >= self.nrows() {
            return None;
        }
        let k = self.pattern.columns(row).binary_search(&col).ok()?;
        Some(self.pattern.row_ptr[row] + k)
    }

    /// Whether `other` has the same dimensions and the same entries in the same positions (values
    /// are not compared).
    #[must_use]
    pub fn same_structure(&self, other: &Csr) -> bool {
        self.pattern == other.pattern
    }

    /// One row's (columns, values).
    #[must_use]
    pub fn row(&self, r: usize) -> (&[usize], &[f64]) {
        let span = self.pattern.row_ptr[r]..self.pattern.row_ptr[r + 1];
        (&self.pattern.col_idx[span.clone()], &self.vals[span])
    }

    /// This matrix's pattern with the positions `extra` added (sorted and deduplicated in place), every
    /// value zero: the structure [`Coo::assemble`] gives when both are pushed, to fill with [`CsrFill`].
    ///
    /// # Panics
    /// When an extra position lies outside the matrix.
    #[must_use]
    pub fn with_entries(&self, extra: &mut Vec<(usize, usize)>) -> Csr {
        let mut result = self.clone();
        result.insert_entries(extra);
        result.vals.fill(0.0);
        result
    }

    fn insert_entries(&mut self, extra: &mut Vec<(usize, usize)>) {
        let old = &self.pattern;
        extra.sort_unstable();
        extra.dedup();
        assert!(
            extra.last().is_none_or(|&(r, _)| r < old.nrows)
                && extra.iter().all(|&(_, c)| c < old.ncols),
            "an extra entry lies outside the matrix"
        );
        // Most contact blocks already lie in the element stencil. Copy whole
        // runs between genuinely new positions, without summing existing values.
        let mut missing = extra
            .iter()
            .filter_map(|&(r, c)| {
                let k = old.columns(r).binary_search(&c).err()?;
                Some((r, c, old.row_ptr[r] + k))
            })
            .peekable();
        if missing.peek().is_none() {
            return;
        }
        let mut row_ptr = Vec::with_capacity(old.nrows + 1);
        let mut cols = Vec::with_capacity(self.nnz() + extra.len());
        let mut vals = Vec::with_capacity(cols.capacity());
        let mut start = 0;
        for (r, c, end) in missing {
            while row_ptr.len() <= r {
                row_ptr.push(old.row_ptr[row_ptr.len()] + (cols.len() - start));
            }
            cols.extend_from_slice(&old.col_idx[start..end]);
            vals.extend_from_slice(&self.vals[start..end]);
            cols.push(c);
            vals.push(-0.0);
            start = end;
        }
        let added = cols.len() - start;
        row_ptr.extend(old.row_ptr[row_ptr.len()..].iter().map(|p| p + added));
        cols.extend_from_slice(&old.col_idx[start..]);
        vals.extend_from_slice(&self.vals[start..]);
        self.pattern = Arc::new(CsrPattern {
            nrows: old.nrows,
            ncols: old.ncols,
            row_ptr,
            col_idx: cols,
        });
        self.vals = vals;
    }

    /// Value access; zero if not stored.
    #[must_use]
    pub fn get(&self, r: usize, c: usize) -> f64 {
        let (cols, vals) = self.row(r);
        cols.binary_search(&c).map_or(0.0, |k| vals[k])
    }

    /// `y = A·x`, each row accumulated in ascending-column order (multiply, then add: wasm has no fused
    /// multiply-add, and its software `fma` is ~7× slower).
    ///
    /// # Panics
    /// On mismatched lengths.
    pub fn spmv(&self, x: &[f64], y: &mut [f64]) {
        assert_eq!(x.len(), self.ncols(), "spmv: x length must equal ncols");
        assert_eq!(y.len(), self.nrows(), "spmv: y length must equal nrows");
        for (r, out) in y.iter_mut().enumerate() {
            let (cols, vals) = self.row(r);
            let mut acc = 0.0f64;
            for (&c, &v) in cols.iter().zip(vals) {
                acc += v * x[c];
            }
            *out = acc;
        }
    }

    /// Dense expansion (tests).
    #[must_use]
    pub fn to_dense(&self) -> Vec<f64> {
        let mut d = vec![0.0; self.nrows() * self.ncols()];
        for r in 0..self.nrows() {
            let (cols, vals) = self.row(r);
            for (&c, &v) in cols.iter().zip(vals) {
                d[r * self.ncols() + c] = v;
            }
        }
        d
    }

    /// The stored values, in row-major CSR order (the pattern is unchanged).
    pub fn values_mut(&mut self) -> &mut [f64] {
        &mut self.vals
    }

    /// Exports this matrix into `ftx-core`'s canonical SPD/Laplacian CSR representation without
    /// altering sparsity order or floating-point values.
    #[must_use]
    pub fn to_core_sparse(&self) -> ftx_core::sparse::SparseCsr {
        ftx_core::sparse::SparseCsr {
            nrows: self.nrows(),
            ncols: self.ncols(),
            row_ptr: self.pattern.row_ptr.clone(),
            col_idx: self.pattern.col_idx.clone(),
            vals: self.vals.clone(),
        }
    }
}

impl From<&ftx_core::sparse::SparseCsr> for Csr {
    fn from(core: &ftx_core::sparse::SparseCsr) -> Self {
        Csr::from_parts(
            core.nrows,
            core.ncols,
            core.row_ptr.clone(),
            core.col_idx.clone(),
            core.vals.clone(),
        )
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The 5-point Laplacian on an n × n grid (the lifted solver tests use it).
    pub(crate) fn laplacian_2d(n: usize) -> Csr {
        let dim = n * n;
        let mut coo = Coo::new(dim, dim);
        for i in 0..n {
            for j in 0..n {
                let u = i * n + j;
                coo.push(u, u, 4.0);
                if i > 0 {
                    coo.push(u, u - n, -1.0);
                }
                if i + 1 < n {
                    coo.push(u, u + n, -1.0);
                }
                if j > 0 {
                    coo.push(u, u - 1, -1.0);
                }
                if j + 1 < n {
                    coo.push(u, u + 1, -1.0);
                }
            }
        }
        coo.assemble()
    }

    #[test]
    fn fill_equals_coo_bit_for_bit() {
        // duplicates in an awkward order, signed zeros and values whose sum depends on the order
        let pushes: [(usize, usize, f64); 9] = [
            (1, 0, 1e16),
            (0, 0, -0.0),
            (1, 0, 1.0),
            (0, 1, 0.1),
            (1, 0, -1e16),
            (0, 1, 0.2),
            (1, 1, -0.0),
            (1, 1, -0.0),
            (0, 1, 0.3),
        ];
        let mut coo = Coo::new(2, 2);
        for &(r, c, v) in &pushes {
            coo.push(r, c, v);
        }
        let want = coo.assemble();
        let mut fill = CsrFill::new(&want);
        for &(r, c, v) in &pushes {
            fill.add(r, c, v);
        }
        let got = fill.finish();
        assert!(Arc::ptr_eq(&got.pattern, &want.pattern));
        let bits = |c: &Csr| c.vals.iter().map(|v| v.to_bits()).collect::<Vec<_>>();
        assert_eq!(bits(&got), bits(&want), "{:?} vs {:?}", got.vals, want.vals);
    }

    #[test]
    fn late_entries_preserve_existing_sums_and_new_signed_zeros() {
        let mut coo = Coo::new(5, 6);
        coo.push(0, 2, -0.);
        coo.push(2, 4, 1e16);
        coo.push(4, 0, 4.);
        let pattern = coo.assemble();
        let mut fill = CsrFill {
            csr: pattern.clone(),
        };
        let late = [
            (2, 4, -1e16),
            (2, 4, 1.),
            (4, 5, -0.),
            (0, 0, 2.),
            (2, 1, 3.),
            (2, 0, -0.),
            (0, 5, 1.),
            (3, 2, 4.),
        ];
        let mut extra = late.map(|(r, c, _)| (r, c)).to_vec();
        fill.include_entries(&mut extra);
        for (r, c, v) in late {
            fill.add(r, c, v);
            coo.push(r, c, v);
        }
        let want = coo.assemble();
        let got = fill.finish();
        assert!(got.same_structure(&want));
        assert!(!Arc::ptr_eq(&got.pattern, &pattern.pattern));
        assert_eq!(pattern.nnz(), 3);
        assert_eq!(pattern.position(0, 0), None);
        assert_eq!(
            got.vals.iter().map(|x| x.to_bits()).collect::<Vec<_>>(),
            want.vals.iter().map(|x| x.to_bits()).collect::<Vec<_>>()
        );
        let empty = pattern.with_entries(&mut extra);
        assert!(empty.same_structure(&want));
        assert!(empty.vals.iter().all(|v| v.to_bits() == 0));
    }

    #[test]
    fn assembly_accumulates_duplicates_in_order() {
        let mut coo = Coo::new(2, 2);
        coo.push(1, 0, 1.0);
        coo.push(0, 1, 2.0);
        coo.push(1, 0, 3.0);
        let a = coo.assemble();
        assert_eq!(a.get(1, 0), 4.0);
        assert_eq!(a.get(0, 1), 2.0);
        assert_eq!(a.nnz(), 2);
        let mut y = [0.0; 2];
        a.spmv(&[1.0, 1.0], &mut y);
        assert_eq!(y, [2.0, 4.0]);
    }

    #[test]
    fn given_permutation_solves_like_amd() {
        let a = laplacian_2d(6);
        let b: Vec<f64> = (0..36).map(|i| f64::from(i) * 0.1 - 1.0).collect();
        let s1 = SymbolicLdlt::analyze(&a, DirectOrdering::Amd).unwrap();
        let x1 = s1.factor(&a, &LdltOptions::default()).unwrap().solve(&b);
        let perm: Vec<usize> = (0..36).rev().collect();
        let s2 = SymbolicLdlt::analyze_with_permutation(&a, perm).unwrap();
        let x2 = s2.factor(&a, &LdltOptions::default()).unwrap().solve(&b);
        for (p, q) in x1.iter().zip(&x2) {
            assert!((p - q).abs() < 1e-12);
        }
    }

    #[test]
    fn core_sparse_csr_conversion_roundtrips_and_matches_spd_solution() {
        let a = laplacian_2d(6);
        let core = a.to_core_sparse();
        let roundtrip = Csr::from(&core);
        assert_eq!(roundtrip, a);

        let b: Vec<f64> = (0..36).map(|i| f64::from(i) * 0.1 - 1.0).collect();
        let mut y_drape = vec![0.0; 36];
        a.spmv(&b, &mut y_drape);
        let y_core = core.spmv(&b);
        assert_eq!(
            y_drape.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            y_core.iter().map(|v| v.to_bits()).collect::<Vec<_>>(),
            "CSR spmv must be bit-identical across ftx-drape::sparse::Csr and ftx-core::sparse::SparseCsr"
        );

        let x_drape = SymbolicLdlt::analyze(&a, DirectOrdering::Amd)
            .unwrap()
            .factor(&a, &LdltOptions::default())
            .unwrap()
            .solve(&b);
        let x_core = core.solve_spd(&b, 1e-13, 2_000).unwrap();
        for (p, q) in x_drape.iter().zip(&x_core) {
            assert!((p - q).abs() < 1e-11, "LDLT {p} vs core SPD {q}");
        }
    }
}
