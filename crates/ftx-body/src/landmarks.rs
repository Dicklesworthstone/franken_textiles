//! Part frames, landmark heights and section radii on a posed Anny body: what the drape needs to place
//! pattern pieces (spec 04 §3.2) on the realistic body instead of the reference's dress form.
//!
//! Everything is read off the posed skeleton and skin, in millimetres in the posed (root-relative) frame;
//! heights are above the floor (the lowest skin point). Vertices are assigned to a region by their
//! dominant skinning bone: an arm (the descendants of `upperarm01`), a leg (of `upperleg01`), or the
//! torso (everything else, head and neck included).
//!
//! | Item | Definition |
//! |---|---|
//! | floor | lowest skin point |
//! | waist | mean height of Anny's 46-vertex waist loop |
//! | crotch | lowest torso vertex within 4 mm of the sagittal plane |
//! | hip | crotch + 0.45·(waist − crotch), the reference's seat level |
//! | knee, ankle | `lowerleg01`, `foot` heads; calf = ankle + 0.6·(knee − ankle), as the reference |
//! | chest | the armpit: the lowest upper-arm vertex within one arm radius of the torso's side (the reference's C7 − armscye depth) |
//! | across_back | midway between chest and shoulder, as the reference |
//! | shoulder | shoulder tip: the arm frame origin plus `tip_h` along the arm |
//! | snp | `neck01` head; c7 = snp + 5 mm (the reference form's snp = C7 − 5); head_top = highest skin point |
//! | torso frame | origin (0, y_c, floor) with y_c the waist loop's mid-depth; up +Z, front −Y, lat +X |
//! | arm_R / arm_L frame | origin the corresponding `upperarm01` head, up from elbow to shoulder, front −Y made orthogonal |
//! | head frame | origin the posed `head` bone head; up local +Y, front local +Z, lat local +X; crown is the greatest axial coordinate of head-descendant skin vertices |
//! | upper-arm radius r | median distance of upper-arm vertices from the arm axis; `tip_h = 0.8·r` as the reference |
//! | leg_R / leg_L frame | origin (corresponding hip-joint x, y_c, crotch + 25 mm), up from that ankle to hip joint |
//! | section radius | torso: farthest torso vertex from the axis within ±10 mm of h; arm: 1.15·r of that arm; leg: farthest same-leg vertex from its axis within ±10 mm of h, and same-half torso vertices when within 20 mm below the origin or above (the pelvis). Torso and leg: a height between two rows of vertices more than 20 mm apart takes the wider row |
//!
//! Frames are meant to be taken on the standing A-pose body; other poses are reached by a pose ramp.

use std::collections::BTreeMap;

use ftx_core::{Refusal, RefusalCode, Vec3};

use crate::model::{AnnyModel, PosedBody};

/// A part frame (mm): `h` runs along `up` from `origin`; θ = 0 faces `front`, 90° faces `lat`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Frame {
    /// Origin (mm).
    pub origin: Vec3,
    /// Proximal direction (unit).
    pub up: Vec3,
    /// θ = 0 (unit, ⟂ up).
    pub front: Vec3,
    /// `up × front`.
    pub lat: Vec3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Region {
    Torso,
    ArmR,
    ArmL,
    LegR,
    LegL,
}

/// Frames, landmarks and section radii of one posed body.
#[derive(Clone, Debug)]
pub struct BodyFrames {
    /// The torso frame.
    pub torso: Frame,
    /// The wearer's-right arm frame.
    pub arm_r: Frame,
    /// The wearer's-left arm frame from its own posed shoulder and bone direction.
    pub arm_l: Frame,
    /// The wearer's-right leg frame.
    pub leg_r: Frame,
    /// The wearer's-left leg frame from its own posed hip and ankle.
    pub leg_l: Frame,
    /// World height of the floor (mm).
    pub floor_z: f64,
    /// Right shoulder tip along the arm's `up` from its origin (mm).
    pub tip_h: f64,
    /// Left shoulder tip along the left arm's `up` from its origin (mm).
    pub tip_h_l: f64,
    /// Right upper-arm radius (mm).
    pub upper_arm_radius: f64,
    /// Left upper-arm radius (mm), measured from left upper-arm vertices.
    pub upper_arm_radius_l: f64,
    /// Right shoulder tip to wrist (mm).
    pub arm_length: f64,
    /// Left shoulder tip to wrist (mm).
    pub arm_length_l: f64,
    /// Landmark heights above the floor (mm).
    pub landmarks: BTreeMap<String, f64>,
    /// The neck frame: origin the `neck01` head (the base of the neck), `up` towards the `head` bone's head.
    pub neck: Frame,
    /// The `head` bone's head (mm): the axis of the horizontal head sections.
    pub head_bone: Vec3,
    /// Actual posed head-bone frame (mm), including its tilt and axial rotation.
    pub head: Frame,
    /// Furthest head-descendant skin coordinate along the head frame's `up` (mm).
    /// Absent when the source has no head skin; a raised hand never supplies the crown.
    pub head_crown_h: Option<f64>,
    /// The wearer's-right shoulder joint, the `upperarm01.R` head (mm).
    pub shoulder_joint_r: Vec3,
    /// Torso vertices (head and neck included; mm).
    pub(crate) torso_points: Vec<Vec3>,
    /// Wearer's-right leg vertices (mm).
    pub(crate) leg_points: Vec<Vec3>,
    /// Wearer's-left leg vertices (mm).
    pub(crate) leg_points_l: Vec<Vec3>,
    /// Left ankle, calf and knee heights above the floor (mm), in that order.
    pub(crate) leg_landmarks_l: [f64; 3],
}

fn orthonormal_frame(what: &str, up: Vec3) -> Result<Frame, Refusal> {
    if !up.is_finite() {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            format!("the body has a non-finite {what} axis"),
        ));
    }
    let up_n = up.norm();
    if !up_n.is_finite() || up_n == 0.0 {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            format!("the body has a zero-length {what} axis"),
        ));
    }
    let up = up / up_n;
    let f = Vec3::new(0.0, -1.0, 0.0);
    let projected = f - up * f.dot(up);
    let front = if projected.norm2() > 1e-18 {
        projected.normalized()
    } else {
        let fallback = Vec3::new(0.0, 0.0, 1.0);
        (fallback - up * fallback.dot(up)).normalized()
    };
    Ok(Frame {
        origin: Vec3::ZERO,
        up,
        front,
        lat: up.cross(front),
    })
}

/// Distance of `p` from the line through `o` along unit `u`, and the coordinate of `p` along it.
fn axial(p: Vec3, o: Vec3, u: Vec3) -> (f64, f64) {
    let d = p - o;
    let h = d.dot(u);
    ((d - u * h).norm(), h)
}

/// Half-height of the slab a section radius is read from (mm).
const SLAB: f64 = 10.0;

/// The section radius at a height with no vertex within [`SLAB`], from `(distance from axis, height)` pairs
/// (mm). The model has the same vertices at every size, so an adult's rows can lie more than 20 mm apart;
/// between two rows the skin is no farther out than the wider of them. Past the last row there is no body: 0.
fn between_rows(points: impl Iterator<Item = (f64, f64)> + Clone, h: f64) -> f64 {
    let heights = points.clone().map(|(_, ph)| ph);
    let below = heights
        .clone()
        .filter(|ph| *ph < h)
        .fold(f64::NEG_INFINITY, f64::max);
    let above = heights.filter(|ph| *ph > h).fold(f64::INFINITY, f64::min);
    if !below.is_finite() || !above.is_finite() {
        return 0.0;
    }
    points
        .filter(|(_, ph)| (below - SLAB..=above + SLAB).contains(ph))
        .map(|(d, _)| d)
        .fold(0.0, f64::max)
}

fn descendants(parents: &[i64], root: usize) -> Vec<bool> {
    let mut inside = vec![false; parents.len()];
    inside[root] = true;
    // Parents precede children (checked when the model is read), so one pass suffices.
    for j in root + 1..parents.len() {
        if let Ok(p) = usize::try_from(parents[j])
            && inside[p]
        {
            inside[j] = true;
        }
    }
    inside
}

impl BodyFrames {
    /// Frames and landmarks of `posed` (from `model`).
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] when the model lacks one of the bones used;
    /// [`RefusalCode::DegenerateGeometry`] when a region has no vertices.
    pub fn new(model: &AnnyModel, posed: &PosedBody) -> Result<Self, Refusal> {
        let data = model.data();
        let bone = |label: &str| {
            model.bone_index(label).ok_or_else(|| {
                Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!("the body model has no bone {label}"),
                )
            })
        };
        let bone_count = data.header.counts.bones;
        let parents = &data.header.labels.bone_parents;
        let k = data.header.counts.influences;
        let expected_weights = posed.vertices.len().checked_mul(k);
        if posed.vertices.is_empty()
            || posed.vertices.len() != data.header.counts.vertices
            || k == 0
            || parents.len() != bone_count
            || data.header.labels.bones.len() != bone_count
            || parents
                .iter()
                .enumerate()
                .any(|(j, &p)| p < -1 || (p >= 0 && p as u64 >= j as u64))
            || posed.bone_poses.len() != bone_count
            || expected_weights != Some(data.vertex_bone_weights.len())
            || expected_weights != Some(data.vertex_bone_indices.len())
            || data
                .vertex_bone_indices
                .iter()
                .any(|&b| b as usize >= bone_count)
            || data
                .header
                .waist_loop_final
                .iter()
                .any(|&i| i >= posed.vertices.len())
        {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "posed body geometry or skinning tables do not match the body model",
            ));
        }
        if posed.vertices.iter().any(|v| !v.is_finite())
            || posed
                .bone_poses
                .iter()
                .any(|p| !p.t.is_finite() || p.m.rows.iter().flatten().any(|x| !x.is_finite()))
            || data.vertex_bone_weights.iter().any(|w| !w.is_finite())
        {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "posed body contains non-finite coordinates or bone transforms",
            ));
        }
        let chains = [
            (descendants(parents, bone("upperarm01.R")?), Region::ArmR),
            (descendants(parents, bone("upperarm01.L")?), Region::ArmL),
            (descendants(parents, bone("upperleg01.R")?), Region::LegR),
            (descendants(parents, bone("upperleg01.L")?), Region::LegL),
        ];
        let mm: Vec<Vec3> = posed.vertices.iter().map(|v| *v * 1000.0).collect();
        if mm.iter().any(|p| !p.is_finite()) {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "posed body vertices overflow millimetre coordinates",
            ));
        }
        let region: Vec<Region> = (0..mm.len())
            .map(|v| {
                let row = &data.vertex_bone_weights[v * k..(v + 1) * k];
                let best = (0..k).fold(0, |b, j| if row[j] > row[b] { j } else { b });
                let b = data.vertex_bone_indices[v * k + best] as usize;
                chains
                    .iter()
                    .find(|(c, _)| c[b])
                    .map_or(Region::Torso, |(_, r)| *r)
            })
            .collect();
        let head = |label: &str| -> Result<Vec3, Refusal> {
            let p = posed.bone_poses[bone(label)?].t * 1000.0;
            if !p.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    format!("bone '{label}' position overflows millimetre coordinates"),
                ));
            }
            Ok(p)
        };
        let floor_z = mm.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
        let top_z = mm.iter().map(|p| p.z).fold(f64::NEG_INFINITY, f64::max);
        let waist_loop: Vec<Vec3> = data
            .header
            .waist_loop_final
            .iter()
            .map(|&i| mm[i])
            .collect();
        if waist_loop.is_empty() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "the body model has no waist loop",
            ));
        }
        let waist_z = waist_loop.iter().map(|p| p.z).sum::<f64>() / waist_loop.len() as f64;
        let (ylo, yhi) = waist_loop
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), p| {
                (a.min(p.y), b.max(p.y))
            });
        let y_c = 0.5 * (ylo + yhi);
        let crotch_z = mm
            .iter()
            .zip(&region)
            .filter(|(p, r)| **r == Region::Torso && p.x.abs() < 4.0 && p.z < waist_z)
            .map(|(p, _)| p.z)
            .fold(f64::INFINITY, f64::min);
        let none = |what: &str| {
            Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("the body has no {what} vertices"),
            )
        };
        if !crotch_z.is_finite() {
            return Err(none("crotch"));
        }
        // Arm.
        let shoulder = head("upperarm01.R")?;
        let mut arm = orthonormal_frame(
            "right arm",
            -posed.bone_poses[bone("upperarm01.R")?].m.col(1),
        )?;
        arm.origin = shoulder;
        let upper = [bone("upperarm01.R")?, bone("upperarm02.R")?];
        let mut radii: Vec<f64> = (0..mm.len())
            .filter(|&v| {
                let row = &data.vertex_bone_weights[v * k..(v + 1) * k];
                let best = (0..k).fold(0, |b, j| if row[j] > row[b] { j } else { b });
                upper.contains(&(data.vertex_bone_indices[v * k + best] as usize))
            })
            .map(|v| axial(mm[v], arm.origin, arm.up).0)
            .collect();
        if radii.is_empty() {
            return Err(none("upper-arm"));
        }
        radii.sort_by(f64::total_cmp);
        let upper_arm_radius = radii[radii.len() / 2];
        let tip_h = 0.8 * upper_arm_radius;
        // Armpit: the lowest upper-arm vertex within one arm radius of the torso's side (|x| below the
        // shoulder joint's).
        let armpit_z = (0..mm.len())
            .filter(|&v| {
                let row = &data.vertex_bone_weights[v * k..(v + 1) * k];
                let best = (0..k).fold(0, |b, j| if row[j] > row[b] { j } else { b });
                upper.contains(&(data.vertex_bone_indices[v * k + best] as usize))
                    && mm[v].x.abs() < shoulder.x.abs() + upper_arm_radius
            })
            .map(|v| mm[v].z)
            .fold(f64::INFINITY, f64::min);
        if !armpit_z.is_finite() {
            return Err(none("armpit"));
        }
        let arm_length = (head("wrist.R")? - shoulder).norm() + tip_h;
        // Explicit physical left panels use the same definitions on their own posed joints and
        // skin. Reflecting the right side loses independently posed or shaped left limbs.
        let shoulder_l = head("upperarm01.L")?;
        let mut arm_l = orthonormal_frame(
            "left arm",
            -posed.bone_poses[bone("upperarm01.L")?].m.col(1),
        )?;
        arm_l.origin = shoulder_l;
        let upper_l = [bone("upperarm01.L")?, bone("upperarm02.L")?];
        let mut radii_l: Vec<f64> = (0..mm.len())
            .filter(|&v| {
                let row = &data.vertex_bone_weights[v * k..(v + 1) * k];
                let best = (0..k).fold(0, |b, j| if row[j] > row[b] { j } else { b });
                upper_l.contains(&(data.vertex_bone_indices[v * k + best] as usize))
            })
            .map(|v| axial(mm[v], arm_l.origin, arm_l.up).0)
            .collect();
        if radii_l.is_empty() {
            return Err(none("left upper-arm"));
        }
        radii_l.sort_by(f64::total_cmp);
        let upper_arm_radius_l = radii_l[radii_l.len() / 2];
        let tip_h_l = 0.8 * upper_arm_radius_l;
        let arm_length_l = (head("wrist.L")? - shoulder_l).norm() + tip_h_l;
        // Leg.
        let hip = head("upperleg01.R")?;
        let ankle = head("foot.R")?;
        let mut leg = orthonormal_frame("right leg", hip - ankle)?;
        leg.origin = Vec3::new(hip.x, y_c, crotch_z + 25.0);
        let hip_l = head("upperleg01.L")?;
        let ankle_l = head("foot.L")?;
        let knee_l = head("lowerleg01.L")?;
        let mut leg_l = orthonormal_frame("left leg", hip_l - ankle_l)?;
        leg_l.origin = Vec3::new(hip_l.x, y_c, crotch_z + 25.0);
        // Torso.
        let torso = Frame {
            origin: Vec3::new(0.0, y_c, floor_z),
            up: Vec3::new(0.0, 0.0, 1.0),
            front: Vec3::new(0.0, -1.0, 0.0),
            lat: Vec3::new(1.0, 0.0, 0.0),
        };
        let knee_z = head("lowerleg01.R")?.z;
        let shoulder_z = (shoulder + arm.up * tip_h).z;
        let snp_z = head("neck01")?.z;
        // Neck: up the neck01 bone's line to the head bone.
        let head_bone = head("head")?;
        let mut neck = orthonormal_frame("neck", head_bone - head("neck01")?)?;
        neck.origin = head("neck01")?;
        // The head frame retains the source bone rotation, unlike torso-height landmarks.
        // Missing head skin does not withdraw otherwise useful torso/limb measurements.
        let head_index = bone("head")?;
        let head_pose = posed.bone_poses[head_index];
        let head_frame = Frame {
            origin: head_bone,
            up: head_pose.m.col(1),
            front: head_pose.m.col(2),
            lat: head_pose.m.col(0),
        };
        let head_chain = descendants(parents, head_index);
        let head_crown_h = (0..mm.len())
            .filter(|&v| {
                let row = &data.vertex_bone_weights[v * k..(v + 1) * k];
                let best = (0..k).fold(0, |b, j| if row[j] > row[b] { j } else { b });
                head_chain[data.vertex_bone_indices[v * k + best] as usize]
            })
            .map(|v| (mm[v] - head_bone).dot(head_frame.up))
            .reduce(f64::max)
            .filter(|height| height.is_finite() && *height > 0.0);
        let landmarks: BTreeMap<String, f64> = [
            ("floor", floor_z),
            ("ankle", ankle.z),
            ("calf", ankle.z + 0.6 * (knee_z - ankle.z)),
            ("knee", knee_z),
            ("crotch", crotch_z),
            ("hip", crotch_z + 0.45 * (waist_z - crotch_z)),
            ("waist", waist_z),
            ("chest", armpit_z),
            ("across_back", 0.5 * (armpit_z + shoulder_z)),
            ("shoulder", shoulder_z),
            ("snp", snp_z),
            ("c7", snp_z + 5.0),
            ("head_top", top_z),
        ]
        .into_iter()
        .map(|(n, z)| (n.to_string(), z - floor_z))
        .collect();
        let pick = |want: Region| -> Vec<Vec3> {
            mm.iter()
                .zip(&region)
                .filter(|(_, r)| **r == want)
                .map(|(p, _)| *p)
                .collect()
        };
        let leg_landmarks_l = [
            ankle_l.z - floor_z,
            ankle_l.z + 0.6 * (knee_l.z - ankle_l.z) - floor_z,
            knee_l.z - floor_z,
        ];
        if ![
            floor_z,
            top_z,
            waist_z,
            y_c,
            tip_h,
            tip_h_l,
            upper_arm_radius,
            upper_arm_radius_l,
            arm_length,
            arm_length_l,
        ]
        .into_iter()
        .chain(landmarks.values().copied())
        .chain(leg_landmarks_l)
        .all(f64::is_finite)
        {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "derived body landmarks or frame spans overflow finite millimetres",
            ));
        }
        Ok(Self {
            torso,
            arm_r: arm,
            arm_l,
            leg_r: leg,
            leg_l,
            floor_z,
            tip_h,
            tip_h_l,
            upper_arm_radius,
            upper_arm_radius_l,
            arm_length,
            arm_length_l,
            landmarks,
            neck,
            head_bone,
            head: head_frame,
            head_crown_h,
            shoulder_joint_r: shoulder,
            torso_points: pick(Region::Torso),
            leg_points: pick(Region::LegR),
            leg_points_l: pick(Region::LegL),
            leg_landmarks_l,
        })
    }

    /// The frame of `part` (`torso`, `head`, `arm_R`, `arm_L`, `leg_R`, `leg_L`).
    #[must_use]
    pub fn frame(&self, part: &str) -> Option<Frame> {
        match part {
            "torso" => Some(self.torso),
            "head" => Some(self.head),
            "arm_R" => Some(self.arm_r),
            "arm_L" => Some(self.arm_l),
            "leg_R" => Some(self.leg_r),
            "leg_L" => Some(self.leg_l),
            _ => None,
        }
    }

    /// Height coordinate of a landmark in a part frame (torso: above the floor; limbs: along `up` from
    /// the origin), as the reference's `landmark_h`.
    #[must_use]
    pub fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
        match part {
            "torso" => self.landmarks.get(name).copied(),
            "head" => (name == "crown").then_some(self.head_crown_h).flatten(),
            "arm_R" => match name {
                "shoulder_tip" => Some(self.tip_h),
                "elbow" => Some(self.tip_h - 0.55 * self.arm_length),
                "wrist" => Some(self.tip_h - self.arm_length),
                _ => None,
            },
            "arm_L" => match name {
                "shoulder_tip" => Some(self.tip_h_l),
                "elbow" => Some(self.tip_h_l - 0.55 * self.arm_length_l),
                "wrist" => Some(self.tip_h_l - self.arm_length_l),
                _ => None,
            },
            "leg_R" => {
                let z = self.floor_z + self.landmarks.get(name)?;
                if self.leg_r.up.z == 0.0 {
                    return None;
                }
                let h = -(self.leg_r.origin.z - z) / self.leg_r.up.z;
                h.is_finite().then_some(h)
            }
            "leg_L" => {
                let h = match name {
                    "ankle" => self.leg_landmarks_l[0],
                    "calf" => self.leg_landmarks_l[1],
                    "knee" => self.leg_landmarks_l[2],
                    _ => *self.landmarks.get(name)?,
                };
                let z = self.floor_z + h;
                if self.leg_l.up.z == 0.0 {
                    return None;
                }
                let proj = -(self.leg_l.origin.z - z) / self.leg_l.up.z;
                proj.is_finite().then_some(proj)
            }
            _ => None,
        }
    }

    /// Where the middle of a leg is near height `h`, `[front, lat]` from the part axis (mm): the centre
    /// of the box round the skin within [`SLAB`], or within three times that where an adult's rows of
    /// vertices are too far apart to go all the way round. The axis runs from the hip and lies 16 to
    /// 23 mm in front of a child's ankle. `None` for any other part and past the end of the leg.
    #[must_use]
    pub fn section_middle(&self, part: &str, h: f64) -> Option<[f64; 2]> {
        let (f, points) = match part {
            "leg_R" => (&self.leg_r, &self.leg_points),
            "leg_L" => (&self.leg_l, &self.leg_points_l),
            _ => return None,
        };
        [SLAB, 3.0 * SLAB].into_iter().find_map(|reach| {
            let skin: Vec<[f64; 2]> = points
                .iter()
                .map(|p| *p - f.origin)
                .filter(|d| (d.dot(f.up) - h).abs() <= reach)
                .map(|d| [d.dot(f.front), d.dot(f.lat)])
                .collect();
            let middle = [0, 1].map(|k| {
                let (lo, hi) = skin
                    .iter()
                    .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| {
                        (lo.min(p[k]), hi.max(p[k]))
                    });
                0.5 * (lo + hi)
            });
            [(false, false), (false, true), (true, false), (true, true)]
                .iter()
                .all(|&side| {
                    skin.iter()
                        .any(|p| (p[0] > middle[0], p[1] > middle[1]) == side)
                })
                .then_some(middle)
        })
    }

    /// Largest distance from the part axis to the body near height `h` (mm; see the module table).
    #[must_use]
    pub fn section_radius(&self, part: &str, h: f64) -> f64 {
        match part {
            "torso" => {
                let z = self.floor_z + h;
                let points = self.torso_points.iter().map(|p| {
                    let d = (p.x * p.x + (p.y - self.torso.origin.y).powi(2)).sqrt();
                    (d, p.z)
                });
                let r = points
                    .clone()
                    .filter(|(_, pz)| (pz - z).abs() <= SLAB)
                    .map(|(d, _)| d)
                    .fold(0.0, f64::max);
                if r > 0.0 { r } else { between_rows(points, z) }
            }
            "arm_R" => 1.15 * self.upper_arm_radius,
            "arm_L" => 1.15 * self.upper_arm_radius_l,
            "leg_R" | "leg_L" => {
                let left = part == "leg_L";
                let (f, points) = if left {
                    (&self.leg_l, &self.leg_points_l)
                } else {
                    (&self.leg_r, &self.leg_points)
                };
                let mut r = points
                    .iter()
                    .map(|p| axial(*p, f.origin, f.up))
                    .filter(|(_, ph)| (ph - h).abs() <= SLAB)
                    .map(|(d, _)| d)
                    .fold(0.0, f64::max);
                let z = f.origin.z + h * f.up.z;
                if z > f.origin.z - 20.0 {
                    r = self
                        .torso_points
                        .iter()
                        .filter(|p| {
                            (if left { p.x >= 0.0 } else { p.x <= 0.0 }) && (p.z - z).abs() <= SLAB
                        })
                        .map(|p| axial(*p, f.origin, f.up).0)
                        .fold(r, f64::max);
                }
                if r > 0.0 {
                    r
                } else {
                    between_rows(points.iter().map(|p| axial(*p, f.origin, f.up)), h)
                }
            }
            _ => 0.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::AnnyData;
    use crate::kinematics::Affine;
    use ftx_core::Mat3;
    use serde_json::json;

    #[test]
    fn orthonormal_frame_handles_axes_parallel_to_front_and_refuses_degenerate_axes() {
        for axis in [
            Vec3::new(0.0, -1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            Vec3::new(0.0, 0.0, 1.0),
            Vec3::new(1.0, -2.0, 3.0),
        ] {
            let f = orthonormal_frame("limb", axis).unwrap();
            assert!((f.up.norm() - 1.0).abs() < 1e-12);
            assert!((f.front.norm() - 1.0).abs() < 1e-12);
            assert!((f.lat.norm() - 1.0).abs() < 1e-12);
            assert!(f.up.dot(f.front).abs() < 1e-12);
            assert!((f.up.cross(f.front) - f.lat).norm() < 1e-12);
        }
        assert_eq!(
            orthonormal_frame("limb", Vec3::ZERO).unwrap_err().code,
            RefusalCode::DegenerateGeometry
        );
        assert_eq!(
            orthonormal_frame("limb", Vec3::new(f64::NAN, 0.0, 1.0))
                .unwrap_err()
                .code,
            RefusalCode::NonFinite
        );
    }

    #[test]
    fn landmark_h_returns_none_for_horizontal_legs_instead_of_infinity() {
        let up_z = Frame {
            origin: Vec3::ZERO,
            up: Vec3::new(0.0, 0.0, 1.0),
            front: Vec3::new(0.0, -1.0, 0.0),
            lat: Vec3::new(1.0, 0.0, 0.0),
        };
        let horiz = orthonormal_frame("leg", Vec3::new(0.0, -1.0, 0.0)).unwrap();
        assert_eq!(horiz.up.z, 0.0);
        let mut landmarks = BTreeMap::new();
        landmarks.insert("knee".into(), 200.0);
        landmarks.insert("ankle".into(), 50.0);
        let frames = BodyFrames {
            torso: up_z,
            arm_r: up_z,
            arm_l: up_z,
            leg_r: horiz,
            leg_l: horiz,
            floor_z: 0.0,
            tip_h: 30.0,
            tip_h_l: 30.0,
            upper_arm_radius: 35.0,
            upper_arm_radius_l: 35.0,
            arm_length: 250.0,
            arm_length_l: 250.0,
            landmarks,
            neck: up_z,
            head_bone: Vec3::ZERO,
            head: up_z,
            head_crown_h: None,
            shoulder_joint_r: Vec3::ZERO,
            torso_points: Vec::new(),
            leg_points: Vec::new(),
            leg_points_l: Vec::new(),
            leg_landmarks_l: [50.0, 140.0, 200.0],
        };
        assert_eq!(frames.landmark_h("leg_R", "knee"), None);
        assert_eq!(frames.landmark_h("leg_L", "knee"), None);
        assert_eq!(frames.landmark_h("torso", "knee"), Some(200.0));

        // An adult's skin rows, 50 mm apart: a height between two rows takes the wider one, a height near a
        // row keeps that row, and past the last row there is no limb.
        let rows = |out: f64| {
            [(0.0, 90.0), (-50.0, 80.0), (-100.0, 60.0)]
                .map(|(z, r)| Vec3::new(out * r, 0.0, z))
                .to_vec()
        };
        let tall = BodyFrames {
            leg_r: up_z,
            leg_l: up_z,
            torso_points: rows(1.0),
            leg_points: rows(-1.0),
            leg_points_l: rows(1.0),
            ..frames
        };
        for part in ["leg_R", "leg_L", "torso"] {
            for (h, want) in [
                (-50.0, 80.0),
                (-59.0, 80.0),
                (-75.0, 80.0),
                (-91.0, 60.0),
                (-111.0, 0.0),
                (11.0, 0.0),
                (f64::NAN, 0.0),
            ] {
                assert_eq!(tall.section_radius(part, h), want, "{part} at {h}");
            }
        }

        // Rings of skin 50 mm apart, the lower one 16 mm behind the axis: read at a ring, between two, and
        // not where the skin is all on one side or there is none.
        let ring = |z: f64, front: f64| {
            [(30.0, 0.0), (20.0, 20.0), (0.0, 30.0), (-20.0, 20.0)]
                .into_iter()
                .flat_map(move |(a, b)| [(a, b), (-a, -b)])
                .map(move |(a, b)| up_z.front * (front + a) + up_z.lat * (b - 12.0) + up_z.up * z)
        };
        let shin = BodyFrames {
            leg_points: ring(-50.0, -8.0).chain(ring(-100.0, -16.0)).collect(),
            ..tall
        };
        let middle = |part: &str, h: f64| {
            shin.section_middle(part, h)
                .map(|m| m.map(|v| v.round() as i64))
        };
        assert_eq!(middle("leg_R", -94.0), Some([-16, -12]));
        assert_eq!(middle("leg_R", -52.0), Some([-8, -12]));
        assert_eq!(middle("leg_R", -75.0), Some([-12, -12]));
        assert_eq!(middle("leg_R", -140.0), None);
        assert_eq!(middle("leg_L", -50.0), None, "one point is no ring");
        assert_eq!(middle("torso", -50.0), None);
    }

    #[test]
    fn body_frames_refuses_mismatched_tables_non_finite_coords_and_zero_bone_axes() {
        let bone_names = [
            "root",
            "neck01",
            "head",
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
        ];
        let nb = bone_names.len();
        let parents: Vec<i64> = (0..nb).map(|i| if i == 0 { -1 } else { 0 }).collect();
        let make_model = |waist_loop: Vec<usize>, influences: usize| {
            let vertices = vec![
                Vec3::new(0.0, 0.0, 0.5),
                Vec3::new(0.0, 0.0, 0.3),
                Vec3::new(-0.1, 0.0, 0.7),
                Vec3::new(0.1, 0.0, 0.7),
            ];
            let data = AnnyData {
                header: serde_json::from_value(json!({
                    "schema":"ftxbody/1", "model":"anny", "anny_version":"0.6.1",
                    "configuration":"synthetic", "licence":"synthetic", "package_sha256":{},
                    "counts":{"vertices":4,"faces":0,"bones":nb,"blendshapes":0,
                        "phenotype_blendshapes":0,"local_changes":0,"influences":influences},
                    "phenotype":{"features":[],"components":[],"anchors":{},"exposed":[],"fixed_value":0.5},
                    "labels":{"blendshapes":[],"bones":bone_names,"bone_parents":parents,"local_changes":[]},
                    "y_axis":[0,1,0], "degenerate_rotation":[[1,0,0],[0,1,0],[0,0,1]],
                    "waist_loop_final":waist_loop, "arrays":{}
                }))
                .unwrap(),
                template_vertices: vertices,
                faces: vec![],
                blendshape_row_ptr: vec![0],
                blendshape_vertex: vec![],
                blendshape_delta: vec![],
                phenotype_mask: vec![],
                template_bone_heads: vec![Vec3::ZERO; nb],
                template_bone_tails: vec![Vec3::ZERO; nb],
                bone_heads_blendshapes: vec![],
                bone_tails_blendshapes: vec![],
                bone_rolls: vec![Mat3::IDENTITY; nb],
                vertex_bone_indices: vec![0, 0, 3, 6][..4 * influences.min(1)].to_vec(),
                vertex_bone_weights: vec![1.0; 4 * influences.min(1)],
                base_mesh_vertex_indices: vec![0, 1, 2, 3],
            };
            AnnyModel::from_data(data).unwrap()
        };
        let mut poses = vec![Affine::IDENTITY; nb];
        poses[1].t = Vec3::new(0.0, 0.0, 0.8);
        poses[2].t = Vec3::new(0.0, 0.0, 0.8); // zero-length neck axis (head == neck01)
        poses[3].t = Vec3::new(-0.1, 0.0, 0.75);
        poses[6].t = Vec3::new(0.1, 0.0, 0.75);
        poses[9].t = Vec3::new(-0.08, 0.0, 0.4);
        poses[11].t = Vec3::new(-0.08, 0.0, 0.05);
        poses[12].t = Vec3::new(0.08, 0.0, 0.4);
        poses[14].t = Vec3::new(0.08, 0.0, 0.05);
        let posed = PosedBody {
            vertices: vec![
                Vec3::new(0.0, 0.0, 0.5),
                Vec3::new(0.0, 0.0, 0.3),
                Vec3::new(-0.1, 0.0, 0.7),
                Vec3::new(0.1, 0.0, 0.7),
            ],
            bone_poses: poses,
            transforms: vec![Affine::IDENTITY; nb],
        };

        // Zero influences -> InvalidDocument (not a panic)
        let err = BodyFrames::new(&make_model(vec![0], 0), &posed).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);

        // Out-of-bounds waist_loop_final -> InvalidDocument (not a panic)
        let err = BodyFrames::new(&make_model(vec![99], 1), &posed).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);

        // Non-finite vertex -> NonFinite
        let mut nan_posed = posed.clone();
        nan_posed.vertices[0].z = f64::NAN;
        let err = BodyFrames::new(&make_model(vec![0], 1), &nan_posed).unwrap_err();
        assert_eq!(err.code, RefusalCode::NonFinite);

        // Zero-length neck axis -> DegenerateGeometry
        let err = BodyFrames::new(&make_model(vec![0], 1), &posed).unwrap_err();
        assert_eq!(err.code, RefusalCode::DegenerateGeometry);

        // Finite metres that overflow after * 1000.0 mm scaling -> NonFinite
        let mut huge_posed = posed.clone();
        huge_posed.vertices[0].z = 1e306;
        let err = BodyFrames::new(&make_model(vec![0], 1), &huge_posed).unwrap_err();
        assert_eq!(err.code, RefusalCode::NonFinite);

        let mut huge_bone = posed.clone();
        huge_bone.bone_poses[3].t.x = 1e306;
        let err = BodyFrames::new(&make_model(vec![0], 1), &huge_bone).unwrap_err();
        assert_eq!(err.code, RefusalCode::NonFinite);

        // Out-of-bounds parent index -> InvalidDocument (not a panic in descendants)
        let mut bad_parent = make_model(vec![0], 1).data().clone();
        bad_parent.header.labels.bone_parents[4] = 999;
        let bad_parent_model = AnnyModel::from_data(bad_parent).unwrap();
        let err = BodyFrames::new(&bad_parent_model, &posed).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);

        // Mismatched bone labels count -> InvalidDocument (not a panic in descendants/head)
        let mut extra_bone = make_model(vec![0], 1).data().clone();
        extra_bone.header.labels.bones.push("extra.bone".into());
        let extra_bone_model = AnnyModel::from_data(extra_bone).unwrap();
        let err = BodyFrames::new(&extra_bone_model, &posed).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);

        // A real head frame follows its own source pose, and the crown comes only from head
        // skin, not the global highest point (a raised hand can be higher).
        let mut head_model = make_model(vec![0], 1).data().clone();
        let head_origin_m = Vec3::new(0.03, -0.05, 0.85);
        let head_rotation = Mat3::from_rows([[0.0, 1.0, 0.0], [-1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        let mut head_posed = posed.clone();
        head_posed.bone_poses[2] = Affine {
            m: head_rotation,
            t: head_origin_m,
        };
        let head_skin = [
            head_origin_m + Vec3::new(0.05, 0.02, 0.0),
            head_origin_m + Vec3::new(0.10, 0.0, 0.0),
            head_origin_m + Vec3::new(0.08, -0.02, 0.0),
            Vec3::new(-0.1, 0.0, 3.0),
        ];
        head_model.header.counts.vertices += head_skin.len();
        head_model.template_vertices.extend(head_skin);
        head_model.base_mesh_vertex_indices.extend(4..8);
        head_model.vertex_bone_indices.extend([2, 2, 2, 5]);
        head_model.vertex_bone_weights.extend([1.0; 4]);
        head_model.header.labels.bone_parents[5] = 3;
        head_posed.vertices.extend(head_skin);
        let head_model = AnnyModel::from_data(head_model).unwrap();
        let frames = BodyFrames::new(&head_model, &head_posed).unwrap();
        let frame = frames.frame("head").unwrap();
        assert_eq!(frame.origin, head_origin_m * 1000.0);
        assert_eq!(frame.up, Vec3::new(1.0, 0.0, 0.0));
        assert_eq!(frame.front, Vec3::new(0.0, 0.0, 1.0));
        assert_eq!(frame.lat, Vec3::new(0.0, -1.0, 0.0));
        assert!((frames.landmark_h("head", "crown").unwrap() - 100.0).abs() < 1e-12);
        assert!(frames.landmarks["head_top"] > 2_000.0);
        assert_eq!(frames.landmark_h("head", "snp"), None);

        let mut no_head_skin = posed.clone();
        no_head_skin.bone_poses[2].t = head_origin_m;
        let no_head_frames = BodyFrames::new(&make_model(vec![0], 1), &no_head_skin).unwrap();
        assert!(no_head_frames.frame("head").is_some());
        assert_eq!(no_head_frames.landmark_h("head", "crown"), None);
    }
}
