//! Bounded annular geometry for AutoKnit. Flips use the intrinsic triangle metric;
//! a new diagonal is the length in the unfolded pair, never its spatial chord.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::intersection::{indexed_triangle_pair, validate_mesh};
use ftx_core::shaping::EaseShellMesh;
use ftx_core::sparse::SparseCoo;
use ftx_core::{Refusal, RefusalCode, Vec2, Vec3, det};

type Edge = (usize, usize);
type Incidence = BTreeMap<Edge, Vec<(usize, usize)>>;

const MAX_VERTICES: usize = 20_000;
const MAX_TRIANGLES: usize = 40_000;
const MAX_INTERSECTION_CANDIDATES: usize = 2_000_000;
const MAX_CONTOUR_FACE_VISITS: usize = 50_000_000;
const COTANGENT_ROUNDOFF: f64 = 1e-10;
/// Harmonic-time persistence threshold for filtering mesh-discretization H0 split-merge
/// micro-bubbles (`t_merge - t_split <= tau`) without collapsing genuine anatomical splits.
pub(super) const H0_HARMONIC_PERSISTENCE_TAU: f64 = 5e-3;
/// Physical coarea span cap (10 mm) guarding H0 bubble contraction so real anatomical splits
/// can never be collapsed silently even if their harmonic-time span is small.
pub(super) const H0_MAX_COLLAPSE_SPAN_M: f64 = 0.010;

fn edge(a: usize, b: usize) -> Edge {
    if a < b { (a, b) } else { (b, a) }
}

fn bad(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::DegenerateGeometry, message)
}

/// The coarea coordinate measures the contour-length-weighted mean normal
/// separation of contours. It is not a shortest geodesic or a fit prediction.
pub(super) struct AnnularField {
    pub flips: usize,
    pub min_weight: f64,
    pub height_m: f64,
    bands: Vec<CoareaBand>,
}

/// One tubular segment in a genus-zero Reeb merge tree between boundary rings and/or merge saddles.
#[derive(Debug)]
pub(super) struct ReebBranch {
    pub start_ring: Option<String>,
    pub end_ring: Option<String>,
    pub t_start: f64,
    pub t_end: f64,
    pub height_m: f64,
    pub start_centroid_x: f64,
    bands: Vec<CoareaBand>,
}

impl ReebBranch {
    /// Returns harmonic time and metric contour length at a fraction of this branch's normal span.
    pub(super) fn contour(&self, fraction: f64) -> (f64, f64) {
        sample_bands(&self.bands, self.height_m, fraction)
    }
}

/// A Reeb-graph merge saddle where two or more lower tubular branches join into one upper branch.
#[derive(Clone, Debug)]
pub(super) struct ReebMergeSaddle {
    pub harmonic_time: f64,
    pub in_branches: Vec<usize>,
    pub out_branch: usize,
}

/// A Reeb-graph split saddle tracked during the sweep for bounded H0 persistence filtering.
#[derive(Clone, Debug)]
struct ReebSplitSaddle {
    harmonic_time: f64,
    in_branch: usize,
    out_branches: Vec<usize>,
}

/// Genus-zero multi-branch harmonic Reeb merge tree (e.g., two sleeves + torso joining into a yoke,
/// or a 1-start -> N-end split shell such as a sleeveless torso knitted top-down from its upper
/// openings into the hem).
#[derive(Debug)]
pub(super) struct ReebMergeTree {
    pub flips: usize,
    pub min_weight: f64,
    pub branches: Vec<ReebBranch>,
    pub saddles: Vec<ReebMergeSaddle>,
    pub root_branch: usize,
    /// `true` when the input shell declared 1 start opening and `>= 2` terminal openings (a split
    /// shell such as `KnitShellRegion::Torso`), oriented top-down by harmonic duality (`1 - t`) so
    /// the upper openings merge into the single lower opening.
    pub reversed_top_down: bool,
    /// Number of low-persistence H0 split-merge micro-bubbles collapsed during harmonic sweeping.
    pub h0_filtered_saddles: usize,
}

/// Solved intrinsic harmonic field: either a single annular tube or a genus-zero Reeb merge tree.
pub(super) enum HarmonicField {
    Annular(AnnularField),
    MergeTree(ReebMergeTree),
}

impl HarmonicField {
    pub(super) fn build(shell: &EaseShellMesh, max_flips: usize) -> Result<Self, Refusal> {
        if shell.boundary_rings.len() == 2
            && shell.boundary_rings.iter().filter(|r| r.is_start).count() == 1
        {
            return Ok(Self::Annular(AnnularField::build(shell, max_flips)?));
        }
        Ok(Self::MergeTree(ReebMergeTree::build(shell, max_flips)?))
    }
}

fn sample_bands(bands: &[CoareaBand], height_m: f64, fraction: f64) -> (f64, f64) {
    if fraction <= 0.0 {
        let first = &bands[0];
        return (first.t0, first.p0);
    }
    if fraction >= 1.0 {
        let last = bands.last().expect("nonempty bands");
        return (last.t1, last.p1);
    }
    let target = fraction * height_m;
    let index = bands
        .partition_point(|b| b.start_m + b.height_m < target)
        .min(bands.len() - 1);
    let band = &bands[index];
    let distance = (target - band.start_m).clamp(0.0, band.height_m);
    let (mut lo, mut hi) = (0.0, 1.0);
    for _ in 0..56 {
        let mid = 0.5 * (lo + hi);
        if band.distance(mid) < distance {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    let f = 0.5 * (lo + hi);
    (
        band.t0 + f * (band.t1 - band.t0),
        band.p0 + f * (band.p1 - band.p0),
    )
}

#[derive(Debug)]
struct CoareaBand {
    t0: f64,
    t1: f64,
    p0: f64,
    p1: f64,
    d0: f64,
    d1: f64,
    start_m: f64,
    height_m: f64,
}

impl CoareaBand {
    // Integral of (d0 + x*(d1-d0))/(p0 + x*(p1-p0)) for x in [0,f].
    // d is d(area)/dt, p is contour length. Both are linear within this band.
    fn distance(&self, f: f64) -> f64 {
        let r = f * (self.p1 - self.p0) / self.p0;
        let (a, b) = if r.abs() < 1e-4 {
            // Stable analytic limit at constant perimeter; no division by a
            // nearly zero perimeter difference and no geometry modification.
            let r2 = r * r;
            let r3 = r2 * r;
            let r4 = r2 * r2;
            (
                1.0 - r / 2.0 + r2 / 3.0 - r3 / 4.0 + r4 / 5.0,
                0.5 - r / 3.0 + r2 / 4.0 - r3 / 5.0 + r4 / 6.0,
            )
        } else {
            let log = det::ln(1.0 + r);
            (log / r, (r - log) / (r * r))
        };
        (self.t1 - self.t0) * f / self.p0 * (self.d0 * a + f * (self.d1 - self.d0) * b)
    }
}

impl AnnularField {
    pub(super) fn build(shell: &EaseShellMesh, max_flips: usize) -> Result<Self, Refusal> {
        let orig_metric = admit_surface(shell)?;
        let mut idt_metric = orig_metric.clone();
        let flips = idt_metric.make_delaunay(max_flips)?;
        let mut fixed = vec![None; shell.vertices_m.len()];
        for ring in &shell.boundary_rings {
            for &v in &ring.vertices {
                fixed[v as usize] = Some(if ring.is_start { 0.0 } else { 1.0 });
            }
        }
        let (time, min_weight) = idt_metric.harmonic_time(&fixed)?;
        // Prefer slicing the intrinsic Delaunay triangulation (exact existing behavior), falling
        // back to slicing the original ear-free triangulation with the same IDT-harmonic scalar
        // field whenever an IDT flip created a constant-time boundary ear (Sharp et al. 2019).
        let idt_has_boundary_ear = idt_metric.triangles.iter().any(|&tri| {
            let t0 = time[tri[0]].min(time[tri[1]]).min(time[tri[2]]);
            let t2 = time[tri[0]].max(time[tri[1]]).max(time[tri[2]]);
            t0 == t2
        });
        let slice_metric = if idt_has_boundary_ear {
            &orig_metric
        } else {
            &idt_metric
        };
        let mut faces = Vec::with_capacity(slice_metric.triangles.len());
        for &triangle in &slice_metric.triangles {
            faces.push(SliceFace::new(triangle, slice_metric, &time)?);
        }

        // Sweeping all vertex levels checks every possible contour topology,
        // including small split/merge events between the eventual knit courses.
        let mut events = Vec::with_capacity(faces.len() * 3);
        for (i, face) in faces.iter().enumerate() {
            events.push((face.times[0], i, 1_i8));
            events.push((face.times[1], i, 0_i8));
            events.push((face.times[2], i, -1_i8));
        }
        events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut active = BTreeSet::new();
        let mut cursor = 0;
        let mut visits = 0usize;
        let mut bands = Vec::new();
        let mut height_m = 0.0;
        while cursor < events.len() {
            let t0 = events[cursor].0;
            while cursor < events.len() && events[cursor].0 == t0 {
                let (_, face, action) = events[cursor];
                if action == 1 {
                    active.insert(face);
                } else if action == -1 {
                    active.remove(&face);
                }
                cursor += 1;
            }
            if cursor == events.len() {
                break;
            }
            let t1 = events[cursor].0;
            visits = visits.checked_add(active.len()).ok_or_else(|| {
                Refusal::new(
                    RefusalCode::BudgetExceeded,
                    "AutoKnit contour work overflow",
                )
            })?;
            if visits > MAX_CONTOUR_FACE_VISITS {
                return Err(Refusal::new(
                    RefusalCode::BudgetExceeded,
                    "AutoKnit contour topology/metric sweep exceeds its bounded face work",
                )
                .repair("supply a smaller annular mesh while preserving its measured boundaries"));
            }
            let mut links: BTreeMap<Edge, Vec<Edge>> = BTreeMap::new();
            let (mut p0, mut p1, mut d0, mut d1) = (0.0, 0.0, 0.0, 0.0);
            for &i in &active {
                let face = &faces[i];
                let mut crossings = Vec::with_capacity(2);
                for (a, b) in [
                    (face.vertices[0], face.vertices[1]),
                    (face.vertices[1], face.vertices[2]),
                    (face.vertices[2], face.vertices[0]),
                ] {
                    if (time[a] <= t0 && time[b] >= t1) || (time[b] <= t0 && time[a] >= t1) {
                        crossings.push(edge(a, b));
                    }
                }
                if crossings.len() != 2 {
                    return Err(bad("harmonic shell has a degenerate iso-contour face"));
                }
                links.entry(crossings[0]).or_default().push(crossings[1]);
                links.entry(crossings[1]).or_default().push(crossings[0]);
                let l0 = face.length(t0);
                let l1 = face.length(t1);
                p0 += l0;
                p1 += l1;
                d0 += l0 / face.gradient;
                d1 += l1 / face.gradient;
            }
            require_one_cycle(&links)?;
            if [p0, p1, d0, d1].iter().any(|v| !v.is_finite() || *v <= 0.0) {
                return Err(bad(
                    "harmonic shell has an unmeasurable contour or normal span",
                ));
            }
            let mut band = CoareaBand {
                t0,
                t1,
                p0,
                p1,
                d0,
                d1,
                start_m: height_m,
                height_m: 0.0,
            };
            band.height_m = band.distance(1.0);
            if !band.height_m.is_finite() || band.height_m <= 0.0 {
                return Err(bad(
                    "harmonic shell normal-span integration is not positive and finite",
                ));
            }
            height_m += band.height_m;
            bands.push(band);
        }
        let first = bands
            .first()
            .ok_or_else(|| bad("shell has no regular harmonic bands"))?;
        let last = bands.last().expect("nonempty bands");
        if first.t0 != 0.0 || last.t1 != 1.0 || !height_m.is_finite() {
            return Err(bad(
                "harmonic contours do not cover both declared boundaries",
            ));
        }
        for ring in &shell.boundary_rings {
            let actual = if ring.is_start { first.p0 } else { last.p1 };
            if (actual - ring.perimeter_m).abs() > 1e-8 * ring.perimeter_m.max(1.0) {
                return Err(bad(
                    "intrinsic contour does not preserve its source boundary perimeter",
                ));
            }
        }
        Ok(Self {
            flips,
            min_weight,
            height_m,
            bands,
        })
    }

    /// Returns harmonic time and metric contour length at a fraction of normal span.
    pub(super) fn contour(&self, fraction: f64) -> (f64, f64) {
        sample_bands(&self.bands, self.height_m, fraction)
    }
}

struct SlabCycle {
    edges: BTreeSet<Edge>,
    bot_verts: BTreeSet<usize>,
    bot_edges: BTreeSet<Edge>,
    top_verts: BTreeSet<usize>,
    top_edges: BTreeSet<Edge>,
    p0: f64,
    p1: f64,
    d0: f64,
    d1: f64,
}

#[derive(Clone)]
struct SlabFootprint {
    top_verts: BTreeSet<usize>,
    top_edges: BTreeSet<Edge>,
}

fn extract_cycles(
    links: &BTreeMap<Edge, Vec<Edge>>,
    active: &BTreeSet<usize>,
    faces: &[SliceFace],
    time: &[f64],
    t0: f64,
    t1: f64,
) -> Result<Vec<SlabCycle>, Refusal> {
    if links.is_empty() || links.values().any(|neighbors| neighbors.len() != 2) {
        return Err(bad("AutoKnit iso-contour is open or branching"));
    }
    let mut visited: BTreeSet<Edge> = BTreeSet::new();
    let mut edge_cycle: BTreeMap<Edge, usize> = BTreeMap::new();
    let mut cycle_edges: Vec<BTreeSet<Edge>> = Vec::new();
    for &start in links.keys() {
        if !visited.insert(start) {
            continue;
        }
        let cid = cycle_edges.len();
        let mut comp = BTreeSet::new();
        let mut pending = vec![start];
        while let Some(e) = pending.pop() {
            comp.insert(e);
            edge_cycle.insert(e, cid);
            for &nbr in &links[&e] {
                if visited.insert(nbr) {
                    pending.push(nbr);
                }
            }
        }
        cycle_edges.push(comp);
    }
    let mut cycles: Vec<SlabCycle> = cycle_edges
        .into_iter()
        .map(|edges| {
            let mut bot_verts = BTreeSet::new();
            let mut bot_edges = BTreeSet::new();
            let mut top_verts = BTreeSet::new();
            let mut top_edges = BTreeSet::new();
            for &(a, b) in &edges {
                if time[a] == t0 {
                    bot_verts.insert(a);
                } else if time[b] == t0 {
                    bot_verts.insert(b);
                } else {
                    bot_edges.insert((a, b));
                }
                if time[a] == t1 {
                    top_verts.insert(a);
                } else if time[b] == t1 {
                    top_verts.insert(b);
                } else {
                    top_edges.insert((a, b));
                }
            }
            SlabCycle {
                edges,
                bot_verts,
                bot_edges,
                top_verts,
                top_edges,
                p0: 0.0,
                p1: 0.0,
                d0: 0.0,
                d1: 0.0,
            }
        })
        .collect();
    for &i in active {
        let face = &faces[i];
        let mut crossings = Vec::with_capacity(2);
        for (a, b) in [
            (face.vertices[0], face.vertices[1]),
            (face.vertices[1], face.vertices[2]),
            (face.vertices[2], face.vertices[0]),
        ] {
            if (time[a] <= t0 && time[b] >= t1) || (time[b] <= t0 && time[a] >= t1) {
                crossings.push(edge(a, b));
            }
        }
        let cid = edge_cycle[&crossings[0]];
        if edge_cycle[&crossings[1]] != cid {
            return Err(bad("AutoKnit iso-contour face bridges distinct cycles"));
        }
        let l0 = face.length(t0);
        let l1 = face.length(t1);
        cycles[cid].p0 += l0;
        cycles[cid].p1 += l1;
        cycles[cid].d0 += l0 / face.gradient;
        cycles[cid].d1 += l1 / face.gradient;
    }
    for cyc in &cycles {
        if [cyc.p0, cyc.p1, cyc.d0, cyc.d1]
            .iter()
            .any(|v| !v.is_finite() || *v <= 0.0)
        {
            return Err(bad(
                "harmonic shell branch has an unmeasurable contour or normal span",
            ));
        }
    }
    Ok(cycles)
}

impl ReebMergeTree {
    pub(super) fn build(shell: &EaseShellMesh, max_flips: usize) -> Result<Self, Refusal> {
        let orig_metric = admit_surface(shell)?;
        let start_rings: Vec<_> = shell.boundary_rings.iter().filter(|r| r.is_start).collect();
        let end_rings: Vec<_> = shell
            .boundary_rings
            .iter()
            .filter(|r| !r.is_start)
            .collect();
        let (source_rings, terminal_ring, reversed_top_down) = if start_rings.len() >= 2
            && end_rings.len() == 1
        {
            (start_rings, end_rings[0], false)
        } else if start_rings.len() == 1 && end_rings.len() >= 2 {
            // Exact harmonic duality: a genus-zero 1 -> k split shell (e.g. waist_hem splitting
            // into left_armhole, neck, right_armhole) is a k -> 1 top-down merge tree under 1-t.
            (end_rings, start_rings[0], true)
        } else {
            return Err(bad(format!(
                    "AutoKnit multi-branch synthesis requires a genus-zero merge or top-down split tree (>= 2 openings meeting 1 opening; got {} start, {} end)",
                    start_rings.len(),
                    end_rings.len()
                ))
                .repair("orient multiple openings against one opposing opening (e.g. full_upper_body, full_lower_body, or torso), or use separate annular shells / the panel drafter"));
        };
        let mut idt_metric = orig_metric.clone();
        let flips = idt_metric.make_delaunay(max_flips)?;
        let mut fixed = vec![None; shell.vertices_m.len()];
        for ring in &shell.boundary_rings {
            let is_harmonic_source = ring.is_start ^ reversed_top_down;
            for &v in &ring.vertices {
                fixed[v as usize] = Some(if is_harmonic_source { 0.0 } else { 1.0 });
            }
        }
        let (time, min_weight) = idt_metric.harmonic_time(&fixed)?;
        let idt_has_boundary_ear = idt_metric.triangles.iter().any(|&tri| {
            let t0 = time[tri[0]].min(time[tri[1]]).min(time[tri[2]]);
            let t2 = time[tri[0]].max(time[tri[1]]).max(time[tri[2]]);
            t0 == t2
        });
        let slice_metric = if idt_has_boundary_ear {
            &orig_metric
        } else {
            &idt_metric
        };
        let mut faces = Vec::with_capacity(slice_metric.triangles.len());
        for &triangle in &slice_metric.triangles {
            faces.push(SliceFace::new(triangle, slice_metric, &time)?);
        }

        let mut events = Vec::with_capacity(faces.len() * 3);
        for (i, face) in faces.iter().enumerate() {
            events.push((face.times[0], i, 1_i8));
            events.push((face.times[1], i, 0_i8));
            events.push((face.times[2], i, -1_i8));
        }
        events.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));

        let ring_centroid_x = |verts: &[u32]| -> f64 {
            verts
                .iter()
                .map(|&v| shell.vertices_m[v as usize][0])
                .sum::<f64>()
                / verts.len().max(1) as f64
        };
        let cycle_centroid_x = |cyc: &SlabCycle| -> f64 {
            let mut sum = 0.0;
            let mut cnt = 0usize;
            for &(a, b) in &cyc.edges {
                sum += 0.5 * (shell.vertices_m[a][0] + shell.vertices_m[b][0]);
                cnt += 1;
            }
            sum / cnt.max(1) as f64
        };

        let mut active = BTreeSet::new();
        let mut cursor = 0;
        let mut visits = 0usize;
        let mut branches: Vec<ReebBranch> = Vec::new();
        let mut saddles: Vec<ReebMergeSaddle> = Vec::new();
        let mut splits: Vec<ReebSplitSaddle> = Vec::new();
        let mut prev_active: Vec<(usize, SlabFootprint)> = Vec::new();
        let mut first_slab = true;
        let mut last_t1 = 0.0;

        while cursor < events.len() {
            let t0 = events[cursor].0;
            while cursor < events.len() && events[cursor].0 == t0 {
                let (_, face, action) = events[cursor];
                if action == 1 {
                    active.insert(face);
                } else if action == -1 {
                    active.remove(&face);
                }
                cursor += 1;
            }
            if cursor == events.len() {
                break;
            }
            let t1 = events[cursor].0;
            last_t1 = t1;
            visits = visits.checked_add(active.len()).ok_or_else(|| {
                Refusal::new(
                    RefusalCode::BudgetExceeded,
                    "AutoKnit contour work overflow",
                )
            })?;
            if visits > MAX_CONTOUR_FACE_VISITS {
                return Err(Refusal::new(
                    RefusalCode::BudgetExceeded,
                    "AutoKnit Reeb-graph contour sweep exceeds its bounded face work",
                )
                .repair(
                    "supply a smaller branched shell while preserving its measured boundaries",
                ));
            }
            let mut links: BTreeMap<Edge, Vec<Edge>> = BTreeMap::new();
            for &i in &active {
                let face = &faces[i];
                let mut crossings = Vec::with_capacity(2);
                for (a, b) in [
                    (face.vertices[0], face.vertices[1]),
                    (face.vertices[1], face.vertices[2]),
                    (face.vertices[2], face.vertices[0]),
                ] {
                    if (time[a] <= t0 && time[b] >= t1) || (time[b] <= t0 && time[a] >= t1) {
                        crossings.push(edge(a, b));
                    }
                }
                if crossings.len() != 2 {
                    return Err(bad("harmonic shell has a degenerate iso-contour face"));
                }
                links.entry(crossings[0]).or_default().push(crossings[1]);
                links.entry(crossings[1]).or_default().push(crossings[0]);
            }
            let cycles = extract_cycles(&links, &active, &faces, &time, t0, t1)?;
            let make_band = |cyc: &SlabCycle, start_m: f64| -> Result<CoareaBand, Refusal> {
                let mut band = CoareaBand {
                    t0,
                    t1,
                    p0: cyc.p0,
                    p1: cyc.p1,
                    d0: cyc.d0,
                    d1: cyc.d1,
                    start_m,
                    height_m: 0.0,
                };
                band.height_m = band.distance(1.0);
                if !band.height_m.is_finite() || band.height_m <= 0.0 {
                    return Err(bad(
                        "harmonic shell normal-span integration is not positive and finite",
                    ));
                }
                Ok(band)
            };

            if first_slab {
                first_slab = false;
                if t0 != 0.0 || cycles.len() != source_rings.len() {
                    return Err(bad(format!(
                        "harmonic Reeb sweep at t=0 found {} initial cycles for {} declared source rings",
                        cycles.len(),
                        source_rings.len()
                    )));
                }
                let mut matched_rings = BTreeSet::new();
                let mut next_active = Vec::with_capacity(cycles.len());
                for cyc in &cycles {
                    let ring = source_rings
                        .iter()
                        .find(|r| {
                            let rset: BTreeSet<usize> =
                                r.vertices.iter().map(|&v| v as usize).collect();
                            !cyc.bot_verts.is_empty() && cyc.bot_verts.is_subset(&rset)
                        })
                        .ok_or_else(|| {
                            bad("initial Reeb contour does not match a declared source boundary ring")
                        })?;
                    if !matched_rings.insert(ring.name.as_str()) {
                        return Err(bad(
                            "multiple initial Reeb contours matched the same start boundary ring",
                        ));
                    }
                    if (cyc.p0 - ring.perimeter_m).abs() > 1e-8 * ring.perimeter_m.max(1.0) {
                        return Err(bad(format!(
                            "start ring '{}' intrinsic contour perimeter disagrees with source boundary",
                            ring.name
                        )));
                    }
                    let band = make_band(cyc, 0.0)?;
                    let id = branches.len();
                    let height_m = band.height_m;
                    branches.push(ReebBranch {
                        start_ring: Some(ring.name.clone()),
                        end_ring: None,
                        t_start: t0,
                        t_end: t1,
                        height_m,
                        start_centroid_x: ring_centroid_x(&ring.vertices),
                        bands: vec![band],
                    });
                    next_active.push((
                        id,
                        SlabFootprint {
                            top_verts: cyc.top_verts.clone(),
                            top_edges: cyc.top_edges.clone(),
                        },
                    ));
                }
                prev_active = next_active;
                continue;
            }

            // Match previous slab branches to current slab cycles via shared crossing edges or
            // shared vertices at harmonic level t0.
            let n_prev = prev_active.len();
            let n_cur = cycles.len();
            let mut adj_prev = vec![Vec::<usize>::new(); n_prev];
            let mut adj_cur = vec![Vec::<usize>::new(); n_cur];
            for (pi, (_, fp)) in prev_active.iter().enumerate() {
                for (ci, cyc) in cycles.iter().enumerate() {
                    if !fp.top_edges.is_disjoint(&cyc.bot_edges)
                        || !fp.top_verts.is_disjoint(&cyc.bot_verts)
                    {
                        adj_prev[pi].push(ci);
                        adj_cur[ci].push(pi);
                    }
                }
            }
            let mut seen_prev = vec![false; n_prev];
            let mut seen_cur = vec![false; n_cur];
            let mut next_active = Vec::with_capacity(n_cur);

            for pi0 in 0..n_prev {
                if seen_prev[pi0] {
                    continue;
                }
                let mut comp_prev = Vec::new();
                let mut comp_cur = Vec::new();
                let mut stack_p = vec![pi0];
                seen_prev[pi0] = true;
                while let Some(p) = stack_p.pop() {
                    comp_prev.push(p);
                    for &c in &adj_prev[p] {
                        if !seen_cur[c] {
                            seen_cur[c] = true;
                            comp_cur.push(c);
                            for &p2 in &adj_cur[c] {
                                if !seen_prev[p2] {
                                    seen_prev[p2] = true;
                                    stack_p.push(p2);
                                }
                            }
                        }
                    }
                }
                match (comp_prev.len(), comp_cur.len()) {
                    (1, 1) => {
                        let bid = prev_active[comp_prev[0]].0;
                        let cyc = &cycles[comp_cur[0]];
                        let band = make_band(cyc, branches[bid].height_m)?;
                        branches[bid].height_m += band.height_m;
                        branches[bid].t_end = t1;
                        branches[bid].bands.push(band);
                        next_active.push((
                            bid,
                            SlabFootprint {
                                top_verts: cyc.top_verts.clone(),
                                top_edges: cyc.top_edges.clone(),
                            },
                        ));
                    }
                    (k, 1) if k >= 2 => {
                        let mut in_branches: Vec<usize> =
                            comp_prev.iter().map(|&p| prev_active[p].0).collect();
                        in_branches.sort_by(|&a, &b| {
                            branches[a]
                                .start_centroid_x
                                .total_cmp(&branches[b].start_centroid_x)
                                .then(a.cmp(&b))
                        });
                        let cyc = &cycles[comp_cur[0]];
                        let band = make_band(cyc, 0.0)?;
                        let out_id = branches.len();
                        let height_m = band.height_m;
                        branches.push(ReebBranch {
                            start_ring: None,
                            end_ring: None,
                            t_start: t0,
                            t_end: t1,
                            height_m,
                            start_centroid_x: cycle_centroid_x(cyc),
                            bands: vec![band],
                        });
                        saddles.push(ReebMergeSaddle {
                            harmonic_time: t0,
                            in_branches,
                            out_branch: out_id,
                        });
                        next_active.push((
                            out_id,
                            SlabFootprint {
                                top_verts: cyc.top_verts.clone(),
                                top_edges: cyc.top_edges.clone(),
                            },
                        ));
                    }
                    (1, k) if k >= 2 => {
                        let in_branch = prev_active[comp_prev[0]].0;
                        let mut ordered_cur = comp_cur;
                        ordered_cur.sort_by(|&a, &b| {
                            cycle_centroid_x(&cycles[a])
                                .total_cmp(&cycle_centroid_x(&cycles[b]))
                                .then(a.cmp(&b))
                        });
                        let mut out_branches = Vec::with_capacity(k);
                        for ci in ordered_cur {
                            let cyc = &cycles[ci];
                            let band = make_band(cyc, 0.0)?;
                            let out_id = branches.len();
                            let height_m = band.height_m;
                            branches.push(ReebBranch {
                                start_ring: None,
                                end_ring: None,
                                t_start: t0,
                                t_end: t1,
                                height_m,
                                start_centroid_x: cycle_centroid_x(cyc),
                                bands: vec![band],
                            });
                            out_branches.push(out_id);
                            next_active.push((
                                out_id,
                                SlabFootprint {
                                    top_verts: cyc.top_verts.clone(),
                                    top_edges: cyc.top_edges.clone(),
                                },
                            ));
                        }
                        splits.push(ReebSplitSaddle {
                            harmonic_time: t0,
                            in_branch,
                            out_branches,
                        });
                    }
                    (k1, k2) => {
                        return Err(bad(format!(
                            "AutoKnit Reeb graph encountered unsupported {k1} -> {k2} saddle topology at harmonic level {t0:.4}"
                        ))
                        .repair("repair the source shell topology so saddles form clean binary/ternary merges"));
                    }
                }
            }
            if seen_cur.iter().any(|&s| !s) {
                return Err(bad(format!(
                    "AutoKnit Reeb graph detected a spurious interior contour birth at harmonic level {t0:.4}"
                )));
            }
            prev_active = next_active;
        }

        if prev_active.len() != 1 || last_t1 != 1.0 {
            return Err(bad(
                "AutoKnit Reeb merge tree did not converge to one terminal opening at t=1",
            ));
        }
        let mut root_branch = prev_active[0].0;
        let end_ring = terminal_ring;
        branches[root_branch].end_ring = Some(end_ring.name.clone());
        let h0_filtered_saddles = filter_h0_persistence_bubbles(
            &mut branches,
            &mut saddles,
            &mut splits,
            &mut root_branch,
            H0_HARMONIC_PERSISTENCE_TAU,
            H0_MAX_COLLAPSE_SPAN_M,
        )?;
        let last_band = branches[root_branch]
            .bands
            .last()
            .expect("root branch has bands");
        if (last_band.p1 - end_ring.perimeter_m).abs() > 1e-8 * end_ring.perimeter_m.max(1.0) {
            return Err(bad(format!(
                "terminal ring '{}' intrinsic contour perimeter disagrees with source boundary",
                end_ring.name
            )));
        }
        // Strict tree invariant: starting leaves minus total merged children + 1 == 1 root.
        let total_merged_in: usize = saddles.iter().map(|s| s.in_branches.len()).sum();
        if source_rings.len() + saddles.len() != total_merged_in + 1 {
            return Err(bad(
                "AutoKnit Reeb graph failed strict merge-tree acyclicity verification",
            ));
        }
        Ok(Self {
            flips,
            min_weight,
            branches,
            saddles,
            root_branch,
            reversed_top_down,
            h0_filtered_saddles,
        })
    }
}

/// Deterministic H0 harmonic-persistence bubble contraction: collapses low-persistence interior
/// `1 -> k -> 1` discretization micro-splits (`delta_t <= tau` and `max_span <= max_span_m`)
/// while conserving exact slab surface area `dA/dt` and contour perimeter sums. Any persistent
/// split saddle above `tau` or touching a declared boundary is refused fail-closed.
fn filter_h0_persistence_bubbles(
    branches: &mut [ReebBranch],
    saddles: &mut Vec<ReebMergeSaddle>,
    splits: &mut Vec<ReebSplitSaddle>,
    root_branch: &mut usize,
    tau: f64,
    max_span_m: f64,
) -> Result<usize, Refusal> {
    let mut collapsed = 0usize;
    loop {
        let mut candidate: Option<(usize, usize)> = None;
        for (si, sp) in splits.iter().enumerate() {
            let child_set: BTreeSet<usize> = sp.out_branches.iter().copied().collect();
            if child_set.len() < 2 {
                continue;
            }
            if child_set.iter().any(|&c| {
                branches[c].start_ring.is_some()
                    || branches[c].end_ring.is_some()
                    || splits.iter().any(|other| other.in_branch == c)
            }) {
                continue;
            }
            let max_child_span = child_set
                .iter()
                .map(|&c| branches[c].height_m)
                .fold(0.0_f64, f64::max);
            if max_child_span > max_span_m {
                continue;
            }
            if let Some((mi, _)) = saddles.iter().enumerate().find(|(_, mg)| {
                let merge_set: BTreeSet<usize> = mg.in_branches.iter().copied().collect();
                merge_set == child_set && (mg.harmonic_time - sp.harmonic_time) <= tau
            }) {
                candidate = Some((si, mi));
                break;
            }
        }
        let Some((si, mi)) = candidate else {
            break;
        };
        let sp = splits.remove(si);
        let mg = saddles.remove(mi);
        let p_id = sp.in_branch;
        let q_id = mg.out_branch;

        // Combine parallel child bands across matching harmonic slabs (exact area & perimeter sum).
        let first_child = sp.out_branches[0];
        let n_slabs = branches[first_child].bands.len();
        if n_slabs == 0
            || sp.out_branches.iter().any(|&c| {
                branches[c].bands.len() != n_slabs
                    || branches[c]
                        .bands
                        .iter()
                        .zip(&branches[first_child].bands)
                        .any(|(a, b)| a.t0 != b.t0 || a.t1 != b.t1)
            })
        {
            return Err(bad(format!(
                "AutoKnit H0 persistence bubble at harmonic level {:.4} has non-matching slab intervals",
                sp.harmonic_time
            )));
        }
        let mut cur_height = branches[p_id].height_m;
        let mut combined_bands = Vec::with_capacity(n_slabs);
        for slab in 0..n_slabs {
            let t0 = branches[first_child].bands[slab].t0;
            let t1 = branches[first_child].bands[slab].t1;
            let (mut p0, mut p1, mut d0, mut d1) = (0.0, 0.0, 0.0, 0.0);
            for &c in &sp.out_branches {
                let b = &branches[c].bands[slab];
                p0 += b.p0;
                p1 += b.p1;
                d0 += b.d0;
                d1 += b.d1;
            }
            let mut band = CoareaBand {
                t0,
                t1,
                p0,
                p1,
                d0,
                d1,
                start_m: cur_height,
                height_m: 0.0,
            };
            band.height_m = band.distance(1.0);
            if !band.height_m.is_finite() || band.height_m <= 0.0 {
                return Err(bad(
                    "AutoKnit H0 persistence bubble contraction produced invalid normal span",
                ));
            }
            cur_height += band.height_m;
            combined_bands.push(band);
        }
        let mut tail_bands = std::mem::take(&mut branches[q_id].bands);
        for band in &mut tail_bands {
            band.start_m = cur_height;
            cur_height += band.height_m;
        }
        let q_end_ring = branches[q_id].end_ring.take();
        let q_t_end = branches[q_id].t_end;
        branches[p_id].bands.extend(combined_bands);
        branches[p_id].bands.extend(tail_bands);
        branches[p_id].height_m = cur_height;
        branches[p_id].t_end = q_t_end;
        branches[p_id].end_ring = q_end_ring;

        // Rewire any downstream reference from q_id -> p_id.
        if *root_branch == q_id {
            *root_branch = p_id;
        }
        for s in saddles.iter_mut() {
            for b in &mut s.in_branches {
                if *b == q_id {
                    *b = p_id;
                }
            }
            if s.out_branch == q_id {
                s.out_branch = p_id;
            }
        }
        for sp2 in splits.iter_mut() {
            if sp2.in_branch == q_id {
                sp2.in_branch = p_id;
            }
            for b in &mut sp2.out_branches {
                if *b == q_id {
                    *b = p_id;
                }
            }
        }
        collapsed += 1;
    }
    if let Some(sp) = splits.first() {
        return Err(bad(format!(
            "AutoKnit Reeb graph detected a split saddle at harmonic level {:.4} (1 -> {} branches); closed-tube bottom-up synthesis requires a merge tree",
            sp.harmonic_time,
            sp.out_branches.len()
        ))
        .repair("use a genus-zero merge-tree shell (limb starts merging into one trunk/neck) or the branched panel drafter"));
    }
    Ok(collapsed)
}

fn require_one_cycle(links: &BTreeMap<Edge, Vec<Edge>>) -> Result<(), Refusal> {
    if links.is_empty() || links.values().any(|neighbors| neighbors.len() != 2) {
        return Err(bad("AutoKnit iso-contour is open or branching"));
    }
    let mut reached = BTreeSet::new();
    let mut pending = vec![*links.first_key_value().expect("nonempty links").0];
    while let Some(v) = pending.pop() {
        if reached.insert(v) {
            pending.extend(&links[&v]);
        }
    }
    if reached.len() != links.len() {
        return Err(bad(
            "AutoKnit iso-contour has multiple components; branch synthesis is unsupported",
        )
        .repair("use separate annular shells or the explicit branched pullover drafter"));
    }
    Ok(())
}

struct SliceFace {
    vertices: [usize; 3],
    times: [f64; 3],
    middle_length: f64,
    gradient: f64,
}

impl SliceFace {
    fn new(mut vertices: [usize; 3], metric: &MetricMesh, time: &[f64]) -> Result<Self, Refusal> {
        vertices.sort_by(|a, b| time[*a].total_cmp(&time[*b]).then(a.cmp(b)));
        let times = vertices.map(|v| time[v]);
        let [p0, p1, p2] = metric.points(vertices)?;
        if times[0] == times[2] {
            return Err(bad(
                "harmonic time is constant on a face; its surface area cannot be sliced",
            ));
        }
        let gx = (times[1] - times[0]) / p1.x;
        let gy = (times[2] - times[0] - gx * p2.x) / p2.y;
        let gradient = det::sqrt(gx * gx + gy * gy);
        let f = (times[1] - times[0]) / (times[2] - times[0]);
        let middle_length = (p1 - (p0 + (p2 - p0) * f)).norm();
        if !gradient.is_finite()
            || gradient <= 0.0
            || !middle_length.is_finite()
            || middle_length <= 0.0
        {
            return Err(bad("harmonic face has a singular metric gradient"));
        }
        Ok(Self {
            vertices,
            times,
            middle_length,
            gradient,
        })
    }

    fn length(&self, t: f64) -> f64 {
        if t <= self.times[1] && self.times[1] > self.times[0] {
            self.middle_length * ((t - self.times[0]) / (self.times[1] - self.times[0]))
        } else {
            self.middle_length * ((self.times[2] - t) / (self.times[2] - self.times[1]))
        }
    }
}

#[derive(Clone)]
struct MetricMesh {
    triangles: Vec<[usize; 3]>,
    lengths: BTreeMap<Edge, f64>,
    incidence: Incidence,
}

impl MetricMesh {
    fn points(&self, [a, b, c]: [usize; 3]) -> Result<[Vec2; 3], Refusal> {
        let ab = self.lengths[&edge(a, b)];
        let ac = self.lengths[&edge(a, c)];
        let bc = self.lengths[&edge(b, c)];
        let x = (ab * ab + ac * ac - bc * bc) / (2.0 * ab);
        let y2 = ac * ac - x * x;
        if !x.is_finite() || !y2.is_finite() || y2 <= 0.0 {
            return Err(bad(
                "intrinsic triangle metric is degenerate or numerically unresolved",
            ));
        }
        Ok([
            Vec2::new(0.0, 0.0),
            Vec2::new(ab, 0.0),
            Vec2::new(x, det::sqrt(y2)),
        ])
    }

    fn opposite_cotangent(&self, u: usize, v: usize, opposite: usize) -> Result<f64, Refusal> {
        let [a, b, c] = self.points([u, v, opposite])?;
        Ok((a - c).dot(b - c) / (b.x * c.y))
    }

    fn make_delaunay(&mut self, max_flips: usize) -> Result<usize, Refusal> {
        let mut pending: BTreeSet<Edge> = self.incidence.keys().copied().collect();
        let mut flips = 0;
        while let Some((u, v)) = pending.pop_first() {
            let Some(incident) = self.incidence.get(&(u, v)) else {
                continue;
            };
            if incident.len() != 2 {
                continue;
            }
            let (t0, o0) = incident[0];
            let (t1, o1) = incident[1];
            let weight = self.opposite_cotangent(u, v, o0)? + self.opposite_cotangent(u, v, o1)?;
            if weight >= -COTANGENT_ROUNDOFF {
                continue;
            }
            if flips == max_flips {
                return Err(Refusal::new(
                    RefusalCode::NotConverged,
                    "AutoKnit intrinsic Delaunay flip budget exhausted before the metric converged",
                )
                .repair("increase max_idt_flips or supply a better conditioned annular mesh"));
            }
            if o0 == o1 || self.incidence.contains_key(&edge(o0, o1)) {
                return Err(bad(
                    "non-Delaunay metric requires an unsupported non-simplicial edge flip",
                )
                .repair("remesh the annulus without changing its measured boundaries"));
            }
            let p = self.points([u, v, o0])?[2];
            let q = self.points([u, v, o1])?[2];
            let crossing = (p.x * q.y + q.x * p.y) / (p.y + q.y);
            if crossing <= 0.0 || crossing >= self.lengths[&(u, v)] {
                return Err(bad(
                    "intrinsic edge flip would leave its unfolded triangle pair",
                ));
            }
            let diagonal = det::sqrt((p.x - q.x).powi(2) + (p.y + q.y).powi(2));
            let original = self.triangles[t0];
            let forward = (0..3).any(|i| original[i] == u && original[(i + 1) % 3] == v);
            for index in [t0, t1] {
                let [a, b, c] = self.triangles[index];
                for key in [edge(a, b), edge(b, c), edge(c, a)] {
                    let incident = self.incidence.get_mut(&key).expect("existing face edge");
                    incident.retain(|(triangle, _)| *triangle != index);
                    if incident.is_empty() {
                        self.incidence.remove(&key);
                    }
                }
            }
            self.triangles[t0] = if forward { [u, o1, o0] } else { [u, o0, o1] };
            self.triangles[t1] = if forward { [v, o0, o1] } else { [v, o1, o0] };
            self.lengths.remove(&(u, v));
            self.lengths.insert(edge(o0, o1), diagonal);
            for index in [t0, t1] {
                let [a, b, c] = self.triangles[index];
                self.points([a, b, c])?;
                for (x, y, opposite) in [(a, b, c), (b, c, a), (c, a, b)] {
                    let key = edge(x, y);
                    let incident = self.incidence.entry(key).or_default();
                    incident.push((index, opposite));
                    incident.sort_unstable();
                    pending.insert(key);
                }
            }
            flips += 1;
        }
        Ok(flips)
    }

    fn harmonic_time(&self, fixed: &[Option<f64>]) -> Result<(Vec<f64>, f64), Refusal> {
        let mut variables = vec![None; fixed.len()];
        let mut n = 0;
        for (v, value) in fixed.iter().enumerate() {
            if value.is_none() {
                variables[v] = Some(n);
                n += 1;
            }
        }
        let mut time: Vec<f64> = fixed.iter().map(|v| v.unwrap_or(0.0)).collect();
        let mut matrix = SparseCoo::new(n, n);
        let mut rhs = vec![0.0; n];
        let mut min_weight = f64::INFINITY;
        for (&(a, b), incident) in &self.incidence {
            if variables[a].is_none() && variables[b].is_none() {
                continue;
            }
            let mut weight = 0.0;
            for &(_, opposite) in incident {
                weight += 0.5 * self.opposite_cotangent(a, b, opposite)?;
            }
            min_weight = min_weight.min(weight);
            if !weight.is_finite() || weight < -COTANGENT_ROUNDOFF {
                return Err(bad(
                    "intrinsic cotangent Laplacian still has a negative free-edge weight",
                ));
            }
            // Keep the actual metric weights, including signed floating-point
            // roundoff. No max(epsilon) changes the variational problem.
            match (variables[a], variables[b]) {
                (Some(i), Some(j)) => {
                    matrix.push(i, i, weight);
                    matrix.push(j, j, weight);
                    matrix.push(i, j, -weight);
                    matrix.push(j, i, -weight);
                }
                (Some(i), None) => {
                    matrix.push(i, i, weight);
                    rhs[i] += weight * time[b];
                }
                (None, Some(j)) => {
                    matrix.push(j, j, weight);
                    rhs[j] += weight * time[a];
                }
                (None, None) => {}
            }
        }
        if n > 0 {
            let solution = matrix.assemble().solve_spd(&rhs, 1e-11, 6_000)?;
            for (v, variable) in variables.iter().enumerate() {
                if let Some(i) = variable {
                    let value = solution[*i];
                    if !value.is_finite() || value <= 0.0 || value >= 1.0 {
                        return Err(bad(
                            "harmonic solution violates the strict interior maximum principle",
                        ));
                    }
                    time[v] = value;
                }
            }
        }
        Ok((time, if n == 0 { 0.0 } else { min_weight }))
    }
}

fn admit_surface(shell: &EaseShellMesh) -> Result<MetricMesh, Refusal> {
    if shell.vertices_m.len() > MAX_VERTICES || shell.triangles.len() > MAX_TRIANGLES {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!(
                "AutoKnit supports at most {MAX_VERTICES} vertices and {MAX_TRIANGLES} triangles"
            ),
        ));
    }
    if shell.vertices_m.len() < 6 || shell.triangles.len() < 4 {
        return Err(bad(
            "AutoKnit shell has too few vertices or faces for an orientable shaping surface",
        ));
    }
    let ring_count = shell.boundary_rings.len();
    let start_count = shell.boundary_rings.iter().filter(|r| r.is_start).count();
    let end_count = ring_count.saturating_sub(start_count);
    if !(2..=6).contains(&ring_count) || start_count == 0 || end_count == 0 {
        return Err(bad(
            "AutoKnit requires 2–6 named boundary openings with at least one start and one end opening",
        )
        .repair("supply an annular shell or a genus-zero merge-tree shell with valid start/end openings"));
    }
    if shell.source_body_sha256.trim().is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "AutoKnit shell requires its source body identity",
        ));
    }
    let vertices: Vec<Vec3> = shell
        .vertices_m
        .iter()
        .map(|&[x, y, z]| Vec3::new(x, y, z))
        .collect();
    let triangles: Vec<[usize; 3]> = shell
        .triangles
        .iter()
        .map(|t| t.map(|v| v as usize))
        .collect();
    validate_mesh(&vertices, &triangles)?;
    let mut incidence: Incidence = BTreeMap::new();
    let mut directed = BTreeSet::new();
    let mut lengths = BTreeMap::new();
    let mut links = vec![Vec::new(); vertices.len()];
    for (i, &[a, b, c]) in triangles.iter().enumerate() {
        links[a].push((b, c));
        links[b].push((c, a));
        links[c].push((a, b));
        for (u, v, opposite) in [(a, b, c), (b, c, a), (c, a, b)] {
            if !directed.insert((u, v)) {
                return Err(bad(
                    "AutoKnit shell has inconsistent winding or non-manifold edges",
                ));
            }
            let key = edge(u, v);
            incidence.entry(key).or_default().push((i, opposite));
            lengths
                .entry(key)
                .or_insert_with(|| (vertices[u] - vertices[v]).norm());
        }
    }
    if incidence.values().any(|faces| faces.len() > 2) {
        return Err(bad("AutoKnit shell has a non-manifold edge"));
    }
    let actual_boundary: BTreeSet<Edge> = directed
        .iter()
        .copied()
        .filter(|&(u, v)| incidence[&edge(u, v)].len() == 1)
        .collect();
    let mut declared = BTreeSet::new();
    let mut boundary_vertices = BTreeSet::new();
    let mut names = BTreeSet::new();
    for ring in &shell.boundary_rings {
        if ring.name.trim().is_empty() || !names.insert(&ring.name) || ring.vertices.len() < 3 {
            return Err(bad(
                "AutoKnit boundary rings require unique names and at least three vertices",
            ));
        }
        let mut perimeter = 0.0;
        for i in 0..ring.vertices.len() {
            let u = ring.vertices[i] as usize;
            let v = ring.vertices[(i + 1) % ring.vertices.len()] as usize;
            if u >= vertices.len() || v >= vertices.len() || !boundary_vertices.insert(u) {
                return Err(bad(
                    "AutoKnit boundary has an out-of-range, repeated, or shared vertex",
                ));
            }
            if !actual_boundary.contains(&(u, v)) || !declared.insert((u, v)) {
                return Err(bad(
                    "AutoKnit boundary rings must follow the actual oriented boundary edges",
                ));
            }
            perimeter += lengths[&edge(u, v)];
        }
        if !ring.perimeter_m.is_finite()
            || ring.perimeter_m <= 0.0
            || (perimeter - ring.perimeter_m).abs() > 1e-8 * perimeter.max(1.0)
        {
            return Err(bad(
                "declared AutoKnit boundary perimeter disagrees with its mesh edges",
            ));
        }
    }
    if declared != actual_boundary {
        return Err(bad(
            "AutoKnit rings do not cover every source boundary edge",
        ));
    }
    let expected_chi = 2 - ring_count as i64;
    let actual_chi = vertices.len() as i64 - incidence.len() as i64 + triangles.len() as i64;
    if actual_chi != expected_chi {
        return Err(bad(format!(
            "AutoKnit shell is not a genus-zero surface (Euler characteristic {actual_chi} != {expected_chi} for {ring_count} openings)"
        ))
        .repair("remove handles or non-manifold tunnels so the shaping shell has genus zero"));
    }
    let mut adjacency = vec![Vec::new(); vertices.len()];
    for &(a, b) in incidence.keys() {
        adjacency[a].push(b);
        adjacency[b].push(a);
    }
    let mut reached = BTreeSet::new();
    let mut pending = vec![0];
    while let Some(v) = pending.pop() {
        if reached.insert(v) {
            pending.extend(&adjacency[v]);
        }
    }
    if reached.len() != vertices.len() {
        return Err(bad("AutoKnit shell has disconnected or unused vertices"));
    }
    for (v, local_edges) in links.iter().enumerate() {
        let mut neighbors: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for &(a, b) in local_edges {
            neighbors.entry(a).or_default().push(b);
            neighbors.entry(b).or_default().push(a);
        }
        let ends = neighbors.values().filter(|list| list.len() == 1).count();
        let expected = if boundary_vertices.contains(&v) { 2 } else { 0 };
        if neighbors.is_empty() || ends != expected || neighbors.values().any(|list| list.len() > 2)
        {
            return Err(bad("AutoKnit shell has a non-manifold vertex link"));
        }
        let mut local = BTreeSet::new();
        let mut pending = vec![*neighbors.first_key_value().expect("nonempty vertex link").0];
        while let Some(n) = pending.pop() {
            if local.insert(n) {
                pending.extend(&neighbors[&n]);
            }
        }
        if local.len() != neighbors.len() {
            return Err(bad("AutoKnit shell has pinched vertex fans"));
        }
    }
    audit_intersections(&vertices, &triangles)?;
    let metric = MetricMesh {
        triangles,
        lengths,
        incidence,
    };
    for &triangle in &metric.triangles {
        metric.points(triangle)?;
    }
    Ok(metric)
}

fn audit_intersections(vertices: &[Vec3], triangles: &[[usize; 3]]) -> Result<(), Refusal> {
    let bounds: Vec<([f64; 3], [f64; 3])> = triangles
        .iter()
        .map(|triangle| {
            let points = triangle.map(|v| [vertices[v].x, vertices[v].y, vertices[v].z]);
            let lo = std::array::from_fn(|axis| {
                points.iter().map(|p| p[axis]).fold(f64::INFINITY, f64::min)
            });
            let hi = std::array::from_fn(|axis| {
                points
                    .iter()
                    .map(|p| p[axis])
                    .fold(f64::NEG_INFINITY, f64::max)
            });
            (lo, hi)
        })
        .collect();
    let mut order: Vec<usize> = (0..triangles.len()).collect();
    order.sort_by(|&a, &b| bounds[a].0[0].total_cmp(&bounds[b].0[0]).then(a.cmp(&b)));
    let mut active: Vec<usize> = Vec::new();
    let mut candidates = 0;
    for i in order {
        active.retain(|&j| bounds[j].1[0] >= bounds[i].0[0]);
        for &j in &active {
            candidates += 1;
            if candidates > MAX_INTERSECTION_CANDIDATES {
                return Err(Refusal::new(
                    RefusalCode::BudgetExceeded,
                    "AutoKnit exact source-shell intersection audit exceeded its candidate budget",
                )
                .repair("supply a smaller annular mesh"));
            }
            if (1..3).any(|axis| {
                bounds[i].1[axis] < bounds[j].0[axis] || bounds[j].1[axis] < bounds[i].0[axis]
            }) {
                continue;
            }
            if indexed_triangle_pair(vertices, triangles[i], triangles[j]).is_some() {
                return Err(bad(format!(
                    "AutoKnit source triangles {i} and {j} intersect beyond their shared mesh feature"
                )));
            }
        }
        active.push(i);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn intrinsic_flip_uses_unfolded_length_not_the_spatial_chord() {
        let vertices = [
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(0.3, 0.3, 0.0),
            Vec3::new(0.8, 0.0, 0.1),
        ];
        let triangles = vec![[0, 1, 2], [1, 0, 3]];
        let mut lengths = BTreeMap::new();
        let mut incidence: Incidence = BTreeMap::new();
        for (i, &[a, b, c]) in triangles.iter().enumerate() {
            for (u, v, opposite) in [(a, b, c), (b, c, a), (c, a, b)] {
                lengths.insert(edge(u, v), (vertices[u] - vertices[v]).norm());
                incidence.entry(edge(u, v)).or_default().push((i, opposite));
            }
        }
        let mut mesh = MetricMesh {
            triangles,
            lengths,
            incidence,
        };
        assert_eq!(mesh.make_delaunay(1).unwrap(), 1);
        let expected = det::sqrt(0.5_f64.powi(2) + 0.4_f64.powi(2));
        assert!((mesh.lengths[&(2, 3)] - expected).abs() < 1e-12);
        assert!((mesh.lengths[&(2, 3)] - (vertices[2] - vertices[3]).norm()).abs() > 0.04);
        let area: f64 = mesh
            .triangles
            .iter()
            .map(|&triangle| {
                let p = mesh.points(triangle).unwrap();
                0.5 * p[1].x * p[2].y
            })
            .sum();
        assert!((area - 0.2).abs() < 1e-12);
    }

    fn make_const_band(t0: f64, t1: f64, p: f64, d: f64, start_m: f64) -> CoareaBand {
        let mut band = CoareaBand {
            t0,
            t1,
            p0: p,
            p1: p,
            d0: d,
            d1: d,
            start_m,
            height_m: 0.0,
        };
        band.height_m = band.distance(1.0);
        band
    }

    #[test]
    fn h0_persistence_filter_collapses_micro_bubble_with_exact_area_and_refuses_persistent_split() {
        // Build a 1 -> 2 -> 1 micro-bubble on [0.500, 0.502] (delta_t = 0.002 <= tau = 0.005).
        let b0 = make_const_band(0.0, 0.500, 0.40, 0.08, 0.0);
        let c1 = make_const_band(0.500, 0.502, 0.22, 0.044, 0.0);
        let c2 = make_const_band(0.500, 0.502, 0.18, 0.036, 0.0);
        let b_end = make_const_band(0.502, 1.0, 0.40, 0.08, 0.0);

        let area_of = |bands: &[CoareaBand]| -> f64 {
            bands
                .iter()
                .map(|b| 0.5 * (b.d0 + b.d1) * (b.t1 - b.t0))
                .sum()
        };
        let expected_area = area_of(&[
            make_const_band(0.0, 0.500, 0.40, 0.08, 0.0),
            make_const_band(0.500, 0.502, 0.22, 0.044, 0.0),
            make_const_band(0.500, 0.502, 0.18, 0.036, 0.0),
            make_const_band(0.502, 1.0, 0.40, 0.08, 0.0),
        ]);

        let mut branches = vec![
            ReebBranch {
                start_ring: Some("hem".to_string()),
                end_ring: None,
                t_start: 0.0,
                t_end: 0.500,
                height_m: b0.height_m,
                start_centroid_x: 0.0,
                bands: vec![b0],
            },
            ReebBranch {
                start_ring: None,
                end_ring: None,
                t_start: 0.500,
                t_end: 0.502,
                height_m: c1.height_m,
                start_centroid_x: -0.05,
                bands: vec![c1],
            },
            ReebBranch {
                start_ring: None,
                end_ring: None,
                t_start: 0.500,
                t_end: 0.502,
                height_m: c2.height_m,
                start_centroid_x: 0.05,
                bands: vec![c2],
            },
            ReebBranch {
                start_ring: None,
                end_ring: Some("neck".to_string()),
                t_start: 0.502,
                t_end: 1.0,
                height_m: b_end.height_m,
                start_centroid_x: 0.0,
                bands: vec![b_end],
            },
        ];
        let mut saddles = vec![ReebMergeSaddle {
            harmonic_time: 0.502,
            in_branches: vec![1, 2],
            out_branch: 3,
        }];
        let mut splits = vec![ReebSplitSaddle {
            harmonic_time: 0.500,
            in_branch: 0,
            out_branches: vec![1, 2],
        }];
        let mut root = 3usize;
        let collapsed = filter_h0_persistence_bubbles(
            &mut branches,
            &mut saddles,
            &mut splits,
            &mut root,
            H0_HARMONIC_PERSISTENCE_TAU,
            H0_MAX_COLLAPSE_SPAN_M,
        )
        .unwrap();
        assert_eq!(collapsed, 1);
        assert_eq!(root, 0);
        assert!(saddles.is_empty());
        assert!(splits.is_empty());
        assert_eq!(branches[0].end_ring.as_deref(), Some("neck"));
        let actual_area = area_of(&branches[0].bands);
        assert!(
            (actual_area - expected_area).abs() < 1e-15,
            "H0 bubble contraction must conserve intrinsic area exactly: {actual_area} vs {expected_area}"
        );
        assert!((branches[0].height_m - 0.20).abs() < 1e-12);

        // Negative control: persistent split (delta_t = 0.020 > tau = 0.005) must refuse fail-closed.
        let mut p_branches = vec![
            ReebBranch {
                start_ring: Some("hem".to_string()),
                end_ring: None,
                t_start: 0.0,
                t_end: 0.50,
                height_m: 0.10,
                start_centroid_x: 0.0,
                bands: vec![make_const_band(0.0, 0.50, 0.40, 0.08, 0.0)],
            },
            ReebBranch {
                start_ring: None,
                end_ring: None,
                t_start: 0.50,
                t_end: 0.52,
                height_m: 0.004,
                start_centroid_x: -0.05,
                bands: vec![make_const_band(0.50, 0.52, 0.22, 0.044, 0.0)],
            },
            ReebBranch {
                start_ring: None,
                end_ring: None,
                t_start: 0.50,
                t_end: 0.52,
                height_m: 0.004,
                start_centroid_x: 0.05,
                bands: vec![make_const_band(0.50, 0.52, 0.18, 0.036, 0.0)],
            },
            ReebBranch {
                start_ring: None,
                end_ring: Some("neck".to_string()),
                t_start: 0.52,
                t_end: 1.0,
                height_m: 0.096,
                start_centroid_x: 0.0,
                bands: vec![make_const_band(0.52, 1.0, 0.40, 0.08, 0.0)],
            },
        ];
        let mut p_saddles = vec![ReebMergeSaddle {
            harmonic_time: 0.52,
            in_branches: vec![1, 2],
            out_branch: 3,
        }];
        let mut p_splits = vec![ReebSplitSaddle {
            harmonic_time: 0.50,
            in_branch: 0,
            out_branches: vec![1, 2],
        }];
        let mut p_root = 3usize;
        let err = filter_h0_persistence_bubbles(
            &mut p_branches,
            &mut p_saddles,
            &mut p_splits,
            &mut p_root,
            H0_HARMONIC_PERSISTENCE_TAU,
            H0_MAX_COLLAPSE_SPAN_M,
        )
        .unwrap_err();
        assert_eq!(err.code, RefusalCode::DegenerateGeometry);
        assert!(err.message.contains("split saddle"));
    }
}
