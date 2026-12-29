//! The garment scene (plan §11.3–11.4): a pattern meshed, placed around a body, pre-sewn and relaxed,
//! its sewing groups welded into single vertices, and handed to the contact cloth solver over the body's
//! skin; then the reference's schedule — sew at zero gravity, drape under gravity.
//!
//! Rest coordinates are each piece's flat 2D mesh in metres, rotated so the piece's grainline is +u (the
//! membrane's warp). Welding keeps every triangle's own rest coordinates (`ClothModel::from_triangles`),
//! so a seam joining sides of different lengths (ease, gathers) is strained, not rewritten.

use std::collections::{BTreeMap, BTreeSet};

use ftx_body::{BodyFrames, drape::ArmPose};
use ftx_core::np::linspace;
use ftx_core::{Refusal, RefusalCode, Vec2, Vec3, det};
use ftx_pattern::{Pattern, Side, instance::physical_side, material_elastic::ElasticBand, truthy};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::cloth::{ClothModel, SheetMaterial, SolveReport, Solver};
use crate::contact::{AdaptiveBarrierPolicy, Body, Contact, ContactParams, Intersection};
use crate::elements::ElasticSegment;
use crate::garment::{ConstructionField, ConstructionMechanicsOptions, GarmentMesh};
use crate::nearest::NearestTree;
use crate::start::{
    GATHER_COMPRESSION, HemLift, LimbWrap, MM, PartFrame, SelfRepulsionOptions, StartRelaxation,
    StartState, WrapPlacement, wrap_points,
};
use crate::stepping::{AcceptedSubstep, SubdivisionOptions};

pub use crate::material::Fabric;

/// Body frames, landmarks and section radii in the form the wrap needs.
pub trait PartFrames {
    /// The frame of `part` (`torso`, `arm_R`, `leg_R`, or explicitly selected `arm_L`/`leg_L`).
    fn frame(&self, part: &str) -> Option<PartFrame>;
    /// A landmark's height coordinate in a part frame (mm).
    fn landmark_h(&self, part: &str, name: &str) -> Option<f64>;
    /// Largest distance from the part axis to the body near `h` (mm).
    fn section_radius(&self, part: &str, h: f64) -> f64;
    /// Where the middle of the part is near `h`, `[front, lat]` from its axis (mm); `None` when not known.
    fn section_middle(&self, _part: &str, _h: f64) -> Option<[f64; 2]> {
        None
    }
    /// True for a body whose left and right limbs are posed independently (one arm raised, the other
    /// down). A generated mirror pair's mirrored instance then wraps the left limb itself, not the
    /// reflection of the right limb's wrap, which is the reference convention and assumes a symmetric
    /// pose. The two agree exactly when the left frame is the right frame's reflection.
    fn independent_limbs(&self) -> bool {
        false
    }
}

/// A frame reflected through the sagittal plane `x = 0`, `lat` negated so it stays right-handed: the
/// left limb's frame written in the right limb's convention, which a mirrored instance's wrap uses.
fn reflected(f: PartFrame) -> PartFrame {
    let r = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
    PartFrame {
        origin: r(f.origin),
        up: r(f.up),
        front: r(f.front),
        lat: -r(f.lat),
    }
}

// Physical panels select their actual posed limb. Generated mirror pairs still select the right
// frame in placements() and reflect their completed wrap according to the reference convention.
impl PartFrames for BodyFrames {
    fn frame(&self, part: &str) -> Option<PartFrame> {
        BodyFrames::frame(self, part).map(|f| PartFrame {
            origin: f.origin,
            up: f.up,
            front: f.front,
            lat: f.lat,
        })
    }
    fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
        BodyFrames::landmark_h(self, part, name)
    }
    fn section_middle(&self, part: &str, h: f64) -> Option<[f64; 2]> {
        BodyFrames::section_middle(self, part, h)
    }
    fn section_radius(&self, part: &str, h: f64) -> f64 {
        BodyFrames::section_radius(self, part, h)
    }
}

/// Placement frames for an explicitly selected initial arm pose. Equal arm angles retain the
/// reference mirror convention; distinct angles place each generated sleeve on its actual limb.
/// The source pose is validated before its corresponding `BodyFrames` are constructed.
pub struct PosedFrames<'a> {
    frames: &'a BodyFrames,
    arm_pose: Option<ArmPose>,
}

impl<'a> PosedFrames<'a> {
    /// Borrow frames evaluated at the same independently authored arm pose.
    #[must_use]
    pub fn new(frames: &'a BodyFrames, arm_pose: Option<ArmPose>) -> Self {
        Self { frames, arm_pose }
    }
}

impl PartFrames for PosedFrames<'_> {
    fn frame(&self, part: &str) -> Option<PartFrame> {
        PartFrames::frame(self.frames, part)
    }

    fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
        PartFrames::landmark_h(self.frames, part, name)
    }

    fn section_radius(&self, part: &str, h: f64) -> f64 {
        PartFrames::section_radius(self.frames, part, h)
    }

    fn section_middle(&self, part: &str, h: f64) -> Option<[f64; 2]> {
        PartFrames::section_middle(self.frames, part, h)
    }

    fn independent_limbs(&self) -> bool {
        self.arm_pose
            .is_some_and(|arms| arms.left_abduction_deg != arms.right_abduction_deg)
    }
}

fn bad(m: String) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, m)
}

fn placement_vector(value: &Value, key: &str, id: &str) -> Result<Vec3, Refusal> {
    let components = value
        .as_array()
        .filter(|v| v.len() == 3)
        .ok_or_else(|| bad(format!("{id}: placement {key} must be [front, lat, up]")))?;
    let mut vector = [0.; 3];
    for (output, input) in vector.iter_mut().zip(components) {
        *output = input
            .as_f64()
            .ok_or_else(|| bad(format!("{id}: placement {key} components must be numbers")))?;
        if !output.is_finite() {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("{id}: placement {key} components must be finite"),
            ));
        }
    }
    Ok(vector.into())
}

/// Rigid authored placement is about the selected landmark's centerline, not the world origin or
/// the cloth's anchor surface. Translation uses the original part axes, after the rotation.
fn adjusted_frame(
    frame: PartFrame,
    landmark_h: f64,
    placement: &Value,
    id: &str,
) -> Result<PartFrame, Refusal> {
    let offset = placement
        .get("frame_offset_mm")
        .map(|value| placement_vector(value, "frame_offset_mm", id))
        .transpose()?
        .unwrap_or(Vec3::ZERO);
    let rotation = placement
        .get("frame_rotation")
        .map(|value| {
            let fields = value.as_object().ok_or_else(|| {
                bad(format!(
                    "{id}: placement frame_rotation must contain axis and angle_deg"
                ))
            })?;
            if fields.len() != 2 || !fields.contains_key("axis") || !fields.contains_key("angle_deg")
            {
                return Err(bad(format!(
                    "{id}: placement frame_rotation must contain only axis and angle_deg"
                )));
            }
            let axis = placement_vector(&fields["axis"], "frame_rotation.axis", id)?;
            // Scaling before normalization admits arbitrary finite direction magnitudes without
            // overflow or underflow in the squared norm; the zero direction remains a refusal.
            let scale = axis.x.abs().max(axis.y.abs()).max(axis.z.abs());
            if scale == 0. {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("{id}: placement frame_rotation.axis must be nonzero"),
                ));
            }
            let scaled = axis / scale;
            let axis = scaled / scaled.norm();
            let angle = fields["angle_deg"].as_f64().ok_or_else(|| {
                bad(format!(
                    "{id}: placement frame_rotation.angle_deg must be a number"
                ))
            })?;
            if !angle.is_finite() || !(-180. ..=180.).contains(&angle) {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!(
                        "{id}: placement frame_rotation.angle_deg must be within -180 to 180 degrees"
                    ),
                ));
            }
            Ok((axis, angle))
        })
        .transpose()?;
    if offset == Vec3::ZERO && rotation.is_none_or(|(_, angle)| angle == 0.) {
        // Preserve the reference's exact arithmetic, including signed zeros, for absent and
        // explicit identity transforms. Malformed declarations above never become defaults.
        return Ok(frame);
    }
    let axes = [frame.front, frame.lat, frame.up];
    if !frame.origin.is_finite()
        || !landmark_h.is_finite()
        || axes
            .iter()
            .any(|axis| !axis.is_finite() || (axis.norm2() - 1.).abs() > 1e-10)
        || frame.front.dot(frame.lat).abs() > 1e-10
        || frame.front.dot(frame.up).abs() > 1e-10
        || frame.lat.dot(frame.up).abs() > 1e-10
        || (frame.up.cross(frame.front) - frame.lat).norm() > 1e-10
    {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            format!(
                "{id}: a rigid placement requires a finite, right-handed orthonormal body frame"
            ),
        ));
    }
    let local_vector = |v: Vec3| frame.front * v.x + frame.lat * v.y + frame.up * v.z;
    let mut result = frame;
    if let Some((axis, angle)) = rotation.filter(|(_, angle)| *angle != 0.) {
        let axis = local_vector(axis).normalized();
        let rotate = ftx_core::Mat3::rotation(axis, angle.to_radians());
        result.front = rotate.mul_vec(frame.front);
        result.lat = rotate.mul_vec(frame.lat);
        result.up = rotate.mul_vec(frame.up);
        // origin + up*h is the pivot. This equivalent form avoids subtracting two translated
        // positions and keeps a small adjustment accurate on a distant part-frame origin.
        result.origin = frame.origin + (frame.up - result.up) * landmark_h;
    }
    if offset != Vec3::ZERO {
        result.origin += local_vector(offset);
    }
    if !result.origin.is_finite()
        || !result.front.is_finite()
        || !result.lat.is_finite()
        || !result.up.is_finite()
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!("{id}: placement frame adjustment is not representable"),
        )
        .repair("Use frame offsets and rotations representable at the selected landmark."));
    }
    Ok(result)
}

/// The wrap placement of each simulated instance (spec 04 §3.1–3.4) from its piece's `placement` and
/// the body's frames: anchor height `landmark_h − y0`, radius `radius_mm` or the largest section radius
/// over nine heights of the piece plus `clearance_mm` (25). Optional local rigid frame adjustments
/// move that same wrap and roll without changing the flat rest geometry or inferred radius.
///
/// # Errors
/// [`RefusalCode::InvalidDocument`] for a missing or malformed placement, an unknown part or landmark.
pub fn placements(
    pattern: &Pattern,
    mesh: &GarmentMesh,
    frames: &dyn PartFrames,
) -> Result<Vec<WrapPlacement>, Refusal> {
    let mut out = Vec::new();
    // Metadata per instance for post-wrap overlap guards (`layer_lapped_pairs` etc.).
    let mut torso_piece = Vec::new();
    let mut part_names: Vec<&str> = Vec::new();
    let mut part_keys: Vec<String> = Vec::new();
    // For a leg piece anchored at the ankle: which way its frame's `lat` runs against the body's.
    let mut ankle_lat: Vec<Option<f64>> = Vec::new();
    for (k, id) in mesh.instances.iter().enumerate() {
        let inst = pattern
            .instance(id)
            .ok_or_else(|| bad(format!("no instance {id}")))?;
        let piece = &pattern.raw()["pieces"][inst.piece_index];
        let pl = &piece["placement"];
        let num = |key: &str| {
            pl.get(key)
                .or_else(|| key.strip_suffix("_mm").and_then(|alias| pl.get(alias)))
                .map(|v| {
                    v.as_f64().ok_or_else(|| {
                        bad(format!("{id}: placement {key} must be a number"))
                            .repair(format!("Supply a numeric {key} or omit the field."))
                    })
                })
                .transpose()
        };
        let (mut x0, mut y0) = (num("x0")?.unwrap_or(0.0), num("y0")?.unwrap_or(0.0));
        if let Some(sc) = piece.get("sim_scale").filter(|v| truthy(v)) {
            let pair = sc
                .as_array()
                .filter(|a| a.len() == 2)
                .ok_or_else(|| bad(format!("{id}: sim_scale must be [sx, sy]")))?;
            let (sx, sy) = (
                pair[0]
                    .as_f64()
                    .ok_or_else(|| bad(format!("{id}: sim_scale[0] must be a number")))?,
                pair[1]
                    .as_f64()
                    .ok_or_else(|| bad(format!("{id}: sim_scale[1] must be a number")))?,
            );
            if !(sx.is_finite() && sx > 0.0 && sy.is_finite() && sy > 0.0) {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("{id}: sim_scale [{sx}, {sy}] must be finite and positive"),
                ));
            }
            x0 *= sx;
            y0 *= sy;
        }
        let part = pl["part"]
            .as_str()
            .ok_or_else(|| bad(format!("{id}: placement has no part")))?;
        let physical = physical_side(piece).map_err(|e| bad(format!("{id}: {}", e.message())))?;
        // On independently posed limbs a mirrored limb instance wraps the left limb: its frame is written
        // in the right-hand convention the wrap and the placement adjustments use, and the completed wrap
        // is reflected back as for every mirrored instance (see `PartFrames::independent_limbs`).
        let own_limb =
            part != "torso" && inst.mirrored && physical.is_none() && frames.independent_limbs();
        let key = if part == "torso" {
            "torso".to_string()
        } else if own_limb {
            format!("{part}_{}", Side::L.as_str())
        } else {
            format!("{part}_{}", physical.unwrap_or(Side::R).as_str())
        };
        let frame = frames
            .frame(&key)
            .ok_or_else(|| bad(format!("{id}: unknown part {part}")))?;
        let frame = if own_limb { reflected(frame) } else { frame };
        let landmark = pl
            .get("y0_landmark")
            .and_then(Value::as_str)
            .unwrap_or("waist");
        let landmark_h = frames
            .landmark_h(&key, landmark)
            .ok_or_else(|| bad(format!("{id}: no landmark {landmark} on {key}")))?;
        // A level start (spec 04 §3.7): a hat's crown or a bonnet's disc, which no cylinder wrap can place.
        let plane = match pl.get("plane") {
            None | Some(Value::Bool(false)) => false,
            Some(Value::Bool(true)) => true,
            Some(_) => return Err(bad(format!("{id}: placement plane must be true or false"))),
        };
        let rise = num("rise_mm")?;
        if plane && part != "torso" {
            return Err(bad(format!(
                "{id}: a level (plane) placement is on the torso's axis only"
            ))
            .repair("Place the piece on part torso with a head or neck landmark."));
        }
        if rise.is_some() && !plane {
            return Err(bad(format!("{id}: placement rise_mm needs plane: true"))
                .repair("Remove rise_mm, or set plane: true for a level start."));
        }
        let h0 = if plane {
            landmark_h + rise.unwrap_or(0.0)
        } else {
            landmark_h - y0
        };
        if !h0.is_finite() {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("{id}: placement height must be finite"),
            ));
        }
        let radius = if let Some(r) = num("radius_mm")? {
            r
        } else {
            let (lo, hi) = mesh.inst_range[k];
            let ys = mesh.verts2d[lo..hi].iter().map(|p| h0 + p.y);
            let (hmin, hmax) = ys.fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), h| {
                (a.min(h), b.max(h))
            });
            let clearance = num("clearance_mm")?.unwrap_or(25.0);
            linspace(hmin, hmax, 9)
                .into_iter()
                .map(|h| frames.section_radius(&key, h))
                .fold(0.0, f64::max)
                + clearance
        };
        if !radius.is_finite() || radius <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "{id}: placement wrap radius must be finite and positive (got {radius} mm)"
                ),
            )
            .repair(
                "Supply a positive radius_mm or choose clearance_mm that gives a positive radius.",
            ));
        }
        let flutes = match num("flutes")? {
            None => None,
            Some(n)
                if matches!(part, "torso" | "arm")
                    && !plane
                    && (4.0..=32.0).contains(&n)
                    && n.fract() == 0.0 =>
            {
                Some(n as u8)
            }
            Some(_) => {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("{id}: flutes requires a torso or arm wrap and an integer count from 4 to 32"),
                )
                .repair("Omit flutes for a plain cylinder, a leg or a level panel."));
            }
        };
        // A level piece is no wrapped torso panel: it never laps a mirror.
        torso_piece.push((part == "torso" && !plane).then_some(inst.piece_index));
        part_names.push(part);
        part_keys.push(key);
        let authored = ["frame_offset_mm", "frame_rotation"]
            .iter()
            .any(|adjustment| pl.get(adjustment).is_some());
        let lat_sign = if own_limb { -1.0 } else { 1.0 };
        ankle_lat.push((part == "leg" && landmark == "ankle" && !authored).then_some(lat_sign));
        out.push(WrapPlacement {
            frame: adjusted_frame(frame, landmark_h, pl, id)?,
            h0,
            radius,
            theta_deg: num("theta_deg")?.unwrap_or(0.0),
            x0,
            mirrored: inst.mirrored,
            own_side: (physical.is_some() || matches!(inst.side, Side::R | Side::L))
                && part == "leg",
            own_side_left: physical == Some(Side::L) && part == "leg",
            plane_y0: plane.then_some(y0),
            flutes,
            hem_lift: None,
        });
    }
    layer_lapped_pairs(mesh, &torso_piece, &mut out);
    uncoil_overwrapped_limbs(mesh, &part_names, &mut out);
    unlap_overwide_leg_pairs(mesh, &part_names, &mut out);
    clear_bloused_leg_cuffs(mesh, &part_names, &part_keys, frames, &mut out);
    centre_ankle_pieces(mesh, &ankle_lat, &part_keys, frames, &mut out);
    Ok(out)
}

/// The leg's axis runs from the hip and passes well in front of the ankle. A piece anchored at the
/// ankle is wrapped about the middle of the leg it goes round instead, at the height where it starts;
/// about the axis, a cuff with 60 mm of ease still starts with its back inside the skin (`ftx-y2sp`).
/// `ankle_lat` leaves out every other piece, and those whose placement moves or turns the frame itself.
fn centre_ankle_pieces(
    mesh: &GarmentMesh,
    ankle_lat: &[Option<f64>],
    part_keys: &[String],
    frames: &dyn PartFrames,
    out: &mut [WrapPlacement],
) {
    for (k, placed) in out.iter_mut().enumerate() {
        let Some(lat_sign) = ankle_lat[k] else {
            continue;
        };
        let (lo, hi) = mesh.inst_range[k];
        let (bottom, top) = mesh.verts2d[lo..hi]
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                (a.min(p.y), b.max(p.y))
            });
        let at = placed.h0 + 0.5 * (bottom + top);
        if let Some([front, lat]) = frames.section_middle(&part_keys[k], at) {
            let frame = &mut placed.frame;
            frame.origin += frame.front * front + frame.lat * (lat_sign * lat);
        }
    }
}

/// Radial gap (mm) between the two start layers of a mirrored torso pair that laps over itself.
pub const LAP_GAP_MM: f64 = 6.0;

/// A cut-2 torso piece drafted past centre front (a button overlap: `front_gap_mm` < 0 on the bolero block)
/// wraps its two mirror instances over the same angles at the same radius, so their start surfaces coincide
/// and cloth contact refuses the start (`intersecting_start`, both fronts). The mirrored (`.L`) instance, the
/// front that laps over on boys' and men's clothes, starts [`LAP_GAP_MM`] further out. Pairs that meet edge to
/// edge (the arc they share is under 1 mm) or leave a gap keep the reference's single radius (spec 04 §3.4).
fn layer_lapped_pairs(
    mesh: &GarmentMesh,
    torso_piece: &[Option<usize>],
    out: &mut [WrapPlacement],
) {
    use std::f64::consts::TAU;
    for (k, piece) in torso_piece.iter().enumerate() {
        let Some(piece) = *piece else { continue };
        if out[k].mirrored {
            continue;
        }
        let Some(j) = (0..out.len()).find(|&j| torso_piece[j] == Some(piece) && out[j].mirrored)
        else {
            continue;
        };
        let p = out[k];
        // The wrap angle is monotonic in piece x: the instance covers [t1, t2]; its mirror covers [-t2, -t1].
        let (lo, hi) = mesh.inst_range[k];
        let (xmin, xmax) = mesh.verts2d[lo..hi]
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| {
                (a.min(q.x), b.max(q.x))
            });
        let theta0 = p.theta_deg.to_radians();
        let (t1, t2) = (
            theta0 + (xmin - p.x0) / p.radius,
            theta0 + (xmax - p.x0) / p.radius,
        );
        let shared: f64 = [-TAU, 0.0, TAU]
            .iter()
            .map(|s| (t2.min(-t1 + s) - t1.max(-t2 + s)).max(0.0))
            .sum();
        if shared * p.radius > 1.0 && (out[j].radius - p.radius).abs() < 1e-9 {
            out[j].radius += LAP_GAP_MM;
        }
    }
}

/// Maximum angular wrap span (350°) permitted for a single limb piece before widening its cylinder.
/// Normal sleeves and cuffs span ~310–342° (oracle max 341.5°); spread puffed sleeves (> 360°)
/// would otherwise wrap onto themselves around the limb and tangle at the armhole (`ftx-etbo`).
const MAX_LIMB_WRAP_RAD: f64 = 350.0 * std::f64::consts::PI / 180.0;

fn drafted_x_bounds(mesh: &GarmentMesh, inst_idx: usize, mirrored: bool) -> (f64, f64) {
    let (lo, hi) = mesh.inst_range[inst_idx];
    mesh.verts2d[lo..hi]
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| {
            let x = if mirrored { -q.x } else { q.x };
            (a.min(x), b.max(x))
        })
}

fn y_bounds(mesh: &GarmentMesh, inst_idx: usize) -> (f64, f64) {
    let (lo, hi) = mesh.inst_range[inst_idx];
    mesh.verts2d[lo..hi]
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| {
            (a.min(q.y), b.max(q.y))
        })
}

/// Widens any arm or leg piece whose wrap span exceeds [`MAX_LIMB_WRAP_RAD`] so it cannot coil
/// past 360° onto itself. For widened arm pieces, also shifts `h0` distally by the exact lateral
/// clearance ratio `|lat.x| / |up.x|` so the wider sleeve cap does not plunge into the torso.
fn uncoil_overwrapped_limbs(mesh: &GarmentMesh, part_names: &[&str], out: &mut [WrapPlacement]) {
    for (k, &part) in part_names.iter().enumerate() {
        if !matches!(part, "arm" | "leg") {
            continue;
        }
        let (xmin, xmax) = drafted_x_bounds(mesh, k, out[k].mirrored);
        let width = xmax - xmin;
        if !width.is_finite() || width <= out[k].radius * MAX_LIMB_WRAP_RAD {
            continue;
        }
        let r_new = width / MAX_LIMB_WRAP_RAD;
        let dr = r_new - out[k].radius;
        out[k].radius = r_new;
        if part == "arm" {
            let f = out[k].frame;
            let ratio = if f.up.x.abs() > 1e-6 {
                (f.lat.x.abs() / f.up.x.abs()).clamp(0.5, 2.0)
            } else {
                1.0
            };
            out[k].h0 -= ratio * dr;
        }
    }
}

/// Outseam overlap threshold (30°) above which a same-leg front/back trouser pair widens its wrap
/// cylinder while keeping CF/CB on the midline (`ftx-wecx`). Standard fullness wraps with <= 22°
/// outseam overlap and stays unchanged.
const MAX_LEG_OUTSEAM_OVERLAP_RAD: f64 = 30.0 * std::f64::consts::PI / 180.0;
const TARGET_LEG_OUTSEAM_OVERLAP_RAD: f64 = 10.0 * std::f64::consts::PI / 180.0;

fn unlap_overwide_leg_pairs(mesh: &GarmentMesh, part_names: &[&str], out: &mut [WrapPlacement]) {
    use std::f64::consts::{PI, TAU};
    for a in 0..out.len() {
        if part_names[a] != "leg" {
            continue;
        }
        for b in (a + 1)..out.len() {
            if part_names[b] != "leg"
                || out[a].mirrored != out[b].mirrored
                || out[a].own_side_left != out[b].own_side_left
                || (out[a].radius - out[b].radius).abs() > 1e-6
            {
                continue;
            }
            let (ya_min, ya_max) = y_bounds(mesh, a);
            let (yb_min, yb_max) = y_bounds(mesh, b);
            let h_ov = (out[a].h0 + ya_max).min(out[b].h0 + yb_max)
                - (out[a].h0 + ya_min).max(out[b].h0 + yb_min);
            if h_ov < 100.0 {
                continue;
            }
            let (fi, bi) = if (0.0..90.0).contains(&out[a].theta_deg)
                && (90.0..180.0).contains(&out[b].theta_deg)
            {
                (a, b)
            } else if (0.0..90.0).contains(&out[b].theta_deg)
                && (90.0..180.0).contains(&out[a].theta_deg)
            {
                (b, a)
            } else {
                continue;
            };
            if (out[fi].theta_deg + out[bi].theta_deg - 180.0).abs() > 5.0
                || out[fi].frame.origin.x * out[fi].frame.lat.x >= 0.0
            {
                continue;
            }
            let (xmin_f, _) = drafted_x_bounds(mesh, fi, out[fi].mirrored);
            let (_, xmax_b) = drafted_x_bounds(mesh, bi, out[bi].mirrored);
            let r_old = out[fi].radius;
            let t_f_out = out[fi].theta_deg.to_radians() + (xmin_f - out[fi].x0) / r_old;
            let t_b_out = out[bi].theta_deg.to_radians() + (xmax_b - out[bi].x0) / r_old;
            let overlap = t_b_out - (t_f_out + TAU);
            if !overlap.is_finite() || overlap <= MAX_LEG_OUTSEAM_OVERLAP_RAD {
                continue;
            }
            let arc_out = (out[fi].x0 - xmin_f).max(0.0) + (xmax_b - out[bi].x0).max(0.0);
            let ox = out[fi].frame.origin.x.abs();
            let mut r_new = r_old;
            for _ in 0..8 {
                let mid = det::asin((ox / r_new).min(1.0));
                let avail = PI + 2.0 * mid + TARGET_LEG_OUTSEAM_OVERLAP_RAD;
                r_new = (arc_out / avail).max(r_old);
            }
            let mid_deg = det::asin((ox / r_new).min(1.0)).to_degrees();
            out[fi].radius = r_new;
            out[bi].radius = r_new;
            out[fi].theta_deg = mid_deg;
            out[bi].theta_deg = 180.0 - mid_deg;
        }
    }
}

/// Minimum ankle clearance (mm) retained when lowering a deeply bloused leg cuff (`ftx-wecx`).
const CUFF_ANKLE_CLEAR_MM: f64 = 15.0;

/// When a gathered leg panel's hem starts more than `1.5 × cuff_height` below the top of the short
/// leg cuff it sews to (deep blousing such as `blouse_drop = 60 mm` into a 30 mm calf cuff),
/// `presew`'s seam midpoint pulls `cuff/top` down past `cuff/bottom` while `cuff_end` pins the
/// cuff's original height, inverting the cuff onto itself (`ftx-wecx`). Lower the cuff's start
/// height only by the excess above `0.5 × cuff_height` (so the gathered leg hem starts cleanly
/// above `cuff/bottom`), never below `ankle + 15 mm`. What the ankle keeps the cuff from giving, the leg
/// gives: its start is squeezed below the crotch until the hem is there (`ftx-y2sp`), by at most half that
/// length. Standard blousing (`40 mm` into a `30 mm` cuff: `1.33×`) at the calf stays untouched.
fn clear_bloused_leg_cuffs(
    mesh: &GarmentMesh,
    part_names: &[&str],
    part_keys: &[String],
    frames: &dyn PartFrames,
    out: &mut [WrapPlacement],
) {
    let mut shift = vec![0.0_f64; out.len()];
    let mean_y = |verts: &[usize]| -> Option<f64> {
        if verts.is_empty() {
            return None;
        }
        let sum: f64 = verts.iter().map(|&v| mesh.verts2d[v].y).sum();
        Some(sum / verts.len() as f64)
    };
    for seam in &mesh.seams {
        let (Some(&va), Some(&vb)) = (seam.side_a.first(), seam.side_b.first()) else {
            continue;
        };
        let (ia, ib) = (mesh.owner[va], mesh.owner[vb]);
        if ia == ib
            || part_names[ia] != "leg"
            || part_names[ib] != "leg"
            || out[ia].mirrored != out[ib].mirrored
            || out[ia].own_side_left != out[ib].own_side_left
        {
            continue;
        }
        let (ya_min, ya_max) = y_bounds(mesh, ia);
        let (yb_min, yb_max) = y_bounds(mesh, ib);
        let (ha, hb) = (ya_max - ya_min, yb_max - yb_min);
        let (leg_i, cuff_i, leg_side, cuff_side, leg_ymin, leg_h, cuff_ymin, cuff_ymax, cuff_h) =
            if hb > 0.0 && hb < 120.0 && ha > 2.0 * hb {
                (
                    ia,
                    ib,
                    &seam.side_a,
                    &seam.side_b,
                    ya_min,
                    ha,
                    yb_min,
                    yb_max,
                    hb,
                )
            } else if ha > 0.0 && ha < 120.0 && hb > 2.0 * ha {
                (
                    ib,
                    ia,
                    &seam.side_b,
                    &seam.side_a,
                    yb_min,
                    hb,
                    ya_min,
                    ya_max,
                    ha,
                )
            } else {
                continue;
            };
        let (Some(leg_y), Some(cuff_y)) = (mean_y(leg_side), mean_y(cuff_side)) else {
            continue;
        };
        if leg_y > leg_ymin + 0.15 * leg_h || cuff_y < cuff_ymax - 0.15 * cuff_h {
            continue;
        }
        let h_cuff_top = out[cuff_i].h0 + cuff_y;
        let h_leg_hem = out[leg_i].h0 + leg_y;
        let drop = h_cuff_top - h_leg_hem;
        if !drop.is_finite() || drop <= 1.5 * cuff_h {
            continue;
        }
        let want = drop - 0.5 * cuff_h;
        let clamped = if let Some(ankle_h) = frames.landmark_h(&part_keys[cuff_i], "ankle") {
            let max_shift =
                ((out[cuff_i].h0 + cuff_ymin) - (ankle_h + CUFF_ANKLE_CLEAR_MM)).max(0.0);
            want.min(max_shift)
        } else {
            want
        };
        shift[cuff_i] = shift[cuff_i].max(clamped);
        if want > clamped
            && let Some(crotch_h) = frames.landmark_h(&part_keys[leg_i], "crotch")
        {
            let crotch_y = crotch_h - out[leg_i].h0;
            let below = crotch_y - leg_ymin;
            if below > 0.0 {
                out[leg_i].hem_lift = Some(HemLift {
                    crotch_y,
                    hem_y: leg_ymin,
                    lift: (want - clamped).min(0.5 * below),
                });
            }
        }
    }
    for (k, &s) in shift.iter().enumerate() {
        if s > 0.0 {
            out[k].h0 -= s;
        }
    }
}

/// Wrapped start positions (m) of every mesh vertex.
#[must_use]
pub fn wrapped_positions(mesh: &GarmentMesh, placements: &[WrapPlacement]) -> Vec<Vec3> {
    let mut x = vec![Vec3::ZERO; mesh.verts2d.len()];
    for (k, p) in placements.iter().enumerate() {
        let (lo, hi) = mesh.inst_range[k];
        x[lo..hi].copy_from_slice(&wrap_points(&mesh.verts2d[lo..hi], p));
    }
    x
}

/// The arm each sleeve in [`wrapped_positions`] is wrapped about, for the pre-sew (spec 04 §4.2): none for a torso
/// piece or a level one, and none for a leg, whose ankle-length trousers start crossed when their rows are rings.
#[must_use]
pub fn limb_wraps(
    pattern: &Pattern,
    mesh: &GarmentMesh,
    placements: &[WrapPlacement],
) -> Vec<LimbWrap> {
    let on_arm = |k: usize| {
        pattern
            .instance(&mesh.instances[k])
            .is_some_and(|i| pattern.raw()["pieces"][i.piece_index]["placement"]["part"] == "arm")
    };
    placements
        .iter()
        .enumerate()
        .filter(|&(k, p)| p.plane_y0.is_none() && on_arm(k))
        .map(|(instance, p)| {
            let frame = if p.mirrored {
                reflected(p.frame)
            } else {
                p.frame
            };
            LimbWrap {
                instance,
                origin: frame.origin * MM,
                up: frame.up,
                radius: p.radius * MM,
            }
        })
        .collect()
}

/// Each instance's rest coordinates in metres with its grainline along +u (a rotation; `sim_scale`
/// and mirroring are already in the mesh, so the grain is scaled and mirrored the same way).
fn grain_rest(pattern: &Pattern, mesh: &GarmentMesh, required: bool) -> Result<Vec<Vec2>, Refusal> {
    let mut rest = vec![Vec2::ZERO; mesh.verts2d.len()];
    for (k, id) in mesh.instances.iter().enumerate() {
        let inst = pattern
            .instance(id)
            .ok_or_else(|| bad(format!("mesh refers to missing pattern instance {id}")))?;
        let piece = &pattern.raw()["pieces"][inst.piece_index];
        let mut d = crate::material::grain_direction(piece, required)?;
        if inst.mirrored {
            d.x = -d.x;
        }
        let (s, c) = if d.norm() > 0.0 {
            det::sin_cos(-det::atan2(d.y, d.x))
        } else {
            (0.0, 1.0)
        };
        let (lo, hi) = mesh.inst_range[k];
        for i in lo..hi {
            let p = mesh.verts2d[i] * 1e-3;
            rest[i] = Vec2::new(c * p.x - s * p.y, s * p.x + c * p.y);
        }
    }
    Ok(rest)
}

/// A garment ready to drape: the mesh, its start state, the weld map and the solver.
pub struct Scene {
    /// The garment mesh.
    pub mesh: GarmentMesh,
    /// Each instance's wrap placement.
    pub placements: Vec<WrapPlacement>,
    /// The kinematic start state.
    pub start: StartState,
    /// Welded index of each mesh vertex.
    pub weld: Vec<usize>,
    /// Triangles dropped because welding collapsed them.
    pub collapsed: usize,
    /// Source instance of each retained solver triangle (indexes `mesh.instances`), after collapse.
    pub triangle_owner: Vec<usize>,
    /// Start crossings untangled, per round.
    pub untangled: Vec<usize>,
    /// Rejected final relaxation count when an earlier contact-clear start was selected.
    /// `start.relax_iterations` and `start.block_p95` describe the accepted checkpoint.
    pub start_backtracked_from: Option<usize>,
    /// Own-side leg start repair, as moved welded vertices and maximum displacement in mm.
    pub start_leg_separation: Option<(usize, f64)>,
    /// Lapped mirrored torso layer start repair, as moved welded vertices and max displacement in mm.
    pub start_lap_separation: Option<(usize, f64)>,
    /// A layered outfit's garment-layer start repair (lapped fronts included), as welded-vertex moves summed over
    /// its passes and the largest single displacement in mm.
    pub start_layer_separation: Option<(usize, f64)>,
    /// Local fold and display clearance recovery, as welded vertices moved and maximum move (mm).
    pub start_local_repair: Option<(usize, f64)>,
    /// The separation (m) at which the layers were held through a second relaxation, when the ordinary start
    /// and its repairs all crossed. Unset when the caller asked for self-repulsion.
    pub start_repulsion_repair: Option<f64>,
    /// Start repairs that were tried and refused, in words, for the refusal of the start they could not replace.
    pub start_repairs_refused: Vec<String>,
    /// Why the start was refused with its local folds undone too. Kept apart from `start_repairs_refused`,
    /// whose entries also rule out relaxing again with the layers held apart.
    pub start_fold_refused: Option<String>,
    /// The cloth offset the contact ramps up to (m).
    pub target_thickness: f64,
    /// The solver (positions are the welded vertices).
    pub solver: Solver,
    /// The casing elastic's rings (fold, seam line) as ranges of the model's `elastics`; empty without one.
    pub elastic_rings: Vec<std::ops::Range<usize>>,
    /// Independent casing ownership and load domains; ring ranges index `elastic_rings`.
    pub elastic_groups: Vec<ElasticGroup>,
    /// Classified folded-hem and seam-allowance construction field when opt-in construction
    /// mechanics (FTX-27d) were applied; `None` for default single-ply scenes.
    pub construction_field: Option<ConstructionField>,
    /// Number of solver hinges with non-zero authored rest dihedral angles `θ₀` from pattern
    /// `crease_angle_deg` annotations (`0` when no creases are declared).
    pub authored_crease_hinges: usize,
}

#[derive(Clone, Debug)]
/// Independent ring ranges and the physical mass domain used only for the casing's grip estimate.
pub struct ElasticGroup {
    /// Resolved source instance and relaxed length.
    pub casing: ElasticCasing,
    /// This casing's consecutive ranges in `Scene::elastic_rings`.
    pub rings: std::ops::Range<usize>,
    /// Unique welded vertices touched by the load domain, in fixed solver order. A seam vertex can
    /// also carry other instances' mass; summing its entire mass is NOT this domain's weight.
    pub loaded_vertices: Vec<usize>,
    /// Retained source-triangle mass in the declared load domain, kg, excluding accessory shares.
    pub loaded_cloth_mass_kg: f64,
    /// Accessory mass allocated to declared source instances, kg, even at shared seam vertices.
    pub loaded_attached_mass_kg: f64,
    /// Sum of this domain's actual nodal mass contributions, kg. Welding does not expand the scope.
    pub loaded_mass_kg: f64,
}

impl Scene {
    /// Positions of every mesh vertex (m).
    #[must_use]
    pub fn positions(&self) -> Vec<Vec3> {
        self.weld.iter().map(|&w| self.solver.x[w]).collect()
    }
}

/// Axial stiffness of a casing elastic (N): a soft knit elastic, 10 % stretch under 1.5 N. Chosen, not
/// measured; KAT 7's ladder separates gripping from slack elastics with it.
pub const ELASTIC_EA: f64 = 15.0;

/// An elastic in a casing (plan §11.2 "Elastic"): the casing instance, the relaxed elastic length (m) and
/// its axial stiffness EA (N).
#[derive(Clone, Debug, PartialEq)]
pub struct ElasticCasing {
    /// The casing instance (its fold, the `top` edge, and its seam line carry the elastic).
    pub instance: String,
    /// Relaxed elastic length (m).
    pub length: f64,
    /// Axial stiffness EA (N).
    pub ea: f64,
    /// Independent finished-band evidence, when selected; absent retains caller-specified EA.
    pub material: Option<ElasticBand>,
    /// Physical instances whose simulated inertia is compared with this casing's ideal-ring grip.
    /// This comparison does not infer load transfer between independent garments or casings.
    pub load_instances: Vec<String>,
}

/// Compatibility helper returning exactly one resolved casing, or None on absence/refusal.
/// Production consumers must use [`elastic_casings`] to retain structured evidence refusals.
#[must_use]
pub fn elastic_casing(pattern: &Pattern, ea: f64) -> Option<ElasticCasing> {
    let mut casings = elastic_casings(pattern, ea).ok()?;
    (casings.len() == 1).then(|| casings.remove(0))
}

// Only the historical geometry convention; never resolves or defaults an explicitly selected band.
fn legacy_casing(pattern: &Pattern, ea: f64) -> Option<ElasticCasing> {
    let raw = pattern.raw();
    let cut = raw["meta"]["solved"]["elastic_cut_mm"].as_f64()?;
    let overlap = raw["meta"]["style"]["elastic_overlap"]
        .as_f64()
        .unwrap_or(0.0);
    let length = (cut - overlap) * MM;
    if !(length > 0.0 && ea > 0.0 && ea.is_finite()) {
        return None;
    }
    let piece = raw["pieces"]
        .as_array()?
        .iter()
        .find(|p| p["role"] == "waistband")?;
    let mut casings = pattern
        .instances
        .iter()
        .filter(|i| piece["id"] == i.piece.as_str());
    let instance = casings.next()?.id.clone();
    if casings.next().is_some() {
        return None;
    }
    Some(ElasticCasing {
        instance,
        length,
        ea,
        material: None,
        load_instances: pattern.instances.iter().map(|i| i.id.clone()).collect(),
    })
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct DeclaredCasing {
    instance: String,
    relaxed_m: f64,
    load_instances: Vec<String>,
    #[serde(default)]
    elastic_material: Option<ftx_pattern::material_catalog::Selection>,
}

fn band(raw: &Value) -> Result<ElasticBand, Refusal> {
    let selection = serde_json::from_value(raw.clone())
        .map_err(|e| bad(format!("elastic_material selection: {e}")))?;
    ElasticBand::resolve(&ftx_pattern::textile_import::catalog()?, &selection)
}

/// Resolve source-preserving, explicitly scoped casings or the original single-waistband convention.
/// A selected finished band supplies its own EA; positive caller EA is not a multiplier or override.
/// Explicit declarations are validated even when caller EA is zero, which disables all casing rings.
///
/// # Errors
/// Ambiguous legacy/explicit declarations, duplicate or inactive casings, invalid lengths or load scopes.
pub fn elastic_casings(pattern: &Pattern, ea: f64) -> Result<Vec<ElasticCasing>, Refusal> {
    let solved = &pattern.raw()["meta"]["solved"];
    let Some(raw) = solved.get("elastic_casings") else {
        let Some(selected) = solved.get("elastic_material") else {
            return Ok(legacy_casing(pattern, ea).into_iter().collect());
        };
        Refusal::finite("elastic stiffness switch", ea)?;
        if ea < 0.0 {
            return Err(bad("elastic stiffness switch must be nonnegative".into()));
        }
        let material = band(selected)?;
        let mut casing = legacy_casing(pattern, material.axial_stiffness_n()).ok_or_else(|| {
            bad("selected elastic band needs a valid single legacy casing".into())
        })?;
        let instance = pattern
            .instance(&casing.instance)
            .expect("legacy casing instance");
        let piece = &pattern.raw()["pieces"][instance.piece_index];
        if piece["sim"] == false || !truthy(&piece["placement"]) {
            return Err(bad(
                "selected elastic band needs an active placed casing".into()
            ));
        }
        casing.material = Some(material);
        return Ok(if ea == 0.0 { Vec::new() } else { vec![casing] });
    };
    if solved.get("elastic_cut_mm").is_some() || solved.get("elastic_material").is_some() {
        return Err(bad(
            "explicit casings cannot also declare legacy elastic_cut_mm or elastic_material".into(),
        ));
    }
    let entries = raw
        .as_array()
        .ok_or_else(|| bad("elastic_casings must be a list".into()))?;
    if entries.is_empty() || entries.len() > 64 {
        return Err(bad("elastic_casings needs 1..64 independent casings".into()));
    }
    Refusal::finite("elastic stiffness", ea)?;
    if ea < 0.0 {
        return Err(bad("elastic stiffness must be nonnegative".into()));
    }
    let mut seen = BTreeSet::new();
    let mut casings = Vec::new();
    for entry in entries {
        if entry.get("elastic_material").is_some_and(Value::is_null) {
            return Err(bad("elastic_material must be a selection, not null".into()));
        }
        let entry: DeclaredCasing =
            serde_json::from_value(entry.clone()).map_err(|e| bad(e.to_string()))?;
        let instance = pattern
            .instance(&entry.instance)
            .ok_or_else(|| bad(format!("unknown casing instance {}", entry.instance)))?;
        let piece = &pattern.raw()["pieces"][instance.piece_index];
        if !seen.insert(entry.instance.clone())
            || piece["sim"] == false
            || !truthy(&piece["placement"])
        {
            return Err(bad(
                "casings must name distinct active placed instances".into()
            ));
        }
        if !entry.relaxed_m.is_finite() || entry.relaxed_m <= 0.0 {
            return Err(bad("casing relaxed_m must be finite and positive".into()));
        }
        let mut loads = BTreeSet::new();
        if entry.load_instances.is_empty() || entry.load_instances.len() > pattern.instances.len() {
            return Err(bad(
                "casing needs a bounded nonempty load_instances list".into()
            ));
        }
        for id in &entry.load_instances {
            let target = pattern
                .instance(id)
                .ok_or_else(|| bad("casing load_instances must be known and unique".into()))?;
            if !loads.insert(id) {
                return Err(bad("casing load_instances must be known and unique".into()));
            }
            let piece = &pattern.raw()["pieces"][target.piece_index];
            if piece["sim"] == false || !truthy(&piece["placement"]) {
                return Err(bad(
                    "explicit casing loads must name active placed instances".into(),
                ));
            }
        }
        if !loads.contains(&entry.instance) {
            return Err(bad(
                "casing load_instances must include its own instance".into()
            ));
        }
        // Resolve even when disabled; the global switch cannot authorize stale or missing evidence.
        let material = entry
            .elastic_material
            .as_ref()
            .map(|selection| {
                ElasticBand::resolve(&ftx_pattern::textile_import::catalog()?, selection)
            })
            .transpose()?;
        if ea > 0.0 {
            casings.push(ElasticCasing {
                instance: entry.instance,
                length: entry.relaxed_m,
                ea: material.as_ref().map_or(ea, ElasticBand::axial_stiffness_n),
                material,
                load_instances: entry.load_instances,
            });
        }
    }
    Ok(casings)
}

/// `pattern` with the casing piece simulated at its cut length (its `sim_scale` along the band set to 1):
/// the elastic, not a shrunken casing, draws it to the waist.
#[must_use]
pub fn casing_at_cut_length(pattern: &Pattern, casing: &ElasticCasing) -> Pattern {
    casings_at_cut_length(pattern, std::slice::from_ref(casing))
}

/// Restore every declared casing's cut geometry without changing other simulated piece scales.
#[must_use]
pub fn casings_at_cut_length(pattern: &Pattern, casings: &[ElasticCasing]) -> Pattern {
    let mut raw = pattern.raw().clone();
    for casing in casings {
        let piece = pattern.instance(&casing.instance).map(|i| i.piece_index);
        if let Some(sc) = piece.and_then(|p| raw["pieces"][p].get_mut("sim_scale"))
            && let Some(x) = sc.get_mut(0)
        {
            *x = Value::from(1.0);
        }
    }
    Pattern::new(raw)
}

/// The casing's elastic as two rings of tension-only segments, along its fold (the `top` edge) and along
/// its seam line (every other edge but the `end_*` ones), each with half the stiffness: an elastic in a
/// narrow channel gathers the whole channel. A ring on the fold alone left the seam line near its cut
/// length (on the 92 cm trousers a cone 100 mm wider at the seam, the trousers hanging 12 mm lower). Each
/// ring's rest is its flat length scaled to the elastic's.
fn elastic_rings_of(
    mesh: &GarmentMesh,
    weld: &[usize],
    casing: &ElasticCasing,
) -> Result<Vec<Vec<ElasticSegment>>, Refusal> {
    let edges: Vec<(&str, &Vec<usize>)> = mesh
        .index
        .iter()
        .filter(|((inst, _), _)| *inst == casing.instance)
        .map(|((_, edge), path)| (edge.as_str(), path))
        .collect();
    let fold: Vec<&Vec<usize>> = edges
        .iter()
        .filter(|(e, _)| *e == "top")
        .map(|(_, p)| *p)
        .collect();
    let seam: Vec<&Vec<usize>> = edges
        .iter()
        .filter(|(e, _)| *e != "top" && !e.starts_with("end"))
        .map(|(_, p)| *p)
        .collect();
    [("top edge", fold), ("seam line", seam)]
        .into_iter()
        .map(|(what, paths)| elastic_ring(mesh, weld, casing, what, &paths))
        .collect()
}

fn elastic_ring(
    mesh: &GarmentMesh,
    weld: &[usize],
    casing: &ElasticCasing,
    what: &str,
    paths: &[&Vec<usize>],
) -> Result<Vec<ElasticSegment>, Refusal> {
    let mut segments = Vec::new();
    for path in paths {
        for w in path.windows(2) {
            let (a, b) = (weld[w[0]], weld[w[1]]);
            if a != b {
                segments.push((a, b, (mesh.verts2d[w[1]] - mesh.verts2d[w[0]]).norm() * MM));
            }
        }
    }
    // a closed ring: every welded vertex on exactly two segments
    let mut degree: BTreeMap<usize, usize> = BTreeMap::new();
    for &(a, b, _) in &segments {
        *degree.entry(a).or_default() += 1;
        *degree.entry(b).or_default() += 1;
    }
    if segments.len() < 3 || degree.values().any(|&d| d != 2) {
        return Err(bad(format!(
            "the casing {}'s {what} does not close into a ring (are its ends sewn?)",
            casing.instance
        )));
    }
    let total_length: f64 = segments.iter().map(|s| s.2).sum();
    if !total_length.is_finite() || total_length <= 0.0 {
        return Err(bad(format!(
            "the casing {}'s {what} has zero or non-finite perimeter",
            casing.instance
        )));
    }
    let scale = casing.length / total_length;
    if !scale.is_finite() {
        return Err(bad(format!(
            "the casing {}'s {what} elastic length scale overflows",
            casing.instance
        )));
    }
    Ok(segments
        .into_iter()
        .map(|(a, b, l)| ElasticSegment {
            v: [a, b],
            rest: l * scale,
            ea: casing.ea / 2.0,
        })
        .collect())
}

/// Opt-in scene-assembly mechanics and start-state options (FTX-27d, FTX-27g).
///
/// Default leaves every legacy mesh, start state, cloth mass, and hinge bending bit-identical.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SceneBuildOptions {
    /// Opt-in folded-hem and sewn seam-allowance mass and bending multipliers (FTX-27d).
    #[serde(
        default,
        skip_serializing_if = "ConstructionMechanicsOptions::is_default"
    )]
    pub construction: ConstructionMechanicsOptions,
    /// Opt-in bounded cloth–cloth and body-feature separation during start-state relaxation.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_self_repulsion: Option<SelfRepulsionOptions>,
}

impl SceneBuildOptions {
    /// True when all fields equal the legacy no-op default.
    #[must_use]
    pub fn is_default(&self) -> bool {
        self.construction.is_default() && self.start_self_repulsion.is_none()
    }

    /// Validates all configured scene-build options fail-closed.
    ///
    /// # Errors
    /// As [`ConstructionMechanicsOptions::validate`] and [`SelfRepulsionOptions::validate`].
    pub fn validate(&self) -> Result<(), Refusal> {
        self.construction.validate()?;
        if let Some(repulsion) = self.start_self_repulsion {
            repulsion.validate()?;
        }
        Ok(())
    }
}

/// Builds the scene: mesh → placements → start state against `skin` → weld → cloth model → solver with
/// contact over the skin (no gravity yet).
///
/// # Errors
/// Any refusal from body-surface admission, placement, the start state, the cloth model or contact
/// set-up. Before placement, the body must pass an exact self-intersection audit within 1,000,000
/// overlapping triangle pairs. This admits valid open surfaces but does not certify anatomy.
#[allow(clippy::too_many_arguments)]
pub fn build_scene(
    pattern: &Pattern,
    mesh: GarmentMesh,
    frames: &dyn PartFrames,
    skin_vertices: &[Vec3],
    skin_triangles: &[[usize; 3]],
    fabric: Fabric,
    compression: f64,
    contact: ContactParams,
    elastic: Option<&ElasticCasing>,
) -> Result<Scene, Refusal> {
    build_scene_with_options(
        pattern,
        mesh,
        frames,
        skin_vertices,
        skin_triangles,
        fabric,
        compression,
        contact,
        elastic,
        SceneBuildOptions::default(),
    )
}

/// Builds the scene with opt-in construction mechanics and/or start-state self-repulsion.
/// Default [`SceneBuildOptions::default`] is bit-identical to [`build_scene`].
///
/// # Errors
/// As [`build_scene`], plus [`SceneBuildOptions::validate`] and construction-mechanics refusals.
#[allow(clippy::too_many_arguments)]
pub fn build_scene_with_options(
    pattern: &Pattern,
    mesh: GarmentMesh,
    frames: &dyn PartFrames,
    skin_vertices: &[Vec3],
    skin_triangles: &[[usize; 3]],
    fabric: Fabric,
    compression: f64,
    contact: ContactParams,
    elastic: Option<&ElasticCasing>,
    options: SceneBuildOptions,
) -> Result<Scene, Refusal> {
    if pattern.raw()["fabric"].get("material").is_some()
        || pattern.raw()["fabric"].get("material_id").is_some()
        || pattern.raw()["fabric"].get("interfaces").is_some()
        || pattern.raw()["pieces"]
            .as_array()
            .is_some_and(|ps| ps.iter().any(|p| p.get("fabric").is_some()))
    {
        return Err(bad(
            "characterized/per-piece fabrics require the resolved drape pipeline, not a uniform Fabric argument"
                .into(),
        ));
    }
    build_scene_inner(
        pattern,
        mesh,
        frames,
        skin_vertices,
        skin_triangles,
        fabric,
        compression,
        contact,
        elastic.map(std::slice::from_ref).unwrap_or(&[]),
        None,
        None,
        None,
        None,
        None,
        None,
        None,
        options,
        None,
    )
}

fn separate_leg_position_candidates(
    input: &[Vec3],
    owners: &[[bool; 3]],
    clearance_m: f64,
    spacing_m: f64,
) -> Vec<(Vec<Vec3>, usize, f64)> {
    let try_pass = |mid_x: &dyn Fn(Vec3) -> f64| -> Option<(Vec<Vec3>, usize, f64)> {
        let mut positions = input.to_vec();
        let (mut moved, mut max_move) = (0, 0.0_f64);
        let mut crossed = false;
        for (p, &owner) in positions.iter_mut().zip(owners) {
            let sign = match owner {
                [true, false, false] => -1.0,
                [false, true, false] => 1.0,
                _ => continue, // Includes the seam joining left to right and attachments to the torso.
            };
            let mid = mid_x(*p);
            let on_side = sign * (p.x - mid);
            crossed |= on_side < 0.0;
            let delta = clearance_m * 0.5 - on_side;
            if delta > spacing_m {
                return None;
            }
            if delta > 0.0 {
                p.x = mid + sign * clearance_m * 0.5;
                moved += 1;
                max_move = max_move.max(delta);
            }
        }
        crossed.then_some((positions, moved, max_move))
    };
    let mut out = Vec::new();
    if let Some(result) = try_pass(&|_| 0.0) {
        out.push(result);
    }
    // When a shared left/right seam (such as center-front/center-back near a gathered waistband)
    // sits past x = 0, single-leg vertices beside it are still on their own side of the seam, or
    // may have crossed the shifted seam while remaining on the nominal side of x = 0. Measure
    // above the crotch fork against the nearest shared seam vertex in (y, z), while keeping x = 0
    // below the fork where the two leg tubes are separate.
    let seam_pts: Vec<Vec3> = input
        .iter()
        .zip(owners)
        .filter_map(|(&p, o)| (o[0] && o[1]).then_some(p))
        .collect();
    if !seam_pts.is_empty() {
        let seam_min_z = seam_pts.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        if let Some(seam_res) = try_pass(&|p| {
            if p.z <= seam_min_z {
                return 0.0;
            }
            let mut best_d2 = f64::INFINITY;
            let mut best_x = 0.0;
            for &q in &seam_pts {
                let dy = p.y - q.y;
                let dz = p.z - q.z;
                let d2 = dy * dy + dz * dz;
                if d2 < best_d2 {
                    best_d2 = d2;
                    best_x = q.x;
                }
            }
            best_x
        }) && out.first().is_none_or(|first| first.0 != seam_res.0)
        {
            out.push(seam_res);
        }
    }
    out
}

#[cfg(test)]
fn separate_leg_positions(
    input: &[Vec3],
    owners: &[[bool; 3]],
    clearance_m: f64,
    spacing_m: f64,
) -> Option<(Vec<Vec3>, usize, f64)> {
    separate_leg_position_candidates(input, owners, clearance_m, spacing_m)
        .into_iter()
        .next()
}

/// Each welded vertex's leg (right, left, neither), or `None` when the scene has no pair of opposing legs.
fn leg_side_owners(scene: &Scene) -> Option<Vec<[bool; 3]>> {
    let mut owners = vec![[false; 3]; scene.solver.x.len()];
    let mut legs = [false; 2];
    for (&owner, &weld) in scene.mesh.owner.iter().zip(&scene.weld) {
        let place = &scene.placements[owner];
        let side = if place.own_side {
            let side = usize::from(place.own_side_left || place.mirrored);
            legs[side] = true;
            side
        } else {
            2
        };
        owners[weld][side] = true;
    }
    (legs == [true, true]).then_some(owners)
}

/// Reapply the wrap's own-side placement only where every source of a weld belongs to one leg,
/// returning first the `x = 0` candidate and (when distinct) the shared-seam-midline candidate.
fn separated_leg_starts(
    scene: &Scene,
    clearance_m: f64,
    spacing_m: f64,
    plain: &[(usize, usize)],
) -> Vec<(StartState, usize, f64)> {
    let Some(owners) = leg_side_owners(scene) else {
        return Vec::new();
    };
    separate_leg_position_candidates(&scene.solver.x, &owners, clearance_m, spacing_m)
        .into_iter()
        .filter_map(|(positions, moved, max_move)| {
            let mut start = scene.start.clone();
            start.relaxed = scene.weld.iter().map(|&w| positions[w]).collect();
            let strain: Vec<_> =
                crate::start::edge_strain(&start.relaxed, &scene.mesh.verts2d, plain)
                    .into_iter()
                    .map(f64::abs)
                    .collect();
            *start.block_p95.last_mut()? = if strain.is_empty() {
                0.0
            } else {
                ftx_core::np::percentile(&strain, 95.0)
            };
            Some((start, moved, max_move / MM))
        })
        .collect()
}

/// Exact distance from 2D point `p` to triangle `[a, b, c]`, returning `(dist, barycentric_weights)`.
fn point_triangle_2d_closest(p: Vec2, tri: [Vec2; 3]) -> (f64, [f64; 3]) {
    let [a, b, c] = tri;
    let ab = b - a;
    let ac = c - a;
    let ap = p - a;
    let d1 = ab.dot(ap);
    let d2 = ac.dot(ap);
    if d1 <= 0.0 && d2 <= 0.0 {
        return ((p - a).norm(), [1.0, 0.0, 0.0]);
    }
    let bp = p - b;
    let d3 = ab.dot(bp);
    let d4 = ac.dot(bp);
    if d3 >= 0.0 && d4 <= d3 {
        return ((p - b).norm(), [0.0, 1.0, 0.0]);
    }
    let vc = d1 * d4 - d3 * d2;
    if vc <= 0.0 && d1 >= 0.0 && d3 <= 0.0 {
        let v = d1 / (d1 - d3);
        let q = a + ab * v;
        return ((p - q).norm(), [1.0 - v, v, 0.0]);
    }
    let cp = p - c;
    let d5 = ab.dot(cp);
    let d6 = ac.dot(cp);
    if d6 >= 0.0 && d5 <= d6 {
        return ((p - c).norm(), [0.0, 0.0, 1.0]);
    }
    let vb = d5 * d2 - d1 * d6;
    if vb <= 0.0 && d2 >= 0.0 && d6 <= 0.0 {
        let w = d2 / (d2 - d6);
        let q = a + ac * w;
        return ((p - q).norm(), [1.0 - w, 0.0, w]);
    }
    let va = d3 * d6 - d5 * d4;
    if va <= 0.0 && (d4 - d3) >= 0.0 && (d5 - d6) >= 0.0 {
        let w = (d4 - d3) / ((d4 - d3) + (d5 - d6));
        let q = b + (c - b) * w;
        return ((p - q).norm(), [0.0, 1.0 - w, w]);
    }
    let denom = 1.0 / (va + vb + vc);
    let v = vb * denom;
    let w = vc * denom;
    let u = 1.0 - v - w;
    (0.0, [u, v, w])
}

/// Separate lapped mirrored torso pairs (e.g., double-breasted fronts where a collar pulls the
/// outer `.L` neckline inward behind the inner `.R`'s unsewn free lap) so the outer panel stays
/// strictly radially outside the inner panel across their overlap without entering the body
/// (`ftx-etbo`). Operates on welded positions; every output still goes through full exact contact
/// and membrane-domain admission.
#[allow(clippy::too_many_arguments)]
fn separate_lapped_torso_positions(
    input: &[Vec3],
    weld: &[usize],
    mesh: &GarmentMesh,
    frame: &PartFrame,
    inner_inst: usize,
    outer_inst: usize,
    gap_m: f64,
    spacing_m: f64,
    tree: &NearestTree,
    tuck_inner: bool,
    outer_leg: bool,
    drawn_with_inner: &[bool],
) -> Option<(Vec<Vec3>, usize, f64)> {
    use std::f64::consts::TAU;
    let n_weld = input.len();
    let origin = frame.origin * MM;
    let cyl = |q: Vec3| -> (f64, f64, f64, Vec3) {
        let rel = q - origin;
        let h = rel.dot(frame.up);
        let f = rel.dot(frame.front);
        let l = rel.dot(frame.lat);
        let r = f.hypot(l);
        let theta = det::atan2(l, f);
        let er = if r > 1e-9 {
            (frame.front * f + frame.lat * l) * (1.0 / r)
        } else {
            frame.front
        };
        (theta, h, r, er)
    };
    let wrap_diff = |a: f64, b: f64| -> f64 {
        let mut d = (a - b).rem_euclid(TAU);
        if d > std::f64::consts::PI {
            d -= TAU;
        }
        d
    };

    // Track per-welded-vertex ownership (inner, outer, any-other-instance).
    let mut owners = vec![[false; 3]; n_weld];
    for (v, &w) in weld.iter().enumerate() {
        let inst = mesh.owner[v];
        if inst == inner_inst {
            owners[w][0] = true;
        } else if inst == outer_inst {
            owners[w][1] = true;
        } else if !drawn_with_inner[inst] {
            owners[w][2] = true;
        }
    }
    let collect_tris = |target: usize| -> Vec<[usize; 3]> {
        let mut out = Vec::new();
        for f in &mesh.faces {
            if mesh.owner[f[0]] != target {
                continue;
            }
            let t = f.map(|v| weld[v]);
            if t[0] != t[1] && t[1] != t[2] && t[0] != t[2] {
                out.push(t);
            }
        }
        out
    };
    let inner_tris = collect_tris(inner_inst);
    let mut outer_tris = collect_tris(outer_inst);
    // A leg panel's cloth between the legs has a thigh outside it: it is not around the inner panel, so it neither
    // tucks that panel nor is lifted over it, which would carry it through the thigh.
    let mut between = vec![false; n_weld];
    if outer_leg {
        let (mut hem, mut far) = (f64::INFINITY, 0.0_f64);
        for &w in inner_tris.iter().flatten() {
            let (_, h, r, _) = cyl(input[w]);
            hem = hem.min(h);
            far = far.max(r);
        }
        for (w, owner) in owners.iter().enumerate() {
            let (_, h, mut r, er) = cyl(input[w]);
            if !owner[1] || h < hem - 2.2 * spacing_m {
                continue;
            }
            while !between[w] && r < far {
                r += 5.0 * MM;
                between[w] = tree.signed_distance(origin + frame.up * h + er * r) < 0.0;
            }
        }
        outer_tris.retain(|t| t.iter().all(|&w| !between[w]));
    }
    if inner_tris.is_empty() || outer_tris.is_empty() {
        return None;
    }

    let mut pos = input.to_vec();
    let pad = 1.6 * spacing_m;
    let body_floor = crate::start::RELAX_CLEARANCE;

    let project_tri = |t: [usize; 3],
                       cyl_pts: &[(f64, f64, f64)],
                       th0: f64,
                       h0: f64,
                       r0: f64,
                       reach: f64|
     -> Option<[Vec2; 3]> {
        // A triangle wholly outside either strip cannot reach the query disk.
        // Test height before unwrapping, but test arc length only in the query's
        // chart so triangles spanning the back seam still reach both sides.
        let [a, b, c] = t.map(|v| cyl_pts[v].1 - h0);
        if (a > reach && b > reach && c > reach) || (a < -reach && b < -reach && c < -reach) {
            return None;
        }
        let d0 = wrap_diff(cyl_pts[t[0]].0, th0);
        // Reject triangles on the far side of the torso so a back triangle straddling θ = ±π
        // never unwraps across 0 and falsely matches a front vertex.
        if d0.abs() > 2.2 {
            return None;
        }
        let d1 = d0 + wrap_diff(cyl_pts[t[1]].0, cyl_pts[t[0]].0);
        let d2 = d0 + wrap_diff(cyl_pts[t[2]].0, cyl_pts[t[0]].0);
        let [u, v, w] = [d0 * r0, d1 * r0, d2 * r0];
        if (u > reach && v > reach && w > reach) || (u < -reach && v < -reach && w < -reach) {
            return None;
        }
        Some([Vec2::new(u, a), Vec2::new(v, b), Vec2::new(w, c)])
    };

    // Pass 1: Tuck unsewn overhanging `inner` vertices, and those sewn only to panels drawn in with
    // it, inward behind `outer` whenever `inner` sticks out ahead of `outer`, stopping at
    // `RELAX_CLEARANCE` outside the collision body.
    // Skipped (`tuck_inner` false) where the inner panel already lies on a layer it must not cross.
    let outer_cyl: Vec<(f64, f64, f64)> = pos
        .iter()
        .map(|&p| {
            let (th, h, r, _) = cyl(p);
            (th, h, r)
        })
        .collect();
    for (w, owner) in owners.iter().enumerate() {
        if !tuck_inner || *owner != [true, false, false] {
            continue;
        }
        let (th_v, h_v, r_v, er_v) = cyl(pos[w]);
        if r_v < 1e-4 {
            continue;
        }
        let mut r_outer_min = f64::INFINITY;
        for &t in &outer_tris {
            let Some(tri_uv) = project_tri(t, &outer_cyl, th_v, h_v, r_v, pad) else {
                continue;
            };
            let (d, weights) = point_triangle_2d_closest(Vec2::ZERO, tri_uv);
            if d <= pad {
                let r_o = outer_cyl[t[0]].2 * weights[0]
                    + outer_cyl[t[1]].2 * weights[1]
                    + outer_cyl[t[2]].2 * weights[2];
                r_outer_min = r_outer_min.min(r_o);
            }
        }
        if r_outer_min.is_finite() && r_v > r_outer_min - gap_m {
            let r_goal = (r_outer_min - gap_m).max(1e-3);
            let at_r = |r: f64| origin + frame.up * h_v + er_v * r;
            let cand = at_r(r_goal);
            let r_final = if tree.signed_distance(cand) >= body_floor {
                r_goal
            } else {
                let (mut lo, mut hi) = (r_goal, r_v);
                for _ in 0..8 {
                    let mid = 0.5 * (lo + hi);
                    if tree.signed_distance(at_r(mid)) >= body_floor {
                        hi = mid;
                    } else {
                        lo = mid;
                    }
                }
                hi
            };
            if r_final < r_v {
                pos[w] = at_r(r_final);
            }
        }
    }

    // Pass 2: Lift `outer` vertices radially outside updated `inner` across `inner`'s footprint,
    // holding full clearance out to `1.0 * spacing` and tapering the lift smoothly to `2.2 * spacing`
    // so silhouette triangles clear without a radial cliff.
    let inner_cyl: Vec<(f64, f64, f64)> = pos
        .iter()
        .map(|&p| {
            let (th, h, r, _) = cyl(p);
            (th, h, r)
        })
        .collect();
    let inner_flat = spacing_m;
    let outer_pad = 2.2 * spacing_m;
    for (w, owner) in owners.iter().enumerate() {
        if !owner[1] || owner[0] || between[w] {
            continue;
        }
        let (th_u, h_u, r_u, er_u) = cyl(pos[w]);
        if r_u < 1e-4 {
            continue;
        }
        let mut r_need = r_u;
        for &t in &inner_tris {
            let Some(tri_uv) = project_tri(t, &inner_cyl, th_u, h_u, r_u, outer_pad) else {
                continue;
            };
            let (d, weights) = point_triangle_2d_closest(Vec2::ZERO, tri_uv);
            if d < outer_pad {
                let r_i = inner_cyl[t[0]].2 * weights[0]
                    + inner_cyl[t[1]].2 * weights[1]
                    + inner_cyl[t[2]].2 * weights[2];
                let lift = (r_i + gap_m - r_u).max(0.0);
                let ramp = if d <= inner_flat {
                    1.0
                } else {
                    1.0 - (d - inner_flat) / (outer_pad - inner_flat)
                };
                r_need = r_need.max(r_u + ramp * lift);
            }
        }
        if r_need > r_u {
            pos[w] = origin + frame.up * h_u + er_u * r_need;
        }
    }

    let mut moved = 0usize;
    let mut max_move = 0.0_f64;
    for (a, b) in input.iter().zip(&pos) {
        let d = (*b - *a).norm();
        if d > 1e-9 {
            moved += 1;
            max_move = max_move.max(d);
        }
    }
    (moved > 0).then_some((pos, moved, max_move))
}

/// The piece key a layered outfit request (`outfit::Input::layered`) sets on each composed piece: its garment's place
/// from the innermost out (0 innermost). A source piece never carries it.
pub const OUTFIT_LAYER: &str = "outfit_layer";

/// The layered start repair's own refusal when no declared layer overlaps another (nothing was lifted or tried).
const NOTHING_TO_LIFT: &str = "the declared outfit layers have nothing to lift at this start";

/// The lapped mirrored torso pairs (inner, outer instance): the same pairs `layer_lapped_pairs` offset at wrap.
fn lapped_torso_pairs(scene: &Scene, pattern: &Pattern) -> Vec<(usize, usize)> {
    let mut pairs = Vec::new();
    for (k, id) in scene.mesh.instances.iter().enumerate() {
        let Some(inst) = pattern.instance(id) else {
            continue;
        };
        let piece = &pattern.raw()["pieces"][inst.piece_index];
        if piece["placement"]["part"].as_str() != Some("torso")
            || scene.placements[k].mirrored
            || scene.placements[k].plane_y0.is_some()
        {
            continue;
        }
        let Some(j) = (0..scene.mesh.instances.len()).find(|&j| {
            scene.placements[j].mirrored
                && pattern
                    .instance(&scene.mesh.instances[j])
                    .is_some_and(|other| other.piece_index == inst.piece_index)
        }) else {
            continue;
        };
        if scene.placements[j].radius > scene.placements[k].radius + 1e-6 {
            pairs.push((k, j));
        }
    }
    pairs
}

fn separated_lapped_torso_start(
    scene: &Scene,
    pattern: &Pattern,
    clearance_m: f64,
    spacing_m: f64,
    tree: &NearestTree,
    plain: &[(usize, usize)],
) -> Option<(StartState, usize, f64)> {
    let pairs: Vec<_> = lapped_torso_pairs(scene, pattern)
        .into_iter()
        .map(|(inner, outer)| (inner, outer, inner, true))
        .collect();
    separated_start(scene, pattern, &pairs, clearance_m, spacing_m, tree, plain)
}

/// The arm instance `k` wraps: 1 the right, 2 the left, 0 for a piece placed on any other part.
fn wrapped_arm(scene: &Scene, pattern: &Pattern, k: usize) -> usize {
    let Some(inst) = pattern.instance(&scene.mesh.instances[k]) else {
        return 0;
    };
    let piece = &pattern.raw()["pieces"][inst.piece_index];
    if piece["placement"]["part"].as_str() != Some("arm") {
        return 0;
    }
    let left = match physical_side(piece) {
        Ok(Some(side)) => side == Side::L,
        _ => scene.placements[k].mirrored,
    };
    1 + usize::from(left)
}

/// The part (`torso`, `arm`, `leg`) instance `k` is placed on.
fn placed_part<'a>(scene: &Scene, pattern: &'a Pattern, k: usize) -> Option<&'a str> {
    let inst = pattern.instance(&scene.mesh.instances[k])?;
    pattern.raw()["pieces"][inst.piece_index]["placement"]["part"].as_str()
}

/// The frame about which a start pass measures instance `k`'s cloth. A mirrored sleeve's own frame is the right arm's
/// and its finished wrap is reflected (see [`placements`]), so its cloth lies about the reflected frame.
fn pass_frame(scene: &Scene, pattern: &Pattern, k: usize) -> PartFrame {
    let place = &scene.placements[k];
    if place.mirrored && wrapped_arm(scene, pattern, k) != 0 {
        reflected(place.frame)
    } else {
        place.frame
    }
}

/// A layered outfit's start passes (pieces carrying [`OUTFIT_LAYER`]), as (inner, outer, frame instance, tuck the
/// inner): each outer garment's torso panels lifted radially outside every inner garment's cloth across their
/// overlap, and inner torso cloth sticking out ahead of them tucked behind, in the outer panel's own torso frame and from
/// the innermost layer out; each outer sleeve likewise over the inner sleeves on its own arm, in that arm's frame; each
/// outer trouser leg over the inner torso panels tucked into it, in their torso frame; then each lapped front lifted
/// outside its mirror without tucking the mirror inward (it already lies on the garments under it, and tucked it would
/// cross them). Empty for an unlayered pattern.
fn outfit_layer_passes(scene: &Scene, pattern: &Pattern) -> Vec<(usize, usize, usize, bool)> {
    let piece = |k: usize| {
        pattern
            .instance(&scene.mesh.instances[k])
            .map(|i| &pattern.raw()["pieces"][i.piece_index])
    };
    let layer = |k: usize| piece(k).and_then(|p| p[OUTFIT_LAYER].as_u64());
    let torso = |k: usize| placed_part(scene, pattern, k) == Some("torso");
    let leg = |k: usize| placed_part(scene, pattern, k) == Some("leg");
    let count = scene.mesh.instances.len();
    let arms: Vec<_> = (0..count).map(|k| wrapped_arm(scene, pattern, k)).collect();
    let mut layered = Vec::new();
    for outer in (0..count).filter(|&k| torso(k) || leg(k) || arms[k] != 0) {
        let Some(outer_layer) = layer(outer) else {
            continue;
        };
        for inner in 0..count {
            // An inner sleeve hangs beside an outer torso panel, not under it: lifted outside the sleeve, the panel
            // would wrap the arm. A leg goes over a torso panel tucked into it; one leg over another has no common axis.
            if arms[inner] == arms[outer]
                && (torso(inner) || !leg(outer))
                && layer(inner).is_some_and(|l| l < outer_layer)
            {
                layered.push((outer_layer, inner, outer));
            }
        }
    }
    if layered.is_empty() {
        return Vec::new();
    }
    layered.sort_unstable();
    // Under a torso panel only an inner torso panel is tucked: the tuck moves cloth toward the torso's axis, which for
    // a leg means into the other leg. A sleeve is tucked toward its own arm.
    let mut passes: Vec<_> = layered
        .iter()
        .map(|&(_, inner, outer)| {
            let frame = if leg(outer) { inner } else { outer };
            (inner, outer, frame, torso(inner) || arms[inner] != 0)
        })
        .collect();
    passes.extend(
        lapped_torso_pairs(scene, pattern)
            .into_iter()
            .map(|(inner, outer)| (inner, outer, inner, false)),
    );
    passes
}

/// The refusal of a layered outfit's start that has a garment inside one it is worn over: free of crossings, it would
/// drape that way to the end, since contact never lets two cloths change places. Each torso vertex of the outer
/// garment level with the inner garment's cloth, in its own panel's torso frame, is under it when some of that cloth
/// lies radially farther out; more than a quarter of them under is the wrong order. Inner sleeves are left out there,
/// since they hang outside an outer torso panel; each outer sleeve is compared with those on its own arm, about that
/// arm, and each outer trouser leg with the inner torso cloth, about the torso. `None` for an unlayered pattern.
pub(crate) fn reversed_outfit_layer(scene: &Scene, pattern: &Pattern) -> Option<Refusal> {
    let piece = |k: usize| {
        pattern
            .instance(&scene.mesh.instances[k])
            .map(|i| &pattern.raw()["pieces"][i.piece_index])
    };
    let layer = |k: usize| piece(k).and_then(|p| p[OUTFIT_LAYER].as_u64());
    let arm = |k: usize| wrapped_arm(scene, pattern, k);
    // (outer layer, inner layer, arm): (the inner garment, the outer garment, vertices under, vertices level with it)
    let mut found = std::collections::BTreeMap::new();
    let mut outers: Vec<_> = outfit_layer_passes(scene, pattern)
        .into_iter()
        .filter(|&(inner, outer, _, _)| layer(inner) < layer(outer))
        .map(|(_, outer, frame, _)| (outer, frame))
        .collect();
    outers.sort_unstable();
    outers.dedup_by_key(|&mut (outer, _)| outer);
    let turn = |a: f64| {
        let d = a.rem_euclid(std::f64::consts::TAU);
        if d > std::f64::consts::PI {
            d - std::f64::consts::TAU
        } else {
            d
        }
    };
    for (outer, frame) in outers {
        let leg = placed_part(scene, pattern, outer) == Some("leg");
        let frame = pass_frame(scene, pattern, frame);
        // Angle, height and radius of every welded vertex about the outer panel's torso or arm axis.
        let cyl: Vec<[f64; 3]> = scene
            .solver
            .x
            .iter()
            .map(|&q| {
                let rel = q - frame.origin * MM;
                let (f, l) = (rel.dot(frame.front), rel.dot(frame.lat));
                [det::atan2(l, f), rel.dot(frame.up), f.hypot(l)]
            })
            .collect();
        let mut own: Vec<usize> = scene
            .mesh
            .owner
            .iter()
            .zip(&scene.weld)
            .filter_map(|(&k, &w)| (k == outer).then_some(w))
            .collect();
        own.sort_unstable();
        own.dedup();
        let name = |k: usize| {
            let id = &scene.mesh.instances[k];
            id.split_once("::")
                .map_or(id.as_str(), |(garment, _)| garment)
        };
        for inner_layer in 0..layer(outer)? {
            let inner: Vec<_> = scene
                .mesh
                .faces
                .iter()
                .filter(|f| {
                    let k = scene.mesh.owner[f[0]];
                    layer(k) == Some(inner_layer)
                        && arm(k) == arm(outer)
                        && (!leg || placed_part(scene, pattern, k) == Some("torso"))
                })
                .collect();
            let Some(first) = inner.first() else {
                continue;
            };
            let entry = found
                .entry((layer(outer)?, inner_layer, arm(outer)))
                .or_insert_with(|| {
                    (
                        name(scene.mesh.owner[first[0]]),
                        name(outer),
                        0usize,
                        0usize,
                    )
                });
            for &w in &own {
                let [angle, height, radius] = cyl[w];
                let mut farthest = f64::NEG_INFINITY;
                for f in &inner {
                    let [a, b, c] = f.map(|v| cyl[scene.weld[v]]);
                    let [ha, hb, hc] = [a[1] - height, b[1] - height, c[1] - height];
                    if ha.min(hb).min(hc) > 0.0 || ha.max(hb).max(hc) < 0.0 {
                        continue;
                    }
                    // Unwrapped from the vertex, so a triangle across the back seam stays whole.
                    let ta = turn(a[0] - angle);
                    if ta.abs() > 2.2 {
                        continue;
                    }
                    let (tb, tc) = (ta + turn(b[0] - a[0]), ta + turn(c[0] - a[0]));
                    let area = (tb - ta) * (hc - ha) - (tc - ta) * (hb - ha);
                    if area.abs() < 1e-14 {
                        continue;
                    }
                    let u = (tb * hc - tc * hb) / area;
                    let v = (tc * ha - ta * hc) / area;
                    let t = 1.0 - u - v;
                    if u >= 0.0 && v >= 0.0 && t >= 0.0 {
                        farthest = farthest.max(u * a[2] + v * b[2] + t * c[2]);
                    }
                }
                if farthest.is_finite() {
                    entry.3 += 1;
                    entry.2 += usize::from(farthest > radius);
                }
            }
        }
    }
    found
        .into_iter()
        .find(|&(_, (_, _, under, level))| under * 4 > level)
        .map(|((_, _, arm), (inner, outer, under, level))| {
            let part = ["torso", "right sleeve", "left sleeve"][arm];
            Refusal::new(
                RefusalCode::IntersectingStart,
                format!(
                    "{outer} starts inside {inner}, which it is declared to be worn over: {inner} cloth lies \
                     outside {under} of the {level} {part} points of {outer} level with it"
                ),
            )
        })
}

/// Rounds in which [`relaxed_over_inner_layers`] lifts and relaxes each outer garment.
const OVER_LAYER_ROUNDS: usize = 12;

/// A layered outfit's welded start with each outer garment relaxed again over the garments inside it, from the
/// innermost out: its cloth is lifted outside theirs, then relaxed for one push-out interval while theirs stays where
/// it is, [`OVER_LAYER_ROUNDS`] times. The ordinary relaxation does not know one garment from another, so a close
/// jacket settles through fuller trousers, and a single lift out of that shape can leave it crossing them.
fn relaxed_over_inner_layers(
    scene: &Scene,
    pattern: &Pattern,
    passes: &[(usize, usize, usize, bool)],
    clearance_m: f64,
    spacing_m: f64,
    tree: &NearestTree,
    mut x: Vec<Vec3>,
) -> Vec<Vec3> {
    let layers: Vec<_> = scene
        .mesh
        .instances
        .iter()
        .map(|id| {
            let instance = pattern.instance(id)?;
            pattern.raw()["pieces"][instance.piece_index][OUTFIT_LAYER].as_u64()
        })
        .collect();
    let mut outer_layers: Vec<_> = passes
        .iter()
        .filter(|p| layers[p.0] < layers[p.1])
        .map(|p| layers[p.1])
        .collect();
    outer_layers.sort_unstable();
    outer_layers.dedup();
    for outer in outer_layers {
        let lifts: Vec<_> = passes
            .iter()
            .filter(|p| layers[p.1] == outer)
            .map(|&(inner, outer, frame, _)| (inner, outer, frame, false))
            .collect();
        for _ in 0..OVER_LAYER_ROUNDS {
            if let Some((lifted, _, _)) = separated_positions(
                scene,
                pattern,
                &lifts,
                clearance_m,
                spacing_m,
                tree,
                x.clone(),
            ) {
                x = lifted;
            }
            let loose = crate::start::relax(
                &scene.mesh,
                &scene.weld.iter().map(|&w| x[w]).collect::<Vec<_>>(),
                &scene.start.groups,
                tree,
                crate::start::RELAX_PUSH_OUT_ITERS,
                crate::start::RELAX_CLEARANCE,
                &scene.start.gather_weights,
            );
            for (v, &w) in scene.weld.iter().enumerate() {
                if layers[scene.mesh.owner[v]] == outer {
                    x[w] = loose[v];
                }
            }
        }
    }
    x
}

/// Separate (inner, outer, frame instance, tuck the inner) pairs in order on the welded start positions, each in the
/// cylindrical frame of its third instance, and re-record the start's strain; `None` when there is nothing to move.
fn separated_start(
    scene: &Scene,
    pattern: &Pattern,
    pairs: &[(usize, usize, usize, bool)],
    clearance_m: f64,
    spacing_m: f64,
    tree: &NearestTree,
    plain: &[(usize, usize)],
) -> Option<(StartState, usize, f64)> {
    let (positions, moved, max_move) = separated_positions(
        scene,
        pattern,
        pairs,
        clearance_m,
        spacing_m,
        tree,
        scene.solver.x.clone(),
    )?;
    let start = start_with_positions(&scene.start, scene, &positions, plain)?;
    Some((start, moved, max_move / MM))
}

/// The pairs separated in order on welded `positions`: the moved positions, the welded-vertex moves summed over the
/// pairs and the largest single move (m); `None` when there is nothing to move.
fn separated_positions(
    scene: &Scene,
    pattern: &Pattern,
    pairs: &[(usize, usize, usize, bool)],
    clearance_m: f64,
    spacing_m: f64,
    tree: &NearestTree,
    mut positions: Vec<Vec3>,
) -> Option<(Vec<Vec3>, usize, f64)> {
    if pairs.is_empty() {
        return None;
    }
    let gap_m = (clearance_m * 2.0).max(LAP_GAP_MM * MM);
    let count = scene.mesh.instances.len();
    let part = |k: usize| placed_part(scene, pattern, k);
    let layer = |k: usize| {
        let inst = pattern.instance(&scene.mesh.instances[k])?;
        pattern.raw()["pieces"][inst.piece_index][OUTFIT_LAYER].as_u64()
    };
    let mut total_moved = 0usize;
    let mut max_move = 0.0_f64;
    for &(inner_inst, outer_inst, frame_inst, tuck_inner) in pairs {
        // A torso panel of a garment tucked into trousers is drawn in with every seam it shares with its own garment:
        // left out, a side seam would stand as a ridge under the waistband and the front fold over at the armhole.
        let inner_layer = layer(inner_inst);
        let tucked = part(inner_inst) == Some("torso")
            && inner_layer.is_some()
            && layer(outer_inst) > inner_layer
            && (0..count).any(|k| part(k) == Some("leg") && layer(k) > inner_layer);
        let drawn: Vec<_> = (0..count)
            .map(|k| tucked && layer(k) == inner_layer)
            .collect();
        if let Some((next_pos, moved, mm_max)) = separate_lapped_torso_positions(
            &positions,
            &scene.weld,
            &scene.mesh,
            &pass_frame(scene, pattern, frame_inst),
            inner_inst,
            outer_inst,
            gap_m,
            spacing_m,
            tree,
            tuck_inner,
            part(outer_inst) == Some("leg"),
            &drawn,
        ) {
            positions = next_pos;
            total_moved += moved;
            max_move = max_move.max(mm_max);
        }
    }
    (total_moved > 0).then_some((positions, total_moved, max_move))
}

/// `base` with its relaxed positions replaced by welded `positions` and its last block's strain re-recorded.
fn start_with_positions(
    base: &StartState,
    scene: &Scene,
    positions: &[Vec3],
    plain: &[(usize, usize)],
) -> Option<StartState> {
    let mut start = base.clone();
    start.relaxed = scene.weld.iter().map(|&w| positions[w]).collect();
    let strain: Vec<_> = crate::start::edge_strain(&start.relaxed, &scene.mesh.verts2d, plain)
        .into_iter()
        .map(f64::abs)
        .collect();
    *start.block_p95.last_mut()? = if strain.is_empty() {
        0.0
    } else {
        ftx_core::np::percentile(&strain, 95.0)
    };
    Some(start)
}

/// Most mesh edges between two crossed faces for the crossing to be a fold about the cloth between them, which
/// smoothing opens. An underarm pocket of a sewn sleeve measures 2 to 4.
const FOLD_REACH: usize = 4;

/// Two crossed faces' vertices and those on the shortest mesh paths between them, or `None` when they lie more than
/// [`FOLD_REACH`] edges apart.
fn fold_vertices(
    cloth: &crate::contact::ClothTopology,
    a: [usize; 3],
    b: [usize; 3],
) -> Option<Vec<usize>> {
    use std::collections::btree_map::{BTreeMap, Entry};
    let steps = |face: [usize; 3]| {
        let mut at = BTreeMap::from(face.map(|v| (v, 0)));
        let mut edge = face.to_vec();
        for n in 1..=FOLD_REACH {
            let mut next = Vec::new();
            for &v in edge.iter().flat_map(|&v| &cloth.neighbours[v]) {
                if let Entry::Vacant(new) = at.entry(v) {
                    new.insert(n);
                    next.push(v);
                }
            }
            edge = next;
        }
        at
    };
    let (from, to) = (steps(a), steps(b));
    let through: Vec<_> = from
        .iter()
        .filter_map(|(&v, &n)| Some((n + to.get(&v)?, v)))
        .collect();
    let apart = through.iter().map(|&(n, _)| n).min()?;
    (apart <= FOLD_REACH).then(|| {
        through
            .into_iter()
            .filter_map(|(n, v)| (n == apart).then_some(v))
            .chain(a)
            .chain(b)
            .collect()
    })
}

/// Only unfold a crossing if its two faces are joined by a few mesh edges. Moving
/// arbitrary overlapping panels toward their own centres cannot decide layer order.
fn mark_crossed_folds(
    cloth: &crate::contact::ClothTopology,
    x: &[Vec3],
    active: &mut [bool],
    work: &mut crate::start::RepulsionWork,
) -> Result<bool, Refusal> {
    use ftx_core::intersection::{IntersectionKind, indexed_triangle_pair, validate_mesh};
    validate_mesh(x, &cloth.triangles)?;
    let boxes: Vec<_> = cloth
        .triangles
        .iter()
        .map(|t| crate::contact::aabb(&t.map(|v| x[v])))
        .collect();
    let index = crate::bvh::QueryBvh::build(&boxes);
    let mut candidates = Vec::new();
    let mut crossed = false;
    for (i, &bounds) in boxes.iter().enumerate() {
        index.query(bounds, &mut candidates);
        work.spend(candidates.len())?;
        for &j in &candidates {
            if j <= i || !crate::bvh::overlaps(bounds, boxes[j]) {
                continue;
            }
            let (a, b) = (cloth.triangles[i], cloth.triangles[j]);
            if indexed_triangle_pair(x, a, b) != Some(IntersectionKind::Crossing) {
                continue;
            }
            crossed = true;
            for v in fold_vertices(cloth, a, b).into_iter().flatten() {
                active[v] = true;
            }
        }
    }
    Ok(crossed)
}

/// How far [`local_start_repair`] may move a vertex, in mesh spacings.
const LOCAL_REPAIR_SPACINGS: f64 = 2.0;

/// Last kinematic retry, before initializing material history. The full scene rebuild
/// remains authoritative even when the mid-surfaces have stopped crossing. Layers that no longer cross
/// but lie closer than `separation` (m) are pushed apart last. The inner error says why no repaired
/// start was admitted.
#[allow(clippy::too_many_arguments)]
fn local_start_repair(
    scene: &Scene,
    plain: &[(usize, usize)],
    body: &NearestTree,
    mut x: Vec<Vec3>,
    spacing: f64,
    separation: f64,
    work: &mut crate::start::RepulsionWork,
    mut rebuild: impl FnMut(&StartState) -> Result<Scene, Refusal>,
) -> Result<Result<Scene, String>, Refusal> {
    let limit = LOCAL_REPAIR_SPACINGS * spacing;
    let mut why: Option<String> = None;
    let mut uncrossed: Option<Vec<Vec3>> = None;
    let cloth = &scene
        .solver
        .contact
        .as_ref()
        .expect("body contact exists")
        .cloth;
    let mut active = vec![false; x.len()];
    let displacement = |positions: &[Vec3]| {
        positions
            .iter()
            .zip(&scene.solver.x)
            .map(|(&p, &q)| (p - q).norm())
            .filter(|&d| d != 0.0)
            .fold((0, 0.0_f64), |(n, max), d| (n + 1, max.max(d)))
    };
    let too_far = |max: f64| {
        format!(
            "it takes a move of {:.1} mm, past the limit of two mesh spacings ({:.1} mm)",
            max / MM,
            limit / MM
        )
    };
    let mut attempt = |x: &[Vec3]| -> Result<Result<Scene, String>, Refusal> {
        let Some(start) = start_with_positions(&scene.start, scene, x, plain) else {
            return Ok(Err("the start was not relaxed".to_owned()));
        };
        let mut candidate = match rebuild(&start) {
            Ok(candidate) => candidate,
            Err(e)
                if matches!(
                    e.code,
                    RefusalCode::IntersectingStart | RefusalCode::IntersectingTrajectory
                ) =>
            {
                return Ok(Err(e.message));
            }
            Err(e) => return Err(e),
        };
        let (count, distance) = displacement(&candidate.solver.x);
        if distance > limit {
            return Ok(Err(too_far(distance)));
        }
        candidate.start_backtracked_from = scene.start_backtracked_from;
        candidate.start_layer_separation = scene.start_layer_separation;
        candidate.start_leg_separation = scene.start_leg_separation;
        candidate.start_local_repair = (count > 0).then_some((count, distance / MM));
        Ok(Ok(candidate))
    };
    for pass in 0..=8 {
        let (moves, max) = displacement(&x);
        if max > limit {
            why.get_or_insert_with(|| too_far(max));
            break;
        }
        if !mark_crossed_folds(cloth, &x, &mut active, work)? {
            if moves > 0 || scene.start_leg_separation.is_some() {
                match attempt(&x)? {
                    Ok(candidate) => return Ok(Ok(candidate)),
                    Err(refused) => why = Some(refused),
                }
            }
            uncrossed.get_or_insert_with(|| x.clone());
        }
        if pass == 8 || !active.contains(&true) {
            break;
        }
        // Include one ring once. Repeated dilation would smooth the rest of the sleeve.
        if pass == 0 {
            for (i, marked) in active.clone().into_iter().enumerate() {
                if marked {
                    for &v in &cloth.neighbours[i] {
                        active[v] = true;
                    }
                }
            }
        }
        let previous = x.clone();
        for (i, neighbours) in cloth.neighbours.iter().enumerate() {
            if active[i] {
                let centre = neighbours
                    .iter()
                    .fold(Vec3::ZERO, |sum, &v| sum + previous[v])
                    / neighbours.len() as f64;
                x[i] += (centre - previous[i]) * 0.5;
                body.push_out(&mut x[i..=i], crate::start::RELAX_CLEARANCE);
            }
        }
    }
    // Smoothing on would only draw such layers closer. From the first positions with nothing crossed,
    // every layer is on a known side of the next unless they touch, so the ones that are too close can be
    // pushed apart.
    if let Some(mut x) = uncrossed {
        for _ in 0..8 {
            let mut apart: Vec<_> = scene.weld.iter().map(|&w| x[w]).collect();
            if !crate::start::part_layers(
                &scene.mesh,
                &scene.start.groups,
                &mut apart,
                body,
                separation,
                work,
            )? {
                why = Some("layers touch, and nothing says which of them lies outside".to_owned());
                break;
            }
            let mut next = x.clone();
            for (&w, &p) in scene.weld.iter().zip(&apart) {
                next[w] = p;
            }
            if next == x {
                break;
            }
            x = next;
            let (_, max) = displacement(&x);
            if max > limit {
                why = Some(too_far(max));
                break;
            }
            match attempt(&x)? {
                Ok(candidate) => return Ok(Ok(candidate)),
                Err(refused) => why = Some(refused),
            }
        }
    }
    Ok(Err(why.unwrap_or_else(|| {
        "cloth still crosses that is not a fold between neighbours".to_owned()
    })))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn build_scene_resolved_with_options(
    pattern: &Pattern,
    mesh: GarmentMesh,
    frames: &dyn PartFrames,
    collision: (&[Vec3], &[[usize; 3]]),
    material: &crate::material::MaterialInputs,
    elastics: &[ElasticCasing],
    mut display_contact: Option<&mut crate::animation::ReplayContact>,
    options: SceneBuildOptions,
    recorded_start: Option<StartState>,
) -> Result<Scene, Refusal> {
    options.validate()?;
    let (skin_vertices, skin_triangles) = collision;
    let mut relaxation = StartRelaxation::new(options.start_self_repulsion)?;
    let build = |mesh, start, work: Option<&mut StartRelaxation>| {
        let mut scene = build_scene_inner(
            pattern,
            mesh,
            frames,
            skin_vertices,
            skin_triangles,
            material.fabric,
            material.options.compression,
            material.options.contact,
            elastics,
            material.piece_fabrics.as_deref(),
            material.response.as_ref(),
            material.piece_responses.as_deref(),
            material.knit.as_ref(),
            material.piece_knits.as_deref(),
            material.contact_materials.as_ref(),
            start,
            options,
            work,
        )?;
        // Constitutive memory binds to the selected strain transform. Apply it to every start
        // candidate before initialization, including contact-driven fallback rebuilds.
        scene.solver.model.compression_model = material.options.compression_model;
        scene.solver.model.check_membrane_domains(&scene.solver.x)?;
        Ok::<_, Refusal>(scene)
    };
    let recorded = recorded_start.is_some();
    let mut scene = build(mesh, recorded_start, Some(&mut relaxation))?;
    if let Some(params) = material.options.self_contact {
        let admit = |candidate: &Scene,
                     display: Option<&mut crate::animation::ReplayContact>|
         -> Result<(), Refusal> {
            candidate
                .solver
                .contact
                .as_ref()
                .expect("body contact exists")
                .clone()
                .with_self_contact(&candidate.solver.x, params)?;
            if let Some(display) = display {
                display.check(
                    &candidate.positions(),
                    &candidate.mesh.faces,
                    crate::animation::FOLD_FRAMES + crate::animation::ZIP_FRAMES - 1,
                )?;
            }
            // Relaxing can pull a close jacket through the fuller cloth it is worn over.
            match reversed_outfit_layer(candidate, pattern) {
                Some(reversed) if !recorded => Err(reversed),
                _ => Ok(()),
            }
        };
        match admit(&scene, display_contact.as_deref_mut()) {
            // A transferred state must pass unchanged. No search over alternative starts.
            Err(e) if recorded => return Err(e),
            Err(e)
                if matches!(
                    e.code,
                    RefusalCode::IntersectingStart | RefusalCode::IntersectingTrajectory
                ) =>
            {
                // Replay at existing push-out boundaries, preserving the original relaxation path.
                // Rebuilding rechecks body clearance, material domains and source-owned contact
                // before any constitutive history is initialized. The displayed body can retain
                // hands or feet omitted by the collider; every candidate must clear both surfaces.
                let rejected = scene
                    .start_backtracked_from
                    .unwrap_or(scene.start.relax_iterations);
                let tree = NearestTree::new(skin_vertices.to_vec(), skin_triangles.to_vec())?;
                let plain: Vec<_> = crate::start::face_edges(&scene.mesh.faces)
                    .into_iter()
                    .filter(|&(a, b)| {
                        scene.start.gather_weights[a] >= 1.0 && scene.start.gather_weights[b] >= 1.0
                    })
                    .collect();
                let mut rebuild = |start: &StartState| {
                    // Explicit checkpoints cannot start another relaxation/recovery path.
                    let candidate = build(scene.mesh.clone(), Some(start.clone()), None)?;
                    admit(&candidate, display_contact.as_deref_mut())?;
                    Ok(candidate)
                };
                let replacement = earlier_relaxed_start(
                    &scene.mesh,
                    &scene.start,
                    rejected,
                    &tree,
                    &mut relaxation,
                    &mut rebuild,
                )?;
                if let Some((_, mut candidate)) = replacement {
                    candidate.start_backtracked_from = Some(rejected);
                    scene = candidate;
                } else {
                    let mut next_scene = None;
                    for (start, moved, max_mm) in separated_leg_starts(
                        &scene,
                        params.thickness + params.dhat,
                        material.options.spacing * MM,
                        &plain,
                    ) {
                        match rebuild(&start) {
                            Ok(mut candidate) => {
                                candidate.start_backtracked_from = scene.start_backtracked_from;
                                candidate.start_leg_separation = Some((moved, max_mm));
                                next_scene = Some(candidate);
                                break;
                            }
                            Err(refusal)
                                if matches!(
                                    refusal.code,
                                    RefusalCode::IntersectingStart
                                        | RefusalCode::IntersectingTrajectory
                                ) => {}
                            Err(refusal) => return Err(refusal),
                        }
                    }
                    // A refused lapped-front separation is listed with the start's refusal, as a refused layering is.
                    let mut lap_refusal = None;
                    let mut fold_refusal: Option<String> = None;
                    if next_scene.is_none()
                        && let Some((start, moved, max_mm)) = separated_lapped_torso_start(
                            &scene,
                            pattern,
                            params.thickness + params.dhat,
                            material.options.spacing * MM,
                            &tree,
                            &plain,
                        )
                    {
                        match rebuild(&start) {
                            Ok(mut candidate) => {
                                candidate.start_backtracked_from = scene.start_backtracked_from;
                                candidate.start_lap_separation = Some((moved, max_mm));
                                next_scene = Some(candidate);
                            }
                            Err(refusal)
                                if matches!(
                                    refusal.code,
                                    RefusalCode::IntersectingStart
                                        | RefusalCode::IntersectingTrajectory
                                ) =>
                            {
                                lap_refusal = Some(format!(
                                    "The start with each lapped front lifted outside its mirror was refused too: {}",
                                    refusal.message
                                ));
                            }
                            Err(refusal) => return Err(refusal),
                        }
                    }
                    // A layered outfit: its garments' torso panels lifted over the garments under them, on the
                    // opposing legs as they lie and as the leg separation would part them (a garment draped alone
                    // can need either), first on the relaxed start, then on each earlier relaxation checkpoint
                    // (latest admitted wins), as a garment's own start can need one from before its legs crossed.
                    let passes = outfit_layer_passes(&scene, pattern);
                    let mut layer_refusal = None;
                    let mut layer_base = None;
                    if next_scene.is_none() && !passes.is_empty() {
                        let clearance = params.thickness + params.dhat;
                        let spacing = material.options.spacing * MM;
                        let legs = leg_side_owners(&scene);
                        // (the scene, the layer moves and largest move in mm, the leg moves and largest in mm)
                        type Layered = (Scene, usize, f64, usize, f64);
                        let mut layered =
                            |base: &StartState, welded: Vec<Vec3>| -> Result<Layered, Refusal> {
                                let mut bases = vec![(welded.clone(), 0usize, 0.0_f64)];
                                if let Some(owners) = &legs {
                                    bases.extend(separate_leg_position_candidates(
                                        &welded, owners, clearance, spacing,
                                    ));
                                }
                                let mut last =
                                    Refusal::new(RefusalCode::IntersectingStart, NOTHING_TO_LIFT);
                                for (positions, leg_moved, leg_max) in bases {
                                    let (positions, moved, max_move) = match separated_positions(
                                        &scene,
                                        pattern,
                                        &passes,
                                        clearance,
                                        spacing,
                                        &tree,
                                        positions.clone(),
                                    ) {
                                        Some(found) => found,
                                        None if leg_moved > 0 => (positions, 0, 0.0),
                                        None => continue,
                                    };
                                    let Some(start) =
                                        start_with_positions(base, &scene, &positions, &plain)
                                    else {
                                        continue;
                                    };
                                    match rebuild(&start) {
                                        Ok(built) => {
                                            return Ok((
                                                built,
                                                moved,
                                                max_move / MM,
                                                leg_moved,
                                                leg_max / MM,
                                            ));
                                        }
                                        Err(refusal)
                                            if matches!(
                                                refusal.code,
                                                RefusalCode::IntersectingStart
                                                    | RefusalCode::IntersectingTrajectory
                                            ) =>
                                        {
                                            last = refusal;
                                        }
                                        Err(refusal) => return Err(refusal),
                                    }
                                }
                                Err(last)
                            };
                        // Each repair is recorded under its own receipt: the layers moved, and the legs when a
                        // leg-separation candidate was the one admitted.
                        let repaired = |(mut candidate, moved, max_mm, legs, legs_mm): Layered| {
                            candidate.start_layer_separation =
                                (moved > 0).then_some((moved, max_mm));
                            candidate.start_leg_separation = (legs > 0).then_some((legs, legs_mm));
                            candidate
                        };
                        match layered(&scene.start, scene.solver.x.clone()) {
                            Ok(found) => {
                                let mut candidate = repaired(found);
                                candidate.start_backtracked_from = scene.start_backtracked_from;
                                next_scene = Some(candidate);
                            }
                            Err(refusal) if refusal.message == NOTHING_TO_LIFT => {
                                layer_refusal = Some(
                                    "The declared outfit layers had nothing to lift at the relaxed start."
                                        .to_string(),
                                );
                            }
                            Err(refusal)
                                if matches!(
                                    refusal.code,
                                    RefusalCode::IntersectingStart
                                        | RefusalCode::IntersectingTrajectory
                                ) =>
                            {
                                layer_refusal = Some(format!(
                                    "The start lifted into its declared outfit layers was refused too: {}",
                                    refusal.message
                                ));
                            }
                            Err(refusal) => return Err(refusal),
                        }
                        if next_scene.is_none() {
                            let found = earlier_relaxed_start(
                                &scene.mesh,
                                &scene.start,
                                rejected,
                                &tree,
                                &mut relaxation,
                                |checkpoint: &StartState| {
                                    let mut welded = scene.solver.x.clone();
                                    for (v, &w) in scene.weld.iter().enumerate() {
                                        welded[w] = checkpoint.relaxed[v];
                                    }
                                    layered(checkpoint, welded)
                                },
                            )?;
                            if let Some((_, found)) = found {
                                let mut candidate = repaired(found);
                                candidate.start_backtracked_from = Some(rejected);
                                next_scene = Some(candidate);
                            } else if let Some(note) = layer_refusal.as_mut() {
                                note.push_str(
                                    " The same layers on each earlier relaxation checkpoint were refused too.",
                                );
                            }
                        }
                        // Lifting a welded armhole can turn the first row of
                        // sleeve triangles back through the bodice. Resolve only
                        // local folds, measuring the displacement limit from the
                        // ordered layers and recording the two moves separately.
                        if next_scene.is_none()
                            && let Some((start, moved, max_mm)) = separated_start(
                                &scene, pattern, &passes, clearance, spacing, &tree, &plain,
                            )
                        {
                            match build(scene.mesh.clone(), Some(start), None) {
                                Ok(mut base) => {
                                    base.start_layer_separation = Some((moved, max_mm));
                                    base.start_backtracked_from = scene.start_backtracked_from;
                                    layer_base = Some(base);
                                }
                                // Lifted layers that meet the body leave no folds to resolve here; the
                                // repair below can still relax them clear of it.
                                Err(refusal)
                                    if matches!(
                                        refusal.code,
                                        RefusalCode::IntersectingStart
                                            | RefusalCode::IntersectingTrajectory
                                    ) => {}
                                Err(refusal) => return Err(refusal),
                            }
                        }
                    }
                    // An ordered outfit can still touch the displayed body where
                    // it differs from the collider. Use the same bounded retry
                    // and full readmission as a single garment.
                    if next_scene.is_none()
                        && (layer_base.is_some() || (passes.is_empty() && lap_refusal.is_none()))
                    {
                        // Parting full legs can leave a knot of crossed triangles at the crotch fork. After
                        // the start as it lies, resolve such folds from the parted legs, with the limit
                        // measured from there and the two moves recorded separately. One mesh spacing
                        // limits how deep a leg lies on the wrong side, before the clearance is added.
                        let clearance = params.thickness + params.dhat;
                        let parted = if layer_base.is_none() {
                            let limit = material.options.spacing * MM + clearance * 0.5;
                            separated_leg_starts(&scene, clearance, limit, &plain)
                        } else {
                            Vec::new()
                        };
                        for parted in std::iter::once(None).chain(parted.into_iter().map(Some)) {
                            let built;
                            let base = match parted {
                                None => layer_base.as_ref().unwrap_or(&scene),
                                Some((start, moved, max_mm)) => {
                                    match build(scene.mesh.clone(), Some(start), None) {
                                        Ok(mut legs) => {
                                            legs.start_backtracked_from =
                                                scene.start_backtracked_from;
                                            legs.start_leg_separation = Some((moved, max_mm));
                                            built = legs;
                                            &built
                                        }
                                        Err(refusal)
                                            if matches!(
                                                refusal.code,
                                                RefusalCode::IntersectingStart
                                                    | RefusalCode::IntersectingTrajectory
                                            ) =>
                                        {
                                            continue;
                                        }
                                        Err(refusal) => return Err(refusal),
                                    }
                                }
                            };
                            let mut budget =
                                crate::start::RepulsionWork::new(SelfRepulsionOptions::default());
                            let work = relaxation.repulsion_work().unwrap_or(&mut budget);
                            let mut positions = base.solver.x.clone();
                            if let Some(display) = display_contact.as_deref() {
                                display.clear_start_band(&mut positions, work)?;
                            }
                            let repaired = local_start_repair(
                                base,
                                &plain,
                                &tree,
                                positions,
                                material.options.spacing * MM,
                                clearance,
                                work,
                                |start| {
                                    let candidate =
                                        build(scene.mesh.clone(), Some(start.clone()), None)?;
                                    admit(&candidate, display_contact.as_deref_mut())?;
                                    Ok(candidate)
                                },
                            )?;
                            match repaired {
                                Ok(candidate) => {
                                    next_scene = Some(candidate);
                                    break;
                                }
                                // The start as it lies comes first and is the one the refusal shows.
                                Err(why) => {
                                    fold_refusal.get_or_insert(why);
                                }
                            }
                        }
                    }
                    // A garment relaxed as if those inside it were not there can lie so far through them that no
                    // single lift puts it outside without a crossing. Last, relax it again over them, on the
                    // relaxed start and then on every earlier checkpoint (latest admitted wins).
                    if next_scene.is_none() && !passes.is_empty() {
                        let clearance = params.thickness + params.dhat;
                        let spacing = material.options.spacing * MM;
                        let legs = leg_side_owners(&scene);
                        // (the scene, the layer moves and largest move in mm, the leg moves and largest in mm)
                        type Relaxed = (Scene, usize, f64, usize, f64);
                        let mut relaxed_over =
                            |base: &StartState, welded: Vec<Vec3>| -> Result<Relaxed, Refusal> {
                                let mut bases = vec![(welded.clone(), 0usize, 0.0_f64)];
                                if let Some(owners) = &legs {
                                    bases.extend(separate_leg_position_candidates(
                                        &welded, owners, clearance, spacing,
                                    ));
                                }
                                let mut last =
                                    Refusal::new(RefusalCode::IntersectingStart, NOTHING_TO_LIFT);
                                for (from, leg_moved, leg_max) in bases {
                                    let over = relaxed_over_inner_layers(
                                        &scene,
                                        pattern,
                                        &passes,
                                        clearance,
                                        spacing,
                                        &tree,
                                        from.clone(),
                                    );
                                    let over = separated_positions(
                                        &scene,
                                        pattern,
                                        &passes,
                                        clearance,
                                        spacing,
                                        &tree,
                                        over.clone(),
                                    )
                                    .map_or(over, |(lifted, _, _)| lifted);
                                    let (moved, max_move) = over
                                        .iter()
                                        .zip(&from)
                                        .map(|(&a, &b)| (a - b).norm())
                                        .filter(|&d| d > 0.0)
                                        .fold((0, 0.0_f64), |(n, max), d| (n + 1, max.max(d)));
                                    let Some(start) =
                                        start_with_positions(base, &scene, &over, &plain)
                                    else {
                                        continue;
                                    };
                                    let built = build(scene.mesh.clone(), Some(start), None)
                                        .and_then(|built| {
                                            admit(&built, display_contact.as_deref_mut())?;
                                            Ok(built)
                                        });
                                    match built {
                                        Ok(built) => {
                                            return Ok((
                                                built,
                                                moved,
                                                max_move / MM,
                                                leg_moved,
                                                leg_max / MM,
                                            ));
                                        }
                                        Err(refusal)
                                            if matches!(
                                                refusal.code,
                                                RefusalCode::IntersectingStart
                                                    | RefusalCode::IntersectingTrajectory
                                            ) =>
                                        {
                                            last = refusal;
                                        }
                                        Err(refusal) => return Err(refusal),
                                    }
                                }
                                Err(last)
                            };
                        let mut from = scene.start_backtracked_from;
                        let found = match relaxed_over(&scene.start, scene.solver.x.clone()) {
                            Ok(found) => Some(found),
                            Err(refusal)
                                if matches!(
                                    refusal.code,
                                    RefusalCode::IntersectingStart
                                        | RefusalCode::IntersectingTrajectory
                                ) =>
                            {
                                if let Some(note) = layer_refusal.as_mut() {
                                    note.push_str(&format!(
                                        " Relaxed again over the garments inside them, they were refused too: {}",
                                        refusal.message
                                    ));
                                }
                                from = Some(rejected);
                                earlier_relaxed_start(
                                    &scene.mesh,
                                    &scene.start,
                                    rejected,
                                    &tree,
                                    &mut relaxation,
                                    |checkpoint: &StartState| {
                                        let mut welded = scene.solver.x.clone();
                                        for (v, &w) in scene.weld.iter().enumerate() {
                                            welded[w] = checkpoint.relaxed[v];
                                        }
                                        relaxed_over(checkpoint, welded)
                                    },
                                )?
                                .map(|(_, found)| found)
                            }
                            Err(refusal) => return Err(refusal),
                        };
                        if let Some((mut candidate, moved, max_mm, legs, legs_mm)) = found {
                            candidate.start_backtracked_from = from;
                            candidate.start_layer_separation = Some((moved, max_mm));
                            candidate.start_leg_separation = (legs > 0).then_some((legs, legs_mm));
                            next_scene = Some(candidate);
                        }
                    }
                    // A full leg can fold over the crotch seam while it relaxes, and parting the finished
                    // start cannot undo that. Last, part the legs of each earlier checkpoint (latest
                    // admitted wins), as a layered outfit's garments already are.
                    if next_scene.is_none()
                        && passes.is_empty()
                        && lap_refusal.is_none()
                        && let Some(owners) = leg_side_owners(&scene)
                    {
                        let found = earlier_relaxed_start(
                            &scene.mesh,
                            &scene.start,
                            rejected,
                            &tree,
                            &mut relaxation,
                            |checkpoint: &StartState| {
                                let mut welded = scene.solver.x.clone();
                                for (v, &w) in scene.weld.iter().enumerate() {
                                    welded[w] = checkpoint.relaxed[v];
                                }
                                let mut last = Refusal::new(
                                    RefusalCode::IntersectingStart,
                                    "this checkpoint has no legs to part",
                                );
                                for (positions, moved, max_move) in separate_leg_position_candidates(
                                    &welded,
                                    &owners,
                                    params.thickness + params.dhat,
                                    material.options.spacing * MM,
                                ) {
                                    let Some(start) = start_with_positions(
                                        checkpoint, &scene, &positions, &plain,
                                    ) else {
                                        continue;
                                    };
                                    let built = build(scene.mesh.clone(), Some(start), None)
                                        .and_then(|built| {
                                            admit(&built, display_contact.as_deref_mut())?;
                                            Ok(built)
                                        });
                                    match built {
                                        Ok(built) => return Ok((built, moved, max_move / MM)),
                                        Err(refusal)
                                            if matches!(
                                                refusal.code,
                                                RefusalCode::IntersectingStart
                                                    | RefusalCode::IntersectingTrajectory
                                            ) =>
                                        {
                                            last = refusal;
                                        }
                                        Err(refusal) => return Err(refusal),
                                    }
                                }
                                Err(last)
                            },
                        )?;
                        if let Some((_, (mut candidate, moved, max_mm))) = found {
                            candidate.start_backtracked_from = Some(rejected);
                            candidate.start_leg_separation = Some((moved, max_mm));
                            next_scene = Some(candidate);
                        }
                    }
                    if let Some(candidate) = next_scene {
                        scene = candidate;
                    } else {
                        scene.start_repairs_refused.extend(lap_refusal);
                        scene.start_repairs_refused.extend(layer_refusal);
                        scene.start_fold_refused = fold_refusal;
                    }
                }
            }
            Err(e) => return Err(e),
            Ok(()) => {}
        }
    }
    if material
        .knit
        .as_ref()
        .is_some_and(|k| k.hysteresis.is_some())
        || material
            .piece_knits
            .as_ref()
            .is_some_and(|v| v.iter().flatten().any(|k| k.hysteresis.is_some()))
    {
        let laws: Vec<_> = material_triangle_field(
            pattern,
            &scene,
            &material.knit,
            material.piece_knits.as_deref(),
        )?
        .into_iter()
        .map(|k| k.and_then(|k| k.hysteresis))
        .collect();
        // Bind pristine history only after start recovery has selected its accepted candidate.
        // This snapshots the actual coupled law, retained rest frame and compression transform.
        scene.solver = scene.solver.with_knit_hysteresis(&laws)?;
    }
    if material.relaxation.is_some()
        || material
            .piece_relaxations
            .as_ref()
            .is_some_and(|v| v.iter().any(Option::is_some))
        || material.membrane_plasticity.is_some()
        || material
            .piece_membrane_plasticities
            .as_ref()
            .is_some_and(|v| v.iter().any(Option::is_some))
    {
        let relaxation = material_triangle_field(
            pattern,
            &scene,
            &material.relaxation,
            material.piece_relaxations.as_deref(),
        )?;
        let plasticity = material_triangle_field(
            pattern,
            &scene,
            &material.membrane_plasticity,
            material.piece_membrane_plasticities.as_deref(),
        )?;
        // The solver checks the actual retained grain/gather mapping. Never overwrite a caller's
        // compression factor or a gathered zone to make a permanent-set law appear compatible.
        scene.solver = scene
            .solver
            .with_membrane_histories(&relaxation, &plasticity)?;
    }
    if material.plasticity.is_some()
        || material
            .piece_plasticities
            .as_ref()
            .is_some_and(|v| v.iter().any(Option::is_some))
    {
        let laws = material_triangle_field(
            pattern,
            &scene,
            &material.plasticity,
            material.piece_plasticities.as_deref(),
        )?;
        scene.solver = scene.solver.with_bending_plasticity(&laws)?;
    }
    Ok(scene)
}

// All material history binds to the SAME retained triangle ownership and rotated rest frame.
// Welded vertices never merge materials; explicit None entries do not inherit a default law.
fn material_triangle_field<T: Clone>(
    pattern: &Pattern,
    scene: &Scene,
    uniform: &Option<T>,
    pieces: Option<&[Option<T>]>,
) -> Result<Vec<Option<T>>, Refusal> {
    scene
        .triangle_owner
        .iter()
        .map(|owner| {
            let id = &scene.mesh.instances[*owner];
            let instance = pattern
                .instance(id)
                .ok_or_else(|| bad(format!("missing instance {id}")))?;
            match pieces {
                Some(field) => field
                    .get(instance.piece_index)
                    .cloned()
                    .ok_or_else(|| bad("missing per-piece material-history selector".into())),
                None => Ok(uniform.clone()),
            }
        })
        .collect()
}

#[allow(clippy::too_many_arguments)]
fn build_scene_inner(
    pattern: &Pattern,
    mesh: GarmentMesh,
    frames: &dyn PartFrames,
    skin_vertices: &[Vec3],
    skin_triangles: &[[usize; 3]],
    fabric: Fabric,
    compression: f64,
    contact: ContactParams,
    elastics: &[ElasticCasing],
    piece_fabrics: Option<&[Option<Fabric>]>,
    response: Option<&ftx_pattern::material_response::CompiledMembrane>,
    piece_responses: Option<&[Option<ftx_pattern::material_response::CompiledMembrane>]>,
    knit: Option<&crate::material::KnitMaterial>,
    piece_knits: Option<&[Option<crate::material::KnitMaterial>]>,
    contact_materials: Option<&crate::material::ContactMaterials>,
    start_override: Option<StartState>,
    options: SceneBuildOptions,
    relaxation: Option<&mut StartRelaxation>,
) -> Result<Scene, Refusal> {
    options.validate()?;
    fabric.validate()?;
    fabric.membrane(compression).validate()?;
    crate::collider::audit_surface(
        skin_vertices,
        skin_triangles,
        crate::collider::STATIC_SURFACE_PAIR_BUDGET,
    )?;
    let rest = grain_rest(pattern, &mesh, fabric.requires_grain())?;
    let instance_fabrics: Option<Vec<Fabric>> = piece_fabrics
        .map(|materials| {
            mesh.instances
                .iter()
                .map(|id| {
                    let instance = pattern
                        .instance(id)
                        .ok_or_else(|| bad(format!("no instance {id}")))?;
                    materials
                        .get(instance.piece_index)
                        .copied()
                        .flatten()
                        .ok_or_else(|| bad(format!("no active material for instance {id}")))
                })
                .collect::<Result<_, Refusal>>()
        })
        .transpose()?;
    let instance_responses: Option<Vec<Option<ftx_pattern::material_response::CompiledMembrane>>> =
        piece_responses
            .map(|responses| {
                mesh.instances
                    .iter()
                    .map(|id| {
                        let instance = pattern
                            .instance(id)
                            .ok_or_else(|| bad(format!("no instance {id}")))?;
                        responses
                            .get(instance.piece_index)
                            .cloned()
                            .ok_or_else(|| bad(format!("no response slot for instance {id}")))
                    })
                    .collect::<Result<_, Refusal>>()
            })
            .transpose()?;
    let instance_knits = piece_knits
        .map(|laws| {
            mesh.instances
                .iter()
                .map(|id| {
                    let instance = pattern
                        .instance(id)
                        .ok_or_else(|| bad(format!("no instance {id}")))?;
                    laws.get(instance.piece_index)
                        .cloned()
                        .ok_or_else(|| bad(format!("no knit law slot for instance {id}")))
                })
                .collect::<Result<Vec<_>, Refusal>>()
        })
        .transpose()?;
    let mut casing_instances = BTreeSet::new();
    for casing in elastics {
        if !casing.length.is_finite()
            || casing.length <= 0.0
            || !casing.ea.is_finite()
            || casing.ea <= 0.0
        {
            return Err(bad(
                "active casing needs positive finite relaxed length and stiffness".into(),
            ));
        }
        let loads: BTreeSet<_> = casing.load_instances.iter().collect();
        if loads.len() != casing.load_instances.len()
            || !loads.contains(&casing.instance)
            || loads.iter().any(|id| pattern.instance(id).is_none())
        {
            return Err(bad(
                "casing load scope must contain its target and unique known instances".into(),
            ));
        }
        let owner = mesh
            .instances
            .iter()
            .position(|i| *i == casing.instance)
            .ok_or_else(|| bad(format!("casing {} has no simulated mesh", casing.instance)))?;
        if !casing_instances.insert(owner) {
            return Err(bad("duplicate casing mesh instance".into()));
        }
    }
    let places = placements(pattern, &mesh, frames)?;
    let wrapped = wrapped_positions(&mesh, &places);
    if let Some(v) = wrapped.iter().position(|p| !p.is_finite()) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!(
                "{}: placement produces a non-finite wrapped position",
                mesh.instances[mesh.owner[v]]
            ),
        )
        .repair(
            "Check the wrap radius, angle, anchor and body frame against the pattern dimensions.",
        ));
    }
    let tree = NearestTree::new(skin_vertices.to_vec(), skin_triangles.to_vec())?;
    let mut local_relaxation = StartRelaxation::new(options.start_self_repulsion)?;
    let relaxation = relaxation.unwrap_or(&mut local_relaxation);
    let allow_body_recovery = start_override.is_none();
    let mut start = match start_override {
        Some(start) => start,
        None => relaxation.start(&mesh, wrapped, &limb_wraps(pattern, &mesh, &places), &tree)?,
    };
    // Weld each sewing group into one vertex.
    let mut weld = vec![usize::MAX; mesh.verts2d.len()];
    let mut next = 0;
    for g in &start.groups {
        for &v in g {
            weld[v] = next;
        }
        next += 1;
    }
    for w in &mut weld {
        if *w == usize::MAX {
            *w = next;
            next += 1;
        }
    }
    let mut x = vec![Vec3::ZERO; next];
    for (v, &w) in weld.iter().enumerate() {
        x[w] = start.relaxed[v];
    }
    let (mut tris, mut tri_rest, mut collapsed) = (Vec::new(), Vec::new(), 0);
    // Gather zones (the reference's vertex-weighted structural stiffness): compression drops from the
    // cloth's factor to GATHER_COMPRESSION at a gathered seam, linearly in the element's mean weight.
    let mut tri_compression = Vec::new();
    let mut tri_materials = Vec::new();
    let mut tri_responses = Vec::new();
    let mut tri_domains = Vec::new();
    let mut triangle_owner = Vec::new();
    let mut source_triangles = Vec::new();
    let mut tri_bending = Vec::new();
    let mut tri_knit_membranes = Vec::new();
    let mut tri_knit_bending = Vec::new();
    let low = GATHER_COMPRESSION.min(compression);
    // A gathered seam that declares its own band of pleats replaces the weights and the floor (spec 04 §5.4).
    let relief = crate::start::gather_relief(&mesh);
    for f in &mesh.faces {
        let t = f.map(|v| weld[v]);
        if t[0] == t[1] || t[1] == t[2] || t[0] == t[2] {
            collapsed += 1;
            continue;
        }
        tris.push(t);
        source_triangles.push(*f);
        tri_rest.push(f.map(|v| rest[v]));
        let owner = mesh.owner[f[0]];
        triangle_owner.push(owner);
        let sheet = match &instance_fabrics {
            Some(field) => field
                .get(owner)
                .ok_or_else(|| bad("invalid bending triangle owner".into()))?,
            None => &fabric,
        };
        tri_bending.push(sheet.bending_response());
        tri_domains.push(sheet.strain_domain());
        let knit_law = match &instance_knits {
            Some(field) => field
                .get(owner)
                .ok_or_else(|| bad("invalid knit triangle owner".into()))?
                .as_ref(),
            None => knit,
        };
        tri_knit_membranes.push(knit_law.map(|k| k.membrane));
        tri_knit_bending.push(knit_law.and_then(|k| k.bending));
        if let Some(field) = &instance_fabrics {
            if f.iter().any(|&v| mesh.owner[v] != owner) {
                return Err(bad(
                    "a rest triangle cannot mix source-piece identities".into()
                ));
            }
            let m = field
                .get(owner)
                .ok_or_else(|| bad("invalid triangle owner".into()))?;
            tri_materials.push(SheetMaterial {
                membrane: m.membrane(compression),
                areal_kg_m2: m.areal_kg_m2,
                bending_nm: m.bending_nm,
            });
        }
        if let Some(field) = &instance_responses {
            tri_responses.push(
                field
                    .get(owner)
                    .cloned()
                    .ok_or_else(|| bad("invalid nonlinear triangle owner".into()))?,
            );
        } else if let Some(law) = response {
            tri_responses.push(Some(law.clone()));
        }
        if casing_instances.contains(&mesh.owner[f[0]]) {
            // a casing at its cut length, drawn up by its elastic: gathered all through
            tri_compression.push(low);
        } else if let Some((weights, floors)) = &relief {
            let w = f.iter().map(|&v| weights[v]).sum::<f64>() / 3.0;
            let floor = f
                .iter()
                .map(|&v| floors[v])
                .fold(f64::INFINITY, f64::min)
                .min(compression);
            tri_compression.push(floor + w * (compression - floor));
        } else {
            let w = f.iter().map(|&v| start.gather_weights[v]).sum::<f64>() / 3.0;
            tri_compression.push(low + w * (compression - low));
        }
    }
    let mut model = if instance_fabrics.is_some() {
        ClothModel::from_material_triangles(next, &tris, &tri_rest, &tri_materials)?
    } else {
        ClothModel::from_triangles(
            next,
            &tris,
            &tri_rest,
            fabric.membrane(compression),
            fabric.bending_nm,
            fabric.areal_kg_m2,
        )?
    };
    model.set_compression(&tri_compression)?;
    model.set_membrane_domains(&tri_domains)?;
    if tri_bending.iter().any(Option::is_some) || tri_knit_bending.iter().any(Option::is_some) {
        model.set_mixed_panel_bending(
            &rest,
            &source_triangles,
            &weld,
            &tri_bending,
            &tri_knit_bending,
        )?;
    }
    if !tri_responses.is_empty() {
        model.set_membrane_responses(&tri_responses)?;
    }
    if tri_knit_membranes.iter().any(Option::is_some) {
        model.set_coupled_knit_membranes(&tri_knit_membranes)?;
    }
    model.check_membrane_domains(&x)?;
    let mut crease_map: BTreeMap<(usize, usize), f64> = BTreeMap::new();
    let mut register_crease = |wa: usize, wb: usize, angle: f64| -> Result<(), Refusal> {
        if wa == wb || angle == 0.0 {
            return Ok(());
        }
        let key = (wa.min(wb), wa.max(wb));
        if let Some(&prev) = crease_map.get(&key) {
            if (prev - angle).abs() > 1e-9 {
                return Err(bad(format!(
                    "conflicting authored crease angles ({prev} vs {angle} rad) on welded edge {key:?}"
                )));
            }
        } else {
            crease_map.insert(key, angle);
        }
        Ok(())
    };
    for c in &mesh.creases {
        register_crease(weld[c.verts[0]], weld[c.verts[1]], c.rest_angle_rad)?;
    }
    for s in &mesh.seams {
        if let Some(angle) = s.crease_angle_rad {
            for w in s.side_a.windows(2) {
                register_crease(weld[w[0]], weld[w[1]], angle)?;
            }
        }
    }
    let mut authored_crease_hinges = 0usize;
    if !crease_map.is_empty() {
        let mut angles = vec![0.0_f64; model.hinges.len()];
        let mut matched_keys = std::collections::BTreeSet::new();
        for (i, h) in model.hinges.iter().enumerate() {
            let key = (h.v[0].min(h.v[1]), h.v[0].max(h.v[1]));
            if let Some(&theta) = crease_map.get(&key) {
                angles[i] = theta;
                authored_crease_hinges += 1;
                matched_keys.insert(key);
            }
        }
        if matched_keys.len() < crease_map.len() {
            return Err(bad(
                "authored crease edge does not lie on an interior two-triangle hinge (e.g. lies on an unsewn boundary edge)"
                    .into(),
            )
            .repair(
                "Place interior crease polylines inside the piece outline (not along an unsewn boundary) or author seam creases on simulated seams.",
            ));
        }
        if authored_crease_hinges > 0 {
            if !model.panel_bending_patches().is_empty() {
                return Err(bad(
                    "authored crease/pleat rest angles cannot be combined with characterized panel bending"
                        .into(),
                ));
            }
            model.set_hinge_rest_angles(&angles)?;
        }
    }
    let construction_field = if options.construction.is_active() {
        let base_areal: Vec<f64> = triangle_owner
            .iter()
            .map(|&owner| {
                instance_fabrics
                    .as_ref()
                    .map_or(fabric.areal_kg_m2, |field| field[owner].areal_kg_m2)
            })
            .collect();
        let field = model.apply_construction_mechanics(
            &rest,
            &source_triangles,
            &triangle_owner,
            &weld,
            &base_areal,
            options.construction,
        )?;
        Some(field)
    } else {
        None
    };
    let tri_mass_mult = construction_field
        .as_ref()
        .map(|field| field.triangle_mass_multiplier.as_slice());
    crate::attached_mass::bind(pattern, &mesh, &weld, &mut model)?;
    let mut elastic_rings = Vec::new();
    let mut elastic_groups = Vec::new();
    for e in elastics {
        let first = elastic_rings.len();
        for ring in elastic_rings_of(&mesh, &weld, e)? {
            let at = model.elastics.len();
            model.elastics.extend(ring);
            elastic_rings.push(at..model.elastics.len());
        }
        let owners: BTreeSet<_> = e.load_instances.iter().collect();
        let loaded_vertices: BTreeSet<_> = mesh
            .owner
            .iter()
            .enumerate()
            .filter(|(_, owner)| owners.contains(&mesh.instances[**owner]))
            .map(|(v, _)| weld[v])
            .collect();
        // Reassemble ONLY the admitted sources into nodal order, with exactly the same elementary
        // mass shares as the solver. Summing whole welded vertices would borrow neighboring panels
        // and accessories. Retained elements exclude any triangles collapsed by welding.
        let mut loaded_mass = vec![0.0; model.mass.len()];
        for (t, element) in model.membranes.iter().enumerate() {
            let owner = triangle_owner[t];
            if owners.contains(&mesh.instances[owner]) {
                let density = instance_fabrics
                    .as_ref()
                    .map_or(fabric.areal_kg_m2, |field| field[owner].areal_kg_m2);
                let share = if let Some(mults) = &tri_mass_mult {
                    (density * mults[t]) * element.area / 3.0
                } else {
                    density * element.area / 3.0
                };
                for &v in &element.v {
                    loaded_mass[v] += share;
                }
            }
        }
        let loaded_cloth_mass_kg = loaded_mass.iter().sum();
        let mut loaded_attached_mass_kg = 0.0;
        if let Some(attachments) = model.attached_mass_report()? {
            for group in &attachments.groups {
                for target in &group.targets {
                    if owners.contains(&target.instance) {
                        loaded_mass[target.solver_vertex] += target.mass_kg;
                        loaded_attached_mass_kg += target.mass_kg;
                    }
                }
            }
        }
        let loaded_mass_kg: f64 = loaded_mass.iter().sum();
        if !loaded_mass_kg.is_finite() || loaded_mass_kg <= 0.0 {
            return Err(bad(
                "casing load has no positive finite simulated mass".into()
            ));
        }
        elastic_groups.push(ElasticGroup {
            casing: e.clone(),
            rings: first..elastic_rings.len(),
            loaded_vertices: loaded_vertices.into_iter().collect(),
            loaded_cloth_mass_kg,
            loaded_attached_mass_kg,
            loaded_mass_kg,
        });
    }
    let body = Body::new(skin_vertices.to_vec(), skin_triangles.to_vec(), 5e-3)?;
    let material_contact = contact_materials
        .map(|field| {
            let ids: Vec<_> = triangle_owner
                .iter()
                .map(|&owner| {
                    let piece = pattern
                        .instance(&mesh.instances[owner])
                        .expect("resolved instance")
                        .piece_index;
                    field
                        .piece_ids
                        .get(piece)
                        .copied()
                        .flatten()
                        .ok_or_else(|| {
                            bad("retained triangle has no active contact material".into())
                        })
                })
                .collect::<Result<_, _>>()?;
            // The actual source-owned offsets must participate in checkpoint selection. A start
            // can clear the body's triangles while still overlapping a thick material's offset.
            let probe = Contact::new(body.clone(), contact, tris.clone(), |_, _| 1e-3);
            Ok::<_, Refusal>((field, ids, probe))
        })
        .transpose()?;
    let (untangled, start_backtracked_from) = admit_body_start(
        &mesh,
        &mut start,
        &weld,
        &model,
        &mut x,
        &tris,
        &body,
        &tree,
        relaxation,
        allow_body_recovery,
        |positions| {
            if let Some((field, ids, probe)) = &material_contact {
                probe
                    .clone()
                    .with_surface_materials(
                        positions,
                        ids,
                        &field.surfaces,
                        field.friction.as_deref(),
                    )
                    .map(|_| ())
            } else {
                Ok(())
            }
        },
    )?;
    // The relaxed start keeps every vertex 4.8 mm out, but an edge between two of them can pass close to
    // a sharp body feature (a thumb by a sleeve hem). Start the barrier at half the smallest distance
    // when that is less than the cloth offset; `run_phase` raises it back as the cloth moves out.
    let probe = Contact::new(
        body.clone(),
        ContactParams {
            thickness: 0.0,
            ..contact
        },
        tris.clone(),
        |_, _| 1e-3,
    );
    let d_min = probe
        .min_gap(&x, contact.thickness + contact.dhat)
        .unwrap_or(f64::INFINITY);
    let start_contact = if d_min > 0.0 {
        ContactParams {
            thickness: contact.thickness.min(0.5 * d_min),
            ..contact
        }
    } else {
        contact // refused below, with the location
    };
    // Admit geometry with zero offset only long enough to bind the actual per-feature material.
    // The binding audits full physical offsets before any scene escapes or solver step runs. Using
    // a uniform maximum for this first admission would incorrectly reject a clear thin panel.
    let admission = if contact_materials.is_some() {
        ContactParams {
            thickness: 0.0,
            ..contact
        }
    } else {
        start_contact
    };
    let mut solver =
        Solver::new(model, x, &vec![[false; 3]; next], Vec3::ZERO).with_contact(body, admission)?;
    if let Some((field, ids, _)) = material_contact {
        let bound = solver
            .contact
            .take()
            .expect("contact was created")
            .with_surface_materials(&solver.x, &ids, &field.surfaces, field.friction.as_deref())?;
        solver.contact = Some(bound);
    }
    Ok(Scene {
        mesh,
        placements: places,
        start,
        weld,
        collapsed,
        triangle_owner,
        untangled,
        start_backtracked_from,
        start_leg_separation: None,
        start_lap_separation: None,
        start_layer_separation: None,
        start_local_repair: None,
        start_repulsion_repair: None,
        start_repairs_refused: Vec::new(),
        start_fold_refused: None,
        target_thickness: contact.thickness,
        solver,
        elastic_rings,
        elastic_groups,
        construction_field,
        authored_crease_hinges,
    })
}

/// Retry only earlier kinematic starts after body or source-offset contact refuses. The final
/// candidate check preserves physical per-material clearance; unrelated material/domain failures
/// remain authoritative. A refused search leaves both the start and welded positions intact.
#[allow(clippy::too_many_arguments)]
fn admit_body_start(
    mesh: &GarmentMesh,
    start: &mut StartState,
    weld: &[usize],
    model: &ClothModel,
    x: &mut Vec<Vec3>,
    tris: &[[usize; 3]],
    body: &Body,
    tree: &NearestTree,
    relaxation: &mut StartRelaxation,
    allow_recovery: bool,
    mut admit_contact: impl FnMut(&[Vec3]) -> Result<(), Refusal>,
) -> Result<(Vec<usize>, Option<usize>), Refusal> {
    let mut trial = x.clone();
    let admission = untangle(&mut trial, tris, body, tree).and_then(|counts| {
        model.check_membrane_domains(&trial)?;
        admit_contact(&trial)?;
        Ok(counts)
    });
    let refusal = match admission {
        Ok(counts) => {
            *x = trial;
            return Ok((counts, None));
        }
        Err(refusal) if allow_recovery && refusal.code == RefusalCode::IntersectingStart => refusal,
        Err(refusal) => return Err(refusal),
    };
    let original = start.relax_iterations;
    let recovered = earlier_relaxed_start(mesh, start, original, tree, relaxation, |candidate| {
        let mut positions = vec![Vec3::ZERO; x.len()];
        for (vertex, &welded) in weld.iter().enumerate() {
            positions[welded] = candidate.relaxed[vertex];
        }
        model.check_membrane_domains(&positions)?;
        let counts = untangle(&mut positions, tris, body, tree)?;
        model.check_membrane_domains(&positions)?;
        admit_contact(&positions)?;
        Ok((positions, counts))
    })?;
    if let Some((candidate, (positions, counts))) = recovered {
        *start = candidate;
        *x = positions;
        Ok((counts, Some(original)))
    } else {
        Err(refusal)
    }
}

/// Prefer the latest admitted complete block, then the existing finer push-out checkpoints.
/// Every receipt is measured on its actual replay; non-divisor repulsion periods can produce a
/// different fine replay from the rejected complete-block path.
/// Keep the original rejected horizon when body-only admission already selected an earlier start:
/// a later fine checkpoint may clear both the body and self/display contact even when no later
/// complete block does. Replaying still starts from the unchanged pre-sewn geometry.
fn earlier_relaxed_start<T>(
    mesh: &GarmentMesh,
    source: &StartState,
    rejected_iterations: usize,
    tree: &NearestTree,
    relaxation: &mut StartRelaxation,
    mut admit: impl FnMut(&StartState) -> Result<T, Refusal>,
) -> Result<Option<(StartState, T)>, Refusal> {
    relaxation.begin_recovery(mesh, source, tree)?;
    let plain: Vec<_> = crate::start::face_edges(&mesh.faces)
        .into_iter()
        .filter(|&(a, b)| source.gather_weights[a] >= 1.0 && source.gather_weights[b] >= 1.0)
        .collect();
    for stride in [
        crate::start::RELAX_ITERS,
        crate::start::RELAX_PUSH_OUT_ITERS,
    ] {
        let mut positions = source.presewn.clone();
        let mut blocks = Vec::new();
        let mut replacement = None;
        for iterations in (stride..rejected_iterations).step_by(stride) {
            positions = relaxation.relax_checkpoint(
                mesh,
                &positions,
                &source.groups,
                tree,
                stride,
                &source.gather_weights,
                iterations - stride,
            )?;
            let strain: Vec<_> = crate::start::edge_strain(&positions, &mesh.verts2d, &plain)
                .into_iter()
                .map(f64::abs)
                .collect();
            let p95 = if strain.is_empty() {
                0.0
            } else {
                ftx_core::np::percentile(&strain, 95.0)
            };
            let complete_block = iterations.is_multiple_of(crate::start::RELAX_ITERS);
            if complete_block {
                blocks.push(p95);
            }
            if stride == crate::start::RELAX_PUSH_OUT_ITERS
                && complete_block
                && relaxation
                    .options()
                    .is_none_or(|r| stride.is_multiple_of(r.period))
            {
                continue; // The identical complete-block state already failed contact admission.
            }
            let mut candidate = source.clone();
            candidate.relaxed = positions.clone();
            candidate.relax_iterations = iterations;
            candidate.block_p95 = blocks.clone();
            if !complete_block {
                candidate.block_p95.push(p95);
            }
            match admit(&candidate) {
                Ok(result) => replacement = Some((candidate, result)),
                Err(refusal)
                    if matches!(
                        refusal.code,
                        RefusalCode::IntersectingStart | RefusalCode::IntersectingTrajectory
                    ) => {}
                Err(refusal) => return Err(refusal),
            }
        }
        if replacement.is_some() {
            return Ok(replacement);
        }
    }
    Ok(None)
}

/// Clearance the untangling moves cloth to above a crossed body triangle or ridge (m).
pub const UNTANGLE_CLEARANCE: f64 = 2e-3;

/// Removes the start's remaining crossings found by the exact audit (an edge of either mesh through a
/// triangle of the other), one at a time: a cloth edge through a body triangle has both ends moved
/// [`UNTANGLE_CLEARANCE`] above that triangle's plane; a body edge through a cloth triangle has the
/// triangle moved that far above the ridge along the body's normal there. Returns the crossings it
/// removed per round.
///
/// # Errors
/// [`RefusalCode::IntersectingStart`] for a piece wholly inside the body, or crossings left after 50
/// rounds.
fn untangle(
    x: &mut [Vec3],
    tris: &[[usize; 3]],
    body: &Body,
    tree: &NearestTree,
) -> Result<Vec<usize>, Refusal> {
    let audit = Contact::new(
        body.clone(),
        ContactParams {
            dhat: 1e-3,
            thickness: 0.0,
            kappa: 0.0,
            mu: 0.0,
            eps_v: 1e-3,
        },
        tris.to_vec(),
        |_, _| 1e-3,
    );
    let lift = |p: &mut Vec3, origin: Vec3, n: Vec3| {
        let s = (*p - origin).dot(n);
        if s < UNTANGLE_CLEARANCE {
            *p += n * (UNTANGLE_CLEARANCE - s);
        }
    };
    let mut counts = Vec::new();
    for _ in 0..50 {
        let found = audit.crossings(x, usize::MAX);
        if found.is_empty() {
            if let Some(Intersection::Inside { cv }) = audit.first_intersection(x) {
                return Err(Refusal::new(
                    RefusalCode::IntersectingStart,
                    format!("a garment piece starts inside the body (vertex {cv})"),
                ));
            }
            return Ok(counts);
        }
        counts.push(found.len());
        for i in found {
            match i {
                Intersection::ClothEdge { ce, bt } => {
                    let t = body.triangles[bt].map(|v| body.vertices[v]);
                    let n = (t[1] - t[0]).cross(t[2] - t[0]).normalized();
                    for v in audit.cloth.edges[ce] {
                        lift(&mut x[v], t[0], n);
                    }
                }
                Intersection::BodyEdge { ct, be } => {
                    let [a, b] = body.edges[be].map(|v| body.vertices[v]);
                    let mid = (a + b) * 0.5;
                    let n = tree.nearest(mid).normal;
                    for v in tris[ct] {
                        lift(&mut x[v], mid, n);
                    }
                }
                Intersection::Inside { .. } => {}
            }
        }
    }
    Err(Refusal::new(
        RefusalCode::IntersectingStart,
        format!(
            "the start still crosses the body after 50 untangling rounds (crossings per round {counts:?})"
        ),
    ))
}

/// How much the cloth offset may grow per step while it is below its target (m).
pub const THICKNESS_RAMP: f64 = 0.25e-3;

/// Raises the contact offset toward its target by at most [`THICKNESS_RAMP`], retaining more than a
/// tenth of every current gap, as CCD does. An absolute activation-band margin can exceed a loaded
/// contact's equilibrium gap and prevent further offset growth even when the target is clear.
fn ramp_thickness(c: &mut Contact, x: &[Vec3], target: f64) {
    if c.params.thickness < target {
        let old = c.params.thickness;
        let remaining = target - old;
        let mut increment = THICKNESS_RAMP.min(remaining);
        // If every bounded trial fails, wait for the cloth to move. Repeatedly spending a
        // fraction of a stationary panel's last gap drives its barrier force toward infinity.
        for _ in 0..8 {
            let next = if increment == remaining {
                target
            } else {
                (old + increment).min(target)
            };
            if next == old {
                break;
            }
            c.params.thickness = next;
            // g_new = g_old - delta, so g_new > g_old/10 iff g_new > delta/9.
            // Per-material offsets grow by at most this global increment. Query beyond the
            // activation band when necessary so an inactive but unsafe pair cannot be missed.
            let guard = (next - old) / 9.0;
            if c.min_gap(x, c.params.dhat.max(guard))
                .is_none_or(|g| g > guard)
            {
                return;
            }
            increment *= 0.5;
        }
        c.params.thickness = old;
    }
}

/// One nominal interval; the Newton residual is in N, correction in m and potential in J.
#[derive(Clone, Debug, Serialize)]
pub struct PhaseStep {
    /// Newton diagnostics for the final accepted implicit substep. Without subdivision this is
    /// the whole nominal interval. Potentials from different step sizes are never added together.
    pub solve: SolveReport,
    /// Largest instantaneous vertex speed over every accepted endpoint in this nominal interval
    /// (m/s), never a window-mean drift or a coarse displacement divided by the nominal duration.
    pub max_speed_m_s: f64,
    /// Accepted endpoint contact state, absent if contact is disabled.
    pub contact: Option<crate::contact::ContactSample>,
    /// Complete physical partition when explicitly requested; nominal animation timing is retained.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_subdivision: Option<PhaseSubdivision>,
}

/// Actual accepted time partition and diagnostics for one requested nominal interval.
#[derive(Clone, Debug, Serialize)]
pub struct PhaseSubdivision {
    /// The complete requested physical duration, never shortened after a failure.
    pub duration_s: f64,
    /// All implicit-step attempts, including rejected attempts discarded before bisection.
    pub trials: usize,
    /// Chronological accepted substeps; their endpoints are relative to this nominal interval.
    pub accepted: Vec<PhaseSubstep>,
    /// The whole interval's solve stalled and no policy asked for bisection.
    #[serde(skip)]
    pub stalled: bool,
}

/// Diagnostics from an actual accepted substep; no full intermediate geometry is retained here.
#[derive(Clone, Debug, Serialize)]
pub struct PhaseSubstep {
    /// Exact physical time partition and the unchanged implicit solver's report.
    #[serde(flatten)]
    pub step: AcceptedSubstep,
    /// Largest instantaneous vertex speed at this physical endpoint, m/s.
    pub max_speed_m_s: f64,
    /// Contact diagnostics at this same endpoint, absent when contact is disabled.
    pub contact: Option<crate::contact::ContactSample>,
}

/// One phase's per-step reports.
#[derive(Clone, Debug, Default, Serialize)]
pub struct PhaseReport {
    /// Nominal intervals taken, equal to retained animation-frame count.
    pub steps: usize,
    /// Newton iterations over accepted physical substeps, summed.
    pub iterations: usize,
    /// Steps that did not converge.
    pub unconverged: usize,
    /// Sparse factorizations over accepted physical substeps, summed.
    pub factorizations: usize,
    /// Iterations whose step the CCD bound cut, summed.
    pub ccd_limited: usize,
    /// Line-search halvings, summed.
    pub halvings: usize,
    /// Iterations that projected element Hessians to PSD, summed.
    pub projected_iterations: usize,
    /// Preconditioned conjugate-gradient iterations, summed.
    pub pcg_iterations: usize,
    /// Largest vertex speed at the end (m/s).
    pub max_speed: f64,
    /// The cloth offset at the end (m).
    pub thickness: f64,
    /// Completed nominal intervals in execution order, with an optional actual time partition.
    /// A failed interval produces no sample or animation frame.
    pub samples: Vec<PhaseStep>,
    /// The step (from 0) at which contact of fixed stiffness was crushed and allowed to stiffen from then on.
    #[serde(skip)]
    pub barrier_stiffened_at: Option<usize>,
}

impl PhaseReport {
    /// Continue one phase without discarding accepted solver/contact samples or final diagnostics.
    pub(crate) fn append(&mut self, next: Self) {
        self.barrier_stiffened_at = self
            .barrier_stiffened_at
            .or(next.barrier_stiffened_at.map(|k| self.steps + k));
        self.steps += next.steps;
        self.iterations += next.iterations;
        self.unconverged += next.unconverged;
        self.factorizations += next.factorizations;
        self.ccd_limited += next.ccd_limited;
        self.halvings += next.halvings;
        self.projected_iterations += next.projected_iterations;
        self.pcg_iterations += next.pcg_iterations;
        self.max_speed = next.max_speed;
        self.thickness = next.thickness;
        self.samples.extend(next.samples);
    }
}

/// Runs `steps` implicit steps of `h` seconds under `gravity` (m/s², along −z), calling `frame` after
/// each with the step index and the mesh-vertex positions.
///
/// # Errors
/// A refusal from the solver, including a stalled Newton solve. Accepted earlier steps remain;
/// the failed step emits no frame and does not advance the contact-offset ramp.
pub fn run_phase(
    scene: &mut Scene,
    steps: usize,
    h: f64,
    gravity: f64,
    frame: impl FnMut(usize, &[Vec3]),
) -> Result<PhaseReport, Refusal> {
    run_phase_with_subdivision(scene, steps, h, gravity, None, &mut 0, frame)
}

fn max_speed_or_nan(velocities: &[Vec3]) -> f64 {
    let mut best = 0.0_f64;
    for v in velocities {
        let s = v.norm();
        if s.is_nan() {
            return f64::NAN;
        }
        if s > best {
            best = s;
        }
    }
    best
}

/// Ordinary drape phases share one explicit attempted-step allowance, including a settling tail.
/// The old path remains unchanged when the policy is absent. With subdivision, the thickness ramp,
/// solver caches, friction and material memory commit only after the whole nominal interval succeeds.
pub(crate) fn run_phase_with_subdivision(
    scene: &mut Scene,
    steps: usize,
    h: f64,
    gravity: f64,
    policy: Option<SubdivisionOptions>,
    trials_used: &mut usize,
    frame: impl FnMut(usize, &[Vec3]),
) -> Result<PhaseReport, Refusal> {
    run_phase_audited(scene, steps, h, gravity, policy, trials_used, None, frame)
}

/// Location of a rejected interior pose within its nominal interval, in seconds.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct RefusedSubstep {
    /// Time from the start of the nominal interval to the captured positions.
    pub end_s: f64,
    /// Full nominal interval duration.
    pub duration_s: f64,
}

pub(crate) struct RejectedEndpoint {
    pub positions: Vec<Vec3>,
    pub steps: usize,
    pub substep: Option<RefusedSubstep>,
}

/// The display skin may include fingers or feet absent from the physical collider. Audit every
/// solved endpoint while its exact positions are still available, including a bisected interval's
/// interior endpoints that have no animation frame. Keep only the first rejected geometry.
pub(crate) struct PhaseAudit<'a> {
    display: &'a mut crate::animation::ReplayContact,
    first_frame: usize,
    pub rejected: Option<RejectedEndpoint>,
    previous: Vec<Vec3>,
    previous_s: f64,
    remaining: usize,
}

// Charge candidate leaves across every accepted subdivision of a nominal interval.
const DISPLAY_SWEEP_BUDGET: usize = 4_000_000;

impl<'a> PhaseAudit<'a> {
    pub(crate) fn new(
        display: &'a mut crate::animation::ReplayContact,
        first_frame: usize,
        previous: Vec<Vec3>,
    ) -> Self {
        Self {
            display,
            first_frame,
            previous,
            previous_s: 0.0,
            remaining: DISPLAY_SWEEP_BUDGET,
            rejected: None,
        }
    }

    /// Checks the accepted end of a step and the straight line to it, and moves on to that end.
    fn check(
        &mut self,
        k: usize,
        end_s: f64,
        duration_s: f64,
        positions: &[Vec3],
        faces: &[[usize; 3]],
    ) -> Result<(), Refusal> {
        self.check_end(k, end_s, duration_s, positions, faces)?;
        self.check_line(k, end_s, duration_s, positions, faces)?;
        self.move_on(end_s, duration_s, positions);
        Ok(())
    }

    fn check_end(
        &mut self,
        k: usize,
        end_s: f64,
        duration_s: f64,
        positions: &[Vec3],
        faces: &[[usize; 3]],
    ) -> Result<(), Refusal> {
        let frame = self.first_frame + k;
        if let Err(mut refusal) = self.display.check(positions, faces, frame) {
            if end_s < duration_s {
                refusal.message = format!(
                    "substep ending {end_s} s into the {duration_s} s interval leading to {}",
                    refusal.message
                );
            }
            self.rejected = Some(RejectedEndpoint {
                positions: positions.to_vec(),
                steps: k + usize::from(end_s == duration_s),
                substep: (end_s < duration_s).then_some(RefusedSubstep { end_s, duration_s }),
            });
            return Err(refusal);
        }
        Ok(())
    }

    /// Refuses `IntersectingTrajectory` when a vertex's straight line from the last accepted pose cuts the
    /// displayed body.
    fn check_line(
        &mut self,
        k: usize,
        end_s: f64,
        duration_s: f64,
        positions: &[Vec3],
        faces: &[[usize; 3]],
    ) -> Result<(), Refusal> {
        let frame = self.first_frame + k;
        if let Some(hit) =
            self.display
                .vertex_piercing(&self.previous, positions, faces, &mut self.remaining)?
        {
            let at = self.previous_s + (end_s - self.previous_s) * hit.fraction;
            self.rejected = Some(RejectedEndpoint {
                positions: hit.positions,
                steps: k,
                substep: Some(RefusedSubstep {
                    end_s: at,
                    duration_s,
                }),
            });
            return Err(Refusal::new(
                RefusalCode::IntersectingTrajectory,
                format!("swept vertex {} of cloth triangle {} crosses displayed body triangle {} at {at} s into the {duration_s} s interval leading to physical frame {frame} (interpolated display witness)",
                    hit.vertex, hit.cloth_face, hit.body_face),
            ).repair("inspect the interpolated crossing pose and revise the hand, foot or panel placement"));
        }
        Ok(())
    }

    fn move_on(&mut self, end_s: f64, duration_s: f64, positions: &[Vec3]) {
        self.previous.clone_from_slice(positions);
        if end_s == duration_s {
            self.previous_s = 0.0;
            self.remaining = DISPLAY_SWEEP_BUDGET;
        } else {
            self.previous_s = end_s;
        }
    }

    /// The same checks for one part of a bisected interval. The inner error is a line that cuts the body
    /// although the part's end is clear: shorter parts can follow the solver's path round it.
    fn check_part(
        &mut self,
        k: usize,
        end_s: f64,
        duration_s: f64,
        positions: &[Vec3],
        faces: &[[usize; 3]],
    ) -> Result<Result<(), Refusal>, Refusal> {
        self.check_end(k, end_s, duration_s, positions, faces)?;
        let remaining = self.remaining;
        let past = self.past(positions);
        match self.check_line(k, end_s, duration_s, &past, faces) {
            Ok(()) => {
                self.move_on(end_s, duration_s, positions);
                Ok(Ok(()))
            }
            Err(line) if line.code == RefusalCode::IntersectingTrajectory => {
                // Only accepted parts draw on the interval's allowance; the trial limit bounds the others.
                self.remaining = remaining;
                Ok(Err(line))
            }
            Err(refusal) => Err(refusal),
        }
    }

    /// `positions`, each 1 µm further along its line from the last accepted pose. A part that ends exactly
    /// on the skin only touches it, and the next would leave from the far side unseen.
    fn past(&self, positions: &[Vec3]) -> Vec<Vec3> {
        self.previous
            .iter()
            .zip(positions)
            .map(|(&p, &q)| {
                let length = (q - p).norm();
                if length > 0.0 {
                    q + (q - p) * (1e-6 / length)
                } else {
                    q
                }
            })
            .collect()
    }

    /// Repeat one interval in 2, 4, 8, then 16 equal parts when its solved end is clear of the displayed
    /// body but the straight line to it is not: the solver's own path went round, and shorter steps follow
    /// it. When one of those stalls or still cuts through, bisect the interval as for a stalled solve. Cloth
    /// that really passes through the body is caught at every division. `None`, with the original rejected
    /// pose kept, leaves the original refusal standing.
    fn retry_in_shorter_steps(
        &mut self,
        scene: &Scene,
        before: &Solver,
        k: usize,
        h: f64,
    ) -> Option<(Solver, PhaseSubdivision)> {
        // A witness inside the interval means the end itself passed.
        let rejected = self.rejected.take();
        let start = self.previous.clone();
        let clear_end = rejected.as_ref().is_some_and(|r| r.substep.is_some());
        let mut trials = 0;
        for depth in 1..=if clear_end { 4 } else { 0 } {
            let parts = 1_usize << depth;
            let mut solver = before.clone();
            let mut accepted = Vec::with_capacity(parts);
            self.previous.clone_from(&start);
            self.previous_s = 0.0;
            self.remaining = DISPLAY_SWEEP_BUDGET;
            for part in 1..=parts {
                if let Some(contact) = solver.contact.as_mut() {
                    contact.adapt_barrier_stiffness(&solver.x);
                    if part == 1 {
                        ramp_thickness(contact, &solver.x, scene.target_thickness);
                    }
                }
                trials += 1;
                let step_s = h / parts as f64;
                let end_s = if part == parts {
                    h
                } else {
                    part as f64 * step_s
                };
                let Ok(solve) = solver.step(step_s) else {
                    break;
                };
                let speed = max_speed_or_nan(&solver.v);
                let positions: Vec<_> = scene.weld.iter().map(|&w| solver.x[w]).collect();
                let past = self.past(&positions);
                let faces = &scene.mesh.faces;
                let clear = solve.converged
                    && speed.is_finite()
                    && matches!(
                        self.display.vertex_piercing(
                            &self.previous,
                            &past,
                            faces,
                            &mut self.remaining
                        ),
                        Ok(None)
                    )
                    && self.check(k, end_s, h, &positions, faces).is_ok();
                if !clear {
                    break;
                }
                accepted.push(PhaseSubstep {
                    step: AcceptedSubstep {
                        end_s,
                        step_s,
                        depth,
                        solve,
                    },
                    max_speed_m_s: speed,
                    contact: solver
                        .contact
                        .as_ref()
                        .map(|c| c.accepted_sample(&solver.x)),
                });
            }
            if accepted.len() == parts {
                self.rejected = None;
                return Some((
                    solver,
                    PhaseSubdivision {
                        duration_s: h,
                        trials,
                        accepted,
                        stalled: false,
                    },
                ));
            }
        }
        if clear_end {
            self.previous = start;
            self.previous_s = 0.0;
            self.remaining = DISPLAY_SWEEP_BUDGET;
            let audit = Some(&mut *self);
            if let Ok((solver, partition)) =
                bisect_interval(scene, before.clone(), audit, k, h, STALLED_STEP, true)
            {
                let partition = PhaseSubdivision {
                    trials: trials + partition.trials,
                    stalled: false,
                    ..partition
                };
                return Some((solver, partition));
            }
        }
        self.rejected = rejected;
        None
    }
}

/// Turns on the adaptive barrier, scaled from the cloth's mean vertex mass and area-weighted membrane stiffness.
/// Nothing happens without contact.
pub(crate) fn scale_barrier_to_cloth(
    solver: &mut Solver,
    policy: AdaptiveBarrierPolicy,
    gravity: f64,
) -> Result<(), Refusal> {
    let mean = |total: f64, weight: f64| if weight > 0.0 { total / weight } else { 0.0 };
    let model = &solver.model;
    let mean_mass = mean(model.mass.iter().sum::<f64>(), model.mass.len() as f64);
    let (stiff_area, area) =
        model
            .membranes
            .iter()
            .enumerate()
            .fold((0.0, 0.0), |(sa, a), (i, e)| {
                let q = model.material(i).q;
                (sa + 0.5 * (q[0][0] + q[1][1]) * e.area, a + e.area)
            });
    let stiffness = mean(stiff_area, area);
    if let Some(contact) = solver.contact.as_mut() {
        contact.set_adaptive_barrier(policy, mean_mass, stiffness, gravity)?;
    }
    Ok(())
}

/// How far an ordinary drape divides a step whose solve stalls: to 256ths, in at most 32 attempts. One adult
/// bolero needs 128ths in its first sewing step, for 15 attempts in all (`ftx-jn89`).
const STALLED_STEP: SubdivisionOptions = SubdivisionOptions {
    max_halvings: 8,
    max_trials: 32,
};

/// Bisect nominal interval `k` from the solver state `solver`, auditing every accepted part. A part whose
/// solve stalls is divided, and so is one whose end is clear of the displayed body but whose straight line is
/// not. The caller's scene is not touched. `stalled`: the whole interval has already failed.
fn bisect_interval(
    scene: &Scene,
    mut solver: Solver,
    mut audit: Option<&mut PhaseAudit<'_>>,
    k: usize,
    h: f64,
    policy: SubdivisionOptions,
    stalled: bool,
) -> Result<(Solver, PhaseSubdivision), Refusal> {
    if let Some(contact) = solver.contact.as_mut() {
        contact.adapt_barrier_stiffness(&solver.x);
        ramp_thickness(contact, &solver.x, scene.target_thickness);
    }
    let (partition, observations) =
        solver.step_subdivided_with(h, policy, stalled, |solver, end_s| {
            if let Some(audit) = audit.as_deref_mut() {
                let positions: Vec<_> = scene.weld.iter().map(|&w| solver.x[w]).collect();
                if let Err(line) = audit.check_part(k, end_s, h, &positions, &scene.mesh.faces)? {
                    return Ok(Err(line));
                }
            }
            Ok(Ok((
                max_speed_or_nan(&solver.v),
                solver
                    .contact
                    .as_ref()
                    .map(|c| c.accepted_sample(&solver.x)),
            )))
        })?;
    if let Some(audit) = audit {
        audit.rejected = None;
    }
    let mut accepted = Vec::with_capacity(partition.accepted.len());
    for (step, (max_speed_m_s, contact)) in partition.accepted.into_iter().zip(observations) {
        if !max_speed_m_s.is_finite() {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "cloth velocity became non-finite during subdivided drape step",
            ));
        }
        accepted.push(PhaseSubstep {
            step,
            max_speed_m_s,
            contact,
        });
    }
    Ok((
        solver,
        PhaseSubdivision {
            duration_s: partition.duration_s,
            trials: partition.trials,
            accepted,
            stalled,
        },
    ))
}

/// Whether contact of a fixed stiffness cut short every Newton iteration of the refused solve.
fn is_crushed(refusal: &Refusal) -> bool {
    refusal
        .repairs
        .first()
        .is_some_and(|repair| repair == crate::cloth::CRUSHED_CONTACT_REPAIR)
}

/// Whether contact crushes even the smallest part a stalled step may be divided into. A division tries half,
/// a quarter and so on from this same state, and cannot get past its start only when this part fails too. That
/// took hours on the waistbands of three adults (`ftx-obvp`). A larger part could still pass where the smallest
/// is crushed.
fn smallest_part_is_crushed(scene: &Scene, h: f64) -> bool {
    let mut solver = scene.solver.clone();
    if let Some(contact) = solver.contact.as_mut() {
        contact.adapt_barrier_stiffness(&solver.x);
        ramp_thickness(contact, &solver.x, scene.target_thickness);
    }
    let parts = f64::from(1_u32 << STALLED_STEP.max_halvings);
    solver
        .step(h / parts)
        .is_err_and(|refusal| is_crushed(&refusal))
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn run_phase_audited(
    scene: &mut Scene,
    steps: usize,
    h: f64,
    gravity: f64,
    policy: Option<SubdivisionOptions>,
    trials_used: &mut usize,
    mut audit: Option<&mut PhaseAudit<'_>>,
    mut frame: impl FnMut(usize, &[Vec3]),
) -> Result<PhaseReport, Refusal> {
    if let Some(policy) = policy {
        policy.validate(h)?;
    }
    // Successful empty phases still select their load, as on the ordinary path. A failed
    // subdivided interval must not change gravity or any other part of the accepted state.
    let target_gravity = Vec3::new(0.0, 0.0, -gravity);
    if (policy.is_none() || steps == 0) && scene.solver.gravity != target_gravity {
        scene.solver.gravity = target_gravity;
        scene.solver.reset_acceleration();
    }
    let mut rep = PhaseReport::default();
    for k in 0..steps {
        if let Some(policy) = policy {
            let remaining = policy.max_trials.saturating_sub(*trials_used);
            if remaining == 0 {
                return Err(Refusal::new(
                    RefusalCode::BudgetExceeded,
                    "shared sewing/draping/settling subdivision trial budget exhausted; nominal interval unchanged",
                ));
            }
            let mut candidate = scene.solver.clone();
            if candidate.gravity != target_gravity {
                candidate.gravity = target_gravity;
                candidate.reset_acceleration();
            }
            let (solver, partition) = bisect_interval(
                scene,
                candidate,
                audit.as_deref_mut(),
                k,
                h,
                SubdivisionOptions {
                    max_trials: remaining,
                    ..policy
                },
                false,
            )?;
            *trials_used += partition.trials;
            let mut max_speed_m_s = 0.0_f64;
            for part in &partition.accepted {
                let solve = &part.step.solve;
                rep.iterations += solve.iterations;
                rep.factorizations += solve.factorizations;
                rep.ccd_limited += solve.ccd_limited;
                rep.halvings += solve.halvings;
                rep.projected_iterations += solve.projected_iterations;
                rep.pcg_iterations += solve.pcg_iterations;
                max_speed_m_s = max_speed_m_s.max(part.max_speed_m_s);
            }
            let last = partition
                .accepted
                .last()
                .expect("complete nonempty interval");
            rep.steps += 1;
            rep.samples.push(PhaseStep {
                solve: last.step.solve,
                max_speed_m_s,
                contact: last.contact.clone(),
                time_subdivision: Some(partition),
            });
            scene.solver = solver;
            frame(k, &scene.positions());
            continue;
        }
        let mut before = audit.is_some().then(|| scene.solver.clone());
        let saved = scene.solver.contact.as_ref().map(|c| {
            (
                c.params.thickness,
                c.params.kappa,
                c.self_contact_params().map(|p| p.kappa),
            )
        });
        if let Some(contact) = scene.solver.contact.as_mut() {
            contact.adapt_barrier_stiffness(&scene.solver.x);
            ramp_thickness(contact, &scene.solver.x, scene.target_thickness);
        }
        let mut shorter = None;
        let mut r = match scene.solver.step(h) {
            Ok(r) => r,
            Err(stall) => {
                if let (Some(c), Some((thickness, body_kappa, self_kappa))) =
                    (&mut scene.solver.contact, saved)
                {
                    c.params.thickness = thickness;
                    c.restore_kappas(body_kappa, self_kappa);
                }
                // A garment drape divides a step that stalls before it refuses.
                let Some(audit) = audit
                    .as_deref_mut()
                    .filter(|_| stall.code == RefusalCode::NotConverged)
                else {
                    return Err(stall);
                };
                let mut divide = |start| {
                    let done =
                        bisect_interval(scene, start, Some(&mut *audit), k, h, STALLED_STEP, true);
                    audit.rejected = None;
                    done.ok()
                };
                let crushed = is_crushed(&stall);
                if !(crushed && smallest_part_is_crushed(scene, h)) {
                    shorter = divide(scene.solver.clone());
                    if let Some((_, partition)) = &mut shorter {
                        partition.trials += usize::from(crushed);
                    }
                }
                let mut whole = SolveReport::default();
                if shorter.is_none() {
                    if !crushed {
                        return Err(stall);
                    }
                    // A tight band crushes the cloth against the skin in every part. Take the step again with
                    // the adaptive barrier, and keep it from here on (`ftx-obvp`). Only a step that would be
                    // refused gets here, so a drape that settles without it is not changed.
                    let mut start = scene.solver.clone();
                    let policy = AdaptiveBarrierPolicy::default();
                    scale_barrier_to_cloth(&mut start, policy, crate::run::GRAVITY)?;
                    rep.barrier_stiffened_at = Some(k);
                    let mut solver = start.clone();
                    if let Some(contact) = solver.contact.as_mut() {
                        contact.adapt_barrier_stiffness(&solver.x);
                        ramp_thickness(contact, &solver.x, scene.target_thickness);
                    }
                    match solver.step(h) {
                        Ok(solve) => {
                            scene.solver = solver;
                            before = Some(start);
                            whole = solve;
                        }
                        Err(again) if again.code == RefusalCode::NotConverged => {
                            shorter = divide(start);
                            if shorter.is_none() {
                                return Err(again);
                            }
                        }
                        Err(again) => return Err(again),
                    }
                }
                whole
            }
        };
        if shorter.is_none() {
            if !max_speed_or_nan(&scene.solver.v).is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "cloth velocity became non-finite during drape step",
                ));
            }
            if let Some(audit) = audit.as_deref_mut()
                && let Err(refusal) = audit.check(k, h, h, &scene.positions(), &scene.mesh.faces)
            {
                shorter =
                    before.and_then(|before| audit.retry_in_shorter_steps(scene, &before, k, h));
                if shorter.is_none() {
                    return Err(refusal);
                }
            }
        }
        let mut step_speed = max_speed_or_nan(&scene.solver.v);
        let time_subdivision = shorter.map(|(solver, partition)| {
            scene.solver = solver;
            step_speed = 0.0;
            for part in &partition.accepted {
                r = part.step.solve;
                step_speed = step_speed.max(part.max_speed_m_s);
            }
            partition
        });
        let solves: Vec<SolveReport> = match &time_subdivision {
            Some(partition) => partition.accepted.iter().map(|p| p.step.solve).collect(),
            None => vec![r],
        };
        rep.steps += 1;
        for r in solves {
            rep.iterations += r.iterations;
            rep.unconverged += usize::from(!r.converged);
            rep.factorizations += r.factorizations;
            rep.ccd_limited += r.ccd_limited;
            rep.halvings += r.halvings;
            rep.projected_iterations += r.projected_iterations;
            rep.pcg_iterations += r.pcg_iterations;
        }
        rep.samples.push(PhaseStep {
            solve: r,
            max_speed_m_s: step_speed,
            contact: scene
                .solver
                .contact
                .as_ref()
                .map(|c| c.accepted_sample(&scene.solver.x)),
            time_subdivision,
        });
        frame(k, &scene.positions());
    }
    let final_speed = max_speed_or_nan(&scene.solver.v);
    if !final_speed.is_finite() {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            "cloth velocity is non-finite at end of drape phase",
        ));
    }
    rep.max_speed = final_speed;
    rep.thickness = scene
        .solver
        .contact
        .as_ref()
        .map_or(0.0, |c| c.params.thickness);
    Ok(rep)
}

/// Mesh-vertex index ranges per instance id (for reports).
#[must_use]
pub fn instance_ranges(mesh: &GarmentMesh) -> BTreeMap<String, (usize, usize)> {
    mesh.instances
        .iter()
        .cloned()
        .zip(mesh.inst_range.iter().copied())
        .collect()
}

#[cfg(test)]
mod grain_tests {
    use super::*;
    use crate::garment::build_garment;
    use crate::start::roll_points;
    use serde_json::json;

    fn subdivision_scene() -> Scene {
        let rest = vec![Vec2::ZERO, Vec2::new(0.1, 0.), Vec2::new(0., 0.1)];
        let faces = vec![[0, 1, 2]];
        let model = ClothModel::new(
            rest.clone(),
            &faces,
            crate::Membrane::orthotropic(1000., 600., 0., 300., 1.),
            0.,
            0.2,
        )
        .unwrap();
        let x = vec![Vec3::ZERO, Vec3::new(0.11, 0., 0.), Vec3::new(0., 0.1, 0.)];
        let mut solver = Solver::new(
            model,
            x.clone(),
            &[[true; 3], [false, true, true], [true; 3]],
            Vec3::new(0., 0., -0.),
        );
        solver.tol = 1e-6;
        solver.pcg_iters = 10;
        Scene {
            mesh: GarmentMesh {
                instances: vec!["synthetic".into()],
                verts2d: rest.iter().map(|p| *p / MM).collect(),
                faces,
                owner: vec![0; 3],
                inst_range: vec![(0, 3)],
                pairs: vec![],
                seams: vec![],
                corner: BTreeMap::new(),
                index: BTreeMap::new(),
                creases: Vec::new(),
                closure_pairs: 0,
            },
            placements: vec![],
            start: StartState {
                wrapped: x.clone(),
                presewn: x.clone(),
                relaxed: x,
                groups: vec![],
                relax_iterations: 0,
                block_p95: vec![],
                gather_weights: vec![1.; 3],
            },
            weld: vec![0, 1, 2],
            collapsed: 0,
            triangle_owner: vec![0],
            untangled: vec![],
            start_backtracked_from: None,
            start_leg_separation: None,
            start_lap_separation: None,
            start_layer_separation: None,
            start_local_repair: None,
            start_repulsion_repair: None,
            start_repairs_refused: Vec::new(),
            start_fold_refused: None,
            target_thickness: 0.,
            solver,
            elastic_rings: vec![],
            elastic_groups: vec![],
            construction_field: None,
            authored_crease_hinges: 0,
        }
    }

    #[test]
    fn display_crossing_between_nominal_frames_refuses_and_retains_the_substep() {
        // A stretched panel needs bisection in X while translating uniformly in Z. The narrow
        // display obstacle intersects it only at an internal substep, outside the solver collider.
        let mut scene = subdivision_scene();
        let mut solver = Solver::new(
            scene.solver.model.clone(),
            scene.positions(),
            &[
                [true, true, false],
                [false, true, false],
                [true, true, false],
            ],
            Vec3::ZERO,
        );
        solver.v.fill(Vec3::new(0., 0., 1.));
        solver.max_newton = 3;
        solver.pcg_iters = 10;
        let duration = 0.04;
        let policy = SubdivisionOptions {
            max_halvings: 12,
            max_trials: 4096,
        };
        let mut clear = solver.clone();
        let partition = clear.step_subdivided(duration, policy).unwrap();
        assert!(partition.accepted.len() > 1);
        let t = partition.accepted[0].end_s;
        let dz = t.min(duration - t) / 4.;
        let obstacle = [
            Vec3::new(0.02, 0.02, t - dz),
            Vec3::new(0.02, 0.03, t + dz),
            Vec3::new(0.02, 0.01, t + dz),
        ];
        let mut display = crate::animation::ReplayContact::new(&obstacle, &[[0, 1, 2]]).unwrap();
        display.check(&solver.x, &scene.mesh.faces, 10).unwrap();
        display.check(&clear.x, &scene.mesh.faces, 11).unwrap();
        let mut expected = solver.clone();
        expected.step(partition.accepted[0].step_s).unwrap();
        display
            .check(&expected.x, &scene.mesh.faces, 11)
            .unwrap_err();

        scene.solver = solver;
        let original = format!("{:?}", scene.solver);
        let mut audit = PhaseAudit::new(&mut display, 11, scene.positions());
        let error = run_phase_audited(
            &mut scene,
            1,
            duration,
            0.,
            Some(policy),
            &mut 0,
            Some(&mut audit),
            |_, _| panic!("a refused substep emitted an animation frame"),
        )
        .unwrap_err();
        assert_eq!(error.code, RefusalCode::IntersectingTrajectory);
        assert!(error.message.contains(&format!("substep ending {t} s")));
        assert!(
            error
                .message
                .contains("physical frame 11: cloth triangle 0 crosses displayed body triangle 0")
        );
        let rejected = audit.rejected.unwrap();
        assert_eq!(rejected.positions, expected.x);
        assert_eq!(rejected.steps, 0);
        assert_eq!(
            rejected.substep,
            Some(RefusedSubstep {
                end_s: t,
                duration_s: duration
            })
        );
        assert_eq!(format!("{:?}", scene.solver), original);
    }

    #[test]
    fn display_vertex_pierces_between_clear_solved_endpoints() {
        // Uniform translation of a horizontal cloth panel through a tiny horizontal skin face.
        // Neither solved endpoint intersects it. Only a swept material point witnesses passage.
        let mut scene = subdivision_scene();
        let initial = scene.positions();
        let mut solver = Solver::new(
            scene.solver.model.clone(),
            initial.clone(),
            &[[true, true, false]; 3],
            Vec3::ZERO,
        );
        solver.v.fill(Vec3::new(0., 0., 1.));
        let h = 0.03125;
        let z = h / 4.;
        let finger = [
            Vec3::new(-0.01, -0.01, z),
            Vec3::new(0.02, -0.01, z),
            Vec3::new(-0.01, 0.02, z),
        ];
        let mut display = crate::animation::ReplayContact::new(&finger, &[[0, 1, 2]]).unwrap();
        let mut control = solver.clone();
        assert!(control.step(h).unwrap().converged);
        display.check(&initial, &scene.mesh.faces, 0).unwrap();
        display.check(&control.x, &scene.mesh.faces, 1).unwrap();
        // Enter the second substep with an accepted, still-clear first eighth of the interval.
        let between: Vec<_> = initial
            .iter()
            .map(|&p| p + Vec3::new(0., 0., h / 8.))
            .collect();
        let mut audit = PhaseAudit::new(&mut display, 1, initial.clone());
        audit
            .check(0, h / 8., h, &between, &scene.mesh.faces)
            .unwrap();
        let err = audit
            .check(0, h, h, &control.x, &scene.mesh.faces)
            .unwrap_err();
        assert_eq!(err.code, RefusalCode::IntersectingTrajectory);
        let refused = audit.rejected.unwrap();
        assert_eq!(refused.steps, 0);
        assert!((refused.substep.unwrap().end_s - z).abs() < 1e-12);
        assert!((refused.positions[0].z - z).abs() < 1e-12);

        for policy in [None, Some(SubdivisionOptions::default())] {
            scene.solver = solver.clone();
            let mut audit = PhaseAudit::new(&mut display, 1, initial.clone());
            let err = run_phase_audited(
                &mut scene,
                1,
                h,
                0.,
                policy,
                &mut 0,
                Some(&mut audit),
                |_, _| panic!("piercing emitted a nominal frame"),
            )
            .unwrap_err();
            assert_eq!(err.code, RefusalCode::IntersectingTrajectory);
            assert!(
                err.message.contains(
                    "swept vertex 0 of cloth triangle 0 crosses displayed body triangle 0"
                )
            );
            // However finely the step is divided, cloth that passes through the body is refused.
            let rejected = audit.rejected.unwrap();
            assert_eq!(rejected.steps, 0);
            assert!((rejected.positions[0].z - z).abs() < 1e-12);
            if policy.is_some() {
                assert_eq!(scene.solver.x, initial);
            }
        }
    }

    /// A thrown panel arcs over a small skin face that the straight line between its clear ends passes
    /// through. The step is repeated in two parts, which follow the arc.
    #[test]
    fn a_step_whose_straight_line_cuts_the_body_is_repeated_in_shorter_steps() {
        use crate::run::GRAVITY;
        let mut scene = subdivision_scene();
        let initial = vec![Vec3::ZERO, Vec3::new(0.1, 0., 0.), Vec3::new(0., 0.1, 0.)];
        let mut solver = Solver::new(
            scene.solver.model.clone(),
            initial.clone(),
            &[[false; 3]; 3],
            Vec3::new(0., 0., -GRAVITY),
        );
        let h = 0.2;
        // One implicit step lands at its starting height, so the whole line runs along z = 0.
        solver.v.fill(Vec3::new(5., 0., h * GRAVITY));
        let post = [
            Vec3::new(0.5, -0.02, -0.01),
            Vec3::new(0.5, 0.02, -0.01),
            Vec3::new(0.5, 0., 0.02),
        ];
        let mut display = crate::animation::ReplayContact::new(&post, &[[0, 1, 2]]).unwrap();
        let mut whole = solver.clone();
        assert!(whole.step(h).unwrap().converged);
        assert!(
            PhaseAudit::new(&mut display, 1, initial.clone())
                .check(0, h, h, &whole.x, &scene.mesh.faces)
                .unwrap_err()
                .message
                .starts_with("swept vertex")
        );

        scene.solver = solver;
        let mut audit = PhaseAudit::new(&mut display, 1, initial);
        let mut frames = 0;
        let report = run_phase_audited(
            &mut scene,
            1,
            h,
            GRAVITY,
            None,
            &mut 0,
            Some(&mut audit),
            |_, _| frames += 1,
        )
        .unwrap();
        assert!(audit.rejected.is_none());
        assert_eq!((frames, report.steps, report.samples.len()), (1, 1, 1));
        let sample = &report.samples[0];
        let partition = sample.time_subdivision.as_ref().unwrap();
        assert_eq!((partition.trials, partition.accepted.len()), (2, 2));
        assert_eq!(partition.accepted[1].step.end_s, h);
        assert_eq!(sample.solve, partition.accepted[1].step.solve);
        // Two implicit half steps lose three quarters of h² g where one whole step loses all of it.
        assert!((scene.solver.x[0].z - 0.25 * h * h * GRAVITY).abs() < 1e-9);
    }

    /// Bisecting a stalled step divides a part again when only its straight line cuts the body. The thrown
    /// panel passes a taller face: the first half's line cuts it, two quarters go over it, and the second half
    /// needs no more.
    #[test]
    fn a_bisected_part_whose_line_cuts_the_body_is_divided_again() {
        use crate::run::GRAVITY;
        let scene = subdivision_scene();
        let initial = vec![Vec3::ZERO, Vec3::new(0.1, 0., 0.), Vec3::new(0., 0.1, 0.)];
        let gravity = Vec3::new(0., 0., -GRAVITY);
        let free = [[false; 3]; 3];
        let mut solver = Solver::new(scene.solver.model.clone(), initial.clone(), &free, gravity);
        let h = 0.2;
        solver.v.fill(Vec3::new(5., 0., h * GRAVITY));
        let post = [
            Vec3::new(0.5, -0.02, -0.01),
            Vec3::new(0.5, 0.02, -0.01),
            Vec3::new(0.5, 0., 0.09),
        ];
        let mut display = crate::animation::ReplayContact::new(&post, &[[0, 1, 2]]).unwrap();
        let mut bisect = |policy| {
            let mut audit = PhaseAudit::new(&mut display, 1, initial.clone());
            let done =
                bisect_interval(&scene, solver.clone(), Some(&mut audit), 0, h, policy, true);
            (done, audit.rejected.is_some())
        };
        let (done, rejected) = bisect(STALLED_STEP);
        let (_, partition) = done.unwrap();
        assert!(!rejected);
        let depths: Vec<_> = partition.accepted.iter().map(|p| p.step.depth).collect();
        assert_eq!((partition.trials, depths), (5, vec![2, 2, 1]));

        // Not allowed to divide the half again, it refuses with the crossing and its pose.
        let (refused, rejected) = bisect(SubdivisionOptions {
            max_halvings: 1,
            ..STALLED_STEP
        });
        assert_eq!(
            refused.err().unwrap().code,
            RefusalCode::IntersectingTrajectory
        );
        assert!(rejected);
    }

    /// A garment drape bisects a step whose solve stalls: the same partition and state as an explicit
    /// policy of the same limits. When the parts stall too, the original refusal and state stand.
    #[test]
    fn a_stalled_step_is_divided_before_the_drape_is_refused() {
        let far = [
            Vec3::new(9., 0., 0.),
            Vec3::new(9., 1., 0.),
            Vec3::new(9., 0., 1.),
        ];
        let mut display = crate::animation::ReplayContact::new(&far, &[[0, 1, 2]]).unwrap();
        // At three Newton iterations this step stalls whole and converges in eighths; at one, never.
        let step_s = 0.002;
        let mut run = |max_newton, policy| {
            let mut scene = subdivision_scene();
            scene.solver.max_newton = max_newton;
            let mut audit = PhaseAudit::new(&mut display, 1, scene.positions());
            let mut frames = 0;
            let report = run_phase_audited(
                &mut scene,
                1,
                step_s,
                0.,
                policy,
                &mut 0,
                Some(&mut audit),
                |_, _| frames += 1,
            );
            assert!(audit.rejected.is_none());
            (report, format!("{:?}", scene.solver), frames)
        };
        let (report, state, frames) = run(3, None);
        let report = report.unwrap();
        let partition = report.samples[0].time_subdivision.as_ref().unwrap();
        assert!(partition.stalled);
        assert_eq!((partition.trials, partition.accepted.len()), (15, 8));
        assert_eq!(partition.accepted.last().unwrap().step.end_s, step_s);
        assert_eq!((frames, report.steps, report.unconverged), (1, 1, 0));

        let (explicit, explicit_state, _) = run(3, Some(STALLED_STEP));
        let explicit = explicit.unwrap();
        let asked = explicit.samples[0].time_subdivision.as_ref().unwrap();
        assert!(!asked.stalled);
        assert_eq!(
            serde_json::to_value(partition).unwrap(),
            serde_json::to_value(asked).unwrap()
        );
        assert_eq!(state, explicit_state);

        let (refused, state, frames) = run(1, None);
        let error = refused.unwrap_err();
        assert_eq!(error.code, RefusalCode::NotConverged);
        assert!(
            error.message.starts_with("Newton did not converge"),
            "{}",
            error.message
        );
        let mut untouched = subdivision_scene();
        untouched.solver.max_newton = 1;
        assert_eq!(state, format!("{:?}", untouched.solver));
        assert_eq!(frames, 0);
    }

    /// A load that crushes cloth against the body has contact cut short every solver iteration. If shorter steps do
    /// not help, a garment drape repeats that step with the adaptive barrier, keeps it afterwards, and says
    /// from which step. If they do help, the contact keeps its stiffness. If nothing helps, the scene is
    /// left as it was.
    ///
    /// One triangle is never held up for hundreds of iterations as a waistband is: the fixed contact needs about
    /// five. Its cloth is 8 t/m² here, so that the policy starts at its stiffest and is done sooner than that.
    #[test]
    fn a_step_crushed_by_contact_is_repeated_with_a_barrier_that_stiffens() {
        let floor = [
            Vec3::new(-1., -1., 0.),
            Vec3::new(1., -1., 0.),
            Vec3::new(0., 1., 0.),
        ];
        let far = floor.map(|p| p + Vec3::new(0., 0., -9.));
        let mut display = crate::animation::ReplayContact::new(&far, &[[0, 1, 2]]).unwrap();
        let pressed = |max_newton| {
            let mut scene = subdivision_scene();
            let x = scene
                .solver
                .x
                .iter()
                .map(|&p| p + Vec3::new(0., 0., 0.0011))
                .collect();
            let mut model = scene.solver.model.clone();
            model.mass.iter_mut().for_each(|mass| *mass *= 4e4);
            let mut solver = Solver::new(model, x, &[[false; 3]; 3], Vec3::ZERO);
            solver.tol = 1e-3;
            solver.max_newton = max_newton;
            let body = Body::new(floor.to_vec(), vec![[0, 1, 2]], 0.1).unwrap();
            let params = ContactParams {
                dhat: 0.001,
                thickness: 0.0002,
                kappa: 100.,
                mu: 0.,
                eps_v: 0.001,
            };
            scene.solver = solver.with_contact(body, params).unwrap();
            scene.target_thickness = params.thickness;
            scene
        };
        let mut run = |max_newton, load| {
            let mut scene = pressed(max_newton);
            let mut audit = PhaseAudit::new(&mut display, 1, scene.positions());
            let report = run_phase_audited(
                &mut scene,
                2,
                0.01,
                load,
                None,
                &mut 0,
                Some(&mut audit),
                |_, _| {},
            );
            let kappa = scene.solver.contact.as_ref().unwrap().params.kappa;
            (report, kappa, format!("{:?}", scene.solver))
        };
        let under_load = |max_newton, load: f64| {
            let mut scene = pressed(max_newton);
            scene.solver.gravity = Vec3::new(0., 0., -load);
            scene.solver.reset_acceleration();
            scene.solver
        };
        let crushed = |max_newton, load| {
            under_load(max_newton, load)
                .step(0.01)
                .is_err_and(|refusal| refusal.repairs[0] == crate::cloth::CRUSHED_CONTACT_REPAIR)
        };
        // The drapes that finish although their first step, whole, is crushed within the iteration budget.
        let mut repaired = |load: f64| -> Vec<(PhaseReport, f64)> {
            (1..=60)
                .filter(|&n| crushed(n, load))
                .map(|n| run(n, load))
                .filter_map(|(report, kappa, _)| Some((report.ok()?, kappa)))
                .collect()
        };
        let (stiffened, kappa) = [1e5, 1e6, 1e7]
            .into_iter()
            .flat_map(&mut repaired)
            .find(|(report, _)| report.barrier_stiffened_at == Some(0))
            .expect("stiffening settles a step that the fixed contact cannot take in any parts");
        assert_eq!(stiffened.steps, 2);
        assert!(kappa > 100., "{kappa}");

        let (divided, kappa) = [1e2, 1e3]
            .into_iter()
            .flat_map(&mut repaired)
            .find(|(report, _)| report.barrier_stiffened_at.is_none())
            .expect("a crushed step that passes in shorter parts is not stiffened");
        assert!(divided.samples[0].time_subdivision.is_some());
        assert_eq!(kappa, 100.);

        // The smallest part is tried before the others. Where contact crushes it too, no division would have passed.
        let mut seen = [0; 2];
        for (n, load) in (1..=60).flat_map(|n| [1e2, 1e3, 1e5, 1e6, 1e7].map(|load| (n, load))) {
            if crushed(n, load) {
                let mut scene = pressed(n);
                scene.solver = under_load(n, load);
                let start = scene.solver.clone();
                let hopeless = smallest_part_is_crushed(&scene, 0.01);
                let divided = bisect_interval(&scene, start, None, 0, 0.01, STALLED_STEP, true);
                assert!(!(hopeless && divided.is_ok()), "{n} {load}");
                seen[usize::from(hopeless)] += 1;
            }
        }
        assert!(seen.iter().all(|&steps| steps > 0), "{seen:?}");

        // One iteration is too few for any part of the step under a load this large.
        let load = 1e7;
        let (refused, kappa, state) = run(1, load);
        let refusal = refused.unwrap_err();
        assert_eq!(refusal.code, RefusalCode::NotConverged);
        assert!(!refusal.repairs[0].contains("--adaptive-barrier"));
        assert_eq!(kappa, 100.);
        assert_eq!(state, format!("{:?}", under_load(1, load)));

        let (ordinary, kappa, _) = run(200, 9.81);
        assert_eq!(ordinary.unwrap().barrier_stiffened_at, None);
        assert_eq!(kappa, 100.);
    }

    /// One adult bolero's first sewing step passes only from a 128th on, and is easier after that. The repair
    /// gets there within its attempts.
    #[test]
    fn the_step_repair_reaches_a_128th_within_its_attempts() {
        let mut solver = subdivision_scene().solver;
        let h = 0.002;
        let mut begun = false;
        let (partition, _) = solver
            .step_subdivided_with(h, STALLED_STEP, true, |_, end_s| {
                begun |= end_s <= h / 128.0;
                Ok(if begun {
                    Ok(())
                } else {
                    Err(Refusal::new(RefusalCode::NotConverged, "too long"))
                })
            })
            .unwrap();
        let depths: Vec<_> = partition.accepted.iter().map(|part| part.depth).collect();
        assert_eq!(depths, [7, 7, 6, 5, 4, 3, 2, 1]);
        assert_eq!(partition.trials, 15);
    }

    #[test]
    fn ordinary_phase_subdivision_retries_real_failures_and_keeps_nominal_frames() {
        let mut scene = subdivision_scene();
        scene.solver.max_newton = 3;
        let original = scene.solver.clone();
        assert_eq!(
            run_phase(&mut scene, 1, 0.04, 0., |_, _| {
                panic!("failed interval emitted a frame")
            })
            .unwrap_err()
            .code,
            RefusalCode::NotConverged
        );
        assert_eq!(format!("{:?}", scene.solver), format!("{original:?}"));
        let mut frames = Vec::new();
        let mut trials = 0;
        let policy = SubdivisionOptions {
            max_halvings: 12,
            max_trials: 4096,
        };
        let report = run_phase_with_subdivision(
            &mut scene,
            1,
            0.04,
            0.,
            Some(policy),
            &mut trials,
            |index, points| frames.push((index, points.to_vec())),
        )
        .unwrap();
        assert_eq!(report.steps, 1);
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0], (0, scene.positions()));
        let sample = &report.samples[0];
        let partition = sample.time_subdivision.as_ref().unwrap();
        assert_eq!(partition.duration_s, 0.04);
        assert_eq!(partition.accepted.last().unwrap().step.end_s, 0.04);
        assert!(partition.accepted.len() > 1 && partition.trials > partition.accepted.len());
        assert_eq!(trials, partition.trials);
        assert_eq!(sample.solve, partition.accepted.last().unwrap().step.solve);
        assert_eq!(
            sample.max_speed_m_s,
            partition
                .accepted
                .iter()
                .map(|s| s.max_speed_m_s)
                .fold(0., f64::max)
        );
        assert_eq!(
            report.iterations,
            partition
                .accepted
                .iter()
                .map(|s| s.step.solve.iterations)
                .sum::<usize>()
        );
        let mut replay = original.clone();
        for substep in &partition.accepted {
            assert_eq!(
                replay.step(substep.step.step_s).unwrap(),
                substep.step.solve
            );
            assert_eq!(
                substep.max_speed_m_s,
                replay.v.iter().map(|v| v.norm()).fold(0., f64::max)
            );
        }
        assert_eq!(format!("{:?}", scene.solver), format!("{replay:?}"));

        let accepted_state = format!("{:?}", scene.solver);
        // A new phase cannot reset the allowance or change the accepted load before success.
        let error = run_phase_with_subdivision(
            &mut scene,
            1,
            0.04,
            9.81,
            Some(SubdivisionOptions {
                max_trials: trials,
                ..policy
            }),
            &mut trials,
            |_, _| panic!("exhausted shared budget emitted a frame"),
        )
        .unwrap_err();
        assert_eq!(error.code, RefusalCode::BudgetExceeded);
        assert_eq!(format!("{:?}", scene.solver), accepted_state);

        scene.solver = original;
        let before = format!("{:?}", scene.solver);
        let mut used = 0;
        let error = run_phase_with_subdivision(
            &mut scene,
            1,
            0.04,
            9.81,
            Some(SubdivisionOptions {
                max_trials: partition.trials - 1,
                ..policy
            }),
            &mut used,
            |_, _| panic!("partial nominal interval emitted a frame"),
        )
        .unwrap_err();
        assert_eq!(error.code, RefusalCode::BudgetExceeded);
        assert_eq!(format!("{:?}", scene.solver), before);
        assert_eq!(
            used, 0,
            "failed run publishes no successful interval receipt"
        );
    }

    #[test]
    fn subdivision_nominal_success_matches_the_existing_phase_state_and_work() {
        let mut ordinary = subdivision_scene();
        let mut adaptive = subdivision_scene();
        let mut ordinary_frames = Vec::new();
        let baseline = run_phase(&mut ordinary, 2, 0.01, 0., |_, x| {
            ordinary_frames.push(x.to_vec())
        })
        .unwrap();
        let mut adaptive_frames = Vec::new();
        let mut trials = 0;
        let mut report = run_phase_with_subdivision(
            &mut adaptive,
            2,
            0.01,
            0.,
            Some(SubdivisionOptions::default()),
            &mut trials,
            |_, x| adaptive_frames.push(x.to_vec()),
        )
        .unwrap();
        assert_eq!(trials, 2);
        for sample in &mut report.samples {
            assert_eq!(sample.time_subdivision.take().unwrap().accepted.len(), 1);
        }
        assert_eq!(
            serde_json::to_value(report).unwrap(),
            serde_json::to_value(baseline).unwrap()
        );
        assert_eq!(ordinary_frames, adaptive_frames);
        assert_eq!(
            format!("{:?}", ordinary.solver),
            format!("{:?}", adaptive.solver)
        );
    }

    #[test]
    fn subdivision_empty_phase_preserves_the_existing_gravity_transition() {
        let mut ordinary = subdivision_scene();
        let mut adaptive = subdivision_scene();
        let baseline = run_phase(&mut ordinary, 0, 0.01, 9.81, |_, _| {
            panic!("empty phase emitted a frame")
        })
        .unwrap();
        let policy = SubdivisionOptions::default();
        let mut trials = policy.max_trials;
        let report = run_phase_with_subdivision(
            &mut adaptive,
            0,
            0.01,
            9.81,
            Some(policy),
            &mut trials,
            |_, _| panic!("empty phase emitted a frame"),
        )
        .unwrap();
        assert_eq!(trials, policy.max_trials);
        assert_eq!(adaptive.solver.gravity, Vec3::new(0., 0., -9.81));
        assert_eq!(
            format!("{:?}", ordinary.solver),
            format!("{:?}", adaptive.solver)
        );
        assert_eq!(
            serde_json::to_value(report).unwrap(),
            serde_json::to_value(baseline).unwrap()
        );
    }

    #[test]
    fn refused_subdivided_phase_restores_the_contact_ramp_and_complete_solver() {
        let mut scene = subdivision_scene();
        for x in &mut scene.solver.x {
            x.z = 0.0005;
        }
        let body = Body::new(
            vec![
                Vec3::new(-1., -1., 0.),
                Vec3::new(1., -1., 0.),
                Vec3::new(0., 1., 0.),
            ],
            vec![[0, 1, 2]],
            0.1,
        )
        .unwrap();
        let params = ContactParams {
            dhat: 0.001,
            thickness: 0.0002,
            kappa: 100.,
            mu: 0.4,
            eps_v: 0.001,
        };
        scene.solver = scene.solver.with_contact(body, params).unwrap();
        scene.solver.step(0.00001).unwrap();
        scene.solver.max_newton = 1;
        scene.target_thickness = 0.0003;
        let mut ramp = scene.solver.contact.clone().unwrap();
        ramp_thickness(&mut ramp, &scene.solver.x, scene.target_thickness);
        assert!(
            ramp.params.thickness > params.thickness,
            "fixture must advance its trial ramp"
        );
        let before = format!("{:?}", scene.solver);
        let refusal = run_phase_with_subdivision(
            &mut scene,
            1,
            0.04,
            9.81,
            Some(SubdivisionOptions {
                max_halvings: 12,
                max_trials: 1,
            }),
            &mut 0,
            |_, _| panic!("failed nominal interval emitted a frame"),
        )
        .unwrap_err();
        assert_eq!(refusal.code, RefusalCode::BudgetExceeded);
        assert_eq!(format!("{:?}", scene.solver), before);
    }

    #[test]
    fn body_offset_ramp_backtracks_without_dropping_its_relative_safety_margin() {
        let body = Body::new(
            vec![
                Vec3::new(-0.01, -0.01, 0.0),
                Vec3::new(0.02, -0.01, 0.0),
                Vec3::new(-0.01, 0.02, 0.0),
            ],
            vec![[0, 1, 2]],
            0.01,
        )
        .unwrap();
        let x = [
            Vec3::new(0.0, 0.0, 8e-4),
            Vec3::new(1e-3, 0.0, 8e-4),
            Vec3::new(0.0, 1e-3, 8e-4),
        ];
        let mut contact = Contact::new(
            body,
            ContactParams {
                dhat: 1e-3,
                thickness: 5e-4,
                kappa: 100.0,
                mu: 0.4,
                eps_v: 1e-3,
            },
            vec![[0, 1, 2]],
            |a, b| (x[a] - x[b]).norm(),
        );
        let old_gap = contact.min_gap(&x, 1e-3).unwrap();
        ramp_thickness(&mut contact, &x, 1.5e-3);
        assert_eq!(contact.params.thickness, 7.5e-4);
        assert!(contact.min_gap(&x, 1e-3).unwrap() > 0.1 * old_gap);
        ramp_thickness(&mut contact, &x, 7.75e-4);
        assert_eq!(contact.params.thickness, 7.75e-4);

        let close = x.map(|p| Vec3::new(p.x, p.y, 8.25e-4));
        let old = contact.params.thickness;
        let old_gap = contact.min_gap(&close, 1e-3).unwrap();
        ramp_thickness(&mut contact, &close, 1.5e-3);
        // A full increment intersects the body; backtracking must preserve a positive gap.
        assert!((contact.params.thickness - (old + THICKNESS_RAMP / 8.)).abs() < 1e-15);
        assert!(contact.min_gap(&close, 1e-3).unwrap() > 0.1 * old_gap);
        contact.params.thickness = x[0].z;
        ramp_thickness(&mut contact, &x, 1.5e-3);
        assert_eq!(contact.params.thickness, x[0].z);

        let loaded = x.map(|p| Vec3::new(p.x, p.y, p.z + 1e-6));
        let gap = contact.min_gap(&loaded, 1e-3).unwrap();
        for _ in 0..120 {
            ramp_thickness(&mut contact, &loaded, 1.5e-3);
        }
        assert_eq!(contact.min_gap(&loaded, 1e-3), Some(gap));
        let lifted = x.map(|p| Vec3::new(p.x, p.y, p.z + 4e-6));
        ramp_thickness(&mut contact, &lifted, 1.5e-3);
        assert!(contact.params.thickness > x[0].z);
    }

    #[test]
    fn body_offset_ramp_finishes_only_with_relative_clearance() {
        for (name, old, target, distance, dhat, expected, finishes) in [
            (
                "one micron of clearance at the loaded offset",
                0.8e-3,
                1.5e-3,
                0.801e-3,
                1e-3,
                0.8e-3,
                false,
            ),
            (
                "safe final step",
                1.413734e-3,
                1.5e-3,
                1.513872e-3,
                1e-3,
                1.5e-3,
                true,
            ),
            (
                "too little clearance",
                1.41e-3,
                1.5e-3,
                1.509e-3,
                1e-3,
                1.455e-3,
                false,
            ),
            ("touching", 1.41e-3, 1.5e-3, 1.5e-3, 1e-3, 1.455e-3, false),
            (
                "penetrating",
                1.41e-3,
                1.5e-3,
                1.499e-3,
                1e-3,
                1.455e-3,
                false,
            ),
            // The unsafe full increment ends outside the activation band, inside the CCD guard.
            (
                "narrow activation band",
                1.41e-3,
                1.5e-3,
                1.509e-3,
                1e-6,
                1.455e-3,
                false,
            ),
            (
                "one nanometre of clearance at the loaded offset",
                1.41e-3,
                1.5e-3,
                1.410001e-3,
                1e-3,
                1.41e-3,
                false,
            ),
            // The target is clear and preserves >10% of the old gap, but exceeds the step cap.
            (
                "large remaining offset",
                5e-4,
                1.5e-3,
                1.7e-3,
                20e-3,
                7.5e-4,
                false,
            ),
        ] {
            let body = Body::new(
                vec![
                    Vec3::new(-0.01, -0.01, 0.0),
                    Vec3::new(0.02, -0.01, 0.0),
                    Vec3::new(-0.01, 0.02, 0.0),
                ],
                vec![[0, 1, 2]],
                0.01,
            )
            .unwrap();
            let x = [
                Vec3::new(0.0, 0.0, distance),
                Vec3::new(1e-3, 0.0, distance),
                Vec3::new(0.0, 1e-3, distance),
            ];
            let mut contact = Contact::new(
                body,
                ContactParams {
                    dhat,
                    thickness: old,
                    kappa: 100.0,
                    mu: 0.4,
                    eps_v: 1e-3,
                },
                vec![[0, 1, 2]],
                |a, b| (x[a] - x[b]).norm(),
            );
            let range = dhat.max(target);
            let old_gap = contact.min_gap(&x, range).unwrap();
            assert!(old_gap > 0.0, "{name}");
            ramp_thickness(&mut contact, &x, target);
            assert!(
                (contact.params.thickness - expected).abs() < 1e-15,
                "{name}"
            );
            assert_eq!(contact.params.thickness == target, finishes, "{name}");
            assert!(contact.params.thickness - old <= THICKNESS_RAMP, "{name}");
            assert!(
                contact.min_gap(&x, range).unwrap() > 0.1 * old_gap,
                "{name}"
            );
        }
    }

    #[test]
    fn body_offset_ramp_progresses_when_loaded_clearance_is_below_the_band_guard() {
        let body = Body::new(
            vec![
                Vec3::new(-0.01, -0.01, 0.0),
                Vec3::new(0.02, -0.01, 0.0),
                Vec3::new(-0.01, 0.02, 0.0),
            ],
            vec![[0, 1, 2]],
            0.01,
        )
        .unwrap();
        let x = [
            Vec3::new(0.0, 0.0, 1.7e-3),
            Vec3::new(1e-3, 0.0, 1.7e-3),
            Vec3::new(0.0, 1e-3, 1.7e-3),
        ];
        let mut contact = Contact::new(
            body,
            ContactParams {
                dhat: 20e-3,
                thickness: 5e-4,
                kappa: 100.0,
                mu: 0.4,
                eps_v: 1e-3,
            },
            vec![[0, 1, 2]],
            |a, b| (x[a] - x[b]).norm(),
        );
        let target = 1.5e-3;
        // Even the starting gap is below dhat / 10. The requested offset is nevertheless clear,
        // and four bounded increments can reach it while retaining >10% of each preceding gap.
        for _ in 0..4 {
            let old = contact.params.thickness;
            let old_gap = contact.min_gap(&x, contact.params.dhat).unwrap();
            assert!(old_gap < 0.1 * contact.params.dhat);
            ramp_thickness(&mut contact, &x, target);
            assert!(contact.params.thickness > old);
            assert!(contact.params.thickness - old <= THICKNESS_RAMP);
            assert!(contact.min_gap(&x, contact.params.dhat).unwrap() > 0.1 * old_gap);
        }
        assert_eq!(contact.params.thickness, target);
    }

    fn physical_panel(id: &str, part: &str, side: Option<&str>) -> Value {
        let mut piece = json!({"id":id,"cut":{"qty":1},
            "grain":{"p0":[13,0],"p1":[15,20]},
            "vertices":{"a":[13,-2],"b":[37,-2],"c":[41,32],"d":[13,28]},
            "edges":[{"id":"e0","from":"a","to":"b"},{"id":"e1","from":"b","to":"c"},
                {"id":"e2","from":"c","to":"d"},{"id":"e3","from":"d","to":"a"}],
            "placement":{"part":part,"y0_landmark":"anchor","x0":17,"y0":5,
                "theta_deg":37,"clearance_mm":7}});
        if let Some(side) = side {
            piece["placement"]["side"] = json!(side);
        }
        piece
    }

    struct AsymmetricFrames;
    impl PartFrames for AsymmetricFrames {
        fn frame(&self, part: &str) -> Option<PartFrame> {
            let (origin, up) = match part {
                "arm_R" => (Vec3::new(-180., 4., 270.), Vec3::new(0., 0., 1.)),
                "arm_L" => (Vec3::new(210., 9., 310.), Vec3::new(0.6, 0., 0.8)),
                "leg_R" => (Vec3::new(-5., 0., 300.), Vec3::new(0., 0., 1.)),
                "leg_L" => (Vec3::new(5., 0., 300.), Vec3::new(0., 0., 1.)),
                _ => return None,
            };
            let front = Vec3::new(0., -1., 0.);
            Some(PartFrame {
                origin,
                up,
                front,
                lat: up.cross(front),
            })
        }
        fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
            if name != "anchor" {
                return None;
            }
            match part {
                "arm_R" | "leg_R" => Some(110.),
                "arm_L" | "leg_L" => Some(155.),
                _ => None,
            }
        }
        fn section_radius(&self, part: &str, h: f64) -> f64 {
            match part {
                "arm_R" | "leg_R" => 40. + 0.1 * h,
                "arm_L" | "leg_L" => 55. + 0.2 * h,
                _ => 0.,
            }
        }
    }

    #[test]
    fn physical_panels_use_selected_frames_without_mirroring_flat_geometry() {
        let mut right = physical_panel("right", "arm", Some("R"));
        let mut left = physical_panel("left", "arm", Some("L"));
        right["sim_scale"] = json!([1.5, 0.75]);
        left["sim_scale"] = json!([1.5, 0.75]);
        let pattern = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
            "pieces":[right,left],"seams":[]}));
        let mesh = build_garment(&pattern, 12.).unwrap();
        let places = placements(&pattern, &mesh, &AsymmetricFrames).unwrap();
        assert_eq!(mesh.instances, ["right", "left"]);
        let wrapped = wrapped_positions(&mesh, &places);
        let rest = grain_rest(&pattern, &mesh, true).unwrap();
        let grain = Vec2::new(3., 15.).normalized();
        for (k, (p, key)) in places.iter().zip(["arm_R", "arm_L"]).enumerate() {
            assert_eq!(p.frame, AsymmetricFrames.frame(key).unwrap());
            assert_eq!(p.x0, 25.5);
            assert_eq!(p.h0, if k == 0 { 106.25 } else { 151.25 });
            assert_eq!(p.theta_deg, 37.);
            assert!(!p.mirrored && !p.own_side && !p.own_side_left);
            assert!(!pattern.instance(&mesh.instances[k]).unwrap().mirrored);
            let (lo, hi) = mesh.inst_range[k];
            let max_y = mesh.verts2d[lo..hi]
                .iter()
                .map(|q| q.y)
                .fold(f64::NEG_INFINITY, f64::max);
            assert_eq!(
                p.radius,
                AsymmetricFrames.section_radius(key, p.h0 + max_y) + 7.
            );
            for (i, q) in mesh.verts2d.iter().enumerate().take(hi).skip(lo) {
                let theta = 37_f64.to_radians() + (q.x - 25.5) / p.radius;
                let expected = (p.frame.origin
                    + p.frame.up * (p.h0 + q.y)
                    + (p.frame.lat * theta.sin() + p.frame.front * theta.cos()) * p.radius)
                    * MM;
                assert!((wrapped[i] - expected).norm() < 1e-14);
                let expected_rest = Vec2::new(grain.dot(*q), grain.cross(*q)) * MM;
                assert!((rest[i] - expected_rest).norm() < 1e-15);
            }
            for t in mesh.faces.iter().filter(|t| mesh.owner[t[0]] == k) {
                let normal = (wrapped[t[1]] - wrapped[t[0]]).cross(wrapped[t[2]] - wrapped[t[0]]);
                let center = (wrapped[t[0]] + wrapped[t[1]] + wrapped[t[2]]) / 3.;
                let mean_y = t.iter().map(|&i| mesh.verts2d[i].y).sum::<f64>() / 3.;
                let radial = center - (p.frame.origin + p.frame.up * (p.h0 + mean_y)) * MM;
                assert!(normal.dot(radial) > 0., "{key}: public side faces outward");
            }
            // The physical anchor is fixed throughout the roll, including an asymmetric left frame.
            let points = [
                Vec2::new(p.x0, 9.),
                Vec2::new(p.x0 + 12., 9.),
                Vec2::new(p.x0, 17.),
            ];
            let theta = p.theta_deg.to_radians();
            let radial = p.frame.lat * theta.sin() + p.frame.front * theta.cos();
            let expected_anchor =
                (p.frame.origin + p.frame.up * (p.h0 + 9.) + radial * p.radius) * MM;
            for progress in [0., 0.4, 0.9, 1.] {
                let rolled = roll_points(&points, p, progress);
                assert!((rolled[0] - expected_anchor).norm() < 1e-14);
                assert!(
                    (rolled[1] - rolled[0])
                        .cross(rolled[2] - rolled[0])
                        .dot(radial)
                        > 0.
                );
            }
            assert_eq!(roll_points(&points, p, 1.), wrap_points(&points, p));
        }
    }

    #[test]
    fn placement_frame_adjustments_preserve_flat_lengths_and_every_roll_stage() {
        for side in ["R", "L"] {
            let mut piece = physical_panel("sleeve", "arm", Some(side));
            piece["sim_scale"] = json!([1.5, 0.75]);
            let original = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
                "pieces":[piece.clone()],"seams":[]}));
            piece["placement"]["frame_offset_mm"] = json!([11., 23., -7.]);
            piece["placement"]["frame_rotation"] = json!({"axis":[0.,2.,0.],"angle_deg":90.});
            let adjusted = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
                "pieces":[piece],"seams":[]}));
            let mesh = build_garment(&original, 12.).unwrap();
            let adjusted_mesh = build_garment(&adjusted, 12.).unwrap();
            assert_eq!(mesh.verts2d, adjusted_mesh.verts2d);
            assert_eq!(mesh.faces, adjusted_mesh.faces);
            assert_eq!(
                grain_rest(&original, &mesh, true).unwrap(),
                grain_rest(&adjusted, &adjusted_mesh, true).unwrap()
            );
            let base = placements(&original, &mesh, &AsymmetricFrames).unwrap()[0];
            let moved = placements(&adjusted, &adjusted_mesh, &AsymmetricFrames).unwrap()[0];
            assert_eq!(base.h0, moved.h0);
            assert_eq!(base.x0, moved.x0);
            assert_eq!(base.radius, moved.radius);
            assert_eq!(base.theta_deg, moved.theta_deg);
            let landmark = if side == "R" { 110. } else { 155. };
            let pivot = base.frame.origin + base.frame.up * landmark;
            let translation = base.frame.front * 11. + base.frame.lat * 23. - base.frame.up * 7.;
            assert!(
                (moved.frame.origin + moved.frame.up * landmark - pivot - translation).norm()
                    < 1e-12
            );
            assert!((moved.frame.up - base.frame.front).norm() < 1e-14);
            assert!((moved.frame.front + base.frame.up).norm() < 1e-14);
            assert!((moved.frame.lat - base.frame.lat).norm() < 1e-14);
            assert!((moved.frame.up.cross(moved.frame.front) - moved.frame.lat).norm() < 1e-14);
            for progress in [0., 0.35, 0.9, 1.] {
                let before = roll_points(&mesh.verts2d, &base, progress);
                let after = roll_points(&adjusted_mesh.verts2d, &moved, progress);
                for (point, placed) in before.iter().zip(&after) {
                    // Independent 90-degree rotation about the original local lateral axis:
                    // front -> -up, up -> front, with the landmark centerline fixed.
                    let d = *point / MM - pivot;
                    let expected = (pivot
                        + base.frame.front * d.dot(base.frame.up)
                        + base.frame.lat * d.dot(base.frame.lat)
                        - base.frame.up * d.dot(base.frame.front)
                        + translation)
                        * MM;
                    assert!((*placed - expected).norm() < 1e-14, "{side}, {progress}");
                }
                for (a, b) in crate::start::face_edges(&mesh.faces) {
                    assert!(
                        ((after[b] - after[a]).norm() - (before[b] - before[a]).norm()).abs()
                            < 1e-14
                    );
                }
            }
            assert_eq!(
                roll_points(&mesh.verts2d, &moved, 1.),
                wrap_points(&mesh.verts2d, &moved)
            );
        }
    }

    #[test]
    fn placement_frame_identity_and_legacy_mirror_are_exact() {
        let mut piece = physical_panel("sleeve", "arm", None);
        piece["cut"]["qty"] = json!(2);
        let original = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
            "pieces":[piece.clone()],"seams":[]}));
        let mesh = build_garment(&original, 12.).unwrap();
        let base = placements(&original, &mesh, &AsymmetricFrames).unwrap();
        piece["placement"]["frame_offset_mm"] = json!([-0., 0., -0.]);
        piece["placement"]["frame_rotation"] = json!({"axis":[1e308,1e308,1e308],"angle_deg":-0.});
        let identity = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
            "pieces":[piece.clone()],"seams":[]}));
        let same = placements(&identity, &mesh, &AsymmetricFrames).unwrap();
        assert_eq!(base, same);
        for (before, after) in wrapped_positions(&mesh, &base)
            .iter()
            .zip(wrapped_positions(&mesh, &same))
        {
            assert_eq!(
                [before.x.to_bits(), before.y.to_bits(), before.z.to_bits()],
                [after.x.to_bits(), after.y.to_bits(), after.z.to_bits()]
            );
        }
        piece["placement"]["frame_offset_mm"] = json!([5., 8., -12.]);
        piece["placement"]["frame_rotation"] = json!({"axis":[2.,3.,4.],"angle_deg":-37.});
        let adjusted = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
            "pieces":[piece],"seams":[]}));
        let moved = placements(&adjusted, &mesh, &AsymmetricFrames).unwrap();
        assert_eq!(moved[0].frame, moved[1].frame);
        assert!(!moved[0].mirrored && moved[1].mirrored);
        for progress in [0., 0.6, 1.] {
            let right = roll_points(&[Vec2::new(23., 7.)], &moved[0], progress)[0];
            let left = roll_points(&[Vec2::new(-23., 7.)], &moved[1], progress)[0];
            assert_eq!(left, Vec3::new(-right.x, right.y, right.z));
        }
    }

    #[test]
    fn placement_frame_axis_direction_is_scale_independent() {
        let frame = AsymmetricFrames.frame("arm_L").unwrap();
        for angle in [-180., 180., 43.] {
            let expected = adjusted_frame(
                frame,
                155.,
                &json!({"frame_rotation":{"axis":[1.,-1.,1.],"angle_deg":angle}}),
                "left",
            )
            .unwrap();
            for scale in [f64::MAX, f64::MIN_POSITIVE, f64::from_bits(1)] {
                let scaled = adjusted_frame(
                    frame,
                    155.,
                    &json!({"frame_rotation":{"axis":[scale,-scale,scale],"angle_deg":angle}}),
                    "left",
                )
                .unwrap();
                assert_eq!(expected, scaled);
            }
        }
    }

    #[test]
    fn placement_frame_adjustments_refuse_malformed_and_unrepresentable_values() {
        let piece = physical_panel("sleeve", "arm", Some("R"));
        let source = json!({"schema":"fabric-pattern/1","units":"mm",
            "pieces":[piece],"seams":[]});
        let mesh = build_garment(&Pattern::new(source.clone()), 12.).unwrap();
        for (key, value) in [
            ("frame_offset_mm", json!(null)),
            ("frame_offset_mm", json!(30.)),
            ("frame_offset_mm", json!([1., 2.])),
            ("frame_offset_mm", json!([1., 2., 3., 4.])),
            ("frame_offset_mm", json!([1., "2", 3.])),
            ("frame_rotation", json!(null)),
            ("frame_rotation", json!([0., 0., 90.])),
            ("frame_rotation", json!({"axis":[0.,1.,0.]})),
            ("frame_rotation", json!({"angle_deg":90.})),
            (
                "frame_rotation",
                json!({"axis":[0.,1.,0.],"angle_deg":90.,"pivot":"origin"}),
            ),
            ("frame_rotation", json!({"axis":[0.,0.,0.],"angle_deg":0.})),
            ("frame_rotation", json!({"axis":[0.,1.],"angle_deg":90.})),
            (
                "frame_rotation",
                json!({"axis":[0.,1.,0.],"angle_deg":"90"}),
            ),
            (
                "frame_rotation",
                json!({"axis":[0.,1.,0.],"angle_deg":180.001}),
            ),
            (
                "frame_rotation",
                json!({"axis":[0.,1.,0.],"angle_deg":-180.001}),
            ),
        ] {
            let mut invalid = source.clone();
            invalid["pieces"][0]["placement"][key] = value;
            let refusal = placements(&Pattern::new(invalid), &mesh, &AsymmetricFrames).unwrap_err();
            assert!(refusal.message.contains("sleeve"));
            assert!(refusal.message.contains(key));
        }
        let mut frame = AsymmetricFrames.frame("arm_R").unwrap();
        frame.origin.x = f64::MAX;
        let refusal = adjusted_frame(
            frame,
            110.,
            &json!({"frame_offset_mm":[0.,f64::MAX,0.]}),
            "sleeve",
        )
        .unwrap_err();
        assert_eq!(refusal.code, RefusalCode::OutOfRange);
        assert!(refusal.message.contains("not representable"));
        frame.up = frame.front;
        let refusal = adjusted_frame(
            frame,
            110.,
            &json!({"frame_offset_mm":[0.,1.,0.]}),
            "sleeve",
        )
        .unwrap_err();
        assert_eq!(refusal.code, RefusalCode::DegenerateGeometry);
    }

    #[test]
    fn placement_frame_offset_clears_a_displayed_obstacle_with_the_same_flat_cut() {
        let mut piece = physical_panel("sleeve", "arm", Some("R"));
        piece["placement"]["radius_mm"] = json!(40.);
        let original = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
            "pieces":[piece.clone()],"seams":[]}));
        let mesh = build_garment(&original, 8.).unwrap();
        let base = placements(&original, &mesh, &AsymmetricFrames).unwrap();
        // A synthetic protrusion crosses the original wrap. This exercises the actual displayed-
        // surface checker without inferring anatomical hand dimensions or a successful drape.
        let obstacle = [
            Vec3::new(-0.150, -0.1, 0.35),
            Vec3::new(-0.150, 0.1, 0.35),
            Vec3::new(-0.150, 0., 0.5),
        ];
        let mut contact = crate::animation::ReplayContact::new(&obstacle, &[[0, 1, 2]]).unwrap();
        let refusal = contact
            .check(&wrapped_positions(&mesh, &base), &mesh.faces, 0)
            .unwrap_err();
        assert!(refusal.message.contains("displayed body triangle"));
        piece["placement"]["frame_offset_mm"] = json!([0., 60., 0.]);
        let adjusted = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
            "pieces":[piece],"seams":[]}));
        let adjusted_mesh = build_garment(&adjusted, 8.).unwrap();
        assert_eq!(mesh.verts2d, adjusted_mesh.verts2d);
        assert_eq!(mesh.faces, adjusted_mesh.faces);
        let moved = placements(&adjusted, &adjusted_mesh, &AsymmetricFrames).unwrap();
        contact
            .check(
                &wrapped_positions(&adjusted_mesh, &moved),
                &adjusted_mesh.faces,
                0,
            )
            .unwrap();
    }

    #[test]
    fn imported_two_panel_sleeve_keeps_seams_and_wraps_on_the_selected_limb() {
        const SOURCE: &str =
            include_str!("../../../tests/fixtures/import/synthetic-sleeve.garmentcode.json");
        let annotations: Value = serde_json::from_str(include_str!(
            "../../../tests/fixtures/import/synthetic-sleeve.annotations.json"
        ))
        .unwrap();
        struct RightOnlyFrames;
        impl PartFrames for RightOnlyFrames {
            fn frame(&self, part: &str) -> Option<PartFrame> {
                AsymmetricFrames
                    .frame(part)
                    .filter(|_| part.ends_with("_R"))
            }
            fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
                AsymmetricFrames.landmark_h(part, name)
            }
            fn section_radius(&self, part: &str, h: f64) -> f64 {
                AsymmetricFrames.section_radius(part, h)
            }
        }
        for side in ["R", "L"] {
            let mut notes = annotations.clone();
            // Two 100 mm cuff edges make a 200 mm circumference; both pieces form one sleeve.
            for (panel, angle) in [("outer", 0.), ("under", 180.)] {
                notes["panels"][panel]["sim"] = json!(true);
                notes["panels"][panel]["placement"] = json!({"part":"arm","side":side,
                    "y0_landmark":"anchor","y0":200.,"x0":0.,"theta_deg":angle,
                    "radius_mm":100. / std::f64::consts::PI});
            }
            let imported = ftx_pattern::garmentcode_import::import_garmentcode_json(
                SOURCE,
                Some(&serde_json::to_string(&notes).unwrap()),
            )
            .unwrap();
            assert_eq!(imported.report["status"], "REVIEW_REQUIRED");
            assert_eq!(imported.report["fit_spec"], annotations["fit"]);
            let pattern = Pattern::new(imported.pattern);
            assert_eq!(pattern.instances.len(), 2);
            assert_eq!(pattern.raw()["meta"]["import"]["status"], "REVIEW_REQUIRED");
            for (id, cuff, sides) in [
                ("p0000", "e0000", ["e0001", "e0003"]),
                ("p0001", "e0003", ["e0000", "e0002"]),
            ] {
                let instance = pattern.instance(id).unwrap();
                assert!(!instance.mirrored);
                assert!((instance.edge_length(cuff).unwrap() - 100.).abs() < 1e-10);
                for edge in sides {
                    assert!((instance.edge_length(edge).unwrap() - 200.).abs() < 1e-10);
                }
            }
            let flat = ftx_pattern::validate(
                &pattern,
                &imported.report["fit_spec"],
                &ftx_pattern::Measurements(json!({"cuff_pass":200.})),
            );
            assert_eq!(flat.status(), "CONVERGED");
            let mesh = build_garment(&pattern, 12.).unwrap();
            assert_eq!(mesh.instances, ["p0000", "p0001"]);
            assert_eq!(mesh.seams.len(), 2);
            assert!(mesh.seams.iter().all(|seam| !seam.pairs.is_empty()));
            assert!(!mesh.pairs.is_empty());
            let places = placements(&pattern, &mesh, &AsymmetricFrames).unwrap();
            let key = format!("arm_{side}");
            for place in &places {
                assert_eq!(place.frame, AsymmetricFrames.frame(&key).unwrap());
                assert!(!place.mirrored);
            }
            let wrapped = wrapped_positions(&mesh, &places);
            assert!(
                wrapped
                    .iter()
                    .all(|p| p.x.is_finite() && p.y.is_finite() && p.z.is_finite())
            );
            assert!(
                wrapped
                    .iter()
                    .all(|p| if side == "R" { p.x < 0. } else { p.x > 0. })
            );
            for &(a, b) in &mesh.pairs {
                assert_ne!(mesh.owner[a], mesh.owner[b]);
                assert!((wrapped[a] - wrapped[b]).norm() < 1e-12);
            }
            for t in &mesh.faces {
                let place = &places[mesh.owner[t[0]]];
                let normal = (wrapped[t[1]] - wrapped[t[0]]).cross(wrapped[t[2]] - wrapped[t[0]]);
                let center = (wrapped[t[0]] + wrapped[t[1]] + wrapped[t[2]]) / 3.;
                let mean_y = t.iter().map(|&i| mesh.verts2d[i].y).sum::<f64>() / 3.;
                let radial =
                    center - (place.frame.origin + place.frame.up * (place.h0 + mean_y)) * MM;
                assert!(normal.dot(radial) > 0.);
            }
            if side == "L" {
                assert!(placements(&pattern, &mesh, &RightOnlyFrames).is_err());
            } else {
                assert!(placements(&pattern, &mesh, &RightOnlyFrames).is_ok());
            }
        }
    }

    // Independent numerical joints and skin regions, not an anatomical body or oracle. The
    // asymmetric variant changes only left joints and radii; the unchanged right readings are
    // the compatibility control. Feed these through BodyFrames::new, not a mock PartFrames.
    fn posed_limb_model(asymmetric: bool) -> (ftx_body::AnnyModel, ftx_body::PosedBody) {
        use ftx_body::{Affine, AnnyData, AnnyModel, PosedBody};
        use ftx_core::Mat3;

        let labels = [
            "root",
            "upperarm01.R",
            "upperarm02.R",
            "wrist.R",
            "upperarm01.L",
            "upperarm02.L",
            "wrist.L",
            "upperleg01.R",
            "lowerleg01.R",
            "foot.R",
            "upperleg01.L",
            "lowerleg01.L",
            "foot.L",
            "neck01",
            "head",
        ];
        let parents = [-1, 0, 1, 2, 0, 4, 5, 0, 7, 8, 0, 10, 11, 0, 13];
        let right_shoulder = Vec3::new(-0.2, 0., 0.8);
        let right_up = Vec3::new(0.6, 0., 0.8);
        let (left_shoulder, left_up, left_radius, left_length) = if asymmetric {
            (
                Vec3::new(0.24, 0.025, 0.85),
                Vec3::new(-0.8, 0., 0.6),
                0.035,
                0.4,
            )
        } else {
            (Vec3::new(0.2, 0., 0.8), Vec3::new(-0.6, 0., 0.8), 0.02, 0.3)
        };
        let (left_hip, left_knee, left_ankle, left_leg_radius) = if asymmetric {
            (
                Vec3::new(0.11, 0., 0.54),
                Vec3::new(0.16, 0., 0.31),
                Vec3::new(0.23, 0., 0.06),
                0.045,
            )
        } else {
            (
                Vec3::new(0.08, 0., 0.5),
                Vec3::new(0.08, 0., 0.25),
                Vec3::new(0.08, 0., 0.05),
                0.025,
            )
        };
        let heads = vec![
            Vec3::ZERO,
            right_shoulder,
            right_shoulder - right_up * 0.12,
            right_shoulder - right_up * 0.3,
            left_shoulder,
            left_shoulder - left_up * 0.12,
            left_shoulder - left_up * left_length,
            Vec3::new(-0.08, 0., 0.5),
            Vec3::new(-0.08, 0., 0.25),
            Vec3::new(-0.08, 0., 0.05),
            left_hip,
            left_knee,
            left_ankle,
            Vec3::new(0., 0., 0.9),
            Vec3::new(0., 0., 0.95),
        ];
        let mut poses: Vec<_> = heads
            .iter()
            .map(|&t| Affine {
                m: Mat3::IDENTITY,
                t,
            })
            .collect();
        for (i, up) in [(1, right_up), (4, left_up)] {
            let across = Vec3::new(0., 1., 0.);
            poses[i].m = Mat3::from_cols(across, -up, across.cross(-up));
        }
        let mut vertices = vec![
            Vec3::new(-0.1, -0.05, 0.5),
            Vec3::new(0.1, -0.05, 0.5),
            Vec3::new(0.1, 0.05, 0.5),
            Vec3::new(-0.1, 0.05, 0.5),
            Vec3::new(0., 0., 0.4),
            Vec3::ZERO,
            Vec3::new(0., 0., 1.),
        ];
        let mut owners = vec![0; vertices.len()];
        owners[5] = 9; // The floor belongs to the foot, not the torso's crotch section.
        for (bone, origin, up, radius) in [
            (1, right_shoulder, right_up, 0.02),
            (4, left_shoulder, left_up, left_radius),
        ] {
            let front = Vec3::new(0., -1., 0.);
            let lat = up.cross(front);
            for offset in [front, -front, lat, -lat] {
                vertices.push(origin - up * 0.01 + offset * radius);
                owners.push(bone);
            }
        }
        let left_leg_up = (left_hip - left_ankle).normalized();
        for (bone, origin, up, radius) in [
            (7, Vec3::new(-0.08, 0., 0.425), Vec3::new(0., 0., 1.), 0.025),
            (
                10,
                Vec3::new(left_hip.x, 0., 0.425),
                left_leg_up,
                left_leg_radius,
            ),
        ] {
            for k in 0..=40 {
                for sign in [-1., 1.] {
                    vertices.push(
                        origin + up * (-0.4 + k as f64 * 0.01) + Vec3::new(0., sign * radius, 0.),
                    );
                    owners.push(bone);
                }
            }
        }
        let n = vertices.len();
        let j = labels.len();
        let model = AnnyModel::from_data(AnnyData {
            header: serde_json::from_value(json!({
                "schema":"ftxbody/1","model":"anny","anny_version":"0.6.1",
                "configuration":"synthetic independent limb regions","licence":"synthetic","package_sha256":{},
                "counts":{"vertices":n,"faces":0,"bones":j,"blendshapes":0,"phenotype_blendshapes":0,"local_changes":0,"influences":1},
                "phenotype":{"features":[],"components":[],"anchors":{},"exposed":[],"fixed_value":0.5},
                "labels":{"blendshapes":[],"bones":labels,"bone_parents":parents,"local_changes":[]},
                "y_axis":[0,1,0],"degenerate_rotation":[[1,0,0],[0,1,0],[0,0,1]],"waist_loop_final":[0,1,2,3],"arrays":{}
            })).unwrap(),
            template_vertices: vertices.clone(), faces: vec![], blendshape_row_ptr: vec![0],
            blendshape_vertex: vec![], blendshape_delta: vec![], phenotype_mask: vec![],
            template_bone_heads: heads.clone(), template_bone_tails: heads,
            bone_heads_blendshapes: vec![], bone_tails_blendshapes: vec![], bone_rolls: vec![Mat3::IDENTITY; j],
            vertex_bone_indices: owners, vertex_bone_weights: vec![1.; n],
            base_mesh_vertex_indices: (0..n as u32).collect(),
        }).unwrap();
        (
            model,
            PosedBody {
                vertices,
                bone_poses: poses,
                transforms: vec![Affine::IDENTITY; j],
            },
        )
    }

    #[test]
    fn anny_physical_panels_use_actual_asymmetric_left_joints_and_skin() {
        let (model, posed) = posed_limb_model(true);
        let frames = BodyFrames::new(&model, &posed).unwrap();
        let near = |a: f64, b: f64| assert!((a - b).abs() < 1e-10, "{a} != {b}");
        near(frames.section_radius("arm_R", 0.), 23.);
        near(frames.section_radius("arm_L", 0.), 40.25);
        near(frames.section_radius("leg_R", -200.), 25.);
        near(frames.section_radius("leg_L", -200.), 45.);
        near(frames.landmark_h("arm_R", "shoulder_tip").unwrap(), 16.);
        near(frames.landmark_h("arm_L", "shoulder_tip").unwrap(), 28.);
        near(frames.landmark_h("arm_R", "wrist").unwrap(), -300.);
        near(frames.landmark_h("arm_L", "wrist").unwrap(), -400.);
        let left_up = Vec3::new(-0.12, 0., 0.48).normalized();
        for (name, z) in [
            ("ankle", 60.),
            ("calf", 210.),
            ("knee", 310.),
            ("waist", 500.),
        ] {
            near(
                frames.landmark_h("leg_L", name).unwrap(),
                (z - 425.) / left_up.z,
            );
        }
        let mut pieces = Vec::new();
        for (part, anchor) in [("arm", "shoulder_tip"), ("leg", "knee")] {
            for side in ["R", "L"] {
                let mut piece = physical_panel(&format!("{part}_{side}"), part, Some(side));
                piece["placement"]["y0_landmark"] = json!(anchor);
                piece["placement"]["y0"] = json!(0.);
                piece["placement"]["x0"] = json!(13.);
                piece["placement"]["theta_deg"] = json!(0.);
                pieces.push(piece);
            }
        }
        let pattern = Pattern::new(
            json!({"schema":"fabric-pattern/1","units":"mm","pieces":pieces,"seams":[]}),
        );
        let mesh = build_garment(&pattern, 12.).unwrap();
        let places = placements(&pattern, &mesh, &frames).unwrap();
        let wrapped = wrapped_positions(&mesh, &places);
        let expected = [
            Vec3::new(-191.6, -30., 811.2),
            Vec3::new(219.2, -22.25, 865.6),
            Vec3::new(-80., -32., 248.),
            Vec3::new(138.75 - 2. * left_up.x, -52., 310. - 2. * left_up.z),
        ];
        for (k, id) in ["arm_R", "arm_L", "leg_R", "leg_L"].into_iter().enumerate() {
            let p = &places[k];
            let index = mesh.corner[&(id.into(), "a".into())];
            assert!(
                (wrapped[index] - expected[k] * MM).norm() < 1e-12,
                "{id}: {:?}",
                wrapped[index]
            );
            assert_eq!(p.frame, PartFrames::frame(&frames, id).unwrap());
            assert!(!p.mirrored);
            assert!((p.frame.up.cross(p.frame.front) - p.frame.lat).norm() < 1e-14);
            // The native roll uses the identical physical anchor throughout partial folding.
            for progress in [0., 0.4, 1.] {
                let rolled = roll_points(&[Vec2::new(13., -2.)], p, progress);
                assert!((rolled[0] - expected[k] * MM).norm() < 1e-12);
            }
        }
    }

    #[test]
    fn anny_symmetric_left_and_generated_mirror_pairs_keep_their_conventions() {
        let reflect = |v: Vec3| Vec3::new(-v.x, v.y, v.z);
        for asymmetric in [false, true] {
            let (model, posed) = posed_limb_model(asymmetric);
            let frames = BodyFrames::new(&model, &posed).unwrap();
            let right = PartFrames::frame(&frames, "arm_R").unwrap();
            let left = PartFrames::frame(&frames, "arm_L").unwrap();
            if !asymmetric {
                assert_eq!(left.origin, reflect(right.origin));
                assert_eq!(left.up, reflect(right.up));
                assert_eq!(left.front, reflect(right.front));
                assert_eq!(left.lat, -reflect(right.lat));
                assert_eq!(left.lat.cross(left.up), left.front);
                for name in ["shoulder_tip", "elbow", "wrist"] {
                    assert_eq!(
                        frames.landmark_h("arm_L", name),
                        frames.landmark_h("arm_R", name)
                    );
                }
            } else {
                assert_ne!(left.origin, reflect(right.origin));
            }
            let mut piece = physical_panel("pair", "arm", None);
            piece["cut"]["qty"] = json!(2);
            piece["placement"]["y0_landmark"] = json!("shoulder_tip");
            let pattern = Pattern::new(
                json!({"schema":"fabric-pattern/1","units":"mm","pieces":[piece],"seams":[]}),
            );
            let mesh = build_garment(&pattern, 12.).unwrap();
            let places = placements(&pattern, &mesh, &frames).unwrap();
            assert_eq!(places[0].frame, right);
            assert_eq!(places[1].frame, right);
            assert!(!places[0].mirrored && places[1].mirrored);
            let r = wrap_points(&[Vec2::new(23., 7.)], &places[0])[0];
            let l = wrap_points(&[Vec2::new(-23., 7.)], &places[1])[0];
            assert_eq!(l, reflect(r));
        }
    }

    #[test]
    fn mirrored_limb_instances_wrap_their_own_limb_when_limbs_are_posed_independently() {
        let mut piece = physical_panel("pair", "arm", None);
        piece["cut"]["qty"] = json!(2);
        piece["placement"]["y0_landmark"] = json!("shoulder_tip");
        let pattern = Pattern::new(
            json!({"schema":"fabric-pattern/1","units":"mm","pieces":[piece],"seams":[]}),
        );
        let mesh = build_garment(&pattern, 12.).unwrap();
        let (lo, hi) = mesh.inst_range[1];
        // Each wrapped point of the mirrored instance (mm) and its distance from a limb's axis.
        let off_axis = |place: &WrapPlacement, limb: PartFrame| {
            wrap_points(&mesh.verts2d[lo..hi], place)
                .into_iter()
                .map(|p| {
                    let d = p / MM - limb.origin;
                    (d - limb.up * d.dot(limb.up)).norm()
                })
                .collect::<Vec<_>>()
        };
        for asymmetric in [false, true] {
            let (model, posed) = posed_limb_model(asymmetric);
            let frames = BodyFrames::new(&model, &posed).unwrap();
            let left = PartFrames::frame(&frames, "arm_L").unwrap();
            let reference = placements(&pattern, &mesh, &frames).unwrap();
            for arms in [
                None,
                Some(ArmPose {
                    left_abduction_deg: 35.,
                    right_abduction_deg: 35.,
                }),
            ] {
                let legacy = PosedFrames::new(&frames, arms);
                assert!(!legacy.independent_limbs());
                let unchanged = placements(&pattern, &mesh, &legacy).unwrap();
                assert_eq!(
                    wrapped_positions(&mesh, &unchanged),
                    wrapped_positions(&mesh, &reference),
                );
            }
            let posed = PosedFrames::new(
                &frames,
                Some(ArmPose {
                    left_abduction_deg: 70.,
                    right_abduction_deg: 35.,
                }),
            );
            assert!(posed.independent_limbs());
            let own = placements(&pattern, &mesh, &posed).unwrap();
            // The right instance is placed as before; the mirrored one stays a mirrored instance.
            assert_eq!(own[0].frame, reference[0].frame);
            assert!(own[1].mirrored && !own[1].own_side);
            if !asymmetric {
                // A symmetric pose: the same placement, bit for bit.
                assert_eq!(own[1].frame, reference[1].frame);
                assert_eq!(
                    wrapped_positions(&mesh, &own),
                    wrapped_positions(&mesh, &reference)
                );
            } else {
                // The left sleeve lies on its wrap cylinder round the left arm itself...
                for d in off_axis(&own[1], left) {
                    assert!(
                        (d - own[1].radius).abs() < 1e-9 * own[1].radius,
                        "{d} vs {}",
                        own[1].radius
                    );
                }
                // ...where the reference puts it round the reflection of the right arm.
                assert!(
                    off_axis(&reference[1], left)
                        .iter()
                        .any(|d| (d - reference[1].radius).abs() > 1.)
                );
            }
        }
    }

    #[test]
    fn anny_missing_left_region_refuses_instead_of_borrowing_the_right() {
        let (model, posed) = posed_limb_model(true);
        let mut data = model.data().clone();
        for bone in &mut data.vertex_bone_indices {
            if *bone == 4 {
                *bone = 1;
            }
        }
        let model = ftx_body::AnnyModel::from_data(data).unwrap();
        let error = BodyFrames::new(&model, &posed).unwrap_err();
        assert_eq!(error.code, RefusalCode::DegenerateGeometry);
        assert!(error.message.contains("left upper-arm"));
    }

    #[test]
    fn physical_legs_use_the_selected_side_at_the_completed_wrap() {
        let mut right = physical_panel("right", "leg", Some("R"));
        let mut left = physical_panel("left", "leg", Some("L"));
        for (piece, angle) in [(&mut right, 90.), (&mut left, -90.)] {
            piece["placement"]["radius_mm"] = json!(30.);
            piece["placement"]["theta_deg"] = json!(angle);
            piece["placement"]["x0"] = json!(13.);
        }
        let pattern = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
            "pieces":[right,left],"seams":[]}));
        let mesh = build_garment(&pattern, 12.).unwrap();
        let places = placements(&pattern, &mesh, &AsymmetricFrames).unwrap();
        for (k, p) in places.iter().enumerate() {
            assert!(p.own_side && !p.mirrored);
            assert_eq!(p.own_side_left, k == 1);
            let (lo, hi) = mesh.inst_range[k];
            let wrapped = wrap_points(&mesh.verts2d[lo..hi], p);
            assert!(
                wrapped
                    .iter()
                    .all(|q| if k == 0 { q.x <= -MM } else { q.x >= MM })
            );
            let anchor = [Vec2::new(p.x0, 0.)];
            let flat = roll_points(&anchor, p, 0.)[0];
            assert!(if k == 0 { flat.x > 0. } else { flat.x < 0. });
            let completed = roll_points(&anchor, p, 1.)[0];
            assert_eq!(completed.x, if k == 0 { -MM } else { MM });
        }
    }

    #[test]
    fn absent_physical_side_preserves_pair_fold_and_single_placement() {
        let mut pair = physical_panel("pair", "leg", None);
        pair["cut"]["qty"] = json!(2);
        let mut fold = physical_panel("fold", "torso", None);
        fold["cut"]["on_fold"] = json!("e3");
        let single = physical_panel("single", "arm", None);
        let pattern = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
            "pieces":[pair,fold,single],"seams":[]}));
        let mesh = build_garment(&pattern, 12.).unwrap();
        let places = placements(&pattern, &mesh, &DummyFrames).unwrap();
        assert_eq!(mesh.instances, ["pair.R", "pair.L", "fold", "single"]);
        for (k, p) in places.iter().enumerate() {
            assert_eq!(p.mirrored, k == 1);
            assert_eq!(p.own_side, k < 2);
            assert!(!p.own_side_left);
            assert_eq!(p.x0, 17.);
            assert_eq!(p.h0, 495.);
            assert_eq!(p.radius, 87.);
        }
        let q = [Vec2::new(23., 7.)];
        let q_mirror = [Vec2::new(-23., 7.)];
        let right = wrap_points(&q, &places[0])[0];
        let left = wrap_points(&q_mirror, &places[1])[0];
        assert_eq!(left, Vec3::new(-right.x, right.y, right.z));
    }

    #[test]
    fn material_axes_scale_then_mirror_with_each_instance() {
        let pattern = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
            "pieces":[{"id":"p","cut":{"qty":2},"sim_scale":[2,0.5],
                "grain":{"p0":[0,0],"p1":[3,4]},
                "vertices":{"a":[0,0],"b":[40,0],"c":[40,20],"d":[0,20]},
                "edges":[{"id":"e0","from":"a","to":"b"},{"id":"e1","from":"b","to":"c"},
                    {"id":"e2","from":"c","to":"d"},{"id":"e3","from":"d","to":"a"}],
                "placement":{"part":"torso"}}],"seams":[]}));
        let mesh = build_garment(&pattern, 15.).unwrap();
        let rest = grain_rest(&pattern, &mesh, true).unwrap();
        assert_eq!(mesh.instances.len(), 2);
        for (k, id) in mesh.instances.iter().enumerate() {
            let mirrored = pattern.instance(id).unwrap().mirrored;
            let direction = Vec2::new(if mirrored { -6. } else { 6. }, 2.).normalized();
            let (lo, hi) = mesh.inst_range[k];
            for (p, r) in mesh.verts2d[lo..hi].iter().zip(&rest[lo..hi]) {
                let expected = Vec2::new(direction.dot(*p), direction.cross(*p)) * 1e-3;
                assert!((*r - expected).norm() < 1e-15);
            }
        }
    }

    struct DummyFrames;
    impl PartFrames for DummyFrames {
        fn frame(&self, _: &str) -> Option<PartFrame> {
            Some(PartFrame {
                origin: Vec3::ZERO,
                up: Vec3::new(0.0, 0.0, 1.0),
                front: Vec3::new(0.0, -1.0, 0.0),
                lat: Vec3::new(1.0, 0.0, 0.0),
            })
        }
        fn landmark_h(&self, _: &str, _: &str) -> Option<f64> {
            Some(500.0)
        }
        fn section_radius(&self, _: &str, _: f64) -> f64 {
            80.0
        }
    }

    #[test]
    fn fluted_wrap_closes_and_preserves_cut_length_through_roll() {
        let skirt = |n: f64, plane: bool, part: &str| {
            let mut piece = physical_panel("skirt", part, None);
            piece["placement"]["flutes"] = json!(n);
            piece["placement"]["plane"] = json!(plane);
            Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
                "pieces":[piece],"seams":[]}))
        };
        let mesh = build_garment(&skirt(10., false, "torso"), 12.).unwrap();
        for (n, plane, part) in [
            (3., false, "torso"),
            (33., false, "torso"),
            (6.5, false, "torso"),
            (6., true, "torso"),
            (6., false, "leg"),
            (6., true, "arm"),
            (6.5, false, "arm"),
        ] {
            assert!(placements(&skirt(n, plane, part), &mesh, &DummyFrames).is_err());
        }
        for n in [4., 9., 32.] {
            let p = placements(&skirt(n, false, "torso"), &mesh, &DummyFrames).unwrap()[0];
            let length = std::f64::consts::TAU * p.radius;
            let cut: Vec<_> = (-8192..=8192)
                .map(|i| Vec2::new(p.x0 + length * f64::from(i) / 16384., 0.))
                .collect();
            let wrapped = wrap_points(&cut, &p);
            assert!((wrapped[0] - wrapped[16384]).norm() < 1e-12);
            let r = |v: &Vec3| v.x.hypot(v.y);
            assert!(wrapped.iter().map(r).fold(0., f64::max) > 0.82 * p.radius * MM);
            assert!(wrapped.iter().map(r).fold(1., f64::min) < 0.8 * p.radius * MM);
            for k in [0., 0.5, 0.999999, 1.] {
                let path = roll_points(&cut, &p, k);
                assert!((path[8192] - wrapped[8192]).norm() < 1e-9);
                for pair in path.windows(2) {
                    let ratio = (pair[1] - pair[0]).norm() * 16384. / (length * MM);
                    assert!((ratio - 1.).abs() < 1e-5);
                }
                if k > 0.99 {
                    assert!((path[0] - wrapped[0]).norm() < 1e-6);
                }
            }
        }
    }

    #[test]
    fn fluted_sleeves_follow_the_arm_and_mirror_through_roll() {
        let mut sleeve = physical_panel("sleeve", "arm", None);
        sleeve["cut"]["qty"] = json!(2);
        sleeve["placement"]["flutes"] = json!(6);
        let pattern = Pattern::new(json!({"schema":"fabric-pattern/1","units":"mm",
            "pieces":[sleeve],"seams":[]}));
        let mesh = build_garment(&pattern, 10.).unwrap();
        let places = placements(&pattern, &mesh, &AsymmetricFrames).unwrap();
        let right = places.iter().find(|p| !p.mirrored).unwrap();
        let left = places.iter().find(|p| p.mirrored).unwrap();
        assert_eq!(right.flutes, Some(6));
        let cut = [
            Vec2::new(13., -2.),
            Vec2::new(13., 28.),
            Vec2::new(37., -2.),
        ];
        let reflected = cut.map(|q| Vec2::new(-q.x, q.y));
        let wrapped = wrap_points(&cut, right);
        let plain = WrapPlacement {
            flutes: None,
            ..*right
        };
        assert!((wrapped[0] - wrap_points(&cut, &plain)[0]).norm() > MM);
        for k in [0., 0.5, 0.999999, 1.] {
            let r = roll_points(&cut, right, k);
            let l = roll_points(&reflected, left, k);
            assert!((r[1] - r[0] - right.frame.up * (30. * MM)).norm() < 1e-9);
            for (i, v) in r.iter().enumerate() {
                assert!((l[i] - Vec3::new(-v.x, v.y, v.z)).norm() < 1e-9);
                if k > 0.99 {
                    assert!((*v - wrapped[i]).norm() < 1e-6);
                }
            }
        }
    }

    #[test]
    fn a_level_placement_lays_a_crown_flat_face_up_on_the_axis() {
        // A hat's crown: a square standing in for the disc, its centre (40, 30) on the axis 12 mm over the landmark.
        let crown = |placement: Value| {
            Pattern::new(
                json!({"schema":"fabric-pattern/1","units":"mm","seams":[],"pieces":[{
                "id":"crown","cut":{"qty":1},"grain":[[40,0],[40,60]],
                "vertices":{"a":[10,0],"b":[70,0],"c":[70,60],"d":[10,60]},
                "edges":[{"id":"e0","from":"a","to":"b"},{"id":"e1","from":"b","to":"c"},
                    {"id":"e2","from":"c","to":"d"},{"id":"e3","from":"d","to":"a"}],
                "placement":placement}]}),
            )
        };
        let pattern = crown(
            json!({"part":"torso","plane":true,"y0_landmark":"head_top","x0":40,"y0":30,"rise_mm":12}),
        );
        let mesh = build_garment(&pattern, 10.).unwrap();
        let places = placements(&pattern, &mesh, &DummyFrames).unwrap();
        assert_eq!((places[0].plane_y0, places[0].h0), (Some(30.0), 512.0));
        let x = wrapped_positions(&mesh, &places);
        for (q, p) in mesh.verts2d.iter().zip(&x) {
            // level at the landmark + rise; piece +x to the wearer's right (−lat), +y to the front (−y here)
            let expected = Vec3::new(-(q.x - 40.0), -(q.y - 30.0), 512.0) * MM;
            assert!((*p - expected).norm() < 1e-12, "{p:?} vs {expected:?}");
        }
        for f in &mesh.faces {
            let n = (x[f[1]] - x[f[0]]).cross(x[f[2]] - x[f[0]]);
            assert!(n.z > 0.0, "the public side faces up");
        }
        // turned a quarter about the axis, +x points to the front
        let turned = crown(json!({"part":"torso","plane":true,"x0":40,"y0":30,"theta_deg":90}));
        let x = wrapped_positions(&mesh, &placements(&turned, &mesh, &DummyFrames).unwrap());
        let b = mesh
            .verts2d
            .iter()
            .position(|q| (q.x - 70.0).abs() < 1e-9 && (q.y - 30.0).abs() < 1e-9)
            .expect("the right edge is sampled at its middle");
        assert!((x[b] - Vec3::new(0.0, -30.0, 500.0) * MM).norm() < 1e-12);
        let refuse =
            |placement: Value| placements(&crown(placement), &mesh, &DummyFrames).unwrap_err();
        assert!(
            refuse(json!({"part":"arm","plane":true}))
                .message
                .contains("torso")
        );
        assert!(
            refuse(json!({"part":"torso","rise_mm":5}))
                .message
                .contains("plane: true")
        );
        assert!(
            refuse(json!({"part":"torso","plane":"yes"}))
                .message
                .contains("true or false")
        );
        assert!(
            refuse(json!({"part":"torso","plane":true,"rise_mm":"high"}))
                .message
                .contains("number")
        );
    }

    #[test]
    fn inferred_placement_clearance_and_radius_keys_are_honoured() {
        let pattern = Pattern::new(json!({
            "schema": "fabric-pattern/1",
            "units": "mm",
            "pieces": [
                {
                    "id": "bodice",
                    "cut": {"qty": 1},
                    "vertices": {"a": [0, 0], "b": [50, 0], "c": [50, 50], "d": [0, 50]},
                    "edges": [
                        {"id": "e0", "from": "a", "to": "b"},
                        {"id": "e1", "from": "b", "to": "c"},
                        {"id": "e2", "from": "c", "to": "d"},
                        {"id": "e3", "from": "d", "to": "a"}
                    ],
                    "placement": {"part": "torso", "clearance": 20.0, "inferred": true}
                },
                {
                    "id": "sleeve",
                    "cut": {"qty": 1},
                    "vertices": {"a": [0, 0], "b": [50, 0], "c": [50, 50], "d": [0, 50]},
                    "edges": [
                        {"id": "e0", "from": "a", "to": "b"},
                        {"id": "e1", "from": "b", "to": "c"},
                        {"id": "e2", "from": "c", "to": "d"},
                        {"id": "e3", "from": "d", "to": "a"}
                    ],
                    "placement": {"part": "arm", "y0_landmark": "shoulder_tip", "radius": 38.95, "inferred": true}
                }
            ],
            "seams": []
        }));
        let mesh = build_garment(&pattern, 25.0).unwrap();
        let pl = placements(&pattern, &mesh, &DummyFrames).unwrap();
        assert_eq!(pl.len(), 2);
        assert!((pl[0].radius - 100.0).abs() < 1e-12);
        assert!((pl[1].radius - 38.95).abs() < 1e-12);
    }

    /// A cut-2 torso piece whose front edge (x = `edge`) is anchored at the front (theta 0) at x0 = 100.
    fn front_pair(edge: f64) -> Pattern {
        Pattern::new(json!({
            "schema": "fabric-pattern/1",
            "units": "mm",
            "pieces": [{
                "id": "front",
                "cut": {"qty": 2},
                "vertices": {"a": [0, 0], "b": [edge, 0], "c": [edge, 60], "d": [0, 60]},
                "edges": [
                    {"id": "hem", "from": "a", "to": "b"},
                    {"id": "front_edge", "from": "b", "to": "c"},
                    {"id": "neck", "from": "c", "to": "d"},
                    {"id": "side", "from": "d", "to": "a"}
                ],
                "placement": {"part": "torso", "theta_deg": 0, "x0": 100, "clearance_mm": 20}
            }],
            "seams": []
        }))
    }

    #[test]
    fn a_front_lapped_past_centre_front_starts_its_mirror_one_layer_out() {
        // 20 mm past centre front: the two fronts would cover the same 40 mm of the wrap at one radius.
        let pattern = front_pair(120.0);
        let mesh = build_garment(&pattern, 20.0).unwrap();
        let pl = placements(&pattern, &mesh, &DummyFrames).unwrap();
        let (r, l) = (
            pl.iter().find(|p| !p.mirrored).unwrap(),
            pl.iter().find(|p| p.mirrored).unwrap(),
        );
        assert!(
            (l.radius - r.radius - LAP_GAP_MM).abs() < 1e-12,
            "{} vs {}",
            l.radius,
            r.radius
        );
        // No start point of one front lies within the gap of the other's surface over the shared arc.
        let x = wrapped_positions(&mesh, &pl);
        let (rk, lk) = (
            pl.iter().position(|p| !p.mirrored).unwrap(),
            pl.iter().position(|p| p.mirrored).unwrap(),
        );
        let (rl, rh) = mesh.inst_range[rk];
        let (ll, lh) = mesh.inst_range[lk];
        let nearest = (ll..lh)
            .flat_map(|i| (rl..rh).map(move |j| (i, j)))
            .map(|(i, j)| (x[i] - x[j]).norm())
            .fold(f64::INFINITY, f64::min);
        assert!(nearest > 0.5 * LAP_GAP_MM * 1e-3, "nearest {nearest} m");
    }

    #[test]
    fn fronts_that_meet_or_part_at_centre_front_keep_one_radius() {
        for edge in [100.0, 90.0] {
            let pattern = front_pair(edge);
            let mesh = build_garment(&pattern, 20.0).unwrap();
            let pl = placements(&pattern, &mesh, &DummyFrames).unwrap();
            assert_eq!(pl.len(), 2);
            assert!(
                (pl[0].radius - pl[1].radius).abs() < 1e-12,
                "edge {edge}: {} vs {}",
                pl[0].radius,
                pl[1].radius
            );
        }
    }

    #[test]
    fn elastic_ring_refuses_zero_perimeter_degenerate_ring_instead_of_nan() {
        let mesh = GarmentMesh {
            instances: vec!["band".into()],
            verts2d: vec![Vec2::ZERO; 3],
            faces: Vec::new(),
            owner: vec![0, 0, 0],
            inst_range: vec![(0, 3)],
            pairs: Vec::new(),
            seams: Vec::new(),
            corner: BTreeMap::new(),
            index: BTreeMap::new(),
            creases: Vec::new(),
            closure_pairs: 0,
        };
        let weld = vec![0, 1, 2];
        let casing = ElasticCasing {
            instance: "band".into(),
            length: 0.4,
            ea: ELASTIC_EA,
            material: None,
            load_instances: vec!["band".into()],
        };
        let path = vec![0, 1, 2, 0];
        let err = elastic_ring(&mesh, &weld, &casing, "top edge", &[&path]).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("zero or non-finite perimeter"));
    }

    #[test]
    fn max_speed_or_nan_propagates_nan_instead_of_reporting_zero() {
        assert_eq!(max_speed_or_nan(&[]), 0.0);
        assert!((max_speed_or_nan(&[Vec3::new(3.0, 4.0, 0.0)]) - 5.0).abs() < 1e-12);
        assert!(
            max_speed_or_nan(&[Vec3::new(1.0, 0.0, 0.0), Vec3::new(f64::NAN, 0.0, 0.0)]).is_nan()
        );
        assert!(max_speed_or_nan(&[Vec3::new(f64::INFINITY, 0.0, 0.0)]).is_infinite());
    }

    fn body_start_recovery_fixture() -> (
        GarmentMesh,
        StartState,
        Vec<usize>,
        ClothModel,
        Body,
        NearestTree,
    ) {
        let mesh = GarmentMesh {
            instances: vec!["panel".into()],
            verts2d: vec![
                Vec2::new(10.0, 10.0),
                Vec2::new(30.0, 10.0),
                Vec2::new(10.0, 30.0),
            ],
            faces: vec![[0, 1, 2]],
            owner: vec![0; 3],
            inst_range: vec![(0, 3)],
            pairs: Vec::new(),
            seams: Vec::new(),
            corner: BTreeMap::new(),
            index: BTreeMap::new(),
            creases: Vec::new(),
            closure_pairs: 0,
        };
        let outside: Vec<_> = mesh
            .verts2d
            .iter()
            .map(|p| Vec3::new(p.x * MM, p.y * MM, 0.2))
            .collect();
        // A recorded terminal candidate inside the closed body. The original pre-sewn
        // triangle is outside and already at rest; this isolates the refused-build handoff.
        let start = StartState {
            wrapped: outside.clone(),
            presewn: outside.clone(),
            groups: Vec::new(),
            relaxed: outside.iter().map(|p| Vec3::new(p.x, p.y, 0.01)).collect(),
            relax_iterations: crate::start::RELAX_ITERS,
            block_p95: vec![9.0],
            gather_weights: vec![1.0; 3],
        };
        let model = ClothModel::new(
            mesh.verts2d.iter().map(|p| *p * MM).collect(),
            &mesh.faces,
            Fabric::default().membrane(0.05),
            1e-5,
            0.2,
        )
        .unwrap();
        let vertices = vec![
            Vec3::ZERO,
            Vec3::new(0.1, 0.0, 0.0),
            Vec3::new(0.0, 0.1, 0.0),
            Vec3::new(0.0, 0.0, 0.1),
        ];
        let triangles = vec![[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
        let tree = NearestTree::new(vertices.clone(), triangles.clone()).unwrap();
        let body = Body::new(vertices, triangles, 0.01).unwrap();
        assert!(body.closed);
        (mesh, start, vec![0, 1, 2], model, body, tree)
    }

    #[test]
    fn local_fold_recovery_distinguishes_a_fold_from_independent_layers() {
        let points = [
            Vec3::ZERO,
            Vec3::new(0.02, 0., 0.),
            Vec3::new(0., 0.02, 0.),
            Vec3::new(0.005, 0.005, -0.003),
            Vec3::new(0.005, 0.005, 0.003),
            Vec3::new(0.025, 0.005, 0.),
        ];
        let contact = |corner| {
            Contact::new(
                Body::empty(),
                crate::run::DrapeOptions::default().contact,
                vec![[0, 1, 2], [corner, 3, 4]],
                |_, _| 0.01,
            )
        };
        let mut work = crate::start::RepulsionWork::new(SelfRepulsionOptions::default());
        let mut mask = [false; 6];
        assert!(mark_crossed_folds(&contact(5).cloth, &points, &mut mask, &mut work).unwrap());
        assert_eq!(mask, [false; 6]);
        assert!(mark_crossed_folds(&contact(0).cloth, &points, &mut mask, &mut work).unwrap());
        assert_eq!(mask, [true, true, true, true, true, false]);

        // The same two faces joined round a loop of `n` more edges: a pocket up to `FOLD_REACH` edges round.
        for (n, fold) in [(4, true), (5, false)] {
            let mut points = points.to_vec();
            let (mut faces, mut last) = (vec![[0, 1, 2], [5, 3, 4]], 1);
            for i in 1..=n {
                let round = |k: f64, r: f64| {
                    let (s, c) = det::sin_cos(std::f64::consts::TAU * (0.5 + k / n as f64));
                    Vec3::new(0.045 + r * c, r * s, 0.0)
                };
                points.push(round(i as f64 - 0.5, 0.03));
                let next = if i == n { 5 } else { points.len() };
                if i < n {
                    points.push(round(i as f64, 0.02));
                }
                faces.push([last, next, points.len() - if i < n { 2 } else { 1 }]);
                last = next;
            }
            let ring = Contact::new(
                Body::empty(),
                crate::run::DrapeOptions::default().contact,
                faces,
                |_, _| 0.01,
            );
            let mut mask = vec![false; points.len()];
            assert!(mark_crossed_folds(&ring.cloth, &points, &mut mask, &mut work).unwrap());
            // Both faces and the loop's own vertices move; the corners outside it stay.
            let moved: Vec<_> = (0..mask.len()).filter(|&v| mask[v]).collect();
            let pocket = vec![0, 1, 2, 3, 4, 5, 7, 9, 11];
            assert_eq!(moved, if fold { pocket } else { Vec::new() });
        }

        let mut folded = points;
        folded[3].z = 0.001;
        assert!(
            !mark_crossed_folds(&contact(0).cloth, &folded, &mut [false; 6], &mut work).unwrap()
        );
        let mut limited = crate::start::RepulsionWork::new(SelfRepulsionOptions {
            max_candidate_checks: 1,
            ..SelfRepulsionOptions::default()
        });
        let err = mark_crossed_folds(&contact(0).cloth, &points, &mut mask, &mut limited)
            .expect_err("a last retry cannot renew exhausted work");
        assert_eq!(err.code, RefusalCode::BudgetExceeded);
    }

    #[test]
    fn local_start_repair_clears_display_after_all_checkpoints_cross() {
        // A horizontal panel over a flat collider. The full skin slopes 1 mm
        // through the panel. Every ordinary relaxation checkpoint is identical.
        let pattern = Pattern::new(json!({
            "schema":"fabric-pattern/1","units":"mm","seams":[],"pieces":[{
                "id":"panel","cut":{"qty":1},"grain":[[10,0],[10,20]],
                "vertices":{"a":[0,0],"b":[20,0],"c":[20,20],"d":[0,20]},
                "edges":[{"id":"a","from":"a","to":"b"},{"id":"b","from":"b","to":"c"},
                    {"id":"c","from":"c","to":"d"},{"id":"d","from":"d","to":"a"}],
                "placement":{"part":"torso","plane":true,"y0_landmark":"waist","x0":10,"y0":10}
            }]
        }));
        let surface = |z: f64, slope: f64| {
            [
                Vec3::new(-0.1, -0.1, z - slope),
                Vec3::new(0.1, -0.1, z + slope),
                Vec3::new(0., 0.1, z),
            ]
        };
        let faces = [[0, 1, 2]];
        let collider = surface(0.45, 0.);
        let mut display =
            crate::animation::ReplayContact::new(&surface(0.5, 0.01), &faces).unwrap();
        let build = |spacing, check: Option<&mut crate::animation::ReplayContact>| {
            let opts = crate::run::DrapeOptions {
                spacing,
                self_contact: Some(crate::run::DrapeOptions::default().contact),
                ..crate::run::DrapeOptions::default()
            };
            build_scene_resolved_with_options(
                &pattern,
                build_garment(&pattern, spacing).unwrap(),
                &DummyFrames,
                (&collider, &faces),
                &crate::material::resolve(&pattern, &opts).unwrap(),
                &[],
                check,
                SceneBuildOptions::default(),
                None,
            )
            .unwrap()
        };
        let original = build(10., None);
        assert_eq!(original.start_local_repair, None);
        assert!(
            display
                .check(&original.positions(), &original.mesh.faces, 87)
                .is_err()
        );
        let recovered = build(10., Some(&mut display));
        let (count, peak) = recovered.start_local_repair.unwrap();
        assert_eq!(count, original.solver.x.len());
        assert!((5.7..5.9).contains(&peak));
        assert_eq!(recovered.weld, original.weld);
        assert_eq!(recovered.mesh.verts2d, original.mesh.verts2d);
        assert_eq!(recovered.start.presewn, original.start.presewn);
        assert!(
            recovered.start.block_p95.last().unwrap() > original.start.block_p95.last().unwrap()
        );
        assert_eq!(recovered.start.relaxed, recovered.positions());
        display
            .check(&recovered.positions(), &recovered.mesh.faces, 87)
            .unwrap();
        assert_eq!(recovered.start_fold_refused, None);
        let limited = build(2.5, Some(&mut display));
        assert_eq!(limited.start_local_repair, None);
        // The refused repair says why, and leaves relaxing again with the layers held apart open.
        let why = limited.start_fold_refused.as_deref().unwrap();
        assert!(
            why.contains("past the limit of two mesh spacings (5.0 mm)"),
            "{why}"
        );
        assert!(limited.start_repairs_refused.is_empty());
        assert!(
            display
                .check(&limited.positions(), &limited.mesh.faces, 87)
                .is_err()
        );
    }

    #[test]
    fn a_start_with_layers_too_close_but_not_crossed_is_pushed_apart() {
        // Two panels wrapped `gap` mm apart, with no declared order. The cloth is 2 mm thick.
        let build = |gap: f64| {
            let panel = |id, radius| {
                json!({
                    "id":id,"cut":{"qty":1},"grain":[[10,0],[10,20]],
                    "vertices":{"a":[0,0],"b":[20,0],"c":[20,20],"d":[0,20]},
                    "edges":[{"id":"a","from":"a","to":"b"},{"id":"b","from":"b","to":"c"},
                        {"id":"c","from":"c","to":"d"},{"id":"d","from":"d","to":"a"}],
                    "placement":{"part":"torso","radius_mm":radius,"y0_landmark":"waist","x0":10}
                })
            };
            let pattern = Pattern::new(json!({
                "schema":"fabric-pattern/1","units":"mm","seams":[],
                "pieces":[panel("inner", 100.), panel("outer", 100. + gap)]
            }));
            let opts = crate::run::DrapeOptions {
                spacing: 10.,
                self_contact: Some(ContactParams {
                    thickness: 0.002,
                    ..crate::run::DrapeOptions::default().contact
                }),
                ..crate::run::DrapeOptions::default()
            };
            let collider = [
                Vec3::new(-0.1, -0.07, 0.4),
                Vec3::new(0.1, -0.07, 0.4),
                Vec3::new(0., -0.07, 0.6),
            ];
            build_scene_resolved_with_options(
                &pattern,
                build_garment(&pattern, opts.spacing).unwrap(),
                &DummyFrames,
                (&collider, &[[0, 1, 2]]),
                &crate::material::resolve(&pattern, &opts).unwrap(),
                &[],
                None,
                SceneBuildOptions::default(),
                None,
            )
            .unwrap()
        };
        let clear = build(2.5);
        assert_eq!(clear.start_local_repair, None);
        let close = build(1.5);
        let (moved, max_mm) = close.start_local_repair.unwrap();
        assert!(
            moved > 0 && (0.25..1.5).contains(&max_mm),
            "{moved} {max_mm}"
        );
        assert_eq!(close.start_fold_refused, None);
        // The outer panel is still the outer one, now by more than the cloth is thick.
        let radii = |instance: usize| {
            let (lo, hi) = close.mesh.inst_range[instance];
            close.positions()[lo..hi]
                .iter()
                .map(|p| p.x.hypot(p.y))
                .fold((f64::MAX, f64::MIN), |(a, b), r| (a.min(r), b.max(r)))
        };
        let (inner, outer) = (radii(0), radii(1));
        assert!(outer.0 - inner.1 > 0.0019, "{inner:?} {outer:?}");
        // In the same place there is no outer one, and none is made up.
        let same = build(0.0);
        assert_eq!(same.start_local_repair, None);
        let why = same.start_fold_refused.as_deref().unwrap();
        assert!(why.contains("nothing says which"), "{why}");
    }

    #[test]
    fn a_layered_start_also_clears_the_displayed_body() {
        // A second skin crosses the inner layer after the coincident panels
        // have been put in order. Both repairs must survive admission.
        let panel = |id, layer| {
            json!({
                "id":id,"outfit_layer":layer,"cut":{"qty":1},"grain":[[10,0],[10,20]],
                "vertices":{"a":[0,0],"b":[20,0],"c":[20,20],"d":[0,20]},
                "edges":[{"id":"a","from":"a","to":"b"},{"id":"b","from":"b","to":"c"},
                    {"id":"c","from":"c","to":"d"},{"id":"d","from":"d","to":"a"}],
                "placement":{"part":"torso","radius_mm":100,"y0_landmark":"waist","x0":10}
            })
        };
        let pattern = Pattern::new(json!({
            "schema":"fabric-pattern/1","units":"mm","seams":[],
            "pieces":[panel("inner", 0), panel("outer", 1)]
        }));
        let surface = |y: f64, slope: f64| {
            [
                Vec3::new(-0.1, y - slope, 0.4),
                Vec3::new(0.1, y + slope, 0.4),
                Vec3::new(0., y, 0.6),
            ]
        };
        let faces = [[0, 1, 2]];
        let opts = crate::run::DrapeOptions {
            spacing: 10.,
            self_contact: Some(ContactParams {
                dhat: 0.003,
                thickness: 0.002,
                ..crate::run::DrapeOptions::default().contact
            }),
            ..crate::run::DrapeOptions::default()
        };
        let build = |display: Option<&mut crate::animation::ReplayContact>| {
            build_scene_resolved_with_options(
                &pattern,
                build_garment(&pattern, opts.spacing).unwrap(),
                &DummyFrames,
                (&surface(-0.07, 0.), &faces),
                &crate::material::resolve(&pattern, &opts).unwrap(),
                &[],
                display,
                SceneBuildOptions::default(),
                None,
            )
            .unwrap()
        };
        let original = build(None);
        assert!(original.start_layer_separation.is_some());
        assert!(original.start_local_repair.is_none());
        let mut display =
            crate::animation::ReplayContact::new(&surface(-0.09, 0.009), &faces).unwrap();
        assert!(
            display
                .check(&original.positions(), &original.mesh.faces, 87)
                .is_err()
        );
        let recovered = build(Some(&mut display));
        assert_eq!(
            recovered.start_layer_separation,
            original.start_layer_separation
        );
        assert!(recovered.start_local_repair.is_some());
        assert_eq!(recovered.mesh.verts2d, original.mesh.verts2d);
        display
            .check(&recovered.positions(), &recovered.mesh.faces, 87)
            .unwrap();
    }

    #[test]
    fn a_layered_start_puts_swapped_garments_back_in_order() {
        // The panel worn outside wraps at the smaller radius. Nothing crosses, so only the declared order
        // tells this start from a good one.
        let outfit = |layers: [Option<u64>; 2]| {
            let panel = |id, layer: Option<u64>, radius| {
                json!({
                    "id":id,"outfit_layer":layer,"cut":{"qty":1},"grain":[[10,0],[10,20]],
                    "vertices":{"a":[0,0],"b":[20,0],"c":[20,20],"d":[0,20]},
                    "edges":[{"id":"a","from":"a","to":"b"},{"id":"b","from":"b","to":"c"},
                        {"id":"c","from":"c","to":"d"},{"id":"d","from":"d","to":"a"}],
                    "placement":{"part":"torso","radius_mm":radius,"y0_landmark":"waist","x0":10}
                })
            };
            Pattern::new(json!({
                "schema":"fabric-pattern/1","units":"mm","seams":[],
                "pieces":[panel("inner", layers[0], 110), panel("outer", layers[1], 100)]
            }))
        };
        let body = [
            Vec3::new(-0.1, -0.07, 0.4),
            Vec3::new(0.1, -0.07, 0.4),
            Vec3::new(0., -0.07, 0.6),
        ];
        let opts = crate::run::DrapeOptions {
            spacing: 10.,
            self_contact: Some(ContactParams {
                dhat: 0.003,
                thickness: 0.002,
                ..crate::run::DrapeOptions::default().contact
            }),
            ..crate::run::DrapeOptions::default()
        };
        let build = |pattern: &Pattern,
                     skin: &[Vec3],
                     faces: &[[usize; 3]],
                     opts: crate::run::DrapeOptions| {
            build_scene_resolved_with_options(
                pattern,
                build_garment(pattern, opts.spacing).unwrap(),
                &DummyFrames,
                (skin, faces),
                &crate::material::resolve(pattern, &opts).unwrap(),
                &[],
                None,
                SceneBuildOptions::default(),
                None,
            )
        };
        let layered = outfit([Some(0), Some(1)]);
        let as_placed = build(&outfit([None, None]), &body, &[[0, 1, 2]], opts).unwrap();
        assert!(as_placed.start_layer_separation.is_none());
        let refusal = reversed_outfit_layer(&as_placed, &layered).unwrap();
        assert_eq!(refusal.code, RefusalCode::IntersectingStart);
        assert!(
            refusal.message.starts_with("outer starts inside inner"),
            "{refusal:?}"
        );
        // The same start is in order when the other panel is the outer one.
        assert!(reversed_outfit_layer(&as_placed, &outfit([Some(1), Some(0)])).is_none());

        let ordered = build(&layered, &body[..], &[[0, 1, 2]], opts).unwrap();
        assert!(ordered.start_layer_separation.is_some());
        assert!(reversed_outfit_layer(&ordered, &layered).is_none());

        // Relaxed again over the inner panel, the outer one ends outside it and unstretched, where a lift alone
        // stretches it around the larger radius. The inner panel keeps its place exactly.
        let passes = outfit_layer_passes(&as_placed, &layered);
        let tree = NearestTree::new(body.to_vec(), vec![[0, 1, 2]]).unwrap();
        let placed = as_placed.solver.x.clone();
        let lifts: Vec<_> = passes.iter().map(|p| (p.0, p.1, p.2, false)).collect();
        let (lifted, _, _) = separated_positions(
            &as_placed,
            &layered,
            &lifts,
            0.005,
            0.01,
            &tree,
            placed.clone(),
        )
        .unwrap();
        let over = relaxed_over_inner_layers(
            &as_placed,
            &layered,
            &passes,
            0.005,
            0.01,
            &tree,
            placed.clone(),
        );
        let plain = crate::start::face_edges(&as_placed.mesh.faces);
        let stretch = |x: &[Vec3]| {
            let at: Vec<_> = as_placed.weld.iter().map(|&w| x[w]).collect();
            crate::start::edge_strain(&at, &as_placed.mesh.verts2d, &plain)
                .into_iter()
                .fold(0.0_f64, f64::max)
        };
        assert!(stretch(&lifted) > 0.1, "{}", stretch(&lifted));
        assert!(stretch(&over) < 0.02, "{}", stretch(&over));
        for (v, &w) in as_placed.weld.iter().enumerate() {
            if as_placed.mesh.instances[as_placed.mesh.owner[v]].starts_with("inner") {
                assert_eq!(over[w], placed[w]);
            }
        }
        let mut relaxed = as_placed;
        relaxed.solver.x = over;
        assert!(reversed_outfit_layer(&relaxed, &layered).is_none());

        // Between two solids closer than the lift's own gap, every lift ends inside the outer one: the start comes back
        // out of order, with each repair listed. They are closed, as a body is: past an open sheet a panel is clear.
        let mut solids = Vec::new();
        let mut sides = Vec::new();
        for (far, near) in [(-0.092, 0.05), (-0.4, -0.1125)] {
            let at = solids.len();
            solids.extend((0..8).map(|k| {
                Vec3::new(
                    if k & 1 == 0 { -0.5 } else { 0.5 },
                    if k & 2 == 0 { far } else { near },
                    if k & 4 == 0 { 0. } else { 1. },
                )
            }));
            for q in [
                [0, 2, 3, 1],
                [4, 5, 7, 6],
                [0, 1, 5, 4],
                [2, 6, 7, 3],
                [0, 4, 6, 2],
                [1, 3, 7, 5],
            ] {
                sides.push([at + q[0], at + q[1], at + q[2]]);
                sides.push([at + q[0], at + q[2], at + q[3]]);
            }
        }
        let mut wide = opts;
        wide.self_contact = wide
            .self_contact
            .map(|p| ContactParams { dhat: 0.013, ..p });
        let refused = build(&layered, &solids, &sides, wide).unwrap();
        assert!(refused.start_layer_separation.is_none());
        assert!(reversed_outfit_layer(&refused, &layered).is_some());
        assert!(
            refused
                .start_repairs_refused
                .iter()
                .any(|r| r.contains("Relaxed again over the garments inside them")),
            "{:?}",
            refused.start_repairs_refused
        );
    }

    #[test]
    fn body_start_recovery_reaches_an_earlier_clear_checkpoint() {
        let (mesh, mut start, weld, model, body, tree) = body_start_recovery_fixture();
        let source = start.clone();
        let mut x = start.relaxed.clone();
        assert_eq!(
            untangle(&mut x.clone(), &mesh.faces, &body, &tree)
                .unwrap_err()
                .code,
            RefusalCode::IntersectingStart
        );
        let (counts, rejected) = admit_body_start(
            &mesh,
            &mut start,
            &weld,
            &model,
            &mut x,
            &mesh.faces,
            &body,
            &tree,
            &mut StartRelaxation::new(None).unwrap(),
            true,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(rejected, Some(200));
        assert_eq!(start.relax_iterations, 175);
        assert_eq!(start.wrapped, source.wrapped);
        assert_eq!(start.presewn, source.presewn);
        assert_eq!(start.gather_weights, source.gather_weights);
        assert_eq!(start.block_p95.len(), 1);
        assert!(start.block_p95[0] < 1e-12);
        assert!(counts.is_empty());
        assert!(x.iter().all(|p| p.z == 0.2));
        assert_eq!(x, start.relaxed);
        assert!(
            untangle(&mut x, &mesh.faces, &body, &tree)
                .unwrap()
                .is_empty()
        );
        model.check_membrane_domains(&x).unwrap();
    }

    #[test]
    fn body_start_recovery_never_replaces_an_explicit_checkpoint() {
        let (mesh, mut start, weld, model, body, tree) = body_start_recovery_fixture();
        let original = format!("{start:?}");
        let mut x = start.relaxed.clone();
        let before = x.clone();
        let expected = untangle(&mut x.clone(), &mesh.faces, &body, &tree).unwrap_err();
        let refusal = admit_body_start(
            &mesh,
            &mut start,
            &weld,
            &model,
            &mut x,
            &mesh.faces,
            &body,
            &tree,
            &mut StartRelaxation::new(None).unwrap(),
            false,
            |_| Ok(()),
        )
        .unwrap_err();
        assert_eq!(refusal.code, expected.code);
        assert_eq!(refusal.message, expected.message);
        assert_eq!(x, before);
        assert_eq!(format!("{start:?}"), original);
    }

    #[test]
    fn per_piece_material_offset_recovers_a_clear_earlier_production_start() {
        let sheet = |id: &str, thickness: f64| {
            let mut properties = serde_json::Map::new();
            for (key, value, unit) in [
                ("areal_density", 0.2, "kg/m2"),
                ("thickness", thickness, "m"),
                ("warp_stiffness", 100., "N/m"),
                ("weft_stiffness", 50., "N/m"),
                ("poisson_warp_weft", 0.2, "1"),
                ("shear_stiffness", 10., "N/m"),
                ("bending_rigidity", 3e-5, "N*m"),
                ("friction_skin", 0.2, "1"),
            ] {
                properties.insert(
                    key.into(),
                    json!({"value":value,"unit":unit,
                    "source":"test","evidence":"estimate",
                    "method":"Synthetic start-clearance regression, not measured textile data"}),
                );
            }
            json!({"material":{"id":id,"allow_estimates":true,"record":{
                "id":id,"name":"Synthetic clearance sheet","form":"woven",
                "properties":properties,"sources":{"test":{"reference":"test:start-clearance",
                    "note":"Independent synthetic inputs","accessed_on":"2026-11-30"}}}}})
        };
        // Two distinct active piece materials activate per-piece ContactMaterials (hashes.len() > 1).
        // `trim` sits at +x = +0.12 m (well clear of the x = -0.06 m body plane) so only `panel`
        // challenges the body offset during relaxation.
        let mut raw = json!({"schema":"fabric-pattern/1","units":"mm","pieces":[{
            "id":"panel","cut":{"qty":1},"grain":[[0,0],[0,100]],
            "vertices":{"a":[-50,0],"b":[50,0],"c":[50,100],"d":[-50,100]},
            "edges":[{"id":"bottom","from":"a","to":"b"},
                {"id":"right","from":"b","to":"c"},
                {"id":"top","from":"c","to":"d"},
                {"id":"left","from":"d","to":"a"}],
            "placement":{"part":"torso","radius_mm":80},"fabric":sheet("start-clearance-panel", 0.0006)
        },{
            "id":"trim","cut":{"qty":1},"grain":[[0,0],[0,20]],
            "vertices":{"a":[0,0],"b":[20,0],"c":[20,20],"d":[0,20]},
            "edges":[{"id":"bottom","from":"a","to":"b"},
                {"id":"right","from":"b","to":"c"},
                {"id":"top","from":"c","to":"d"},
                {"id":"left","from":"d","to":"a"}],
            "placement":{"part":"torso","radius_mm":120,"theta_deg":90},"fabric":sheet("start-clearance-trim", 0.0006)
        }],"seams":[]});
        let mesh = GarmentMesh {
            instances: vec!["panel".into(), "trim".into()],
            verts2d: vec![
                Vec2::new(-50., 0.),
                Vec2::new(50., 0.),
                Vec2::new(50., 100.),
                Vec2::new(-50., 100.),
                Vec2::new(0., 0.),
                Vec2::new(20., 0.),
                Vec2::new(20., 20.),
                Vec2::new(0., 20.),
            ],
            faces: vec![[0, 1, 2], [0, 2, 3], [4, 5, 6], [4, 6, 7]],
            owner: vec![0, 0, 0, 0, 1, 1, 1, 1],
            inst_range: vec![(0, 4), (4, 8)],
            pairs: Vec::new(),
            seams: Vec::new(),
            corner: BTreeMap::new(),
            index: BTreeMap::new(),
            creases: Vec::new(),
            closure_pairs: 0,
        };
        // An outward +x body plane. Rest-length relaxation moves the panel's left edge toward it:
        // direct x-coordinate gaps at 25 and 200 steps straddle the declared 9.675 mm half-thickness.
        let vertices = vec![
            Vec3::new(-0.06, -1., -1.),
            Vec3::new(-0.06, 1., -1.),
            Vec3::new(-0.06, 1., 1.),
            Vec3::new(-0.06, -1., 1.),
        ];
        let triangles = vec![[0, 1, 2], [0, 2, 3]];
        let options = crate::run::DrapeOptions::default();
        let pattern = Pattern::new(raw.clone());
        let thin = crate::material::resolve(&pattern, &options).unwrap();
        let original = build_scene_resolved_with_options(
            &pattern,
            mesh.clone(),
            &DummyFrames,
            (&vertices, &triangles),
            &thin,
            &[],
            None,
            SceneBuildOptions::default(),
            None,
        )
        .unwrap();
        assert_eq!(original.start.relax_iterations, 200);
        assert!(original.start_backtracked_from.is_none());
        assert!(original.untangled.is_empty());
        let gap = |positions: &[Vec3]| {
            positions
                .iter()
                .map(|p| p.x + 0.06)
                .fold(f64::INFINITY, f64::min)
        };
        let half_thickness = 0.009675;
        assert!(gap(&original.solver.x) < half_thickness);
        assert!(gap(&original.solver.x) > crate::start::RELAX_CLEARANCE);

        raw["pieces"][0]["fabric"] = sheet("start-clearance-panel", 2. * half_thickness);
        let pattern = Pattern::new(raw);
        let material = crate::material::resolve(&pattern, &options).unwrap();
        let field = material.contact_materials.as_ref().unwrap();
        let panel_surface = field.piece_ids[0].expect("panel surface identity");
        let trim_surface = field.piece_ids[1].expect("trim surface identity");
        let old_refusal = original
            .solver
            .contact
            .as_ref()
            .unwrap()
            .clone()
            .with_surface_materials(
                &original.solver.x,
                &[panel_surface, panel_surface, trim_surface, trim_surface],
                &field.surfaces,
                field.friction.as_deref(),
            )
            .unwrap_err();
        assert_eq!(old_refusal.code, RefusalCode::IntersectingStart);
        assert_eq!(
            old_refusal.message,
            "material-dependent cloth/body start overlaps"
        );

        let recovered = build_scene_resolved_with_options(
            &pattern,
            mesh.clone(),
            &DummyFrames,
            (&vertices, &triangles),
            &material,
            &[],
            None,
            SceneBuildOptions::default(),
            None,
        )
        .unwrap();
        assert_eq!(recovered.start_backtracked_from, Some(200));
        assert_eq!(recovered.start.relax_iterations, 25);
        assert_eq!(recovered.mesh.verts2d, original.mesh.verts2d);
        assert_eq!(recovered.mesh.faces, original.mesh.faces);
        assert_eq!(recovered.weld, original.weld);
        assert_eq!(recovered.start.presewn, original.start.presewn);
        assert!(gap(&recovered.solver.x) > half_thickness);
        assert!(recovered.untangled.is_empty());
        let bound = recovered.solver.contact.as_ref().unwrap();
        assert!(bound.has_surface_materials());
        assert_eq!(bound.params.thickness, half_thickness);
        assert!(bound.min_gap(&recovered.solver.x, 0.1).unwrap() > 0.);

        // An explicitly selected checkpoint must retain its refusal, not silently select another.
        let explicit = build_scene_inner(
            &pattern,
            mesh,
            &DummyFrames,
            &vertices,
            &triangles,
            material.fabric,
            material.options.compression,
            material.options.contact,
            &[],
            material.piece_fabrics.as_deref(),
            material.response.as_ref(),
            material.piece_responses.as_deref(),
            material.knit.as_ref(),
            material.piece_knits.as_deref(),
            material.contact_materials.as_ref(),
            Some(original.start),
            SceneBuildOptions::default(),
            None,
        )
        .err()
        .expect("an explicit overlapping checkpoint must refuse");
        assert_eq!(explicit.code, old_refusal.code);
        assert_eq!(explicit.message, old_refusal.message);

        let mut invalid_material = crate::material::resolve(&pattern, &options).unwrap();
        let oob_surface = invalid_material
            .contact_materials
            .as_ref()
            .unwrap()
            .surfaces
            .len();
        invalid_material
            .contact_materials
            .as_mut()
            .unwrap()
            .piece_ids[0] = Some(oob_surface);
        let invalid = build_scene_resolved_with_options(
            &pattern,
            recovered.mesh.clone(),
            &DummyFrames,
            (&vertices, &triangles),
            &invalid_material,
            &[],
            None,
            SceneBuildOptions::default(),
            None,
        )
        .err()
        .expect("an unknown source surface must refuse");
        assert_eq!(invalid.code, RefusalCode::InvalidDocument);
        assert!(
            invalid
                .message
                .contains("one valid surface identity per triangle")
        );
    }

    #[test]
    fn body_offset_recovery_preserves_noncontact_refusals_and_original_state() {
        let (mesh, mut start, weld, model, body, tree) = body_start_recovery_fixture();
        start.relaxed = start.presewn.clone();
        let before = format!("{start:?}");
        for fail_later in [false, true] {
            let mut positions = start.relaxed.clone();
            let mut calls = 0;
            let refusal = admit_body_start(
                &mesh,
                &mut start,
                &weld,
                &model,
                &mut positions,
                &mesh.faces,
                &body,
                &tree,
                &mut StartRelaxation::new(None).unwrap(),
                true,
                |_| {
                    calls += 1;
                    Err(Refusal::new(
                        if fail_later && calls == 1 {
                            RefusalCode::IntersectingStart
                        } else {
                            RefusalCode::InvalidDocument
                        },
                        "unavailable material contact assignment",
                    ))
                },
            )
            .unwrap_err();
            assert_eq!(refusal.code, RefusalCode::InvalidDocument);
            assert_eq!(calls, if fail_later { 2 } else { 1 });
            assert_eq!(positions, start.relaxed);
            assert_eq!(format!("{start:?}"), before);
        }
    }

    #[test]
    fn body_start_recovery_shares_primary_work_and_discards_budget_limited_incumbents() {
        let (mut mesh, _, _, _, body, tree) = body_start_recovery_fixture();
        mesh.verts2d.push(Vec2::new(30.0, 30.0));
        mesh.faces.push([1, 3, 2]);
        mesh.owner.push(0);
        mesh.inst_range[0].1 = 4;
        let wrapped: Vec<_> = mesh
            .verts2d
            .iter()
            .map(|p| Vec3::new(p.x * MM, p.y * MM, 0.2))
            .collect();
        let model = ClothModel::new(
            mesh.verts2d.iter().map(|p| *p * MM).collect(),
            &mesh.faces,
            Fabric::default().membrane(0.05),
            1e-5,
            0.2,
        )
        .unwrap();
        let weld = [0, 1, 2, 3];
        let options = SelfRepulsionOptions {
            period: crate::start::RELAX_PUSH_OUT_ITERS,
            ..SelfRepulsionOptions::default()
        };
        let mut probe = StartRelaxation::new(Some(options)).unwrap();
        let initial = probe.start(&mesh, wrapped.clone(), &[], &tree).unwrap();
        let primary_work = probe.candidate_checks();
        assert_eq!(initial.relax_iterations, crate::start::RELAX_ITERS);
        let mut checkpoint = StartRelaxation::new(Some(options)).unwrap();
        checkpoint
            .relax(
                &mesh,
                &initial.presewn,
                &initial.groups,
                &tree,
                crate::start::RELAX_PUSH_OUT_ITERS,
                crate::start::RELAX_CLEARANCE,
                &initial.gather_weights,
            )
            .unwrap();
        let checkpoint_work = checkpoint.candidate_checks();
        assert!(primary_work > checkpoint_work && checkpoint_work > 0);

        // The original replay exhausts this allowance after its first admissible checkpoint.
        // Every requested fine state already occurred in the primary run, so cached recovery
        // must succeed even with only that primary work available. No contact verdict is cached.
        let limited = SelfRepulsionOptions {
            max_candidate_checks: primary_work + checkpoint_work,
            ..options
        };
        let primary_only = SelfRepulsionOptions {
            max_candidate_checks: primary_work,
            ..options
        };
        for (options, cached) in [
            (options, true),
            (limited, true),
            (primary_only, true),
            (limited, false),
            (options, false),
        ] {
            let mut work = StartRelaxation::new(Some(options)).unwrap();
            if !cached {
                work.disable_checkpoint_cache();
            }
            let mut start = work.start(&mesh, wrapped.clone(), &[], &tree).unwrap();
            // As in the base fixture, an inside-body terminal recording isolates recovery.
            for p in &mut start.relaxed {
                p.z = 0.01;
            }
            let before = format!("{start:?}");
            let mut x = start.relaxed.clone();
            let positions_before = x.clone();
            let result = admit_body_start(
                &mesh,
                &mut start,
                &weld,
                &model,
                &mut x,
                &mesh.faces,
                &body,
                &tree,
                &mut work,
                true,
                |_| Ok(()),
            );
            if options == limited && !cached {
                let refusal = result.unwrap_err();
                assert_eq!(refusal.code, RefusalCode::BudgetExceeded);
                assert!(
                    refusal
                        .message
                        .contains(&limited.max_candidate_checks.to_string())
                );
                assert_eq!(work.candidate_checks(), limited.max_candidate_checks);
                assert_eq!(x, positions_before);
                assert_eq!(format!("{start:?}"), before);
            } else {
                let (counts, rejected) = result.unwrap();
                assert!(counts.is_empty());
                assert_eq!(rejected, Some(crate::start::RELAX_ITERS));
                assert_eq!(start.relax_iterations, 175);
                assert_eq!(x, initial.relaxed);
                assert_eq!(start.block_p95, initial.block_p95);
                assert_eq!(
                    work.candidate_checks(),
                    primary_work + if cached { 0 } else { 7 * checkpoint_work }
                );
            }
        }

        // Coarse recovery records the actual fine states too. Reusing them cannot renew the
        // allowance for later, genuinely new work, nor publish an incumbent after exhaustion.
        let mut source = initial;
        source.relax_iterations = 600;
        source.block_p95 = vec![0.0; 3];
        let source_before = format!("{source:?}");
        let mut work = StartRelaxation::new(Some(SelfRepulsionOptions {
            max_candidate_checks: 2 * primary_work + checkpoint_work,
            ..options
        }))
        .unwrap();
        let mut visited = Vec::new();
        let refusal = earlier_relaxed_start(
            &mesh,
            &source,
            source.relax_iterations,
            &tree,
            &mut work,
            |candidate| {
                visited.push(candidate.relax_iterations);
                if candidate
                    .relax_iterations
                    .is_multiple_of(crate::start::RELAX_ITERS)
                {
                    Err(Refusal::new(
                        RefusalCode::IntersectingTrajectory,
                        "coarse display crossing",
                    ))
                } else {
                    Ok(())
                }
            },
        )
        .unwrap_err();
        assert_eq!(refusal.code, RefusalCode::BudgetExceeded);
        let expected: Vec<_> = [200, 400]
            .into_iter()
            .chain((25..=425).step_by(25).filter(|n| n % 200 != 0))
            .collect();
        assert_eq!(visited, expected);
        assert_eq!(work.candidate_checks(), 2 * primary_work + checkpoint_work);
        assert_eq!(format!("{source:?}"), source_before);
    }

    #[test]
    fn body_start_recovery_recomputes_receipts_and_preserves_coarse_precedence() {
        let (mesh, mut source, _, _, _, tree) = body_start_recovery_fixture();
        source.relax_iterations = 600;
        source.block_p95 = vec![9.0; 3];
        let mut visited = Vec::new();
        let (accepted, ()) = earlier_relaxed_start(
            &mesh,
            &source,
            source.relax_iterations,
            &tree,
            &mut StartRelaxation::new(None).unwrap(),
            |candidate| {
                visited.push(candidate.relax_iterations);
                Ok(())
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(visited, vec![200, 400]);
        assert_eq!(accepted.relax_iterations, 400);
        assert_eq!(accepted.block_p95.len(), 2);
        assert!(accepted.block_p95.iter().all(|p95| *p95 < 1e-12));
        assert_eq!(source.block_p95, vec![9.0; 3]);
    }

    #[test]
    fn body_start_recovery_propagates_noncontact_refusals_without_publishing() {
        let (mesh, source, _, _, _, tree) = body_start_recovery_fixture();
        for code in [RefusalCode::OutOfRange, RefusalCode::BudgetExceeded] {
            let mut visited = Vec::new();
            let refusal = earlier_relaxed_start(
                &mesh,
                &source,
                source.relax_iterations,
                &tree,
                &mut StartRelaxation::new(None).unwrap(),
                |candidate| {
                    visited.push(candidate.relax_iterations);
                    Err::<(), _>(Refusal::new(code, "independent admission refusal"))
                },
            )
            .unwrap_err();
            assert_eq!(refusal.code, code);
            assert_eq!(visited, vec![25]);
        }
        let none = earlier_relaxed_start(
            &mesh,
            &source,
            source.relax_iterations,
            &tree,
            &mut StartRelaxation::new(None).unwrap(),
            |_| {
                Err::<(), _>(Refusal::new(
                    RefusalCode::IntersectingStart,
                    "body crossing remains",
                ))
            },
        )
        .unwrap();
        assert!(none.is_none());
        assert_eq!(source.relax_iterations, 200);
        assert_eq!(source.block_p95, vec![9.0]);
    }

    #[test]
    fn contact_start_recovery_continues_after_display_crossings() {
        let (mesh, mut source, _, _, _, tree) = body_start_recovery_fixture();
        source.relax_iterations = 600;
        source.block_p95 = vec![9.0; 3];
        let mut visited = Vec::new();
        let (accepted, ()) = earlier_relaxed_start(
            &mesh,
            &source,
            source.relax_iterations,
            &tree,
            &mut StartRelaxation::new(None).unwrap(),
            |candidate| {
                visited.push(candidate.relax_iterations);
                if candidate
                    .relax_iterations
                    .is_multiple_of(crate::start::RELAX_ITERS)
                {
                    Err(Refusal::new(
                        RefusalCode::IntersectingTrajectory,
                        "the displayed body rejects the complete-block candidate",
                    ))
                } else {
                    Ok(())
                }
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(&visited[..2], &[200, 400]);
        assert_eq!(accepted.relax_iterations, 575);
        assert_eq!(accepted.block_p95.len(), 3);
        assert!(accepted.block_p95.iter().all(|p95| *p95 < 1e-12));
        assert_eq!(source.relax_iterations, 600);
        assert_eq!(source.block_p95, vec![9.0; 3]);
    }

    #[test]
    fn contact_start_recovery_keeps_later_fine_starts_after_body_backtracking() {
        use crate::animation::{FOLD_FRAMES, ReplayContact, ZIP_FRAMES};

        let (_, mut source, _, _, body, tree) = body_start_recovery_fixture();
        // A stretched strip keeps relaxing after the first complete block. The recorded final
        // candidate is wholly inside the closed body, isolating the refused-build handoff.
        let mut rest = Vec::new();
        let mut faces = Vec::new();
        for column in 0..25 {
            rest.push(Vec2::new(10.0 + 20.0 * f64::from(column), 10.0));
            rest.push(Vec2::new(10.0 + 20.0 * f64::from(column), 30.0));
            if column > 0 {
                let at = 2 * column as usize;
                faces.push([at - 2, at, at + 1]);
                faces.push([at - 2, at + 1, at - 1]);
            }
        }
        let n = rest.len();
        let mesh = GarmentMesh {
            instances: vec!["strip".into()],
            verts2d: rest,
            faces,
            owner: vec![0; n],
            inst_range: vec![(0, n)],
            pairs: Vec::new(),
            seams: Vec::new(),
            corner: BTreeMap::new(),
            index: BTreeMap::new(),
            creases: Vec::new(),
            closure_pairs: 0,
        };
        source.presewn = mesh
            .verts2d
            .iter()
            .map(|p| Vec3::new(2.0 * p.x * MM, p.y * MM, 0.2))
            .collect();
        source.wrapped = source.presewn.clone();
        source.relaxed = mesh
            .verts2d
            .iter()
            .map(|p| Vec3::new(p.x * 0.0001, p.y * 0.0001, 0.01))
            .collect();
        source.gather_weights = vec![1.0; n];
        source.relax_iterations = 600;
        source.block_p95 = vec![9.0; 3];
        let original = source.clone();
        let weld: Vec<_> = (0..n).collect();
        let model = ClothModel::new(
            mesh.verts2d.iter().map(|p| *p * MM).collect(),
            &mesh.faces,
            Fabric::default().membrane(0.05),
            1e-5,
            0.2,
        )
        .unwrap();
        let mut positions = source.relaxed.clone();
        let mut relaxation = StartRelaxation::new(None).unwrap();
        let (_, rejected) = admit_body_start(
            &mesh,
            &mut source,
            &weld,
            &model,
            &mut positions,
            &mesh.faces,
            &body,
            &tree,
            &mut relaxation,
            true,
            |_| Ok(()),
        )
        .unwrap();
        assert_eq!(rejected, Some(600));
        assert_eq!(source.relax_iterations, 400);

        let late = crate::start::relax(
            &mesh,
            &original.presewn,
            &original.groups,
            &tree,
            575,
            crate::start::RELAX_CLEARANCE,
            &original.gather_weights,
        );
        let late_surface = NearestTree::new(late.clone(), mesh.faces.clone()).unwrap();
        let (face, middle, separation) = mesh
            .faces
            .iter()
            .map(|face| {
                let middle = (positions[face[0]] + positions[face[1]] + positions[face[2]]) / 3.0;
                (*face, middle, late_surface.nearest(middle).distance)
            })
            .max_by(|a, b| a.2.total_cmp(&b.2))
            .unwrap();
        assert!(separation > 1e-6, "distinct strip surfaces: {separation}");
        let edge = positions[face[1]] - positions[face[0]];
        let normal = edge.cross(positions[face[2]] - positions[face[0]]);
        let radius = separation * 0.25;
        let tangent = edge * (radius / edge.norm());
        let normal = normal * (radius / normal.norm());
        let mut skin = body.vertices.clone();
        let mut skin_faces = body.triangles.clone();
        let at = skin.len();
        skin.extend([
            middle - normal,
            middle + normal + tangent,
            middle + normal - tangent,
        ]);
        skin_faces.push([at, at + 1, at + 2]);
        let mut display = ReplayContact::new(&skin, &skin_faces).unwrap();
        let frame = FOLD_FRAMES + ZIP_FRAMES - 1;
        assert!(display.check(&positions, &mesh.faces, frame).is_err());
        display.check(&late, &mesh.faces, frame).unwrap();
        let mut admit = |candidate: &StartState| {
            let mut positions = candidate.relaxed.clone();
            model.check_membrane_domains(&positions)?;
            untangle(&mut positions, &mesh.faces, &body, &tree)?;
            model.check_membrane_domains(&positions)?;
            display.check(&positions, &mesh.faces, frame)
        };
        assert!(
            earlier_relaxed_start(
                &mesh,
                &source,
                source.relax_iterations,
                &tree,
                &mut relaxation,
                &mut admit,
            )
            .unwrap()
            .is_none(),
            "the former body-selected horizon discards every display-clear candidate"
        );
        let (accepted, ()) = earlier_relaxed_start(
            &mesh,
            &source,
            rejected.unwrap(),
            &tree,
            &mut relaxation,
            &mut admit,
        )
        .unwrap()
        .expect("body backtracking must not discard later display-clear checkpoints");
        assert_eq!(accepted.relax_iterations, 575);
        assert_eq!(accepted.relaxed, late);
        assert_eq!(accepted.wrapped, original.wrapped);
        assert_eq!(accepted.presewn, original.presewn);
        assert_eq!(accepted.groups, original.groups);
        assert_eq!(accepted.gather_weights, original.gather_weights);
        assert_eq!(accepted.block_p95.len(), 3);
        assert_eq!(source.relax_iterations, 400);
    }

    #[test]
    fn contact_start_recovery_never_hides_a_refusal_behind_an_incumbent() {
        let (mesh, mut source, _, _, _, tree) = body_start_recovery_fixture();
        source.relax_iterations = 600;
        source.block_p95 = vec![9.0; 3];
        for code in [
            RefusalCode::OutOfRange,
            RefusalCode::BudgetExceeded,
            RefusalCode::InvalidDocument,
            RefusalCode::NonFinite,
        ] {
            let mut visited = Vec::new();
            let refusal = earlier_relaxed_start(
                &mesh,
                &source,
                source.relax_iterations,
                &tree,
                &mut StartRelaxation::new(None).unwrap(),
                |candidate| {
                    visited.push(candidate.relax_iterations);
                    if candidate.relax_iterations == 200 {
                        Ok(())
                    } else {
                        Err(Refusal::new(code, "independent source or work refusal"))
                    }
                },
            )
            .unwrap_err();
            assert_eq!(refusal.code, code);
            assert_eq!(visited, vec![200, 400]);
        }
        assert_eq!(source.relax_iterations, 600);
        assert_eq!(source.block_p95, vec![9.0; 3]);
    }

    #[test]
    fn contact_start_recovery_records_actual_nondivisor_repulsion_receipts() {
        let (mesh, mut source, _, _, _, tree) = body_start_recovery_fixture();
        source.presewn = vec![
            Vec3::new(0.01, 0.01, 0.07),
            Vec3::new(0.03, 0.01, 0.07),
            Vec3::new(0.01, 0.03, 0.07),
        ];
        source.relax_iterations = 600;
        let repulsion = SelfRepulsionOptions {
            period: 7,
            ..SelfRepulsionOptions::default()
        };
        let plain = crate::start::face_edges(&mesh.faces);
        let p95 = |positions: &[Vec3]| {
            let strain: Vec<_> = crate::start::edge_strain(positions, &mesh.verts2d, &plain)
                .into_iter()
                .map(f64::abs)
                .collect();
            ftx_core::np::percentile(&strain, 95.0)
        };
        let replay = |positions: &[Vec3], count| {
            crate::start::relax_with_repulsion(
                &mesh,
                positions,
                &source.groups,
                &tree,
                count,
                crate::start::RELAX_CLEARANCE,
                &source.gather_weights,
                Some(repulsion),
            )
            .unwrap()
        };
        let coarse = replay(&source.presewn, crate::start::RELAX_ITERS);
        let mut fine = source.presewn.clone();
        let mut expected = Vec::new();
        for iterations in (25..=575).step_by(25) {
            fine = replay(&fine, crate::start::RELAX_PUSH_OUT_ITERS);
            if iterations % crate::start::RELAX_ITERS == 0 || iterations == 575 {
                expected.push(p95(&fine));
            }
        }
        assert_ne!(p95(&coarse), expected[0], "the two schedules must differ");
        source.block_p95 = vec![p95(&coarse); 3];
        let (accepted, ()) = earlier_relaxed_start(
            &mesh,
            &source,
            source.relax_iterations,
            &tree,
            &mut StartRelaxation::new(Some(repulsion)).unwrap(),
            |candidate| {
                if candidate
                    .relax_iterations
                    .is_multiple_of(crate::start::RELAX_ITERS)
                {
                    Err(Refusal::new(
                        RefusalCode::IntersectingTrajectory,
                        "coarse display crossing",
                    ))
                } else {
                    Ok(())
                }
            },
        )
        .unwrap()
        .unwrap();
        assert_eq!(accepted.relax_iterations, 575);
        assert_eq!(accepted.relaxed, fine);
        assert_eq!(accepted.block_p95, expected);
        assert_eq!(accepted.groups, source.groups);
        assert_eq!(accepted.gather_weights, source.gather_weights);
    }

    fn two_panel_cylinder_scene_inputs() -> (Pattern, Vec<Vec3>, Vec<[usize; 3]>) {
        // Two 100 mm x 100 mm torso panels sewn together along their right/left side seams into a
        // loose open-ended tube around a small 40 mm cylinder at z in [0.40, 0.70].
        let pattern = Pattern::new(json!({
            "schema": "fabric-pattern/1",
            "units": "mm",
            "pieces": [
                {
                    "id": "front",
                    "cut": {"qty": 1},
                    "vertices": {"a": [-50, 0], "b": [50, 0], "c": [50, 100], "d": [-50, 100]},
                    "edges": [
                        {"id": "bottom", "from": "a", "to": "b"},
                        {"id": "side_r", "from": "b", "to": "c"},
                        {"id": "top", "from": "c", "to": "d"},
                        {"id": "side_l", "from": "d", "to": "a"}
                    ],
                    "placement": {"part": "torso", "radius_mm": 80.0, "theta_deg": 0.0}
                },
                {
                    "id": "back",
                    "cut": {"qty": 1},
                    "vertices": {"a": [-50, 0], "b": [50, 0], "c": [50, 100], "d": [-50, 100]},
                    "edges": [
                        {"id": "bottom", "from": "a", "to": "b"},
                        {"id": "side_r", "from": "b", "to": "c"},
                        {"id": "top", "from": "c", "to": "d"},
                        {"id": "side_l", "from": "d", "to": "a"}
                    ],
                    "placement": {"part": "torso", "radius_mm": 80.0, "theta_deg": 180.0}
                }
            ],
            "seams": [
                {"a": "front:side_r", "b": "back:side_l", "reverse": true}
            ]
        }));
        // Small open cylinder of radius 0.04 m centered on the z axis, well inside the 0.08 m wrap.
        let n = 16usize;
        let (r, z0, z1) = (0.04, 0.35, 0.75);
        let mut verts = Vec::with_capacity(2 * n);
        for i in 0..n {
            let a = 2.0 * std::f64::consts::PI * i as f64 / n as f64;
            let (s, c) = det::sin_cos(a);
            verts.push(Vec3::new(r * c, r * s, z0));
            verts.push(Vec3::new(r * c, r * s, z1));
        }
        let mut tris = Vec::with_capacity(2 * n);
        for i in 0..n {
            let j = (i + 1) % n;
            tris.push([2 * i, 2 * j, 2 * j + 1]);
            tris.push([2 * i, 2 * j + 1, 2 * i + 1]);
        }
        (pattern, verts, tris)
    }

    #[test]
    fn a_sleeve_closes_round_a_narrow_arm_off_the_wraps_axis() {
        // A one-piece sleeve 240 mm round on a 70 mm wrap: its edges' mean lies 10 mm past the axis on the open side.
        let pattern = Pattern::new(json!({"schema": "fabric-pattern/1", "units": "mm",
            "pieces": [{"id": "sleeve", "cut": {"qty": 2},
                "vertices": {"a": [-120, 0], "b": [120, 0], "c": [120, 100], "d": [-120, 100]},
                "edges": [{"id": "hem", "from": "a", "to": "b"}, {"id": "under_f", "from": "b", "to": "c"},
                    {"id": "top", "from": "c", "to": "d"}, {"id": "under_b", "from": "d", "to": "a"}],
                "placement": {"part": "arm"}}],
            "seams": [{"id": "under_R", "a": "sleeve.R/under_f", "b": "sleeve.R/under_b", "reverse": true},
                {"id": "under_L", "a": "sleeve.L/under_f", "b": "sleeve.L/under_b", "reverse": true}]}));
        let mesh = build_garment(&pattern, 20.0).unwrap();
        assert_eq!(mesh.instances, ["sleeve.R", "sleeve.L"]);
        assert!(
            mesh.pairs
                .iter()
                .all(|&(a, b)| mesh.verts2d[a].y == mesh.verts2d[b].y)
                && mesh.pairs.len() >= 8
        );
        let places: Vec<_> = [false, true]
            .map(|mirrored| WrapPlacement {
                frame: PartFrame {
                    origin: Vec3::new(-400.0, 0.0, 0.0),
                    up: Vec3::new(0.0, 0.0, 1.0),
                    front: Vec3::new(0.0, -1.0, 0.0),
                    lat: Vec3::new(1.0, 0.0, 0.0),
                },
                h0: 0.0,
                radius: 70.0,
                theta_deg: 40.0,
                x0: 0.0,
                mirrored,
                own_side: false,
                own_side_left: false,
                plane_y0: None,
                flutes: None,
                hem_lift: None,
            })
            .to_vec();
        let wrapped = wrapped_positions(&mesh, &places);
        let limbs = limb_wraps(&pattern, &mesh, &places);
        assert_eq!(limbs.len(), 2);
        let mut leg = pattern.raw().clone();
        leg["pieces"][0]["placement"]["part"] = json!("leg");
        assert!(limb_wraps(&Pattern::new(leg), &mesh, &places).is_empty());
        // Arms of radius 30 mm, off each wrap's axis by `at`: mm to the side, and mm toward the wrap's open side.
        let (s, c) = det::sin_cos(40.0_f64.to_radians());
        let centres = |[side, open]: [f64; 2]| {
            let x = -0.4 + (-s * open + c * side) * MM;
            let y = (c * open + s * side) * MM;
            [Vec3::new(x, y, 0.0), Vec3::new(-x, y, 0.0)]
        };
        let arms = |at: [f64; 2]| {
            let (mut v, mut f) = (Vec::new(), Vec::new());
            for centre in centres(at) {
                let (n, base) = (24, v.len());
                for z in [-0.05, 0.15] {
                    v.push(centre + Vec3::new(0.0, 0.0, z));
                    for i in 0..n {
                        let (s, c) = det::sin_cos(std::f64::consts::TAU * i as f64 / n as f64);
                        v.push(centre + Vec3::new(0.03 * c, 0.03 * s, z));
                    }
                }
                let (low, high) = (base, base + n + 1);
                for i in 0..n {
                    let (a, b) = (1 + i, 1 + (i + 1) % n);
                    f.push([low, low + b, low + a]);
                    f.push([high, high + a, high + b]);
                    f.push([low + a, low + b, high + b]);
                    f.push([low + a, high + b, high + a]);
                }
            }
            NearestTree::new(v, f).unwrap()
        };
        // Turns of each sleeve's hem round its own arm.
        let turns = |x: &[Vec3], at: [f64; 2]| {
            [0, 1].map(|k| {
                let (lo, hi) = mesh.inst_range[k];
                let mut hem: Vec<_> = (lo..hi).filter(|&v| mesh.verts2d[v].y == 0.0).collect();
                hem.sort_by(|&a, &b| mesh.verts2d[a].x.total_cmp(&mesh.verts2d[b].x));
                let angle = |v: usize| {
                    let d = x[v] - centres(at)[k];
                    det::atan2(d.y, d.x)
                };
                let turned: f64 = hem
                    .windows(2)
                    .map(|w| {
                        let d = angle(w[1]) - angle(w[0]);
                        d - (d / std::f64::consts::TAU).round() * std::f64::consts::TAU
                    })
                    .sum();
                (turned / std::f64::consts::TAU).round().abs()
            })
        };
        // The hem's turns in the reference's pre-sewn start, in ours and in ours relaxed; whether the two are the same.
        let found = [[9.0, 25.0], [20.0, -5.0], [5.0, -15.0]].map(|at| {
            let start = |limbs: &[LimbWrap]| {
                let body = arms(at);
                let wrapped = wrapped.clone();
                crate::start::start_state_with_repulsion(&mesh, wrapped, limbs, &body, None)
                    .unwrap()
            };
            let (reference, ours) = (start(&[]), start(&limbs));
            let hem = [&reference.presewn, &ours.presewn, &ours.relaxed].map(|x| turns(x, at));
            let same = ours.presewn == reference.presewn && ours.relaxed == reference.relaxed;
            (hem, same)
        });
        let beside = ([[0.0; 2], [1.0; 2], [1.0; 2]], false);
        assert_eq!(found, [beside, beside, ([[1.0; 2]; 3], true)]);
    }

    #[test]
    fn a_dart_in_a_sleeve_stays_where_it_is_cut() {
        // A 20 mm dart in the middle of the panel joins the piece to itself, but closes no tube.
        let pattern = Pattern::new(json!({"schema": "fabric-pattern/1", "units": "mm",
            "pieces": [{"id": "sleeve", "cut": {"qty": 1},
                "vertices": {"a": [-120, 0], "p": [-10, 0], "tip": [0, 60], "q": [10, 0], "b": [120, 0],
                    "c": [120, 100], "d": [-120, 100]},
                "edges": [{"id": "hem_b", "from": "a", "to": "p"}, {"id": "dart_b", "from": "p", "to": "tip"},
                    {"id": "dart_f", "from": "tip", "to": "q"}, {"id": "hem_f", "from": "q", "to": "b"},
                    {"id": "under_f", "from": "b", "to": "c"}, {"id": "top", "from": "c", "to": "d"},
                    {"id": "under_b", "from": "d", "to": "a"}],
                "placement": {"part": "arm"}}],
            "seams": [{"id": "dart", "a": "sleeve/dart_b", "b": "sleeve/dart_f", "reverse": true}]}));
        let mesh = build_garment(&pattern, 20.0).unwrap();
        assert!(
            mesh.pairs
                .iter()
                .any(|&(a, b)| (mesh.verts2d[a].x - mesh.verts2d[b].x).abs() == 20.0)
        );
        let places = [WrapPlacement {
            frame: PartFrame {
                origin: Vec3::new(0.0, 0.0, 0.0),
                up: Vec3::new(0.0, 0.0, 1.0),
                front: Vec3::new(0.0, -1.0, 0.0),
                lat: Vec3::new(1.0, 0.0, 0.0),
            },
            h0: 0.0,
            radius: 70.0,
            theta_deg: 0.0,
            x0: 0.0,
            mirrored: false,
            own_side: false,
            own_side_left: false,
            plane_y0: None,
            flutes: None,
            hem_lift: None,
        }];
        let wrapped = wrapped_positions(&mesh, &places);
        let limbs = limb_wraps(&pattern, &mesh, &places);
        assert_eq!(limbs.len(), 1);
        // A square arm 40 mm wide on the wrap's axis.
        let corner = |i: usize, z: f64| {
            let (x, y) = [(-0.02, -0.02), (0.02, -0.02), (0.02, 0.02), (-0.02, 0.02)][i];
            Vec3::new(x, y, z)
        };
        let v: Vec<_> = [-0.05, 0.15]
            .into_iter()
            .flat_map(|z| (0..4).map(move |i| corner(i, z)))
            .collect();
        let mut f = vec![[0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7]];
        for i in 0..4 {
            let j = (i + 1) % 4;
            f.extend([[i, j, j + 4], [i, j + 4, i + 4]]);
        }
        let arm = NearestTree::new(v, f).unwrap();
        let start = |limbs: &[LimbWrap]| {
            crate::start::start_state_with_repulsion(&mesh, wrapped.clone(), limbs, &arm, None)
                .unwrap()
        };
        assert_eq!(start(&limbs).presewn, start(&[]).presewn);
    }

    #[test]
    fn scene_build_options_construction_and_self_repulsion_preserve_legacy_and_apply_cleanly() {
        let (pattern, skin_v, skin_t) = two_panel_cylinder_scene_inputs();
        let mesh = build_garment(&pattern, 20.0).unwrap();
        let fabric = Fabric::default();
        let contact = ContactParams {
            dhat: 2e-3,
            thickness: 5e-4,
            kappa: 100.0,
            mu: 0.3,
            eps_v: 1e-3,
        };

        let legacy = build_scene(
            &pattern,
            mesh.clone(),
            &DummyFrames,
            &skin_v,
            &skin_t,
            fabric,
            0.05,
            contact,
            None,
        )
        .unwrap();
        let default_opt = build_scene_with_options(
            &pattern,
            mesh.clone(),
            &DummyFrames,
            &skin_v,
            &skin_t,
            fabric,
            0.05,
            contact,
            None,
            SceneBuildOptions::default(),
        )
        .unwrap();
        assert_eq!(legacy.solver.x, default_opt.solver.x);
        assert_eq!(legacy.solver.model.mass, default_opt.solver.model.mass);
        assert_eq!(
            (0..legacy.solver.model.hinges.len())
                .map(|h| legacy.solver.model.hinge_rigidity(h))
                .collect::<Vec<_>>(),
            (0..default_opt.solver.model.hinges.len())
                .map(|h| default_opt.solver.model.hinge_rigidity(h))
                .collect::<Vec<_>>()
        );

        let constructed = build_scene_with_options(
            &pattern,
            mesh.clone(),
            &DummyFrames,
            &skin_v,
            &skin_t,
            fabric,
            0.05,
            contact,
            None,
            SceneBuildOptions {
                construction: ConstructionMechanicsOptions::standard(),
                start_self_repulsion: Some(SelfRepulsionOptions::default()),
            },
        )
        .unwrap();
        let m_legacy: f64 = legacy.solver.model.mass.iter().sum();
        let m_constructed: f64 = constructed.solver.model.mass.iter().sum();
        assert!(
            m_constructed > 1.2 * m_legacy,
            "folded hems and seam allowances must increase total cloth mass: legacy={m_legacy} constructed={m_constructed}"
        );
        let max_rig_legacy = (0..legacy.solver.model.hinges.len())
            .map(|h| legacy.solver.model.hinge_rigidity(h))
            .fold(0.0, f64::max);
        let max_rig_constructed = (0..constructed.solver.model.hinges.len())
            .map(|h| constructed.solver.model.hinge_rigidity(h))
            .fold(0.0, f64::max);
        assert!(
            (max_rig_constructed - 5.0 * max_rig_legacy).abs() <= 1e-12 * max_rig_legacy,
            "hem band hinges must carry 5x base bending rigidity: legacy={max_rig_legacy} constructed={max_rig_constructed}"
        );

        // Invalid SceneBuildOptions refuse fail-closed.
        let bad_opts = SceneBuildOptions {
            construction: ConstructionMechanicsOptions {
                hem_mass_multiplier: 2.0,
                hem_width_mm: 0.0,
                ..ConstructionMechanicsOptions::default()
            },
            start_self_repulsion: None,
        };
        assert_eq!(
            build_scene_with_options(
                &pattern,
                mesh,
                &DummyFrames,
                &skin_v,
                &skin_t,
                fabric,
                0.05,
                contact,
                None,
                bad_opts,
            )
            .err()
            .expect("invalid construction options must refuse")
            .code,
            RefusalCode::OutOfRange
        );
    }

    #[test]
    fn separate_leg_positions_uses_shared_seam_midline_when_waist_seam_shifts_past_zero() {
        // Shared center-back seam vertex shifted to x = +15 mm at waist (z = 95 mm), crotch fork
        // at z = -70 mm; right-leg waist neighbor at x = +11 mm (still right of the seam);
        // opposing lower leg vertices crossing x = 0 below the fork.
        let input = vec![
            Vec3::new(0.015, 0.025, 0.095),    // 0: shared waist CB seam
            Vec3::new(0.000, -0.100, -0.070),  // 1: shared crotch fork
            Vec3::new(0.011, 0.030, 0.090), // 2: right-leg neighbor of waist CB (on right side of seam)
            Vec3::new(0.002, -0.120, -0.090), // 3: right-leg below fork crossing x = 0
            Vec3::new(-0.002, -0.120, -0.090), // 4: left-leg below fork crossing x = 0
        ];
        let owners = vec![
            [true, true, true],
            [true, true, false],
            [true, false, false],
            [true, false, false],
            [false, true, false],
        ];
        let (out, moved, max_move) =
            separate_leg_positions(&input, &owners, 0.003, 0.012).expect("must recover");
        assert_eq!(out[0], input[0], "shared waist seam must not move");
        assert_eq!(out[1], input[1], "shared crotch fork must not move");
        assert_eq!(
            out[2], input[2],
            "vertex already on its own side of shifted waist seam stays put"
        );
        assert!((out[3].x - (-0.0015)).abs() < 1e-12);
        assert!((out[4].x - 0.0015).abs() < 1e-12);
        assert_eq!(moved, 2);
        assert!((max_move - 0.0035).abs() < 1e-12);
    }

    #[test]
    fn separate_leg_position_candidates_offers_seam_midline_fallback_even_when_zero_plane_fits() {
        // Shared CF seam shifted to x = -4 mm; left-leg vertex crosses both x = 0 and the seam,
        // while right-leg vertex at x = -2 mm looks fine against x = 0 but sits on the wrong side
        // of the shifted seam. Both candidates must be offered (x = 0 first, seam-centered second).
        let input = vec![
            Vec3::new(-0.004, -0.18, 0.04),  // 0: shared CF seam
            Vec3::new(0.000, -0.10, -0.08),  // 1: shared crotch fork
            Vec3::new(-0.002, -0.18, 0.038), // 2: right-leg vertex on wrong side of shifted seam
            Vec3::new(-0.005, -0.18, 0.038), // 3: left-leg vertex crossing both x = 0 and seam
        ];
        let owners = vec![
            [true, true, false],
            [true, true, false],
            [true, false, false],
            [false, true, false],
        ];
        let cands = separate_leg_position_candidates(&input, &owners, 0.002, 0.012);
        assert_eq!(
            cands.len(),
            2,
            "must yield both x=0 and seam-centered passes"
        );
        // Candidate 0 separates around x = 0 (leaving vertex 2 at -0.002).
        assert!((cands[0].0[2].x - (-0.002)).abs() < 1e-12);
        assert!((cands[0].0[3].x - 0.001).abs() < 1e-12);
        // Candidate 1 separates around seam x = -0.004 (moving vertex 2 to -0.005 and 3 to -0.003).
        assert!((cands[1].0[2].x - (-0.005)).abs() < 1e-12);
        assert!((cands[1].0[3].x - (-0.003)).abs() < 1e-12);
    }

    #[test]
    fn deep_bloused_leg_cuff_starts_lowered_and_default_blouse_drop_stays_unchanged() {
        struct ZouaveFrames;
        impl PartFrames for ZouaveFrames {
            fn frame(&self, part: &str) -> Option<PartFrame> {
                match part {
                    "leg_R" => Some(PartFrame {
                        origin: Vec3::new(-53.5, -75.6, -26.3),
                        up: Vec3::new(0.0, 0.0, 1.0),
                        front: Vec3::new(0.0, -1.0, 0.0),
                        lat: Vec3::new(1.0, 0.0, 0.0),
                    }),
                    _ => None,
                }
            }
            fn landmark_h(&self, _: &str, name: &str) -> Option<f64> {
                match name {
                    "waist" => Some(101.6),
                    "crotch" => Some(-80.0),
                    "calf" => Some(-243.2),
                    "ankle" => Some(-355.5),
                    _ => None,
                }
            }
            fn section_radius(&self, _: &str, _: f64) -> f64 {
                55.0
            }
        }
        let make_pat = |blouse_drop: f64| {
            // Calf cuff top is at h = -243.2 + 15 = -228.2 (waist is 101.6 -> y_cuff_top = -329.8).
            let y_hem = -329.8 - blouse_drop;
            Pattern::new(json!({
                "schema": "fabric-pattern/1",
                "units": "mm",
                "pieces": [
                    {
                        "id": "tr_front",
                        "cut": {"qty": 2},
                        "vertices": {"a": [0, y_hem], "b": [120, y_hem], "c": [120, 0], "d": [0, 0]},
                        "edges": [
                            {"id": "hem", "from": "a", "to": "b"},
                            {"id": "in", "from": "b", "to": "c"},
                            {"id": "waist", "from": "c", "to": "d"},
                            {"id": "out", "from": "d", "to": "a"}
                        ],
                        "grain": [[60, y_hem + 20.0], [60, -20.0]],
                        "placement": {"part": "leg", "radius_mm": 98.6, "theta_deg": 30.3, "x0": 100.0, "y0_landmark": "waist"}
                    },
                    {
                        "id": "cuff",
                        "cut": {"qty": 2},
                        "sim_scale": [1.0, 0.5],
                        "vertices": {"a": [0, 0], "b": [200, 0], "c": [200, 60], "d": [0, 60]},
                        "edges": [
                            {"id": "bottom", "from": "a", "to": "b"},
                            {"id": "end_r", "from": "b", "to": "c"},
                            {"id": "top", "from": "c", "to": "d"},
                            {"id": "end_l", "from": "d", "to": "a"}
                        ],
                        "grain": [[20, 15], [180, 15]],
                        "placement": {"part": "leg", "radius_mm": 37.6, "theta_deg": -90.0, "x0": 0.0, "y0": 30.0, "y0_landmark": "calf"}
                    }
                ],
                "seams": [
                    {"id": "cuff_f_R", "a": "tr_front.R/hem", "b": "cuff.R/top", "kind": "gather"},
                    {"id": "cuff_f_L", "a": "tr_front.L/hem", "b": "cuff.L/top", "kind": "gather"}
                ]
            }))
        };
        // Default 40 mm blouse drop into 30 mm cuff (1.33x <= 1.5x): unchanged.
        let p40 = make_pat(40.0);
        let m40 = build_garment(&p40, 20.0).unwrap();
        let pl40 = placements(&p40, &m40, &ZouaveFrames).unwrap();
        let c40 = pl40[m40.instances.iter().position(|id| id == "cuff.R").unwrap()];
        assert!(
            (c40.h0 - (-258.2)).abs() < 1e-9,
            "default cuff h0 changed: {}",
            c40.h0
        );

        // Deep 60 mm blouse drop into 30 mm cuff (2.0x > 1.5x): lowered by 60 - 15 = 45 mm,
        // staying well above ankle + 15 mm (-340.5).
        let p60 = make_pat(60.0);
        let m60 = build_garment(&p60, 20.0).unwrap();
        let pl60 = placements(&p60, &m60, &ZouaveFrames).unwrap();
        let c60 = pl60[m60.instances.iter().position(|id| id == "cuff.R").unwrap()];
        assert!(
            (c60.h0 - (-258.2 - 45.0)).abs() < 1e-6,
            "expected deep-bloused cuff h0 = -303.2, got {}",
            c60.h0
        );
        assert!(c60.h0 >= -355.5 + CUFF_ANKLE_CLEAR_MM);
        assert!(pl40.iter().chain(&pl60).all(|p| p.hem_lift.is_none()));

        // 120 mm asks for 105 mm, the ankle allows 82.3 mm: the hem rises the other 22.7 mm to the middle
        // of the cuff, and the leg at and above the crotch stays where it was.
        let p120 = make_pat(120.0);
        let m120 = build_garment(&p120, 20.0).unwrap();
        let pl120 = placements(&p120, &m120, &ZouaveFrames).unwrap();
        let at = |id: &str| pl120[m120.instances.iter().position(|i| i == id).unwrap()];
        for side in ["R", "L"] {
            let (leg, cuff) = (at(&format!("tr_front.{side}")), at(&format!("cuff.{side}")));
            assert!((cuff.h0 - (-355.5 + CUFF_ANKLE_CLEAR_MM)).abs() < 1e-6);
            let hem = leg.height(-329.8 - 120.0);
            assert!((hem - (cuff.h0 + 15.0)).abs() < 1e-6, "hem starts at {hem}");
            for y in [0.0, -100.0, -80.0 - 101.6] {
                assert!((leg.height(y) - (leg.h0 + y)).abs() < 1e-9);
            }
        }
    }

    #[test]
    fn an_ankle_cuff_is_wrapped_about_the_middle_of_its_leg() {
        // The ankle is 16 mm behind the leg's axis and 12 mm outside it, on either side of the body.
        struct Legs {
            middle: bool,
            independent: bool,
        }
        impl PartFrames for Legs {
            fn frame(&self, part: &str) -> Option<PartFrame> {
                let x = match part {
                    "leg_R" => -60.0,
                    "leg_L" => 60.0,
                    _ => return None,
                };
                Some(PartFrame {
                    origin: Vec3::new(x, 0.0, 400.0),
                    up: Vec3::new(0.0, 0.0, 1.0),
                    front: Vec3::new(0.0, -1.0, 0.0),
                    lat: Vec3::new(1.0, 0.0, 0.0),
                })
            }
            fn landmark_h(&self, _: &str, _: &str) -> Option<f64> {
                Some(-300.0)
            }
            fn section_radius(&self, _: &str, _: f64) -> f64 {
                30.0
            }
            fn section_middle(&self, part: &str, h: f64) -> Option<[f64; 2]> {
                assert!(
                    (h - -285.0).abs() < 1e-9,
                    "asked at {h}, not half way up the cuff"
                );
                let out = if part == "leg_L" { 12.0 } else { -12.0 };
                self.middle.then_some([-16.0, out])
            }
            fn independent_limbs(&self) -> bool {
                self.independent
            }
        }
        let origins = |placement: Value, middle: bool, independent: bool| {
            let pattern = Pattern::new(json!({
                "schema": "fabric-pattern/1", "units": "mm", "seams": [],
                "pieces": [{
                    "id": "cuff", "cut": {"qty": 2}, "grain": [[20, 15], [180, 15]],
                    "vertices": {"a": [0, 0], "b": [200, 0], "c": [200, 30], "d": [0, 30]},
                    "edges": [{"id": "a", "from": "a", "to": "b"}, {"id": "b", "from": "b", "to": "c"},
                        {"id": "c", "from": "c", "to": "d"}, {"id": "d", "from": "d", "to": "a"}],
                    "placement": placement,
                }],
            }));
            let mesh = build_garment(&pattern, 20.0).unwrap();
            let legs = Legs {
                middle,
                independent,
            };
            placements(&pattern, &mesh, &legs)
                .unwrap()
                .iter()
                .map(|p| p.frame.origin)
                .collect::<Vec<_>>()
        };
        let at =
            |landmark: &str| json!({"part": "leg", "radius_mm": 40.0, "y0_landmark": landmark});
        let mut authored = at("ankle");
        authored["frame_offset_mm"] = json!([0.0, 0.0, 0.0]);
        // The mirrored cuff is placed in the right leg's convention and reflected afterwards, so both
        // read the same here, whether it follows the right leg or wraps an independently posed left one.
        for independent in [false, true] {
            let on_axis = vec![Vec3::new(-60.0, 0.0, 400.0); 2];
            let centred = vec![Vec3::new(-72.0, 16.0, 400.0); 2];
            assert_eq!(origins(at("ankle"), true, independent), centred);
            assert_eq!(origins(at("ankle"), false, independent), on_axis);
            assert_eq!(origins(at("calf"), true, independent), on_axis);
            assert_eq!(origins(authored.clone(), true, independent), on_axis);
        }
    }

    #[test]
    fn overwide_leg_pair_widens_radius_and_recomputes_medial_angle_only_past_threshold() {
        struct LegFrames;
        impl PartFrames for LegFrames {
            fn frame(&self, part: &str) -> Option<PartFrame> {
                (part == "leg_R").then_some(PartFrame {
                    origin: Vec3::new(-53.5, -75.6, -26.3),
                    up: Vec3::new(0.0, 0.0, 1.0),
                    front: Vec3::new(0.0, -1.0, 0.0),
                    lat: Vec3::new(1.0, 0.0, 0.0),
                })
            }
            fn landmark_h(&self, _: &str, _: &str) -> Option<f64> {
                Some(101.6)
            }
            fn section_radius(&self, _: &str, _: f64) -> f64 {
                75.0
            }
        }
        let make_pair = |wf: f64, wb: f64| {
            Pattern::new(json!({
                "schema": "fabric-pattern/1",
                "units": "mm",
                "pieces": [
                    {
                        "id": "tr_front",
                        "cut": {"qty": 2},
                        "vertices": {"a": [0, -300], "b": [wf, -300], "c": [wf, 0], "d": [0, 0]},
                        "edges": [
                            {"id": "hem", "from": "a", "to": "b"},
                            {"id": "in", "from": "b", "to": "c"},
                            {"id": "waist", "from": "c", "to": "d"},
                            {"id": "out", "from": "d", "to": "a"}
                        ],
                        "grain": [[20, -250], [20, -50]],
                        "placement": {"part": "leg", "radius_mm": 98.6, "theta_deg": 30.3, "x0": wf, "y0_landmark": "waist"}
                    },
                    {
                        "id": "tr_back",
                        "cut": {"qty": 2},
                        "vertices": {"a": [0, -300], "b": [wb, -300], "c": [wb, 0], "d": [0, 0]},
                        "edges": [
                            {"id": "hem", "from": "a", "to": "b"},
                            {"id": "out", "from": "b", "to": "c"},
                            {"id": "waist", "from": "c", "to": "d"},
                            {"id": "in", "from": "d", "to": "a"}
                        ],
                        "grain": [[20, -250], [20, -50]],
                        "placement": {"part": "leg", "radius_mm": 98.6, "theta_deg": 149.7, "x0": 0.0, "y0_landmark": "waist"}
                    }
                ],
                "seams": []
            }))
        };
        // Standard fullness (213 + 233 = 446 mm -> 19 deg overlap <= 30 deg): untouched.
        let std_pat = make_pair(213.0, 233.0);
        let std_mesh = build_garment(&std_pat, 30.0).unwrap();
        let std_pl = placements(&std_pat, &std_mesh, &LegFrames).unwrap();
        assert!((std_pl[0].radius - 98.6).abs() < 1e-9);

        // High fullness (253 + 273 = 526 mm -> 65 deg overlap > 30 deg): widens both .R and .L
        // identically and updates theta_deg to match asin(53.5 / r_new).
        let full_pat = make_pair(253.0, 273.0);
        let full_mesh = build_garment(&full_pat, 30.0).unwrap();
        let full_pl = placements(&full_pat, &full_mesh, &LegFrames).unwrap();
        let f_r = full_pl[full_mesh
            .instances
            .iter()
            .position(|i| i == "tr_front.R")
            .unwrap()];
        let f_l = full_pl[full_mesh
            .instances
            .iter()
            .position(|i| i == "tr_front.L")
            .unwrap()];
        let b_r = full_pl[full_mesh
            .instances
            .iter()
            .position(|i| i == "tr_back.R")
            .unwrap()];
        assert!(
            f_r.radius > 120.0 && f_r.radius < 135.0,
            "got r={}",
            f_r.radius
        );
        assert!((f_r.radius - f_l.radius).abs() < 1e-9);
        assert!((f_r.radius - b_r.radius).abs() < 1e-9);
        let expected_mid = det::asin(53.5 / f_r.radius).to_degrees();
        assert!((f_r.theta_deg - expected_mid).abs() < 1e-6);
        assert!((b_r.theta_deg - (180.0 - expected_mid)).abs() < 1e-6);
    }

    #[test]
    fn overwrapped_puffed_sleeve_uncoils_to_350_deg_and_clears_torso() {
        struct ArmFrames;
        impl PartFrames for ArmFrames {
            fn frame(&self, part: &str) -> Option<PartFrame> {
                (part == "arm_R").then_some(PartFrame {
                    origin: Vec3::new(-104.0, -46.0, 230.0),
                    up: Vec3::new(0.573, 0.0, 0.819).normalized(),
                    front: Vec3::new(0.0, -1.0, 0.0),
                    lat: Vec3::new(0.819, 0.0, -0.573).normalized(),
                })
            }
            fn landmark_h(&self, _: &str, _: &str) -> Option<f64> {
                Some(20.9)
            }
            fn section_radius(&self, _: &str, _: f64) -> f64 {
                30.0
            }
        }
        let make_sleeve = |half_w: f64| {
            Pattern::new(json!({
                "schema": "fabric-pattern/1",
                "units": "mm",
                "pieces": [{
                    "id": "sleeve",
                    "cut": {"qty": 2},
                    "vertices": {"a": [-half_w, -200], "b": [half_w, -200], "c": [half_w, 0], "d": [-half_w, 0]},
                    "edges": [
                        {"id": "hem", "from": "a", "to": "b"},
                        {"id": "uf", "from": "b", "to": "c"},
                        {"id": "cap", "from": "c", "to": "d"},
                        {"id": "ub", "from": "d", "to": "a"}
                    ],
                    "grain": [[0, -180], [0, -20]],
                    "placement": {"part": "arm", "radius_mm": 36.8, "theta_deg": -90.0, "x0": 0.0, "y0_landmark": "shoulder_tip"}
                }],
                "seams": []
            }))
        };
        // Normal 218 mm sleeve at r = 36.8 mm (339 deg <= 350 deg): unchanged.
        let normal = make_sleeve(109.0);
        let nm = build_garment(&normal, 30.0).unwrap();
        let npl = placements(&normal, &nm, &ArmFrames).unwrap();
        assert!((npl[0].radius - 36.8).abs() < 1e-9);
        assert!((npl[0].h0 - 20.9).abs() < 1e-9);

        // Spread 320 mm puffed sleeve at r = 36.8 mm (498 deg > 350 deg): widened to 350 deg
        // and shifted distally along the arm so the wider cap clears the torso.
        let puffed = make_sleeve(160.0);
        let pm = build_garment(&puffed, 30.0).unwrap();
        let ppl = placements(&puffed, &pm, &ArmFrames).unwrap();
        let expected_r = 320.0 / MAX_LIMB_WRAP_RAD;
        assert!((ppl[0].radius - expected_r).abs() < 1e-6);
        assert!((ppl[1].radius - expected_r).abs() < 1e-6);
        assert!(
            ppl[0].h0 < 20.9 - 15.0,
            "expected distal shift, got h0={}",
            ppl[0].h0
        );
    }

    #[test]
    fn an_outer_sleeve_goes_over_the_inner_sleeve_on_its_own_arm() {
        // Two garments with a pair of sleeves each. The outer garment's sleeves wrap at the smaller radius, on arms
        // that lean away from the torso, so a pass about the wrong arm's axis cannot put them in order.
        struct Limbs;
        impl PartFrames for Limbs {
            fn frame(&self, part: &str) -> Option<PartFrame> {
                if part == "torso" {
                    return DummyFrames.frame(part);
                }
                (part == "arm_R").then_some(PartFrame {
                    origin: Vec3::new(-200.0, 0.0, 500.0),
                    up: Vec3::new(0.6, 0.0, 0.8),
                    front: Vec3::new(0.0, -1.0, 0.0),
                    lat: Vec3::new(0.8, 0.0, -0.6),
                })
            }
            fn landmark_h(&self, part: &str, _: &str) -> Option<f64> {
                Some(if part == "torso" { 500.0 } else { 0.0 })
            }
            fn section_radius(&self, _: &str, _: f64) -> f64 {
                30.0
            }
        }
        let outfit = |layers: [Option<u64>; 2]| {
            let panel = |id: &str, part, qty, layer: Option<u64>, radius| {
                json!({
                    "id":id,"outfit_layer":layer,"cut":{"qty":qty},"grain":[[0,-60],[0,-10]],
                    "vertices":{"a":[-40,-60],"b":[40,-60],"c":[40,0],"d":[-40,0]},
                    "edges":[{"id":"a","from":"a","to":"b"},{"id":"b","from":"b","to":"c"},
                        {"id":"c","from":"c","to":"d"},{"id":"d","from":"d","to":"a"}],
                    "placement":{"part":part,"radius_mm":radius,"y0_landmark":"waist"}
                })
            };
            Pattern::new(json!({
                "schema":"fabric-pattern/1","units":"mm","seams":[],
                "pieces":[
                    panel("inner_sleeve", "arm", 2, layers[0], 48),
                    panel("outer_sleeve", "arm", 2, layers[1], 38),
                    panel("outer_back", "torso", 1, layers[1], 100)
                ]
            }))
        };
        let body = [
            Vec3::new(-0.02, 0.3, 0.4),
            Vec3::new(0.02, 0.3, 0.4),
            Vec3::new(0., 0.3, 0.6),
        ];
        let opts = crate::run::DrapeOptions {
            spacing: 10.,
            self_contact: Some(ContactParams {
                dhat: 0.003,
                thickness: 0.002,
                ..crate::run::DrapeOptions::default().contact
            }),
            ..crate::run::DrapeOptions::default()
        };
        let build = |pattern: &Pattern| {
            build_scene_resolved_with_options(
                pattern,
                build_garment(pattern, opts.spacing).unwrap(),
                &Limbs,
                (&body, &[[0, 1, 2]]),
                &crate::material::resolve(pattern, &opts).unwrap(),
                &[],
                None,
                SceneBuildOptions::default(),
                None,
            )
            .unwrap()
        };
        let layered = outfit([Some(0), Some(1)]);
        let as_placed = build(&outfit([None, None]));
        let names: Vec<_> = outfit_layer_passes(&as_placed, &layered)
            .into_iter()
            .map(|(inner, outer, _, _)| {
                [inner, outer].map(|k| as_placed.mesh.instances[k].as_str())
            })
            .collect();
        // Each sleeve over the one on its own arm, and the back over neither.
        assert_eq!(
            names,
            [
                ["inner_sleeve.R", "outer_sleeve.R"],
                ["inner_sleeve.L", "outer_sleeve.L"]
            ]
        );
        let refusal = reversed_outfit_layer(&as_placed, &layered).unwrap();
        assert!(
            refusal.message.contains("right sleeve points of"),
            "{refusal:?}"
        );
        // In the other order the same start is right.
        assert!(reversed_outfit_layer(&as_placed, &outfit([Some(1), Some(0)])).is_none());

        let ordered = build(&layered);
        assert!(ordered.start_layer_separation.is_some());
        assert!(reversed_outfit_layer(&ordered, &layered).is_none());
        // The two arms' starts match: each outer sleeve lies as far out from its own arm's axis. (The two sleeves are
        // meshed separately, so their points do not pair up.)
        let radius = |name: &str, side: f64| {
            let k = ordered
                .mesh
                .instances
                .iter()
                .position(|i| i == name)
                .unwrap();
            let (lo, hi) = ordered.mesh.inst_range[k];
            let axis = Vec3::new(side * 0.6, 0.0, 0.8);
            let total: f64 = ordered.positions()[lo..hi]
                .iter()
                .map(|&p| {
                    let rel = p - Vec3::new(side * -0.2, 0.0, 0.5);
                    (rel - axis * rel.dot(axis)).norm()
                })
                .sum();
            total / (hi - lo) as f64
        };
        let (right, left) = (
            radius("outer_sleeve.R", 1.0),
            radius("outer_sleeve.L", -1.0),
        );
        assert!((right - left).abs() < 1e-3, "{right} {left}");
        assert!((0.03..0.06).contains(&right), "{right}");
    }

    #[test]
    fn trousers_go_over_a_tucked_shirt_and_leave_the_cloth_between_the_legs() {
        let frame = DummyFrames.frame("torso").unwrap();
        // One thigh, x from 0.02 to 0.12 m, closed and wound outward.
        let corner = |x: f64, y: f64, z: f64| Vec3::new(x, y, z);
        let thigh = vec![
            corner(0.02, -0.06, -0.30),
            corner(0.12, -0.06, -0.30),
            corner(0.12, 0.06, -0.30),
            corner(0.02, 0.06, -0.30),
            corner(0.02, -0.06, 0.20),
            corner(0.12, -0.06, 0.20),
            corner(0.12, 0.06, 0.20),
            corner(0.02, 0.06, 0.20),
        ];
        let sides = [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [1, 2, 6, 5],
            [2, 3, 7, 6],
            [3, 0, 4, 7],
        ];
        let tris = sides
            .iter()
            .flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
            .collect();
        let tree = NearestTree::new(thigh, tris).unwrap();
        // The back of the shirt's tail outside the hip, one trouser leg (a panel inside that tail and one between the
        // legs), and the shirt's front, sewn to its back along one side.
        let quad = |x: f64, half: f64, low: f64, high: f64| {
            [
                corner(x, -half, low),
                corner(x, half, low),
                corner(x, half, high),
                corner(x, -half, high),
            ]
        };
        let input = [
            quad(0.150, 0.04, -0.05, 0.10),
            quad(0.135, 0.04, -0.05, 0.10),
            quad(0.010, 0.01, -0.06, -0.01),
            quad(0.150, 0.08, -0.05, 0.10),
        ]
        .concat();
        let mesh = GarmentMesh {
            instances: vec!["back".into(), "leg".into(), "front".into()],
            verts2d: vec![Vec2::ZERO; 16],
            faces: vec![
                [0, 1, 2],
                [0, 2, 3],
                [4, 5, 6],
                [4, 6, 7],
                [8, 9, 10],
                [8, 10, 11],
                [12, 13, 14],
                [12, 14, 15],
            ],
            owner: vec![0, 0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 2, 2, 2, 2],
            inst_range: vec![(0, 4), (4, 12), (12, 16)],
            corner: BTreeMap::new(),
            index: BTreeMap::new(),
            pairs: vec![],
            seams: vec![],
            creases: vec![],
            closure_pairs: 0,
        };
        // The front's near edge is the back's side seam (points 1 and 2).
        let weld = [&(0..12).collect::<Vec<usize>>()[..], &[1, 13, 14, 2]].concat();
        let lift = |outer_leg, front_too| {
            separate_lapped_torso_positions(
                &input,
                &weld,
                &mesh,
                &frame,
                0,
                1,
                0.006,
                0.012,
                &tree,
                true,
                outer_leg,
                &[false, false, front_too],
            )
            .unwrap()
            .0
        };
        let radius = |p: Vec3| p.x.hypot(p.y);
        let out = lift(true, true);
        for v in 0..4 {
            assert!(radius(out[v + 4]) - radius(out[v]) >= 0.0055, "{v}");
            assert!(tree.signed_distance(out[v]) >= crate::start::RELAX_CLEARANCE - 1e-4);
        }
        assert_eq!(out[8..], input[8..]);
        // Only a shirt drawn in whole takes its side seam along.
        assert!(radius(out[1]) < radius(input[1]) - 0.005);
        assert_eq!(lift(true, false)[1..3], input[1..3]);
        // Taken for cloth around the hip, that panel would draw the shirt's hem through the thigh to it.
        assert!((0..4).any(|v| radius(lift(false, true)[v]) < 0.02));
    }

    #[test]
    fn a_shirt_outside_the_trousers_it_is_tucked_into_is_refused() {
        // Two trouser legs beside each other and a shirt round both, its hem level with theirs.
        struct Limbs;
        impl PartFrames for Limbs {
            fn frame(&self, part: &str) -> Option<PartFrame> {
                let mut frame = DummyFrames.frame(part)?;
                if part == "leg_R" {
                    frame.origin = Vec3::new(-45.0, 0.0, 500.0);
                }
                Some(frame)
            }
            fn landmark_h(&self, part: &str, _: &str) -> Option<f64> {
                Some(if part == "torso" { 500.0 } else { 0.0 })
            }
            fn section_radius(&self, _: &str, _: f64) -> f64 {
                40.0
            }
        }
        let outfit = |layers: [Option<u64>; 2]| {
            let panel = |id: &str, part, qty, layer: Option<u64>, radius, half: f64| {
                json!({
                    "id":id,"outfit_layer":layer,"cut":{"qty":qty},"grain":[[0,-60],[0,-10]],
                    "vertices":{"a":[-half,-60],"b":[half,-60],"c":[half,0],"d":[-half,0]},
                    "edges":[{"id":"a","from":"a","to":"b"},{"id":"b","from":"b","to":"c"},
                        {"id":"c","from":"c","to":"d"},{"id":"d","from":"d","to":"a"}],
                    "placement":{"part":part,"radius_mm":radius,"y0_landmark":"waist"}
                })
            };
            Pattern::new(json!({
                "schema":"fabric-pattern/1","units":"mm","seams":[],
                "pieces":[
                    panel("shirt", "torso", 1, layers[0], 90, 80.0),
                    panel("leg", "leg", 2, layers[1], 50, 30.0)
                ]
            }))
        };
        let body = [
            Vec3::new(-0.02, 0.3, 0.4),
            Vec3::new(0.02, 0.3, 0.4),
            Vec3::new(0., 0.3, 0.6),
        ];
        let opts = crate::run::DrapeOptions {
            spacing: 10.,
            self_contact: Some(ContactParams {
                dhat: 0.003,
                thickness: 0.002,
                ..crate::run::DrapeOptions::default().contact
            }),
            ..crate::run::DrapeOptions::default()
        };
        let plain = outfit([None, None]);
        let as_placed = build_scene_resolved_with_options(
            &plain,
            build_garment(&plain, opts.spacing).unwrap(),
            &Limbs,
            (&body, &[[0, 1, 2]]),
            &crate::material::resolve(&plain, &opts).unwrap(),
            &[],
            None,
            SceneBuildOptions::default(),
            None,
        )
        .unwrap();
        let tucked = outfit([Some(0), Some(1)]);
        let passes: Vec<_> = outfit_layer_passes(&as_placed, &tucked)
            .into_iter()
            .map(|(inner, outer, frame, tuck)| {
                let name = |k: usize| as_placed.mesh.instances[k].as_str();
                (name(inner), name(outer), name(frame), tuck)
            })
            .collect();
        // Both legs over the shirt, about its own torso axis.
        assert_eq!(
            passes,
            [
                ("shirt", "leg.R", "shirt", true),
                ("shirt", "leg.L", "shirt", true)
            ]
        );
        let refusal = reversed_outfit_layer(&as_placed, &tucked).unwrap();
        assert!(
            refusal.message.contains("starts inside shirt"),
            "{refusal:?}"
        );
        // Worn over the trousers, the same start is right.
        assert!(reversed_outfit_layer(&as_placed, &outfit([Some(1), Some(0)])).is_none());
    }

    #[test]
    fn separate_lapped_torso_positions_tucks_inner_lap_and_lifts_outer_front_clear_of_body() {
        // Synthetic double-breasted front crossing: inner panel (front.R, inst 0) has a free lap
        // sticking out at r = 0.145 m in front of outer panel (front.L, inst 1) which was pulled
        // inward to r = 0.115 m near the neckline, while a cylinder torso body sits at r = 0.105 m.
        let frame = PartFrame {
            origin: Vec3::ZERO,
            up: Vec3::new(0.0, 0.0, 1.0),
            front: Vec3::new(0.0, -1.0, 0.0),
            lat: Vec3::new(1.0, 0.0, 0.0),
        };
        // Body box behind y = -0.105 m.
        let mut bverts = Vec::new();
        let mut btris = Vec::new();
        let corners = [
            (-0.10, -0.105, -0.10),
            (0.10, -0.105, -0.10),
            (0.10, 0.105, -0.10),
            (-0.10, 0.105, -0.10),
            (-0.10, -0.105, 0.40),
            (0.10, -0.105, 0.40),
            (0.10, 0.105, 0.40),
            (-0.10, 0.105, 0.40),
        ];
        for (x, y, z) in corners {
            bverts.push(Vec3::new(x, y, z));
        }
        for q in [
            [0, 3, 2, 1],
            [4, 5, 6, 7],
            [0, 1, 5, 4],
            [1, 2, 6, 5],
            [2, 3, 7, 6],
            [3, 0, 4, 7],
        ] {
            btris.push([q[0], q[1], q[2]]);
            btris.push([q[0], q[2], q[3]]);
        }
        let tree = NearestTree::new(bverts, btris).unwrap();
        // Two overlapping front quads: inst 0 (inner front.R) at y = -0.145, inst 1 (outer front.L)
        // at y = -0.115, PLUS an antipodal back triangle on inst 0 at y = +0.30 straddling θ = ±π
        // to prove back-of-torso triangles never wrap across θ = 0 and falsely blow out the front.
        let input = vec![
            Vec3::new(-0.04, -0.145, 0.10),
            Vec3::new(0.04, -0.145, 0.10),
            Vec3::new(0.04, -0.145, 0.30),
            Vec3::new(-0.04, -0.145, 0.30),
            Vec3::new(-0.02, 0.30, 0.10),
            Vec3::new(0.02, 0.30, 0.10),
            Vec3::new(0.00, 0.30, 0.30),
            Vec3::new(-0.04, -0.115, 0.10),
            Vec3::new(0.04, -0.115, 0.10),
            Vec3::new(0.04, -0.115, 0.30),
            Vec3::new(-0.04, -0.115, 0.30),
        ];
        let mesh = GarmentMesh {
            instances: vec!["front.R".into(), "front.L".into()],
            verts2d: vec![Vec2::ZERO; 11],
            faces: vec![[0, 1, 2], [0, 2, 3], [4, 5, 6], [7, 8, 9], [7, 9, 10]],
            owner: vec![0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1],
            inst_range: vec![(0, 7), (7, 11)],
            corner: BTreeMap::new(),
            index: BTreeMap::new(),
            pairs: vec![],
            seams: vec![],
            creases: vec![],
            closure_pairs: 0,
        };
        let weld: Vec<usize> = (0..11).collect();
        let (out, moved, _) = separate_lapped_torso_positions(
            &input,
            &weld,
            &mesh,
            &frame,
            0,
            1,
            0.006,
            0.012,
            &tree,
            true,
            false,
            &[false; 2],
        )
        .expect("must separate inverted lapped pair");
        assert!(moved > 0);
        // Every inner vertex stays >= RELAX_CLEARANCE outside body, every outer vertex is
        // strictly further forward (-y) than the inner layer by >= 5.5 mm, and the antipodal back
        // triangle at y = +0.30 never blows the front vertices out to r = 0.306.
        for i in 0..4 {
            assert!(
                tree.signed_distance(out[i]) >= crate::start::RELAX_CLEARANCE - 1e-4,
                "inner vertex {i} too close to body: sd={}",
                tree.signed_distance(out[i])
            );
            let r_in = out[i].x.hypot(out[i].y);
            let r_out = out[i + 7].x.hypot(out[i + 7].y);
            assert!(
                r_out - r_in >= 0.0055,
                "outer must sit >= 5.5 mm outside inner: r_out={r_out}, r_in={r_in}"
            );
            assert!(
                r_out < 0.20,
                "antipodal back triangle must not blow out front outer radius: r_out={r_out}"
            );
        }
        // Put the same panels across the ±π cut, where a direct min/max of
        // the angles would discard part of the back. The box is symmetric.
        let turn = |p: Vec3| Vec3::new(-p.x, -p.y, p.z);
        let back: Vec<_> = input.iter().copied().map(turn).collect();
        let (rotated, moves, _) = separate_lapped_torso_positions(
            &back,
            &weld,
            &mesh,
            &frame,
            0,
            1,
            0.006,
            0.012,
            &tree,
            true,
            false,
            &[false; 2],
        )
        .expect("layers across the angular seam");
        assert_eq!(moves, moved);
        for (q, p) in rotated.iter().zip(out) {
            assert!((*q - turn(p)).norm() < 1e-10);
        }
    }
}
