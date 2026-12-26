//! Drape metrics and flags (spec 04 §6): what the simulator is the authority for — seam closure, ring
//! strain at girth landmarks, penetration and slip per piece, hems and balance, bands, settledness —
//! with the reference's exact flag texts and its split into gating and advisory flags.
//!
//! Port of the reference's `metrics()` in its arithmetic order (sequential means over frames, pairwise
//! means over vertices, numpy percentiles and medians, Python rounding and float repr in the texts).

use ftx_core::Vec3;
use ftx_core::np::{pairwise_sum, percentile};
use ftx_core::py::{fixed, repr_f64, round};
use ftx_pattern::Pattern;
use serde_json::{Map, Value, json};

use crate::garment::GarmentMesh;
use crate::nearest::NearestTree;
use crate::start::{MM, edge_strain, face_edges};

/// Frames averaged for the final shape (collision jitter).
pub const AVG_FRAMES: usize = 15;

/// Fewest frames the metrics can judge: settledness compares the mean of the last w frames with the
/// mean of the w before the previous w, w ≥ 2.
pub const MIN_FRAMES: usize = 6;
/// Median corner drop (mm, negative is down) past which a torso piece counts as having slid (spec 04 §6, F6).
const SLIDE_LIMIT_MM: f64 = -20.0;

/// What the metrics read besides the mesh.
pub struct MetricsInput<'a> {
    /// The pattern (instances' edges, placements and roles).
    pub pattern: &'a Pattern,
    /// The baked frames (sew then drape), metres.
    pub seq: &'a [Vec<Vec3>],
    /// Admitted positions before the first step, metres.
    pub start: &'a [Vec3],
    /// Positions at the end of zero-gravity sewing, metres (the start with zero sewing steps).
    pub after_sew: &'a [Vec3],
    /// The wrapped start (the drafted level in 3D).
    pub wrapped: &'a [Vec3],
    /// The true body.
    pub body: &'a NearestTree,
    /// Piece-y of a landmark's level for an instance: `landmark_h(part, landmark) −
    /// landmark_h(part, y0_landmark) + y0` (the reference's `_level_y`).
    pub level_y: &'a dyn Fn(&str, &str) -> Option<f64>,
    /// The fit spec (`points` with `kind`, `instances`, `landmark`, `dy`).
    pub fit_spec: &'a Value,
    /// Mesh spacing (mm).
    pub spacing: f64,
    /// Arm abduction of the pose (degrees, for the ride-up text).
    pub arm_deg: f64,
    /// Exact independent arm angles, overriding the common angle in pose-dependent text.
    pub arm_pose: Option<ftx_body::drape::ArmPose>,
}

fn norm(d: Vec3) -> f64 {
    (d.x * d.x + d.y * d.y + d.z * d.z).sqrt()
}

/// numpy `mean` of a 1-D array (pairwise sum / n); 0 on an empty slice.
fn mean(v: &[f64]) -> f64 {
    if v.is_empty() {
        0.0
    } else {
        pairwise_sum(v) / v.len() as f64
    }
}

/// numpy `median` (the mean of the two middle values for an even count); 0 on an empty slice.
fn median(v: &[f64]) -> f64 {
    let n = v.len();
    if n == 0 {
        return 0.0;
    }
    let mut s = v.to_vec();
    s.sort_by(f64::total_cmp);
    if n % 2 == 1 {
        s[n / 2]
    } else {
        (s[n / 2 - 1] + s[n / 2]) / 2.0
    }
}

/// numpy `mean(frames, axis=0)`: frames added in order, then divided.
fn frame_mean(frames: &[Vec<Vec3>]) -> Vec<Vec3> {
    let mut acc = frames[0].clone();
    for f in &frames[1..] {
        for (a, b) in acc.iter_mut().zip(f) {
            *a += *b;
        }
    }
    let n = frames.len() as f64;
    acc.into_iter().map(|p| p / n).collect()
}

fn fraction(flags: impl Iterator<Item = bool>) -> f64 {
    let v: Vec<f64> = flags.map(|b| if b { 1.0 } else { 0.0 }).collect();
    mean(&v)
}

/// Largest share of drifting vertices of a settled garment.
const SETTLED_DRIFT_FRACTION: f64 = 0.02;

/// The window length `w` in frames, and each vertex's drift (metres per frame) between the mean of the last `w`
/// frames and the mean of the `w` before the previous `w`. Needs [`MIN_FRAMES`] frames.
fn window_drift(seq: &[Vec<Vec3>]) -> (usize, Vec<f64>) {
    let n = seq.len();
    let w = (n / 6).clamp(2, 10);
    let late = frame_mean(&seq[n - w..]);
    let early = frame_mean(&seq[n - 3 * w..n - 2 * w]);
    let drift = late
        .iter()
        .zip(&early)
        .map(|(a, b)| norm(*a - *b) / (2 * w) as f64)
        .collect();
    (w, drift)
}

/// Share of the vertices that drift more than 0.1 mm per frame, to three decimals.
fn drift_fraction(drift: &[f64]) -> f64 {
    round(fraction(drift.iter().map(|&d| d > 0.0001)), 3)
}

/// The report's `settled` for these frames; `false` while there are too few to judge.
pub(crate) fn drift_settled(seq: &[Vec<Vec3>]) -> bool {
    seq.len() >= MIN_FRAMES && drift_fraction(&window_drift(seq).1) <= SETTLED_DRIFT_FRACTION
}

/// The report (`sim_report.json`'s metric fields, flags, gating and tightness gating).
///
/// # Panics
/// When `seq` has fewer than [`MIN_FRAMES`] frames or a position array does not cover the mesh.
#[must_use]
#[allow(clippy::too_many_lines)] // one pass, in the reference's order
pub fn metrics(mesh: &GarmentMesh, input: &MetricsInput) -> Value {
    let seq = input.seq;
    assert!(
        seq.len() >= MIN_FRAMES,
        "metrics requires at least {MIN_FRAMES} frames (got {})",
        seq.len()
    );
    let co = frame_mean(&seq[seq.len().saturating_sub(AVG_FRAMES)..]);
    let rest2d = &mesh.verts2d;
    let edges = face_edges(&mesh.faces);
    let strain = edge_strain(&co, rest2d, &edges);
    let (mut flags, mut gating, mut tightness): (Vec<String>, Vec<String>, Vec<String>) =
        (Vec::new(), Vec::new(), Vec::new());

    // Seams.
    let mut seams = Map::new();
    for s in &mesh.seams {
        let gap = |x: &[Vec3]| -> f64 {
            s.pairs.iter().map(|&(a, b)| norm(x[a] - x[b])).fold(
                if s.pairs.is_empty() {
                    0.0
                } else {
                    f64::NEG_INFINITY
                },
                f64::max,
            )
        };
        let side_e: Vec<(usize, usize)> = s
            .side_a
            .windows(2)
            .chain(s.side_b.windows(2))
            .map(|w| (w[0], w[1]))
            .collect();
        let st = if side_e.is_empty() {
            vec![0.0]
        } else {
            edge_strain(&co, rest2d, &side_e)
        };
        let gap_final = round(gap(&co) / MM, 2);
        let smin = st.iter().copied().fold(f64::INFINITY, f64::min);
        let smax = st.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        if gap_final > 5.0 {
            flags.push(format!(
                "seam {} did not close ({} mm): check its placement and lengths",
                s.id,
                repr_f64(gap_final)
            ));
            gating.push(flags.last().cloned().unwrap_or_default());
        }
        let abs: Vec<f64> = st.iter().map(|v| v.abs()).collect();
        let p90 = percentile(&abs, 90.0);
        let gathered = (s.ratio - 1.0).abs() > 0.15;
        if p90 > 0.08 && !gathered {
            flags.push(format!(
                "seam {} is distorted in the drape (p90 {} %): if its seam walk passes, this is crowding or \
                 pull at that seam (look at the stills), not a length mismatch",
                s.id,
                fixed(p90 * 100.0, 0)
            ));
        }
        seams.insert(
            s.id.clone(),
            json!({
                "gap_after_sew_mm": round(gap(input.after_sew) / MM, 2),
                "gap_final_mm": gap_final,
                "seam_strain_pct": [round(smin * 100.0, 2), round(smax * 100.0, 2)],
                "seam_strain_p90_pct": round(p90 * 100.0, 2),
                "gathered": gathered,
            }),
        );
    }

    // Landmarks: ring strain at girth points.
    let range_of = |id: &str| -> Option<(usize, usize)> {
        mesh.instances
            .iter()
            .position(|x| x == id)
            .map(|k| mesh.inst_range[k])
    };
    let mut landmarks = Map::new();
    let empty = Vec::new();
    for p in input.fit_spec["points"].as_array().unwrap_or(&empty) {
        if p["kind"].as_str() != Some("girth") {
            continue;
        }
        let mut sel = Vec::new();
        let mut reasons = Vec::new();
        let mut missing_instances = Vec::new();
        let instances = p["instances"].as_array();
        if instances.is_none_or(Vec::is_empty) {
            reasons.push("instances must be a nonempty list".to_string());
        }
        let landmark = p["landmark"].as_str().filter(|s| !s.trim().is_empty());
        if landmark.is_none() {
            reasons.push("landmark must be a nonempty string".to_string());
        }
        let dy = match p.get("dy") {
            None => Some(0.0),
            Some(value) => value.as_f64().filter(|n| n.is_finite()),
        };
        if dy.is_none() {
            reasons.push("dy must be a finite number".to_string());
        }
        let mut seen = std::collections::BTreeSet::new();
        for (index, iid) in instances.unwrap_or(&empty).iter().enumerate() {
            let Some(iid) = iid.as_str().filter(|s| !s.trim().is_empty()) else {
                reasons.push(format!("instances[{index}] must be a nonempty string"));
                continue;
            };
            if !seen.insert(iid) {
                reasons.push(format!("duplicate contributor {iid}"));
                continue;
            }
            let Some((lo, hi)) = range_of(iid) else {
                reasons.push(format!("{iid}: instance is absent from the simulated mesh"));
                missing_instances.push(iid.to_string());
                continue;
            };
            let (Some(landmark), Some(dy)) = (landmark, dy) else {
                missing_instances.push(iid.to_string());
                continue;
            };
            let Some(level) = (input.level_y)(iid, landmark).filter(|n| n.is_finite()) else {
                reasons.push(format!(
                    "{iid}: landmark level is unavailable or non-finite"
                ));
                missing_instances.push(iid.to_string());
                continue;
            };
            let y = level + dy;
            if !y.is_finite() {
                reasons.push(format!("{iid}: landmark level plus dy is non-finite"));
                missing_instances.push(iid.to_string());
                continue;
            }
            let before = sel.len();
            for &(i, j) in &edges {
                if (lo..hi).contains(&i) && (lo..hi).contains(&j) {
                    let d = rest2d[j] - rest2d[i];
                    if ((rest2d[i].y + rest2d[j].y) / 2.0 - y).abs() < input.spacing
                        && d.y.abs() < 0.6 * d.x.abs()
                    {
                        sel.push((i, j));
                    }
                }
            }
            if sel.len() == before {
                reasons.push(format!(
                    "{iid}: no qualifying mesh edges at the requested level"
                ));
                missing_instances.push(iid.to_string());
            }
        }
        if !reasons.is_empty() {
            let id = p["id"].as_str().unwrap_or("");
            let flag = format!("{id}: girth is UNMEASURABLE: {}", reasons.join("; "));
            flags.push(flag.clone());
            gating.push(flag);
            landmarks.insert(
                id.to_string(),
                json!({
                    "reading": "UNMEASURABLE",
                    "status": "UNMEASURABLE",
                    "reasons": reasons,
                    "missing_instances": missing_instances,
                }),
            );
            continue;
        }
        let st = edge_strain(&co, rest2d, &sel);
        let mut verts: Vec<usize> = sel.iter().flat_map(|&(a, b)| [a, b]).collect();
        verts.sort_unstable();
        verts.dedup();
        let sd: Vec<f64> = verts
            .iter()
            .map(|&v| input.body.signed_distance(co[v]))
            .collect();
        let z_now: Vec<f64> = verts.iter().map(|&v| co[v].z).collect();
        let z_start: Vec<f64> = verts.iter().map(|&v| input.start[v].z).collect();
        let mean_pct = round(mean(&st) * 100.0, 2);
        let max_pct = round(
            st.iter().copied().fold(f64::NEG_INFINITY, f64::max) * 100.0,
            2,
        );
        let p90_pct = round(percentile(&st, 90.0) * 100.0, 2);
        let contact = round(fraction(sd.iter().map(|&d| d < 0.003)), 3);
        let reading = if mean_pct > 1.0 || p90_pct > 3.0 {
            "TIGHT"
        } else if contact > 0.6 {
            "SNUG"
        } else {
            "EASY"
        };
        let id = p["id"].as_str().unwrap_or("");
        if reading == "TIGHT" {
            flags.push(format!(
                "{id}: fabric stretched around the body (mean {} %, p90 {} %)",
                repr_f64(mean_pct),
                repr_f64(p90_pct)
            ));
            if mean_pct > 2.0 {
                let f = flags.last().cloned().unwrap_or_default();
                gating.push(f.clone());
                tightness.push(f);
            }
        }
        landmarks.insert(
            id.to_string(),
            json!({
                "ring_strain_mean_pct": mean_pct,
                "ring_strain_max_pct": max_pct,
                "ring_strain_p90_pct": p90_pct,
                "contact_frac": contact,
                "clearance_mean_mm": round(mean(&sd) / MM, 1),
                "ring_shift_mm": round((mean(&z_now) - mean(&z_start)) / MM, 1),
                "reading": reading,
            }),
        );
    }

    // Pieces: contact, penetration against the true body, slip of the corners.
    let raw = input.pattern.raw();
    let piece_def = |id: &str| {
        input
            .pattern
            .instance(id)
            .map_or(&Value::Null, |i| &raw["pieces"][i.piece_index])
    };
    let sd_all: Vec<f64> = co.iter().map(|&p| input.body.signed_distance(p)).collect();
    // Pieces hanging from a gathered seam with a declared band of pleats (spec 04 §5.4, native extension).
    let banded = crate::start::pleat_band_instances(mesh);
    let mut pieces = Map::new();
    for (k, id) in mesh.instances.iter().enumerate() {
        let (lo, hi) = mesh.inst_range[k];
        let sd = &sd_all[lo..hi];
        let drift: Vec<f64> = input
            .pattern
            .instance(id)
            .map(|inst| {
                inst.verts
                    .iter()
                    .filter_map(|(vid, _)| mesh.corner.get(&(id.clone(), vid.to_string())))
                    .map(|&g| (co[g].z - input.after_sew[g].z) / MM)
                    .collect()
            })
            .unwrap_or_default();
        let pen = round(
            0.0f64.max(-sd.iter().copied().fold(f64::INFINITY, f64::min)) / MM,
            1,
        );
        let med = if drift.is_empty() {
            0.0
        } else {
            median(&drift)
        };
        if pen > 3.0 {
            flags.push(format!("{id} passes {} mm into the body", repr_f64(pen)));
            gating.push(flags.last().cloned().unwrap_or_default());
        }
        if piece_def(id)["placement"]["part"].as_str() == Some("torso")
            && !drift.is_empty()
            && med < SLIDE_LIMIT_MM
        {
            // A piece below a banded seam comes down as its pleats close while the seam stays where it
            // was sewn. Its median corner then passes the reference's limit although nothing slid, so for
            // such a piece the least-dropped corner decides: if that one is held, the drop is reported
            // and does not gate. Every other piece keeps the reference's rule and text.
            let held = drift.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            if banded.binary_search(&k).is_ok() && held >= SLIDE_LIMIT_MM {
                flags.push(format!(
                    "{id} came down {} mm after gravity as the band of pleats below its gathered seam \
                     closed; its least-moved corner stayed within {} mm, so it is held and did not slide",
                    fixed(med.abs(), 0),
                    fixed(held.abs(), 0)
                ));
            } else {
                flags.push(format!(
                    "{id} slid {} mm down after gravity: nothing is holding it up (too big at the \
                     shoulders/waist?)",
                    fixed(med.abs(), 0)
                ));
                gating.push(flags.last().cloned().unwrap_or_default());
            }
        }
        pieces.insert(
            id.clone(),
            json!({
                "contact_frac": round(fraction(sd.iter().map(|&d| d < 0.003)), 3),
                "penetration_max_mm": pen,
                "corner_drop_median_mm": round(med, 1),
            }),
        );
    }

    // Hems: final height against the drafted level.
    let (mut hems, mut rise, mut torso_rise) =
        (Map::new(), Vec::<(String, f64)>::new(), Vec::new());
    for id in &mesh.instances {
        let Some(inst) = input.pattern.instance(id) else {
            continue;
        };
        for e in &inst.edges {
            if e.id.split('.').next() != Some("hem") {
                continue;
            }
            let Some(idx) = mesh.index.get(&(id.clone(), e.id.clone())) else {
                continue;
            };
            if idx.is_empty() {
                continue;
            }
            let z = mean(&idx.iter().map(|&i| co[i].z).collect::<Vec<_>>()) / MM;
            let w = mean(&idx.iter().map(|&i| input.wrapped[i].z).collect::<Vec<_>>()) / MM;
            let key = format!("{id}/{}", e.id);
            hems.insert(key.clone(), json!(round(z, 1)));
            let r = round(z - w, 1);
            rise.push((key, r));
            if piece_def(id)["placement"]["part"].as_str() == Some("torso") {
                torso_rise.push(r);
            }
        }
    }

    // Bands: elastic casings and cuffs.
    let mut bands = Map::new();
    for (k, id) in mesh.instances.iter().enumerate() {
        let role = piece_def(id)["role"].as_str().unwrap_or("");
        if role != "waistband" && role != "cuff" {
            continue;
        }
        let (lo, hi) = mesh.inst_range[k];
        if lo == hi {
            continue;
        }
        let now = mean(&co[lo..hi].iter().map(|p| p.z).collect::<Vec<_>>());
        let was = mean(
            &input.wrapped[lo..hi]
                .iter()
                .map(|p| p.z)
                .collect::<Vec<_>>(),
        );
        let shift = (now - was) / MM;
        bands.insert(
            id.clone(),
            json!({"role": role, "shift_mm": round(shift, 1)}),
        );
        if role == "waistband" && shift < -25.0 {
            flags.push(format!(
                "{id} ended {} mm below the waist: something drags it down (compare the crotch and rise rows \
                 of the validation table; look at the stills)",
                fixed(shift.abs(), 0)
            ));
        } else if role == "cuff" && shift.abs() > 25.0 {
            flags.push(format!(
                "{id} sits {} mm {} its drafted level: {}",
                fixed(shift.abs(), 0),
                if shift < 0.0 { "below" } else { "above" },
                if shift < 0.0 {
                    "its ease lets it slide down the leg, so the blousing is lost (snug the cuff or shorten \
                     the leg)"
                } else {
                    "the leg is too short to reach it"
                }
            ));
        }
    }

    let mut report = Map::new();
    let fr: Vec<f64> = rise
        .iter()
        .filter(|(k, _)| k.starts_with("front"))
        .map(|r| r.1)
        .collect();
    let bk: Vec<f64> = rise
        .iter()
        .filter(|(k, _)| k.starts_with("back"))
        .map(|r| r.1)
        .collect();
    if !fr.is_empty() && !bk.is_empty() {
        let balance = round(mean(&fr) - mean(&bk), 1);
        report.insert("hem_balance_mm".into(), json!(balance));
        if balance.abs() > 10.0 {
            let (hi, lo) = if balance > 0.0 {
                ("front", "back")
            } else {
                ("back", "front")
            };
            flags.push(format!(
                "hem out of balance: the {hi} hangs {} mm higher than the {lo} (a protruding belly lifts the \
                 front: add front length)",
                fixed(balance.abs(), 0)
            ));
        }
    }
    let lost = rise.iter().filter(|(_, v)| v.abs() > 150.0).count();
    if lost > 0 {
        report.insert("verdict".into(), json!("LOST"));
        let f = format!(
            "the garment did not stay on the body ({lost} hems moved > 150 mm): usually a girth with negative \
             ease (it is squeezed off, see the validation table) or seams that cannot close; every other sim \
             number is meaningless until this is fixed"
        );
        flags.insert(0, f.clone());
        gating.insert(0, f);
    } else if !torso_rise.is_empty() && mean(&torso_rise) > 25.0 {
        let arms = input.arm_pose.map_or_else(
            || format!("arms at {}°", fixed(input.arm_deg, 0)),
            |arms| {
                format!(
                    "left arm at {}° and right arm at {}°",
                    fixed(arms.left_abduction_deg, 0),
                    fixed(arms.right_abduction_deg, 0),
                )
            },
        );
        let mm = fixed(mean(&torso_rise), 0);
        // F10 also fires on skirt hems placed about the torso (spec 04 §6.5).
        flags.push(if mesh.instances.iter().any(|id| piece_def(id)["role"] == "sleeve") {
            format!(
                "the body rides up {mm} mm with {arms} (set-in sleeve pulls the side up; a lower cap or more \
                 underarm room frees the arm)"
            )
        } else {
            format!("mean hem rise from the initial wrap is {mm} mm with {arms}")
        });
    }

    // Settledness: drift of window means, not speed.
    let n = seq.len();
    let (w, drift) = window_drift(seq);
    let steps: Vec<f64> = seq[n - w..]
        .windows(2)
        .flat_map(|f| f[1].iter().zip(&f[0]).map(|(a, b)| norm(*a - *b)))
        .collect();
    let jitter = median(&steps);
    let drift_frac = drift_fraction(&drift);
    let settled = drift_frac <= SETTLED_DRIFT_FRACTION;
    let by_piece: Vec<(String, f64)> = mesh
        .instances
        .iter()
        .zip(&mesh.inst_range)
        .map(|(id, &(lo, hi))| {
            (
                id.clone(),
                round(fraction(drift[lo..hi].iter().map(|&d| d > 0.0001)), 3),
            )
        })
        .collect();
    let p99 = if drift.is_empty() {
        0.0
    } else {
        round(percentile(&drift, 99.0) / MM, 3)
    };
    if !settled {
        let (worst, share) = by_piece
            .iter()
            .fold(None::<&(String, f64)>, |best, x| match best {
                Some(b) if b.1 >= x.1 => Some(b),
                _ => Some(x),
            })
            .map_or(("", 0.0), |(k, v)| (k.as_str(), *v));
        flags.push(format!(
            "not settled ({} % of vertices still drifting > 0.1 mm/frame, most in {worst} ({} %), p99 {} \
             mm/frame): drape numbers are provisional; rerun with more drape frames and compare",
            fixed(drift_frac * 100.0, 0),
            fixed(share * 100.0, 0),
            repr_f64(p99)
        ));
    }

    let (smin, smax, sp95) = if strain.is_empty() {
        (0.0, 0.0, 0.0)
    } else {
        (
            strain.iter().copied().fold(f64::INFINITY, f64::min),
            strain.iter().copied().fold(f64::NEG_INFINITY, f64::max),
            percentile(&strain, 95.0),
        )
    };
    report.insert("seams".into(), Value::Object(seams));
    report.insert("landmarks".into(), Value::Object(landmarks));
    report.insert("pieces".into(), Value::Object(pieces));
    report.insert("flags".into(), json!(flags));
    report.insert("gating".into(), json!(gating));
    report.insert("tightness_gating".into(), json!(tightness));
    report.insert("hem_heights_mm".into(), Value::Object(hems));
    report.insert(
        "hem_rise_mm".into(),
        Value::Object(rise.into_iter().map(|(k, v)| (k, json!(v))).collect()),
    );
    report.insert("bands".into(), Value::Object(bands));
    report.insert("drift_frac".into(), json!(drift_frac));
    report.insert("moving_frac".into(), json!(drift_frac));
    report.insert("jitter_mm_per_frame".into(), json!(round(jitter / MM, 3)));
    report.insert("settled".into(), json!(settled));
    report.insert(
        "drift_by_piece".into(),
        Value::Object(by_piece.into_iter().map(|(k, v)| (k, json!(v))).collect()),
    );
    report.insert("drift_p99_mm_per_frame".into(), json!(p99));
    report.insert(
        "global_strain_pct".into(),
        json!({
            "p95": round(sp95 * 100.0, 2),
            "max": round(smax * 100.0, 2),
            "min": round(smin * 100.0, 2),
        }),
    );
    Value::Object(report)
}

#[cfg(test)]
mod pleat_band_slide_tests {
    use super::*;
    use crate::garment::build_garment;

    /// A 78 mm skirt top gathered 1.3 to 1 onto a 60 mm band, both torso pieces.
    fn pattern(band_of_pleats: bool) -> Pattern {
        let piece = |id: &str, x: f64, width: f64| {
            json!({
                "id":id, "cut":{"qty":1}, "grain":[[x,0],[x,40]],
                "vertices":{"a":[x,0],"b":[x+width,0],"c":[x+width,40],"d":[x,40]},
                "edges":[
                    {"id":"bottom","from":"a","to":"b"},
                    {"id":"right","from":"b","to":"c"},
                    {"id":"top","from":"c","to":"d"},
                    {"id":"left","from":"d","to":"a"}
                ],
                "placement":{"part":"torso"}
            })
        };
        let mut seam = json!({"id":"waist","a":"skirt/top","b":"band/bottom","ratio":1.3});
        if band_of_pleats {
            seam["gather_relief_mm"] = json!(30.0);
        }
        Pattern::new(json!({
            "schema":"fabric-pattern/1", "units":"mm",
            "pieces":[piece("skirt",0.0,78.0),piece("band",100.0,60.0)], "seams":[seam]
        }))
    }

    /// The report when the skirt's named corners move by `drop_m` (metres, z up) between the sewn and the
    /// settled state: `[hem, hem, waist, waist]` for corners a, b, c, d.
    fn report(pattern: &Pattern, drop_m: [f64; 4]) -> Value {
        let mesh = build_garment(pattern, 10.0).unwrap();
        // The cloth lies half a metre above the body plane, so a corner can drop without entering the body.
        let sewn: Vec<_> = mesh
            .verts2d
            .iter()
            .map(|p| Vec3::new(p.x * MM, p.y * MM, 0.5))
            .collect();
        let mut settled = sewn.clone();
        for (corner, drop) in ["a", "b", "c", "d"].into_iter().zip(drop_m) {
            settled[mesh.corner[&("skirt".to_string(), corner.to_string())]].z += drop;
        }
        let seq = vec![settled; MIN_FRAMES];
        let body = NearestTree::new(
            vec![
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(3.0, -1.0, 0.0),
                Vec3::new(-1.0, 3.0, 0.0),
            ],
            vec![[0, 1, 2]],
        )
        .unwrap();
        metrics(
            &mesh,
            &MetricsInput {
                pattern,
                seq: &seq,
                start: &sewn,
                after_sew: &sewn,
                wrapped: &sewn,
                body: &body,
                level_y: &|_, _| None,
                fit_spec: &json!({"points":[]}),
                spacing: 10.0,
                arm_deg: 35.0,
                arm_pose: None,
            },
        )
    }

    fn mentions(list: &Value, text: &str) -> bool {
        list.as_array()
            .unwrap()
            .iter()
            .any(|flag| flag.as_str().unwrap().contains(text))
    }

    #[test]
    fn a_banded_skirt_whose_seam_stays_put_comes_down_without_gating() {
        // Hem corners 100 mm down, waist corners still: the median corner is 50 mm down.
        let came_down = report(&pattern(true), [-0.1, -0.1, 0.0, 0.0]);
        assert!(
            mentions(&came_down["flags"], "skirt came down 50 mm"),
            "{came_down}"
        );
        assert!(mentions(
            &came_down["flags"],
            "least-moved corner stayed within 0 mm"
        ));
        // (The flat synthetic layout has other flags of its own; only the reference's slide flag is at
        // issue here, in either list.)
        for list in ["gating", "flags"] {
            assert!(
                !mentions(&came_down[list], "nothing is holding it up"),
                "{}",
                came_down[list]
            );
        }
        assert_eq!(came_down["pieces"]["skirt"]["corner_drop_median_mm"], -50.0);
    }

    #[test]
    fn a_banded_skirt_that_really_slides_still_gates() {
        let slid = report(&pattern(true), [-0.1, -0.1, -0.06, -0.06]);
        assert!(
            mentions(&slid["gating"], "skirt slid 80 mm down after gravity"),
            "{slid}"
        );
    }

    #[test]
    fn without_a_declared_band_the_reference_rule_is_unchanged() {
        let reference = report(&pattern(false), [-0.1, -0.1, 0.0, 0.0]);
        assert!(
            mentions(
                &reference["gating"],
                "skirt slid 50 mm down after gravity: nothing is holding it up"
            ),
            "{reference}"
        );
        assert!(!mentions(&reference["flags"], "came down"));
    }
}

#[cfg(test)]
mod girth_coverage_tests {
    use super::*;
    use crate::garment::build_garment;

    fn pattern(include_back: bool) -> Pattern {
        let piece = |id: &str, x: f64| {
            json!({
                "id":id, "cut":{"qty":1}, "grain":[[x,0],[x,40]],
                "vertices":{"a":[x,0],"b":[x+60.0,0],"c":[x+60.0,40],"d":[x,40]},
                "edges":[
                    {"id":"bottom","from":"a","to":"b"},
                    {"id":"right","from":"b","to":"c"},
                    {"id":"top","from":"c","to":"d"},
                    {"id":"left","from":"d","to":"a"}
                ],
                "placement":{"part":"torso"}
            })
        };
        let mut raw = json!({
            "schema":"fabric-pattern/1", "units":"mm",
            "pieces":[piece("front",0.0),piece("back",80.0)], "seams":[]
        });
        if !include_back {
            raw["pieces"][1]["sim"] = json!(false);
        }
        Pattern::new(raw)
    }

    fn point() -> Value {
        json!({"id":"chest","kind":"girth","instances":["front","back"],"landmark":"chest"})
    }

    fn report(pattern: &Pattern, point: Value, level: &dyn Fn(&str, &str) -> Option<f64>) -> Value {
        let mesh = build_garment(pattern, 10.0).unwrap();
        let posed: Vec<_> = mesh
            .verts2d
            .iter()
            .map(|p| Vec3::new(p.x * MM, p.y * MM, 0.02))
            .collect();
        let seq = vec![posed.clone(); MIN_FRAMES];
        let body = NearestTree::new(
            vec![
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(3.0, -1.0, 0.0),
                Vec3::new(-1.0, 3.0, 0.0),
            ],
            vec![[0, 1, 2]],
        )
        .unwrap();
        metrics(
            &mesh,
            &MetricsInput {
                pattern,
                seq: &seq,
                start: &posed,
                after_sew: &posed,
                wrapped: &posed,
                body: &body,
                level_y: level,
                fit_spec: &json!({"points":[point]}),
                spacing: 10.0,
                arm_deg: 35.0,
                arm_pose: None,
            },
        )
    }

    fn assert_unmeasurable(report: &Value) {
        let row = &report["landmarks"]["chest"];
        assert_eq!(row["reading"], "UNMEASURABLE", "{report}");
        assert_eq!(row["status"], "UNMEASURABLE");
        assert!(!row["reasons"].as_array().unwrap().is_empty());
        for key in [
            "ring_strain_mean_pct",
            "ring_strain_max_pct",
            "ring_strain_p90_pct",
            "contact_frac",
            "clearance_mean_mm",
            "ring_shift_mm",
        ] {
            assert!(
                row.get(key).is_none(),
                "{key} must not describe a partial ring"
            );
        }
        let gate = report["gating"]
            .as_array()
            .unwrap()
            .iter()
            .find(|g| g.as_str().unwrap().contains("chest: girth is UNMEASURABLE"))
            .expect("missing girth coverage must gate");
        assert!(report["flags"].as_array().unwrap().contains(gate));
        assert!(
            !report["tightness_gating"]
                .as_array()
                .unwrap()
                .contains(gate)
        );
    }

    #[test]
    fn ride_up_diagnostics_retain_each_authored_initial_arm_angle() {
        let mut raw = pattern(false).raw().clone();
        raw["pieces"][0]["edges"][0]["id"] = json!("hem");
        // A sleeve omitted from simulation cannot pull on the simulated garment.
        raw["pieces"][1]["role"] = json!("sleeve");
        let pattern = Pattern::new(raw.clone());
        raw["pieces"][1]["sim"] = json!(true);
        raw["pieces"][1]["placement"]["part"] = json!("arm");
        let sleeved = Pattern::new(raw);
        for (pattern, has_sleeve) in [(pattern, false), (sleeved, true)] {
            check_ride_up(pattern, has_sleeve);
        }
    }

    fn check_ride_up(pattern: Pattern, has_sleeve: bool) {
        let mesh = build_garment(&pattern, 10.).unwrap();
        let wrapped: Vec<_> = mesh
            .verts2d
            .iter()
            .map(|p| Vec3::new(p.x * MM, p.y * MM, 0.5))
            .collect();
        let raised: Vec<_> = wrapped
            .iter()
            .map(|p| *p + Vec3::new(0., 0., 0.05))
            .collect();
        let seq = vec![raised; MIN_FRAMES];
        let body = NearestTree::new(
            vec![
                Vec3::new(-1., -1., 0.),
                Vec3::new(3., -1., 0.),
                Vec3::new(-1., 3., 0.),
            ],
            vec![[0, 1, 2]],
        )
        .unwrap();
        for (arm_pose, description) in [
            (None, "with arms at 35°"),
            (
                Some(ftx_body::drape::ArmPose {
                    left_abduction_deg: 70.,
                    right_abduction_deg: 25.,
                }),
                "with left arm at 70° and right arm at 25°",
            ),
        ] {
            let report = metrics(
                &mesh,
                &MetricsInput {
                    pattern: &pattern,
                    seq: &seq,
                    start: &wrapped,
                    after_sew: &wrapped,
                    wrapped: &wrapped,
                    body: &body,
                    level_y: &|_, _| None,
                    fit_spec: &json!({"points":[]}),
                    spacing: 10.,
                    arm_deg: 35.,
                    arm_pose,
                },
            );
            let expected = if has_sleeve {
                format!(
                    "the body rides up 50 mm {description} (set-in sleeve pulls the side up; a lower cap or more underarm room frees the arm)"
                )
            } else {
                format!("mean hem rise from the initial wrap is 50 mm {description}")
            };
            assert!(
                report["flags"]
                    .as_array()
                    .unwrap()
                    .contains(&json!(expected)),
                "{report}"
            );
        }
    }

    #[test]
    fn complete_ring_preserves_numeric_shape_and_stationary_reading() {
        let result = report(&pattern(true), point(), &|_, _| Some(20.0));
        assert_eq!(
            result["landmarks"]["chest"],
            json!({
                "ring_strain_mean_pct":0.0,
                "ring_strain_max_pct":0.0,
                "ring_strain_p90_pct":0.0,
                "contact_frac":0.0,
                "clearance_mean_mm":20.0,
                "ring_shift_mm":0.0,
                "reading":"EASY"
            })
        );
        assert_eq!(result["gating"], json!([]));
    }

    #[test]
    fn declared_but_unsimulated_contributor_cannot_be_dropped() {
        let result = report(&pattern(false), point(), &|_, _| Some(20.0));
        assert_unmeasurable(&result);
        assert_eq!(
            result["landmarks"]["chest"]["missing_instances"],
            json!(["back"])
        );
    }

    #[test]
    fn every_contributor_needs_a_finite_level_and_actual_mesh_samples() {
        for back_level in [None, Some(f64::NAN), Some(f64::INFINITY), Some(1000.0)] {
            let result = report(&pattern(true), point(), &|id, _| {
                if id == "back" { back_level } else { Some(20.0) }
            });
            assert_unmeasurable(&result);
            assert_eq!(
                result["landmarks"]["chest"]["missing_instances"],
                json!(["back"])
            );
        }
        let mut overflow = point();
        overflow["dy"] = json!(f64::MAX);
        let result = report(&pattern(true), overflow, &|_, _| Some(f64::MAX));
        assert_unmeasurable(&result);
        assert!(
            result["landmarks"]["chest"]["reasons"]
                .as_array()
                .unwrap()
                .iter()
                .any(|r| r.as_str().unwrap().contains("plus dy is non-finite"))
        );
    }

    #[test]
    fn malformed_or_duplicate_contributors_and_coordinates_never_pass() {
        for instances in [
            Value::Null,
            json!("front"),
            json!([]),
            json!([""]),
            json!(["front", 3]),
            json!(["front", "front"]),
            json!(["front", "unknown"]),
        ] {
            let mut p = point();
            p["instances"] = instances;
            assert_unmeasurable(&report(&pattern(true), p, &|_, _| Some(20.0)));
        }
        let mut missing = point();
        missing.as_object_mut().unwrap().remove("instances");
        assert_unmeasurable(&report(&pattern(true), missing, &|_, _| Some(20.0)));
        for landmark in [Value::Null, json!(""), json!(3)] {
            let mut p = point();
            p["landmark"] = landmark;
            assert_unmeasurable(&report(&pattern(true), p, &|_, _| Some(20.0)));
        }
        let mut missing = point();
        missing.as_object_mut().unwrap().remove("landmark");
        assert_unmeasurable(&report(&pattern(true), missing, &|_, _| Some(20.0)));
        for dy in [Value::Null, json!("20"), json!([])] {
            let mut p = point();
            p["dy"] = dy;
            assert_unmeasurable(&report(&pattern(true), p, &|_, _| Some(20.0)));
        }
    }

    #[test]
    fn non_girth_points_do_not_require_ring_contributors() {
        let result = report(
            &pattern(true),
            json!({"id":"length","kind":"vertical"}),
            &|_, _| panic!("non-girth points do not sample landmark levels"),
        );
        assert_eq!(result["landmarks"], json!({}));
        assert_eq!(result["gating"], json!([]));
    }

    #[test]
    fn empty_helpers_and_degenerate_empty_mesh_do_not_panic_or_emit_null_strain() {
        assert_eq!(mean(&[]), 0.0);
        assert_eq!(median(&[]), 0.0);
        let pat = Pattern::new(json!({
            "schema": "fabric-pattern/1", "units": "mm",
            "pieces": [], "seams": []
        }));
        let mesh = GarmentMesh {
            instances: Vec::new(),
            verts2d: Vec::new(),
            faces: Vec::new(),
            owner: Vec::new(),
            inst_range: Vec::new(),
            pairs: Vec::new(),
            seams: Vec::new(),
            corner: std::collections::BTreeMap::new(),
            index: std::collections::BTreeMap::new(),
            creases: Vec::new(),
            closure_pairs: 0,
        };
        let body = NearestTree::new(
            vec![
                Vec3::new(-1.0, -1.0, 0.0),
                Vec3::new(3.0, -1.0, 0.0),
                Vec3::new(-1.0, 3.0, 0.0),
            ],
            vec![[0, 1, 2]],
        )
        .unwrap();
        let seq = vec![Vec::new(); MIN_FRAMES];
        let out = metrics(
            &mesh,
            &MetricsInput {
                pattern: &pat,
                seq: &seq,
                start: &[],
                after_sew: &[],
                wrapped: &[],
                body: &body,
                level_y: &|_, _| None,
                fit_spec: &json!({"points": []}),
                spacing: 10.0,
                arm_deg: 35.0,
                arm_pose: None,
            },
        );
        assert_eq!(
            out["global_strain_pct"],
            json!({"p95": 0.0, "max": 0.0, "min": 0.0})
        );
        assert_eq!(out["drift_p99_mm_per_frame"], json!(0.0));
        assert_eq!(out["jitter_mm_per_frame"], json!(0.0));
    }
}
