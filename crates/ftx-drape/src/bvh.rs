//! A bounding-volume hierarchy over axis-aligned boxes, for the self-contact broad phase: every pair of
//! overlapping boxes between two sets, or within one set, in sorted order.
//!
//! Provenance: lifted from frankensim `crates/fs-query/src/features.rs` (`Bvh`, `build_node`,
//! `ccd_candidates`) at commit `c991e5f90288a92dd03ee817556ad67527e1e238` (same author, MIT +
//! OpenAI/Anthropic rider). Changes: boxes are `(lo, hi)` pairs the caller has already padded (no outward
//! rounding, so the pairs are exactly those the overlap test accepts and the result equals the sweep it
//! replaces); the within-one-set query visits each unordered pair of leaves once; no pair cap and no
//! cancellation. The tree's shape never reaches the result: every overlapping pair is reported once and
//! the output is sorted.
//! The owning body-query adapter returns sorted leaf supersets, with the caller's exact box and
//! narrow-phase tests retained; it reuses this tree instead of allocating a grid over empty space.
//!
//! Immutable-topology refit is adapted from frankensim
//! `crates/fs-query/src/features/triangles.rs`, `PreparedTriangleSurface::refit_bounds`, at commit
//! `d1aea97c310fa4b6767e975af8c126f450e9f71f` (same author, MIT + OpenAI/Anthropic rider). The
//! bottom-up bound update retains this crate's box representation and sorted queries; geometry is
//! validated before publishing a new index. No source workspace dependency or cancellation adapter.

use ftx_core::{Refusal, RefusalCode, Vec3};

/// Features per leaf.
const LEAF_SIZE: usize = 8;

type Aabb = (Vec3, Vec3);

#[derive(Clone, Copy, Debug)]
enum Kind {
    Leaf { start: usize, len: usize },
    Internal { left: usize, right: usize },
}

#[derive(Clone, Copy, Debug)]
struct Node {
    bounds: Aabb,
    kind: Kind,
}

/// The hierarchy: nodes, with each leaf owning a contiguous range of `order`.
#[derive(Clone, Debug)]
pub(crate) struct Bvh<'a> {
    boxes: &'a [Aabb],
    order: Vec<usize>,
    nodes: Vec<Node>,
}

/// An owning query index over the same median-split hierarchy. Leaf candidates are a superset;
/// callers retain their exact box/narrow-phase tests. No copy of the primitive boxes is retained.
/// Used when a body's dense grid would scale with empty world volume rather than mesh size.
#[derive(Clone, Debug)]
pub(crate) struct QueryBvh {
    order: Vec<usize>,
    nodes: Vec<Node>,
}

impl QueryBvh {
    pub(crate) fn build(boxes: &[Aabb]) -> Self {
        Self::with_leaf_size(boxes, LEAF_SIZE)
    }

    /// For searches that charge every returned feature against a work limit.
    /// A singleton leaf's bounds are exactly the primitive's closed box.
    pub(crate) fn exact(boxes: &[Aabb]) -> Self {
        Self::with_leaf_size(boxes, 1)
    }

    fn with_leaf_size(boxes: &[Aabb], leaf_size: usize) -> Self {
        let bvh = Bvh::with_leaf_size(boxes, leaf_size);
        Self {
            order: bvh.order,
            nodes: bvh.nodes,
        }
    }

    /// Update primitive bounds while retaining the original leaf ownership and tree topology.
    /// The returned index is independent; any invalid input leaves the old geometry index intact.
    pub(crate) fn refitted(&self, boxes: &[Aabb]) -> Result<Self, Refusal> {
        if boxes.len() != self.order.len() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "body query refit requires unchanged primitive count",
            ));
        }
        for &(lo, hi) in boxes {
            if !lo.is_finite() || !hi.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "body query refit requires finite bounds",
                ));
            }
            if (0..3).any(|k| lo[k] > hi[k]) {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    "body query refit requires ordered bounds",
                ));
            }
        }
        let mut next = self.clone();
        // Parents precede their children in build_node, so reverse traversal visits each child
        // before its parent. Primitive identities remain unchanged even across old split planes.
        for id in (0..next.nodes.len()).rev() {
            next.nodes[id].bounds = match next.nodes[id].kind {
                Kind::Leaf { start, len } => {
                    let ids = &next.order[start..start + len];
                    ids[1..]
                        .iter()
                        .fold(boxes[ids[0]], |bounds, &i| merged(bounds, boxes[i]))
                }
                Kind::Internal { left, right } => {
                    merged(next.nodes[left].bounds, next.nodes[right].bounds)
                }
            };
        }
        Ok(next)
    }

    pub(crate) fn query(&self, bounds: Aabb, out: &mut Vec<usize>) {
        out.clear();
        if !self.nodes.is_empty() && (0..3).all(|k| bounds.0[k] <= bounds.1[k]) {
            self.visit(0, bounds, out);
        }
        out.sort_unstable();
    }

    // Median splitting bounds the recursion depth by O(log(number of primitives)). Each leaf is
    // visited once, so candidates are unique without deduplication or a collision-dropping cap.
    fn visit(&self, node: usize, bounds: Aabb, out: &mut Vec<usize>) {
        let n = self.nodes[node];
        if !overlaps(n.bounds, bounds) {
            return;
        }
        match n.kind {
            Kind::Leaf { start, len } => out.extend_from_slice(&self.order[start..start + len]),
            Kind::Internal { left, right } => {
                self.visit(left, bounds, out);
                self.visit(right, bounds, out);
            }
        }
    }
}

/// Closed boxes overlap (touching counts).
pub(crate) fn overlaps(a: Aabb, b: Aabb) -> bool {
    !(a.1.x < b.0.x
        || a.0.x > b.1.x
        || a.1.y < b.0.y
        || a.0.y > b.1.y
        || a.1.z < b.0.z
        || a.0.z > b.1.z)
}

fn merged(a: Aabb, b: Aabb) -> Aabb {
    (
        Vec3::new(a.0.x.min(b.0.x), a.0.y.min(b.0.y), a.0.z.min(b.0.z)),
        Vec3::new(a.1.x.max(b.1.x), a.1.y.max(b.1.y), a.1.z.max(b.1.z)),
    )
}

fn widest_axis(b: Aabb) -> usize {
    let span = b.1 - b.0;
    let spans = [span.x, span.y, span.z];
    let mut k = 0;
    if spans[1] > spans[k] {
        k = 1;
    }
    if spans[2] > spans[k] {
        k = 2;
    }
    k
}

impl<'a> Bvh<'a> {
    /// Builds the hierarchy by median splits on the widest axis of each node's bounds (ties broken by
    /// index, so the permutation is a pure function of the boxes).
    pub(crate) fn build(boxes: &'a [Aabb]) -> Self {
        Self::with_leaf_size(boxes, LEAF_SIZE)
    }

    fn with_leaf_size(boxes: &'a [Aabb], leaf_size: usize) -> Self {
        let mut order: Vec<usize> = (0..boxes.len()).collect();
        let mut nodes = Vec::with_capacity(boxes.len() / leaf_size * 2 + 1);
        let centres: Vec<[f64; 3]> = boxes
            .iter()
            .map(|(lo, hi)| {
                [
                    f64::midpoint(lo.x, hi.x),
                    f64::midpoint(lo.y, hi.y),
                    f64::midpoint(lo.z, hi.z),
                ]
            })
            .collect();
        if !order.is_empty() {
            build_node(boxes, &centres, &mut order, 0, &mut nodes, leaf_size);
        }
        Self {
            boxes,
            order,
            nodes,
        }
    }

    fn leaf(&self, start: usize, len: usize) -> &[usize] {
        &self.order[start..start + len]
    }

    /// Every `(i, j)` with `self`'s box `i` overlapping `other`'s box `j`, sorted.
    pub(crate) fn pairs(&self, other: &Bvh) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        if self.nodes.is_empty() || other.nodes.is_empty() {
            return out;
        }
        let mut stack = vec![(0, 0)];
        while let Some((na, nb)) = stack.pop() {
            let (a, b) = (&self.nodes[na], &other.nodes[nb]);
            if !overlaps(a.bounds, b.bounds) {
                continue;
            }
            match (a.kind, b.kind) {
                (Kind::Leaf { start: sa, len: la }, Kind::Leaf { start: sb, len: lb }) => {
                    for &i in self.leaf(sa, la) {
                        for &j in other.leaf(sb, lb) {
                            if overlaps(self.boxes[i], other.boxes[j]) {
                                out.push((i, j));
                            }
                        }
                    }
                }
                (Kind::Internal { left, right }, _) => {
                    stack.push((left, nb));
                    stack.push((right, nb));
                }
                (Kind::Leaf { .. }, Kind::Internal { left, right }) => {
                    stack.push((na, left));
                    stack.push((na, right));
                }
            }
        }
        out.sort_unstable();
        out
    }

    /// Every `(i, j)` with `i < j` whose boxes overlap, sorted.
    pub(crate) fn self_pairs(&self) -> Vec<(usize, usize)> {
        let mut out = Vec::new();
        if self.nodes.is_empty() {
            return out;
        }
        let mut stack = vec![(0, 0)];
        while let Some((na, nb)) = stack.pop() {
            let (a, b) = (&self.nodes[na], &self.nodes[nb]);
            if na == nb {
                match a.kind {
                    Kind::Leaf { start, len } => {
                        let ids = self.leaf(start, len);
                        for (k, &i) in ids.iter().enumerate() {
                            for &j in &ids[k + 1..] {
                                if overlaps(self.boxes[i], self.boxes[j]) {
                                    out.push((i.min(j), i.max(j)));
                                }
                            }
                        }
                    }
                    Kind::Internal { left, right } => {
                        stack.push((left, left));
                        stack.push((right, right));
                        stack.push((left, right));
                    }
                }
                continue;
            }
            if !overlaps(a.bounds, b.bounds) {
                continue;
            }
            match (a.kind, b.kind) {
                (Kind::Leaf { start: sa, len: la }, Kind::Leaf { start: sb, len: lb }) => {
                    for &i in self.leaf(sa, la) {
                        for &j in self.leaf(sb, lb) {
                            if overlaps(self.boxes[i], self.boxes[j]) {
                                out.push((i.min(j), i.max(j)));
                            }
                        }
                    }
                }
                (Kind::Internal { left, right }, _) => {
                    stack.push((left, nb));
                    stack.push((right, nb));
                }
                (Kind::Leaf { .. }, Kind::Internal { left, right }) => {
                    stack.push((na, left));
                    stack.push((na, right));
                }
            }
        }
        out.sort_unstable();
        out
    }
}

fn build_node(
    boxes: &[Aabb],
    centres: &[[f64; 3]],
    order: &mut [usize],
    base: usize,
    nodes: &mut Vec<Node>,
    leaf_size: usize,
) -> usize {
    let bounds = order[1..]
        .iter()
        .fold(boxes[order[0]], |acc, &i| merged(acc, boxes[i]));
    let id = nodes.len();
    nodes.push(Node {
        bounds,
        kind: Kind::Leaf {
            start: base,
            len: order.len(),
        },
    });
    if order.len() <= leaf_size {
        return id;
    }
    let k = widest_axis(bounds);
    let mid = order.len() / 2;
    order.select_nth_unstable_by(mid, |&a, &b| {
        centres[a][k]
            .total_cmp(&centres[b][k])
            .then_with(|| a.cmp(&b))
    });
    let (lo, hi) = order.split_at_mut(mid);
    let left = build_node(boxes, centres, lo, base, nodes, leaf_size);
    let right = build_node(boxes, centres, hi, base + mid, nodes, leaf_size);
    nodes[id].kind = Kind::Internal { left, right };
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A deterministic scatter of boxes, a few thousand overlapping pairs.
    fn scatter(n: usize, seed: u64) -> Vec<Aabb> {
        let mut s = seed;
        let mut next = || {
            s = s
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            ((s >> 11) as f64) / ((1u64 << 53) as f64)
        };
        (0..n)
            .map(|_| {
                let lo = Vec3::new(next(), next() * 0.3, next() * 2.0);
                let size = Vec3::new(next() * 0.15, next() * 0.15, next() * 0.15);
                (lo, lo + size)
            })
            .collect()
    }

    #[test]
    fn pairs_equal_brute_force() {
        let a = scatter(700, 1);
        let mut b = scatter(500, 2);
        b.push(a[3]); // identical boxes
        b.push((a[5].1, a[5].1 + Vec3::new(0.01, 0.01, 0.01))); // touching at a corner
        let mut brute = Vec::new();
        for (i, &p) in a.iter().enumerate() {
            for (j, &q) in b.iter().enumerate() {
                if overlaps(p, q) {
                    brute.push((i, j));
                }
            }
        }
        assert!(brute.len() > 100);
        assert_eq!(Bvh::build(&a).pairs(&Bvh::build(&b)), brute);
    }

    #[test]
    fn self_pairs_equal_brute_force() {
        let mut a = scatter(900, 3);
        a.push(a[7]);
        let mut brute = Vec::new();
        for i in 0..a.len() {
            for j in i + 1..a.len() {
                if overlaps(a[i], a[j]) {
                    brute.push((i, j));
                }
            }
        }
        assert!(brute.len() > 100);
        assert_eq!(Bvh::build(&a).self_pairs(), brute);
        assert!(Bvh::build(&[]).self_pairs().is_empty());
        assert!(Bvh::build(&a[..1]).self_pairs().is_empty());
    }

    #[test]
    fn owning_queries_retain_every_brute_force_overlap() {
        let mut boxes = scatter(900, 7);
        boxes.push(boxes[3]);
        let bvh = QueryBvh::build(&boxes);
        let exact = QueryBvh::exact(&boxes);
        let mut queries = scatter(100, 9);
        queries.push((boxes[0].0, boxes[0].0)); // exact boundary contact
        queries.push((Vec3::new(-1.0, -1.0, -1.0), Vec3::new(4.0, 4.0, 4.0)));
        let mut actual = vec![usize::MAX]; // query clears a reused buffer
        for q in queries {
            bvh.query(q, &mut actual);
            assert!(actual.windows(2).all(|w| w[0] < w[1]));
            let filtered: Vec<_> = actual
                .iter()
                .copied()
                .filter(|&i| overlaps(boxes[i], q))
                .collect();
            let expected: Vec<_> = (0..boxes.len())
                .filter(|&i| overlaps(boxes[i], q))
                .collect();
            assert_eq!(filtered, expected);
            exact.query(q, &mut actual);
            assert_eq!(actual, expected);
        }
        bvh.query((Vec3::new(1.0, 1.0, 1.0), Vec3::ZERO), &mut actual);
        assert!(actual.is_empty());
        QueryBvh::build(&[]).query((Vec3::ZERO, Vec3::ZERO), &mut actual);
        assert!(actual.is_empty());
    }

    #[test]
    fn refitted_queries_match_brute_force_across_original_split_planes() {
        let boxes = scatter(129, 19);
        let mut tree = QueryBvh::build(&boxes);
        let original_order = tree.order.clone();
        let mut actual = Vec::new();
        for phase in 1..=3 {
            // Reassign every primitive's location, then move the whole collection outside its
            // original extent. Reusing old leaf or internal bounds would lose real candidates.
            let shift = Vec3::new(10.0 * phase as f64, -3.0, 2.0 * phase as f64);
            let moved: Vec<_> = (0..boxes.len())
                .map(|i| {
                    let (lo, hi) = boxes[(37 * i + 11 * phase) % boxes.len()];
                    (lo + shift, hi + shift)
                })
                .collect();
            tree = tree.refitted(&moved).unwrap();
            assert_eq!(tree.order, original_order);
            for query in moved.iter().copied().chain([(moved[0].1, moved[0].1)]) {
                tree.query(query, &mut actual);
                assert!(actual.windows(2).all(|w| w[0] < w[1]));
                actual.retain(|&i| overlaps(moved[i], query));
                let expected: Vec<_> = (0..moved.len())
                    .filter(|&i| overlaps(moved[i], query))
                    .collect();
                assert_eq!(actual, expected);
            }
        }
        assert!(tree.refitted(&boxes[..128]).is_err());
        let mut invalid = boxes.clone();
        invalid[0].0.x = f64::NAN;
        assert_eq!(
            tree.refitted(&invalid).unwrap_err().code,
            RefusalCode::NonFinite
        );
        invalid[0] = (Vec3::new(1.0, 1.0, 1.0), Vec3::ZERO);
        assert!(tree.refitted(&invalid).is_err());
        let empty = QueryBvh::build(&[]).refitted(&[]).unwrap();
        empty.query((Vec3::ZERO, Vec3::ZERO), &mut actual);
        assert!(actual.is_empty());
    }
}
