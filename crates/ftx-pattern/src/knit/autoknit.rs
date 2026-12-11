//! Annular source-shell to knit drafting (`FTX-K12`, bounded AutoKnit-style pathway).
//!
//! Intrinsic edge flips preserve the piecewise-flat metric. A harmonic field is
//! checked for a single closed contour through every vertex-level interval, then
//! sampled at uniform coarea mean-normal spacing. Lengths belong to that intrinsic
//! metric, not spatial chords through the flipped shell. This does not solve
//! arbitrary branched garments, local short-row placement, drape, or physical fit.

mod geometry;

use std::collections::BTreeMap;

use ftx_core::receipt::canonical_json_sha256;
use ftx_core::shaping::EaseShellMesh;
use ftx_core::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};

use super::draft::{HalfGaugeRounds, connect_half_gauge_increases};
use super::ir::{
    Bed, CamStitchSetting, CarrierId, CourseDir, GaugeSpec, KNIT_SCHEMA, KnitDoc, KnitPass,
    LoopKind, ParentRef, StitchNode, YarnRun,
};
use super::profile::{MachineBackendKind, MachineProfile, WearerAgeClass};

/// Configuration for 3D-to-knit harmonic AutoKnit drafting.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AutoKnitConfig {
    /// Output pattern name.
    pub name: String,
    /// Required wearer age classification (non-defaulting).
    pub wearer_age_class: WearerAgeClass,
    /// Catalog yarn identifier.
    pub yarn_id: String,
    /// Primary yarn carrier identifier.
    pub carrier_id: CarrierId,
    /// Dimensionless stitch cam setting.
    pub cam_setting: f64,
    /// Maximum intrinsic Delaunay edge-flip iterations.
    pub max_idt_flips: usize,
    /// True if garment has a hood/neck drawstring (refused on child garments downstream).
    pub has_hood_or_neck_drawstring: bool,
    /// Explicit diagnostic override allowing girth residuals above the fail-closed sanity gate
    /// `max(25.0 mm, 0.08 * mean_girth_mm)`. Always defaults to `false` so badly distorted knit
    /// graphs refuse fail-closed unless explicitly requested for diagnostic inspection.
    #[serde(default)]
    pub allow_excess_girth_residual: bool,
}

/// One actual course and its intrinsic source-contour quantization residual.
#[derive(Clone, Debug, Serialize)]
pub struct AutoKnitCourse {
    /// Cast-on is course zero; the last course forms a real terminal bind-off.
    pub course: u32,
    /// Solved harmonic coordinate at this contour.
    pub harmonic_time: f64,
    /// Coarea mean-normal distance from the start ring, in mm.
    pub distance_from_start_mm: f64,
    /// Intrinsic piecewise-flat contour length, in mm.
    pub shell_girth_mm: f64,
    /// Total front plus back stitches actually present in the document.
    pub stitch_count: u32,
    /// Actual stitch count times blocked wale pitch minus source contour length.
    pub girth_residual_mm: f64,
}

/// Numerical geometry report; the document is exported separately as pattern.knit.json.
#[derive(Clone, Debug, Serialize)]
pub struct AutoKnitReport {
    /// Drafted topological stitch graph (`ftx-knit/1`).
    #[serde(skip_serializing)]
    pub doc: KnitDoc,
    /// Canonical digest of the entire supplied shell, including its source identity.
    pub source_shell_sha256: String,
    /// Names the geometry coordinate and its intrinsic metric explicitly.
    pub geometry_method: String,
    /// Number of intrinsic Delaunay flips applied to eliminate negative cotangent weights.
    pub idt_flips_applied: usize,
    /// Minimum free-edge cotangent weight, including unmodified numerical roundoff.
    pub min_cotangent_weight: f64,
    /// Integrated coarea mean-normal contour span, in mm; not a geodesic distance.
    pub shell_height_mm: f64,
    /// Number of formed courses after cast-on, including terminal bind-off.
    pub course_count: u32,
    /// Formed course count times blocked course height minus source mean-normal span.
    pub height_residual_mm: f64,
    /// Peak absolute girth quantization residual across all courses, in mm.
    pub max_abs_girth_residual_mm: f64,
    /// Source contours and actual integer stitch counts, including both boundaries.
    pub courses: Vec<AutoKnitCourse>,
}

/// Upper bound on generated AutoKnit courses to prevent unbounded memory allocation on malformed shells.
const MAX_AUTOKNIT_COURSES: u32 = 5_000;
const MAX_AUTOKNIT_STITCHES: usize = 100_000;
/// Minimum absolute girth-residual sanity gate floor, in mm.
const GIRTH_RESIDUAL_GATE_FLOOR_MM: f64 = 25.0;
/// Relative girth-residual sanity gate fraction of mean shell girth (`8%`).
const GIRTH_RESIDUAL_GATE_REL: f64 = 0.08;
/// Viterbi DP band half-width around unconstrained rounded stitch counts (in logical wales).
const VITERBI_HALF_BAND: i32 = 28;
/// Total-variation tie-break weight (`mm^2 / wale`) preventing unnecessary 1-wale chatter.
const VITERBI_TV_WEIGHT: f64 = 0.5;
/// Quartic soft-minimax weight (`1 / mm^2`) suppressing peak residual outliers inside additive DP.
const VITERBI_QUARTIC_WEIGHT: f64 = 0.0025;

/// Deterministic step cost combining L2 girth error and a smooth quartic soft-minimax penalty
/// (zero `mul_add`, bit-identical across native and `wasm32`).
fn viterbi_girth_cost(width_logical: i32, target_girth_mm: f64, wale_pitch_mm: f64) -> f64 {
    let e = 2.0 * f64::from(width_logical) * wale_pitch_mm - target_girth_mm;
    let e2 = e * e;
    e2 + VITERBI_QUARTIC_WEIGHT * (e2 * e2)
}

/// Exact half-gauge shaping envelope combining needle-bed racking strain (`SF >= 2.0`), `<= 2`
/// loops/hook, and child-wearer interior turnaround float bounds (`<= profile.child_float_cap_mm`).
#[derive(Clone, Copy, Debug)]
struct HalfGaugeShapingEnvelope {
    /// Max logical shift per edge staying within 2-hop racking strain.
    max_shift_logical: i32,
    /// Max inward (rightward) shift of the left edge so the Back->Front turnaround float stays
    /// within `child_float_cap_mm` for child wearers (and within `max_shift_logical`).
    max_shift_left_in: i32,
    /// Max outward (leftward) widening shift of the left edge per round.
    max_shift_left_out: i32,
    /// Max total logical width contraction per round (`max_shift_left_in + max_shift_logical`).
    max_shrink: i32,
}

fn half_gauge_shaping_envelope(
    profile: &MachineProfile,
    gauge: &GaugeSpec,
    wearer_age_class: WearerAgeClass,
) -> HalfGaugeShapingEnvelope {
    if profile.max_loops_per_hook < 2 {
        return HalfGaugeShapingEnvelope {
            max_shift_logical: 0,
            max_shift_left_in: 0,
            max_shift_left_out: 0,
            max_shrink: 0,
        };
    }
    let max_pitch_cap = (profile.max_racking_quarter_pitches / 4).max(0);
    let unstretched = profile.bed_gap_mm + 2.2 * profile.needle_pitch_mm;
    let max_strain = profile.racking_yarn_breaking_elongation * 0.5 - 1e-9;
    let mut max_hop_pitches = 0i32;
    for p in 0..=max_pitch_cap {
        let dx = f64::from(p) * profile.needle_pitch_mm;
        let span = ftx_core::det::sqrt(profile.bed_gap_mm * profile.bed_gap_mm + dx * dx);
        let strain = ((span - unstretched) / unstretched).max(0.0);
        if strain <= max_strain {
            max_hop_pitches = p;
        } else {
            break;
        }
    }
    // A same-bed half-gauge shift of `shift` logical wales (2*shift physical pitches) hops via
    // an empty same-parity opposite hook in two hops of 2*floor(shift/2) and 2*ceil(shift/2)
    // physical pitches; both stay <= max_hop_pitches iff shift <= 2*(max_hop_pitches/2).
    let max_shift_logical = 2 * (max_hop_pitches / 2);
    // Left-edge turnaround goes from Back (2*prev_left + 1) to Front (2*left_new).
    // - Inward shift s = left_new - prev_left >= 1 spans 2*s - 2 skipped physical needles.
    // - Outward shift g = prev_left - left_new >= 1 spans 2*g skipped physical needles.
    // Right-edge turnaround (Front 2*right -> Back 2*right + 1) always spans 0 needles.
    let (max_shift_left_in, max_shift_left_out) = if wearer_age_class.is_child() {
        let eff_pitch_mm = profile.needle_pitch_mm.max(gauge.blocked_wale_pitch_mm());
        let max_span = ((profile.child_float_cap_mm / eff_pitch_mm) + 1e-9).floor() as i32;
        (
            (1 + max_span / 2).clamp(0, max_shift_logical),
            (max_span / 2).clamp(0, 1),
        )
    } else {
        (max_shift_logical, 1)
    };
    HalfGaugeShapingEnvelope {
        max_shift_logical,
        max_shift_left_in,
        max_shift_left_out,
        max_shrink: max_shift_left_in + max_shift_logical,
    }
}

/// Fail-closed girth-residual sanity gate refusing severely distorted knit schedules
/// (`max_abs_girth_residual_mm > max(25.0 mm, 0.08 * mean_girth_mm)`) unless explicitly overridden.
fn enforce_girth_residual_gate(
    courses: &[AutoKnitCourse],
    allow_override: bool,
) -> Result<(), Refusal> {
    if allow_override || courses.is_empty() {
        return Ok(());
    }
    let mean_girth_mm =
        courses.iter().map(|c| c.shell_girth_mm).sum::<f64>() / courses.len() as f64;
    let tol_mm = GIRTH_RESIDUAL_GATE_FLOOR_MM.max(GIRTH_RESIDUAL_GATE_REL * mean_girth_mm);
    let mut worst = &courses[0];
    for c in courses.iter().skip(1) {
        if c.girth_residual_mm.abs() > worst.girth_residual_mm.abs() {
            worst = c;
        }
    }
    let peak_abs = worst.girth_residual_mm.abs();
    if peak_abs > tol_mm {
        let scheduled_mm = worst.shell_girth_mm + worst.girth_residual_mm;
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "AutoKnit peak girth residual {:+.2} mm at course {} (target {:.1} mm vs scheduled {:.1} mm) exceeds fail-closed sanity gate {:.2} mm (max({:.1} mm, 8% of {:.1} mm mean girth))",
                worst.girth_residual_mm,
                worst.course,
                worst.shell_girth_mm,
                scheduled_mm,
                tol_mm,
                GIRTH_RESIDUAL_GATE_FLOOR_MM,
                mean_girth_mm,
            ),
        )
        .repair("use a machine profile or finer course gauge suited to the shell taper")
        .repair("inspect the shell near branch saddles for steep contour cusps")
        .repair("pass allow_excess_girth_residual=true (--allow-excess-girth-residual) only for diagnostic inspection"));
    }
    Ok(())
}

/// Exact deterministic rate-limited Viterbi DP for an annular tube (`T >= 3` courses), enforcing
/// machine decrease/racking/3:1 limits and the exact terminal bind-off constraint `w[T-1] == w[T-2]`.
pub(crate) fn solve_annular_viterbi_widths(
    target_girths_mm: &[f64],
    wale_pitch_mm: f64,
    max_per_bed: i32,
    max_decrease_per_round: i32,
) -> Result<Vec<i32>, Refusal> {
    let t_len = target_girths_mm.len();
    if t_len < 2 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "AutoKnit annular Viterbi scheduler requires at least 2 courses",
        ));
    }
    let mut bands: Vec<(i32, i32)> = Vec::with_capacity(t_len);
    for &g in target_girths_mm {
        let raw = (g / (2.0 * wale_pitch_mm)).round();
        if !raw.is_finite() || raw > f64::from(max_per_bed) || raw < 4.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("AutoKnit annular target girth {g:.1} mm is outside feasible bed width"),
            ));
        }
        let r = raw as i32;
        bands.push((
            (r - VITERBI_HALF_BAND).max(4),
            (r + VITERBI_HALF_BAND).min(max_per_bed),
        ));
    }
    // Expand bands with forward/backward reachability so steep tapers never truncate valid
    // rate-limited trajectories before the bind-off constraint is applied.
    for k in 1..t_len {
        let min_reachable_hi = (bands[k - 1].1 - max_decrease_per_round)
            .max(4)
            .min(max_per_bed);
        bands[k].1 = bands[k].1.max(min_reachable_hi);
        bands[k].0 = bands[k].0.min(bands[k - 1].0);
    }
    // Ensure terminal and penultimate bands share the union of their windows so bind-off
    // `w[T-1] == w[T-2]` always finds the exact optimal compromise width.
    let u_lo = bands[t_len - 2].0.min(bands[t_len - 1].0);
    let u_hi = bands[t_len - 2].1.max(bands[t_len - 1].1);
    bands[t_len - 2] = (u_lo, u_hi);
    bands[t_len - 1] = (u_lo, u_hi);

    let mut dp: Vec<Vec<f64>> = Vec::with_capacity(t_len);
    let mut back: Vec<Vec<usize>> = Vec::with_capacity(t_len);

    let (lo0, hi0) = bands[0];
    let len0 = (hi0 - lo0 + 1) as usize;
    let mut row0 = Vec::with_capacity(len0);
    for w in lo0..=hi0 {
        row0.push(viterbi_girth_cost(w, target_girths_mm[0], wale_pitch_mm));
    }
    dp.push(row0);
    back.push(vec![0; len0]);

    for k in 1..t_len {
        let (p_lo, p_hi) = bands[k - 1];
        let (c_lo, c_hi) = bands[k];
        let c_len = (c_hi - c_lo + 1) as usize;
        let mut row = vec![f64::INFINITY; c_len];
        let mut ptr = vec![0usize; c_len];
        let is_bind_off = k == t_len - 1;
        for (ci, w) in (c_lo..=c_hi).enumerate() {
            let emit = viterbi_girth_cost(w, target_girths_mm[k], wale_pitch_mm);
            let mut best = f64::INFINITY;
            let mut best_pi = 0usize;
            if is_bind_off {
                if w >= p_lo && w <= p_hi {
                    let pi = (w - p_lo) as usize;
                    let prev_cost = dp[k - 1][pi];
                    if prev_cost.is_finite() {
                        best = prev_cost + emit;
                        best_pi = pi;
                    }
                }
            } else {
                let min_prev = ((w + 2) / 3).max(p_lo);
                let max_prev = (w.saturating_add(max_decrease_per_round))
                    .min(w.saturating_mul(3))
                    .min(p_hi);
                if min_prev <= max_prev {
                    for w_prev in min_prev..=max_prev {
                        let pi = (w_prev - p_lo) as usize;
                        let prev_cost = dp[k - 1][pi];
                        if !prev_cost.is_finite() {
                            continue;
                        }
                        let tv = VITERBI_TV_WEIGHT * f64::from((w - w_prev).abs());
                        let cand = prev_cost + emit + tv;
                        if cand < best {
                            best = cand;
                            best_pi = pi;
                        }
                    }
                }
            }
            row[ci] = best;
            ptr[ci] = best_pi;
        }
        dp.push(row);
        back.push(ptr);
    }

    let last_row = dp.last().expect("nonempty dp");
    let mut best_idx = None;
    let mut best_val = f64::INFINITY;
    for (i, &val) in last_row.iter().enumerate() {
        if val < best_val {
            best_val = val;
            best_idx = Some(i);
        }
    }
    let Some(mut idx) = best_idx else {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "AutoKnit annular Viterbi scheduler found no feasible rate-limited stitch trajectory",
        )
        .repair("smooth the shell taper or increase course resolution before drafting"));
    };
    let mut result = vec![0i32; t_len];
    for k in (0..t_len).rev() {
        result[k] = bands[k].0 + idx as i32;
        if k > 0 {
            idx = back[k][idx];
        }
    }
    Ok(result)
}

/// Monotonic distributed half-gauge contraction from `[left_old..left_old+w_old)` onto
/// `[left_new..left_new+w_new)` with `w_new < w_old <= 2 * w_new`. Guarantees `<= 2` loops per
/// hook, bounded shift `<= max(left_new - left_old, right_old - right_new)`, and stationary
/// loops placed at `stack_pos = 0` so `prepare_course` resolves acyclically.
fn map_monotonic_contraction(
    prev_map: &BTreeMap<(Bed, i32), u32>,
    bed: Bed,
    left_old: i32,
    width_old: i32,
    left_new: i32,
    width_new: i32,
    out: &mut BTreeMap<(Bed, i32), Vec<u32>>,
) {
    let mut buckets: BTreeMap<i32, Vec<(i32, u32)>> = BTreeMap::new();
    for w in left_new..(left_new + width_new) {
        buckets.insert(w, Vec::new());
    }
    for i in 0..width_old {
        let old_w = left_old + i;
        let new_w = left_new + ((i64::from(i) * i64::from(width_new)) / i64::from(width_old)) as i32;
        let id = prev_map[&(bed, old_w)];
        buckets.get_mut(&new_w).expect("target bin").push((old_w, id));
    }
    for (new_w, mut entries) in buckets {
        entries.sort_by_key(|&(old_w, _)| (old_w != new_w, old_w));
        out.insert((bed, new_w), entries.into_iter().map(|(_, id)| id).collect());
    }
}

/// Monotonic saddle-join contraction merging `k >= 2` contiguous child tubes into `width_new`
/// logical wales (`W_old - width_new >= k - 1`), guaranteeing every inter-branch seam forms a real
/// 2-parent decrease, every extra decrease is evenly distributed across non-seam singletons, every
/// hook receives `<= 2` loops, and stationary loops stay at `stack_pos = 0`.
fn map_saddle_join_contraction(
    child_specs: &[(i32, i32, BTreeMap<(Bed, i32), u32>)],
    left_new: i32,
    width_new: i32,
) -> BTreeMap<(Bed, i32), Vec<u32>> {
    let w_old: i32 = child_specs.iter().map(|&(_, w, _)| w).sum();
    let slot_0 = child_specs[0].0;
    let mut seam_starts: std::collections::BTreeSet<i32> = std::collections::BTreeSet::new();
    let mut acc = 0i32;
    for (ci, &(_, w, _)) in child_specs.iter().enumerate() {
        acc += w;
        if ci + 1 < child_specs.len() {
            seam_starts.insert(acc - 1);
        }
    }
    // Group 0..w_old into atomic units: seam pairs `(s-1, s)` and remaining singletons.
    let mut units: Vec<Vec<i32>> = Vec::with_capacity(w_old as usize);
    let mut idx = 0i32;
    while idx < w_old {
        if seam_starts.contains(&idx) {
            units.push(vec![idx, idx + 1]);
            idx += 2;
        } else {
            units.push(vec![idx]);
            idx += 1;
        }
    }
    let seam_count = seam_starts.len() as i32;
    let d_total = w_old - width_new;
    let d_extra = (d_total - seam_count).max(0) as usize;
    // Collect strictly disjoint `(Single, Single)` candidate unit pairs across singleton runs.
    let mut candidate_pairs: Vec<usize> = Vec::new();
    let mut u = 0usize;
    while u + 1 < units.len() {
        if units[u].len() == 1 && units[u + 1].len() == 1 {
            candidate_pairs.push(u);
            u += 2;
        } else {
            u += 1;
        }
    }
    let mut chosen_pair_starts: std::collections::BTreeSet<usize> =
        std::collections::BTreeSet::new();
    if d_extra > 0 && !candidate_pairs.is_empty() {
        let cap = candidate_pairs.len();
        let take = d_extra.min(cap);
        for j in 0..take {
            let pos = ((2 * j + 1) * cap) / (2 * take);
            chosen_pair_starts.insert(candidate_pairs[pos]);
        }
    }
    // Assemble final `width_new` bins in monotonic left-to-right order.
    let mut bins: Vec<Vec<i32>> = Vec::with_capacity(width_new as usize);
    let mut u = 0usize;
    while u < units.len() {
        if chosen_pair_starts.contains(&u) {
            let mut merged = units[u].clone();
            merged.extend_from_slice(&units[u + 1]);
            bins.push(merged);
            u += 2;
        } else {
            bins.push(units[u].clone());
            u += 1;
        }
    }
    debug_assert_eq!(bins.len(), width_new as usize);

    let mut joined: BTreeMap<(Bed, i32), Vec<u32>> = BTreeMap::new();
    for bed in [Bed::Front, Bed::Back] {
        // Flatten live child loops in contiguous logical order `slot_0..slot_0 + w_old`.
        let mut flat: Vec<(i32, u32)> = Vec::with_capacity(w_old as usize);
        for (c_left, c_w, c_map) in child_specs {
            for offset in 0..*c_w {
                let w = *c_left + offset;
                flat.push((w, c_map[&(bed, w)]));
            }
        }
        debug_assert_eq!(flat.len(), w_old as usize);
        debug_assert_eq!(flat[0].0, slot_0);
        for (b_idx, items) in bins.iter().enumerate() {
            let new_w = left_new + b_idx as i32;
            let mut entries: Vec<(i32, u32)> = items.iter().map(|&i| flat[i as usize]).collect();
            entries.sort_by_key(|&(old_w, _)| (old_w != new_w, old_w));
            joined.insert((bed, new_w), entries.into_iter().map(|(_, id)| id).collect());
        }
    }
    joined
}

/// Computes available non-seam disjoint `(Single, Single)` decrease capacity for a saddle join.
fn saddle_extra_decrease_capacity(child_widths: &[i32]) -> i32 {
    let k = child_widths.len();
    let mut cap = 0i32;
    for (ci, &w) in child_widths.iter().enumerate() {
        let reserved_seam_edges = i32::from(ci > 0) + i32::from(ci + 1 < k);
        cap += (w - reserved_seam_edges).max(0) / 2;
    }
    cap
}

/// Drafts an annular tube with exact parent ownership, front/back passes and bind-off.
/// Full qualification and VM admission remain the ordinary compiler/exporter's job.
///
/// # Errors
/// [`RefusalCode::DegenerateGeometry`] for non-annular, intersecting or unsliceable shells,
/// [`RefusalCode::OutOfRange`] or [`RefusalCode::InvalidDocument`] if `cfg` has invalid fields,
/// [`RefusalCode::BudgetExceeded`] if the shell exceeds the course cap,
/// [`RefusalCode::MachineStateInfeasible`] if the circumference or carrier exceeds machine capacity, or
/// [`RefusalCode::NotConverged`] if the harmonic solve fails.
pub fn draft_autoknit_from_shell(
    shell: &EaseShellMesh,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
    cfg: &AutoKnitConfig,
) -> Result<AutoKnitReport, Refusal> {
    gauge.validate()?;
    profile.validate()?;
    if cfg.name.trim().is_empty() || cfg.yarn_id.trim().is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "AutoKnit config requires non-empty name and yarn_id",
        ));
    }
    CarrierId::new(cfg.carrier_id.as_str())?;
    if !profile.carrier_ids.contains(&cfg.carrier_id) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "AutoKnit carrier '{}' is not available on machine '{}'",
                cfg.carrier_id.as_str(),
                profile.id
            ),
        ));
    }
    Refusal::finite("cam_setting", cfg.cam_setting)?;
    if cfg.cam_setting < profile.cam_setting_range[0]
        || cfg.cam_setting > profile.cam_setting_range[1]
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!(
                "AutoKnit cam setting {} outside machine profile range {:?}",
                cfg.cam_setting, profile.cam_setting_range
            ),
        ));
    }
    if !profile.has_back_bed
        || (profile.backend_kind == MachineBackendKind::BrotherAyab
            && !profile.automated_carriage_control)
    {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "an annular AutoKnit shell requires two addressable main beds with automated transfer/racking support (or hand-knit); it cannot be silently flattened",
        ));
    }
    if cfg.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
        return Err(Refusal::new(
            RefusalCode::UnqualifiedProcess,
            "shell shaping and terminal bind-off require production transfers; use the dedicated calibration-swatch drafter",
        ));
    }
    if cfg.max_idt_flips > 100_000 {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            "AutoKnit max_idt_flips exceeds the bounded limit of 100000",
        ));
    }
    let field = match geometry::HarmonicField::build(shell, cfg.max_idt_flips)? {
        geometry::HarmonicField::Annular(field) => field,
        geometry::HarmonicField::MergeTree(tree) => {
            return draft_autoknit_merge_tree(shell, tree, gauge, profile, cfg);
        }
    };
    let source_shell_sha256 = canonical_json_sha256(shell)?;
    let shell_height_mm = field.height_m * 1000.0;

    let course_height_mm = gauge.blocked_course_height_mm();
    let wale_pitch_mm = gauge.blocked_wale_pitch_mm();
    let raw_courses = (shell_height_mm / course_height_mm).round();
    if !raw_courses.is_finite() || raw_courses > f64::from(MAX_AUTOKNIT_COURSES) {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!(
                "AutoKnit shell height {shell_height_mm:.1} mm requires {raw_courses:.0} courses, exceeding cap {MAX_AUTOKNIT_COURSES}"
            ),
        ));
    }
    if raw_courses < 2.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "AutoKnit shell is too short for one formed course and a terminal bind-off at the selected gauge",
        ));
    }
    let course_count = raw_courses as u32;
    let height_residual_mm = f64::from(course_count) * course_height_mm - shell_height_mm;

    let mut raw_samples = Vec::with_capacity(course_count as usize + 1);
    let mut target_girths_mm = Vec::with_capacity(course_count as usize + 1);
    let mut raw_per_bed = Vec::with_capacity(course_count as usize + 1);
    let max_per_bed = (profile.needle_count.min((i32::MAX / 2) as u32)) as i32;
    for course in 0..=course_count {
        let fraction = f64::from(course) / f64::from(course_count);
        let (harmonic_time, perimeter_m) = field.contour(fraction);
        let shell_girth_mm = perimeter_m * 1000.0;
        let per_bed = (shell_girth_mm / (2.0 * wale_pitch_mm)).round();
        if !per_bed.is_finite()
            || per_bed > f64::from(profile.needle_count)
            || per_bed > f64::from(i32::MAX / 2)
        {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "AutoKnit course {course} girth requires {per_bed:.0} needles per bed, exceeding machine capacity"
                ),
            ));
        }
        if per_bed < 4.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "AutoKnit course {course} is too narrow for an eight-stitch tube at the selected gauge"
                ),
            ));
        }
        raw_samples.push((course, harmonic_time, fraction * shell_height_mm, shell_girth_mm));
        target_girths_mm.push(shell_girth_mm);
        raw_per_bed.push(per_bed as u32);
    }
    // Preserve explicit 3:1 single-course shell-taper refusal before DP scheduling.
    for (idx, window) in raw_per_bed.windows(2).enumerate() {
        let prev = 2 * window[0];
        let next = 2 * window[1];
        let course = (idx + 1) as u32;
        if next > prev.saturating_mul(3) || prev > next.saturating_mul(3) {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "AutoKnit course {course} shaping step ({prev} -> {next} stitches) exceeds the 3:1 single-course expansion/contraction limit"
                ),
            )
            .repair("smooth the shell taper or increase course resolution before drafting"));
        }
    }
    let max_annular_decrease = 2
        * i32::from(profile.max_loops_per_hook.saturating_sub(1))
            .min((profile.max_racking_quarter_pitches / 4).max(0));
    let planned_per_bed = solve_annular_viterbi_widths(
        &target_girths_mm,
        wale_pitch_mm,
        max_per_bed,
        max_annular_decrease,
    )?;
    let mut courses = Vec::with_capacity(raw_samples.len());
    for (&(course, harmonic_time, distance_from_start_mm, shell_girth_mm), &per_bed) in
        raw_samples.iter().zip(&planned_per_bed)
    {
        let stitch_count = 2 * per_bed as u32;
        courses.push(AutoKnitCourse {
            course,
            harmonic_time,
            distance_from_start_mm,
            shell_girth_mm,
            stitch_count,
            girth_residual_mm: f64::from(stitch_count) * wale_pitch_mm - shell_girth_mm,
        });
    }
    for window in courses.windows(2) {
        let prev = window[0].stitch_count;
        let stitch_count = window[1].stitch_count;
        let course = window[1].course;
        if stitch_count > prev.saturating_mul(3) || prev > stitch_count.saturating_mul(3) {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "AutoKnit course {course} shaping step ({prev} -> {stitch_count} stitches) exceeds the 3:1 single-course expansion/contraction limit"
                ),
            )
            .repair("smooth the shell taper or increase course resolution before drafting"));
        }
    }
    enforce_girth_residual_gate(&courses, cfg.allow_excess_girth_residual)?;
    let mut stitch_budget = 0usize;
    for course in &courses {
        stitch_budget = stitch_budget
            .checked_add(course.stitch_count as usize)
            .ok_or_else(|| {
                Refusal::new(
                    RefusalCode::BudgetExceeded,
                    "AutoKnit stitch count overflow",
                )
            })?;
        if stitch_budget > MAX_AUTOKNIT_STITCHES {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!("AutoKnit graph exceeds its {MAX_AUTOKNIT_STITCHES}-stitch budget"),
            ));
        }
    }

    let mut stitches = Vec::with_capacity(stitch_budget);
    let mut passes = Vec::with_capacity(courses.len() * 2);
    let mut prev_front: BTreeMap<i32, u32> = BTreeMap::new();
    let mut prev_back: BTreeMap<i32, u32> = BTreeMap::new();
    let mut next_id = 0u32;
    let max_abs_girth_residual_mm = courses
        .iter()
        .map(|c| c.girth_residual_mm.abs())
        .fold(0.0_f64, f64::max);
    let est_loop_mm = 2.6 * wale_pitch_mm;
    for course in &courses {
        let c = course.course;
        let per_bed = (course.stitch_count / 2) as i32;
        let left = -(per_bed / 2);
        let right = left + per_bed - 1;
        let mut cur_front = BTreeMap::new();
        let mut cur_back = BTreeMap::new();
        let mut bind_chain = None;
        for bed in [Bed::Front, Bed::Back] {
            let (prev_bed, cur_bed) = if bed == Bed::Front {
                (&prev_front, &mut cur_front)
            } else {
                (&prev_back, &mut cur_back)
            };
            let mut wales: Vec<i32> = (left..=right).collect();
            let direction = if bed == Bed::Front {
                CourseDir::Plus
            } else {
                wales.reverse();
                CourseDir::Minus
            };
            let mut stitch_ids = Vec::with_capacity(wales.len());
            for w in wales {
                let mut parents = Vec::new();
                if let Some(&pid) = prev_bed.get(&w) {
                    push_parent(&mut parents, pid, profile)?;
                }
                if w == left {
                    for (&old_wale, &pid) in prev_bed.range(..left).rev() {
                        check_shaping_reach(old_wale, w, profile)?;
                        push_parent(&mut parents, pid, profile)?;
                    }
                }
                if w == right {
                    for (&old_wale, &pid) in prev_bed.range((right + 1)..) {
                        check_shaping_reach(old_wale, w, profile)?;
                        push_parent(&mut parents, pid, profile)?;
                    }
                }
                let kind = if c == course_count {
                    if parents.len() != 1 {
                        return Err(Refusal::new(
                            RefusalCode::MachineStateInfeasible,
                            "AutoKnit terminal bind-off requires one retained loop per needle",
                        ));
                    }
                    if let Some(pid) = bind_chain {
                        push_parent(&mut parents, pid, profile)?;
                    }
                    bind_chain = Some(next_id);
                    LoopKind::BindOff
                } else if parents.is_empty() {
                    LoopKind::CastOn
                } else if parents.len() > 1 {
                    LoopKind::Decrease
                } else if bed == Bed::Back {
                    LoopKind::Purl
                } else {
                    LoopKind::Knit
                };
                stitches.push(StitchNode {
                    id: next_id,
                    course: c,
                    wale: w,
                    bed,
                    kind,
                    parents,
                    split_to: None,
                    carrier_ids: vec![cfg.carrier_id.clone()],
                    yarn_id: cfg.yarn_id.clone(),
                    cam_stitch_setting: CamStitchSetting {
                        setting: cfg.cam_setting,
                        machine_family: profile.id.clone(),
                    },
                    yarn_length_mm: Some(est_loop_mm),
                });
                stitch_ids.push(next_id);
                cur_bed.insert(w, next_id);
                next_id += 1;
            }
            passes.push(KnitPass {
                direction,
                stitch_ids,
            });
        }
        prev_front = cur_front;
        prev_back = cur_back;
    }

    let total_yarn_m = stitches.len() as f64 * est_loop_mm / 1000.0;
    let mut metadata = BTreeMap::new();
    metadata.insert(
        "pathway".to_string(),
        "autoknit_annular_intrinsic_harmonic".to_string(),
    );
    // An annulus alone does not identify a body part. Retain only an explicit
    // same-side cuff/armhole pair or hem/neck pair; source geometry may be posed
    // horizontally, so a sleeve's anatomical direction cannot come from world z.
    let start_boundary = shell
        .boundary_rings
        .iter()
        .find(|ring| ring.is_start)
        .expect("annular field validated one start ring");
    let end_boundary = shell
        .boundary_rings
        .iter()
        .find(|ring| !ring.is_start)
        .expect("annular field validated one end ring");
    let (surface_topology, anatomical_growth) =
        match (start_boundary.name.as_str(), end_boundary.name.as_str()) {
            ("left_wrist_cuff", "left_armhole") => ("left_sleeve_tube", Some("proximal")),
            ("left_armhole", "left_wrist_cuff") => ("left_sleeve_tube", Some("distal")),
            ("right_wrist_cuff", "right_armhole") => ("right_sleeve_tube", Some("proximal")),
            ("right_armhole", "right_wrist_cuff") => ("right_sleeve_tube", Some("distal")),
            ("hem" | "waist_hem", "neck") | ("neck", "hem" | "waist_hem") => ("torso_tube", None),
            _ => ("annular_unplaced", None),
        };
    metadata.insert("surface_topology".to_string(), surface_topology.to_string());
    for ring in &shell.boundary_rings {
        metadata.insert(
            if ring.is_start {
                "source_start_boundary"
            } else {
                "source_end_boundary"
            }
            .to_string(),
            ring.name.clone(),
        );
    }
    // Vertical placement is a separate fact: overlapping source ring heights cannot
    // be guessed as upward or downward torso growth.
    let ring_z_range = |is_start| {
        shell
            .boundary_rings
            .iter()
            .find(|ring| ring.is_start == is_start)
            .unwrap()
            .vertices
            .iter()
            .map(|&vertex| shell.vertices_m[vertex as usize][2])
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), z| {
                (lo.min(z), hi.max(z))
            })
    };
    let (start_min, start_max) = ring_z_range(true);
    let (end_min, end_max) = ring_z_range(false);
    let course_growth_direction = match anatomical_growth {
        Some(direction) => direction,
        None if start_max < end_min => "upward",
        None if end_max < start_min => "downward",
        None => "unplaced",
    };
    metadata.insert(
        "course_growth_direction".to_string(),
        course_growth_direction.to_string(),
    );
    metadata.insert(
        "source_body_sha256".to_string(),
        shell.source_body_sha256.clone(),
    );
    metadata.insert("idt_flips_applied".to_string(), field.flips.to_string());
    metadata.insert(
        "shell_height_mm".to_string(),
        format!("{shell_height_mm:.2}"),
    );
    metadata.insert(
        "max_abs_girth_residual_mm".to_string(),
        format!("{max_abs_girth_residual_mm:.2}"),
    );
    metadata.insert(
        "source_shell_sha256".to_string(),
        source_shell_sha256.clone(),
    );
    metadata.insert(
        "geometry_method".to_string(),
        "intrinsic_metric_harmonic_coarea_mean_normal_span".to_string(),
    );
    metadata.insert(
        "height_residual_mm".to_string(),
        format!("{height_residual_mm:+.6}"),
    );
    metadata.insert("construction_scope".to_string(), "One annular tube; no branch synthesis, local short-row correction, drape or physical-fit claim. Widening uses edge cast-ons; the final bind-off loop requires operator tail securing.".to_string());
    metadata.insert(
        "yarn_length_basis".to_string(),
        "Geometric estimate: 2.6 times blocked wale pitch per loop; not measured yarn consumption."
            .to_string(),
    );

    let doc = KnitDoc {
        schema: KNIT_SCHEMA.to_string(),
        name: cfg.name.clone(),
        wearer_age_class: cfg.wearer_age_class,
        gauge: gauge.clone(),
        stitches,
        short_row_turns: vec![],
        passes,
        cable_groups: vec![],
        yarn_runs: vec![YarnRun {
            run_id: 0,
            carrier_id: cfg.carrier_id.clone(),
            yarn_id: cfg.yarn_id.clone(),
            start_course: 0,
            end_course: course_count,
            total_yarn_length_m: total_yarn_m,
            cut_tail_mm: Some(15.0),
        }],
        has_hood_or_neck_drawstring: cfg.has_hood_or_neck_drawstring,
        metadata,
    };
    doc.validate()?;

    Ok(AutoKnitReport {
        doc,
        source_shell_sha256,
        geometry_method: "intrinsic_metric_harmonic_coarea_mean_normal_span".to_string(),
        idt_flips_applied: field.flips,
        min_cotangent_weight: field.min_weight,
        shell_height_mm,
        course_count,
        height_residual_mm,
        max_abs_girth_residual_mm,
        courses,
    })
}

fn push_parent(
    parents: &mut Vec<ParentRef>,
    stitch_id: u32,
    profile: &MachineProfile,
) -> Result<(), Refusal> {
    if parents.len() >= usize::from(profile.max_loops_per_hook) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "AutoKnit shaping exceeds the machine's live-loop stack capacity",
        )
        .repair("reduce the source shell taper per course or use a finer course gauge"));
    }
    parents.push(ParentRef {
        stitch_id,
        stack_pos: parents.len() as u8,
    });
    Ok(())
}

fn check_shaping_reach(from: i32, to: i32, profile: &MachineProfile) -> Result<(), Refusal> {
    if (i64::from(from) - i64::from(to)).abs() * 4 > i64::from(profile.max_racking_quarter_pitches)
    {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "AutoKnit shaping exceeds the machine's transfer racking reach",
        )
        .repair("reduce the source shell taper per course or use a finer course gauge"));
    }
    Ok(())
}

/// Synthesize a V-bed-VM-verifiable interleaved half-gauge multi-tube `KnitDoc` from a genus-zero
/// Reeb merge tree (e.g., two sleeves + torso merging at underarm saddles into one raglan yoke).
fn draft_autoknit_merge_tree(
    shell: &EaseShellMesh,
    tree: geometry::ReebMergeTree,
    gauge: &GaugeSpec,
    profile: &MachineProfile,
    cfg: &AutoKnitConfig,
) -> Result<AutoKnitReport, Refusal> {
    let source_shell_sha256 = canonical_json_sha256(shell)?;
    let course_height_mm = gauge.blocked_course_height_mm();
    let wale_pitch_mm = gauge.blocked_wale_pitch_mm();

    // Collapse any tiny (< 2 course) intermediate non-leaf branch between near-simultaneous
    // left/right underarm saddles directly into its parent merge saddle so symmetric and slightly
    // staggered anatomical armpits produce one clean 3-tube raglan join without 0-course stubs.
    let mut saddle_by_out: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    let mut saddle_time: BTreeMap<usize, f64> = BTreeMap::new();
    for s in &tree.saddles {
        saddle_by_out.insert(s.out_branch, s.in_branches.clone());
        saddle_time.insert(s.out_branch, s.harmonic_time);
    }
    let mut active_saddles: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    fn collect_effective_children(
        branch_id: usize,
        tree: &geometry::ReebMergeTree,
        saddle_by_out: &BTreeMap<usize, Vec<usize>>,
        course_height_mm: f64,
        out_children: &mut Vec<usize>,
        active_saddles: &mut BTreeMap<usize, Vec<usize>>,
    ) {
        let Some(children) = saddle_by_out.get(&branch_id) else {
            out_children.push(branch_id);
            return;
        };
        let mut resolved = Vec::new();
        for &c in children {
            let is_leaf = tree.branches[c].start_ring.is_some();
            let c_courses = (tree.branches[c].height_m * 1000.0 / course_height_mm).round();
            if !is_leaf && c_courses < 2.0 && saddle_by_out.contains_key(&c) {
                collect_effective_children(
                    c,
                    tree,
                    saddle_by_out,
                    course_height_mm,
                    &mut resolved,
                    active_saddles,
                );
            } else {
                if saddle_by_out.contains_key(&c) {
                    let mut sub = Vec::new();
                    collect_effective_children(
                        c,
                        tree,
                        saddle_by_out,
                        course_height_mm,
                        &mut sub,
                        active_saddles,
                    );
                    active_saddles.insert(c, sub);
                }
                resolved.push(c);
            }
        }
        out_children.extend(resolved);
    }
    let mut root_children = Vec::new();
    collect_effective_children(
        tree.root_branch,
        &tree,
        &saddle_by_out,
        course_height_mm,
        &mut root_children,
        &mut active_saddles,
    );
    active_saddles.insert(tree.root_branch, root_children);

    // Order children deterministically left-to-right (anatomical left_wrist_cuff/left_armhole |
    // waist_hem/neck | right_wrist_cuff/right_armhole when present, else by start_centroid_x).
    let branch_sort_key = |bid: usize| -> (u8, i64, usize) {
        let b = &tree.branches[bid];
        let rank = match b.start_ring.as_deref() {
            Some("left_wrist_cuff" | "left_ankle_cuff" | "left_armhole") => 0,
            Some("waist_hem" | "hem" | "neck") => 1,
            Some("right_wrist_cuff" | "right_ankle_cuff" | "right_armhole") => 2,
            _ => 1,
        };
        (rank, (b.start_centroid_x * 1e6).round() as i64, bid)
    };
    for children in active_saddles.values_mut() {
        children.sort_by_key(|&bid| branch_sort_key(bid));
        if children.len() > 3 {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "AutoKnit merge saddle joins {} branches simultaneously; single-round underarm racking supports at most 3 branches",
                    children.len()
                ),
            )
            .repair("separate merge saddles or supply a 2- or 3-branch merge tree"));
        }
    }

    // Collect participating branches and leaf order via left-to-right DFS from root.
    let mut leaves: Vec<usize> = Vec::new();
    let mut topo_bottom_up: Vec<usize> = Vec::new();
    fn dfs_order(
        bid: usize,
        active_saddles: &BTreeMap<usize, Vec<usize>>,
        leaves: &mut Vec<usize>,
        post: &mut Vec<usize>,
    ) {
        if let Some(children) = active_saddles.get(&bid) {
            for &c in children {
                dfs_order(c, active_saddles, leaves, post);
            }
        } else {
            leaves.push(bid);
        }
        post.push(bid);
    }
    dfs_order(
        tree.root_branch,
        &active_saddles,
        &mut leaves,
        &mut topo_bottom_up,
    );

    if leaves.len() < 2 {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "AutoKnit merge tree requires at least two starting leaf branches",
        ));
    }

    // Assign distinct available yarn carriers from profile.carrier_ids, with cfg.carrier_id on
    // the leftmost leaf so the final unified upper tube finishes on cfg.carrier_id.
    let mut leaf_carriers: Vec<CarrierId> = Vec::with_capacity(leaves.len());
    leaf_carriers.push(cfg.carrier_id.clone());
    for cid in &profile.carrier_ids {
        if leaf_carriers.len() == leaves.len() {
            break;
        }
        if !leaf_carriers.contains(cid) {
            leaf_carriers.push(cid.clone());
        }
    }
    if leaf_carriers.len() < leaves.len() {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "AutoKnit Reeb merge tree requires {} distinct available yarn carriers, but '{}' provides {}",
                leaves.len(),
                profile.id,
                profile.carrier_ids.len()
            ),
        )
        .repair("select a multi-carrier V-bed machine profile with enough yarn carriers"));
    }
    let mut branch_carrier: BTreeMap<usize, CarrierId> = BTreeMap::new();
    for (&leaf_id, cid) in leaves.iter().zip(&leaf_carriers) {
        branch_carrier.insert(leaf_id, cid.clone());
    }
    for &bid in &topo_bottom_up {
        if let Some(children) = active_saddles.get(&bid) {
            let inherited = branch_carrier[&children[0]].clone();
            branch_carrier.insert(bid, inherited);
        }
    }

    // Course counts per branch (every branch has at least 4 courses for clean anchor + shaping;
    // root includes terminal bind-off on its last course).
    let mut branch_courses: BTreeMap<usize, u32> = BTreeMap::new();
    let mut depth_below: BTreeMap<usize, u32> = BTreeMap::new();
    for &bid in &topo_bottom_up {
        let h_mm = tree.branches[bid].height_m * 1000.0;
        let raw = (h_mm / course_height_mm).round();
        if !raw.is_finite() || raw > f64::from(MAX_AUTOKNIT_COURSES) {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!("AutoKnit branch {bid} height {h_mm:.1} mm exceeds course cap"),
            ));
        }
        let is_leaf = !active_saddles.contains_key(&bid);
        let c = if tree.reversed_top_down && is_leaf {
            // Top-down split shells (such as sleeveless torso openings {left_armhole, neck,
            // right_armhole} joining across narrow shoulder bridges) can have short (~3-6 mm)
            // collar/shoulder leaf spans; allow any positive >= 1.0 mm leaf opening with at least
            // 2 rounds (cast-on + plain anchor round) and round up so fine gauges get a connected
            // increase round when the shoulder flare spans > 2 courses.
            if h_mm < 1.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "AutoKnit branch {bid} ({h_mm:.1} mm) is too short for formed courses at the selected gauge"
                    ),
                ));
            }
            (h_mm / course_height_mm).ceil().max(2.0) as u32
        } else {
            let min_c = 4.0;
            if raw < 2.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "AutoKnit branch {bid} ({h_mm:.1} mm) is too short for formed courses at the selected gauge"
                    ),
                ));
            }
            raw.max(min_c) as u32
        };
        branch_courses.insert(bid, c);
        let below = match active_saddles.get(&bid) {
            Some(children) => children.iter().map(|ch| depth_below[ch]).max().unwrap_or(0),
            None => 0,
        };
        let total = below.checked_add(c).ok_or_else(|| {
            Refusal::new(
                RefusalCode::BudgetExceeded,
                "AutoKnit merge-tree course count overflow",
            )
        })?;
        if total > MAX_AUTOKNIT_COURSES {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!("AutoKnit merge tree exceeds {MAX_AUTOKNIT_COURSES}-course cap"),
            ));
        }
        depth_below.insert(bid, total);
    }

    // Schedule global [start_course, finish_course] for every branch so sibling branches finish
    // simultaneously on `join_course - 1`. Course 0 is the earliest cast-on; `end_course` is the
    // terminal bind-off course of `root_branch`.
    let root_total = depth_below[&tree.root_branch];
    let end_course = root_total; // course 0..=end_course (root_total formed courses after earliest cast-on)
    let mut start_course: BTreeMap<usize, u32> = BTreeMap::new();
    let mut finish_course: BTreeMap<usize, u32> = BTreeMap::new();
    fn assign_schedule(
        bid: usize,
        finish: u32,
        is_root: bool,
        active_saddles: &BTreeMap<usize, Vec<usize>>,
        branch_courses: &BTreeMap<usize, u32>,
        start_course: &mut BTreeMap<usize, u32>,
        finish_course: &mut BTreeMap<usize, u32>,
    ) {
        let len = branch_courses[&bid];
        // For root: finish = end_course, bind-off on end_course, so root runs len+1 indices
        // (join_course ..= end_course) where join_course = end_course - len + 1? Keep exact
        // `len` active rounds for non-root (`finish + 1 - len ..= finish`), and for root
        // `join_course = finish - len` ..= `finish` (len formed rounds + bind-off at finish).
        let start = if is_root {
            finish - len + 1
        } else {
            finish + 1 - len
        };
        start_course.insert(bid, start);
        finish_course.insert(bid, finish);
        if let Some(children) = active_saddles.get(&bid) {
            for &c in children {
                assign_schedule(
                    c,
                    start - 1,
                    false,
                    active_saddles,
                    branch_courses,
                    start_course,
                    finish_course,
                );
            }
        }
    }
    assign_schedule(
        tree.root_branch,
        end_course,
        true,
        &active_saddles,
        &branch_courses,
        &mut start_course,
        &mut finish_course,
    );
    // Shift so earliest leaf cast-on starts at course 0.
    let min_start = *start_course.values().min().unwrap_or(&0);
    if min_start > 0 {
        for v in start_course.values_mut() {
            *v -= min_start;
        }
        for v in finish_course.values_mut() {
            *v -= min_start;
        }
    }
    let final_end_course = finish_course[&tree.root_branch];

    let max_per_bed = (profile.needle_count / 2) as i32;
    let shaping = half_gauge_shaping_envelope(profile, gauge, cfg.wearer_age_class);
    let max_shrink = shaping.max_shrink;
    let target_logical_width = |girth_mm: f64| -> Result<i32, Refusal> {
        let per_bed = (girth_mm / (2.0 * wale_pitch_mm)).round();
        if !per_bed.is_finite() || per_bed > f64::from(max_per_bed) {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "AutoKnit branch girth {girth_mm:.1} mm exceeds half-gauge bed capacity on '{}'",
                    profile.id
                ),
            ));
        }
        if per_bed < 4.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "AutoKnit branch girth {girth_mm:.1} mm is too narrow for an eight-stitch tube at the selected gauge"
                ),
            ));
        }
        Ok(per_bed as i32)
    };

    // Sample each branch's intrinsic contours with uniform inter-course straddling across Morse
    // saddles: leaf cast-on starts at exact frac = 0.0 and stops one step before the saddle cusp;
    // root join starts one step past the saddle cusp and finishes at exact terminal frac = 1.0;
    // internal branches straddle both saddles cleanly at (k + 0.5) / n_rounds.
    let mut branch_girths_mm: BTreeMap<usize, Vec<(f64, f64)>> = BTreeMap::new();
    let mut branch_raw_w: BTreeMap<usize, Vec<i32>> = BTreeMap::new();
    for &bid in &topo_bottom_up {
        let s = start_course[&bid];
        let f = finish_course[&bid];
        let n_rounds = (f - s + 1) as usize;
        let b = &tree.branches[bid];
        let is_leaf = !active_saddles.contains_key(&bid);
        let is_root = bid == tree.root_branch;
        let mut samples = Vec::with_capacity(n_rounds);
        let mut raw_w = Vec::with_capacity(n_rounds);
        for k in 0..n_rounds {
            let frac = if is_leaf {
                k as f64 / n_rounds as f64
            } else if is_root {
                (k + 1) as f64 / n_rounds as f64
            } else {
                (k as f64 + 0.5) / n_rounds as f64
            };
            let (ht, perim_m) = b.contour(frac);
            let girth_mm = perim_m * 1000.0;
            samples.push((ht, girth_mm));
            raw_w.push(target_logical_width(girth_mm)?);
        }
        branch_girths_mm.insert(bid, samples);
        branch_raw_w.insert(bid, raw_w);
    }

    // Joint bottom-up exact rate-limited Viterbi DP across the entire merge tree.
    // For each branch `bid`, `exit_tables[bid]` maps each feasible exit width `w_exit` to
    // `(min_subtree_cost, widths_of_bid, chosen_child_exit_widths_if_saddle)`.
    type ExitEntry = (f64, Vec<i32>, Option<Vec<i32>>);
    let mut exit_tables: BTreeMap<usize, BTreeMap<i32, ExitEntry>> = BTreeMap::new();

    // Helper running banded exact Viterbi DP for a branch whose widths stay `<= w_cap` (or
    // unbounded up to `max_per_bed` for root), starting from `init_states` at k = 0.
    let run_branch_dp = |girths: &[(f64, f64)],
                         raw_w: &[i32],
                         init_states: &[(i32, bool, f64, usize)],
                         w_ceiling: i32,
                         allow_increase_after_k1: bool,
                         require_bind_off_equal: bool,
                         fixed_exit: Option<i32>|
     -> Vec<(i32, f64, Vec<i32>, usize)> {
        let t_len = girths.len();
        let mut bands: Vec<(i32, i32)> = Vec::with_capacity(t_len);
        for (k, &rw) in raw_w.iter().enumerate() {
            let mut lo = (rw - VITERBI_HALF_BAND).max(4).min(w_ceiling);
            let mut hi = (rw + VITERBI_HALF_BAND).min(w_ceiling).max(4);
            if k == 0 {
                for &(w0, _, _, _) in init_states {
                    lo = lo.min(w0);
                    hi = hi.max(w0);
                }
            }
            if k == t_len - 1
                && let Some(we) = fixed_exit
            {
                lo = we;
                hi = we;
            }
            bands.push((lo, hi));
        }
        // Forward reachability expansion: never truncate a valid `max_shrink` descent or flat hold
        // across steep geometric steps (such as saddle yokes or blocky voxel transitions).
        let expand_end = if fixed_exit.is_some() {
            t_len.saturating_sub(1)
        } else {
            t_len
        };
        for k in 1..expand_end {
            let min_reachable_hi = (bands[k - 1].1 - max_shrink).max(4).min(w_ceiling);
            bands[k].1 = bands[k].1.max(min_reachable_hi);
            bands[k].0 = bands[k].0.min(bands[k - 1].0.min(w_ceiling));
        }
        if require_bind_off_equal && t_len >= 2 {
            let u_lo = bands[t_len - 2].0.min(bands[t_len - 1].0);
            let u_hi = bands[t_len - 2].1.max(bands[t_len - 1].1);
            bands[t_len - 2] = (u_lo, u_hi);
            bands[t_len - 1] = (u_lo, u_hi);
        }

        // State at course k: index `ci = (w - lo) as usize`, flag `dec ∈ {0 (false), 1 (true)}`.
        let mut dp: Vec<Vec<[f64; 2]>> = Vec::with_capacity(t_len);
        let mut back: Vec<Vec<[(usize, usize); 2]>> = Vec::with_capacity(t_len);
        let mut init_tag: Vec<[usize; 2]> =
            vec![[0; 2]; (bands[0].1 - bands[0].0 + 1) as usize];

        let (lo0, hi0) = bands[0];
        let mut row0 = vec![[f64::INFINITY; 2]; (hi0 - lo0 + 1) as usize];
        for &(w0, dec0, cost0, tag0) in init_states {
            if w0 < lo0 || w0 > hi0 || w0 > w_ceiling {
                continue;
            }
            let ci = (w0 - lo0) as usize;
            let d = usize::from(dec0);
            if cost0 < row0[ci][d] {
                row0[ci][d] = cost0;
                init_tag[ci][d] = tag0;
            }
        }
        dp.push(row0);
        back.push(vec![[(0, 0); 2]; (hi0 - lo0 + 1) as usize]);

        for k in 1..t_len {
            let (p_lo, p_hi) = bands[k - 1];
            let (c_lo, c_hi) = bands[k];
            let c_len = (c_hi - c_lo + 1) as usize;
            let mut row = vec![[f64::INFINITY; 2]; c_len];
            let mut ptr = vec![[(0usize, 0usize); 2]; c_len];
            let is_bind_off = require_bind_off_equal && k == t_len - 1;
            let can_grow_here = allow_increase_after_k1 && k >= 2 && !is_bind_off;

            for (ci, w) in (c_lo..=c_hi).enumerate() {
                let emit = viterbi_girth_cost(w, girths[k].1, wale_pitch_mm);
                if is_bind_off {
                    if w >= p_lo && w <= p_hi {
                        let pi = (w - p_lo) as usize;
                        for pd in 0..2 {
                            let pc = dp[k - 1][pi][pd];
                            if pc.is_finite() {
                                let cand = pc + emit;
                                if cand < row[ci][0] {
                                    row[ci][0] = cand;
                                    ptr[ci][0] = (pi, pd);
                                }
                            }
                        }
                    }
                    continue;
                }
                // 1) Hold (`w_prev == w`) -> cur_dec = false (0)
                if w >= p_lo && w <= p_hi {
                    let pi = (w - p_lo) as usize;
                    for pd in 0..2 {
                        let pc = dp[k - 1][pi][pd];
                        if pc.is_finite() {
                            let cand = pc + emit;
                            if cand < row[ci][0] {
                                row[ci][0] = cand;
                                ptr[ci][0] = (pi, pd);
                            }
                        }
                    }
                }
                // 2) Increase (`w - 2 <= w_prev < w`, requires `pd == 0`) -> cur_dec = false (0)
                if can_grow_here {
                    let p_start = (w - 2).max(p_lo);
                    let p_end = (w - 1).min(p_hi);
                    if p_start <= p_end {
                        for w_prev in p_start..=p_end {
                            let pi = (w_prev - p_lo) as usize;
                            let pc = dp[k - 1][pi][0];
                            if pc.is_finite() {
                                let tv = VITERBI_TV_WEIGHT * f64::from(w - w_prev);
                                let cand = pc + emit + tv;
                                if cand < row[ci][0] {
                                    row[ci][0] = cand;
                                    ptr[ci][0] = (pi, 0);
                                }
                            }
                        }
                    }
                }
                // 3) Decrease (`w < w_prev <= min(w + max_shrink, 2*w)`) -> cur_dec = true (1)
                if max_shrink > 0 {
                    let p_start = (w + 1).max(p_lo);
                    let p_end = (w.saturating_add(max_shrink))
                        .min(w.saturating_mul(2))
                        .min(p_hi);
                    if p_start <= p_end {
                        for w_prev in p_start..=p_end {
                            let pi = (w_prev - p_lo) as usize;
                            for pd in 0..2 {
                                let pc = dp[k - 1][pi][pd];
                                if pc.is_finite() {
                                    let tv = VITERBI_TV_WEIGHT * f64::from(w_prev - w);
                                    let cand = pc + emit + tv;
                                    if cand < row[ci][1] {
                                        row[ci][1] = cand;
                                        ptr[ci][1] = (pi, pd);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            dp.push(row);
            back.push(ptr);
        }

        let last_row = dp.last().expect("nonempty dp");
        let (last_lo, last_hi) = bands[t_len - 1];
        let mut outcomes = Vec::new();
        for (ci, w_exit) in (last_lo..=last_hi).enumerate() {
            let (best_cost, best_d) = if last_row[ci][0] <= last_row[ci][1] {
                (last_row[ci][0], 0usize)
            } else {
                (last_row[ci][1], 1usize)
            };
            if !best_cost.is_finite() {
                continue;
            }
            let mut traj = vec![0i32; t_len];
            let mut cur_ci = ci;
            let mut cur_d = best_d;
            for k in (0..t_len).rev() {
                traj[k] = bands[k].0 + cur_ci as i32;
                if k > 0 {
                    let (p_ci, p_d) = back[k][cur_ci][cur_d];
                    cur_ci = p_ci;
                    cur_d = p_d;
                }
            }
            let tag = init_tag[cur_ci][cur_d];
            outcomes.push((w_exit, best_cost, traj, tag));
        }
        outcomes
    };

    for &bid in &topo_bottom_up {
        let girths = &branch_girths_mm[&bid];
        let raw_w = &branch_raw_w[&bid];
        let mut table: BTreeMap<i32, ExitEntry> = BTreeMap::new();

        if let Some(children) = active_saddles.get(&bid) {
            let m = children.len();
            // Exact 1D convolution of child exit-width tables enforcing total width <= max_per_bed.
            let mut conv: BTreeMap<i32, (f64, Vec<i32>)> = BTreeMap::new();
            conv.insert(0, (0.0, Vec::new()));
            for &cid in children {
                let c_table = &exit_tables[&cid];
                let mut next_conv: BTreeMap<i32, (f64, Vec<i32>)> = BTreeMap::new();
                for (&acc_w, (acc_cost, acc_vec)) in &conv {
                    for (&cw, (c_cost, _, _)) in c_table {
                        let sum_w = acc_w + cw;
                        if sum_w > max_per_bed {
                            continue;
                        }
                        let sum_cost = acc_cost + c_cost;
                        let replace = next_conv
                            .get(&sum_w)
                            .is_none_or(|(prev_c, _)| sum_cost < *prev_c);
                        if replace {
                            let mut v = acc_vec.clone();
                            v.push(cw);
                            next_conv.insert(sum_w, (sum_cost, v));
                        }
                    }
                }
                conv = next_conv;
            }
            if conv.is_empty() {
                let min_raw_sum: i64 = children
                    .iter()
                    .map(|cid| i64::from(*branch_raw_w[cid].last().unwrap_or(&4)))
                    .sum();
                return Err(Refusal::new(
                    RefusalCode::MachineStateInfeasible,
                    format!(
                        "AutoKnit Reeb merge tree needs ~{} half-gauge needles at saddle, exceeding '{}' capacity {}",
                        2 * min_raw_sum,
                        profile.id,
                        profile.needle_count
                    ),
                )
                .repair("use a wider needle bed or a coarser gauge"));
            }

            // Build feasible initial states `(w0, dec=true, total_cost, conv_idx)` at saddle join k=0.
            let conv_list: Vec<(i32, f64, Vec<i32>)> =
                conv.into_iter().map(|(w, (c, v))| (w, c, v)).collect();
            let seam_min_drop = (m as i32) - 1;
            let mut init_states: Vec<(i32, bool, f64, usize)> = Vec::new();
            for (tag, &(w_sum, sum_cost, ref c_widths)) in conv_list.iter().enumerate() {
                let extra_cap = saddle_extra_decrease_capacity(c_widths);
                let max_d = max_shrink
                    .min(seam_min_drop + extra_cap)
                    .min(w_sum / 2);
                if max_d < seam_min_drop {
                    continue;
                }
                let w0_lo = (w_sum - max_d).max(4);
                let w0_hi = (w_sum - seam_min_drop).min(max_per_bed);
                if w0_lo > w0_hi {
                    continue;
                }
                for w0 in w0_lo..=w0_hi {
                    let cost0 = sum_cost
                        + viterbi_girth_cost(w0, girths[0].1, wale_pitch_mm)
                        + VITERBI_TV_WEIGHT * f64::from(w_sum - w0);
                    init_states.push((w0, true, cost0, tag));
                }
            }
            if init_states.is_empty() {
                return Err(Refusal::new(
                    RefusalCode::MachineStateInfeasible,
                    format!(
                        "AutoKnit merge saddle on '{}' has no feasible underarm contraction width",
                        profile.id
                    ),
                ));
            }
            let is_root = bid == tree.root_branch;
            if is_root {
                let outcomes = run_branch_dp(
                    girths,
                    raw_w,
                    &init_states,
                    max_per_bed,
                    true,
                    true,
                    None,
                );
                for (w_exit, cost, traj, tag) in outcomes {
                    let chosen_children = conv_list[tag].2.clone();
                    let replace = table.get(&w_exit).is_none_or(|(pc, _, _)| cost < *pc);
                    if replace {
                        table.insert(w_exit, (cost, traj, Some(chosen_children)));
                    }
                }
            } else {
                let raw_last = *raw_w.last().expect("nonempty branch");
                let exit_lo = (raw_last - 12).max(4);
                let exit_hi = (raw_last + 12).min(max_per_bed);
                for w_exit in exit_lo..=exit_hi {
                    let outcomes = run_branch_dp(
                        girths,
                        raw_w,
                        &init_states,
                        w_exit,
                        false,
                        false,
                        Some(w_exit),
                    );
                    for (_, cost, traj, tag) in outcomes {
                        let chosen_children = conv_list[tag].2.clone();
                        let replace = table.get(&w_exit).is_none_or(|(pc, _, _)| cost < *pc);
                        if replace {
                            table.insert(w_exit, (cost, traj, Some(chosen_children)));
                        }
                    }
                }
            }
        } else {
            // Leaf branch: test candidate arrival widths `w_exit`, keeping all leaf courses `<= w_exit`
            // so sibling tubes pack contiguously with zero bed collisions.
            let raw_last = *raw_w.last().expect("nonempty leaf");
            let exit_lo = (raw_last - 14).max(4);
            let exit_hi = (raw_last + 14).min(max_per_bed);
            let raw0 = raw_w[0];
            for w_exit in exit_lo..=exit_hi {
                let init_lo = (raw0 - VITERBI_HALF_BAND).max(4).min(w_exit);
                let init_hi = (raw0 + VITERBI_HALF_BAND).min(w_exit).max(4);
                let mut init_states = Vec::with_capacity((init_hi - init_lo + 1) as usize);
                for w0 in init_lo..=init_hi {
                    let c0 = viterbi_girth_cost(w0, girths[0].1, wale_pitch_mm);
                    init_states.push((w0, false, c0, 0));
                }
                let outcomes = run_branch_dp(
                    girths,
                    raw_w,
                    &init_states,
                    w_exit,
                    true,
                    false,
                    Some(w_exit),
                );
                for (_, cost, traj, _) in outcomes {
                    let replace = table.get(&w_exit).is_none_or(|(pc, _, _)| cost < *pc);
                    if replace {
                        table.insert(w_exit, (cost, traj, None));
                    }
                }
            }
        }
        if table.is_empty() {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!(
                    "AutoKnit Viterbi DP found no feasible rate-limited stitch schedule for branch {bid} on '{}'",
                    profile.id
                ),
            )
            .repair("use a finer course gauge or a wider needle bed"));
        }
        exit_tables.insert(bid, table);
    }

    // Backtrack globally optimal branch widths from `root_branch` down to every leaf.
    let (&best_root_exit, _) = exit_tables[&tree.root_branch]
        .iter()
        .min_by(|a, b| a.1.0.total_cmp(&b.1.0).then(a.0.cmp(b.0)))
        .ok_or_else(|| {
            Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "AutoKnit Viterbi DP found no feasible terminal width",
            )
        })?;
    let mut branch_widths: BTreeMap<usize, Vec<i32>> = BTreeMap::new();
    fn backtrack_widths(
        bid: usize,
        w_exit: i32,
        active_saddles: &BTreeMap<usize, Vec<usize>>,
        exit_tables: &BTreeMap<usize, BTreeMap<i32, ExitEntry>>,
        out: &mut BTreeMap<usize, Vec<i32>>,
    ) {
        let (_, traj, chosen_children) = &exit_tables[&bid][&w_exit];
        out.insert(bid, traj.clone());
        if let (Some(children), Some(child_exits)) = (active_saddles.get(&bid), chosen_children) {
            for (&cid, &cw) in children.iter().zip(child_exits) {
                backtrack_widths(cid, cw, active_saddles, exit_tables, out);
            }
        }
    }
    backtrack_widths(
        tree.root_branch,
        best_root_exit,
        &active_saddles,
        &exit_tables,
        &mut branch_widths,
    );

    // Allocate contiguous logical needle intervals left-to-right across leaves.
    let mut cursor_wale = 0i32;
    let mut leaf_slot: BTreeMap<usize, (i32, i32)> = BTreeMap::new();
    for &lid in &leaves {
        let w = *branch_widths[&lid].last().expect("leaf final width");
        leaf_slot.insert(lid, (cursor_wale, w));
        cursor_wale += w;
    }
    let required_needles = 2 * i64::from(cursor_wale);
    if required_needles > i64::from(profile.needle_count) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "AutoKnit Reeb merge tree needs {required_needles} half-gauge needles, but '{}' has {}",
                profile.id, profile.needle_count
            ),
        )
        .repair("use a wider needle bed or a coarser gauge"));
    }

    // Track logical interval `(cur_left, cur_width)` and allowed bed bounds `(bound_lo, bound_hi)`
    // of every active branch so widening/narrowing never collides with sibling tubes or bed edges.
    let est_loop_mm = 2.6 * wale_pitch_mm;
    let mut builder = HalfGaugeRounds {
        yarn_id: &cfg.yarn_id,
        cam_setting: cfg.cam_setting,
        profile,
        loop_length_mm: est_loop_mm,
        stitches: Vec::new(),
        passes: Vec::new(),
    };
    let mut live_loops: BTreeMap<usize, BTreeMap<(Bed, i32), u32>> = BTreeMap::new();
    let mut courses_report: Vec<AutoKnitCourse> = Vec::with_capacity(final_end_course as usize + 1);
    let mut saddle_courses: Vec<(usize, u32, f64, usize)> = Vec::new();
    let mut branch_span: BTreeMap<usize, (i32, i32)> = BTreeMap::new();
    let mut branch_bounds: BTreeMap<usize, (i32, i32)> = BTreeMap::new();
    for (&lid, &(slot_left, slot_w)) in &leaf_slot {
        branch_bounds.insert(lid, (slot_left, slot_left + slot_w - 1));
    }

    for course in 0..=final_end_course {
        let mut course_girth_mm = 0.0;
        let mut course_stitches = 0u32;
        let mut course_t_sum = 0.0;
        let mut course_t_cnt = 0usize;

        for &bid in &topo_bottom_up {
            let s = start_course[&bid];
            let f = finish_course[&bid];
            if course < s || course > f {
                continue;
            }
            let local = (course - s) as usize;
            let (ht, girth_mm) = branch_girths_mm[&bid][local];
            let width = branch_widths[&bid][local];
            let carrier = &branch_carrier[&bid];
            let is_bind_off = bid == tree.root_branch && course == final_end_course;

            let parents: BTreeMap<(Bed, i32), Vec<u32>> =
                if local == 0 && active_saddles.contains_key(&bid) {
                    // Merge saddle join course: monotonic distributed contraction across all live
                    // child loops guaranteeing real 2-parent seam decreases + <=2 loops/hook +
                    // bounded racking + Knaster-Tarski acyclic transfer resolution.
                    let children = &active_saddles[&bid];
                    let mut child_specs: Vec<(i32, i32, BTreeMap<(Bed, i32), u32>)> =
                        Vec::with_capacity(children.len());
                    for &child_id in children {
                        let (c_left, c_w) = branch_span[&child_id];
                        let child_live = live_loops
                            .remove(&child_id)
                            .expect("child live loops ready at merge saddle");
                        child_specs.push((c_left, c_w, child_live));
                    }
                    let w_old: i32 = child_specs.iter().map(|&(_, w, _)| w).sum();
                    let slot_0 = child_specs[0].0;
                    let d = w_old - width;
                    let shift_left = (d / 2)
                        .max(d - shaping.max_shift_logical)
                        .clamp(0, shaping.max_shift_left_in);
                    let left_new = slot_0 + shift_left;
                    let joined = map_saddle_join_contraction(&child_specs, left_new, width);
                    branch_span.insert(bid, (left_new, width));
                    if bid == tree.root_branch {
                        branch_bounds.insert(bid, (0, max_per_bed - 1));
                    } else {
                        branch_bounds.insert(bid, (slot_0, slot_0 + w_old - 1));
                    }
                    saddle_courses.push((
                        bid,
                        course,
                        *saddle_time.get(&bid).unwrap_or(&ht),
                        children.len(),
                    ));
                    joined
                } else if local == 0 {
                    // Leaf cast-on round: left-align when coarse child float caps forbid leftward
                    // widening; otherwise center inside its allocated contiguous bed slot.
                    let (bound_lo, bound_hi) = branch_bounds[&bid];
                    let slot_w = bound_hi - bound_lo + 1;
                    let left = if shaping.max_shift_left_out == 0 {
                        bound_lo
                    } else {
                        bound_lo + (slot_w - width) / 2
                    };
                    branch_span.insert(bid, (left, width));
                    let mut map: BTreeMap<(Bed, i32), Vec<u32>> = BTreeMap::new();
                    for bed in [Bed::Front, Bed::Back] {
                        for wale in left..(left + width) {
                            map.insert((bed, wale), Vec::new());
                        }
                    }
                    map
                } else {
                    let (prev_left, prev_w) = branch_span[&bid];
                    let prev_right = prev_left + prev_w - 1;
                    let (bound_lo, bound_hi) = branch_bounds[&bid];
                    let prev_m = live_loops
                        .get(&bid)
                        .expect("previous course live loops present");
                    let mut map: BTreeMap<(Bed, i32), Vec<u32>> = BTreeMap::new();
                    let new_left = if width == prev_w {
                        for bed in [Bed::Front, Bed::Back] {
                            for wale in prev_left..=prev_right {
                                map.insert((bed, wale), vec![prev_m[&(bed, wale)]]);
                            }
                        }
                        prev_left
                    } else if width < prev_w {
                        let d = prev_w - width;
                        let shift_left = (d / 2)
                            .max(d - shaping.max_shift_logical)
                            .clamp(0, shaping.max_shift_left_in);
                        let left_new = prev_left + shift_left;
                        for bed in [Bed::Front, Bed::Back] {
                            map_monotonic_contraction(
                                prev_m,
                                bed,
                                prev_left,
                                prev_w,
                                left_new,
                                width,
                                &mut map,
                            );
                        }
                        left_new
                    } else {
                        // Connected widening by +1 or +2 logical wales within `[bound_lo..=bound_hi]`,
                        // respecting child-wearer left-turnaround float caps when widening outward.
                        let g = width - prev_w;
                        let left_space = prev_left - bound_lo;
                        let right_space = bound_hi - prev_right;
                        let max_left_grow = left_space.min(shaping.max_shift_left_out).min(g);
                        let left_grow = if g == 1 {
                            if max_left_grow >= 1 && left_space > right_space {
                                1
                            } else if right_space >= 1 {
                                0
                            } else {
                                max_left_grow
                            }
                        } else if max_left_grow == 0 && right_space >= g {
                            0
                        } else if max_left_grow >= 1 && right_space >= g - 1 {
                            1
                        } else if max_left_grow >= g {
                            g
                        } else {
                            (g - right_space).clamp(0, left_space)
                        };
                        let left_new = prev_left - left_grow;
                        let right_new = left_new + width - 1;
                        for bed in [Bed::Front, Bed::Back] {
                            for wale in left_new..=right_new {
                                let own = prev_m
                                    .get(&(bed, wale))
                                    .copied()
                                    .into_iter()
                                    .collect::<Vec<_>>();
                                map.insert((bed, wale), own);
                            }
                        }
                        left_new
                    };
                    branch_span.insert(bid, (new_left, width));
                    map
                };

            let next_live = builder.push(course, carrier, &parents, false, is_bind_off)?;
            let emitted = (parents.len()) as u32;
            course_stitches = course_stitches.saturating_add(emitted);
            course_girth_mm += girth_mm;
            course_t_sum += ht;
            course_t_cnt += 1;
            live_loops.insert(bid, next_live);
        }

        if builder.stitches.len() > MAX_AUTOKNIT_STITCHES {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                format!("AutoKnit merge-tree graph exceeds {MAX_AUTOKNIT_STITCHES}-stitch budget"),
            ));
        }
        courses_report.push(AutoKnitCourse {
            course,
            harmonic_time: if course_t_cnt > 0 {
                course_t_sum / course_t_cnt as f64
            } else {
                0.0
            },
            distance_from_start_mm: f64::from(course) * course_height_mm,
            shell_girth_mm: course_girth_mm,
            stitch_count: course_stitches,
            girth_residual_mm: f64::from(course_stitches) * wale_pitch_mm - course_girth_mm,
        });
    }

    enforce_girth_residual_gate(&courses_report, cfg.allow_excess_girth_residual)?;

    // Connect single-wale edge growths on leaf branches (and root_branch on carrier 0!) to their
    // established neighbor loops.
    let mut connected_splits = 0usize;
    for (idx, &lid) in leaves.iter().enumerate() {
        let s = start_course[&lid];
        let last_plain = if idx == 0 {
            final_end_course.saturating_sub(1)
        } else {
            finish_course[&lid]
        };
        if last_plain > s + 1 {
            connected_splits += connect_half_gauge_increases(
                &mut builder.stitches,
                &branch_carrier[&lid],
                s,
                s + 1,
                last_plain,
            )?;
        }
    }

    // Build YarnRun per active leaf carrier.
    let mut yarn_runs = Vec::with_capacity(leaves.len());
    for (idx, (&lid, cid)) in leaves.iter().zip(&leaf_carriers).enumerate() {
        let yarn_m = builder
            .stitches
            .iter()
            .filter(|n| n.carrier_ids.first() == Some(cid))
            .filter_map(|n| n.yarn_length_mm)
            .sum::<f64>()
            / 1000.0;
        let run_end = if idx == 0 {
            final_end_course
        } else {
            finish_course[&lid]
        };
        yarn_runs.push(YarnRun {
            run_id: idx as u32,
            carrier_id: cid.clone(),
            yarn_id: cfg.yarn_id.clone(),
            start_course: start_course[&lid],
            end_course: run_end,
            total_yarn_length_m: yarn_m,
            cut_tail_mm: Some(15.0),
        });
    }

    // Total max path height from earliest start to root terminal ring.
    fn max_path_height_m(
        bid: usize,
        tree: &geometry::ReebMergeTree,
        active_saddles: &BTreeMap<usize, Vec<usize>>,
    ) -> f64 {
        let below = active_saddles
            .get(&bid)
            .map(|ch| {
                ch.iter()
                    .map(|&c| max_path_height_m(c, tree, active_saddles))
                    .fold(0.0_f64, f64::max)
            })
            .unwrap_or(0.0);
        below + tree.branches[bid].height_m
    }
    let shell_height_mm = max_path_height_m(tree.root_branch, &tree, &active_saddles) * 1000.0;
    let height_residual_mm = f64::from(final_end_course) * course_height_mm - shell_height_mm;
    let max_abs_girth_residual_mm = courses_report
        .iter()
        .map(|c| c.girth_residual_mm.abs())
        .fold(0.0_f64, f64::max);

    let mut metadata = BTreeMap::new();
    metadata.insert(
        "pathway".to_string(),
        "autoknit_reeb_merge_tree_intrinsic_harmonic".to_string(),
    );
    metadata.insert(
        "tube_structure".to_string(),
        "interleaved_half_gauge".to_string(),
    );
    let start_names: Vec<String> = leaves
        .iter()
        .filter_map(|&lid| tree.branches[lid].start_ring.clone())
        .collect();
    let end_name = tree.branches[tree.root_branch]
        .end_ring
        .clone()
        .unwrap_or_else(|| "terminal".to_string());
    let topology_label = if tree.reversed_top_down {
        if start_names.iter().any(|n| n.contains("armhole")) && end_name.contains("waist") {
            "branched_torso_top_down_merge_tree"
        } else {
            "branched_top_down_merge_tree"
        }
    } else if start_names.iter().any(|n| n.contains("wrist"))
        && start_names.iter().any(|n| n.contains("waist"))
    {
        "branched_upper_body_merge_tree"
    } else if start_names.iter().any(|n| n.contains("ankle")) {
        "branched_lower_body_merge_tree"
    } else {
        "branched_merge_tree"
    };
    metadata.insert("surface_topology".to_string(), topology_label.to_string());
    if tree.reversed_top_down {
        metadata.insert(
            "course_growth_direction".to_string(),
            "downward".to_string(),
        );
    }
    metadata.insert("source_start_boundaries".to_string(), start_names.join(","));
    metadata.insert("source_end_boundary".to_string(), end_name);
    metadata.insert("reeb_leaf_count".to_string(), leaves.len().to_string());
    metadata.insert(
        "reeb_saddle_count".to_string(),
        saddle_courses.len().to_string(),
    );
    metadata.insert(
        "reeb_h0_filtered_saddles".to_string(),
        tree.h0_filtered_saddles.to_string(),
    );
    metadata.insert(
        "width_scheduler".to_string(),
        "viterbi_dp_rate_limited".to_string(),
    );
    metadata.insert(
        "reeb_saddle_summary".to_string(),
        saddle_courses
            .iter()
            .map(|(bid, c, t, k)| format!("branch={bid}:course={c}:t={t:.4}:in={k}"))
            .collect::<Vec<_>>()
            .join(";"),
    );
    metadata.insert(
        "connected_split_count".to_string(),
        connected_splits.to_string(),
    );
    metadata.insert(
        "source_body_sha256".to_string(),
        shell.source_body_sha256.clone(),
    );
    metadata.insert("idt_flips_applied".to_string(), tree.flips.to_string());
    metadata.insert(
        "shell_height_mm".to_string(),
        format!("{shell_height_mm:.2}"),
    );
    metadata.insert(
        "max_abs_girth_residual_mm".to_string(),
        format!("{max_abs_girth_residual_mm:.2}"),
    );
    metadata.insert(
        "source_shell_sha256".to_string(),
        source_shell_sha256.clone(),
    );
    metadata.insert(
        "geometry_method".to_string(),
        "intrinsic_metric_harmonic_reeb_merge_tree_coarea".to_string(),
    );
    metadata.insert(
        "height_residual_mm".to_string(),
        format!("{height_residual_mm:+.6}"),
    );
    metadata.insert(
        "construction_scope".to_string(),
        if tree.reversed_top_down {
            "Genus-zero 1->N split shell oriented top-down as a multi-branch Reeb merge tree on interleaved half-gauge beds; no local short-row correction, drape, or physical-fit claim."
        } else {
            "Genus-zero multi-branch Reeb merge tree on interleaved half-gauge beds; no local short-row correction, drape, or physical-fit claim."
        }
        .to_string(),
    );
    metadata.insert(
        "yarn_length_basis".to_string(),
        "Geometric estimate: 2.6 times blocked wale pitch per loop; not measured yarn consumption."
            .to_string(),
    );

    let doc = KnitDoc {
        schema: KNIT_SCHEMA.to_string(),
        name: cfg.name.clone(),
        wearer_age_class: cfg.wearer_age_class,
        gauge: gauge.clone(),
        stitches: builder.stitches,
        short_row_turns: vec![],
        passes: builder.passes,
        cable_groups: vec![],
        yarn_runs,
        has_hood_or_neck_drawstring: cfg.has_hood_or_neck_drawstring,
        metadata,
    };
    doc.validate()?;

    Ok(AutoKnitReport {
        doc,
        source_shell_sha256,
        geometry_method: "intrinsic_metric_harmonic_reeb_merge_tree_coarea".to_string(),
        idt_flips_applied: tree.flips,
        min_cotangent_weight: tree.min_weight,
        shell_height_mm,
        course_count: final_end_course,
        height_residual_mm,
        max_abs_girth_residual_mm,
        courses: courses_report,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knit::{KnitSwatchQualification, compile_knit_doc};
    use crate::materials::{Evidence, Source};
    use ftx_core::shaping::BoundaryRing;
    use ftx_core::{Vec3, det};

    fn frustum(bottom: f64, top: f64, height: f64, n_theta: usize, n_z: usize) -> EaseShellMesh {
        let mut vertices_m = Vec::new();
        for iz in 0..=n_z {
            let u = iz as f64 / n_z as f64;
            let r = bottom * (1.0 - u) + top * u;
            let z = height * u;
            for it in 0..n_theta {
                let ang = 2.0 * std::f64::consts::PI * (it as f64) / (n_theta as f64);
                vertices_m.push([r * det::cos(ang), r * det::sin(ang), z]);
            }
        }
        let mut triangles = Vec::new();
        for iz in 0..n_z {
            for it in 0..n_theta {
                let it_next = (it + 1) % n_theta;
                let a = (iz * n_theta + it) as u32;
                let b = (iz * n_theta + it_next) as u32;
                let c = ((iz + 1) * n_theta + it_next) as u32;
                let d = ((iz + 1) * n_theta + it) as u32;
                triangles.push([a, b, c]);
                triangles.push([a, c, d]);
            }
        }
        let bot_ring: Vec<u32> = (0..n_theta as u32).collect();
        let top_ring: Vec<u32> = ((n_z * n_theta) as u32..((n_z + 1) * n_theta) as u32)
            .rev()
            .collect();
        EaseShellMesh {
            vertices_m,
            triangles,
            boundary_rings: vec![
                BoundaryRing {
                    name: "hem".to_string(),
                    is_start: true,
                    vertices: bot_ring,
                    perimeter_m: 2.0
                        * n_theta as f64
                        * bottom
                        * det::sin(std::f64::consts::PI / n_theta as f64),
                },
                BoundaryRing {
                    name: "neck".to_string(),
                    is_start: false,
                    vertices: top_ring,
                    perimeter_m: 2.0
                        * n_theta as f64
                        * top
                        * det::sin(std::f64::consts::PI / n_theta as f64),
                },
            ],
            source_body_sha256: "synthetic-frustum".to_string(),
        }
    }

    fn settings(prof: &MachineProfile) -> (GaugeSpec, AutoKnitConfig) {
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: prof.needle_pitch_mm,
            yarn_tex: Some(100.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let cfg = AutoKnitConfig {
            name: "tapered_tube".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            yarn_id: "synthetic-yarn-100tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
            cam_setting: 8.0,
            max_idt_flips: 200,
            has_hood_or_neck_drawstring: false,
            allow_excess_girth_residual: false,
        };
        (gauge, cfg)
    }

    fn qualification(profile: &MachineProfile, gauge: &GaugeSpec) -> KnitSwatchQualification {
        KnitSwatchQualification {
            id: "synthetic-autoknit-qualification".to_string(),
            material_sha256: "synthetic-autoknit-material".to_string(),
            machine_sha256: profile.canonical_sha256().unwrap(),
            yarn_lot_id: "synthetic-test-lot".to_string(),
            was_washed_and_blocked: true,
            wales_per_100mm: gauge.wales_per_100mm,
            courses_per_100mm: gauge.courses_per_100mm,
            thickness_mm: gauge.thickness_mm.unwrap(),
            cam_stitch_setting: 8.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: None,
            yarn_intake_drift_eps: Some(0.0),
            yarn_intake_drift_sigma_eta: Some(0.01),
            evidence: Evidence::Measured,
            source: Source {
                reference: "test:synthetic-annular-autoknit".to_string(),
                accessed_on: "2026-11-28".to_string(),
                note: "Synthetic software-admission fixture, not a physical machine experiment."
                    .to_string(),
            },
            method: "synthetic test values".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: false,
        }
    }

    #[test]
    fn autoknit_solves_harmonic_field_and_recovers_tapered_cylinder_girth() {
        let shell = frustum(0.10, 0.07, 0.25, 24, 8);
        let prof = MachineProfile::kniterate_7e();
        let (gauge, cfg) = settings(&prof);
        let rep = draft_autoknit_from_shell(&shell, &gauge, &prof, &cfg).unwrap();
        assert!(rep.min_cotangent_weight >= -1e-6);
        assert!(rep.course_count >= 60);
        assert!(rep.max_abs_girth_residual_mm < 10.0);
        assert!(rep.doc.stitches.len() > 2000);
        let expected_span =
            det::sqrt(0.25_f64.powi(2) + (0.03 * det::cos(std::f64::consts::PI / 24.0)).powi(2))
                * 1000.0;
        assert!(
            (rep.shell_height_mm - expected_span).abs() < 1e-6,
            "{} != {expected_span}",
            rep.shell_height_mm
        );
        for course in &rep.courses {
            let expected = shell.boundary_rings[0].perimeter_m * 1000.0
                + (shell.boundary_rings[1].perimeter_m - shell.boundary_rings[0].perimeter_m)
                    * 1000.0
                    * f64::from(course.course)
                    / f64::from(rep.course_count);
            assert!((course.shell_girth_mm - expected).abs() < 1e-6);
            assert_eq!(
                rep.doc
                    .stitches
                    .iter()
                    .filter(|node| node.course == course.course)
                    .count(),
                course.stitch_count as usize
            );
            assert!(
                (f64::from(course.stitch_count) * gauge.blocked_wale_pitch_mm()
                    - course.shell_girth_mm
                    - course.girth_residual_mm)
                    .abs()
                    < 1e-10
            );
        }
        let qualified = qualification(&prof, &gauge);
        let compiled = compile_knit_doc(
            &rep.doc,
            &prof,
            Some(&qualified),
            Some(&qualified.material_sha256),
            None,
        )
        .unwrap();
        assert!(compiled.vm_report.total_transfers > 0);
        compiled.cert.verify_integrity().unwrap();
        assert!(!compiled.cert.physical_knitting_validated);
        assert!(!compiled.cert.hardware_execution_authorized);
        assert_eq!(
            rep.source_shell_sha256,
            canonical_json_sha256(&shell).unwrap()
        );
        let json = serde_json::to_value(&rep).unwrap();
        assert!(json.get("doc").is_none());
        assert_eq!(json["courses"].as_array().unwrap().len(), rep.courses.len());
    }

    #[test]
    fn autoknit_refuses_oob_boundary_ring_invalid_cfg_and_oversized_shell() {
        let prof = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: prof.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let base_cfg = AutoKnitConfig {
            name: "tube".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            yarn_id: "merino-180tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
            cam_setting: 8.0,
            max_idt_flips: 20,
            has_hood_or_neck_drawstring: false,
            allow_excess_girth_residual: false,
        };
        let mut shell = EaseShellMesh {
            vertices_m: vec![
                [0.1, 0.0, 0.0],
                [-0.05, 0.086, 0.0],
                [-0.05, -0.086, 0.0],
                [0.1, 0.0, 0.2],
                [-0.05, 0.086, 0.2],
                [-0.05, -0.086, 0.2],
            ],
            triangles: vec![
                [0, 1, 4],
                [0, 4, 3],
                [1, 2, 5],
                [1, 5, 4],
                [2, 0, 3],
                [2, 3, 5],
            ],
            boundary_rings: vec![
                BoundaryRing {
                    name: "hem".to_string(),
                    is_start: true,
                    vertices: vec![0, 1, 2],
                    perimeter_m: 0.6,
                },
                BoundaryRing {
                    name: "neck".to_string(),
                    is_start: false,
                    vertices: vec![3, 4, 999], // out-of-bounds vertex index
                    perimeter_m: 0.6,
                },
            ],
            source_body_sha256: "synthetic".to_string(),
        };
        assert_eq!(
            draft_autoknit_from_shell(&shell, &gauge, &prof, &base_cfg)
                .unwrap_err()
                .code,
            RefusalCode::DegenerateGeometry
        );

        // Fix boundary ring and test invalid cam_setting & unknown carrier
        shell.boundary_rings[1].vertices = vec![5, 4, 3];
        for ring in &mut shell.boundary_rings {
            ring.perimeter_m = (0..ring.vertices.len())
                .map(|i| {
                    let a = shell.vertices_m[ring.vertices[i] as usize];
                    let b = shell.vertices_m[ring.vertices[(i + 1) % ring.vertices.len()] as usize];
                    (Vec3::new(a[0], a[1], a[2]) - Vec3::new(b[0], b[1], b[2])).norm()
                })
                .sum();
        }
        let mut bad_cam = base_cfg.clone();
        bad_cam.cam_setting = f64::NAN;
        assert_eq!(
            draft_autoknit_from_shell(&shell, &gauge, &prof, &bad_cam)
                .unwrap_err()
                .code,
            RefusalCode::NonFinite
        );
        let mut bad_carrier = base_cfg.clone();
        bad_carrier.carrier_id = CarrierId("99".to_string());
        assert_eq!(
            draft_autoknit_from_shell(&shell, &gauge, &prof, &bad_carrier)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );

        // Unreasonably tall shell (100 meters) refuses with BudgetExceeded instead of OOM
        for v in &mut shell.vertices_m[3..6] {
            v[2] = 100.0;
        }
        assert_eq!(
            draft_autoknit_from_shell(&shell, &gauge, &prof, &base_cfg)
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );
    }

    #[test]
    fn cylinder_height_is_independent_of_rotation_and_axial_tessellation() {
        let profile = MachineProfile::kniterate_7e();
        let (gauge, cfg) = settings(&profile);
        for axial_divisions in [1, 6] {
            let shell = frustum(0.03, 0.03, 0.12, 12, axial_divisions);
            let first = draft_autoknit_from_shell(&shell, &gauge, &profile, &cfg).unwrap();
            let mut rotated = shell.clone();
            for position in &mut rotated.vertices_m {
                let [x, y, z] = *position;
                *position = [z + 0.4, y - 0.7, -x + 0.2];
            }
            let second = draft_autoknit_from_shell(&rotated, &gauge, &profile, &cfg).unwrap();
            assert_eq!(first.doc.metadata["surface_topology"], "torso_tube");
            assert_eq!(first.doc.metadata["course_growth_direction"], "upward");
            assert_eq!(second.doc.metadata["course_growth_direction"], "unplaced");
            let mut reversed = shell.clone();
            for ring in &mut reversed.boundary_rings {
                ring.is_start = !ring.is_start;
            }
            let backwards = draft_autoknit_from_shell(&reversed, &gauge, &profile, &cfg).unwrap();
            assert_eq!(
                backwards.doc.metadata["course_growth_direction"],
                "downward"
            );
            let mut sleeve = shell.clone();
            sleeve.boundary_rings[0].name = "left_wrist".to_string();
            sleeve.boundary_rings[1].name = "left_armhole".to_string();
            let sleeve_report = draft_autoknit_from_shell(&sleeve, &gauge, &profile, &cfg).unwrap();
            assert_eq!(
                sleeve_report.doc.metadata["surface_topology"],
                "annular_unplaced"
            );
            assert_eq!(
                sleeve_report.doc.metadata["source_start_boundary"],
                "left_wrist"
            );
            for report in [&first, &second] {
                assert!((report.shell_height_mm - 120.0).abs() < 1e-8);
                assert_eq!(report.course_count, 38);
                assert!((report.height_residual_mm + 1.25).abs() < 1e-8);
                assert_eq!(report.courses[0].harmonic_time, 0.0);
                assert_eq!(report.courses.last().unwrap().harmonic_time, 1.0);
                for course in &report.courses {
                    assert!(
                        (course.shell_girth_mm - shell.boundary_rings[0].perimeter_m * 1000.0)
                            .abs()
                            < 1e-8
                    );
                }
            }
            assert_eq!(first.doc.passes, second.doc.passes);
        }
    }

    #[test]
    fn anatomical_sleeve_identity_follows_source_openings_in_every_axis_and_direction() {
        let profile = MachineProfile::kniterate_7e();
        let (gauge, cfg) = settings(&profile);
        for side in ["left", "right"] {
            for proximal in [true, false] {
                let mut shell = frustum(0.03, 0.03, 0.12, 12, 4);
                shell.boundary_rings[0].name = format!("{side}_wrist_cuff");
                shell.boundary_rings[0].is_start = proximal;
                shell.boundary_rings[1].name = format!("{side}_armhole");
                shell.boundary_rings[1].is_start = !proximal;
                let vertical = draft_autoknit_from_shell(&shell, &gauge, &profile, &cfg).unwrap();
                // A rigid 90-degree rotation makes both ring height ranges overlap.
                // The same anatomical sleeve must remain placeable on its own arm.
                for vertex in &mut shell.vertices_m {
                    let [x, y, z] = *vertex;
                    *vertex = [z, y, -x];
                }
                shell.boundary_rings.reverse();
                let horizontal = draft_autoknit_from_shell(&shell, &gauge, &profile, &cfg).unwrap();
                for report in [&vertical, &horizontal] {
                    assert_eq!(
                        report.doc.metadata["surface_topology"],
                        format!("{side}_sleeve_tube")
                    );
                    assert_eq!(
                        report.doc.metadata["course_growth_direction"],
                        if proximal { "proximal" } else { "distal" }
                    );
                    assert_eq!(
                        report.doc.metadata["source_start_boundary"],
                        format!("{side}_{}", if proximal { "wrist_cuff" } else { "armhole" })
                    );
                    assert_eq!(
                        report.doc.metadata["source_end_boundary"],
                        format!("{side}_{}", if proximal { "armhole" } else { "wrist_cuff" })
                    );
                    assert!((report.shell_height_mm - 120.0).abs() < 1e-8);
                }
                assert_eq!(vertical.doc.stitches, horizontal.doc.stitches);
                assert_eq!(vertical.doc.passes, horizontal.doc.passes);
                assert_ne!(vertical.source_shell_sha256, horizontal.source_shell_sha256);
                assert_eq!(
                    horizontal.source_shell_sha256,
                    canonical_json_sha256(&shell).unwrap()
                );
            }
        }
    }

    #[test]
    fn ambiguous_or_mixed_anatomical_openings_do_not_acquire_sleeve_placement() {
        let profile = MachineProfile::kniterate_7e();
        let (gauge, cfg) = settings(&profile);
        for (start, end) in [
            ("left_wrist_cuff", "right_armhole"),
            ("right_wrist_cuff", "left_armhole"),
            ("left_wrist_cuff", "right_wrist_cuff"),
            ("left_armhole", "right_armhole"),
            ("wrist_cuff", "armhole"),
            ("left_wrist", "left_armhole"),
        ] {
            let mut shell = frustum(0.03, 0.03, 0.12, 12, 4);
            shell.boundary_rings[0].name = start.to_string();
            shell.boundary_rings[1].name = end.to_string();
            let report = draft_autoknit_from_shell(&shell, &gauge, &profile, &cfg).unwrap();
            assert_eq!(report.doc.metadata["surface_topology"], "annular_unplaced");
            assert_eq!(report.doc.metadata["source_start_boundary"], start);
            assert_eq!(report.doc.metadata["source_end_boundary"], end);
        }
    }

    #[test]
    fn tapered_and_widening_shells_compile_with_exact_live_parent_conservation() {
        for profile in [
            MachineProfile::kniterate_7e(),
            MachineProfile::shima_seiki_12e_handoff(),
        ] {
            let (gauge, cfg) = settings(&profile);
            let qualified = qualification(&profile, &gauge);
            for (bottom, top) in [(0.04, 0.025), (0.025, 0.04)] {
                let shell = frustum(bottom, top, 0.12, 12, 4);
                let report = draft_autoknit_from_shell(&shell, &gauge, &profile, &cfg).unwrap();
                let mut live = std::collections::BTreeSet::new();
                for node in &report.doc.stitches {
                    for parent in &node.parents {
                        assert!(
                            live.remove(&parent.stitch_id),
                            "parent {} was lost or reused",
                            parent.stitch_id
                        );
                    }
                    assert!(live.insert(node.id));
                }
                assert_eq!(
                    live.len(),
                    1,
                    "only the final tail-securing loop may remain"
                );
                assert!(
                    report
                        .doc
                        .stitches
                        .iter()
                        .filter(|node| node.course == 0)
                        .all(|node| node.kind == LoopKind::CastOn)
                );
                assert!(
                    report
                        .doc
                        .stitches
                        .iter()
                        .filter(|node| node.course == report.course_count)
                        .all(|node| node.kind == LoopKind::BindOff)
                );
                if top > bottom {
                    assert!(
                        report
                            .doc
                            .stitches
                            .iter()
                            .any(|node| node.course > 0 && node.kind == LoopKind::CastOn)
                    );
                } else {
                    assert!(
                        report
                            .doc
                            .stitches
                            .iter()
                            .any(|node| node.kind == LoopKind::Decrease)
                    );
                }
                for pair in report.doc.passes.as_chunks::<2>().0 {
                    assert_eq!(pair[0].direction, CourseDir::Plus);
                    assert_eq!(pair[1].direction, CourseDir::Minus);
                }
                assert_eq!(
                    compile_knit_doc(&report.doc, &profile, None, None, None)
                        .unwrap_err()
                        .code,
                    RefusalCode::UnqualifiedProcess
                );
                let compiled = compile_knit_doc(
                    &report.doc,
                    &profile,
                    Some(&qualified),
                    Some(&qualified.material_sha256),
                    None,
                )
                .unwrap();
                assert!(compiled.vm_report.total_transfers > 0);
                compiled.cert.verify_integrity().unwrap();
                assert!(!compiled.cert.hardware_execution_authorized);
            }
        }
    }

    #[test]
    fn malformed_branched_and_unrepresentable_shells_refuse_without_substitution() {
        let profile = MachineProfile::kniterate_7e();
        let (gauge, cfg) = settings(&profile);
        let source = frustum(0.03, 0.03, 0.12, 12, 4);
        for mutation in 0..5 {
            let mut shell = source.clone();
            match mutation {
                0 => shell.boundary_rings.push(shell.boundary_rings[1].clone()),
                1 => shell.boundary_rings[1].vertices.reverse(),
                2 => shell.boundary_rings[0].perimeter_m += 0.001,
                3 => {
                    shell.vertices_m.push([0.0, 0.0, 0.06]);
                }
                4 => {
                    shell.triangles.pop();
                }
                _ => unreachable!(),
            }
            let refusal = draft_autoknit_from_shell(&shell, &gauge, &profile, &cfg).unwrap_err();
            assert_eq!(refusal.code, RefusalCode::DegenerateGeometry);
        }
        let mut one_bed = profile.clone();
        one_bed.has_back_bed = false;
        assert_eq!(
            draft_autoknit_from_shell(&source, &gauge, &one_bed, &cfg)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        let kh930 = MachineProfile::brother_kh930_ayab();
        let mut ayab_gauge = gauge.clone();
        ayab_gauge.needle_pitch_mm = kh930.needle_pitch_mm;
        let mut ayab_cfg = cfg.clone();
        ayab_cfg.carrier_id = CarrierId("A".into());
        ayab_cfg.cam_setting = 6.0;
        assert_eq!(
            draft_autoknit_from_shell(&source, &ayab_gauge, &kh930, &ayab_cfg)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        let too_short = frustum(0.03, 0.03, 0.002, 12, 1);
        assert_eq!(
            draft_autoknit_from_shell(&too_short, &gauge, &profile, &cfg)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
        let mut too_large = source.clone();
        too_large.vertices_m.resize(20_001, [0.0, 0.0, 0.0]);
        assert_eq!(
            draft_autoknit_from_shell(&too_large, &gauge, &profile, &cfg)
                .unwrap_err()
                .code,
            RefusalCode::BudgetExceeded
        );
        let mut invalid_config = serde_json::to_value(&cfg).unwrap();
        invalid_config["silently_enable_branches"] = serde_json::json!(true);
        assert!(serde_json::from_value::<AutoKnitConfig>(invalid_config).is_err());
    }

    #[test]
    fn autoknit_refuses_abrupt_over_three_to_one_single_course_expansion() {
        let prof = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 4.0,
            needle_pitch_mm: prof.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let cfg = AutoKnitConfig {
            name: "extreme_flare".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            yarn_id: "merino-180tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
            cam_setting: 8.0,
            max_idt_flips: 100,
            has_hood_or_neck_drawstring: false,
            allow_excess_girth_residual: false,
        };
        // Bottom girth is about 63 mm and the mid-height girth is about 330 mm.
        // Height 0.050 m at 4 courses/100 mm yields two formed courses, so the
        // short-shell refusal does not fire before the 3:1 shaping check.
        let shell = frustum(0.010, 0.095, 0.050, 16, 2);
        let err = draft_autoknit_from_shell(&shell, &gauge, &prof, &cfg).unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
        assert!(err.message.contains("3:1"));
        assert!(!err.repairs.is_empty());
    }

    /// Builds a watertight, manifold, outward-oriented shell from a 2D cell grid `(ix, iz)`
    /// extruded over `y in [-half_y, +half_y]`, leaving `open_caps` unsealed as exact named
    /// `BoundaryRing` openings (`(side, ix, iz, name, is_start)` where side is 0=-x, 1=+x,
    /// 2=-z, 3=+z).
    fn voxel_shell(
        xs: &[f64],
        zs: &[f64],
        half_y: f64,
        cells: &std::collections::BTreeSet<(usize, usize)>,
        open_caps: &[(u8, usize, usize, &str, bool)],
        source_id: &str,
    ) -> EaseShellMesh {
        use std::collections::{BTreeMap, BTreeSet};

        let mut vertices_m: Vec<[f64; 3]> = Vec::new();
        let mut triangles: Vec<[u32; 3]> = Vec::new();
        let mut vmap: BTreeMap<(usize, usize, usize), u32> = BTreeMap::new();
        let mut get_v = |ix: usize, iy: usize, iz: usize| -> u32 {
            *vmap.entry((ix, iy, iz)).or_insert_with(|| {
                let id = vertices_m.len() as u32;
                let y = if iy == 0 { -half_y } else { half_y };
                vertices_m.push([xs[ix], y, zs[iz]]);
                id
            })
        };
        let mut push_quad = |c: [(usize, usize, usize); 4]| {
            let ids = [
                get_v(c[0].0, c[0].1, c[0].2),
                get_v(c[1].0, c[1].1, c[1].2),
                get_v(c[2].0, c[2].1, c[2].2),
                get_v(c[3].0, c[3].1, c[3].2),
            ];
            triangles.push([ids[0], ids[1], ids[2]]);
            triangles.push([ids[0], ids[2], ids[3]]);
        };

        let is_open = |side: u8, x: usize, z: usize| -> bool {
            open_caps
                .iter()
                .any(|&(s, cx, cz, _, _)| s == side && cx == x && cz == z)
        };

        for &(x, z) in cells {
            // -x face (normal -x)
            if (x == 0 || !cells.contains(&(x - 1, z))) && !is_open(0, x, z) {
                push_quad([(x, 0, z), (x, 0, z + 1), (x, 1, z + 1), (x, 1, z)]);
            }
            // +x face (normal +x)
            if !cells.contains(&(x + 1, z)) && !is_open(1, x, z) {
                push_quad([
                    (x + 1, 0, z),
                    (x + 1, 1, z),
                    (x + 1, 1, z + 1),
                    (x + 1, 0, z + 1),
                ]);
            }
            // -y face (normal -y)
            push_quad([(x, 0, z), (x + 1, 0, z), (x + 1, 0, z + 1), (x, 0, z + 1)]);
            // +y face (normal +y)
            push_quad([(x, 1, z), (x, 1, z + 1), (x + 1, 1, z + 1), (x + 1, 1, z)]);
            // -z face (normal -z)
            if (z == 0 || !cells.contains(&(x, z - 1))) && !is_open(2, x, z) {
                push_quad([(x, 0, z), (x, 1, z), (x + 1, 1, z), (x + 1, 0, z)]);
            }
            // +z face (normal +z)
            if !cells.contains(&(x, z + 1)) && !is_open(3, x, z) {
                push_quad([
                    (x, 0, z + 1),
                    (x + 1, 0, z + 1),
                    (x + 1, 1, z + 1),
                    (x, 1, z + 1),
                ]);
            }
        }

        // Extract exact oriented boundary cycles from directed half-edges with no twin.
        let mut directed: BTreeSet<(u32, u32)> = BTreeSet::new();
        for &[a, b, c] in &triangles {
            directed.insert((a, b));
            directed.insert((b, c));
            directed.insert((c, a));
        }
        let mut next_map: BTreeMap<u32, u32> = BTreeMap::new();
        for &(u, v) in &directed {
            if !directed.contains(&(v, u)) {
                next_map.insert(u, v);
            }
        }
        let mut visited: BTreeSet<u32> = BTreeSet::new();
        let mut raw_cycles: Vec<Vec<u32>> = Vec::new();
        for &start in next_map.keys() {
            if !visited.insert(start) {
                continue;
            }
            let mut cyc = vec![start];
            let mut cur = next_map[&start];
            while cur != start {
                visited.insert(cur);
                cyc.push(cur);
                cur = next_map[&cur];
            }
            raw_cycles.push(cyc);
        }

        // Group open_caps by ring name and match each extracted cycle by centroid proximity.
        let mut ring_specs: BTreeMap<String, (bool, Vec<[f64; 3]>)> = BTreeMap::new();
        for &(side, cx, cz, name, is_start) in open_caps {
            let center = match side {
                0 => [xs[cx], 0.0, 0.5 * (zs[cz] + zs[cz + 1])],
                1 => [xs[cx + 1], 0.0, 0.5 * (zs[cz] + zs[cz + 1])],
                2 => [0.5 * (xs[cx] + xs[cx + 1]), 0.0, zs[cz]],
                _ => [0.5 * (xs[cx] + xs[cx + 1]), 0.0, zs[cz + 1]],
            };
            ring_specs
                .entry(name.to_string())
                .or_insert_with(|| (is_start, Vec::new()))
                .1
                .push(center);
        }
        let mut boundary_rings = Vec::new();
        for cyc in raw_cycles {
            let mut c_sum = [0.0; 3];
            for &v in &cyc {
                for a in 0..3 {
                    c_sum[a] += vertices_m[v as usize][a];
                }
            }
            let c_mid = [
                c_sum[0] / cyc.len() as f64,
                c_sum[1] / cyc.len() as f64,
                c_sum[2] / cyc.len() as f64,
            ];
            let (best_name, best_start) = ring_specs
                .iter()
                .min_by(|(_, (_, pts_a)), (_, (_, pts_b))| {
                    let avg = |pts: &[[f64; 3]]| {
                        let mut s = [0.0; 3];
                        for p in pts {
                            for a in 0..3 {
                                s[a] += p[a] / pts.len() as f64;
                            }
                        }
                        s
                    };
                    let da = (Vec3::from(avg(pts_a)) - Vec3::from(c_mid)).norm();
                    let db = (Vec3::from(avg(pts_b)) - Vec3::from(c_mid)).norm();
                    da.total_cmp(&db)
                })
                .map(|(n, (st, _))| (n.clone(), *st))
                .expect("matching ring spec");
            let mut perimeter_m = 0.0;
            for i in 0..cyc.len() {
                let u = Vec3::from(vertices_m[cyc[i] as usize]);
                let v = Vec3::from(vertices_m[cyc[(i + 1) % cyc.len()] as usize]);
                perimeter_m += (v - u).norm();
            }
            boundary_rings.push(BoundaryRing {
                name: best_name,
                is_start: best_start,
                vertices: cyc,
                perimeter_m,
            });
        }

        EaseShellMesh {
            vertices_m,
            triangles,
            boundary_rings,
            source_body_sha256: source_id.to_string(),
        }
    }

    fn three_branch_pullover_shell(invert_direction: bool) -> EaseShellMesh {
        // Toddler-scale genus-0 3-branch shell: torso (columns 2..=4), right sleeve (0..=1 at z=3),
        // left sleeve (5..=6 at z=3), neck (column 3 at z=4).
        let xs = [-0.24, -0.16, -0.08, -0.035, 0.035, 0.08, 0.16, 0.24];
        let zs = [0.00, 0.06, 0.12, 0.175, 0.225, 0.28];
        let mut cells = std::collections::BTreeSet::new();
        for z in 0..=3 {
            for x in 2..=4 {
                cells.insert((x, z));
            }
        }
        cells.insert((0, 3));
        cells.insert((1, 3));
        cells.insert((5, 3));
        cells.insert((6, 3));
        cells.insert((3, 4));
        let start_bottom = !invert_direction;
        let open_caps = vec![
            (2, 2, 0, "waist_hem", start_bottom),
            (2, 3, 0, "waist_hem", start_bottom),
            (2, 4, 0, "waist_hem", start_bottom),
            (0, 0, 3, "right_wrist_cuff", start_bottom),
            (1, 6, 3, "left_wrist_cuff", start_bottom),
            (3, 3, 4, "neck", !start_bottom),
        ];
        voxel_shell(
            &xs,
            &zs,
            0.035,
            &cells,
            &open_caps,
            "synthetic-three-branch-pullover",
        )
    }

    #[test]
    fn autoknit_reeb_merge_tree_compiles_three_branch_pullover_and_enforces_child_safety() {
        let shell = three_branch_pullover_shell(false);
        let prof = MachineProfile::kniterate_7e();
        let (gauge, mut cfg) = settings(&prof);
        cfg.name = "toddler_reeb_pullover".to_string();
        cfg.wearer_age_class = WearerAgeClass::InfantUnder3;

        // Blocky 90-degree voxel roof drops ~280 mm across one course step: fail-closed sanity
        // gate must refuse this extreme synthetic cliff when `allow_excess_girth_residual` is false.
        let gate_err = draft_autoknit_from_shell(&shell, &gauge, &prof, &cfg).unwrap_err();
        assert_eq!(gate_err.code, RefusalCode::MachineStateInfeasible);
        assert!(gate_err.message.contains("sanity gate"));

        // With explicit diagnostic override, verify full Reeb merge-tree topology, V-bed VM,
        // underarm decreases, EN 14682 drawstring refusal, and carrier-count refusal.
        cfg.allow_excess_girth_residual = true;
        let rep = draft_autoknit_from_shell(&shell, &gauge, &prof, &cfg).unwrap();
        assert_eq!(
            rep.doc.metadata.get("pathway").map(String::as_str),
            Some("autoknit_reeb_merge_tree_intrinsic_harmonic")
        );
        assert_eq!(
            rep.doc.metadata.get("reeb_leaf_count").map(String::as_str),
            Some("3")
        );
        let saddle_count: usize = rep
            .doc
            .metadata
            .get("reeb_saddle_count")
            .unwrap()
            .parse()
            .unwrap();
        assert!(saddle_count >= 1);
        assert_eq!(rep.doc.yarn_runs.len(), 3);
        assert!(
            rep.doc
                .stitches
                .iter()
                .any(|s| s.kind == LoopKind::Decrease && s.parents.len() == 2),
            "merge saddle must emit real two-parent underarm decreases"
        );
        assert!(rep.doc.stitches.iter().any(|s| s.kind == LoopKind::BindOff));

        // Compile through full V-bed VM & Knitout v2 pipeline with swatch qualification.
        let qualified = qualification(&prof, &gauge);
        let compiled = compile_knit_doc(
            &rep.doc,
            &prof,
            Some(&qualified),
            Some(&qualified.material_sha256),
            None,
        )
        .unwrap();
        assert!(compiled.vm_report.total_transfers > 0);
        compiled.cert.verify_integrity().unwrap();
        assert!(!compiled.cert.physical_knitting_validated);
        assert!(!compiled.cert.hardware_execution_authorized);

        // Child safety guard: EN 14682 refuses hood/neck drawstrings on child wearers in the V-bed VM.
        let mut unsafe_cfg = cfg.clone();
        unsafe_cfg.has_hood_or_neck_drawstring = true;
        let unsafe_rep = draft_autoknit_from_shell(&shell, &gauge, &prof, &unsafe_cfg).unwrap();
        let err = compile_knit_doc(
            &unsafe_rep.doc,
            &prof,
            Some(&qualified),
            Some(&qualified.material_sha256),
            None,
        )
        .unwrap_err();
        assert_eq!(err.code, RefusalCode::MaterialProcessHazard);

        // Insufficient distinct yarn carriers must refuse fail-closed without silent reuse.
        let mut two_carrier_prof = prof.clone();
        two_carrier_prof.carrier_ids.truncate(2);
        let err = draft_autoknit_from_shell(&shell, &gauge, &two_carrier_prof, &cfg).unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
    }

    #[test]
    fn autoknit_orients_one_to_n_split_shell_top_down_and_refuses_mixed_or_high_genus() {
        let prof = MachineProfile::kniterate_7e();
        let (gauge, mut cfg) = settings(&prof);

        // 1. 1-start -> 3-end split shell (e.g. sleeveless torso): blocky 90-deg voxel roof trips
        //    the fail-closed sanity gate without override, and compiles cleanly top-down under
        //    harmonic duality (1 - t) when explicitly overridden for synthetic topology testing.
        let split_shell = three_branch_pullover_shell(true);
        assert_eq!(
            draft_autoknit_from_shell(&split_shell, &gauge, &prof, &cfg)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        cfg.allow_excess_girth_residual = true;
        let split_rep = draft_autoknit_from_shell(&split_shell, &gauge, &prof, &cfg).unwrap();
        assert_eq!(
            split_rep
                .doc
                .metadata
                .get("course_growth_direction")
                .map(String::as_str),
            Some("downward")
        );
        assert_eq!(
            split_rep
                .doc
                .metadata
                .get("reeb_leaf_count")
                .map(String::as_str),
            Some("3")
        );
        let qualified = KnitSwatchQualification {
            id: "synthetic-top-down-swatch".to_string(),
            material_sha256: "b".repeat(64),
            machine_sha256: prof.canonical_sha256().unwrap(),
            yarn_lot_id: cfg.yarn_id.clone(),
            was_washed_and_blocked: true,
            wales_per_100mm: gauge.wales_per_100mm,
            courses_per_100mm: gauge.courses_per_100mm,
            thickness_mm: gauge.thickness_mm.unwrap_or(2.0),
            cam_stitch_setting: cfg.cam_setting,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: None,
            yarn_intake_drift_eps: Some(0.001),
            yarn_intake_drift_sigma_eta: Some(0.005),
            evidence: Evidence::Estimate,
            source: Source {
                reference: "synthetic:top_down_split_test".to_string(),
                accessed_on: "2026-12-09".to_string(),
                note: "synthetic software test".to_string(),
            },
            method: "synthetic".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: true,
        };
        compile_knit_doc(
            &split_rep.doc,
            &prof,
            Some(&qualified),
            Some(&qualified.material_sha256),
            None,
        )
        .expect("top-down split shell must compile and pass V-bed VM");

        // 2. Torso-named 1-start -> 3-end shell (waist_hem -> left_armhole, neck, right_armhole)
        //    with a short (~15 mm) shoulder/collar branch at coarse hand-knit gauge.
        let mut torso_shell = three_branch_pullover_shell(true);
        for ring in &mut torso_shell.boundary_rings {
            match ring.name.as_str() {
                "neck" => {
                    ring.name = "waist_hem".to_string();
                    ring.is_start = true;
                }
                "left_wrist_cuff" => {
                    ring.name = "left_armhole".to_string();
                    ring.is_start = false;
                }
                "right_wrist_cuff" => {
                    ring.name = "right_armhole".to_string();
                    ring.is_start = false;
                }
                "waist_hem" => {
                    ring.name = "neck".to_string();
                    ring.is_start = false;
                }
                _ => {}
            }
        }
        let hand = MachineProfile::hand_knit(4.0);
        let (hand_gauge, mut hand_cfg) = settings(&hand);
        hand_cfg.allow_excess_girth_residual = true;
        let torso_rep =
            draft_autoknit_from_shell(&torso_shell, &hand_gauge, &hand, &hand_cfg).unwrap();
        assert_eq!(
            torso_rep
                .doc
                .metadata
                .get("surface_topology")
                .map(String::as_str),
            Some("branched_torso_top_down_merge_tree")
        );
        assert_eq!(
            torso_rep
                .doc
                .metadata
                .get("course_growth_direction")
                .map(String::as_str),
            Some("downward")
        );
        assert_eq!(
            torso_rep
                .doc
                .metadata
                .get("source_start_boundaries")
                .map(String::as_str),
            Some("left_armhole,neck,right_armhole")
        );
        assert_eq!(
            torso_rep
                .doc
                .metadata
                .get("source_end_boundary")
                .map(String::as_str),
            Some("waist_hem")
        );
        compile_knit_doc(&torso_rep.doc, &hand, None, None, None)
            .expect("top-down torso shell must compile and pass hand-knit VM");

        // 3. Mixed 2-start -> 2-end shell (requires both merge and split saddles): refused fail-closed.
        let mut mixed_shell = three_branch_pullover_shell(false);
        mixed_shell.boundary_rings[0].is_start = false;
        let err = draft_autoknit_from_shell(&mixed_shell, &gauge, &prof, &cfg).unwrap_err();
        assert_eq!(err.code, RefusalCode::DegenerateGeometry);

        // 4. High-genus handle (3x3 ring missing center cell -> genus 1, 2 openings -> chi = -2 != 0).
        let xs = [-0.09, -0.03, 0.03, 0.09];
        let zs = [0.00, 0.06, 0.12, 0.18];
        let mut ring_cells = std::collections::BTreeSet::new();
        for x in 0..3 {
            for z in 0..3 {
                if (x, z) != (1, 1) {
                    ring_cells.insert((x, z));
                }
            }
        }
        let open_caps = vec![(2, 1, 0, "hem", true), (3, 1, 2, "neck", false)];
        let torus_shell = voxel_shell(
            &xs,
            &zs,
            0.03,
            &ring_cells,
            &open_caps,
            "synthetic-genus1-handle",
        );
        let err = draft_autoknit_from_shell(&torus_shell, &gauge, &prof, &cfg).unwrap_err();
        assert_eq!(err.code, RefusalCode::DegenerateGeometry);
        assert!(
            err.message.contains("genus-zero"),
            "unexpected error: {}",
            err.message
        );
    }

    #[test]
    fn viterbi_dp_scheduler_matches_exact_brute_force_optimum_and_beats_greedy() {
        // Steep step drop + bind-off coupling where greedy rounding produces a large peak residual
        // while exact rate-limited Viterbi DP anticipates the drop and matches brute-force search.
        let targets = [240.0, 240.0, 140.0, 140.0, 160.0];
        let wale_pitch = 5.0; // 1 logical wale = 10 mm
        let max_dec = 4;
        let dp_w = solve_annular_viterbi_widths(&targets, wale_pitch, 40, max_dec).unwrap();
        assert_eq!(dp_w[3], dp_w[4], "bind-off must match penultimate course");
        for pair in dp_w.windows(2) {
            assert!(pair[0] - pair[1] <= max_dec);
            assert!(pair[1] <= 3 * pair[0] && pair[0] <= 3 * pair[1]);
        }
        let eval_cost = |w: &[i32]| -> f64 {
            let mut cost = 0.0;
            for (k, &wk) in w.iter().enumerate() {
                cost += viterbi_girth_cost(wk, targets[k], wale_pitch);
                if k > 0 && k < w.len() - 1 {
                    cost += VITERBI_TV_WEIGHT * f64::from((wk - w[k - 1]).abs());
                }
            }
            cost
        };
        let dp_cost = eval_cost(&dp_w);

        // Exhaustive brute-force search over w_k in 10..=26 with exact transition rules.
        let mut best_bf = f64::INFINITY;
        let mut best_bf_w = vec![0; 5];
        for w0 in 10..=26 {
            for w1 in (w0 - max_dec).max(10)..=(w0 * 3).min(26) {
                for w2 in (w1 - max_dec).max(10)..=(w1 * 3).min(26) {
                    for w3 in (w2 - max_dec).max(10)..=(w2 * 3).min(26) {
                        let cand = [w0, w1, w2, w3, w3];
                        let c = eval_cost(&cand);
                        if c < best_bf {
                            best_bf = c;
                            best_bf_w = cand.to_vec();
                        }
                    }
                }
            }
        }
        assert!(
            (dp_cost - best_bf).abs() < 1e-9,
            "Viterbi DP cost {dp_cost} != exact brute-force optimum {best_bf} (dp={dp_w:?}, bf={best_bf_w:?})"
        );
        // Greedy rounding (`24, 24 -> 20 -> 16 -> 16`) has 60 mm error at k=2; DP anticipates at k=1!
        let dp_peak = dp_w
            .iter()
            .zip(targets.iter())
            .map(|(&w, &g)| (2.0 * f64::from(w) * wale_pitch - g).abs())
            .fold(0.0_f64, f64::max);
        assert!(
            dp_peak <= 30.0,
            "DP must split the 100 mm step smoothly below greedy 60 mm (got {dp_peak} mm, w={dp_w:?})"
        );
    }

    #[test]
    fn fail_closed_girth_residual_sanity_gate_refuses_distorted_schedule_unless_overridden() {
        let courses = vec![
            AutoKnitCourse {
                course: 0,
                harmonic_time: 0.0,
                distance_from_start_mm: 0.0,
                shell_girth_mm: 500.0,
                stitch_count: 100,
                girth_residual_mm: 0.0,
            },
            AutoKnitCourse {
                course: 1,
                harmonic_time: 0.5,
                distance_from_start_mm: 5.0,
                shell_girth_mm: 500.0,
                stitch_count: 120,
                girth_residual_mm: 85.0, // 17% > 8% (40 mm)
            },
            AutoKnitCourse {
                course: 2,
                harmonic_time: 1.0,
                distance_from_start_mm: 10.0,
                shell_girth_mm: 500.0,
                stitch_count: 100,
                girth_residual_mm: 0.0,
            },
        ];
        let err = enforce_girth_residual_gate(&courses, false).unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
        assert!(err.message.contains("course 1"));
        assert!(err.message.contains("+85.00 mm"));
        assert!(!err.repairs.is_empty());

        // Explicit diagnostic override permits inspection without silently hiding the residual.
        enforce_girth_residual_gate(&courses, true).unwrap();
    }

    #[test]
    fn smooth_raglan_pullover_drafts_on_default_kniterate_7e_under_strict_gate_and_child_safety() {
        // Toddler-scale genus-0 3-branch pullover with narrow anatomical armpit gussets and a
        // smooth sloped raglan yoke (no 90 deg flat voxel roof cliff).
        let xs = [
            -0.19, -0.135, -0.085, -0.075, 0.0, 0.075, 0.085, 0.135, 0.19,
        ];
        let zs = [0.00, 0.04, 0.08, 0.12, 0.16, 0.20, 0.24, 0.28, 0.32];
        let mut cells = std::collections::BTreeSet::new();
        for z in 0..=3 {
            // Right sleeve (cols 0..=1), torso (cols 3..=4), left sleeve (cols 6..=7).
            cells.insert((0, z));
            cells.insert((1, z));
            cells.insert((3, z));
            cells.insert((4, z));
            cells.insert((6, z));
            cells.insert((7, z));
        }
        // Yoke: all columns 0..=7 merged across z = 4..=7.
        for z in 4..=7 {
            for x in 0..=7 {
                cells.insert((x, z));
            }
        }
        let mut open_caps = vec![
            (2, 0, 0, "right_wrist_cuff", true),
            (2, 1, 0, "right_wrist_cuff", true),
            (2, 3, 0, "waist_hem", true),
            (2, 4, 0, "waist_hem", true),
            (2, 6, 0, "left_wrist_cuff", true),
            (2, 7, 0, "left_wrist_cuff", true),
        ];
        for x in 0..=7 {
            open_caps.push((3, x, 7, "neck", false));
        }
        let mut shell = voxel_shell(
            &xs,
            &zs,
            0.010,
            &cells,
            &open_caps,
            "synthetic-smooth-raglan-toddler",
        );
        // Smoothly taper the raglan yoke above the underarm gusset (z = 0.20..0.32 m) so the
        // perimeter descends continuously to the neck without a horizontal roof cliff.
        for v in &mut shell.vertices_m {
            if v[2] > 0.20 {
                let u = ((v[2] - 0.20) / 0.12).clamp(0.0, 1.0);
                let scale_x = 1.0 - 0.62 * u;
                v[0] *= scale_x;
            }
        }
        for ring in &mut shell.boundary_rings {
            let mut perim = 0.0;
            for i in 0..ring.vertices.len() {
                let a = Vec3::from(shell.vertices_m[ring.vertices[i] as usize]);
                let b = Vec3::from(
                    shell.vertices_m[ring.vertices[(i + 1) % ring.vertices.len()] as usize],
                );
                perim += (b - a).norm();
            }
            ring.perimeter_m = perim;
        }

        // Draft on default Kniterate 7E using profile-native uncalibrated gauge AND strict gate ON.
        let prof = MachineProfile::kniterate_7e();
        let gauge = prof.default_uncalibrated_gauge();
        let mut cfg = settings(&prof).1;
        cfg.name = "toddler_raglan_7e".to_string();
        cfg.wearer_age_class = WearerAgeClass::InfantUnder3;
        cfg.allow_excess_girth_residual = false;

        let rep = draft_autoknit_from_shell(&shell, &gauge, &prof, &cfg).unwrap();
        assert_eq!(
            rep.doc.metadata.get("width_scheduler").map(String::as_str),
            Some("viterbi_dp_rate_limited")
        );
        assert!(
            rep.max_abs_girth_residual_mm <= 20.0,
            "smooth raglan on default kniterate-7e must track girth within 20 mm (got {:.2} mm)",
            rep.max_abs_girth_residual_mm
        );
        // Production machine compilation must refuse unwashed default_uncalibrated_gauge() fail-closed.
        let mut qual = qualification(&prof, &gauge);
        qual.wales_per_100mm = gauge.wales_per_100mm;
        qual.courses_per_100mm = gauge.courses_per_100mm;
        assert_eq!(
            compile_knit_doc(
                &rep.doc,
                &prof,
                Some(&qual),
                Some(&qual.material_sha256),
                None,
            )
            .unwrap_err()
            .code,
            RefusalCode::UnqualifiedProcess
        );
        // Once calibrated from a washed & blocked 7E swatch at the same gauge, full V-bed VM
        // compilation succeeds with child-safety interior float <= 12.0 mm.
        let mut washed_gauge = gauge.clone();
        washed_gauge.relaxed_after_wash = true;
        let rep_washed = draft_autoknit_from_shell(&shell, &washed_gauge, &prof, &cfg).unwrap();
        assert!(rep_washed.max_abs_girth_residual_mm <= 20.0);
        let compiled = compile_knit_doc(
            &rep_washed.doc,
            &prof,
            Some(&qual),
            Some(&qual.material_sha256),
            None,
        )
        .unwrap();
        assert!(compiled.vm_report.total_transfers > 0);
        assert!(
            compiled.vm_report.max_float_mm <= prof.child_float_cap_mm,
            "child float {:.2} mm exceeded cap {:.2} mm",
            compiled.vm_report.max_float_mm,
            prof.child_float_cap_mm
        );
    }
}
