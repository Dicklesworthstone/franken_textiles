//! Composable stitch-texture, ribbing, stripe, and 2-color stranded Fair Isle engine (`ftx-vddc`).
//!
//! Transforms eligible interior stitches of any validated flat `KnitDoc` while preserving exact
//! topological parent-loop DAG invariants, shaping edges, held necklines, explicit carriage passes,
//! carrier lifecycles, and yarn runs.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};

use super::ir::{
    Bed, CarrierId, CourseDir, KnitDoc, KnitPass, LoopKind, ParentRef, StitchNode, YarnRun,
};
use super::profile::{MachineBackendKind, MachineProfile};

/// Bounding region within a `KnitDoc` to receive a stitch texture or colorwork overlay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureZone {
    /// Inclusive first source course (`None` = first non-CastOn course, or the course after a divided hem joins).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_course: Option<u32>,
    /// Inclusive last source course (`None` = last non-BindOff course).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_course: Option<u32>,
    /// Inclusive minimum wale (`None` = course left edge).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_wale: Option<i32>,
    /// Inclusive maximum wale (`None` = course right edge).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_wale: Option<i32>,
    /// Number of outer selvedge stitches preserved untouched on each side of every course (default `1`).
    #[serde(default = "default_selvedge")]
    pub preserve_selvedge_wales: u32,
}

const fn default_selvedge() -> u32 {
    1
}

impl Default for TextureZone {
    fn default() -> Self {
        Self {
            start_course: None,
            end_course: None,
            start_wale: None,
            end_wale: None,
            preserve_selvedge_wales: 1,
        }
    }
}

/// Composable knitted fabric texture or 2-color motif specification.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum StitchTexture {
    /// Smooth front-bed stockinette (`Knit`).
    Stockinette,
    /// Alternating courses of `Knit` (front bed) and `Purl` (back bed).
    Garter,
    /// 1x1 checkerboard of `Knit` and `Purl` (moss / seed stitch).
    Seed,
    /// 2-course x 1-wale double moss (Irish moss) stitch.
    DoubleMoss,
    /// 1x1 vertical rib (`Knit`, `Purl`).
    #[serde(rename = "rib_1x1", alias = "rib1x1")]
    Rib1x1,
    /// 2x2 vertical rib (`Knit`, `Knit`, `Purl`, `Purl`).
    #[serde(rename = "rib_2x2", alias = "rib2x2")]
    Rib2x2,
    /// Alternating rectangular knit/purl blocks (`block_wales >= 1`, `block_courses >= 1`).
    Basketweave {
        /// Horizontal block width in stitches.
        block_wales: u32,
        /// Vertical block height in courses.
        block_courses: u32,
    },
    /// 4-course front-bed thermal tuck-and-knit waffle texture (`tuck_depth <= 1`).
    WaffleTuck,
    /// 2-course front-bed woven linen slip-stitch texture (1-needle floats, knitted selvedges).
    LinenSlip,
    /// Horizontal 2-color stripes alternating primary and secondary yarn carriers.
    HorizontalStripes {
        /// Secondary yarn carrier (must exist in target `MachineProfile`).
        secondary_carrier: CarrierId,
        /// Secondary catalog yarn identifier.
        secondary_yarn_id: String,
        /// Number of consecutive courses in the primary yarn (`>= 1`).
        primary_courses: u32,
        /// Number of consecutive courses in the secondary yarn (`>= 1`).
        secondary_courses: u32,
    },
    /// 2-color stranded Fair Isle pixel motif (`'.'`/`'0'`/`' '` = primary, `'#'`/`'1'` = secondary).
    /// `motif_rows[0]` is the bottom course of the motif.
    StrandedFairIsle {
        /// Secondary yarn carrier (must exist in target `MachineProfile`).
        secondary_carrier: CarrierId,
        /// Secondary catalog yarn identifier.
        secondary_yarn_id: String,
        /// Rectangular grid of motif rows (bottom-to-top).
        motif_rows: Vec<String>,
        /// Repeat motif horizontally across the zone.
        #[serde(default = "default_true")]
        tile_wales: bool,
        /// Repeat motif vertically across the zone.
        #[serde(default = "default_true")]
        tile_courses: bool,
        /// Optional explicit maximum float span in stitches before warning/trapping.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        max_float_stitches: Option<u32>,
        /// When true, break runs exceeding the float limit by inserting staggered contrast traps.
        #[serde(default)]
        trap_long_floats: bool,
    },
}

const fn default_true() -> bool {
    true
}

impl StitchTexture {
    /// Stable human/metadata identifier for this texture recipe.
    #[must_use]
    pub const fn name(&self) -> &'static str {
        match self {
            Self::Stockinette => "stockinette",
            Self::Garter => "garter",
            Self::Seed => "seed",
            Self::DoubleMoss => "double_moss",
            Self::Rib1x1 => "rib_1x1",
            Self::Rib2x2 => "rib_2x2",
            Self::Basketweave { .. } => "basketweave",
            Self::WaffleTuck => "waffle_tuck",
            Self::LinenSlip => "linen_slip",
            Self::HorizontalStripes { .. } => "horizontal_stripes",
            Self::StrandedFairIsle { .. } => "stranded_fair_isle",
        }
    }

    const fn requires_back_bed(&self) -> bool {
        matches!(
            self,
            Self::Garter
                | Self::Seed
                | Self::DoubleMoss
                | Self::Rib1x1
                | Self::Rib2x2
                | Self::Basketweave { .. }
        )
    }
}

/// Float-length diagnostic recorded during slip-stitch or stranded colorwork generation.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextureFloatWarning {
    /// Zero-based course index.
    pub course: u32,
    /// Carrier experiencing the float.
    pub carrier_id: CarrierId,
    /// Consecutive skipped needles spanned by the float.
    pub span_stitches: u32,
    /// Effective float length in mm over `max(needle_pitch_mm, blocked_wale_pitch_mm)`.
    pub span_mm: f64,
    /// True if `span_mm` exceeds the target profile's `child_float_cap_mm`.
    pub exceeds_child_cap: bool,
}

/// Summary of modifications performed by [`apply_stitch_texture`].
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TextureOverlayReport {
    /// Stable recipe name applied.
    pub texture_name: String,
    /// Number of stitch nodes modified by the overlay.
    pub modified_stitches: usize,
    /// Number of stitches inside the course span preserved untouched (selvedges, shaping, cables, bind-off).
    pub preserved_structural_stitches: usize,
    /// Number of interior cells flipped by automatic float-trapping (`0` unless `trap_long_floats` fired).
    pub trapped_float_cells: usize,
    /// Peak float span in skipped needles across all carriers.
    pub max_float_stitches: u32,
    /// Peak float span in mm over `max(needle_pitch_mm, blocked_wale_pitch_mm)`.
    pub max_float_mm: f64,
    /// Any floats exceeding child-safety or explicit float limits.
    pub float_warnings: Vec<TextureFloatWarning>,
    /// Number of explicit carriage passes emitted (non-zero for stranded colorwork or rebuilt schedules).
    pub passes_generated: usize,
    /// Engineering notes documenting exact structural choices.
    pub notes: Vec<String>,
}

/// Output of [`apply_stitch_texture`].
#[derive(Clone, Debug)]
pub struct TextureOverlayResult {
    /// Validated `ftx-knit/1` document with the requested texture/motif applied.
    pub doc: KnitDoc,
    /// Exact counts, float diagnostics, and notes.
    pub report: TextureOverlayReport,
}

fn invalid(msg: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, msg)
}

fn infeasible(msg: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::MachineStateInfeasible, msg)
}

fn parse_optional_course_meta(doc: &KnitDoc, key: &str) -> Result<Option<u32>, Refusal> {
    match doc.metadata.get(key) {
        Some(raw) => raw
            .parse::<u32>()
            .map(Some)
            .map_err(|_| invalid(format!("invalid {key} metadata '{raw}'"))),
        None => Ok(None),
    }
}

fn parse_held_neck_stitch_ids(doc: &KnitDoc) -> Result<BTreeSet<u32>, Refusal> {
    let Some(raw) = doc.metadata.get("held_neck_stitch_ids") else {
        return Ok(BTreeSet::new());
    };
    let mut ids = BTreeSet::new();
    for tok in raw.split(',') {
        let id = tok
            .trim()
            .parse::<u32>()
            .map_err(|_| invalid(format!("invalid held_neck_stitch_ids metadata '{raw}'")))?;
        if !ids.insert(id) {
            return Err(invalid(format!(
                "duplicate stitch id {id} in held_neck_stitch_ids metadata"
            )));
        }
    }
    Ok(ids)
}

/// Apply a verified stitch texture, rib pattern, stripe schedule, or 2-color stranded Fair Isle
/// motif to a flat `KnitDoc` within `zone` for the target `profile`.
///
/// Structural stitches (`CastOn`, `BindOff`, `Decrease`, `Increase`, `Split`, `Cable`, held
/// neckline loops, and configured selvedges) are never corrupted. Returned documents always pass
/// [`KnitDoc::validate`].
///
/// # Errors
/// Invalid document, invalid zone/motif parameters, circular/tubular source documents, missing
/// back bed for purl/rib textures, unavailable/duplicate secondary yarn carriers, or a texture
/// that overlaps a divided-hem join or requires explicit passes for that construction.
pub fn apply_stitch_texture(
    doc: &KnitDoc,
    texture: &StitchTexture,
    zone: &TextureZone,
    profile: &MachineProfile,
) -> Result<TextureOverlayResult, Refusal> {
    doc.validate()?;
    profile.validate()?;
    let hem_join = super::compile::divided_hem_join_course(doc)?;
    if hem_join.is_some() && matches!(texture, StitchTexture::StrandedFairIsle { .. }) {
        return Err(infeasible(
            "stranded_fair_isle requires explicit carrier passes, which divided-hem joining does not yet support",
        )
        .repair("use a single-pass body texture or horizontal_stripes strictly after hem_join_course"));
    }
    if let (
        Some(join),
        StitchTexture::HorizontalStripes {
            secondary_carrier, ..
        },
    ) = (hem_join, texture)
        && doc
            .stitches
            .iter()
            .any(|st| st.course <= join && st.carrier_ids.contains(secondary_carrier))
    {
        return Err(infeasible(format!(
            "horizontal_stripes after a divided-hem join requires a fresh secondary carrier; '{}' belongs to the lower hems",
            secondary_carrier.as_str()
        ))
        .repair("choose a carrier unused by either lower hem so the retired hem carrier stays retired"));
    }

    if let StitchTexture::Basketweave {
        block_wales,
        block_courses,
    } = texture
        && (*block_wales == 0 || *block_courses == 0)
    {
        return Err(invalid(
            "basketweave requires block_wales >= 1 and block_courses >= 1",
        ));
    }

    if texture.requires_back_bed() && !profile.has_back_bed {
        return Err(infeasible(format!(
            "texture '{}' uses purl/back-bed stitches, which single-bed machine '{}' does not support",
            texture.name(),
            profile.id
        ))
        .repair("choose a V-bed/hand-knit profile or a front-bed texture (stockinette, waffle_tuck, linen_slip, stripes, stranded_fair_isle)"));
    }

    // Refuse circular / tubular documents so we never corrupt two-sided tubes.
    let mut by_course_indices: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
    for (idx, st) in doc.stitches.iter().enumerate() {
        by_course_indices.entry(st.course).or_default().push(idx);
    }
    for indices in by_course_indices.values() {
        let mut front_w = BTreeSet::new();
        let mut back_w = BTreeSet::new();
        for &idx in indices {
            match doc.stitches[idx].bed {
                Bed::Front => {
                    front_w.insert(doc.stitches[idx].wale);
                }
                Bed::Back => {
                    back_w.insert(doc.stitches[idx].wale);
                }
                _ => {}
            }
        }
        if !front_w.is_disjoint(&back_w) {
            return Err(infeasible(
                "apply_stitch_texture operates on flat panels; tubular garments require separate front/back side scheduling",
            )
            .repair("apply stitch textures to flat panels or individual pieces of a seamed pullover"));
        }
    }
    if doc
        .metadata
        .get("tube_structure")
        .is_some_and(|v| v.contains("half_gauge"))
    {
        return Err(infeasible(
            "apply_stitch_texture does not mutate half-gauge tubular garments",
        ));
    }

    let first_course = *by_course_indices.first_key_value().expect("nonempty").0;
    let last_course = *by_course_indices.last_key_value().expect("nonempty").0;

    // Keep the two independently carried hems and their joining course unchanged.
    // Default zones also skip initial CastOn and terminal BindOff courses.
    let default_start = by_course_indices
        .iter()
        .find(|(_, idxs)| {
            idxs.iter()
                .any(|&i| doc.stitches[i].kind != LoopKind::CastOn)
        })
        .map_or(first_course, |(&c, _)| c);
    let default_start = if let Some(join) = hem_join {
        default_start.max(
            join.checked_add(1)
                .ok_or_else(|| invalid("hem_join_course leaves no course for a body texture"))?,
        )
    } else {
        default_start
    };
    let default_end = by_course_indices
        .iter()
        .rev()
        .find(|(_, idxs)| {
            idxs.iter()
                .any(|&i| doc.stitches[i].kind != LoopKind::BindOff)
        })
        .map_or(last_course, |(&c, _)| c);

    let z_start = zone.start_course.unwrap_or(default_start);
    let z_end = zone.end_course.unwrap_or(default_end);
    if let Some(join) = hem_join
        && z_start <= join
    {
        return Err(infeasible(format!(
            "texture zone start_course ({z_start}) overlaps the divided hems or their join at course {join}"
        ))
        .repair("start the texture strictly after hem_join_course to preserve both hem carriers and the join"));
    }
    if z_start > z_end {
        return Err(invalid(format!(
            "texture zone start_course ({z_start}) exceeds end_course ({z_end})"
        )));
    }
    if let (Some(w0), Some(w1)) = (zone.start_wale, zone.end_wale)
        && w0 > w1
    {
        return Err(invalid(format!(
            "texture zone start_wale ({w0}) exceeds end_wale ({w1})"
        )));
    }

    // Protect cable parents and tuck parents from unintended mutation.
    let mut cable_or_tuck_parents: BTreeSet<u32> = BTreeSet::new();
    for st in &doc.stitches {
        if matches!(st.kind, LoopKind::Cable | LoopKind::Tuck) {
            for p in &st.parents {
                cable_or_tuck_parents.insert(p.stitch_id);
            }
        }
    }
    let held_neck_ids = parse_held_neck_stitch_ids(doc)?;
    let shoulder_start = parse_optional_course_meta(doc, "shoulder_start_course")?;

    let mut out = doc.clone();
    let mut modified_stitches = 0usize;
    let mut preserved_structural_stitches = 0usize;
    let mut trapped_float_cells = 0usize;
    let mut max_float_stitches = 0u32;
    let mut max_float_mm = 0.0_f64;
    let mut float_warnings = Vec::new();
    let mut notes = Vec::new();
    if let Some(join) = hem_join
        && zone.start_course.is_none()
    {
        notes.push(format!(
            "Default texture zone starts at course {z_start}, preserving both lower hems and their join at course {join}."
        ));
    }
    let effective_pitch_mm = profile
        .needle_pitch_mm
        .max(doc.gauge.blocked_wale_pitch_mm());

    // Origin wale for deterministic tiling across shaped panels
    let global_min_wale = doc.stitches.iter().map(|s| s.wale).min().unwrap_or(0);
    let wale_origin = zone.start_wale.unwrap_or(global_min_wale);

    match texture {
        StitchTexture::Stockinette
        | StitchTexture::Garter
        | StitchTexture::Seed
        | StitchTexture::DoubleMoss
        | StitchTexture::Rib1x1
        | StitchTexture::Rib2x2
        | StitchTexture::Basketweave { .. } => {
            let mut preserved_shoulder_courses = false;
            for (&course, idxs) in &by_course_indices {
                if course < z_start || course > z_end {
                    continue;
                }
                if shoulder_start.is_some_and(|sh| course >= sh) {
                    preserved_structural_stitches += idxs.len();
                    preserved_shoulder_courses = true;
                    continue;
                }
                let (c_min_w, c_max_w) = course_wale_bounds(&out.stitches, idxs);
                let sel = i64::from(zone.preserve_selvedge_wales);
                let c_rel = course - z_start;
                for &idx in idxs {
                    let st = &mut out.stitches[idx];
                    if !in_wale_window(st.wale, zone, c_min_w, c_max_w, sel) {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    if !is_plain_mutable_stitch(st, &cable_or_tuck_parents, &held_neck_ids) {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    let w_rel =
                        (i64::from(st.wale) - i64::from(wale_origin)).rem_euclid(1_000_000) as u32;
                    let is_purl = match texture {
                        StitchTexture::Stockinette => false,
                        StitchTexture::Garter => c_rel % 2 == 1,
                        StitchTexture::Seed => (c_rel + w_rel) % 2 == 1,
                        StitchTexture::DoubleMoss => ((c_rel / 2) + w_rel) % 2 == 1,
                        StitchTexture::Rib1x1 => w_rel % 2 == 1,
                        StitchTexture::Rib2x2 => (w_rel % 4) >= 2,
                        StitchTexture::Basketweave {
                            block_wales,
                            block_courses,
                        } => ((c_rel / *block_courses) + (w_rel / *block_wales)) % 2 == 1,
                        _ => unreachable!(),
                    };
                    let (target_bed, target_kind) = if is_purl {
                        (Bed::Back, LoopKind::Purl)
                    } else {
                        (Bed::Front, LoopKind::Knit)
                    };
                    if st.bed != target_bed || st.kind != target_kind {
                        st.bed = target_bed;
                        st.kind = target_kind;
                        modified_stitches += 1;
                    }
                }
            }
            if preserved_shoulder_courses && let Some(sh) = shoulder_start {
                notes.push(format!(
                    "split-shoulder courses (>= {sh}) stayed on the front bed to preserve held-neckline shoulder scheduling."
                ));
            }
        }
        StitchTexture::WaffleTuck => {
            if profile.max_tuck_stack < 1 || profile.max_loops_per_hook < 2 {
                return Err(infeasible(format!(
                    "waffle_tuck requires max_tuck_stack >= 1 and max_loops_per_hook >= 2 on '{}'",
                    profile.id
                )));
            }
            // Build lookup: stitch_id -> index, and parent_id -> child indices
            let id_to_idx: BTreeMap<u32, usize> = out
                .stitches
                .iter()
                .enumerate()
                .map(|(i, s)| (s.id, i))
                .collect();
            let mut children_of: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
            for (i, st) in out.stitches.iter().enumerate() {
                for p in &st.parents {
                    children_of.entry(p.stitch_id).or_default().push(i);
                }
            }

            let mut converted_tucks: Vec<(usize, u32, usize)> = Vec::new(); // (tuck_idx, parent_id, child_idx)
            for (&course, idxs) in &by_course_indices {
                if course < z_start || course > z_end {
                    continue;
                }
                if shoulder_start.is_some_and(|sh| course >= sh) {
                    preserved_structural_stitches += idxs.len();
                    continue;
                }
                let c_rel = course - z_start;
                let tuck_parity = match c_rel % 4 {
                    0 => Some(1i64),
                    2 => Some(0i64),
                    _ => None,
                };
                let Some(parity) = tuck_parity else {
                    continue;
                };
                let (c_min_w, c_max_w) = course_wale_bounds(&out.stitches, idxs);
                let sel = i64::from(zone.preserve_selvedge_wales.max(1));
                for &idx in idxs {
                    let st = &out.stitches[idx];
                    if !in_wale_window(st.wale, zone, c_min_w, c_max_w, sel) {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    if st.bed != Bed::Front
                        || st.kind != LoopKind::Knit
                        || st.parents.len() != 1
                        || st.parents[0].stack_pos != 0
                        || cable_or_tuck_parents.contains(&st.id)
                        || held_neck_ids.contains(&st.id)
                    {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    if (i64::from(st.wale) - i64::from(wale_origin)).rem_euclid(2) != parity {
                        continue;
                    }
                    let parent_id = st.parents[0].stitch_id;
                    let parent = &out.stitches[id_to_idx[&parent_id]];
                    if parent.bed != Bed::Front || parent.kind != LoopKind::Knit {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    // Child in course + 1 must be a unique single-parent front-bed Knit so knitting
                    // off the 2-loop tuck stack [parent_id, st.id] preserves exact DAG topology.
                    let Some(kids) = children_of.get(&st.id) else {
                        preserved_structural_stitches += 1;
                        continue;
                    };
                    if kids.len() != 1 {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    let child_idx = kids[0];
                    let child = &out.stitches[child_idx];
                    if child.course != course + 1
                        || shoulder_start.is_some_and(|sh| child.course >= sh)
                        || child.bed != Bed::Front
                        || child.wale != st.wale
                        || child.kind != LoopKind::Knit
                        || child.parents.len() != 1
                    {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    converted_tucks.push((idx, parent_id, child_idx));
                }
            }
            for (tuck_idx, parent_id, child_idx) in converted_tucks {
                let tuck_id = out.stitches[tuck_idx].id;
                out.stitches[tuck_idx].kind = LoopKind::Tuck;
                out.stitches[child_idx].parents = vec![
                    ParentRef {
                        stitch_id: parent_id,
                        stack_pos: 0,
                    },
                    ParentRef {
                        stitch_id: tuck_id,
                        stack_pos: 1,
                    },
                ];
                modified_stitches += 1;
            }
            notes.push(
                "waffle_tuck binds every tuck loop into the next front-bed knit course (max_tuck_depth = 1, max_loops_on_hook = 2)."
                    .to_string(),
            );
        }
        StitchTexture::LinenSlip => {
            let id_to_idx: BTreeMap<u32, usize> = out
                .stitches
                .iter()
                .enumerate()
                .map(|(i, s)| (s.id, i))
                .collect();
            let mut children_of: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
            for (i, st) in out.stitches.iter().enumerate() {
                for p in &st.parents {
                    children_of.entry(p.stitch_id).or_default().push(i);
                }
            }
            let mut slipped_ids = BTreeSet::new();
            for (&course, idxs) in &by_course_indices {
                if course < z_start || course > z_end {
                    continue;
                }
                if shoulder_start.is_some_and(|sh| course >= sh) {
                    preserved_structural_stitches += idxs.len();
                    continue;
                }
                let (c_min_w, c_max_w) = course_wale_bounds(&out.stitches, idxs);
                // Always keep >= 1 knitted selvedge stitch on both edges so edges lock cleanly
                // and infant short-row safety holds without spurious edge floats.
                let sel = i64::from(zone.preserve_selvedge_wales.max(1));
                let c_rel = i64::from(course - z_start);
                for &idx in idxs {
                    let st = &out.stitches[idx];
                    if !in_wale_window(st.wale, zone, c_min_w, c_max_w, sel) {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    if st.bed != Bed::Front
                        || st.kind != LoopKind::Knit
                        || st.parents.len() != 1
                        || st.parents[0].stack_pos != 0
                        || cable_or_tuck_parents.contains(&st.id)
                        || held_neck_ids.contains(&st.id)
                    {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    let w_rel = i64::from(st.wale) - i64::from(wale_origin);
                    if (c_rel + w_rel).rem_euclid(2) != 1 {
                        continue;
                    }
                    let parent_id = st.parents[0].stitch_id;
                    if slipped_ids.contains(&parent_id)
                        || out.stitches[id_to_idx[&parent_id]].kind != LoopKind::Knit
                    {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    // Require a front-bed non-bindoff child below shoulder split so slipped loops
                    // knit cleanly on the next row.
                    let child_ok = children_of.get(&st.id).is_some_and(|kids| {
                        !kids.is_empty()
                            && kids.iter().all(|&ki| {
                                let k = &out.stitches[ki];
                                k.bed == Bed::Front
                                    && k.kind != LoopKind::BindOff
                                    && shoulder_start.is_none_or(|sh| k.course < sh)
                            })
                    });
                    if !child_ok {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    let sid = st.id;
                    out.stitches[idx].kind = LoopKind::Slip;
                    slipped_ids.insert(sid);
                    modified_stitches += 1;
                }
            }
            measure_course_floats(
                &out,
                profile,
                effective_pitch_mm,
                None,
                &mut max_float_stitches,
                &mut max_float_mm,
                &mut float_warnings,
            );
            notes.push(
                "linen_slip preserves >= 1 knitted selvedge stitch on both edges and alternates 1-stitch slips across courses."
                    .to_string(),
            );
        }
        StitchTexture::HorizontalStripes {
            secondary_carrier,
            secondary_yarn_id,
            primary_courses,
            secondary_courses,
        } => {
            if *primary_courses == 0 || *secondary_courses == 0 {
                return Err(invalid(
                    "horizontal_stripes requires primary_courses >= 1 and secondary_courses >= 1",
                ));
            }
            if let Some(change_note) = validate_secondary_carrier(
                doc,
                secondary_carrier,
                secondary_yarn_id,
                profile,
                shoulder_start,
                z_start,
                z_end,
            )? {
                notes.push(change_note);
            }
            let period = primary_courses.saturating_add(*secondary_courses);
            let mut effective_z_end = z_end;
            if zone.end_course.is_none()
                && z_end < last_course
                && primary_courses.is_multiple_of(2)
                && secondary_courses.is_multiple_of(2)
                && z_end > z_start
            {
                let phase = (z_end - z_start) % period;
                if phase >= *primary_courses && (phase - *primary_courses + 1) % 2 == 1 {
                    effective_z_end = z_end - 1;
                    notes.push(format!(
                        "Default horizontal_stripes zone adjusted end_course from {z_end} to {effective_z_end} to avoid truncating the final even contrast stripe to an odd course count before single-carrier knitting resumes."
                    ));
                }
            }
            for (&course, idxs) in &by_course_indices {
                if course < z_start || course > effective_z_end {
                    continue;
                }
                if idxs
                    .iter()
                    .all(|&i| matches!(out.stitches[i].kind, LoopKind::CastOn | LoopKind::BindOff))
                {
                    preserved_structural_stitches += idxs.len();
                    continue;
                }
                let phase = (course - z_start) % period;
                if phase < *primary_courses {
                    continue;
                }
                for &idx in idxs {
                    let st = &mut out.stitches[idx];
                    if st.kind == LoopKind::BindOff {
                        preserved_structural_stitches += 1;
                        continue;
                    }
                    st.carrier_ids = vec![secondary_carrier.clone()];
                    st.yarn_id = secondary_yarn_id.clone();
                    modified_stitches += 1;
                }
            }
            rebuild_yarn_runs(&mut out);
            if !out.passes.is_empty() {
                validate_existing_single_carrier_passes(&out)?;
            }
        }
        StitchTexture::StrandedFairIsle {
            secondary_carrier,
            secondary_yarn_id,
            motif_rows,
            tile_wales,
            tile_courses,
            max_float_stitches: user_float_cap,
            trap_long_floats,
        } => {
            if let Some(change_note) = validate_secondary_carrier(
                doc,
                secondary_carrier,
                secondary_yarn_id,
                profile,
                shoulder_start,
                z_start,
                z_end,
            )? {
                notes.push(change_note);
            }
            let motif = parse_motif_grid(motif_rows)?;
            let motif_h = motif.len();
            let motif_w = motif[0].len();

            if let Some(cap) = user_float_cap
                && *cap == 0
            {
                return Err(invalid("max_float_stitches must be >= 1 when specified"));
            }
            let trap_limit = user_float_cap.unwrap_or_else(|| {
                if doc.wearer_age_class.is_child() {
                    ((profile.child_float_cap_mm / effective_pitch_mm).floor() as u32).max(1)
                } else {
                    5
                }
            });

            // Collect primary carrier/yarn from the first forming stitch
            let primary_stitch = doc
                .stitches
                .iter()
                .find(|s| !s.carrier_ids.is_empty())
                .ok_or_else(|| invalid("knit document has no primary carrier"))?;
            let primary_carrier = primary_stitch.carrier_ids[0].clone();
            let primary_yarn_id = primary_stitch.yarn_id.clone();

            // On flat panels, each two-color course advances the carriage by 2 passes (even) but
            // each individual carrier by 1 pass (odd). Returning to single-carrier knitting after
            // an odd number of two-color courses leaves the primary carrier on the opposite edge
            // and drags a full-width yarn float across the bed. Count only courses that actually
            // produce both primary and secondary stitches (a narrow tapered cap course or all-main
            // motif row only runs one carrier pass). When the caller left end_course defaulted,
            // end on an even two-color span (leaving the final framing course(s) plain) and report
            // it; explicit odd zones refuse fail-closed in pass scheduling below.
            let mut effective_z_end = z_end;
            if zone.end_course.is_none() {
                let two_color_courses = stranded_two_color_courses_from_index(
                    &out.stitches,
                    &by_course_indices,
                    &motif,
                    *tile_wales,
                    *tile_courses,
                    zone,
                    z_start,
                    z_end,
                    wale_origin,
                );
                if two_color_courses.len() >= 3
                    && two_color_courses.len() % 2 == 1
                    && (z_end < last_course
                        || two_color_courses.last().copied().unwrap_or(last_course) < last_course)
                {
                    effective_z_end = two_color_courses[two_color_courses.len() - 2];
                    notes.push(format!(
                        "Default stranded zone adjusted end_course from {z_end} to {effective_z_end} ({} two-color courses) so primary carrier '{}' returns to the starting edge of subsequent single-carrier knitting without a cross-bed float.",
                        two_color_courses.len() - 1,
                        primary_carrier.as_str()
                    ));
                }
            }

            for (&course, idxs) in &by_course_indices {
                if course < z_start || course > effective_z_end {
                    continue;
                }
                // Check that all stitches on a Fair Isle course are front-bed
                if idxs.iter().any(|&i| out.stitches[i].bed != Bed::Front) {
                    return Err(infeasible(format!(
                        "stranded_fair_isle course {course} contains back-bed stitches; apply colorwork only over front-bed jersey courses"
                    ))
                    .repair("set texture zone start_course above any rib hem courses"));
                }
                if idxs
                    .iter()
                    .all(|&i| matches!(out.stitches[i].kind, LoopKind::CastOn | LoopKind::BindOff))
                {
                    preserved_structural_stitches += idxs.len();
                    continue;
                }

                let c_rel = (course - z_start) as usize;
                let row_idx = if *tile_courses {
                    Some(c_rel % motif_h)
                } else if c_rel < motif_h {
                    Some(c_rel)
                } else {
                    None
                };
                let Some(mr) = row_idx else {
                    continue;
                };

                let (c_min_w, c_max_w) = course_wale_bounds(&out.stitches, idxs);
                let sel = i64::from(zone.preserve_selvedge_wales);
                let mut ordered: Vec<usize> = idxs.clone();
                ordered.sort_by_key(|&i| out.stitches[i].wale);

                // First assign raw motif colors (false = primary, true = secondary)
                let mut colors: Vec<bool> = Vec::with_capacity(ordered.len());
                let mut mutable_flags: Vec<bool> = Vec::with_capacity(ordered.len());
                for &idx in &ordered {
                    let st = &out.stitches[idx];
                    let in_win = in_wale_window(st.wale, zone, c_min_w, c_max_w, sel)
                        && !matches!(st.kind, LoopKind::CastOn | LoopKind::BindOff);
                    mutable_flags.push(in_win);
                    if !in_win {
                        colors.push(false);
                        continue;
                    }
                    let w_off = i64::from(st.wale) - i64::from(wale_origin);
                    let col_idx = if *tile_wales {
                        Some(w_off.rem_euclid(motif_w as i64) as usize)
                    } else if w_off >= 0 && (w_off as usize) < motif_w {
                        Some(w_off as usize)
                    } else {
                        None
                    };
                    colors.push(col_idx.is_some_and(|mc| motif[mr][mc]));
                }

                // Only apply float-trapping on courses where BOTH colors actually appear
                let has_primary = colors.iter().any(|&c| !c);
                let has_secondary = colors.iter().any(|&c| c);
                if *trap_long_floats && has_primary && has_secondary {
                    let initial_colors = colors.clone();
                    let lim = trap_limit as usize;
                    let mut run_start = 0usize;
                    while run_start < colors.len() {
                        let color = colors[run_start];
                        let mut run_end = run_start + 1;
                        while run_end < colors.len() && colors[run_end] == color {
                            run_end += 1;
                        }
                        let run_len = run_end - run_start;
                        if run_len > lim {
                            // Greedily insert staggered trap dots on mutable interior positions so
                            // every trappable sub-run stays <= lim, including lim == 1 and runs
                            // ending against an immutable selvedge.
                            let mut seg_start = run_start;
                            let mut first_split = true;
                            while run_end - seg_start > lim {
                                let target = if first_split {
                                    let stagger = (course as usize) % 2;
                                    (seg_start + (lim / 2).max(1) + stagger).min(seg_start + lim)
                                } else {
                                    seg_start + lim
                                };
                                let chosen = (seg_start..=target)
                                    .rev()
                                    .find(|&p| mutable_flags[p])
                                    .or_else(|| {
                                        ((target + 1)..run_end).find(|&p| mutable_flags[p])
                                    });
                                let Some(pos) = chosen else {
                                    break;
                                };
                                colors[pos] = !color;
                                seg_start = pos + 1;
                                first_split = false;
                            }
                        }
                        run_start = run_end;
                    }
                    // Second pass: if a Pass-1 flip landed on a run boundary and merged with an
                    // adjacent run of the opposite color (notably when `lim == 1` on chunky gauge),
                    // sweep strictly-interior runs left-to-right so every interior float stays <= lim
                    // and any even-length parity remainder lands safely on the trailing edge.
                    for _ in 0..colors.len() {
                        let mut fixed = false;
                        let mut rs = 0usize;
                        while rs < colors.len() {
                            let c = colors[rs];
                            let mut re = rs + 1;
                            while re < colors.len() && colors[re] == c {
                                re += 1;
                            }
                            if rs > 0 && re < colors.len() && re - rs > lim {
                                let target = (rs + lim).min(re - 1);
                                let chosen = (rs..=target)
                                    .rev()
                                    .find(|&p| mutable_flags[p])
                                    .or_else(|| ((target + 1)..re).find(|&p| mutable_flags[p]));
                                if let Some(pos) = chosen {
                                    colors[pos] = !c;
                                    fixed = true;
                                    break;
                                }
                            }
                            rs = re;
                        }
                        if !fixed {
                            break;
                        }
                    }
                    trapped_float_cells += colors
                        .iter()
                        .zip(&initial_colors)
                        .filter(|(a, b)| a != b)
                        .count();
                }

                for (&idx, &is_sec) in ordered.iter().zip(&colors) {
                    let st = &mut out.stitches[idx];
                    let (cid, yid) = if is_sec {
                        (secondary_carrier.clone(), secondary_yarn_id.clone())
                    } else {
                        (primary_carrier.clone(), primary_yarn_id.clone())
                    };
                    if st.carrier_ids.as_slice() != std::slice::from_ref(&cid) || st.yarn_id != yid
                    {
                        st.carrier_ids = vec![cid];
                        st.yarn_id = yid;
                        modified_stitches += 1;
                    }
                }
            }

            rebuild_yarn_runs(&mut out);
            out.passes = if out.passes.is_empty() {
                build_alternating_passes(&out)?
            } else {
                splice_stranded_passes(&out, z_start, effective_z_end)?
            };
            relink_bind_off_chains_for_passes(&mut out);
            measure_course_floats(
                &out,
                profile,
                effective_pitch_mm,
                *user_float_cap,
                &mut max_float_stitches,
                &mut max_float_mm,
                &mut float_warnings,
            );
            if trapped_float_cells > 0 {
                notes.push(format!(
                    "Automatic float trapping flipped {trapped_float_cells} interior motif cell(s) to enforce <= {trap_limit}-stitch floats."
                ));
            }
            notes.push(format!(
                "Stranded Fair Isle scheduled {} explicit strictly-alternating carrier passes across {} courses.",
                out.passes.len(),
                by_course_indices.len()
            ));
        }
    }

    if modified_stitches > 0 && out.metadata.remove("qualification_sha256").is_some() {
        notes.push(
            "Removed prior qualification_sha256 because stitch structure changed; re-qualify a washed swatch in the textured fabric before production machine export."
                .to_string(),
        );
    }
    out.metadata
        .insert("stitch_texture".to_string(), texture.name().to_string());
    out.validate()?;

    let passes_generated = out.passes.len();
    Ok(TextureOverlayResult {
        doc: out,
        report: TextureOverlayReport {
            texture_name: texture.name().to_string(),
            modified_stitches,
            preserved_structural_stitches,
            trapped_float_cells,
            max_float_stitches,
            max_float_mm,
            float_warnings,
            passes_generated,
            notes,
        },
    })
}

/// Resolve the default inclusive `end_course` for a colourwork texture (`HorizontalStripes` or
/// `StrandedFairIsle`) before independently carried upper branches begin at `split_course`.
///
/// For `StrandedFairIsle`, counts the courses in `first_course..split_course` that actually
/// produce both primary and secondary stitches (accounting for narrow or pointed hems, selvedge
/// preservation, motif tiling, and all-primary motif rows) and trims an odd count (`>= 3`) back
/// to the preceding two-color course so the primary carrier returns to its starting edge before
/// the split. Returns `Ok(None)` for non-colourwork textures.
///
/// # Errors
/// [`RefusalCode::InvalidDocument`] for an invalid motif grid, [`RefusalCode::BudgetExceeded`] on
/// `u32` overflow, or [`RefusalCode::MachineStateInfeasible`] when no valid colourwork range fits
/// before `split_course`.
pub fn default_colorwork_end_before_split(
    doc: &KnitDoc,
    texture: &StitchTexture,
    zone: &TextureZone,
    first_course: u32,
    split_course: u32,
    repair_hint: &str,
) -> Result<Option<u32>, Refusal> {
    if let (Some(w0), Some(w1)) = (zone.start_wale, zone.end_wale)
        && w0 > w1
    {
        return Err(invalid(format!(
            "texture zone start_wale ({w0}) exceeds end_wale ({w1})"
        )));
    }
    let no_body_courses = |detail: Option<&str>| {
        let suffix = detail.map_or_else(String::new, |d| format!(" ({d})"));
        Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "no unsplit body courses starting at course {first_course} remain before split shoulders at course {split_course} for default '{}' colourwork{suffix}",
                texture.name()
            ),
        )
        .repair(repair_hint)
    };
    let mut last = split_course.saturating_sub(1);
    match texture {
        StitchTexture::StrandedFairIsle {
            motif_rows,
            tile_wales,
            tile_courses,
            ..
        } => {
            if last < first_course {
                return Err(no_body_courses(None));
            }
            let motif = parse_motif_grid(motif_rows)?;
            if !*tile_courses {
                let count = u32::try_from(motif.len()).map_err(|_| {
                    Refusal::new(
                        RefusalCode::BudgetExceeded,
                        "motif course count exceeds u32",
                    )
                })?;
                let finite_end = first_course.checked_add(count - 1).ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::BudgetExceeded,
                        "motif course range exceeds u32",
                    )
                })?;
                last = last.min(finite_end);
            }
            let mut by_course_indices: BTreeMap<u32, Vec<usize>> = BTreeMap::new();
            for (idx, st) in doc.stitches.iter().enumerate() {
                by_course_indices.entry(st.course).or_default().push(idx);
            }
            let global_min_wale = doc.stitches.iter().map(|s| s.wale).min().unwrap_or(0);
            let wale_origin = zone.start_wale.unwrap_or(global_min_wale);
            let two_color = stranded_two_color_courses_from_index(
                &doc.stitches,
                &by_course_indices,
                &motif,
                *tile_wales,
                *tile_courses,
                zone,
                first_course,
                last,
                wale_origin,
            );
            if two_color.len() == 1 {
                return Err(no_body_courses(Some(
                    "only 1 two-color course fits, which cannot return the primary carrier to its starting edge",
                )));
            }
            if two_color.len() >= 3 && two_color.len() % 2 == 1 {
                last = two_color[two_color.len() - 2];
            }
            Ok(Some(last))
        }
        StitchTexture::HorizontalStripes {
            primary_courses,
            secondary_courses,
            ..
        } => {
            if last < first_course {
                return Err(no_body_courses(None));
            }
            if *primary_courses > 0
                && *secondary_courses > 0
                && primary_courses.is_multiple_of(2)
                && secondary_courses.is_multiple_of(2)
            {
                let period = primary_courses.saturating_add(*secondary_courses);
                let phase = (last - first_course) % period;
                if phase >= *primary_courses && (phase - *primary_courses + 1) % 2 == 1 {
                    last = last.saturating_sub(1);
                }
            }
            if last < first_course {
                return Err(no_body_courses(None));
            }
            Ok(Some(last))
        }
        _ => Ok(None),
    }
}

#[allow(clippy::too_many_arguments)]
fn stranded_two_color_courses_from_index(
    stitches: &[StitchNode],
    by_course_indices: &BTreeMap<u32, Vec<usize>>,
    motif: &[Vec<bool>],
    tile_wales: bool,
    tile_courses: bool,
    zone: &TextureZone,
    z_start: u32,
    z_end: u32,
    wale_origin: i32,
) -> Vec<u32> {
    let motif_h = motif.len();
    let motif_w = motif[0].len();
    let sel = i64::from(zone.preserve_selvedge_wales);
    by_course_indices
        .iter()
        .filter(|&(&c, idxs)| {
            if c < z_start
                || c > z_end
                || idxs
                    .iter()
                    .all(|&i| matches!(stitches[i].kind, LoopKind::CastOn | LoopKind::BindOff))
            {
                return false;
            }
            let c_rel = (c - z_start) as usize;
            let mr = if tile_courses {
                c_rel % motif_h
            } else if c_rel < motif_h {
                c_rel
            } else {
                return false;
            };
            let (c_min_w, c_max_w) = course_wale_bounds(stitches, idxs);
            let mut has_primary = false;
            let mut has_secondary = false;
            for &idx in idxs {
                let st = &stitches[idx];
                let in_win = in_wale_window(st.wale, zone, c_min_w, c_max_w, sel)
                    && !matches!(st.kind, LoopKind::CastOn | LoopKind::BindOff);
                let is_secondary = if in_win {
                    let w_off = i64::from(st.wale) - i64::from(wale_origin);
                    let col_idx = if tile_wales {
                        Some(w_off.rem_euclid(motif_w as i64) as usize)
                    } else if w_off >= 0 && (w_off as usize) < motif_w {
                        Some(w_off as usize)
                    } else {
                        None
                    };
                    col_idx.is_some_and(|mc| motif[mr][mc])
                } else {
                    false
                };
                if is_secondary {
                    has_secondary = true;
                } else {
                    has_primary = true;
                }
                if has_primary && has_secondary {
                    return true;
                }
            }
            false
        })
        .map(|(&c, _)| c)
        .collect()
}

fn course_wale_bounds(stitches: &[StitchNode], indices: &[usize]) -> (i32, i32) {
    let mut lo = i32::MAX;
    let mut hi = i32::MIN;
    for &idx in indices {
        lo = lo.min(stitches[idx].wale);
        hi = hi.max(stitches[idx].wale);
    }
    (lo, hi)
}

fn in_wale_window(
    wale: i32,
    zone: &TextureZone,
    course_min_wale: i32,
    course_max_wale: i32,
    selvedge: i64,
) -> bool {
    let left_bound =
        (i64::from(course_min_wale) + selvedge).max(zone.start_wale.map_or(i64::MIN, i64::from));
    let right_bound =
        (i64::from(course_max_wale) - selvedge).min(zone.end_wale.map_or(i64::MAX, i64::from));
    let w = i64::from(wale);
    w >= left_bound && w <= right_bound
}

fn is_plain_mutable_stitch(
    st: &StitchNode,
    protected_parents: &BTreeSet<u32>,
    held_neck_ids: &BTreeSet<u32>,
) -> bool {
    matches!(st.kind, LoopKind::Knit | LoopKind::Purl)
        && st.parents.len() == 1
        && st.parents[0].stack_pos == 0
        && st.split_to.is_none()
        && !protected_parents.contains(&st.id)
        && !held_neck_ids.contains(&st.id)
}

fn validate_secondary_carrier(
    doc: &KnitDoc,
    secondary_carrier: &CarrierId,
    secondary_yarn_id: &str,
    profile: &MachineProfile,
    shoulder_start: Option<u32>,
    z_start: u32,
    z_end: u32,
) -> Result<Option<String>, Refusal> {
    CarrierId::new(secondary_carrier.as_str())?;
    if secondary_yarn_id.trim().is_empty() {
        return Err(invalid("secondary_yarn_id must be non-empty"));
    }
    if !profile.carrier_ids.contains(secondary_carrier) {
        return Err(infeasible(format!(
            "secondary carrier '{}' is not available on machine '{}'",
            secondary_carrier.as_str(),
            profile.id
        ))
        .repair("choose a carrier listed in MachineProfile.carrier_ids"));
    }
    let primary_carrier = doc
        .stitches
        .iter()
        .find_map(|s| s.carrier_ids.first())
        .ok_or_else(|| invalid("knit document has no primary carrier"))?;
    if secondary_carrier == primary_carrier {
        return Err(invalid(format!(
            "secondary carrier '{}' must differ from primary carrier '{}'",
            secondary_carrier.as_str(),
            primary_carrier.as_str()
        )));
    }
    let manual_two_feeder_ayab = profile.backend_kind == MachineBackendKind::BrotherAyab
        && !profile.automated_carriage_control
        && profile.carrier_ids.len() == 2;
    let mut manual_shoulder_yarn_change: Option<(&str, u32)> = None;
    for st in &doc.stitches {
        if st.carrier_ids.contains(secondary_carrier) {
            if st.course >= z_start && st.course <= z_end {
                return Err(infeasible(format!(
                    "secondary carrier '{}' is already active inside colorwork zone at course {}",
                    secondary_carrier.as_str(),
                    st.course
                ))
                .repair(
                    "choose an unused carrier from MachineProfile.carrier_ids or narrow the texture zone",
                ));
            }
            if st.yarn_id != secondary_yarn_id {
                if manual_two_feeder_ayab
                    && let Some(sh_start) = shoulder_start
                    && z_end < sh_start
                    && st.course >= sh_start
                {
                    manual_shoulder_yarn_change = Some((st.yarn_id.as_str(), sh_start));
                    continue;
                }
                return Err(infeasible(format!(
                    "secondary carrier '{}' is already bound to yarn '{}' at course {}; one carrier cannot carry two yarns without an explicit yarn change",
                    secondary_carrier.as_str(),
                    st.yarn_id,
                    st.course
                ))
                .repair(
                    "choose an unused carrier from MachineProfile.carrier_ids or match the existing yarn_id",
                ));
            }
        }
    }
    if let Some(sh_start) = shoulder_start
        && z_end >= sh_start
    {
        return Err(infeasible(format!(
            "colorwork zone (end_course={z_end}) overlaps held-neckline shoulder split starting at course {sh_start}"
        ))
        .repair("end the colorwork zone before shoulder_start_course"));
    }
    let note = manual_shoulder_yarn_change.map(|(shoulder_yarn, sh_start)| {
        format!(
            "Manual 2-feeder yarn change: carrier '{}' carries '{}' in courses {z_start}..={z_end}, is unthreaded at the neckline split pause, and is rethreaded with '{}' for the split shoulder starting at course {sh_start}.",
            secondary_carrier.as_str(),
            secondary_yarn_id,
            shoulder_yarn,
        )
    });
    Ok(note)
}

fn parse_motif_grid(rows: &[String]) -> Result<Vec<Vec<bool>>, Refusal> {
    if rows.is_empty() {
        return Err(invalid("stranded_fair_isle motif_rows must be non-empty"));
    }
    let mut grid = Vec::with_capacity(rows.len());
    let mut width = None;
    for (r_idx, line) in rows.iter().enumerate() {
        let mut row = Vec::with_capacity(line.len());
        for ch in line.chars() {
            match ch {
                '.' | '0' | ' ' => row.push(false),
                '#' | '1' => row.push(true),
                other => {
                    return Err(invalid(format!(
                        "motif row {r_idx} contains invalid symbol '{other}' (expected '.', '0', ' ', '#', or '1')"
                    )));
                }
            }
        }
        if row.is_empty() {
            return Err(invalid(format!("motif row {r_idx} is empty")));
        }
        if let Some(w) = width {
            if row.len() != w {
                return Err(invalid(format!(
                    "motif row {r_idx} has width {}, expected uniform width {w}",
                    row.len()
                )));
            }
        } else {
            width = Some(row.len());
        }
        grid.push(row);
    }
    Ok(grid)
}

fn rebuild_yarn_runs(doc: &mut KnitDoc) {
    #[derive(Default)]
    struct RunAcc {
        start: u32,
        end: u32,
        total_mm: f64,
        cut_tail_mm: Option<f64>,
    }
    let existing_tails: BTreeMap<CarrierId, f64> = doc
        .yarn_runs
        .iter()
        .filter_map(|r| r.cut_tail_mm.map(|t| (r.carrier_id.clone(), t)))
        .collect();
    let est_loop_mm =
        2.2 * doc.gauge.blocked_wale_pitch_mm() + 2.0 * doc.gauge.blocked_course_height_mm();

    let mut accs: BTreeMap<(CarrierId, String), RunAcc> = BTreeMap::new();
    for st in &doc.stitches {
        if st.kind == LoopKind::Slip {
            continue;
        }
        let len = st.yarn_length_mm.unwrap_or(est_loop_mm);
        for cid in &st.carrier_ids {
            let entry = accs
                .entry((cid.clone(), st.yarn_id.clone()))
                .or_insert_with(|| RunAcc {
                    start: st.course,
                    end: st.course,
                    total_mm: 0.0,
                    cut_tail_mm: existing_tails.get(cid).copied(),
                });
            entry.start = entry.start.min(st.course);
            entry.end = entry.end.max(st.course);
            entry.total_mm += len;
        }
    }
    doc.yarn_runs = accs
        .into_iter()
        .enumerate()
        .map(|(i, ((carrier_id, yarn_id), acc))| YarnRun {
            run_id: i as u32,
            carrier_id,
            yarn_id,
            start_course: acc.start,
            end_course: acc.end,
            total_yarn_length_m: acc.total_mm * 0.001,
            cut_tail_mm: acc.cut_tail_mm,
        })
        .collect();
}

/// Verify that every pre-existing explicit pass retains a single uniform carrier set after
/// course-level horizontal striping (preserving short-row and split-shoulder pass schedules).
fn validate_existing_single_carrier_passes(doc: &KnitDoc) -> Result<(), Refusal> {
    let nodes: BTreeMap<u32, &StitchNode> = doc.stitches.iter().map(|s| (s.id, s)).collect();
    for (pass_idx, pass) in doc.passes.iter().enumerate() {
        let Some(first) = pass.stitch_ids.first().and_then(|id| nodes.get(id)) else {
            return Err(invalid(format!("knit pass {pass_idx} is empty or invalid")));
        };
        if pass
            .stitch_ids
            .iter()
            .filter_map(|id| nodes.get(id))
            .any(|node| node.carrier_ids != first.carrier_ids)
        {
            return Err(infeasible(format!(
                "horizontal_stripes would split pre-existing multi-course pass {pass_idx} across two carriers"
            ))
            .repair("keep each explicit KnitPass within a single course before applying horizontal_stripes"));
        }
    }
    Ok(())
}

/// Splice strictly-alternating 2-carrier passes inside `z_start..=z_end` while preserving every
/// pre-existing pass (such as anchored short-row shoulder wedges) outside the colorwork zone.
fn splice_stranded_passes(
    doc: &KnitDoc,
    z_start: u32,
    z_end: u32,
) -> Result<Vec<KnitPass>, Refusal> {
    if let Some(turn) = doc
        .short_row_turns
        .iter()
        .find(|t| t.course >= z_start && t.course <= z_end)
    {
        return Err(infeasible(format!(
            "stranded_fair_isle zone ({z_start}..={z_end}) overlaps short-row turn at course {}",
            turn.course
        ))
        .repair("narrow the colorwork zone so it ends before short-row courses"));
    }
    let nodes: BTreeMap<u32, &StitchNode> = doc.stitches.iter().map(|s| (s.id, s)).collect();
    let mut passes = Vec::with_capacity(doc.passes.len());
    let mut next_dir = doc.passes.first().map_or(CourseDir::Plus, |p| p.direction);
    let mut carrier_next_dir: BTreeMap<Vec<CarrierId>, CourseDir> = BTreeMap::new();
    let mut flipped_tail = false;

    for (pass_idx, pass) in doc.passes.iter().enumerate() {
        let pass_nodes: Vec<&StitchNode> = pass
            .stitch_ids
            .iter()
            .map(|id| {
                nodes.get(id).copied().ok_or_else(|| {
                    invalid(format!(
                        "knit pass {pass_idx} references missing stitch {id}"
                    ))
                })
            })
            .collect::<Result<_, _>>()?;
        if pass_nodes.is_empty() {
            return Err(invalid(format!("knit pass {pass_idx} is empty")));
        }
        let in_zone = pass_nodes
            .iter()
            .filter(|n| n.course >= z_start && n.course <= z_end)
            .count();
        if in_zone > 0 && in_zone < pass_nodes.len() {
            return Err(infeasible(format!(
                "knit pass {pass_idx} crosses the stranded_fair_isle zone boundary ({z_start}..={z_end})"
            ))
            .repair("align texture zone start_course/end_course with complete passes"));
        }
        if in_zone == 0 {
            let course = pass_nodes[0].course;
            let after_zone = course > z_end;
            if after_zone && !flipped_tail && pass.direction != next_dir {
                let has_tail_short_rows = doc.short_row_turns.iter().any(|t| t.course > z_end);
                if has_tail_short_rows {
                    return Err(infeasible(
                        "stranded_fair_isle inserted an odd number of extra carrier passes before a short-row section, reversing carriage entry direction",
                    )
                    .repair(
                        "adjust texture zone start_course/end_course so an even number of two-color courses precede the short-row section",
                    ));
                }
                flipped_tail = true;
            }
            if after_zone && flipped_tail {
                let mut rev_ids = pass.stitch_ids.clone();
                rev_ids.reverse();
                let dir = pass.direction.reversed();
                if let Some(&expected_dir) = carrier_next_dir.get(&pass_nodes[0].carrier_ids)
                    && expected_dir != dir
                {
                    return Err(infeasible(format!(
                        "course {course}: carrier '{}' is parked on the opposite edge (expected {expected_dir:?}, scheduled {dir:?}), which would drag a full-width float across the bed",
                        pass_nodes[0]
                            .carrier_ids
                            .iter()
                            .map(CarrierId::as_str)
                            .collect::<Vec<_>>()
                            .join("+")
                    ))
                    .repair(
                        "use an even number of two-color stranded courses so every carrier returns to its starting edge before single-carrier knitting resumes",
                    ));
                }
                passes.push(KnitPass {
                    direction: dir,
                    stitch_ids: rev_ids,
                });
                carrier_next_dir.insert(pass_nodes[0].carrier_ids.clone(), dir.reversed());
                next_dir = dir.reversed();
            } else {
                if after_zone
                    && let Some(&expected_dir) = carrier_next_dir.get(&pass_nodes[0].carrier_ids)
                    && expected_dir != pass.direction
                {
                    return Err(infeasible(format!(
                        "course {course}: carrier '{}' is parked on the opposite edge (expected {expected_dir:?}, scheduled {:?}), which would drag a full-width float across the bed",
                        pass_nodes[0]
                            .carrier_ids
                            .iter()
                            .map(CarrierId::as_str)
                            .collect::<Vec<_>>()
                            .join("+"),
                        pass.direction
                    ))
                    .repair(
                        "use an even number of two-color stranded courses so every carrier returns to its starting edge before single-carrier knitting resumes",
                    ));
                }
                passes.push(pass.clone());
                carrier_next_dir
                    .insert(pass_nodes[0].carrier_ids.clone(), pass.direction.reversed());
                next_dir = pass.direction.reversed();
            }
            continue;
        }

        let course = pass_nodes[0].course;
        let mut groups: BTreeMap<(Vec<CarrierId>, i64), Vec<&StitchNode>> = BTreeMap::new();
        for &node in &pass_nodes {
            let cam_key = (node.cam_stitch_setting.setting * 1000.0).round() as i64;
            groups
                .entry((node.carrier_ids.clone(), cam_key))
                .or_default()
                .push(node);
        }
        if groups.len() > 2 {
            return Err(infeasible(format!(
                "course {course} has {} distinct carrier/cam groups; stranded pass scheduler supports at most 2 per course",
                groups.len()
            )));
        }
        let mut group_vec: Vec<(Vec<CarrierId>, Vec<&StitchNode>)> = groups
            .into_iter()
            .map(|((carriers, _), list)| (carriers, list))
            .collect();
        if group_vec.len() == 2 {
            let first_matches = carrier_next_dir.get(&group_vec[0].0) == Some(&next_dir);
            let second_matches = carrier_next_dir.get(&group_vec[1].0) == Some(&next_dir);
            if !first_matches && second_matches {
                group_vec.swap(0, 1);
            }
        }
        for (carriers, mut list) in group_vec {
            if let Some(&expected_dir) = carrier_next_dir.get(&carriers)
                && expected_dir != next_dir
            {
                return Err(infeasible(format!(
                    "course {course}: carrier '{}' is parked on the opposite edge (expected {expected_dir:?}, scheduled {next_dir:?}), which would drag a full-width float across the bed",
                    carriers
                        .iter()
                        .map(CarrierId::as_str)
                        .collect::<Vec<_>>()
                        .join("+")
                ))
                .repair(
                    "use an even number of two-color stranded courses so every carrier returns to its starting edge before single-carrier knitting resumes",
                ));
            }
            list.sort_by_key(|n| n.wale);
            if next_dir == CourseDir::Minus {
                list.reverse();
            }
            passes.push(KnitPass {
                direction: next_dir,
                stitch_ids: list.iter().map(|n| n.id).collect(),
            });
            carrier_next_dir.insert(carriers, next_dir.reversed());
            next_dir = next_dir.reversed();
        }
    }
    Ok(passes)
}

/// Build alternating explicit `KnitPass` schedules for colorwork and single-carrier courses.
/// A validated manual-gap upper-branch tail retains each independent carrier's own alternating direction.
fn build_alternating_passes(doc: &KnitDoc) -> Result<Vec<KnitPass>, Refusal> {
    let upper_branches = super::compile::manual_upper_branch_directions(doc)?;
    let shoulder_start = parse_optional_course_meta(doc, "shoulder_start_course")?;
    let mut by_course: BTreeMap<u32, Vec<&StitchNode>> = BTreeMap::new();
    for st in &doc.stitches {
        by_course.entry(st.course).or_default().push(st);
    }
    let mut passes = Vec::new();
    let mut next_dir = CourseDir::Plus;
    // Track the direction and yarn of each carrier on its next pass without empty motion.
    let mut carrier_next_dir: BTreeMap<Vec<CarrierId>, CourseDir> = BTreeMap::new();
    let mut carrier_yarn: BTreeMap<Vec<CarrierId>, String> = BTreeMap::new();

    for (&course, nodes) in &by_course {
        // Group course stitches by (carrier_ids, cam_setting) in deterministic order
        let mut groups: BTreeMap<(Vec<CarrierId>, i64), Vec<&StitchNode>> = BTreeMap::new();
        for &node in nodes {
            let cam_key = (node.cam_stitch_setting.setting * 1000.0).round() as i64;
            groups
                .entry((node.carrier_ids.clone(), cam_key))
                .or_default()
                .push(node);
        }
        if let Some((split, initial_directions)) = upper_branches
            .as_ref()
            .filter(|(split, _)| course >= *split)
        {
            let mut sections = Vec::new();
            let mut seen = BTreeSet::new();
            for ((carriers, _), mut list) in groups {
                if carriers.len() != 1 || !seen.insert(carriers[0].clone()) {
                    return Err(infeasible(format!(
                        "course {course}: each upper branch needs one uniform carrier/cam pass"
                    )));
                }
                let initial = initial_directions
                    .get(&carriers[0])
                    .copied()
                    .ok_or_else(|| {
                        infeasible(format!(
                            "course {course}: upper branch uses an undeclared carrier"
                        ))
                    })?;
                let direction = carrier_next_dir.get(&carriers).copied().unwrap_or(initial);
                if course == *split && direction != initial {
                    return Err(infeasible(format!("course {course}: body colorwork leaves the branch carrier on the wrong starting edge"))
                        .repair("end an even number of two-color body courses before the upper branches"));
                }
                list.sort_by_key(|node| node.wale);
                if list
                    .windows(2)
                    .any(|pair| i64::from(pair[1].wale) - i64::from(pair[0].wale) != 1)
                {
                    return Err(infeasible(format!(
                        "course {course}: each upper branch must remain one contiguous stretch"
                    )));
                }
                if direction == CourseDir::Minus {
                    list.reverse();
                }
                sections.push((carriers, direction, list));
            }
            while !sections.is_empty() {
                let next = sections
                    .iter()
                    .position(|(_, direction, _)| *direction == next_dir)
                    .unwrap_or(0);
                let (carriers, direction, list) = sections.remove(next);
                passes.push(KnitPass {
                    direction,
                    stitch_ids: list.iter().map(|node| node.id).collect(),
                });
                carrier_next_dir.insert(carriers, direction.reversed());
                next_dir = direction.reversed();
            }
            continue;
        }
        if groups.len() > 2 {
            return Err(infeasible(format!(
                "course {course} has {} distinct carrier/cam groups; stranded pass scheduler supports at most 2 per course",
                groups.len()
            )));
        }
        let mut group_vec: Vec<(Vec<CarrierId>, Vec<&StitchNode>)> = groups
            .into_iter()
            .map(|((carriers, _), list)| (carriers, list))
            .collect();

        // A carrier rethreaded with a different yarn after an explicit manual yarn change starts
        // fresh at the new section's entry edge instead of inheriting its previous yarn's side.
        for (carriers, list) in &group_vec {
            if let Some(first) = list.first()
                && carrier_yarn
                    .get(carriers)
                    .is_some_and(|prev| prev != &first.yarn_id)
            {
                carrier_next_dir.remove(carriers);
            }
        }

        // When a course has 2 carriers, pick the carrier already parked on the starting side of `next_dir`
        // to run first, minimizing empty carrier motion passes on flatbed machines!
        if group_vec.len() == 2 {
            let first_matches = carrier_next_dir.get(&group_vec[0].0) == Some(&next_dir);
            let second_matches = carrier_next_dir.get(&group_vec[1].0) == Some(&next_dir);
            if !first_matches && second_matches {
                group_vec.swap(0, 1);
            }
        } else if group_vec.len() == 1
            && shoulder_start.is_some_and(|sh| course >= sh)
            && let Some(&expected_dir) = carrier_next_dir.get(&group_vec[0].0)
        {
            // When one split shoulder ends earlier than the other, the surviving shoulder's
            // carrier continues from its own parked edge without an opposite-edge float.
            next_dir = expected_dir;
        }

        for (carriers, mut list) in group_vec {
            if let Some(&expected_dir) = carrier_next_dir.get(&carriers)
                && expected_dir != next_dir
            {
                return Err(infeasible(format!(
                    "course {course}: carrier '{}' is parked on the opposite edge (expected {expected_dir:?}, scheduled {next_dir:?}), which would drag a full-width float across the bed",
                    carriers
                        .iter()
                        .map(CarrierId::as_str)
                        .collect::<Vec<_>>()
                        .join("+")
                ))
                .repair(
                    "use an even number of two-color stranded courses so every carrier returns to its starting edge before single-carrier knitting resumes",
                ));
            }
            list.sort_by_key(|n| n.wale);
            if next_dir == CourseDir::Minus {
                list.reverse();
            }
            let yarn_id = list[0].yarn_id.clone();
            passes.push(KnitPass {
                direction: next_dir,
                stitch_ids: list.iter().map(|n| n.id).collect(),
            });
            carrier_yarn.insert(carriers.clone(), yarn_id);
            carrier_next_dir.insert(carriers, next_dir.reversed());
            next_dir = next_dir.reversed();
        }
    }
    Ok(passes)
}

/// Re-link same-course `LoopKind::BindOff` parent chains so every terminal bind-off pass
/// consumes its own previous-course loop followed by the immediately preceding stitch in
/// the scheduled pass order (which flips parity when an odd number of two-color courses
/// precede bind-off).
fn relink_bind_off_chains_for_passes(doc: &mut KnitDoc) {
    let id_to_idx: BTreeMap<u32, usize> = doc
        .stitches
        .iter()
        .enumerate()
        .map(|(idx, st)| (st.id, idx))
        .collect();
    for pass in &doc.passes {
        if pass.stitch_ids.is_empty() {
            continue;
        }
        let all_bind_off = pass.stitch_ids.iter().all(|id| {
            id_to_idx
                .get(id)
                .is_some_and(|&idx| doc.stitches[idx].kind == LoopKind::BindOff)
        });
        if !all_bind_off {
            continue;
        }
        let pass_set: BTreeSet<u32> = pass.stitch_ids.iter().copied().collect();
        for (pos, &sid) in pass.stitch_ids.iter().enumerate() {
            let idx = id_to_idx[&sid];
            let st = &mut doc.stitches[idx];
            let mut prev_course_parents: Vec<ParentRef> = st
                .parents
                .iter()
                .copied()
                .filter(|p| !pass_set.contains(&p.stitch_id))
                .collect();
            prev_course_parents.sort_by_key(|p| p.stack_pos);
            for (i, p) in prev_course_parents.iter_mut().enumerate() {
                p.stack_pos = i as u8;
            }
            if pos > 0 {
                prev_course_parents.push(ParentRef {
                    stitch_id: pass.stitch_ids[pos - 1],
                    stack_pos: prev_course_parents.len() as u8,
                });
            }
            st.parents = prev_course_parents;
        }
    }
}

fn measure_course_floats(
    doc: &KnitDoc,
    profile: &MachineProfile,
    effective_pitch_mm: f64,
    explicit_cap: Option<u32>,
    max_float_stitches: &mut u32,
    max_float_mm: &mut f64,
    warnings: &mut Vec<TextureFloatWarning>,
) {
    let mut by_course_carrier: BTreeMap<(u32, CarrierId), Vec<i32>> = BTreeMap::new();
    for st in &doc.stitches {
        if st.kind == LoopKind::Slip {
            continue;
        }
        for cid in &st.carrier_ids {
            by_course_carrier
                .entry((st.course, cid.clone()))
                .or_default()
                .push(st.wale);
        }
    }
    for ((course, carrier_id), mut wales) in by_course_carrier {
        wales.sort_unstable();
        for pair in wales.windows(2) {
            let span = (i64::from(pair[1]) - i64::from(pair[0]))
                .unsigned_abs()
                .saturating_sub(1) as u32;
            if span == 0 {
                continue;
            }
            let span_mm = f64::from(span) * effective_pitch_mm;
            *max_float_stitches = (*max_float_stitches).max(span);
            *max_float_mm = (*max_float_mm).max(span_mm);
            let exceeds_child_cap = span_mm > profile.child_float_cap_mm;
            let exceeds_explicit = explicit_cap.is_some_and(|cap| span > cap);
            if exceeds_child_cap || exceeds_explicit {
                warnings.push(TextureFloatWarning {
                    course,
                    carrier_id: carrier_id.clone(),
                    span_stitches: span,
                    span_mm,
                    exceeds_child_cap,
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knit::compile::compile_knit_doc;
    use crate::knit::draft::{ParametricPanelSpec, draft_shaped_panel};
    use crate::knit::ir::GaugeSpec;
    use crate::knit::outline::{OutlinePanelSpec, draft_outline_panel};
    use crate::knit::profile::WearerAgeClass;

    fn base_flat_panel(age: WearerAgeClass, profile: &MachineProfile) -> KnitDoc {
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(1.5),
            relaxed_after_wash: true,
        };
        let spec = ParametricPanelSpec {
            name: "texture_panel".to_string(),
            wearer_age_class: age,
            hem_width_mm: 100.0,
            chest_width_mm: 100.0,
            length_mm: 60.0,
            armhole_depth_mm: 0.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "merino-main".to_string(),
            carrier_id: profile.carrier_ids[0].clone(),
            has_hood_or_neck_drawstring: false,
        };
        draft_shaped_panel(&spec, &gauge, profile).unwrap()
    }

    fn divided_hem_panel(profile: &MachineProfile, crotch_height_mm: f64) -> KnitDoc {
        let gauge = GaugeSpec {
            wales_per_100mm: 10.0,
            courses_per_100mm: 10.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: None,
            relaxed_after_wash: true,
        };
        let spec = OutlinePanelSpec {
            name: "synthetic-divided-hem-texture".to_string(),
            wearer_age_class: WearerAgeClass::InfantUnder3,
            outline_mm: vec![
                [0.0, 0.0],
                [40.0, 0.0],
                [40.0, crotch_height_mm],
                [60.0, crotch_height_mm],
                [60.0, 0.0],
                [100.0, 0.0],
                [100.0, 160.0],
                [0.0, 160.0],
            ],
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "synthetic-main".to_string(),
            carrier_id: profile.carrier_ids[0].clone(),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: None,
        };
        draft_outline_panel(&spec, &gauge, profile).unwrap().doc
    }

    #[test]
    fn body_textures_preserve_both_hems_and_compile_after_either_join_parity() {
        let profile = MachineProfile::hand_knit(4.0);
        for crotch_height in [80.0, 90.0] {
            let base = divided_hem_panel(&profile, crotch_height);
            let join: u32 = base.metadata["hem_join_course"].parse().unwrap();
            let prefix: Vec<_> = base
                .stitches
                .iter()
                .filter(|st| st.course <= join)
                .collect();
            for texture in [
                StitchTexture::Seed,
                StitchTexture::WaffleTuck,
                StitchTexture::LinenSlip,
                StitchTexture::HorizontalStripes {
                    secondary_carrier: CarrierId("6".to_string()),
                    secondary_yarn_id: "synthetic-contrast".to_string(),
                    primary_courses: 2,
                    secondary_courses: 2,
                },
            ] {
                let textured =
                    apply_stitch_texture(&base, &texture, &TextureZone::default(), &profile)
                        .unwrap_or_else(|err| panic!("join {join}, {}: {err}", texture.name()));
                assert!(textured.report.modified_stitches > 0, "{}", texture.name());
                assert!(textured.doc.passes.is_empty());
                assert_eq!(
                    textured
                        .doc
                        .stitches
                        .iter()
                        .filter(|st| st.course <= join)
                        .collect::<Vec<_>>(),
                    prefix,
                    "{} must preserve both hems and their join",
                    texture.name()
                );
                assert!(
                    textured
                        .report
                        .notes
                        .iter()
                        .any(|note| note.contains("preserving both lower hems"))
                );
                let compiled = compile_knit_doc(&textured.doc, &profile, None, None, None)
                    .unwrap_or_else(|err| panic!("join {join}, compile {}: {err}", texture.name()));
                assert!(compiled.vm_report.max_float_mm <= profile.child_float_cap_mm);
                compiled.cert.verify_integrity().unwrap();
            }
        }
    }

    #[test]
    fn divided_hem_textures_refuse_join_mutation_retired_carriers_and_explicit_passes() {
        let profile = MachineProfile::hand_knit(4.0);
        let base = divided_hem_panel(&profile, 80.0);
        let join: u32 = base.metadata["hem_join_course"].parse().unwrap();
        let overlaps_join = TextureZone {
            start_course: Some(join),
            ..TextureZone::default()
        };
        let refusal = apply_stitch_texture(&base, &StitchTexture::Seed, &overlaps_join, &profile)
            .unwrap_err();
        assert!(
            refusal
                .message
                .contains("overlaps the divided hems or their join")
        );

        for key in ["hem_left_carrier", "hem_right_carrier"] {
            let texture = StitchTexture::HorizontalStripes {
                secondary_carrier: CarrierId(base.metadata[key].clone()),
                secondary_yarn_id: "synthetic-main".to_string(),
                primary_courses: 2,
                secondary_courses: 2,
            };
            let refusal = apply_stitch_texture(&base, &texture, &TextureZone::default(), &profile)
                .unwrap_err();
            assert!(refusal.message.contains("fresh secondary carrier"));
        }

        let fair_isle = StitchTexture::StrandedFairIsle {
            secondary_carrier: CarrierId("6".to_string()),
            secondary_yarn_id: "synthetic-contrast".to_string(),
            motif_rows: vec![".#".to_string(), "#.".to_string()],
            tile_wales: true,
            tile_courses: true,
            max_float_stitches: None,
            trap_long_floats: true,
        };
        let body = TextureZone {
            start_course: Some(join + 1),
            ..TextureZone::default()
        };
        let refusal = apply_stitch_texture(&base, &fair_isle, &body, &profile).unwrap_err();
        assert!(refusal.message.contains("explicit carrier passes"));

        let mut incomplete = base;
        incomplete.metadata.remove("hem_right_carrier");
        let refusal =
            apply_stitch_texture(&incomplete, &StitchTexture::Seed, &body, &profile).unwrap_err();
        assert!(
            refusal
                .message
                .contains("both hem carriers must be declared together")
        );
    }

    #[test]
    fn seed_rib2x2_basketweave_waffle_and_linen_all_compile_and_pass_vm() {
        let profile = MachineProfile::hand_knit(4.0);
        let base = base_flat_panel(WearerAgeClass::InfantUnder3, &profile);
        let zone = TextureZone::default();

        for texture in [
            StitchTexture::Garter,
            StitchTexture::Seed,
            StitchTexture::DoubleMoss,
            StitchTexture::Rib1x1,
            StitchTexture::Rib2x2,
            StitchTexture::Basketweave {
                block_wales: 3,
                block_courses: 3,
            },
            StitchTexture::WaffleTuck,
            StitchTexture::LinenSlip,
        ] {
            let res = apply_stitch_texture(&base, &texture, &zone, &profile)
                .unwrap_or_else(|e| panic!("texture {} failed: {}", texture.name(), e.message));
            assert!(
                res.report.modified_stitches > 0,
                "texture {} should modify interior stitches",
                texture.name()
            );
            let compiled = compile_knit_doc(&res.doc, &profile, None, None, None)
                .unwrap_or_else(|e| panic!("compile {} failed: {}", texture.name(), e.message));
            assert!(
                compiled.vm_report.max_float_mm <= profile.child_float_cap_mm,
                "texture {} float {} exceeded infant cap",
                texture.name(),
                compiled.vm_report.max_float_mm
            );
            if matches!(texture, StitchTexture::WaffleTuck) {
                assert_eq!(compiled.vm_report.max_tuck_depth, 1);
                assert_eq!(compiled.vm_report.max_loops_on_hook, 2);
            }
        }
    }

    #[test]
    fn stranded_fair_isle_compiles_for_infant_with_automatic_float_trapping() {
        let profile = MachineProfile::hand_knit(4.0);
        let base = base_flat_panel(WearerAgeClass::InfantUnder3, &profile);
        let zone = TextureZone::default();
        // Motif with a wide 7-stitch single-color block -> 29 mm float without trapping!
        let wide_motif = vec![
            "#.......#.......".to_string(),
            ".#.......#......".to_string(),
        ];

        // 1) Without trapping: warnings report child cap violation AND infant compilation refuses!
        let untrapped = apply_stitch_texture(
            &base,
            &StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId("2".to_string()),
                secondary_yarn_id: "merino-contrast".to_string(),
                motif_rows: wide_motif.clone(),
                tile_wales: true,
                tile_courses: true,
                max_float_stitches: None,
                trap_long_floats: false,
            },
            &zone,
            &profile,
        )
        .unwrap();
        assert!(!untrapped.report.float_warnings.is_empty());
        assert!(untrapped.report.max_float_mm > profile.child_float_cap_mm);
        let err = compile_knit_doc(&untrapped.doc, &profile, None, None, None).unwrap_err();
        assert_eq!(err.code, RefusalCode::MaterialProcessHazard);

        // 2) With automatic float trapping: trapped cells keep every float <= 12 mm AND infant compile passes!
        let trapped = apply_stitch_texture(
            &base,
            &StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId("2".to_string()),
                secondary_yarn_id: "merino-contrast".to_string(),
                motif_rows: wide_motif,
                tile_wales: true,
                tile_courses: true,
                max_float_stitches: None,
                trap_long_floats: true,
            },
            &zone,
            &profile,
        )
        .unwrap();
        assert!(trapped.report.trapped_float_cells > 0);
        assert!(trapped.report.max_float_mm <= profile.child_float_cap_mm);
        assert!(trapped.report.passes_generated > 0);
        let compiled = compile_knit_doc(&trapped.doc, &profile, None, None, None).unwrap();
        assert!(compiled.vm_report.max_float_mm <= profile.child_float_cap_mm);
        assert_eq!(compiled.program.header.carriers.len(), 2);
    }

    #[test]
    fn horizontal_stripes_and_single_bed_refusal_work_cleanly() {
        let single_bed = MachineProfile::brother_kh270_ayab();
        let base_sb = base_flat_panel(WearerAgeClass::Adult, &single_bed);
        // Back-bed texture MUST refuse on single-bed KH-270
        let err = apply_stitch_texture(
            &base_sb,
            &StitchTexture::Rib2x2,
            &TextureZone::default(),
            &single_bed,
        )
        .unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);

        // Horizontal stripes work cleanly with 2 carriers on hand-knit and rebuild yarn_runs
        let hand = MachineProfile::hand_knit(4.0);
        let base_hand = base_flat_panel(WearerAgeClass::Child3To14, &hand);
        let striped = apply_stitch_texture(
            &base_hand,
            &StitchTexture::HorizontalStripes {
                secondary_carrier: CarrierId("2".to_string()),
                secondary_yarn_id: "merino-stripe".to_string(),
                primary_courses: 2,
                secondary_courses: 2,
            },
            &TextureZone::default(),
            &hand,
        )
        .unwrap();
        assert_eq!(striped.doc.yarn_runs.len(), 2);
        compile_knit_doc(&striped.doc, &hand, None, None, None).unwrap();
    }

    #[test]
    fn float_trapping_enforces_limit_one_and_selvedge_adjacent_runs() {
        let profile = MachineProfile::hand_knit(4.0);
        let base = base_flat_panel(WearerAgeClass::Adult, &profile);
        let zone = TextureZone::default();

        // 1) max_float_stitches = 1 with alternating course stagger must never leave a 2-stitch run.
        let lim1 = apply_stitch_texture(
            &base,
            &StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId("2".to_string()),
                secondary_yarn_id: "merino-contrast".to_string(),
                motif_rows: vec!["#.......".to_string(), "#.......".to_string()],
                tile_wales: false,
                tile_courses: true,
                max_float_stitches: Some(1),
                trap_long_floats: true,
            },
            &zone,
            &profile,
        )
        .unwrap();
        assert!(
            lim1.report.max_float_stitches <= 1,
            "lim=1 float trapper left a {}-stitch float",
            lim1.report.max_float_stitches
        );
        assert!(lim1.report.float_warnings.is_empty());
        compile_knit_doc(&lim1.doc, &profile, None, None, None).unwrap();

        // 2) A 6-stitch run ending against the immutable right selvedge with lim=2 must slide left
        //    onto the last mutable stitch instead of leaving a 3-stitch float.
        let lim2 = apply_stitch_texture(
            &base,
            &StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId("2".to_string()),
                secondary_yarn_id: "merino-contrast".to_string(),
                motif_rows: vec!["#..................".to_string()],
                tile_wales: false,
                tile_courses: true,
                max_float_stitches: Some(2),
                trap_long_floats: true,
            },
            &zone,
            &profile,
        )
        .unwrap();
        assert!(
            lim2.report.max_float_stitches <= 2,
            "lim=2 float trapper left a {}-stitch float near selvedge",
            lim2.report.max_float_stitches
        );
        assert!(lim2.report.float_warnings.is_empty());
        compile_knit_doc(&lim2.doc, &profile, None, None, None).unwrap();
    }

    #[test]
    fn colorwork_rejects_carrier_yarn_conflict_and_preserves_short_row_passes() {
        use crate::knit::draft::draft_short_row_neckline_panel;

        let profile = MachineProfile::hand_knit(4.0);
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let spec = ParametricPanelSpec {
            name: "short_row_colorwork_panel".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            hem_width_mm: 220.0,
            chest_width_mm: 220.0,
            length_mm: 160.0,
            armhole_depth_mm: 0.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 70.0,
            neck_depth_mm: 35.0,
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let mut doc = draft_short_row_neckline_panel(&spec, &gauge, &profile, 2).unwrap();
        doc.metadata
            .insert("qualification_sha256".to_string(), "a".repeat(64));
        let shoulder_start: u32 = doc.metadata["shoulder_start_course"].parse().unwrap();
        assert!(!doc.short_row_turns.is_empty());
        assert!(!doc.passes.is_empty());

        // Carrier "2" is already bound to "merino-200tex" on the right shoulder, so reusing "2"
        // with a different contrast yarn must refuse fail-closed.
        let conflict = apply_stitch_texture(
            &doc,
            &StitchTexture::HorizontalStripes {
                secondary_carrier: CarrierId("2".to_string()),
                secondary_yarn_id: "merino-contrast".to_string(),
                primary_courses: 2,
                secondary_courses: 2,
            },
            &TextureZone {
                start_course: Some(1),
                end_course: Some(shoulder_start - 1),
                ..TextureZone::default()
            },
            &profile,
        )
        .unwrap_err();
        assert_eq!(conflict.code, RefusalCode::MachineStateInfeasible);
        assert!(conflict.message.contains("already bound to yarn"));

        // Using unused carrier "3" for HorizontalStripes below shoulder_start preserves all
        // short-row passes verbatim, clears stale qualification_sha256, and compiles cleanly.
        let striped = apply_stitch_texture(
            &doc,
            &StitchTexture::HorizontalStripes {
                secondary_carrier: CarrierId("3".to_string()),
                secondary_yarn_id: "merino-contrast".to_string(),
                primary_courses: 2,
                secondary_courses: 2,
            },
            &TextureZone {
                start_course: Some(1),
                end_course: Some(shoulder_start - 1),
                ..TextureZone::default()
            },
            &profile,
        )
        .unwrap();
        assert_eq!(striped.doc.passes, doc.passes);
        assert!(!striped.doc.metadata.contains_key("qualification_sha256"));
        compile_knit_doc(&striped.doc, &profile, None, None, None).unwrap();

        // Using unused carrier "3" for StrandedFairIsle over an EVEN number of body courses
        // splices 2-carrier body passes while preserving all short-row shoulder turns/passes.
        let even_end = if (shoulder_start - 1).is_multiple_of(2) {
            shoulder_start - 1
        } else {
            shoulder_start - 2
        };
        let fair_isle = apply_stitch_texture(
            &doc,
            &StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId("3".to_string()),
                secondary_yarn_id: "merino-contrast".to_string(),
                motif_rows: vec!["#.#.".to_string(), ".#.#".to_string()],
                tile_wales: true,
                tile_courses: true,
                max_float_stitches: Some(2),
                trap_long_floats: true,
            },
            &TextureZone {
                start_course: Some(1),
                end_course: Some(even_end),
                ..TextureZone::default()
            },
            &profile,
        )
        .unwrap();
        assert_eq!(fair_isle.doc.short_row_turns, doc.short_row_turns);
        assert!(!fair_isle.doc.metadata.contains_key("qualification_sha256"));
        compile_knit_doc(&fair_isle.doc, &profile, None, None, None).unwrap();

        // An ODD number of two-color courses before the short-row section refuses cleanly instead
        // of corrupting short-row entry direction.
        let odd_end = even_end - 1;
        let odd_err = apply_stitch_texture(
            &doc,
            &StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId("3".to_string()),
                secondary_yarn_id: "merino-contrast".to_string(),
                motif_rows: vec!["#.#.".to_string(), ".#.#".to_string()],
                tile_wales: true,
                tile_courses: true,
                max_float_stitches: Some(2),
                trap_long_floats: true,
            },
            &TextureZone {
                start_course: Some(1),
                end_course: Some(odd_end),
                ..TextureZone::default()
            },
            &profile,
        )
        .unwrap_err();
        assert_eq!(odd_err.code, RefusalCode::MachineStateInfeasible);
        assert!(odd_err.message.contains("odd number"));
    }

    #[test]
    fn odd_length_stranded_fair_isle_adjusts_default_zone_and_refuses_explicit_odd_zone() {
        let profile = MachineProfile::hand_knit(4.0);
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(1.6),
            relaxed_after_wash: true,
        };
        let spec = ParametricPanelSpec {
            name: "odd_course_fair_isle".to_string(),
            wearer_age_class: WearerAgeClass::InfantUnder3,
            hem_width_mm: 100.0,
            chest_width_mm: 100.0,
            length_mm: 50.0, // 16 total courses => 15 interior body courses (odd!)
            armhole_depth_mm: 0.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 0,
            cam_setting: 4.0,
            yarn_id: "merino-cream".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let doc = draft_shaped_panel(&spec, &gauge, &profile).unwrap();
        let fair_isle = StitchTexture::StrandedFairIsle {
            secondary_carrier: CarrierId("2".to_string()),
            secondary_yarn_id: "merino-navy".to_string(),
            motif_rows: vec![
                "#.......#.......".to_string(),
                ".#.......#......".to_string(),
            ],
            tile_wales: true,
            tile_courses: true,
            max_float_stitches: None,
            trap_long_floats: true,
        };
        // Default zone transparently trims to an even 14-course span so carrier "1" returns
        // cleanly to the bind-off starting edge with zero cross-bed float and passes infant VM.
        let res =
            apply_stitch_texture(&doc, &fair_isle, &TextureZone::default(), &profile).unwrap();
        assert!(res.report.trapped_float_cells > 0);
        assert!(res.report.max_float_mm <= 12.0);
        assert!(
            res.report
                .notes
                .iter()
                .any(|n| n.contains("adjusted end_course"))
        );
        compile_knit_doc(&res.doc, &profile, None, None, None).unwrap();

        // Explicit odd two-color zone refuses fail-closed rather than dragging a full-width float.
        let err = apply_stitch_texture(
            &doc,
            &fair_isle,
            &TextureZone {
                start_course: Some(1),
                end_course: Some(15),
                ..TextureZone::default()
            },
            &profile,
        )
        .unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
        assert!(err.message.contains("opposite edge"));
    }

    #[test]
    fn stitch_texture_serde_uses_canonical_rib_names_and_accepts_legacy_aliases() {
        assert_eq!(
            serde_json::to_string(&StitchTexture::Rib1x1).unwrap(),
            r#"{"kind":"rib_1x1"}"#
        );
        assert_eq!(
            serde_json::to_string(&StitchTexture::Rib2x2).unwrap(),
            r#"{"kind":"rib_2x2"}"#
        );
        assert_eq!(
            serde_json::from_str::<StitchTexture>(r#"{"kind":"rib_1x1"}"#).unwrap(),
            StitchTexture::Rib1x1
        );
        assert_eq!(
            serde_json::from_str::<StitchTexture>(r#"{"kind":"rib_2x2"}"#).unwrap(),
            StitchTexture::Rib2x2
        );
        assert_eq!(
            serde_json::from_str::<StitchTexture>(r#"{"kind":"rib1x1"}"#).unwrap(),
            StitchTexture::Rib1x1
        );
        assert_eq!(
            serde_json::from_str::<StitchTexture>(r#"{"kind":"rib2x2"}"#).unwrap(),
            StitchTexture::Rib2x2
        );
    }

    #[test]
    fn default_stranded_zone_counts_actual_two_color_courses_on_tapered_sleeve_cap() {
        use super::super::outline::{OutlinePanelSpec, draft_outline_panel_with_texture};
        let right = [
            [52.0, 0.0],
            [95.0, 169.0],
            [91.0, 187.0],
            [72.0, 201.0],
            [53.0, 221.0],
            [33.0, 239.0],
            [15.0, 250.0],
        ];
        let mut outline = right.to_vec();
        for &[x, y] in right.iter().rev() {
            outline.push([-x, y]);
        }
        for (profile, primary, secondary) in [
            (MachineProfile::kniterate_7e(), "1", "6"),
            (MachineProfile::brother_kh930_ayab(), "A", "B"),
        ] {
            let gauge = GaugeSpec {
                wales_per_100mm: 22.0,
                courses_per_100mm: 30.0,
                needle_pitch_mm: profile.needle_pitch_mm,
                yarn_tex: Some(200.0),
                thickness_mm: Some(2.0),
                relaxed_after_wash: false,
            };
            let spec = OutlinePanelSpec {
                name: "sleeve_with_cap".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                outline_mm: outline.clone(),
                rib_hem_courses: 0,
                cam_setting: 7.0,
                yarn_id: "merino-200tex".to_string(),
                carrier_id: CarrierId(primary.to_string()),
                has_hood_or_neck_drawstring: false,
                tolerance_mm: None,
            };
            let fair_isle = StitchTexture::StrandedFairIsle {
                secondary_carrier: CarrierId(secondary.to_string()),
                secondary_yarn_id: "merino-contrast".to_string(),
                motif_rows: vec!["#.......".to_string(), "#.......".to_string()],
                tile_wales: true,
                tile_courses: true,
                max_float_stitches: None,
                trap_long_floats: true,
            };
            // On the narrow top cap course (course 74), none of the 6 interior wales hit column 0
            // mod 8, so only courses 1..=73 (73 = odd) are two-color. The default zone must count
            // actual two-color courses and trim to 72 so both carriers return cleanly before
            // single-carrier courses 73..=75.
            let drafted =
                draft_outline_panel_with_texture(&spec, &gauge, &profile, Some(&fair_isle), None)
                    .unwrap();
            let report = drafted.texture_report.as_ref().unwrap();
            assert!(report.modified_stitches > 0);
            assert!(
                report
                    .notes
                    .iter()
                    .any(|n| n.contains("adjusted end_course")),
                "expected even two-color parity adjustment note, got {:?}",
                report.notes
            );
            let mut test_profile = profile.clone();
            test_profile.requires_calibration_swatch = false;
            compile_knit_doc(&drafted.doc, &test_profile, None, None, None).unwrap();
        }
    }

    #[test]
    fn apply_stitch_texture_refuses_malformed_shoulder_and_held_neck_metadata() {
        let profile = MachineProfile::hand_knit(4.0);
        let gauge = GaugeSpec {
            wales_per_100mm: 20.0,
            courses_per_100mm: 28.0,
            needle_pitch_mm: profile.needle_pitch_mm,
            yarn_tex: Some(200.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let panel = super::super::draft::ParametricPanelSpec {
            name: "meta_guard".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            hem_width_mm: 180.0,
            chest_width_mm: 180.0,
            length_mm: 140.0,
            armhole_depth_mm: 50.0,
            armhole_inset_total_mm: 16.0,
            neck_width_mm: 60.0,
            neck_depth_mm: 30.0,
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "merino-main".to_string(),
            carrier_id: CarrierId("1".into()),
            has_hood_or_neck_drawstring: false,
        };
        let base = super::super::draft::draft_short_row_neckline_panel(&panel, &gauge, &profile, 0)
            .unwrap();
        assert!(base.metadata.contains_key("shoulder_start_course"));
        assert!(base.metadata.contains_key("held_neck_stitch_ids"));

        for (key, bad_val, expected) in [
            (
                "shoulder_start_course",
                "not-a-course",
                "invalid shoulder_start_course metadata",
            ),
            (
                "held_neck_stitch_ids",
                "",
                "invalid held_neck_stitch_ids metadata",
            ),
            (
                "held_neck_stitch_ids",
                "1,bad,3",
                "invalid held_neck_stitch_ids metadata",
            ),
            (
                "held_neck_stitch_ids",
                "12,12",
                "duplicate stitch id 12 in held_neck_stitch_ids metadata",
            ),
        ] {
            let mut mutated = base.clone();
            mutated
                .metadata
                .insert(key.to_string(), bad_val.to_string());
            let err = apply_stitch_texture(
                &mutated,
                &StitchTexture::Seed,
                &TextureZone::default(),
                &profile,
            )
            .unwrap_err();
            assert_eq!(
                err.code,
                RefusalCode::InvalidDocument,
                "{key}={bad_val}: {err}"
            );
            assert!(
                err.message.contains(expected),
                "{key}={bad_val}: expected '{expected}' in '{err}'"
            );
        }
    }
}
