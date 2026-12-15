//! A posing session for the page: one garment sewn and draped on a baked synthetic body, kept in memory,
//! and re-draped as the body's arms are moved.
//!
//! The solver is the production one throughout. [`Session::start`] calls [`ftx_drape::run::drape`] once and
//! keeps its scene; [`Session::advance`] calls [`ftx_drape::motion::advance_body`], the checked
//! moving-body step, towards the body posed at the requested arm angles. Nothing is approximated for
//! speed: a move the solver cannot complete is refused and leaves the session where it was.
//!
//! The body is a [`PosableBody`]: frames, landmarks, section radii, the collision and display surfaces and
//! each arm sampled at a list of angles, baked natively by `showcase/scripts/bake-posable-body.rs` so that
//! the page needs no converted body model. Between two sampled angles a surface is interpolated linearly,
//! which is also the straight vertex path the solver moves the body along. Positions are single precision
//! and the section radii are tabulated per millimetre, so a session is not a bit-for-bit copy of a native
//! `ftx drape` of the same inputs. No claim: a pose reached here is a cloth state the solver accepted on a
//! synthetic body, not evidence of fit or comfort in that pose.

use std::collections::BTreeMap;

use ftx_core::{Refusal, Vec3};
use ftx_drape::motion::{MotionOptions, MotionReport, advance_body, advance_body_carried};
use ftx_drape::run::{ContactState, DrapeBody, DrapeOptions, DrapeState, drape_with_nedo, resume};
use ftx_drape::scene::{PartFrames, Scene};
use ftx_drape::stepping::SubdivisionOptions;
use ftx_drape::{
    AdaptiveBarrierPolicy, BendingModel, CompressionModel, ConstructionMechanicsOptions,
    DampingOptions, MeshOptions, NewtonStrategy, PartFrame, SelfRepulsionOptions,
    StickSlipFriction, TimeIntegrator,
};
use ftx_pattern::Pattern;
use serde::Deserialize;
use serde_json::{Value, json};

const SCHEMA: &str = "ftx-posable-body/1";
/// Sew + drape + settle steps a session's opening drape may ask for, as the page's fold-up.
const MAX_OPENING_STEPS: usize = 512;
/// Longest move one call may ask for (s). A page sends many short moves, not one long one.
const MAX_MOVE_S: f64 = 2.0;

#[derive(Deserialize)]
struct FrameDoc {
    origin: [f64; 3],
    up: [f64; 3],
    front: [f64; 3],
    lat: [f64; 3],
}

#[derive(Deserialize)]
struct ArrayDoc {
    dtype: String,
    offset: usize,
    count: usize,
}

/// One arm's frame and landmark heights with that arm at one sampled angle.
#[derive(Deserialize)]
struct ArmFrameDoc {
    origin: [f64; 3],
    up: [f64; 3],
    front: [f64; 3],
    lat: [f64; 3],
    landmarks: BTreeMap<String, f64>,
}

#[derive(Deserialize)]
struct Header {
    schema: String,
    base_arm_deg: f64,
    arm_angles_deg: Vec<f64>,
    radius_h0_mm: f64,
    frames: BTreeMap<String, FrameDoc>,
    landmarks: BTreeMap<String, BTreeMap<String, f64>>,
    /// `arm_L` and `arm_R`, one entry per sampled angle. Without them a drape can only start in the base pose.
    #[serde(default)]
    arm_frames: BTreeMap<String, Vec<ArmFrameDoc>>,
    /// Further pose channels (a forward bend, a turn): each moves its own vertices, sampled at its own values,
    /// with the arms at the base angle. Absent in a body baked before channels existed.
    #[serde(default)]
    channels: Vec<ChannelDoc>,
    arrays: BTreeMap<String, ArrayDoc>,
}

/// One pose channel in the header: its name (arrays `channel_<name>_<surface>_{indices,offsets}`), the values it
/// was sampled at (increasing, in its own unit, e.g. degrees of forward bend) and its rest value among them.
#[derive(Clone, Debug, Deserialize)]
struct ChannelDoc {
    name: String,
    values: Vec<f64>,
    base: f64,
}

/// One arm's displacement of a surface from the base pose: the vertices it moves, and where each is at
/// every sampled angle.
#[derive(Debug)]
struct Arm {
    indices: Vec<usize>,
    /// `offsets[sample][k]` is the displacement of vertex `indices[k]` (m).
    offsets: Vec<Vec<Vec3>>,
}

#[derive(Debug)]
struct Surface {
    base: Vec<Vec3>,
    triangles: Vec<[usize; 3]>,
    left: Arm,
    right: Arm,
    /// One displacement per pose channel, in the header's channel order (sampled at that channel's values).
    extra: Vec<Arm>,
}

/// One arm at one sampled angle: its frame and its landmark heights (mm).
type ArmSample = (PartFrame, BTreeMap<String, f64>);

/// A baked synthetic body (`ftx-posable-body/1`): what a drape places pieces by, collides with and shows,
/// with each arm sampled at a list of abduction angles.
#[derive(Debug)]
pub struct PosableBody {
    base_deg: f64,
    angles: Vec<f64>,
    frames: BTreeMap<String, PartFrame>,
    landmarks: BTreeMap<String, BTreeMap<String, f64>>,
    /// `arm_L` / `arm_R` → per sampled angle, that arm's frame and landmark heights.
    arm_frames: BTreeMap<String, Vec<ArmSample>>,
    radius: BTreeMap<String, Vec<f64>>,
    radius_h0: f64,
    collision: Surface,
    display: Surface,
    /// Pose channels beyond the arms, in header order (empty for a body baked without them).
    channels: Vec<Channel>,
}

/// The frames a drape starts from with each arm at a sampled angle: the base pose's, with each arm's own
/// frame and landmarks taken from its sample.
struct PosedFrames<'a> {
    body: &'a PosableBody,
    /// Sample index of the left and right arm.
    arms: [usize; 2],
}

impl PosedFrames<'_> {
    fn arm(&self, part: &str) -> Option<&ArmSample> {
        let side = match part {
            "arm_L" => 0,
            "arm_R" => 1,
            _ => return None,
        };
        self.body.arm_frames.get(part)?.get(self.arms[side])
    }
}

impl PartFrames for PosedFrames<'_> {
    fn frame(&self, part: &str) -> Option<PartFrame> {
        self.arm(part)
            .map(|(frame, _)| *frame)
            .or_else(|| self.body.frame(part))
    }

    fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
        match self.arm(part) {
            Some((_, heights)) => heights.get(name).copied(),
            None => self.body.landmark_h(part, name),
        }
    }

    // An arm's section radius is its upper arm's, which does not change as the arm turns.
    fn section_radius(&self, part: &str, h: f64) -> f64 {
        self.body.section_radius(part, h)
    }

    // Each arm is at its own sampled angle, so the mirrored sleeve goes round the left arm itself.
    fn independent_limbs(&self) -> bool {
        true
    }
}

fn bytes_of<'a>(
    header: &Header,
    data: &'a [u8],
    name: &str,
    dtype: &str,
) -> Result<&'a [u8], String> {
    let entry = header
        .arrays
        .get(name)
        .ok_or_else(|| format!("posable body: array {name} is missing"))?;
    if entry.dtype != dtype {
        return Err(format!(
            "posable body: array {name} is {}, not {dtype}",
            entry.dtype
        ));
    }
    entry
        .count
        .checked_mul(4)
        .and_then(|length| entry.offset.checked_add(length))
        .and_then(|end| data.get(entry.offset..end))
        .ok_or_else(|| format!("posable body: array {name} runs past the end of the data"))
}

fn floats(header: &Header, data: &[u8], name: &str) -> Result<Vec<f64>, String> {
    let values: Vec<f64> = bytes_of(header, data, name, "f32")?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&b| f64::from(f32::from_le_bytes(b)))
        .collect();
    if values.iter().all(|v| v.is_finite()) {
        Ok(values)
    } else {
        Err(format!(
            "posable body: array {name} holds a non-finite value"
        ))
    }
}

fn indices(header: &Header, data: &[u8], name: &str, below: usize) -> Result<Vec<usize>, String> {
    bytes_of(header, data, name, "u32")?
        .as_chunks::<4>()
        .0
        .iter()
        .map(|&b| {
            let index = u32::from_le_bytes(b) as usize;
            (index < below).then_some(index).ok_or_else(|| {
                format!("posable body: array {name} indexes vertex {index} of {below}")
            })
        })
        .collect()
}

fn points(values: &[f64], name: &str) -> Result<Vec<Vec3>, String> {
    if !values.len().is_multiple_of(3) {
        return Err(format!(
            "posable body: array {name} is not a list of xyz triples"
        ));
    }
    Ok(values
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[x, y, z]| Vec3::new(x, y, z))
        .collect())
}

fn arm(
    header: &Header,
    data: &[u8],
    stem: &str,
    vertices: usize,
    samples: usize,
) -> Result<Arm, String> {
    let moved = indices(header, data, &format!("{stem}_indices"), vertices)?;
    let name = format!("{stem}_offsets");
    let all = points(&floats(header, data, &name)?, &name)?;
    if moved.len().checked_mul(samples) != Some(all.len()) {
        return Err(format!(
            "posable body: array {name} holds {} points, expected {} vertices at {samples} angles",
            all.len(),
            moved.len()
        ));
    }
    let offsets = if moved.is_empty() {
        vec![Vec::new(); samples]
    } else {
        all.chunks_exact(moved.len())
            .map(<[Vec3]>::to_vec)
            .collect()
    };
    Ok(Arm {
        indices: moved,
        offsets,
    })
}

fn surface(header: &Header, data: &[u8], stem: &str, samples: usize) -> Result<Surface, String> {
    let name = format!("{stem}_vertices");
    let base = points(&floats(header, data, &name)?, &name)?;
    let name = format!("{stem}_triangles");
    let corners = indices(header, data, &name, base.len())?;
    if base.is_empty() || corners.is_empty() || !corners.len().is_multiple_of(3) {
        return Err(format!(
            "posable body: the {stem} surface is empty or its triangles are incomplete"
        ));
    }
    let extra = header
        .channels
        .iter()
        .map(|c| {
            arm(
                header,
                data,
                &format!("channel_{}_{stem}", c.name),
                base.len(),
                c.values.len(),
            )
        })
        .collect::<Result<Vec<_>, _>>()?;
    Ok(Surface {
        triangles: corners.as_chunks::<3>().0.to_vec(),
        left: arm(header, data, &format!("left_{stem}"), base.len(), samples)?,
        right: arm(header, data, &format!("right_{stem}"), base.len(), samples)?,
        extra,
        base,
    })
}

/// A pose channel as the body keeps it: name, sampled values (increasing) and the rest value.
#[derive(Clone, Debug)]
pub struct Channel {
    /// The channel's name (lowercase), as in the header and the session summary.
    pub name: String,
    /// The values it was sampled at, increasing, in its own unit (degrees for a bend or a turn).
    pub values: Vec<f64>,
    /// Its rest value, one of `values`: the body as baked without this channel.
    pub base: f64,
}

/// The sample index below `value` in increasing `values` and the fraction toward the next, `value` clamped to their
/// range (a non-finite value reads as `fallback`).
fn bracket_in(values: &[f64], value: f64, fallback: f64) -> (usize, f64) {
    let (low, high) = (values[0], values[values.len() - 1]);
    let value = if value.is_finite() {
        value.clamp(low, high)
    } else {
        fallback
    };
    let upper = values
        .iter()
        .position(|&a| a >= value)
        .unwrap_or(values.len() - 1)
        .max(1);
    let (a, b) = (values[upper - 1], values[upper]);
    (upper - 1, (value - a) / (b - a))
}

impl PosableBody {
    /// Reads a baked body from its header (JSON text) and its array data.
    ///
    /// # Errors
    /// Another schema, a missing or misdeclared array, an index out of range, a non-finite number, or arm
    /// angles that are not increasing or do not include the base angle.
    pub fn parse(header: &str, data: &[u8]) -> Result<Self, String> {
        let header: Header =
            serde_json::from_str(header).map_err(|e| format!("posable body header: {e}"))?;
        if header.schema != SCHEMA {
            return Err(format!(
                "posable body: schema {} is not {SCHEMA}",
                header.schema
            ));
        }
        let angles = header.arm_angles_deg.clone();
        let increasing = angles.windows(2).all(|pair| pair[0] < pair[1]);
        if angles.len() < 2
            || !increasing
            || angles.iter().any(|a| !(0.0..=180.0).contains(a))
            || !angles.contains(&header.base_arm_deg)
        {
            return Err(
                "posable body: arm angles must increase within 0–180° and include the base angle"
                    .into(),
            );
        }
        let vector = |v: [f64; 3]| Vec3::new(v[0], v[1], v[2]);
        let mut frames = BTreeMap::new();
        let mut radius = BTreeMap::new();
        for (part, frame) in &header.frames {
            let frame = PartFrame {
                origin: vector(frame.origin),
                up: vector(frame.up),
                front: vector(frame.front),
                lat: vector(frame.lat),
            };
            if ![frame.origin, frame.up, frame.front, frame.lat]
                .iter()
                .all(|v| v.is_finite())
            {
                return Err(format!("posable body: the {part} frame is not finite"));
            }
            frames.insert(part.clone(), frame);
            radius.insert(
                part.clone(),
                floats(&header, data, &format!("radius_{part}"))?,
            );
        }
        if !header.radius_h0_mm.is_finite()
            || header
                .landmarks
                .values()
                .flat_map(BTreeMap::values)
                .any(|h| !h.is_finite())
        {
            return Err("posable body: a landmark height is not finite".into());
        }
        let mut arm_frames = BTreeMap::new();
        for (part, docs) in &header.arm_frames {
            if !matches!(part.as_str(), "arm_L" | "arm_R") || docs.len() != angles.len() {
                return Err(format!(
                    "posable body: arm frames {part} must be arm_L or arm_R with one per sampled angle"
                ));
            }
            let mut samples = Vec::with_capacity(docs.len());
            for doc in docs {
                let frame = PartFrame {
                    origin: vector(doc.origin),
                    up: vector(doc.up),
                    front: vector(doc.front),
                    lat: vector(doc.lat),
                };
                if ![frame.origin, frame.up, frame.front, frame.lat]
                    .iter()
                    .all(|v| v.is_finite())
                    || doc.landmarks.values().any(|h| !h.is_finite())
                {
                    return Err(format!("posable body: an {part} frame is not finite"));
                }
                samples.push((frame, doc.landmarks.clone()));
            }
            arm_frames.insert(part.clone(), samples);
        }
        let mut names = std::collections::BTreeSet::new();
        for c in &header.channels {
            let increasing = c.values.windows(2).all(|pair| pair[0] < pair[1]);
            let simple = !c.name.is_empty()
                && c.name
                    .bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_');
            if !simple
                || !names.insert(c.name.clone())
                || c.values.len() < 2
                || !increasing
                || c.values.iter().any(|v| !v.is_finite())
                || !c.values.contains(&c.base)
            {
                return Err(format!(
                    "posable body: channel {:?} needs a unique lowercase name and increasing finite values including its base",
                    c.name
                ));
            }
        }
        Ok(Self {
            base_deg: header.base_arm_deg,
            radius_h0: header.radius_h0_mm,
            collision: surface(&header, data, "collision", angles.len())?,
            display: surface(&header, data, "display", angles.len())?,
            channels: header
                .channels
                .iter()
                .map(|c| Channel {
                    name: c.name.clone(),
                    values: c.values.clone(),
                    base: c.base,
                })
                .collect(),
            angles,
            frames,
            landmarks: header.landmarks,
            arm_frames,
            radius,
        })
    }

    /// The pose channels beyond the arms (empty for a body baked without them).
    #[must_use]
    pub fn channels(&self) -> &[Channel] {
        &self.channels
    }

    /// Each channel's rest value, in channel order.
    #[must_use]
    pub fn channel_bases(&self) -> Vec<f64> {
        self.channels.iter().map(|c| c.base).collect()
    }

    /// `surface` with the arms at these angles and each channel at its value (clamped to its sampled range; a
    /// missing value is the channel's base). A channel's displacement adds to the arms' (it was baked with the
    /// arms at the base angle).
    fn posed_pose(&self, surface: &Surface, left: f64, right: f64, extra: &[f64]) -> Vec<Vec3> {
        let mut points = self.posed(surface, left, right);
        for ((channel, moved), k) in self.channels.iter().zip(&surface.extra).zip(0..) {
            let value = extra.get(k).copied().unwrap_or(channel.base);
            let (sample, t) = bracket_in(&channel.values, value, channel.base);
            let (from, to) = (&moved.offsets[sample], &moved.offsets[sample + 1]);
            for (i, &vertex) in moved.indices.iter().enumerate() {
                points[vertex] = points[vertex] + from[i] * (1.0 - t) + to[i] * t;
            }
        }
        points
    }

    /// The collision surface at this pose (m).
    #[must_use]
    pub fn collision_at_pose(&self, left: f64, right: f64, extra: &[f64]) -> Vec<Vec3> {
        self.posed_pose(&self.collision, left, right, extra)
    }

    /// The displayed surface at this pose (m).
    #[must_use]
    pub fn display_at_pose(&self, left: f64, right: f64, extra: &[f64]) -> Vec<Vec3> {
        self.posed_pose(&self.display, left, right, extra)
    }

    /// The angles each arm was sampled at (degrees from vertical). A drape can start with either arm at
    /// any of them; moves go anywhere in between.
    #[must_use]
    pub fn arm_angles(&self) -> &[f64] {
        &self.angles
    }

    // The frames for a drape that starts with the arms at these sampled angles.
    fn frames_at(&self, left: f64, right: f64) -> Result<PosedFrames<'_>, String> {
        let sample = |angle: f64| {
            self.angles
                .iter()
                .position(|&a| (a - angle).abs() < 1e-9)
                .ok_or_else(|| {
                    format!("a drape starts with each arm at a sampled angle, not {angle}°")
                })
        };
        let arms = [sample(left)?, sample(right)?];
        let at_base = |side: usize| self.angles[arms[side]] == self.base_deg;
        for (side, part) in [(0, "arm_L"), (1, "arm_R")] {
            if !at_base(side) && !self.arm_frames.contains_key(part) {
                return Err(format!(
                    "this body has no baked {part} frames, so a drape can only start in its base pose"
                ));
            }
        }
        Ok(PosedFrames { body: self, arms })
    }

    /// The smallest and largest arm angle the body was sampled at (degrees from vertical).
    #[must_use]
    pub fn arm_range(&self) -> (f64, f64) {
        (self.angles[0], self.angles[self.angles.len() - 1])
    }

    /// The arm angle of the pose the body was baked in, which the opening drape uses.
    #[must_use]
    pub fn base_arm_deg(&self) -> f64 {
        self.base_deg
    }

    // The two samples an angle lies between and its fraction of the way from the first to the second.
    fn bracket(&self, angle: f64) -> (usize, f64) {
        let (low, high) = self.arm_range();
        let angle = if angle.is_finite() {
            angle.clamp(low, high)
        } else {
            self.base_deg
        };
        let upper = self
            .angles
            .iter()
            .position(|&a| a >= angle)
            .unwrap_or(self.angles.len() - 1)
            .max(1);
        let (a, b) = (self.angles[upper - 1], self.angles[upper]);
        (upper - 1, (angle - a) / (b - a))
    }

    fn posed(&self, surface: &Surface, left: f64, right: f64) -> Vec<Vec3> {
        let mut points = surface.base.clone();
        for (arm, angle) in [(&surface.left, left), (&surface.right, right)] {
            let (sample, t) = self.bracket(angle);
            let (from, to) = (&arm.offsets[sample], &arm.offsets[sample + 1]);
            for (k, &vertex) in arm.indices.iter().enumerate() {
                points[vertex] = points[vertex] + from[k] * (1.0 - t) + to[k] * t;
            }
        }
        points
    }

    // The arms-only path (tests).
    #[cfg(test)]
    fn motion_fractions(&self, from: [f64; 2], to: [f64; 2]) -> Vec<f64> {
        self.motion_fractions_pose(from, &[], to, &[])
    }

    // Angles (and channel values) vary linearly in time, but the baked surface is only linear between its
    // samples. The union of both arms' and every channel's sample crossings partitions the displayed path
    // into the exact vertex chords the moving-body solver checks (a channel with no value given is unchanged).
    // Coalesce crossings within `KNOT_MERGE_FRACTION` of an endpoint or an earlier crossing: at most 1e-6 of
    // a move (< 2e-4 deg, sub-micrometre on a limb) prevents 1-ULP symmetric two-arm discrepancies or
    // near-knot endpoints from generating sub-nanosecond segments or f32-indistinguishable replay
    // timestamps, without ever shortcutting a macroscopic sample excursion. Include the final endpoint
    // exactly once.
    fn motion_fractions_pose(
        &self,
        from: [f64; 2],
        from_extra: &[f64],
        to: [f64; 2],
        to_extra: &[f64],
    ) -> Vec<f64> {
        const KNOT_MERGE_FRACTION: f64 = 1e-6;
        let mut raw = Vec::new();
        let mut paths: Vec<(f64, f64, &[f64])> = from
            .into_iter()
            .zip(to)
            .map(|(a, b)| (a, b, self.angles.as_slice()))
            .collect();
        for (k, channel) in self.channels.iter().enumerate() {
            if let (Some(&a), Some(&b)) = (from_extra.get(k), to_extra.get(k)) {
                paths.push((a, b, channel.values.as_slice()));
            }
        }
        for (from, to, samples) in paths {
            if from == to {
                continue;
            }
            for &angle in samples {
                if angle > from.min(to) && angle < from.max(to) {
                    raw.push((angle - from) / (to - from));
                }
            }
        }
        raw.sort_unstable_by(f64::total_cmp);
        let mut fractions = Vec::with_capacity(raw.len() + 1);
        let mut previous = 0.0;
        for fraction in raw {
            if fraction - previous > KNOT_MERGE_FRACTION && 1.0 - fraction > KNOT_MERGE_FRACTION {
                fractions.push(fraction);
                previous = fraction;
            }
        }
        fractions.push(1.0);
        fractions
    }

    /// The collision surface with the arms at these angles (m), clamped to the sampled range.
    #[must_use]
    pub fn collision_at(&self, left: f64, right: f64) -> Vec<Vec3> {
        self.posed(&self.collision, left, right)
    }

    /// The displayed surface with the arms at these angles (m), clamped to the sampled range.
    #[must_use]
    pub fn display_at(&self, left: f64, right: f64) -> Vec<Vec3> {
        self.posed(&self.display, left, right)
    }
}

impl PartFrames for PosableBody {
    fn frame(&self, part: &str) -> Option<PartFrame> {
        self.frames.get(part).copied()
    }

    fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
        self.landmarks.get(part)?.get(name).copied()
    }

    // The baked table holds the radius at whole millimetres of the part's height coordinate; beyond its
    // ends there is no body.
    fn section_radius(&self, part: &str, h: f64) -> f64 {
        let Some(table) = self.radius.get(part) else {
            return 0.0;
        };
        let at = (h - self.radius_h0).round();
        if at.is_finite() && at >= 0.0 && (at as usize) < table.len() {
            table[at as usize]
        } else {
            0.0
        }
    }
}

/// The opening drape's settings. Absent fields take the production defaults.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SessionSettings {
    /// Mesh spacing (mm).
    pub spacing_mm: f64,
    /// Sewing steps.
    pub sew_steps: usize,
    /// Steps under gravity.
    pub drape_steps: usize,
    /// Further gravity steps until the cloth is quiet.
    pub max_settle_steps: usize,
    /// Bisect a step that does not converge.
    pub time_subdivision: bool,
    /// Cloth–cloth contact thickness (mm); zero leaves cloth self-contact unsimulated.
    pub self_contact_mm: f64,
    /// Nonlinear globalization and linear-solve strategy (default: `ProjectedNewton`).
    pub newton_strategy: NewtonStrategy,
    /// Structural time-integration scheme (default: `ImplicitEuler`).
    pub integrator: TimeIntegrator,
    /// Hinge bending formulation.
    pub bending_model: BendingModel,
    /// Membrane compression-softening formulation.
    pub compression_model: CompressionModel,
    /// Compressive stiffness as a fraction of the tensile (`ftx drape --compression`; 1 is the
    /// reference's cloth, as stiff in compression as in tension). A numerical model choice, not a
    /// measured fabric property.
    pub compression: f64,
    /// Opt-in aerodynamic drag with a retained uniform world-space air velocity, and
    /// SE(3)-invariant Rayleigh internal damping.
    pub damping: DampingOptions,
    /// Opt-in Li et al. (2020) adaptive IPC barrier stiffness scaling.
    pub adaptive_barrier: Option<AdaptiveBarrierPolicy>,
    /// Opt-in smooth static/kinetic stick-slip friction for cloth–body contact.
    pub stick_slip: Option<StickSlipFriction>,
    /// Opt-in smooth static/kinetic stick-slip friction for cloth–cloth self-contact.
    pub self_stick_slip: Option<StickSlipFriction>,
    /// Opt-in curvature/gather-adaptive meshing and bounded interior Lloyd CVT smoothing.
    pub mesh: MeshOptions,
    /// Opt-in folded-hem and sewn seam-allowance mass and bending multipliers.
    pub construction: ConstructionMechanicsOptions,
    /// Opt-in spatial-hash cloth–cloth self-repulsion during start-state relaxation.
    pub start_self_repulsion: Option<SelfRepulsionOptions>,
    /// Longest body-motion substep of a move (s).
    pub motion_step_s: f64,
    /// Optional cloth normal turn limit per motion substep, in degrees.
    /// Applies to the whole interpolated chord, including carried moves.
    #[serde(deserialize_with = "specified_turn")]
    pub max_cloth_turn_deg: Option<f64>,
    /// Carry radius of an arm move (mm, [`ftx_drape::motion::advance_body_carried`]): each
    /// substep's solve starts with the cloth within this distance moved along with the body. Zero
    /// starts from the cloth at rest ([`advance_body`]).
    pub motion_carry_mm: f64,
    /// Newton tolerance (m/s, above 0 and at most 0.1) of every move substep but the last
    /// ([`MotionOptions::intermediate_tol`]); absent keeps the drape's 1e-3 m/s throughout. The
    /// last substep of every move always converges to the drape's tolerance.
    pub motion_intermediate_tol_m_s: Option<f64>,
}

// Omission keeps the original policy. A supplied null must not erase it.
fn specified_turn<'de, D: serde::Deserializer<'de>>(input: D) -> Result<Option<f64>, D::Error> {
    f64::deserialize(input).map(Some)
}

impl Default for SessionSettings {
    fn default() -> Self {
        let drape = DrapeOptions::default();
        Self {
            spacing_mm: drape.spacing,
            sew_steps: drape.sew_steps,
            drape_steps: drape.drape_steps,
            max_settle_steps: 0,
            time_subdivision: true,
            self_contact_mm: 0.0,
            newton_strategy: drape.newton_strategy,
            integrator: drape.integrator,
            bending_model: drape.bending_model,
            compression_model: drape.compression_model,
            compression: drape.compression,
            damping: drape.damping,
            adaptive_barrier: drape.adaptive_barrier,
            stick_slip: drape.stick_slip,
            self_stick_slip: drape.self_stick_slip,
            mesh: drape.mesh,
            construction: drape.construction,
            start_self_repulsion: drape.start_self_repulsion,
            motion_step_s: MotionOptions::default().max_step_s,
            max_cloth_turn_deg: None,
            motion_carry_mm: 0.0,
            motion_intermediate_tol_m_s: None,
        }
    }
}

/// A garment draped on a posable body, and the pose it has reached.
pub struct Session {
    body: PosableBody,
    scene: Scene,
    arms: [f64; 2],
    /// The arm angles the garment was sewn (or resumed) in.
    sewn_arms: [f64; 2],
    /// Crease offsets derived from the held pose cannot be replayed as a sew checkpoint.
    added_motion_contact: bool,
    /// Each pose channel's present value, in the body's channel order.
    extra: Vec<f64>,
    replay: Vec<f32>,
    summary: Value,
    motion: MotionOptions,
    /// Carry radius of an arm move (m); `None` for no carry.
    carry_m: Option<f64>,
    /// The last accepted move's work: trials (including rejected ones), accepted substeps and each
    /// substep's Newton iterations; null before the first move.
    last_move: Value,
}

fn flat(points: &[Vec3]) -> impl Iterator<Item = f32> + '_ {
    points
        .iter()
        .flat_map(|p| [p.x as f32, p.y as f32, p.z as f32])
}

impl Session {
    /// Sews and drapes `pattern` on `body` in its base pose, calling `progress` with a line per stage.
    ///
    /// # Errors
    /// Settings out of range or over the page's work budget, and every refusal of the drape itself.
    pub fn start(
        body: PosableBody,
        pattern: &Value,
        fit_spec: &Value,
        settings: SessionSettings,
        progress: impl FnMut(&str),
    ) -> Result<Self, String> {
        let base = body.base_arm_deg();
        Self::start_posed_with_nedo(
            body, pattern, fit_spec, settings, base, base, None, progress,
        )
    }

    /// As [`Session::start`], loading validated local NeDO weights before sewing and draping.
    ///
    /// # Errors
    /// Oversized or corrupt weight bytes, or any refusal of [`Session::start_posed_with_nedo`].
    pub fn start_with_nedo(
        body: PosableBody,
        pattern: &Value,
        fit_spec: &Value,
        settings: SessionSettings,
        nedo_weight_bytes: &[u8],
        progress: impl FnMut(&str),
    ) -> Result<Self, String> {
        if nedo_weight_bytes.len() > crate::MAX_NEDO_WEIGHTS_BYTES {
            return Err(format!(
                "NeDO weight binary ({} bytes) exceeds browser {}-byte limit",
                nedo_weight_bytes.len(),
                crate::MAX_NEDO_WEIGHTS_BYTES
            ));
        }
        let weights = std::sync::Arc::new(
            ftx_drape::NedoWeights::from_auto_bytes(nedo_weight_bytes)
                .map_err(|r| r.to_string())?,
        );
        let base = body.base_arm_deg();
        Self::start_posed_with_nedo(
            body,
            pattern,
            fit_spec,
            settings,
            base,
            base,
            Some(weights),
            progress,
        )
    }

    /// Sews and drapes `pattern` on `body` with the left and right arm at these sampled angles (degrees
    /// from vertical): the pieces are placed by the arms' frames in that pose, as `ftx drape --arm-deg`
    /// places them, and sewn and hung there.
    ///
    /// # Errors
    /// An angle that is not one of the body's samples, a body without baked arm frames for a pose other
    /// than its base, settings out of range or over the page's work budget, and every refusal of the drape.
    pub fn start_posed(
        body: PosableBody,
        pattern: &Value,
        fit_spec: &Value,
        settings: SessionSettings,
        left_deg: f64,
        right_deg: f64,
        progress: impl FnMut(&str),
    ) -> Result<Self, String> {
        Self::start_posed_with_nedo(
            body, pattern, fit_spec, settings, left_deg, right_deg, None, progress,
        )
    }

    /// As [`Session::start_posed`], optionally attaching validated [`ftx_drape::NedoWeights`].
    ///
    /// # Errors
    /// As [`Session::start_posed`], plus missing weights if `settings.newton_strategy` is `Nedo`.
    #[allow(clippy::too_many_arguments)]
    pub fn start_posed_with_nedo(
        body: PosableBody,
        pattern: &Value,
        fit_spec: &Value,
        settings: SessionSettings,
        left_deg: f64,
        right_deg: f64,
        nedo_weights: Option<std::sync::Arc<ftx_drape::NedoWeights>>,
        mut progress: impl FnMut(&str),
    ) -> Result<Self, String> {
        let (options, motion, carry_m) = session_options(settings)?;
        if matches!(options.newton_strategy, NewtonStrategy::Nedo { .. }) && nedo_weights.is_none()
        {
            return Err(
                "SessionSettings selected NewtonStrategy::Nedo without loading local NeDO weights"
                    .into(),
            );
        }
        let pattern = Pattern::new(pattern.clone());
        let run = on_body(&body, left_deg, right_deg, |drape_body| {
            drape_with_nedo(
                &pattern,
                fit_spec,
                drape_body,
                &options,
                nedo_weights,
                &mut progress,
            )
        })?;
        let frames = json!({"count": run.fold.frames.len(), "fold": run.fold.fold, "zip": run.fold.zip,
                            "sew": run.fold.sew, "drape": run.fold.drape});
        let summary = session_summary(&body, &run.scene, [left_deg, right_deg], frames, run.report);
        let replay = run
            .fold
            .frames
            .iter()
            .flat_map(|frame| flat(frame))
            .collect();
        Ok(Self {
            extra: body.channel_bases(),
            body,
            scene: run.scene,
            arms: [left_deg, right_deg],
            sewn_arms: [left_deg, right_deg],
            added_motion_contact: false,
            replay,
            summary,
            motion,
            carry_m,
            last_move: Value::Null,
        })
    }

    /// The session [`Session::start_posed`] would sew with these inputs, put straight into `state` instead
    /// of sewing ([`ftx_drape::run::resume`]): the state a session [checkpointed](Session::checkpoint) in
    /// the same pose with the same body, pattern and settings. Its summary has no fold-up frames (`frames`
    /// is null), no replay and, in place of the drape's report, `{"resumed": true}`: the state's history and
    /// its report belong to the session it came from.
    ///
    /// # Errors
    /// As [`Session::start_posed`] before the sewing, and every refusal of the resume: a state that does not
    /// fit this scene or that the scene does not admit.
    pub fn resume_posed(
        body: PosableBody,
        pattern: &Value,
        settings: SessionSettings,
        left_deg: f64,
        right_deg: f64,
        state: &DrapeState,
    ) -> Result<Self, String> {
        let (options, motion, carry_m) = session_options(settings)?;
        let pattern = Pattern::new(pattern.clone());
        let scene = on_body(&body, left_deg, right_deg, |drape_body| {
            resume(&pattern, drape_body, &options, state)
        })?;
        let summary = session_summary(
            &body,
            &scene,
            [left_deg, right_deg],
            Value::Null,
            json!({"resumed": true}),
        );
        Ok(Self {
            extra: body.channel_bases(),
            body,
            scene,
            arms: [left_deg, right_deg],
            sewn_arms: [left_deg, right_deg],
            added_motion_contact: false,
            replay: Vec::new(),
            summary,
            motion,
            carry_m,
            last_move: Value::Null,
        })
    }

    /// Loads and verifies local `.ftxnedo` or `NEDW` NeDO weights into this live session's solver
    /// (zero network uploads) and returns the verified header metadata JSON.
    ///
    /// # Errors
    /// Oversized, unrecognized, or corrupt weight bytes.
    pub fn load_nedo_weights(&mut self, bytes: &[u8]) -> Result<Value, String> {
        if bytes.len() > crate::MAX_NEDO_WEIGHTS_BYTES {
            return Err(format!(
                "NeDO weight binary ({} bytes) exceeds browser {}-byte limit",
                bytes.len(),
                crate::MAX_NEDO_WEIGHTS_BYTES
            ));
        }
        let weights = ftx_drape::NedoWeights::from_auto_bytes(bytes).map_err(|r| r.to_string())?;
        let summary = json!({
            "schema": "ftx-nedo-weights-inspect/1",
            "header": weights.header(),
            "param_count": weights.param_count(),
            "payload_sha256": weights.payload_sha256(),
        });
        self.scene
            .solver
            .set_nedo_weights(std::sync::Arc::new(weights));
        Ok(summary)
    }

    /// Removes any loaded NeDO weights from this live session's solver.
    pub fn clear_nedo_weights(&mut self) {
        self.scene.solver.clear_nedo_weights();
    }

    /// The cloth's state, from which [`Session::resume_posed`] continues exactly as this session will.
    /// Taken only in the pose the session was sewn in (arms as sewn, every channel at its base), where a
    /// resumed scene is built.
    ///
    /// # Errors
    /// The session has moved away from that pose or added contact after sewing.
    pub fn checkpoint(&mut self) -> Result<DrapeState, String> {
        if self.added_motion_contact {
            return Err("checkpoint the sewn state before enabling motion self-contact".into());
        }
        if self.arms != self.sewn_arms || self.extra != self.body.channel_bases() {
            return Err(format!(
                "a checkpoint is taken in the pose the garment was sewn in (arms {}° and {}°, every channel at its base)",
                self.sewn_arms[0], self.sewn_arms[1]
            ));
        }
        Ok(DrapeState::checkpoint(&mut self.scene))
    }
}

/// Whether a Newton strategy's per-solve work fits the browser's budget.
fn strategy_within_budget(strategy: NewtonStrategy) -> bool {
    match strategy {
        NewtonStrategy::ProjectedNewton => true,
        NewtonStrategy::AdaptiveIlu {
            pcg_iters,
            max_shifts,
        } => pcg_iters <= 256 && max_shifts <= 16,
        NewtonStrategy::TrustRegionSteihaug { cg_iters, .. } => cg_iters <= 4096,
        NewtonStrategy::Nedo { iterations, .. } => (1..=128).contains(&iterations),
        NewtonStrategy::SubspaceVbd {
            cycles,
            vbd_sweeps,
            coarse_blocks,
            ..
        } => {
            (1..=32).contains(&cycles)
                && (1..=16).contains(&vbd_sweeps)
                && (1..=32).contains(&coarse_blocks)
        }
    }
}

/// The drape options, the move options and the carry radius (m) of `settings`, after the browser's checks.
fn session_options(
    settings: SessionSettings,
) -> Result<(DrapeOptions, MotionOptions, Option<f64>), String> {
    let SessionSettings {
        spacing_mm,
        sew_steps,
        drape_steps,
        max_settle_steps,
        time_subdivision,
        self_contact_mm,
        newton_strategy,
        integrator,
        bending_model,
        compression_model,
        compression,
        damping,
        adaptive_barrier,
        stick_slip,
        self_stick_slip,
        mesh,
        construction,
        start_self_repulsion,
        motion_step_s,
        max_cloth_turn_deg,
        motion_carry_mm,
        motion_intermediate_tol_m_s,
    } = settings;
    if !self_contact_mm.is_finite() || self_contact_mm < 0.0 {
        return Err("self-contact thickness must be finite and nonnegative".into());
    }
    if !motion_carry_mm.is_finite() || !(0.0..=100.0).contains(&motion_carry_mm) {
        return Err("the motion carry radius must lie between 0 and 100 mm".into());
    }
    if !motion_step_s.is_finite() || !(1e-4..=0.1).contains(&motion_step_s) {
        return Err("the motion step must lie between 0.0001 and 0.1 s".into());
    }
    if let Some(deg) = max_cloth_turn_deg {
        ftx_drape::motion::cloth_turn_slope(deg).map_err(|err| err.to_string())?;
    }
    if motion_intermediate_tol_m_s.is_some_and(|tol| !(tol.is_finite() && tol > 0.0 && tol <= 0.1))
    {
        return Err("the intermediate move tolerance must lie above 0 and at most 0.1 m/s".into());
    }
    if sew_steps
        .saturating_add(drape_steps)
        .saturating_add(max_settle_steps)
        > MAX_OPENING_STEPS
    {
        return Err(format!(
            "the opening drape exceeds the {MAX_OPENING_STEPS}-step browser work budget (sew + drape + settle)"
        ));
    }
    if !strategy_within_budget(newton_strategy) {
        return Err("configured newton_strategy exceeds the browser solver work budget".into());
    }
    let defaults = DrapeOptions::default();
    let mut options = DrapeOptions {
        spacing: spacing_mm,
        sew_steps,
        drape_steps,
        max_settle_steps,
        time_subdivision: time_subdivision.then(SubdivisionOptions::default),
        newton_strategy,
        integrator,
        bending_model,
        compression_model,
        compression,
        damping,
        adaptive_barrier,
        stick_slip,
        self_stick_slip,
        mesh,
        construction,
        start_self_repulsion,
        ..defaults
    };
    if self_contact_mm > 0.0 {
        options.self_contact = Some(ftx_drape::contact::ContactParams {
            thickness: self_contact_mm * 1e-3,
            ..options.contact
        });
    }
    options.validate().map_err(|refusal| refusal.to_string())?;
    Ok((
        options,
        MotionOptions {
            max_step_s: motion_step_s,
            max_cloth_turn_deg,
            intermediate_tol: motion_intermediate_tol_m_s,
            ..MotionOptions::default()
        },
        (motion_carry_mm > 0.0).then_some(motion_carry_mm * 1e-3),
    ))
}

/// `run` given `body` posed as a drape that starts with the arms at these sampled angles sees it.
fn on_body<T>(
    body: &PosableBody,
    left_deg: f64,
    right_deg: f64,
    run: impl FnOnce(&DrapeBody) -> Result<T, Refusal>,
) -> Result<T, String> {
    let collision = body.collision_at(left_deg, right_deg);
    let display = body.display_at(left_deg, right_deg);
    let frames = body.frames_at(left_deg, right_deg)?;
    run(&DrapeBody {
        frames: &frames,
        collision: (&collision, &body.collision.triangles),
        display: (&display, &body.display.triangles),
        // Retain the legacy common angle for equal arms, and the exact pair when they differ.
        arm_deg: left_deg.max(right_deg),
        arm_pose: (left_deg != right_deg).then_some(ftx_body::drape::ArmPose {
            left_abduction_deg: left_deg,
            right_abduction_deg: right_deg,
        }),
    })
    .map_err(|refusal| refusal.to_string())
}

/// A session's summary (`ftx-drape-session/1`): counts, the pieces' vertex ranges, each seam's two vertex
/// runs, the body's arm samples and channels, the opening's `frames` and its `report`.
fn session_summary(
    body: &PosableBody,
    scene: &Scene,
    arms: [f64; 2],
    frames: Value,
    report: Value,
) -> Value {
    let mesh = &scene.mesh;
    let pieces: Vec<Value> = mesh
        .instances
        .iter()
        .zip(&mesh.inst_range)
        .map(|(id, &(first, end))| json!({"id": id, "first": first, "end": end}))
        .collect();
    let seams: Vec<Value> = mesh
        .seams
        .iter()
        .map(|seam| json!({"id": seam.id, "side_a": seam.side_a, "side_b": seam.side_b}))
        .collect();
    let (low, high) = body.arm_range();
    json!({
        "schema": "ftx-drape-session/1",
        "cloth_vertices": mesh.verts2d.len(),
        "cloth_triangles": mesh.faces.len(),
        "solver_vertices": scene.solver.x.len(),
        "pieces": pieces,
        "seams": seams,
        "frames": frames,
        "base_arm_deg": body.base_arm_deg(),
        "arm_range_deg": [low, high],
        "arm_angles_deg": body.arm_angles(),
        "arms_deg": arms,
        "channels": body.channels().iter().map(|c| json!({"name": c.name, "values": c.values, "base": c.base})).collect::<Vec<_>>(),
        "report": report,
    })
}

/// How many numbers lead a state's flat form ([`state_to_flat`]).
const STATE_HEAD: usize = 11;

/// `state` as one array of numbers for the page: `[n, has_a, has_contact, has_self, gx, gy, gz,
/// friction_rounds, thickness, kappa, self_kappa]` (flags 0 or 1, absent contact values 0), then the `n`
/// positions, the `n` velocities and, with `has_a`, the `n` accelerations, each as xyz. Every value is
/// the solver's own double, so the round trip through [`state_from_flat`] is exact.
#[must_use]
pub fn state_to_flat(state: &DrapeState) -> Vec<f64> {
    let contact = state.contact;
    let self_kappa = contact.and_then(|c| c.self_kappa);
    let flag = |on: bool| if on { 1.0 } else { 0.0 };
    let mut flat = vec![
        state.x.len() as f64,
        flag(state.a.is_some()),
        flag(contact.is_some()),
        flag(self_kappa.is_some()),
        state.gravity.x,
        state.gravity.y,
        state.gravity.z,
        state.friction_rounds as f64,
        contact.map_or(0.0, |c| c.thickness),
        contact.map_or(0.0, |c| c.kappa),
        self_kappa.unwrap_or(0.0),
    ];
    for points in [Some(&state.x), Some(&state.v), state.a.as_ref()]
        .into_iter()
        .flatten()
    {
        flat.extend(points.iter().flat_map(|p| [p.x, p.y, p.z]));
    }
    flat
}

/// The state [`state_to_flat`] wrote. Whether it fits a scene is [`Session::resume_posed`]'s check.
///
/// # Errors
/// A count, flag or length other than [`state_to_flat`] writes.
pub fn state_from_flat(flat: &[f64]) -> Result<DrapeState, String> {
    let head = flat
        .get(..STATE_HEAD)
        .ok_or("a cloth state begins with 11 numbers")?;
    let whole = |value: f64, what: &str| {
        if value.is_finite() && value >= 0.0 && value.fract() == 0.0 && value <= f64::from(u32::MAX)
        {
            Ok(value as usize)
        } else {
            Err(format!(
                "a cloth state's {what} must be a whole number, not {value}"
            ))
        }
    };
    let flag = |value: f64, what: &str| match value {
        0.0 => Ok(false),
        1.0 => Ok(true),
        _ => Err(format!(
            "a cloth state's {what} flag is 0 or 1, not {value}"
        )),
    };
    let n = whole(head[0], "vertex count")?;
    let has_a = flag(head[1], "acceleration")?;
    let has_contact = flag(head[2], "contact")?;
    let has_self = flag(head[3], "cloth–cloth contact")?;
    if has_self && !has_contact {
        return Err("a cloth state with cloth–cloth contact has contact".into());
    }
    let blocks = if has_a { 3 } else { 2 };
    let expected = n
        .checked_mul(3 * blocks)
        .and_then(|values| values.checked_add(STATE_HEAD))
        .ok_or("a cloth state's vertex count overflows")?;
    if flat.len() != expected {
        return Err(format!(
            "a cloth state of {n} vertices has {expected} numbers, not {}",
            flat.len()
        ));
    }
    let block = |k: usize| -> Vec<Vec3> {
        flat[STATE_HEAD + 3 * n * k..STATE_HEAD + 3 * n * (k + 1)]
            .as_chunks::<3>()
            .0
            .iter()
            .map(|&[x, y, z]| Vec3::new(x, y, z))
            .collect()
    };
    Ok(DrapeState {
        x: block(0),
        v: block(1),
        a: has_a.then(|| block(2)),
        gravity: Vec3::new(head[4], head[5], head[6]),
        friction_rounds: whole(head[7], "friction round count")?,
        contact: has_contact.then(|| ContactState {
            thickness: head[8],
            kappa: head[9],
            self_kappa: has_self.then_some(head[10]),
        }),
    })
}

impl Session {
    /// Counts, the pieces' vertex ranges, each seam's two vertex runs, the opening drape's phases and its
    /// report (`ftx-drape-session/1`).
    #[must_use]
    pub fn summary(&self) -> &Value {
        &self.summary
    }

    /// Every frame of the opening fold-up, frame-major, as mesh-vertex xyz (m).
    #[must_use]
    pub fn replay(&self) -> &[f32] {
        &self.replay
    }

    /// The cloth as it is now: mesh-vertex xyz (m).
    #[must_use]
    pub fn cloth(&self) -> Vec<f32> {
        flat(&self.scene.positions()).collect()
    }

    /// The cloth's triangles, as mesh-vertex indices.
    #[must_use]
    pub fn cloth_triangles(&self) -> Vec<u32> {
        self.scene
            .mesh
            .faces
            .iter()
            .flatten()
            .map(|&v| v as u32)
            .collect()
    }

    /// Each mesh vertex's place on its flat pattern piece (mm).
    #[must_use]
    pub fn cloth_pattern_mm(&self) -> Vec<f32> {
        self.scene
            .mesh
            .verts2d
            .iter()
            .flat_map(|p| [p.x as f32, p.y as f32])
            .collect()
    }

    /// The displayed body with the arms at these angles: vertex xyz (m).
    #[must_use]
    pub fn display(&self, left_deg: f64, right_deg: f64) -> Vec<f32> {
        flat(&self.body.display_at(left_deg, right_deg)).collect()
    }

    /// The displayed body at this pose, the channels in the body's order: vertex xyz (m).
    #[must_use]
    pub fn display_pose(&self, left_deg: f64, right_deg: f64, extra: &[f64]) -> Vec<f32> {
        flat(&self.body.display_at_pose(left_deg, right_deg, extra)).collect()
    }

    /// The displayed body's triangles.
    #[must_use]
    pub fn display_triangles(&self) -> Vec<u32> {
        self.body
            .display
            .triangles
            .iter()
            .flatten()
            .map(|&v| v as u32)
            .collect()
    }

    /// The arm angles the session has reached, left then right (degrees).
    #[must_use]
    pub fn arms(&self) -> [f64; 2] {
        self.arms
    }

    /// The last accepted move's work: `trials` and `substeps`, and per accepted substep its solver
    /// report's `newton_iterations`, `ccd_limited`, `halvings`, `line_search_failures`, `factorizations`
    /// and `pcg_iterations`, plus its instantaneous maximum cloth speed in `max_speed_m_s`;
    /// null before the first. Moves crossing baked samples additionally retain their shared path
    /// boundaries in `body_sample_times_s`. Speeds come from the solver before replay rounding.
    #[must_use]
    pub fn last_move(&self) -> &Value {
        &self.last_move
    }

    /// Require cloth contact for subsequent motion, keeping any law the garment was sewn with.
    /// Returns the actual thickness in mm. The original sew receipt stays unchanged.
    ///
    /// # Errors
    /// Invalid fallback thickness or a held pose that cannot admit contact. Refusal leaves
    /// the session untouched. Save any sew checkpoint before adding motion-only contact.
    pub fn ensure_motion_self_contact(&mut self, fallback_mm: f64) -> Result<f64, String> {
        if !(fallback_mm > 0.0 && fallback_mm <= 100.0 && fallback_mm * 1e-3 > 0.0) {
            return Err("motion self-contact must be positive and at most 100 mm".into());
        }
        let solver = &mut self.scene.solver;
        let contact = solver
            .contact
            .as_ref()
            .ok_or("motion requires body contact")?;
        if let Some(params) = contact.self_contact_params() {
            return Ok(params.thickness * 1000.0);
        }
        // Rebuild the contact pattern once from the exact accepted positions. In particular,
        // enabling this on resume's temporary start would change the checkpoint's meaning.
        let mut params = ftx_drape::contact::ContactParams {
            thickness: fallback_mm * 1e-3,
            ..DrapeOptions::default().contact
        };
        // The adaptive body barrier already has a stiffness for this cloth.
        // Start the new barrier there without resetting the body's history.
        if contact.adaptive_barrier().is_some() {
            params.kappa = contact.params.kappa;
        }
        *solver = solver
            .clone()
            .with_self_contact(params)
            .map_err(|e| e.to_string())?;
        self.added_motion_contact = true;
        Ok(params.thickness * 1000.0)
    }

    /// Moves the arms to these angles over `seconds` of cloth time and returns every substep the solver
    /// accepted: for each, its time since the move began (s) and then the cloth's mesh-vertex xyz (m).
    /// Angles are clamped to the body's sampled range. The same angles as now let the cloth settle.
    /// Crossing either arm's baked samples follows those samples in order, with one shared trial and
    /// output budget. Every segment must succeed before the session or its last-move receipt changes.
    ///
    /// # Errors
    /// Non-finite angles, a duration outside (0, 2] s, and every refusal of the moving-body step. On any
    /// error the session is exactly where it was.
    pub fn advance(
        &mut self,
        left_deg: f64,
        right_deg: f64,
        seconds: f64,
    ) -> Result<Vec<f32>, String> {
        let extra = self.extra.clone();
        self.advance_pose(left_deg, right_deg, &extra, seconds)
    }

    /// The pose channels' present values (the body's channel order; empty without channels).
    #[must_use]
    pub fn extra(&self) -> &[f64] {
        &self.extra
    }

    /// As [`Session::advance`], with every pose channel moved to its value in `extra` too (in the body's channel
    /// order, each clamped to its sampled range); crossing a channel's samples follows them in order as an
    /// arm's are.
    ///
    /// # Errors
    /// As [`Session::advance`]; a channel count other than the body's, or a non-finite channel value.
    pub fn advance_pose(
        &mut self,
        left_deg: f64,
        right_deg: f64,
        extra: &[f64],
        seconds: f64,
    ) -> Result<Vec<f32>, String> {
        if !left_deg.is_finite() || !right_deg.is_finite() {
            return Err("arm angles must be finite".into());
        }
        if extra.len() != self.body.channels.len() || extra.iter().any(|v| !v.is_finite()) {
            return Err(format!(
                "a pose needs {} finite channel values ({})",
                self.body.channels.len(),
                self.body
                    .channels
                    .iter()
                    .map(|c| c.name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !seconds.is_finite() || seconds <= 0.0 || seconds > MAX_MOVE_S {
            return Err(format!(
                "a move lasts more than 0 and at most {MAX_MOVE_S} s"
            ));
        }
        let (low, high) = self.body.arm_range();
        let (left, right) = (left_deg.clamp(low, high), right_deg.clamp(low, high));
        let to_extra: Vec<f64> = self
            .body
            .channels
            .iter()
            .zip(extra)
            .map(|(c, &v)| v.clamp(c.values[0], c.values[c.values.len() - 1]))
            .collect();
        let fractions =
            self.body
                .motion_fractions_pose(self.arms, &self.extra, [left, right], &to_extra);
        // Even a single chord can subdivide or leave a short final step.
        // Check the replay times at browser precision before publishing it.
        let (solver, report) =
            self.advance_sampled([left, right], &to_extra, seconds, &fractions)?;
        self.scene.solver = solver;
        self.arms = [left, right];
        self.extra = to_extra;
        let per_substep = |field: fn(&ftx_drape::SolveReport) -> usize| {
            report
                .samples
                .iter()
                .map(|s| field(&s.solve))
                .collect::<Vec<_>>()
        };
        self.last_move = json!({
            "self_contact_mm": self.scene.solver.contact.as_ref()
                .and_then(|c| c.self_contact_params()).map(|p| p.thickness * 1000.0),
            "trials": report.trials,
            "substeps": report.samples.len(),
            "rejected_before_solve": report.rejected_before_solve,
            "rejected_unsolved": report.rejected_unsolved,
            "rejected_after_solve": report.rejected_after_solve,
            "rejected_newton_iterations": report.rejected_newton_iterations,
            "newton_iterations": per_substep(|r| r.iterations),
            "ccd_limited": per_substep(|r| r.ccd_limited),
            "halvings": per_substep(|r| r.halvings),
            "line_search_failures": per_substep(|r| r.line_search_failures),
            "factorizations": per_substep(|r| r.factorizations),
            "pcg_iterations": per_substep(|r| r.pcg_iterations),
            "max_speed_m_s": report.samples.iter().map(|s| s.max_speed_m_s).collect::<Vec<_>>(),
        });
        if let Some(deg) = self.motion.max_cloth_turn_deg {
            self.last_move["max_cloth_turn_deg"] = json!(deg);
        }
        if fractions.len() > 1 {
            self.last_move["body_sample_times_s"] =
                json!(fractions.iter().map(|f| seconds * f).collect::<Vec<_>>());
        }
        let mut samples =
            Vec::with_capacity(report.samples.len() * (1 + 3 * self.scene.weld.len()));
        for sample in &report.samples {
            samples.push(sample.time_s as f32);
            for &welded in &self.scene.weld {
                let p = sample.cloth[welded];
                samples.extend([p.x as f32, p.y as f32, p.z as f32]);
            }
        }
        Ok(samples)
    }

    fn advance_sampled(
        &self,
        to: [f64; 2],
        to_extra: &[f64],
        seconds: f64,
        fractions: &[f64],
    ) -> Result<(ftx_drape::Solver, MotionReport), String> {
        let count = self
            .body
            .collision
            .base
            .len()
            .checked_add(self.scene.solver.x.len())
            .ok_or("body motion sample size overflow")?;
        // Every sampled chord needs at least one trial and one complete retained sample. Refuse
        // before cloning the solver when even that lower bound exceeds the original allowance.
        if fractions.len() > self.motion.max_trials {
            return Err(
                "body motion trial budget exceeded by sampled path; state unchanged".into(),
            );
        }
        if count == 0 || fractions.len() > self.motion.max_sample_vertices / count {
            return Err(
                "body motion sample budget exceeded by sampled path; state unchanged".into(),
            );
        }
        let mut work = self.scene.solver.clone();
        let mut report = MotionReport {
            trials: 0,
            pairs_tested: 0,
            samples: Vec::new(),
            rejected_before_solve: 0,
            rejected_unsolved: 0,
            rejected_after_solve: 0,
            rejected_newton_iterations: 0,
        };
        let mut time = 0.0;
        let mut replay_time = 0.0_f32;
        for &fraction in fractions {
            let end = seconds * fraction;
            let duration = end - time;
            if !duration.is_finite() || duration <= 0.0 {
                return Err(
                    "body sample crossings require distinct positive times; state unchanged".into(),
                );
            }
            if report.trials >= self.motion.max_trials {
                return Err(
                    "body motion trial budget exceeded across sampled path; state unchanged".into(),
                );
            }
            let used = report.samples.len() * count;
            if used >= self.motion.max_sample_vertices {
                return Err(
                    "body motion sample budget exceeded across sampled path; state unchanged"
                        .into(),
                );
            }
            let angles = if fraction == 1.0 {
                to
            } else {
                std::array::from_fn(|side| {
                    self.arms[side] + (to[side] - self.arms[side]) * fraction
                })
            };
            let extra: Vec<f64> = if fraction == 1.0 {
                to_extra.to_vec()
            } else {
                self.extra
                    .iter()
                    .zip(to_extra)
                    .map(|(&a, &b)| a + (b - a) * fraction)
                    .collect()
            };
            let target = self.body.collision_at_pose(angles[0], angles[1], &extra);
            let options = MotionOptions {
                max_trials: self.motion.max_trials - report.trials,
                max_sample_vertices: self.motion.max_sample_vertices - used,
                ..self.motion
            };
            // A crossed source sample is still an intermediate point of this move. Preserve
            // the caller's intermediate tolerance there; only the requested endpoint uses
            // the session's final tolerance.
            let final_tolerance = work.tol;
            if fraction < 1.0
                && let Some(tolerance) = options.intermediate_tol
            {
                work.tol = tolerance;
            }
            let segment = match self.carry_m {
                Some(radius) => advance_body_carried(&mut work, &target, duration, options, radius),
                None => advance_body(&mut work, &target, duration, options),
            };
            work.tol = final_tolerance;
            let mut segment = segment.map_err(|refusal| refusal.to_string())?;
            for sample in &mut segment.samples {
                sample.time_s = if sample.time_s == duration {
                    end
                } else {
                    time + sample.time_s
                };
                let visible_time = sample.time_s as f32;
                if !visible_time.is_finite() || visible_time <= replay_time {
                    return Err(
                        "body motion samples have indistinguishable replay times; state unchanged"
                            .into(),
                    );
                }
                replay_time = visible_time;
            }
            report.trials += segment.trials;
            report.pairs_tested += segment.pairs_tested;
            report.rejected_before_solve += segment.rejected_before_solve;
            report.rejected_unsolved += segment.rejected_unsolved;
            report.rejected_after_solve += segment.rejected_after_solve;
            report.rejected_newton_iterations += segment.rejected_newton_iterations;
            report.samples.append(&mut segment.samples);
            time = end;
        }
        Ok((work, report))
    }
}

/// The schema of [`Session::live_export`]'s header.
pub const LIVE_GARMENT_SCHEMA: &str = "ftx-live-garment/1";
/// The schema of [`Session::certify`]'s answer.
pub const LIVE_CERTIFY_SCHEMA: &str = "ftx-live-certify/1";

/// Little-endian arrays and their directory (`dtype`, `offset`, `count`), laid out as the posable body's.
#[derive(Default)]
struct LiveArrays {
    bytes: Vec<u8>,
    directory: serde_json::Map<String, Value>,
}

impl LiveArrays {
    fn floats(&mut self, name: &str, values: impl IntoIterator<Item = f64>) {
        let offset = self.bytes.len();
        let mut count = 0usize;
        for value in values {
            self.bytes.extend((value as f32).to_le_bytes());
            count += 1;
        }
        self.directory.insert(
            name.into(),
            json!({"dtype": "f32", "offset": offset, "count": count}),
        );
    }

    fn indices(&mut self, name: &str, values: impl IntoIterator<Item = usize>) {
        let offset = self.bytes.len();
        let mut count = 0usize;
        for value in values {
            self.bytes
                .extend(u32::try_from(value).unwrap_or(u32::MAX).to_le_bytes());
            count += 1;
        }
        self.directory.insert(
            name.into(),
            json!({"dtype": "u32", "offset": offset, "count": count}),
        );
    }
}

/// Settings of [`Session::certify`]. Absent fields take the defaults.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct CertifySettings {
    /// Full cloth-to-cloth offset (mm) for legacy checkpoints without self-contact.
    /// Applied only to the posed copy. Existing contact and crease offsets take precedence.
    pub fallback_self_contact_mm: Option<f64>,
    /// Time step of each settling step (s); the drape's own (1/24 s) by default.
    pub step_s: f64,
    /// Most settling steps (1 to 512; 48 by default, two seconds of cloth time).
    pub max_steps: usize,
    /// A step is quiet when it converged and no cloth vertex moves faster than this (m/s); the drape's
    /// settling speed, 1 mm/s, by default.
    pub settle_speed_m_s: f64,
    /// Consecutive quiet steps that settle the state (3 by default, as the drape's settling tail).
    pub quiet_steps: usize,
    /// The settling steps' Newton strategy (projected Newton by default); NeDO uses the session's
    /// loaded weights.
    pub newton_strategy: NewtonStrategy,
    /// Opt-in repair of a state the checks refuse (absent by default: such a state is refused).
    pub repair: Option<RepairSettings>,
}

impl Default for CertifySettings {
    fn default() -> Self {
        Self {
            fallback_self_contact_mm: None,
            step_s: DrapeOptions::default().step,
            max_steps: 48,
            settle_speed_m_s: 1e-3,
            quiet_steps: 3,
            newton_strategy: NewtonStrategy::ProjectedNewton,
            repair: None,
        }
    }
}

/// The opt-in repair of [`Session::certify`]: rounds of the production start-state relaxation with
/// cloth–cloth and two-way body-feature separation ([`ftx_drape::start::relax_with_repulsion`], one
/// iteration a round: one edge-length projection toward the flat rest lengths, the separation impulses,
/// push-out to the clearance; welded members move together) until the state passes the checks. Absent
/// fields take the defaults.
#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RepairSettings {
    /// Refuse if any cloth vertex would move further than this (m; 0.01 by default, at most 0.1).
    pub max_displacement_m: f64,
    /// Clearance the relaxation pushes cloth to, from the body and between cloth layers (m); the
    /// session's body offset plus [`REPAIR_MARGIN_M`] by default.
    pub clearance_m: Option<f64>,
}

impl Default for RepairSettings {
    fn default() -> Self {
        Self {
            max_displacement_m: 0.01,
            clearance_m: None,
        }
    }
}

/// What the repair adds to the session's body offset when no clearance is given (m).
pub const REPAIR_MARGIN_M: f64 = 0.5e-3;
/// Most relaxation rounds a repair runs before it gives up.
const REPAIR_ROUNDS: usize = 8;

/// Why a cloth state is not admitted against the session's body: the checks `Solver::with_contact` admits
/// a drape's start by (a crossing named first, as the more telling refusal), as (check, refusal).
fn admission_refusal(
    contact: &ftx_drape::Contact,
    cloth: &[Vec3],
) -> Option<(&'static str, Refusal)> {
    if let Some(crossing) = contact.first_intersection(cloth) {
        return Some((
            "body_crossing",
            Refusal::new(
                ftx_core::RefusalCode::IntersectingStart,
                format!("the cloth crosses the body: {crossing:?}"),
            ),
        ));
    }
    if let Some((g, pair, _)) = contact
        .closest_pair(cloth, contact.params.dhat)
        .filter(|(g, _, _)| g.is_nan() || *g <= 0.0)
    {
        return Some((
            "body_offset",
            Refusal::new(
                ftx_core::RefusalCode::IntersectingStart,
                format!(
                    "the cloth lies {:.3} mm inside the body's offset surface ({pair:?})",
                    -g * 1e3
                ),
            ),
        ));
    }
    contact
        .audit_self_contact(cloth)
        .err()
        .map(|refusal| ("self_contact", refusal))
}

/// The outcome of a repair: the relaxed solver positions, the rounds run, and the refusal that still
/// stands (none when the state is admitted) or the displacement limit it broke.
struct Repair {
    cloth: Vec<Vec3>,
    rounds: usize,
    refusal: Option<(&'static str, Refusal)>,
}

/// Relaxes `cloth` (solver vertices) on `scene`'s mesh against `contact`'s body, one round at a time, until
/// it passes [`admission_refusal`], a vertex has moved further than `max_displacement` or
/// [`REPAIR_ROUNDS`] rounds have run.
fn repair_state(
    scene: &Scene,
    contact: &ftx_drape::Contact,
    cloth: &[Vec3],
    clearance: f64,
    max_displacement: f64,
) -> Result<Repair, Refusal> {
    let tree = ftx_drape::NearestTree::new(
        contact.body.vertices.clone(),
        contact.body.triangles.clone(),
    )?;
    let options = ftx_drape::SelfRepulsionOptions {
        min_separation_m: clearance,
        period: 1,
        ..ftx_drape::SelfRepulsionOptions::default()
    };
    let mut mesh_positions: Vec<Vec3> = scene.weld.iter().map(|&w| cloth[w]).collect();
    let mut repair = Repair {
        cloth: cloth.to_vec(),
        rounds: 0,
        refusal: None,
    };
    while repair.rounds < REPAIR_ROUNDS {
        mesh_positions = ftx_drape::start::relax_with_repulsion(
            &scene.mesh,
            &mesh_positions,
            &scene.start.groups,
            &tree,
            1,
            clearance,
            &scene.start.gather_weights,
            Some(options),
        )?;
        repair.rounds += 1;
        // Welded copies share one solver vertex: its position is their mean (they move together).
        let mut sum = vec![Vec3::ZERO; cloth.len()];
        let mut count = vec![0usize; cloth.len()];
        for (&w, &p) in scene.weld.iter().zip(&mesh_positions) {
            sum[w] += p;
            count[w] += 1;
        }
        repair.cloth = sum
            .iter()
            .zip(&count)
            .zip(cloth)
            .map(|((&s, &c), &original)| if c == 0 { original } else { s / c as f64 })
            .collect();
        let moved = repair
            .cloth
            .iter()
            .zip(cloth)
            .map(|(p, q)| (*p - *q).norm())
            .fold(0.0, f64::max);
        if moved > max_displacement {
            repair.refusal = Some((
                "repair_displacement",
                Refusal::new(
                    ftx_core::RefusalCode::OutOfRange,
                    format!(
                        "the repair moved a cloth vertex {:.2} mm, more than the {:.2} mm allowed, in round {}",
                        moved * 1e3,
                        max_displacement * 1e3,
                        repair.rounds
                    ),
                ),
            ));
            return Ok(repair);
        }
        repair.refusal = admission_refusal(contact, &repair.cloth);
        if repair.refusal.is_none() {
            return Ok(repair);
        }
    }
    Ok(repair)
}

/// Positions from a flat xyz array of single-precision numbers.
fn points_f32(values: &[f32], what: &str) -> Result<Vec<Vec3>, String> {
    if values.iter().any(|v| !v.is_finite()) {
        return Err(format!("{what} holds a non-finite number"));
    }
    Ok(values
        .as_chunks::<3>()
        .0
        .iter()
        .map(|&[x, y, z]| Vec3::new(f64::from(x), f64::from(y), f64::from(z)))
        .collect())
}

/// The gradient (N, xyz per solver vertex) of the membrane, hinge and elastic-segment energies alone, each
/// element by its production function and the solver's own material for it
/// ([`ftx_drape::ClothModel::membrane_local`], [`ftx_drape::ClothModel::hinge_local`],
/// [`ftx_drape::elements::ElasticSegment::local`]).
fn elastic_gradient(model: &ftx_drape::ClothModel, x: &[Vec3]) -> Vec<f64> {
    let mut gradient = vec![0.0; 3 * x.len()];
    for (e, element) in model.membranes.iter().enumerate() {
        let local = model.membrane_local(e, x);
        for (a, &v) in element.v.iter().enumerate() {
            for k in 0..3 {
                gradient[3 * v + k] += local.grad[3 * a + k];
            }
        }
    }
    for (h, hinge) in model.hinges.iter().enumerate() {
        let local = model.hinge_local(h, x);
        for (a, &v) in hinge.v.iter().enumerate() {
            for k in 0..3 {
                gradient[3 * v + k] += local.grad[3 * a + k];
            }
        }
    }
    for elastic in &model.elastics {
        let local = elastic.local(x);
        for (a, &v) in elastic.v.iter().enumerate() {
            for k in 0..3 {
                gradient[3 * v + k] += local.grad[3 * a + k];
            }
        }
    }
    gradient
}

/// The cloth vertices that make a state inadmissible against the body: the ends of cloth edges through a
/// body triangle, the corners of cloth triangles a body edge pierces, vertices inside a closed body and
/// vertices within the cloth's offset of the body surface. Also how many of each.
fn offending_vertices(contact: &ftx_drape::Contact, x: &[Vec3]) -> (Vec<usize>, Value) {
    let mut offending = std::collections::BTreeSet::new();
    let (mut edges, mut triangles) = (0usize, 0usize);
    for crossing in contact.crossings(x, usize::MAX) {
        match crossing {
            ftx_drape::Intersection::ClothEdge { ce, .. } => {
                edges += 1;
                offending.extend(contact.cloth.edges[ce]);
            }
            ftx_drape::Intersection::BodyEdge { ct, .. } => {
                triangles += 1;
                offending.extend(contact.cloth.triangles[ct]);
            }
            ftx_drape::Intersection::Inside { cv } => {
                offending.insert(cv);
            }
        }
    }
    let inside: Vec<usize> = if contact.body.closed {
        (0..x.len())
            .filter(|&v| contact.body.is_inside(x[v]))
            .collect()
    } else {
        Vec::new()
    };
    offending.extend(&inside);
    let within: Vec<usize> = ftx_drape::NearestTree::new(
        contact.body.vertices.clone(),
        contact.body.triangles.clone(),
    )
    .map(|tree| {
        (0..x.len())
            .filter(|&v| tree.nearest(x[v]).distance <= contact.params.thickness)
            .collect()
    })
    .unwrap_or_default();
    offending.extend(&within);
    (
        offending.into_iter().collect(),
        json!({"crossing_cloth_edges": edges, "pierced_cloth_triangles": triangles,
               "inside_body": inside.len(), "within_offset": within.len()}),
    )
}

impl Session {
    /// The garment's cloth model and state exactly as the production solver holds them, for a GPU port:
    /// a JSON header (`ftx-live-garment/1`) and little-endian arrays at its `arrays` offsets. Read-only.
    ///
    /// Arrays (solver vertices, metres, z up, the wearer facing −y): `x` and `v` (f32, N×3), `mass` (lumped,
    /// kg, f32 N), `tri_v` (u32 T×3), `tri_area` (rest m², f32 T), `tri_g` (shape-function gradients
    /// `∂Nₐ/∂u, ∂Nₐ/∂v` per corner in the material frame, f32 T×3×2), `tri_material` (u32 T, into
    /// `materials`), `hinge_v` (u32 H×4: edge start, edge end, opposite in the first and in the second
    /// triangle), `hinge_k` (cotangent weights, f32 H×4), `hinge_weight` (1/m², f32 H), `hinge_rest_angle`
    /// (rad, f32 H), `hinge_bending` (N·m per hinge, f32 H; only when hinges differ from `bending`) and
    /// `weld` (u32 M: the solver vertex of each mesh vertex of `cloth_triangles`). `unsupported` names
    /// every feature present that an orthotropic Green-strain membrane with axis-aligned compression
    /// softening, quadratic hinge bending and lumped mass would not reproduce; `included` names those the
    /// arrays already carry.
    #[must_use]
    pub fn live_export(&self) -> (Value, Vec<u8>) {
        let solver = &self.scene.solver;
        let model = &solver.model;
        let mut arrays = LiveArrays::default();
        let xyz =
            |points: &[Vec3]| -> Vec<f64> { points.iter().flat_map(|p| [p.x, p.y, p.z]).collect() };
        arrays.floats("x", xyz(&solver.x));
        arrays.floats("v", xyz(&solver.v));
        arrays.floats("mass", model.mass.iter().copied());
        // Each element's material (its own compression factor included), deduplicated bit for bit.
        let mut materials: Vec<ftx_drape::Membrane> = Vec::new();
        let mut material_of: BTreeMap<[u64; 12], usize> = BTreeMap::new();
        let tri_material: Vec<usize> = (0..model.membranes.len())
            .map(|e| {
                let m = model.material(e);
                let mut key = [0u64; 12];
                for (slot, value) in key.iter_mut().zip(
                    m.q.iter()
                        .flatten()
                        .chain(&m.compression)
                        .chain([&m.transition]),
                ) {
                    *slot = value.to_bits();
                }
                *material_of.entry(key).or_insert_with(|| {
                    materials.push(m);
                    materials.len() - 1
                })
            })
            .collect();
        arrays.indices("tri_v", model.membranes.iter().flat_map(|e| e.v));
        arrays.floats("tri_area", model.membranes.iter().map(|e| e.area));
        arrays.floats(
            "tri_g",
            model
                .membranes
                .iter()
                .flat_map(|e| e.g.into_iter().flatten()),
        );
        arrays.indices("tri_material", tri_material);
        arrays.indices("hinge_v", model.hinges.iter().flat_map(|h| h.v));
        arrays.floats("hinge_k", model.hinges.iter().flat_map(|h| h.k));
        arrays.floats("hinge_weight", model.hinges.iter().map(|h| h.weight));
        arrays.floats(
            "hinge_rest_angle",
            model.hinges.iter().map(|h| h.rest_angle),
        );
        if model.bending_model == BendingModel::DiscreteShells {
            // ½·B·w_d·(θ − θ₀)² with θ = orient · atan2((n₁ × n₀)·ê, n₀·n₁) (Hinge::dihedral_angle)
            arrays.floats(
                "hinge_dihedral_weight",
                model.hinges.iter().map(ftx_drape::Hinge::dihedral_weight),
            );
            arrays.floats("hinge_orient", model.hinges.iter().map(|h| h.orient()));
        }
        let rigidity: Vec<f64> = (0..model.hinges.len())
            .map(|h| model.hinge_rigidity(h))
            .collect();
        let per_hinge = rigidity.iter().any(|&b| b != model.bending);
        if per_hinge {
            arrays.floats("hinge_bending", rigidity.iter().copied());
        }
        if !model.elastics.is_empty() {
            arrays.indices("elastic_v", model.elastics.iter().flat_map(|e| e.v));
            arrays.floats("elastic_rest", model.elastics.iter().map(|e| e.rest));
            arrays.floats("elastic_ea", model.elastics.iter().map(|e| e.ea));
        }
        arrays.indices("weld", self.scene.weld.iter().copied());

        let n = solver.x.len();
        let membranes = 0..model.membranes.len();
        let present = |flag: bool, name: &'static str| flag.then_some(name);
        let reported = |r: Result<bool, Refusal>| r.unwrap_or(true);
        let contact = solver.contact.as_ref();
        let unsupported: Vec<&str> = [
            present(
                membranes
                    .clone()
                    .any(|e| model.membrane_response(e).is_some()),
                "nonlinear_membrane_response",
            ),
            present(
                membranes
                    .clone()
                    .any(|e| model.coupled_knit_membrane(e).is_some()),
                "coupled_knit_membrane",
            ),
            present(
                membranes
                    .clone()
                    .any(|e| model.membrane_domain(e).is_some()),
                "fitted_strain_domain_gate",
            ),
            present(!model.panel_bending_patches().is_empty(), "panel_bending"),
            present(
                reported(solver.liquid_mass_report().map(|r| r.is_some())),
                "liquid_mass",
            ),
            present(
                reported(solver.relaxation_report().map(|r| r.is_some())),
                "membrane_relaxation",
            ),
            present(
                reported(solver.membrane_plasticity_report().map(|r| r.is_some())),
                "membrane_plasticity",
            ),
            present(
                reported(solver.bending_plasticity_report().map(|r| r.is_some())),
                "bending_plasticity",
            ),
            present(
                reported(solver.knit_hysteresis_report().map(|r| r.is_some())),
                "knit_hysteresis",
            ),
            present(!solver.damping.is_default(), "damping"),
            present(
                solver.integrator != TimeIntegrator::ImplicitEuler,
                "generalized_alpha_integrator",
            ),
            present(solver.free_dofs() != 3 * n, "fixed_dofs"),
            present(
                contact.is_some_and(|c| c.self_contact_params().is_some()),
                "ipc_self_contact",
            ),
            present(
                contact.is_some_and(|c| c.adaptive_barrier().is_some()),
                "adaptive_barrier",
            ),
            present(
                contact.is_some_and(|c| c.stick_slip().is_some()),
                "stick_slip_friction",
            ),
            present(
                contact.is_some_and(|c| c.self_stick_slip().is_some()),
                "self_stick_slip_friction",
            ),
            present(
                contact.is_some_and(ftx_drape::Contact::has_surface_materials),
                "surface_materials",
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        let included: Vec<&str> = [
            present(materials.len() > 1, "per_element_materials"),
            present(per_hinge, "per_hinge_bending"),
            present(!model.elastics.is_empty(), "elastic_segments"),
            // described by `compression_model`, `bending_model` and the hinge_dihedral_weight /
            // hinge_orient / hinge_rest_angle arrays
            present(
                model.compression_model != CompressionModel::AxisAligned,
                "principal_compression",
            ),
            present(
                model.bending_model != BendingModel::Quadratic,
                "discrete_shells_bending",
            ),
            present(
                model.hinges.iter().any(|h| h.rest_angle != 0.0),
                "hinge_rest_angles",
            ),
            present(
                self.scene.construction_field.is_some(),
                "construction_mechanics",
            ),
            present(
                reported(model.attached_mass_report().map(|r| r.is_some())),
                "attached_mass",
            ),
        ]
        .into_iter()
        .flatten()
        .collect();
        let contact_doc = contact.map(|c| {
            let p = c.params;
            json!({
                "body_offset_m": p.thickness,
                "target_body_offset_m": self.scene.target_thickness,
                "dhat_m": p.dhat,
                "kappa_n_m": p.kappa,
                "friction": p.mu,
                "friction_eps_v_m_s": p.eps_v,
                "self_contact": c.self_contact_params().is_some(),
                "self": c.self_contact_params().map(|s| json!({"thickness_m": s.thickness, "dhat_m": s.dhat,
                    "kappa_n_m": s.kappa, "friction": s.mu})),
                "body_vertices": c.body.vertices.len(),
                "body_triangles": c.body.triangles.len(),
            })
        });
        let mut counts = serde_json::Map::new();
        counts.insert("vertices".into(), json!(n));
        counts.insert("triangles".into(), json!(model.membranes.len()));
        counts.insert("hinges".into(), json!(model.hinges.len()));
        if !model.elastics.is_empty() {
            counts.insert("elastics".into(), json!(model.elastics.len()));
        }
        counts.insert("materials".into(), json!(materials.len()));
        counts.insert("mesh_vertices".into(), json!(self.scene.weld.len()));
        let header = json!({
            "schema": LIVE_GARMENT_SCHEMA,
            "note": "The session's cloth model as the production solver uses it (ftx_drape::cloth::ClothModel), solver vertices, SI units, z up, the wearer facing -y. Membrane: f_c = sum_a x[tri_v[a]] * tri_g[a][c]; Green strain E = (f1.f1-1, f2.f2-1)/2, gamma = f1.f2; energy area * 1/2 E'^T Q E' with E' the compression softening of E: axis-aligned, or of the principal strains when compression_model is principal (MembraneElement::local_with_model). Hinge: 1/2 * B * weight * |sum_i k_i x_i|^2 (Hinge::local), or with bending_model discrete_shells 1/2 * B * hinge_dihedral_weight * (theta - hinge_rest_angle)^2 with theta = hinge_orient * atan2((n1 x n0).e/|e|, n0.n1), e = x1-x0, n0 = e x (x2-x0), n1 = (x3-x0) x e (Hinge::dihedral_local). Elastic segments (when present): tension-only (elastic_ea/elastic_rest) * g(l - elastic_rest) with C^2 onset delta = 1e-4 m (ElasticSegment::local). Gradients are the elastic part only; inertia, gravity and contact are the solver's.",
            "counts": counts,
            "materials": materials.iter().map(|m| json!({"q": m.q, "compression": m.compression, "transition": m.transition})).collect::<Vec<_>>(),
            "bending": model.bending,
            "bending_model": model.bending_model,
            "compression_model": model.compression_model,
            "contact": contact_doc,
            "gravity": [solver.gravity.x, solver.gravity.y, solver.gravity.z],
            "time_step_s": {"motion": self.motion.max_step_s, "drape": DrapeOptions::default().step},
            "newton_tolerance_m_s": solver.tol,
            "unsupported": unsupported,
            "included": included,
            "arrays": arrays.directory,
        });
        (header, arrays.bytes)
    }

    /// The gradient of the membrane, hinge and elastic-segment energies alone (no inertia, gravity or
    /// contact) at solver positions `x` (xyz per solver vertex, m): N per coordinate, by the production
    /// element functions with the solver's material for each element, for checking a GPU port against.
    ///
    /// # Errors
    /// A length other than three numbers per solver vertex, or a non-finite position.
    pub fn live_elastic_gradient(&self, x: &[f32]) -> Result<Vec<f64>, String> {
        let n = self.scene.solver.x.len();
        if x.len() != 3 * n {
            return Err(format!(
                "the cloth has {n} solver vertices: {} numbers, not {}",
                3 * n,
                x.len()
            ));
        }
        Ok(elastic_gradient(
            &self.scene.solver.model,
            &points_f32(x, "the cloth positions")?,
        ))
    }

    /// Certifies a pose the page reached by itself (`ftx-live-certify/1`): on a copy of this session's
    /// solver, the body's collision surface moves to `collision_xyz` (the session's collision vertices, in
    /// order) and the cloth to `cloth_xyz` (solver vertices, at rest). The body must pass the moving-body
    /// step's surface audit and the cloth the checks a drape's start passes (no cloth inside the body's offset
    /// surface, no crossing, cloth–cloth contact clear when the session simulates it); otherwise the answer
    /// is `admitted: false` with the refusal and the offending cloth vertices. With `repair` ([`RepairSettings`])
    /// a refused cloth is first relaxed on the copy, and admitted only if it then passes the same checks having
    /// moved no vertex further than allowed; the answer's `repaired` says how far it moved (else `repair` says
    /// why it still refuses). An admitted state is settled
    /// by the production solver's dynamic steps with the body standing still, until `quiet_steps`
    /// consecutive converged steps move no vertex faster than `settle_speed_m_s`, or `max_steps`. The
    /// session itself is unchanged. `clock` returns seconds (any origin).
    ///
    /// No claim: a settled answer is a cloth state the solver accepts on the synthetic body in that pose,
    /// not a fit.
    ///
    /// # Errors
    /// Settings out of range, NeDO without loaded weights, a session without body contact, array lengths
    /// other than the session's vertex counts, or a non-finite number.
    pub fn certify(
        &self,
        collision_xyz: &[f32],
        cloth_xyz: &[f32],
        settings: CertifySettings,
        clock: impl Fn() -> f64,
    ) -> Result<Value, String> {
        let started = clock();
        let CertifySettings {
            fallback_self_contact_mm,
            step_s,
            max_steps,
            settle_speed_m_s,
            quiet_steps,
            newton_strategy,
            repair,
        } = settings;
        if fallback_self_contact_mm.is_some_and(|mm| !(mm > 0.0 && mm <= 100.0 && mm * 1e-3 > 0.0))
        {
            return Err("fallback_self_contact_mm must be positive and at most 100 mm".into());
        }
        if !step_s.is_finite() || !(1e-4..=0.1).contains(&step_s) {
            return Err("the settling step must lie between 0.0001 and 0.1 s".into());
        }
        if !(1..=MAX_OPENING_STEPS).contains(&max_steps) || !(1..=max_steps).contains(&quiet_steps)
        {
            return Err(format!(
                "settling takes 1 to {MAX_OPENING_STEPS} steps, and 1 to max_steps quiet ones"
            ));
        }
        if !settle_speed_m_s.is_finite() || settle_speed_m_s <= 0.0 {
            return Err("the settling speed must be finite and positive".into());
        }
        if let Some(r) = repair
            && (!(r.max_displacement_m > 0.0 && r.max_displacement_m <= 0.1)
                || r.clearance_m.is_some_and(|c| !(c > 0.0 && c <= 0.1)))
        {
            return Err(
                "the repair's max_displacement_m and clearance_m must lie above 0 and at most 0.1 m".into(),
            );
        }
        newton_strategy
            .validate()
            .map_err(|refusal| refusal.to_string())?;
        if !strategy_within_budget(newton_strategy) {
            return Err("configured newton_strategy exceeds the browser solver work budget".into());
        }
        let mut solver = self.scene.solver.clone();
        if matches!(newton_strategy, NewtonStrategy::Nedo { .. }) && solver.nedo_weights().is_none()
        {
            return Err("certify with NeDO needs the session's NeDO weights loaded".into());
        }
        let n = solver.x.len();
        let contact = solver
            .contact
            .as_mut()
            .ok_or("certify needs a session with body contact")?;
        let body_count = contact.body.vertices.len();
        if collision_xyz.len() != 3 * body_count {
            return Err(format!(
                "the body has {body_count} collision vertices: {} numbers, not {}",
                3 * body_count,
                collision_xyz.len()
            ));
        }
        if cloth_xyz.len() != 3 * n {
            return Err(format!(
                "the cloth has {n} solver vertices: {} numbers, not {}",
                3 * n,
                cloth_xyz.len()
            ));
        }
        let body = points_f32(collision_xyz, "the body positions")?;
        let cloth = points_f32(cloth_xyz, "the cloth positions")?;
        let refused = |check: &str, refusal: &Refusal, offending: Vec<usize>, counts: Value| {
            json!({
                "schema": LIVE_CERTIFY_SCHEMA,
                "admitted": false,
                "settled": false,
                "refusal": {"check": check, "code": refusal.code, "message": refusal.message},
                "offending_vertices": offending,
                "counts": counts,
                "seconds": clock() - started,
            })
        };
        // The body: the moving-body step's audit of a target surface, then the refit it moves the body by.
        let budget = MotionOptions::default().max_pairs;
        if let Err(refusal) =
            ftx_drape::collider::audit_surface(&body, &contact.body.triangles, budget)
        {
            return Ok(refused("body_surface", &refusal, Vec::new(), json!({})));
        }
        if let Err(refusal) = contact.body.refit_vertices(body) {
            return Ok(refused("body_surface", &refusal, Vec::new(), json!({})));
        }
        // The cloth: the checks `Solver::with_contact` admits a drape's start by; with `repair`, a refused
        // state is first relaxed on the copy (bounded) and admitted only if it then passes them.
        let contact = solver.contact.as_ref().ok_or("contact")?;
        let mut repaired = Value::Null;
        let mut cloth = cloth;
        if let Some((check, refusal)) = admission_refusal(contact, &cloth) {
            let (mut offending, counts) = offending_vertices(contact, &cloth);
            // A cloth–cloth crossing is refused as "cloth triangles A and B intersect ..."; list their corners.
            if let Some(rest) = refusal.message.strip_prefix("cloth triangles ") {
                let mut words = rest.split_whitespace();
                if let (Some(a), Some("and"), Some(b)) = (words.next(), words.next(), words.next())
                {
                    for t in [a, b].into_iter().filter_map(|t| t.parse::<usize>().ok()) {
                        offending.extend(contact.cloth.triangles.get(t).into_iter().flatten());
                    }
                    offending.sort_unstable();
                    offending.dedup();
                }
            }
            let Some(RepairSettings {
                max_displacement_m,
                clearance_m,
            }) = repair
            else {
                return Ok(refused(check, &refusal, offending, counts));
            };
            let clearance = clearance_m.unwrap_or(contact.params.thickness + REPAIR_MARGIN_M);
            let outcome =
                match repair_state(&self.scene, contact, &cloth, clearance, max_displacement_m) {
                    Ok(outcome) => outcome,
                    // The relaxation itself refused (exhausted candidate budget, degenerate geometry).
                    Err(why) => {
                        let mut answer = refused(check, &refusal, offending, counts);
                        answer["repair"] = json!({"refused": {"check": "repair_relaxation",
                            "code": why.code, "message": why.message}, "attempt": null});
                        return Ok(answer);
                    }
                };
            let displacement: Vec<f64> = outcome
                .cloth
                .iter()
                .zip(&cloth)
                .map(|(p, q)| (*p - *q).norm())
                .collect();
            let summary = json!({
                "vertices": displacement.iter().filter(|&&d| d > 0.0).count(),
                "vertices_over_0_1_mm": displacement.iter().filter(|&&d| d > 1e-4).count(),
                "max_displacement_m": displacement.iter().copied().fold(0.0, f64::max),
                "rms_displacement_m": (displacement.iter().map(|d| d * d).sum::<f64>() / displacement.len().max(1) as f64).sqrt(),
                "rounds": outcome.rounds,
                "clearance_m": clearance,
                "max_allowed_m": max_displacement_m,
            });
            if let Some((still, why)) = outcome.refusal {
                let mut answer = refused(check, &refusal, offending, counts);
                answer["repair"] = json!({"refused": {"check": still, "code": why.code, "message": why.message}, "attempt": summary});
                return Ok(answer);
            }
            repaired = summary;
            cloth = outcome.cloth;
        }
        let existing = contact.self_contact_params();
        solver.x = cloth;
        // Resume must match the recorded contact state. Only now do we have the actual
        // pose from which to derive one-ring crease offsets and rebuild the Newton pattern.
        if existing.is_none()
            && let Some(mm) = fallback_self_contact_mm
        {
            let params = ftx_drape::contact::ContactParams {
                thickness: mm * 1e-3,
                ..DrapeOptions::default().contact
            };
            solver = match solver.with_self_contact(params) {
                Ok(solver) => solver,
                Err(why) => return Ok(refused("self_contact", &why, Vec::new(), json!({}))),
            };
        }
        solver.v.fill(Vec3::ZERO);
        solver.reset_acceleration();
        solver.newton_strategy = newton_strategy;
        let (mut steps, mut newton_iterations, mut unconverged, mut quiet) = (0, 0, 0, 0);
        let mut last: Option<ftx_drape::SolveReport> = None;
        let mut max_speed_m_s = 0.0_f64;
        let mut solver_refusal = None;
        while steps < max_steps && quiet < quiet_steps {
            if let Some(c) = solver.contact.as_mut() {
                c.adapt_barrier_stiffness(&solver.x);
            }
            match solver.step(step_s) {
                Ok(report) => {
                    steps += 1;
                    newton_iterations += report.iterations;
                    unconverged += usize::from(!report.converged);
                    max_speed_m_s = solver.v.iter().map(|v| v.norm()).fold(0.0, f64::max);
                    if solver.v.iter().any(|v| !v.is_finite()) {
                        solver_refusal = Some(Refusal::new(
                            ftx_core::RefusalCode::NonFinite,
                            "the cloth velocity became non-finite while settling",
                        ));
                        break;
                    }
                    quiet = if report.converged && max_speed_m_s <= settle_speed_m_s {
                        quiet + 1
                    } else {
                        0
                    };
                    last = Some(report);
                }
                Err(refusal) => {
                    solver_refusal = Some(refusal);
                    break;
                }
            }
        }
        // The GPU consumes these rounded coordinates. Do not approve an f64 endpoint
        // whose displayed copy closes a gap or crosses a layer.
        let output: Vec<f32> = flat(&solver.x).collect();
        let contact = solver.contact.as_ref().ok_or("contact")?;
        if solver_refusal.is_none() && contact.self_contact_params().is_some() {
            let rounded = points_f32(&output, "the settled cloth")?;
            if let Some((check, why)) = admission_refusal(contact, &rounded) {
                let (offending, counts) = offending_vertices(contact, &rounded);
                return Ok(refused(check, &why, offending, counts));
            }
        }
        let settled = quiet >= quiet_steps && solver_refusal.is_none();
        let mut flags = Vec::new();
        if solver_refusal.is_some() {
            flags.push("solver_refused");
        } else if !settled {
            flags.push("step_limit");
        }
        if unconverged > 0 {
            flags.push("unconverged_steps");
        }
        Ok(json!({
            "schema": LIVE_CERTIFY_SCHEMA,
            "admitted": true,
            "settled": settled,
            "cloth": output,
            "self_contact_mm": contact.self_contact_params().map(|p| p.thickness * 1000.0),
            "residual_n": last.map(|r| r.residual),
            "correction_m_s": last.map(|r| r.last_step / step_s),
            "tolerance_m_s": solver.tol,
            "converged": last.is_some_and(|r| r.converged),
            "steps": steps,
            "newton_iterations": newton_iterations,
            "unconverged_steps": unconverged,
            "max_speed_m_s": max_speed_m_s,
            "settle_speed_m_s": settle_speed_m_s,
            "time_step_s": step_s,
            "flags": flags,
            "refusal": solver_refusal.map(|r| json!({"code": r.code, "message": r.message})),
            "seconds": clock() - started,
            "repaired": repaired,
            "no_claim": if repaired.is_null() {
                "a state the production solver settles on the synthetic body in this pose; not a fit"
            } else {
                "the repair moved the live state before settling (see repaired); a state the production solver settles on the synthetic body in this pose; not a fit"
            },
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ftx_core::det;

    const PATTERN: &str =
        include_str!("../../../tests/fixtures/materials/synthetic-scenario-pattern.json");
    const RING: usize = 16;

    // A cylinder of radius 30 mm for a body. Its "left arm" is the whole cylinder, carried `shift_m` along x
    // between the two sampled angles; the "right arm" moves nothing.
    fn baked(shift_m: f64) -> (String, Vec<u8>) {
        let mut vertices = Vec::new();
        for z in [-0.02, 0.12] {
            for i in 0..RING {
                let (s, c) = det::sin_cos(i as f64 * std::f64::consts::TAU / RING as f64);
                vertices.push([0.03 * c, 0.03 * s, z]);
            }
        }
        let mut triangles = Vec::new();
        for i in 0..RING {
            let j = (i + 1) % RING;
            triangles.extend([i, j, j + RING, i, j + RING, i + RING]);
        }
        let mut data = Vec::new();
        let mut arrays = serde_json::Map::new();
        let mut put_floats = |name: &str, values: &[f64], data: &mut Vec<u8>| {
            arrays.insert(
                name.into(),
                json!({"dtype": "f32", "offset": data.len(), "count": values.len()}),
            );
            for &v in values {
                data.extend((v as f32).to_le_bytes());
            }
        };
        let xyz: Vec<f64> = vertices.iter().flatten().copied().collect();
        // Two samples: no displacement at the base angle, then the shift.
        let mut left = vec![0.0; 3 * 2 * RING];
        left.extend((0..2 * RING).flat_map(|_| [shift_m, 0.0, 0.0]));
        for stem in ["collision", "display"] {
            put_floats(&format!("{stem}_vertices"), &xyz, &mut data);
            put_floats(&format!("left_{stem}_offsets"), &left, &mut data);
            put_floats(&format!("right_{stem}_offsets"), &[], &mut data);
        }
        put_floats("radius_torso", &[30.0; 400], &mut data);
        let mut put_indices = |name: &str, values: &[usize], data: &mut Vec<u8>| {
            arrays.insert(
                name.into(),
                json!({"dtype": "u32", "offset": data.len(), "count": values.len()}),
            );
            for &v in values {
                data.extend((v as u32).to_le_bytes());
            }
        };
        let moved: Vec<usize> = (0..2 * RING).collect();
        for stem in ["collision", "display"] {
            put_indices(&format!("{stem}_triangles"), &triangles, &mut data);
            put_indices(&format!("left_{stem}_indices"), &moved, &mut data);
            put_indices(&format!("right_{stem}_indices"), &[], &mut data);
        }
        let header = json!({
            "schema": SCHEMA, "base_arm_deg": 35.0, "arm_angles_deg": [35.0, 45.0], "radius_h0_mm": -200.0,
            "frames": {"torso": {"origin": [0, 0, 0], "up": [0, 0, 1], "front": [0, -1, 0], "lat": [1, 0, 0]}},
            "landmarks": {"torso": {"waist": 20.0}},
            "arrays": arrays,
        });
        (header.to_string(), data)
    }

    // The band is sewn round the cylinder with no gravity phase, and gravity is then switched off: nothing
    // holds a loose band up on a bare cylinder, and the test is about the body pushing the cloth.
    fn session(shift_m: f64) -> Session {
        let (header, data) = baked(shift_m);
        let body = PosableBody::parse(&header, &data).unwrap();
        let pattern: Value = serde_json::from_str(PATTERN).unwrap();
        let settings = SessionSettings {
            sew_steps: 24,
            drape_steps: 0,
            ..SessionSettings::default()
        };
        let mut session = Session::start(body, &pattern, &json!({}), settings, |_| {}).unwrap();
        session.scene.solver.gravity = Vec3::ZERO;
        session
    }

    // An L-shaped sampled path: the cylinder first pushes right, then moves forward. A direct
    // endpoint chord misses the intermediate 15 mm excursion and cannot describe the same cloth.
    fn turning_session() -> Session {
        let mut session = session(0.015);
        session.body.angles = vec![35.0, 40.0, 45.0];
        for surface in [&mut session.body.collision, &mut session.body.display] {
            surface
                .left
                .offsets
                .push(vec![Vec3::new(0.0, 0.015, 0.0); 2 * RING]);
            surface.right.offsets.push(Vec::new());
        }
        session.motion.max_step_s = 0.025;
        session
    }

    #[test]
    fn motion_partitions_both_arms_at_every_crossed_sample_in_either_direction() {
        let (header, data) = baked(0.0);
        let mut body = PosableBody::parse(&header, &data).unwrap();
        body.angles = vec![0.0, 10.0, 20.0, 30.0];
        assert_eq!(
            body.motion_fractions([0.0, 30.0], [30.0, 10.0]),
            vec![1.0 / 3.0, 0.5, 2.0 / 3.0, 1.0]
        );
        assert_eq!(
            body.motion_fractions([30.0, 30.0], [0.0, 0.0]),
            vec![1.0 / 3.0, 2.0 / 3.0, 1.0],
            "shared crossings do not create zero-duration segments"
        );
        assert_eq!(body.motion_fractions([10.0, 20.0], [20.0, 10.0]), vec![1.0]);
        assert_eq!(body.motion_fractions([15.0, 15.0], [15.0, 15.0]), vec![1.0]);

        // Mirror-symmetric two-arm moves whose raw crossing fractions differ by 1 ULP in f64
        // must collapse onto a single crossing instead of leaving a 1e-16 sliver segment.
        let left_raw = (45.0_f64 - 35.1) / (65.1 - 35.1);
        let right_raw = (55.0_f64 - 64.9) / (34.9 - 64.9);
        assert_ne!(left_raw, right_raw);
        body.angles = vec![30.0, 45.0, 55.0, 70.0];
        let symmetric = body.motion_fractions([35.1, 64.9], [65.1, 34.9]);
        assert_eq!(symmetric.len(), 3);
        assert!((symmetric[0] - 0.33).abs() < 1e-12);
        assert!((symmetric[1] - 0.663_333_333_333_333_3).abs() < 1e-12);
        assert_eq!(symmetric[2], 1.0);

        // Near-start and near-endpoint crossings within 1e-6 coalesce without hiding real knots.
        body.angles = vec![35.0, 40.0, 45.0];
        assert_eq!(
            body.motion_fractions([35.0, 35.0], [40.000_000_1, 35.0]),
            vec![1.0]
        );
        assert_eq!(
            body.motion_fractions([39.999_999_99, 35.0], [45.0, 35.0]),
            vec![1.0]
        );
        assert_eq!(
            body.motion_fractions([35.0, 35.0], [40.000_1, 35.0]).len(),
            2
        );
    }

    #[test]
    fn near_knot_and_symmetric_two_arm_moves_advance_without_spurious_time_refusals() {
        // Near-endpoint crossing: previously failed with indistinguishable f32 replay times.
        let mut near_end = turning_session();
        near_end.carry_m = Some(0.03);
        near_end.advance(40.000_000_1, 35.0, 0.25).unwrap();
        assert_eq!(near_end.arms(), [40.000_000_1, 35.0]);

        // Near-start crossing: previously failed with a sub-1e-9 s initial segment duration.
        let mut near_start = turning_session();
        near_start.carry_m = Some(0.03);
        near_start.advance(39.999_999_99, 35.0, 0.125).unwrap();
        near_start.advance(45.0, 35.0, 0.125).unwrap();
        assert_eq!(near_start.arms(), [45.0, 35.0]);

        // Mirror-symmetric two-arm crossing with 1-ULP raw fraction separation: previously failed
        // with a 2.77e-17 s segment between left and right crossings.
        let mut symmetric = session(0.0);
        symmetric.body.angles = vec![30.0, 45.0, 55.0, 70.0];
        for surface in [&mut symmetric.body.collision, &mut symmetric.body.display] {
            for _ in 0..2 {
                surface.left.offsets.push(vec![Vec3::ZERO; 2 * RING]);
                surface.right.offsets.push(Vec::new());
            }
        }
        symmetric.motion.max_step_s = 0.05;
        symmetric.arms = [35.1, 64.9];
        let samples = symmetric.advance(65.1, 34.9, 0.25).unwrap();
        let stride = 1 + symmetric.cloth().len();
        let times: Vec<f32> = samples.chunks_exact(stride).map(|s| s[0]).collect();
        assert!(times.windows(2).all(|pair| pair[0] < pair[1]));
        assert_eq!(times.last(), Some(&0.25));
        assert_eq!(
            symmetric.last_move()["body_sample_times_s"]
                .as_array()
                .map(Vec::len),
            Some(3)
        );
        assert_eq!(symmetric.arms(), [65.1, 34.9]);
    }

    #[test]
    fn a_sampled_move_checks_the_rendered_path_and_matches_separate_checked_segments() {
        for (carry, tolerance) in [(None, None), (Some(0.03), None), (Some(0.03), Some(5e-3))] {
            let mut session = turning_session();
            session.carry_m = carry;
            session.motion.intermediate_tol = tolerance;
            let original = session.scene.solver.clone();
            let fractions = session.body.motion_fractions(session.arms, [45.0, 35.0]);
            let (expected, report) = session
                .advance_sampled([45.0, 35.0], &[], 0.25, &fractions)
                .unwrap();
            assert!(report.samples.iter().any(|sample| sample.time_s == 0.125));
            for sample in &report.samples {
                let displayed = session
                    .body
                    .collision_at(35.0 + 10.0 * sample.time_s / 0.25, 35.0);
                assert!(
                    sample
                        .body
                        .iter()
                        .zip(displayed)
                        .all(|(a, b)| (*a - b).norm() < 1e-14)
                );
            }
            let mut independent = original.clone();
            let mut trials = 0;
            let mut samples = 0;
            let count = original.x.len() + session.body.collision.base.len();
            for angle in [40.0, 45.0] {
                let target = session.body.collision_at(angle, 35.0);
                let options = MotionOptions {
                    max_trials: session.motion.max_trials - trials,
                    max_sample_vertices: session.motion.max_sample_vertices - samples * count,
                    ..session.motion
                };
                independent.tol = if angle == 40.0 {
                    tolerance.unwrap_or(original.tol)
                } else {
                    original.tol
                };
                let segment = match carry {
                    Some(radius) => {
                        advance_body_carried(&mut independent, &target, 0.125, options, radius)
                    }
                    None => advance_body(&mut independent, &target, 0.125, options),
                }
                .unwrap();
                independent.tol = original.tol;
                trials += segment.trials;
                samples += segment.samples.len();
            }
            assert_eq!(format!("{expected:?}"), format!("{independent:?}"));
            assert_eq!(report.trials, trials);
            assert_eq!(report.samples.len(), samples);
            let actual = session.advance(45.0, 35.0, 0.25).unwrap();
            let stride = 1 + session.cloth().len();
            let times: Vec<f32> = actual
                .chunks_exact(stride)
                .map(|sample| sample[0])
                .collect();
            assert_eq!(
                times,
                report
                    .samples
                    .iter()
                    .map(|sample| sample.time_s as f32)
                    .collect::<Vec<_>>()
            );
            assert!(times.windows(2).all(|pair| pair[0] < pair[1]));
            assert_eq!(times.last(), Some(&0.25));
            assert_eq!(
                session.last_move()["body_sample_times_s"],
                json!([0.125, 0.25])
            );
            assert_eq!(session.last_move()["trials"], json!(trials));
            assert_eq!(
                session.last_move()["max_speed_m_s"],
                json!(
                    report
                        .samples
                        .iter()
                        .map(|s| s.max_speed_m_s)
                        .collect::<Vec<_>>()
                )
            );
            assert_eq!(
                format!("{:?}", session.scene.solver),
                format!("{independent:?}")
            );
            assert_eq!(session.arms(), [45.0, 35.0]);
            assert_eq!(
                &actual[actual.len() - stride + 1..],
                session.cloth().as_slice()
            );
        }
    }

    #[test]
    fn late_sampled_move_budget_failures_restore_the_entire_session_and_can_be_replayed() {
        let mut session = turning_session();
        session.carry_m = Some(0.03);
        session.advance(35.0, 35.0, 0.01).unwrap();
        let original = session.scene.solver.clone();
        let before_receipt = session.last_move().clone();
        let before_replay = session.replay().to_vec();
        let before_summary = session.summary().clone();
        let original_options = session.motion;
        let count = original.x.len() + session.body.collision.base.len();
        let mut first = original.clone();
        let first_report = advance_body_carried(
            &mut first,
            &session.body.collision_at(40.0, 35.0),
            0.125,
            session.motion,
            0.03,
        )
        .unwrap();
        assert!(first_report.samples.len() > 1 && first_report.trials > 1);
        for trial_budget in [true, false] {
            session.motion = if trial_budget {
                MotionOptions {
                    max_trials: first_report.trials + 1,
                    ..original_options
                }
            } else {
                MotionOptions {
                    max_sample_vertices: (first_report.samples.len() + 1) * count,
                    ..original_options
                }
            };
            let error = session.advance(45.0, 35.0, 0.25).unwrap_err();
            assert!(
                error.contains(if trial_budget {
                    "trial budget"
                } else {
                    "sample budget"
                }),
                "{error}"
            );
            assert_eq!(
                format!("{:?}", session.scene.solver),
                format!("{original:?}")
            );
            assert_eq!(session.arms(), [35.0, 35.0]);
            assert_eq!(session.last_move(), &before_receipt);
            assert_eq!(session.replay(), before_replay);
            assert_eq!(session.summary(), &before_summary);
        }
        session.motion = original_options;
        let fractions = session.body.motion_fractions(session.arms, [45.0, 35.0]);
        let (expected, _) = session
            .advance_sampled([45.0, 35.0], &[], 0.25, &fractions)
            .unwrap();
        session.advance(45.0, 35.0, 0.25).unwrap();
        assert_eq!(
            format!("{:?}", session.scene.solver),
            format!("{expected:?}")
        );
    }

    #[test]
    fn a_baked_body_interpolates_each_arm_between_its_samples_and_refuses_bad_data() {
        let (header, data) = baked(0.004);
        let body = PosableBody::parse(&header, &data).unwrap();
        assert_eq!(body.arm_range(), (35.0, 45.0));
        let base = body.collision_at(35.0, 35.0);
        let half = body.collision_at(40.0, 35.0);
        let full = body.collision_at(90.0, 35.0); // clamped to the last sample
        assert!((half[RING].x - base[RING].x - 0.002).abs() < 1e-7);
        assert!((full[RING].x - base[RING].x - 0.004).abs() < 1e-7);
        assert!((full[0].y - base[0].y).abs() < 1e-12 && (full[0].z - base[0].z).abs() < 1e-12);
        assert_eq!(
            body.collision_at(35.0, 45.0),
            base,
            "the right arm moves nothing here"
        );
        assert_eq!(
            body.display_at(40.0, 35.0),
            half,
            "both surfaces are baked alike here"
        );
        assert_eq!(
            body.display_at(f64::NAN, 35.0),
            base,
            "a non-finite display angle falls back to the base pose instead of NaN vertices"
        );
        assert_eq!(body.section_radius("torso", 20.4), 30.0);
        assert_eq!(body.section_radius("torso", 5000.0), 0.0);
        assert_eq!(body.section_radius("arm_R", 20.0), 0.0);
        assert_eq!(body.landmark_h("torso", "waist"), Some(20.0));
        assert_eq!(body.landmark_h("torso", "knee"), None);

        assert!(
            PosableBody::parse(&header, &data[..data.len() - 8]).is_err(),
            "truncated data"
        );
        let other = header.replace(SCHEMA, "ftx-posable-body/2");
        assert!(
            PosableBody::parse(&other, &data)
                .unwrap_err()
                .contains("schema")
        );
        let unordered = header.replace("[35.0,45.0]", "[45.0,35.0]");
        assert!(
            PosableBody::parse(&unordered, &data)
                .unwrap_err()
                .contains("arm angles")
        );
    }

    #[test]
    fn a_drape_can_start_with_the_arms_at_any_sampled_pose_that_has_its_frames() {
        let (header, data) = baked(0.004);
        let pattern: Value = serde_json::from_str(PATTERN).unwrap();
        let settings = SessionSettings {
            sew_steps: 24,
            drape_steps: 0,
            ..SessionSettings::default()
        };
        let start = |header: &str, left: f64| {
            let body = PosableBody::parse(header, &data).unwrap();
            Session::start_posed(body, &pattern, &json!({}), settings, left, 35.0, |_| {})
        };
        // Without baked arm frames only the base pose can start, and only sampled angles ever can.
        assert!(
            start(&header, 45.0)
                .err()
                .unwrap()
                .contains("no baked arm_L frames")
        );
        assert!(
            start(&header, 40.0)
                .err()
                .unwrap()
                .contains("sampled angle")
        );

        // With them, a drape starts on the body posed at the sample: here the cylinder carried 4 mm.
        let mut doc: Value = serde_json::from_str(&header).unwrap();
        let frame = |x: f64| {
            json!({"origin": [x, 0, 0], "up": [0, 0, 1], "front": [0, -1, 0], "lat": [1, 0, 0],
                   "landmarks": {"shoulder_tip": 100.0}})
        };
        doc["arm_frames"] =
            json!({"arm_L": [frame(0.0), frame(4.0)], "arm_R": [frame(0.0), frame(0.0)]});
        let posed = start(&doc.to_string(), 45.0).unwrap();
        assert_eq!(posed.arms(), [45.0, 35.0]);
        assert_eq!(posed.summary()["arms_deg"], json!([45.0, 35.0]));
        assert_eq!(posed.summary()["arm_angles_deg"], json!([35.0, 45.0]));
        let shifted = PosableBody::parse(&doc.to_string(), &data)
            .unwrap()
            .display_at(45.0, 35.0);
        let shown: Vec<f32> = shifted
            .iter()
            .flat_map(|p| [p.x as f32, p.y as f32, p.z as f32])
            .collect();
        assert_eq!(posed.display(45.0, 35.0), shown);
        let inradius = 0.03 * det::cos(std::f64::consts::PI / RING as f64);
        assert!(
            posed
                .cloth()
                .as_chunks::<3>()
                .0
                .iter()
                .all(|p| (f64::from(p[0]) - 0.004).hypot(f64::from(p[1])) > inradius),
            "the band was sewn round the carried cylinder"
        );
        // A frame list that does not match the samples is refused.
        doc["arm_frames"]["arm_L"] = json!([frame(0.0)]);
        assert!(
            PosableBody::parse(&doc.to_string(), &data)
                .unwrap_err()
                .contains("one per sampled angle")
        );
    }

    #[test]
    fn a_pose_channel_moves_its_vertices_between_samples_and_a_move_carries_the_cloth_with_it() {
        // `baked(0.0)` with a pose channel `push`, sampled at 0 (rest) and 10, that moves the whole cylinder 20 mm
        // along +y: as a bend or turn moves the trunk with the arms at the base angle.
        let (header, mut data) = baked(0.0);
        let mut header: Value = serde_json::from_str(&header).unwrap();
        let n = 2 * RING;
        for stem in ["collision", "display"] {
            let at = data.len();
            for v in 0..n {
                data.extend((v as u32).to_le_bytes());
            }
            header["arrays"][format!("channel_push_{stem}_indices")] =
                json!({"dtype": "u32", "offset": at, "count": n});
            let at = data.len();
            for sample in 0..2 {
                for _ in 0..n {
                    for c in [0.0_f32, if sample == 1 { 0.02 } else { 0.0 }, 0.0] {
                        data.extend(c.to_le_bytes());
                    }
                }
            }
            header["arrays"][format!("channel_push_{stem}_offsets")] =
                json!({"dtype": "f32", "offset": at, "count": 6 * n});
        }
        header["channels"] = json!([{"name": "push", "values": [0.0, 10.0], "base": 0.0}]);
        let body = PosableBody::parse(&header.to_string(), &data).unwrap();
        assert_eq!(body.channel_bases(), vec![0.0]);
        let rest = body.collision_at(35.0, 35.0);
        // The rest value adds nothing: exactly the arm-only surface, at any arm pose.
        assert_eq!(
            body.collision_at_pose(45.0, 35.0, &[0.0]),
            body.collision_at(45.0, 35.0)
        );
        for (value, shift) in [(5.0, 0.01), (10.0, 0.02), (25.0, 0.02)] {
            for (a, b) in rest
                .iter()
                .zip(&body.collision_at_pose(35.0, 35.0, &[value]))
            {
                assert!(
                    (b.y - a.y - shift).abs() < 1e-6 && (b.x - a.x).abs() < 1e-12,
                    "{value}: {a:?} -> {b:?}"
                );
            }
        }
        // A bad channel is refused when the body is read.
        let mut bad = header.clone();
        bad["channels"] = json!([{"name": "push", "values": [10.0, 0.0], "base": 0.0}]);
        assert!(PosableBody::parse(&bad.to_string(), &data).is_err());

        let pattern: Value = serde_json::from_str(PATTERN).unwrap();
        let settings = SessionSettings {
            sew_steps: 24,
            drape_steps: 0,
            ..SessionSettings::default()
        };
        let mut session = Session::start(body, &pattern, &json!({}), settings, |_| {}).unwrap();
        session.scene.solver.gravity = Vec3::ZERO;
        assert_eq!(
            session.summary()["channels"],
            json!([{"name": "push", "values": [0.0, 10.0], "base": 0.0}])
        );
        assert_eq!(session.extra(), &[0.0]);
        let before = session.cloth();
        // Refused requests leave the session exactly where it was.
        assert!(session.advance_pose(35.0, 35.0, &[], 0.1).is_err());
        assert!(session.advance_pose(35.0, 35.0, &[f64::NAN], 0.1).is_err());
        assert_eq!(session.cloth(), before);
        session.advance_pose(35.0, 35.0, &[10.0], 0.25).unwrap();
        assert_eq!(session.extra(), &[10.0]);
        let count = before.len() / 3;
        let mean_y = |cloth: &[f32]| {
            cloth
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| f64::from(p[1]))
                .sum::<f64>()
                / count as f64
        };
        let pushed = mean_y(&session.cloth()) - mean_y(&before);
        assert!(
            pushed > 0.004,
            "the channel's cylinder carried the band with it: {pushed} m"
        );
        // An arms-only move keeps the channel where it is.
        session.advance(36.0, 35.0, 0.05).unwrap();
        assert_eq!(session.extra(), &[10.0]);
        assert_eq!(
            session.display_pose(36.0, 35.0, &[10.0]).len(),
            session.display(36.0, 35.0).len()
        );
    }

    #[test]
    fn a_session_moves_the_body_under_the_draped_cloth_with_the_checked_solver_step() {
        // The band's radius is 40 mm, so a 30 mm cylinder carried 15 mm sideways must push it.
        let mut session = session(0.015);
        let summary = session.summary().clone();
        let count = summary["cloth_vertices"].as_u64().unwrap() as usize;
        assert_eq!(summary["pieces"][0]["id"], "band");
        assert_eq!(summary["arm_range_deg"], json!([35.0, 45.0]));
        let frames = summary["frames"]["count"].as_u64().unwrap() as usize;
        assert_eq!(session.replay().len(), frames * count * 3);
        assert_eq!(session.cloth_pattern_mm().len(), count * 2);
        let before = session.cloth();
        assert_eq!(before.len(), count * 3);
        assert_eq!(
            &session.replay()[(frames - 1) * count * 3..],
            before.as_slice()
        );

        // A refused request leaves the session exactly where it was.
        assert!(session.advance(f64::NAN, 35.0, 0.1).is_err());
        assert!(session.advance(45.0, 35.0, 0.0).is_err());
        assert_eq!(session.cloth(), before);
        assert_eq!(session.arms(), [35.0, 35.0]);

        let samples = session.advance(45.0, 35.0, 0.25).unwrap();
        let stride = 1 + count * 3;
        assert!(!samples.is_empty() && samples.len().is_multiple_of(stride));
        let last = &samples[samples.len() - stride..];
        assert!(
            (last[0] - 0.25).abs() < 1e-6,
            "the last accepted substep ends the move"
        );
        assert_eq!(&last[1..], session.cloth().as_slice());
        assert_eq!(session.arms(), [45.0, 35.0]);
        let mean_x = |cloth: &[f32]| {
            cloth
                .as_chunks::<3>()
                .0
                .iter()
                .map(|p| f64::from(p[0]))
                .sum::<f64>()
                / count as f64
        };
        let pushed = mean_x(&session.cloth()) - mean_x(&before);
        assert!(
            pushed > 0.003,
            "the cylinder carried the band with it: {pushed} m"
        );
        // The cloth stays outside the moved cylinder (a 16-sided prism: its faces lie inside the circle).
        let inradius = 0.03 * det::cos(std::f64::consts::PI / RING as f64);
        let outside = session
            .cloth()
            .as_chunks::<3>()
            .0
            .iter()
            .all(|p| (f64::from(p[0]) - 0.015).hypot(f64::from(p[1])) > inradius);
        assert!(outside);
    }

    #[test]
    fn a_session_resumed_from_a_checkpoint_continues_it_bit_for_bit() {
        // `session` sews, then switches gravity off: the state carries that too.
        let mut sewn = session(0.015);
        let state = sewn.checkpoint().unwrap();
        let flat = state_to_flat(&state);
        assert_eq!(state_from_flat(&flat).unwrap(), state);
        let resume_with = |state: &DrapeState| {
            let (header, data) = baked(0.015);
            let body = PosableBody::parse(&header, &data).unwrap();
            let pattern: Value = serde_json::from_str(PATTERN).unwrap();
            let settings = SessionSettings {
                sew_steps: 24,
                drape_steps: 0,
                ..SessionSettings::default()
            };
            Session::resume_posed(body, &pattern, settings, 35.0, 35.0, state)
        };
        let mut resumed = resume_with(&state).unwrap();
        assert_eq!(resumed.cloth(), sewn.cloth());
        assert!(resumed.replay().is_empty());
        assert_eq!(resumed.summary()["frames"], Value::Null);
        assert_eq!(resumed.summary()["report"], json!({"resumed": true}));
        for key in ["pieces", "seams", "cloth_vertices", "arms_deg", "channels"] {
            assert_eq!(resumed.summary()[key], sewn.summary()[key], "{key}");
        }
        // The same move from the same state: the same substeps, Newton iterations and doubles.
        let moved = sewn.advance(45.0, 35.0, 0.25).unwrap();
        assert_eq!(resumed.advance(45.0, 35.0, 0.25).unwrap(), moved);
        assert_eq!(resumed.last_move(), sewn.last_move());
        assert_eq!(resumed.scene.solver.x, sewn.scene.solver.x);
        assert_eq!(resumed.scene.solver.v, sewn.scene.solver.v);
        // A checkpoint is taken only in the pose the garment was sewn in.
        assert!(sewn.checkpoint().is_err());

        // States that do not fit the scene, or that it does not admit, are refused.
        let refusal = |state: &DrapeState| resume_with(state).err().unwrap_or_default();
        let mut short = state.clone();
        short.x.pop();
        assert!(refusal(&short).contains("welded"), "{}", refusal(&short));
        let mut nan = state.clone();
        nan.v[0].x = f64::NAN;
        assert!(refusal(&nan).contains("non-finite"), "{}", refusal(&nan));
        let mut through = state.clone();
        // The band (radius 40 mm) shifted 30 mm sideways passes through the 30 mm cylinder.
        for p in &mut through.x {
            p.x += 0.03;
        }
        assert!(refusal(&through).contains("body"), "{}", refusal(&through));
        let mut rounds = state.clone();
        rounds.friction_rounds = 1000;
        assert!(
            refusal(&rounds).contains("friction"),
            "{}",
            refusal(&rounds)
        );
        let mut offset = state;
        let contact = offset.contact.as_mut().expect("the band has contact");
        contact.thickness = 1.0;
        assert!(refusal(&offset).contains("offset"), "{}", refusal(&offset));
        // A malformed flat state is refused before any scene is built.
        assert!(state_from_flat(&flat[..flat.len() - 1]).is_err());
        let mut flags = flat.clone();
        flags[1] = 2.0;
        assert!(state_from_flat(&flags).is_err());
        assert!(state_from_flat(&flat[..5]).is_err());
    }

    #[test]
    fn a_carried_move_reaches_the_same_pose_in_fewer_checked_substeps() {
        let move_samples = |carry_m: Option<f64>| {
            let mut session = session(0.015);
            session.carry_m = carry_m;
            let count = session.summary()["cloth_vertices"].as_u64().unwrap() as usize;
            let samples = session.advance(45.0, 35.0, 0.25).unwrap();
            let inradius = 0.03 * det::cos(std::f64::consts::PI / RING as f64);
            assert!(
                session
                    .cloth()
                    .as_chunks::<3>()
                    .0
                    .iter()
                    .all(|p| (f64::from(p[0]) - 0.015).hypot(f64::from(p[1])) > inradius),
                "the cloth stays outside the moved cylinder (carry {carry_m:?})"
            );
            assert_eq!(session.arms(), [45.0, 35.0]);
            // Every trial was accepted or rejected for exactly one recorded reason.
            let work = session.last_move();
            let field = |name: &str| work[name].as_u64().unwrap();
            assert_eq!(
                field("trials"),
                field("substeps")
                    + field("rejected_before_solve")
                    + field("rejected_unsolved")
                    + field("rejected_after_solve"),
                "{work}"
            );
            assert_eq!(
                work["ccd_limited"].as_array().unwrap().len() as u64,
                field("substeps")
            );
            samples.len() / (1 + count * 3)
        };
        let (plain, carried) = (move_samples(None), move_samples(Some(0.02)));
        assert!(
            carried < plain,
            "carrying the band took {carried} substeps, at rest {plain}"
        );
    }

    #[test]
    fn a_looser_intermediate_move_tolerance_is_opt_in_bounded_and_leaves_the_solver_alone() {
        assert_eq!(SessionSettings::default().motion_intermediate_tol_m_s, None);
        let pattern: Value = serde_json::from_str(PATTERN).unwrap();
        let (header, data) = baked(0.015);
        for tol in [0.0, -1e-3, 0.2] {
            let settings: SessionSettings =
                serde_json::from_value(json!({ "motion_intermediate_tol_m_s": tol })).unwrap();
            let body = PosableBody::parse(&header, &data).unwrap();
            let err = Session::start(body, &pattern, &json!({}), settings, |_| {})
                .err()
                .expect("an out-of-range intermediate tolerance is refused");
            assert!(err.contains("intermediate move tolerance"), "{err}");
        }
        // The setting reaches the move policy (as `session()` builds its session, plus the tolerance).
        let settings = SessionSettings {
            sew_steps: 24,
            drape_steps: 0,
            motion_intermediate_tol_m_s: Some(3e-3),
            ..SessionSettings::default()
        };
        let body = PosableBody::parse(&header, &data).unwrap();
        let mut session = Session::start(body, &pattern, &json!({}), settings, |_| {}).unwrap();
        session.scene.solver.gravity = Vec3::ZERO;
        assert_eq!(session.motion.intermediate_tol, Some(3e-3));
        let tol = session.scene.solver.tol;
        session.advance(45.0, 35.0, 0.25).unwrap();
        assert_eq!(session.arms(), [45.0, 35.0]);
        assert_eq!(session.scene.solver.tol, tol);
    }

    #[test]
    fn session_settings_accepts_opt_in_realism_options_while_preserving_defaults() {
        let def: SessionSettings = serde_json::from_str("{}").unwrap();
        assert_eq!(def.newton_strategy, NewtonStrategy::ProjectedNewton);
        assert_eq!(def.integrator, TimeIntegrator::ImplicitEuler);
        assert_eq!(def.bending_model, BendingModel::Quadratic);
        assert_eq!(def.compression_model, CompressionModel::AxisAligned);
        assert_eq!(def.compression, DrapeOptions::default().compression);
        assert!(def.damping.is_default());
        assert!(def.adaptive_barrier.is_none());
        assert!(def.stick_slip.is_none());
        assert!(def.self_stick_slip.is_none());
        assert!(def.mesh.is_default());
        assert!(def.construction.is_default());
        assert!(def.start_self_repulsion.is_none());

        let settings: SessionSettings = serde_json::from_value(json!({
            "spacing_mm": 12.0,
            "sew_steps": 24,
            "drape_steps": 0,
            "self_contact_mm": 2.0,
            "newton_strategy": { "kind": "adaptive_ilu", "pcg_iters": 40, "max_shifts": 6 },
            "integrator": { "kind": "generalized_alpha", "rho_inf": 0.25 },
            "bending_model": "discrete_shells",
            "compression_model": "principal",
            "compression": 0.05,
            "damping": {
                "air_drag": { "rho_air_kg_m3": 1.225, "c_normal": 1.2, "c_tangent": 0.05, "eps_v_m_s": 1e-3, "air_velocity_m_s": [0.5, -1.5, 0.25] },
                "rayleigh_membrane_s": 1e-4,
                "rayleigh_bending_s": 2e-4
            },
            "adaptive_barrier": {
                "target_gap_fraction": 0.5,
                "min_gap_fraction": 0.05,
                "growth_factor": 2.0,
                "membrane_floor_scale": 1e-5,
                "kappa_min": 1e-3,
                "kappa_max": 1e5
            },
            "stick_slip": { "mu_s": 0.5, "mu_k": 0.3, "transition_v_m_s": 0.02 },
            "self_stick_slip": { "mu_s": 0.45, "mu_k": 0.25, "transition_v_m_s": 0.02 },
            "mesh": { "min_spacing_mm": 8.0, "cvt_iterations": 2 },
            "construction": {
                "hem_width_mm": 15.0,
                "hem_mass_multiplier": 2.0,
                "hem_bending_multiplier": 4.0,
                "seam_width_mm": 8.0,
                "seam_mass_multiplier": 1.5,
                "seam_bending_multiplier": 2.5
            },
            "start_self_repulsion": { "min_separation_m": 0.004, "stiffness": 0.5, "period": 5 }
        }))
        .unwrap();
        let pattern: Value = serde_json::from_str(PATTERN).unwrap();
        let mut uncharacterized = pattern.clone();
        uncharacterized.as_object_mut().unwrap().remove("fabric");
        let (header, data) = baked(0.015);

        // Characterized material records refuse uniform stick-slip / construction overrides fail-closed.
        let body_char = PosableBody::parse(&header, &data).unwrap();
        let err = Session::start(body_char, &pattern, &json!({}), settings, |_| {})
            .err()
            .expect("characterized material record must refuse uniform stick-slip override");
        assert!(err.contains("characterized material record"), "{err}");

        // Uncharacterized pattern exercises all opt-in FTX-27 options live through start + advance.
        let body = PosableBody::parse(&header, &data).unwrap();
        let mut live =
            Session::start(body, &uncharacterized, &json!({}), settings, |_| {}).unwrap();
        assert_eq!(
            live.summary()["report"]["numerical"]["damping"]["air_drag"]["air_velocity_m_s"],
            json!([0.5, -1.5, 0.25])
        );
        assert_eq!(
            live.scene.solver.damping.air_drag.unwrap().air_velocity_m_s,
            [0.5, -1.5, 0.25]
        );
        live.scene.solver.gravity = Vec3::ZERO;
        let samples = live.advance(40.0, 35.0, 0.15).unwrap();
        assert!(!samples.is_empty());
        assert_eq!(live.arms(), [40.0, 35.0]);
        assert_eq!(
            live.scene.solver.damping.air_drag.unwrap().air_velocity_m_s,
            [0.5, -1.5, 0.25]
        );

        // Fail-closed: self_stick_slip without self_contact_mm > 0 must be refused.
        let bad: SessionSettings = serde_json::from_value(json!({
            "sew_steps": 12,
            "drape_steps": 0,
            "self_contact_mm": 0.0,
            "self_stick_slip": { "mu_s": 0.5, "mu_k": 0.3, "transition_v_m_s": 0.02 }
        }))
        .unwrap();
        let body2 = PosableBody::parse(&header, &data).unwrap();
        assert!(Session::start(body2, &uncharacterized, &json!({}), bad, |_| {}).is_err());

        // Fail-closed: overflowing ambient wind must refuse before meshing/stepping.
        let bad_wind: SessionSettings = serde_json::from_value(json!({
            "sew_steps": 12,
            "drape_steps": 0,
            "damping": {
                "air_drag": {
                    "rho_air_kg_m3": 1.225,
                    "c_normal": 1.2,
                    "c_tangent": 0.05,
                    "eps_v_m_s": 1e-3,
                    "air_velocity_m_s": [1e120, 0.0, 0.0]
                }
            }
        }))
        .unwrap();
        let body_wind = PosableBody::parse(&header, &data).unwrap();
        assert!(Session::start(body_wind, &uncharacterized, &json!({}), bad_wind, |_| {}).is_err());

        // Fail-closed: excessive browser solver work budgets must be refused before meshing.
        let over_budget: SessionSettings = serde_json::from_value(json!({
            "sew_steps": 12,
            "drape_steps": 0,
            "newton_strategy": { "kind": "adaptive_ilu", "pcg_iters": 512, "max_shifts": 6 }
        }))
        .unwrap();
        let body3 = PosableBody::parse(&header, &data).unwrap();
        let budget_err = Session::start(body3, &uncharacterized, &json!({}), over_budget, |_| {})
            .err()
            .expect("over-budget adaptive_ilu pcg_iters must be refused");
        assert!(
            budget_err.contains("browser solver work budget"),
            "{budget_err}"
        );
    }

    // A deterministic, non-rigid displacement (m) of solver vertex `i`, so membranes stretch and compress
    // and hinges bend.
    fn wobble(i: usize) -> Vec3 {
        let t = i as f64;
        Vec3::new(
            det::sin(1.3 * t),
            det::cos(0.7 * t),
            det::sin(2.1 * t + 0.4),
        ) * 0.5e-3
    }

    #[test]
    fn live_export_lays_out_the_solver_model_and_its_gradient_is_the_element_energies_derivative() {
        let session = session(0.015);
        let (header, data) = session.live_export();
        let solver = &session.scene.solver;
        let model = &solver.model;
        let (n, t, h) = (solver.x.len(), model.membranes.len(), model.hinges.len());
        assert_eq!(header["schema"], LIVE_GARMENT_SCHEMA);
        assert_eq!(
            header["counts"],
            json!({"vertices": n, "triangles": t, "hinges": h,
                   "materials": header["materials"].as_array().unwrap().len(),
                   "mesh_vertices": session.scene.weld.len()})
        );
        assert_eq!(header["bending"], model.bending);
        assert_eq!(header["bending_model"], "quadratic");
        assert_eq!(header["compression_model"], "axis_aligned");
        assert_eq!(header["unsupported"], json!([]), "{header}");
        assert!(header["arrays"].get("hinge_bending").is_none());
        let contact = solver.contact.as_ref().unwrap();
        assert_eq!(header["contact"]["body_offset_m"], contact.params.thickness);
        assert_eq!(header["contact"]["friction"], contact.params.mu);
        assert_eq!(header["contact"]["self_contact"], false);
        assert_eq!(header["time_step_s"]["motion"], session.motion.max_step_s);
        // Every array has its expected length, inside the data, and holds the solver's own numbers.
        let floats = |name: &str, count: usize| -> Vec<f32> {
            let a = &header["arrays"][name];
            assert_eq!(
                (a["dtype"].as_str(), a["count"].as_u64()),
                (Some("f32"), Some(count as u64)),
                "{name}"
            );
            let offset = a["offset"].as_u64().unwrap() as usize;
            data[offset..offset + 4 * count]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| f32::from_le_bytes(*b))
                .collect()
        };
        let indices = |name: &str, count: usize| -> Vec<usize> {
            let a = &header["arrays"][name];
            assert_eq!(
                (a["dtype"].as_str(), a["count"].as_u64()),
                (Some("u32"), Some(count as u64)),
                "{name}"
            );
            let offset = a["offset"].as_u64().unwrap() as usize;
            data[offset..offset + 4 * count]
                .as_chunks::<4>()
                .0
                .iter()
                .map(|b| u32::from_le_bytes(*b) as usize)
                .collect()
        };
        let single =
            |values: &mut dyn Iterator<Item = f64>| values.map(|v| v as f32).collect::<Vec<_>>();
        assert_eq!(
            floats("x", 3 * n),
            single(&mut solver.x.iter().flat_map(|p| [p.x, p.y, p.z]))
        );
        assert_eq!(
            floats("v", 3 * n),
            single(&mut solver.v.iter().flat_map(|p| [p.x, p.y, p.z]))
        );
        assert_eq!(floats("mass", n), single(&mut model.mass.iter().copied()));
        let tri_v = indices("tri_v", 3 * t);
        assert!(tri_v.chunks(3).zip(&model.membranes).all(|(v, e)| v == e.v));
        let tri_area = floats("tri_area", t);
        let tri_g = floats("tri_g", 6 * t);
        let tri_material = indices("tri_material", t);
        assert_eq!(
            tri_area,
            single(&mut model.membranes.iter().map(|e| e.area))
        );
        assert_eq!(
            tri_g,
            single(
                &mut model
                    .membranes
                    .iter()
                    .flat_map(|e| e.g.into_iter().flatten())
            )
        );
        let hinge_v = indices("hinge_v", 4 * h);
        assert!(
            hinge_v
                .chunks(4)
                .zip(&model.hinges)
                .all(|(v, hinge)| v == hinge.v)
        );
        assert_eq!(
            floats("hinge_k", 4 * h),
            single(&mut model.hinges.iter().flat_map(|x| x.k))
        );
        assert_eq!(
            floats("hinge_weight", h),
            single(&mut model.hinges.iter().map(|x| x.weight))
        );
        assert_eq!(floats("hinge_rest_angle", h).len(), h);
        assert_eq!(
            indices("weld", session.scene.weld.len()),
            session.scene.weld
        );
        // A triangle rebuilt from the arrays and its material has the solver's energy (to single precision).
        let materials: Vec<ftx_drape::Membrane> = header["materials"]
            .as_array()
            .unwrap()
            .iter()
            .map(|m| {
                serde_json::from_value::<([[f64; 3]; 3], [f64; 2], f64)>(json!([
                    m["q"],
                    m["compression"],
                    m["transition"]
                ]))
                .unwrap()
            })
            .map(|(q, compression, transition)| ftx_drape::Membrane {
                q,
                compression,
                transition,
            })
            .collect();
        let x: Vec<Vec3> = solver
            .x
            .iter()
            .enumerate()
            .map(|(i, &p)| p + wobble(i))
            .collect();
        let (mut rebuilt, mut original) = (0.0, 0.0);
        for e in 0..t {
            let g = |a: usize| {
                [
                    f64::from(tri_g[6 * e + 2 * a]),
                    f64::from(tri_g[6 * e + 2 * a + 1]),
                ]
            };
            let element = ftx_drape::MembraneElement {
                v: [tri_v[3 * e], tri_v[3 * e + 1], tri_v[3 * e + 2]],
                area: f64::from(tri_area[e]),
                g: [g(0), g(1), g(2)],
            };
            assert_eq!(materials[tri_material[e]], model.material(e));
            rebuilt +=
                element.energy_with_model(&x, &materials[tri_material[e]], model.compression_model);
            original += model.membrane_energy(e, &x);
        }
        assert!(
            original > 0.0 && (rebuilt - original).abs() <= 1e-4 * original,
            "{rebuilt} {original}"
        );

        // The elastic gradient is the derivative of the summed membrane and hinge energies.
        let x32: Vec<f32> = x
            .iter()
            .flat_map(|p| [p.x as f32, p.y as f32, p.z as f32])
            .collect();
        let gradient = session.live_elastic_gradient(&x32).unwrap();
        assert_eq!(gradient.len(), 3 * n);
        let x: Vec<Vec3> = x32
            .as_chunks::<3>()
            .0
            .iter()
            .map(|&[a, b, c]| Vec3::new(a.into(), b.into(), c.into()))
            .collect();
        let mut near: Vec<(Vec<usize>, Vec<usize>)> = vec![(Vec::new(), Vec::new()); n];
        for (e, element) in model.membranes.iter().enumerate() {
            element.v.iter().for_each(|&v| near[v].0.push(e));
        }
        for (k, hinge) in model.hinges.iter().enumerate() {
            hinge.v.iter().for_each(|&v| near[v].1.push(k));
        }
        let energy = |v: usize, x: &[Vec3]| -> f64 {
            near[v]
                .0
                .iter()
                .map(|&e| model.membrane_energy(e, x))
                .sum::<f64>()
                + near[v]
                    .1
                    .iter()
                    .map(|&k| model.hinge_energy(k, x))
                    .sum::<f64>()
        };
        let largest = gradient.iter().fold(0.0_f64, |m, g| m.max(g.abs()));
        assert!(largest > 1e-3, "the wobbled cloth is strained: {largest} N");
        let step = 1e-8;
        let mut worst = 0.0_f64;
        let mut probe = x.clone();
        for v in 0..n {
            for k in 0..3 {
                let at = probe[v];
                let mut moved = at;
                let axis = |p: &mut Vec3, d: f64| match k {
                    0 => p.x += d,
                    1 => p.y += d,
                    _ => p.z += d,
                };
                axis(&mut moved, step);
                probe[v] = moved;
                let plus = energy(v, &probe);
                moved = at;
                axis(&mut moved, -step);
                probe[v] = moved;
                let minus = energy(v, &probe);
                probe[v] = at;
                worst = worst.max(((plus - minus) / (2.0 * step) - gradient[3 * v + k]).abs());
            }
        }
        eprintln!(
            "live_elastic_gradient vs central differences: worst {worst:e} N of largest {largest:e} N ({:e} relative)",
            worst / largest
        );
        assert!(
            worst <= 1e-6 * largest,
            "finite differences differ by {worst} N of {largest} N"
        );
        assert!(session.live_elastic_gradient(&x32[1..]).is_err());
    }

    #[test]
    fn live_export_and_gradient_include_tension_only_elastic_segments() {
        let mut session = session(0.015);
        let n = session.scene.solver.x.len();
        assert!(n >= 4);
        let x0 = session.scene.solver.x.clone();
        // Add three elastic segments covering all three tension-only branches: taut (e > 0),
        // onset blend (-ELASTIC_ONSET < e < 0), and slack (e <= -ELASTIC_ONSET).
        let d01 = (x0[1] - x0[0]).norm();
        let d12 = (x0[2] - x0[1]).norm();
        let d23 = (x0[3] - x0[2]).norm();
        session.scene.solver.model.elastics = vec![
            ftx_drape::elements::ElasticSegment {
                v: [0, 1],
                rest: d01 * 0.8,
                ea: 15.0,
            },
            ftx_drape::elements::ElasticSegment {
                v: [1, 2],
                rest: d12 + 0.4 * ftx_drape::elements::ELASTIC_ONSET,
                ea: 12.0,
            },
            ftx_drape::elements::ElasticSegment {
                v: [2, 3],
                rest: d23 + 0.01,
                ea: 15.0,
            },
        ];
        let (header, data) = session.live_export();
        assert_eq!(header["counts"]["elastics"], 3);
        assert!(
            header["included"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "elastic_segments"),
            "{header}"
        );
        assert!(
            !header["unsupported"]
                .as_array()
                .unwrap()
                .iter()
                .any(|v| v == "elastic_segments"),
            "{header}"
        );
        for (name, dtype, count) in [
            ("elastic_v", "u32", 6u64),
            ("elastic_rest", "f32", 3u64),
            ("elastic_ea", "f32", 3u64),
        ] {
            let a = &header["arrays"][name];
            assert_eq!(
                (a["dtype"].as_str(), a["count"].as_u64()),
                (Some(dtype), Some(count)),
                "{name}: {a}"
            );
            let off = a["offset"].as_u64().unwrap() as usize;
            assert!(off + 4 * count as usize <= data.len());
        }
        // Check gradient against central finite differences on vertices 0..4 (membrane + hinge + elastic).
        let x32: Vec<f32> = x0
            .iter()
            .flat_map(|p| [p.x as f32, p.y as f32, p.z as f32])
            .collect();
        let grad = session.live_elastic_gradient(&x32).unwrap();
        let x: Vec<Vec3> = x32
            .as_chunks::<3>()
            .0
            .iter()
            .map(|&[a, b, c]| Vec3::new(a.into(), b.into(), c.into()))
            .collect();
        let model = &session.scene.solver.model;
        let energy = |pts: &[Vec3]| -> f64 {
            (0..model.membranes.len())
                .map(|e| model.membrane_energy(e, pts))
                .sum::<f64>()
                + (0..model.hinges.len())
                    .map(|h| model.hinge_energy(h, pts))
                    .sum::<f64>()
                + model.elastics.iter().map(|s| s.energy(pts)).sum::<f64>()
        };
        let step = 1e-8;
        let mut probe = x.clone();
        let mut worst = 0.0_f64;
        let mut scale = 0.0_f64;
        for v in 0..4 {
            for k in 0..3 {
                let at = probe[v];
                let mut moved = at;
                match k {
                    0 => moved.x += step,
                    1 => moved.y += step,
                    _ => moved.z += step,
                }
                probe[v] = moved;
                let plus = energy(&probe);
                moved = at;
                match k {
                    0 => moved.x -= step,
                    1 => moved.y -= step,
                    _ => moved.z -= step,
                }
                probe[v] = moved;
                let minus = energy(&probe);
                probe[v] = at;
                let g = grad[3 * v + k];
                scale = scale.max(g.abs());
                worst = worst.max(((plus - minus) / (2.0 * step) - g).abs());
            }
        }
        assert!(
            scale > 1.0,
            "taut elastic must contribute real force: {scale}"
        );
        assert!(
            worst <= 1e-6 * scale,
            "elastic gradient mismatch: worst {worst} of {scale}"
        );
    }

    #[test]
    fn one_chord_cannot_publish_two_steps_at_the_same_replay_time() {
        let mut s = session(0.);
        s.motion.max_step_s = 0.025;
        s.advance(37., 35., 0.025).unwrap();
        // The session export is restricted to the pose at sewing. Compare
        // the internal solver state here, after a successful first move.
        let before = DrapeState::checkpoint(&mut s.scene);
        let last = s.last_move().clone();
        let seconds = s.motion.max_step_s + 1e-10;
        assert_eq!(seconds as f32, s.motion.max_step_s as f32);
        let error = s.advance(39., 35., seconds).unwrap_err();
        assert!(error.contains("indistinguishable replay times"), "{error}");
        assert_eq!(s.arms(), [37., 35.]);
        assert_eq!(s.last_move(), &last);
        assert_eq!(DrapeState::checkpoint(&mut s.scene), before);
        s.advance(39., 35., 0.025).unwrap();
    }

    #[test]
    fn turn_limit_reaches_carried_moves_across_samples_and_respects_the_trial_budget() {
        let mut s = turning_session();
        assert!(s.motion.max_cloth_turn_deg.is_none());
        let settings = |deg: Value| {
            serde_json::from_value::<SessionSettings>(json!({
                "max_cloth_turn_deg": deg, "motion_step_s": 0.025, "motion_carry_mm": 20.
            }))
        };
        for bad in [Value::Null, json!("30"), json!([20.])] {
            assert!(settings(bad).is_err());
        }
        for bad in [0., -2., 90., f64::from_bits(1)] {
            assert!(session_options(settings(json!(bad)).unwrap()).is_err());
        }
        let (_, motion, carry) = session_options(settings(json!(1e-9)).unwrap()).unwrap();
        s.carry_m = carry;
        s.motion = MotionOptions {
            max_trials: 10,
            ..motion
        };
        let before = s.checkpoint().unwrap();
        let error = s.advance(45., 35., 0.25).unwrap_err();
        assert!(error.contains("trial budget"), "{error}");
        assert_eq!(s.checkpoint().unwrap(), before);
        assert!(s.last_move().is_null());
        s.motion = session_options(settings(json!(30.)).unwrap()).unwrap().1;
        s.advance(45., 35., 0.25).unwrap();
        assert_eq!(s.last_move()["max_cloth_turn_deg"], 30.);
        assert_eq!(s.last_move()["body_sample_times_s"], json!([0.125, 0.25]));
    }

    #[test]
    fn motion_contact_inherits_the_active_adaptive_body_stiffness() {
        let mut s = session(0.015);
        let policy = AdaptiveBarrierPolicy {
            kappa_min: 200.,
            kappa_max: 400.,
            ..AdaptiveBarrierPolicy::default()
        };
        let contact = s.scene.solver.contact.as_mut().unwrap();
        contact
            .set_adaptive_barrier(policy, 0.0001, 100., 9.81)
            .unwrap();
        let kappa = contact.params.kappa;
        assert!(kappa > DrapeOptions::default().contact.kappa);
        s.ensure_motion_self_contact(1.).unwrap();
        let contact = s.scene.solver.contact.as_ref().unwrap();
        assert_eq!(contact.params.kappa, kappa);
        assert_eq!(contact.self_contact_params().unwrap().kappa, kappa);
        s.advance(45., 35., 0.25).unwrap();
        assert_eq!(s.last_move()["self_contact_mm"], 1.);
    }

    #[test]
    fn motion_contact_uses_the_held_cloth_once_and_preserves_the_sew_receipt() {
        let mut session = session(0.015);
        let before = session.cloth();
        let summary = session.summary.clone();
        let velocity = session.scene.solver.v.clone();
        let checkpoint = session.checkpoint().unwrap();
        for mm in [0.0, -1.0, f64::NAN, f64::INFINITY, 101.0] {
            assert!(session.ensure_motion_self_contact(mm).is_err());
        }
        assert_eq!(session.checkpoint().unwrap().x, checkpoint.x);
        assert_eq!(session.ensure_motion_self_contact(1.0).unwrap(), 1.0);
        assert_eq!(session.ensure_motion_self_contact(2.0).unwrap(), 1.0);
        assert_eq!(session.summary, summary);
        assert_eq!(session.cloth(), before);
        assert_eq!(session.scene.solver.v, velocity);
        assert!(session.checkpoint().is_err());
        session.advance(45.0, 35.0, 0.25).unwrap();
        assert_eq!(session.last_move()["self_contact_mm"], 1.0);
        assert_eq!(session.arms(), [45.0, 35.0]);
    }

    #[test]
    fn rejected_motion_contact_leaves_the_held_state_intact() {
        let mut session = session(0.015);
        let x = &mut session.scene.solver.x;
        x[1] = x[0];
        let before = session.cloth();
        assert!(session.ensure_motion_self_contact(1.0).is_err());
        assert_eq!(session.cloth(), before);
        assert!(session.last_move().is_null());
        assert!(!session.added_motion_contact);
        let contact = session.scene.solver.contact.as_ref().unwrap();
        assert!(contact.self_contact_params().is_none());
    }

    #[test]
    fn live_check_enables_contact_only_on_the_posed_copy() {
        let mut session = session(0.015);
        let body: Vec<_> =
            flat(&session.scene.solver.contact.as_ref().unwrap().body.vertices).collect();
        let cloth: Vec<_> = flat(&session.scene.solver.x).collect();
        let settings = CertifySettings {
            fallback_self_contact_mm: Some(1.0),
            ..CertifySettings::default()
        };
        let report = session.certify(&body, &cloth, settings, || 0.0).unwrap();
        assert_eq!(report["self_contact_mm"], 1.0, "{report}");
        assert_eq!(report["settled"], true, "{report}");
        assert!(
            session
                .scene
                .solver
                .contact
                .as_ref()
                .unwrap()
                .self_contact_params()
                .is_none()
        );
        let mut collapsed = cloth.clone();
        collapsed.copy_within(0..3, 3);
        let refusal = session
            .certify(&body, &collapsed, settings, || 0.0)
            .unwrap();
        assert_eq!(refusal["admitted"], false, "{refusal}");
        assert!(refusal["cloth"].is_null());
        session.scene.solver = session
            .scene
            .solver
            .with_self_contact(ftx_drape::contact::ContactParams {
                thickness: 0.002,
                ..DrapeOptions::default().contact
            })
            .unwrap();
        let report = session.certify(&body, &cloth, settings, || 0.0).unwrap();
        assert_eq!(report["self_contact_mm"], 2.0, "{report}");
        for mm in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            let invalid = CertifySettings {
                fallback_self_contact_mm: Some(mm),
                ..settings
            };
            assert!(session.certify(&body, &cloth, invalid, || 0.0).is_err());
        }
    }

    #[test]
    fn certify_settles_the_sessions_own_pose_and_refuses_cloth_pushed_into_the_body() {
        let session = session(0.015);
        let before = session.scene.solver.x.clone();
        let body: Vec<f32> =
            flat(&session.scene.solver.contact.as_ref().unwrap().body.vertices).collect();
        let cloth: Vec<f32> = flat(&session.scene.solver.x).collect();
        let start = std::time::Instant::now();
        let clock = || start.elapsed().as_secs_f64();
        let report = session
            .certify(&body, &cloth, CertifySettings::default(), clock)
            .unwrap();
        assert_eq!(report["schema"], LIVE_CERTIFY_SCHEMA);
        eprintln!(
            "certify own pose: settled {} in {} steps, {} Newton iterations, residual {} N, correction {} of {} m/s, {} s",
            report["settled"],
            report["steps"],
            report["newton_iterations"],
            report["residual_n"],
            report["correction_m_s"],
            report["tolerance_m_s"],
            report["seconds"]
        );
        assert_eq!(report["admitted"], true, "{report}");
        assert_eq!(report["settled"], true, "{report}");
        assert_eq!(report["converged"], true);
        assert!(
            report["correction_m_s"].as_f64().unwrap() <= report["tolerance_m_s"].as_f64().unwrap(),
            "{report}"
        );
        assert!(report["residual_n"].as_f64().unwrap().is_finite());
        assert_eq!(report["cloth"].as_array().unwrap().len(), cloth.len());
        assert_eq!(report["flags"], json!([]));
        assert_eq!(
            session.scene.solver.x, before,
            "the live session is unchanged"
        );

        // The band shifted along x until its near side lies 5 mm inside the 30 mm cylinder.
        let nearest = cloth
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| f64::from(p[0]).hypot(f64::from(p[1])))
            .fold(f64::INFINITY, f64::min);
        let shift = (nearest - 0.025) as f32;
        let pushed: Vec<f32> = cloth
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[x, y, z]| [x + shift, y, z])
            .collect();
        let report = session
            .certify(&body, &pushed, CertifySettings::default(), clock)
            .unwrap();
        eprintln!(
            "certify pushed 5 mm in: {} {} offending vertices, counts {}",
            report["refusal"],
            report["offending_vertices"].as_array().map_or(0, Vec::len),
            report["counts"]
        );
        assert_eq!(report["admitted"], false, "{report}");
        assert_eq!(report["refusal"]["code"], "intersecting_start", "{report}");
        assert_eq!(report["refusal"]["check"], "body_crossing", "{report}");
        let offending: Vec<usize> = report["offending_vertices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as usize)
            .collect();
        assert!(!offending.is_empty() && offending.iter().all(|&v| v < before.len()));
        assert!(
            report["counts"]["crossing_cloth_edges"].as_u64().unwrap() > 0,
            "{report}"
        );
        // The listed vertices straddle the cylinder's wall: the band crosses it there.
        let radius = |v: usize| f64::from(pushed[3 * v]).hypot(f64::from(pushed[3 * v + 1]));
        assert!(
            offending.iter().any(|&v| radius(v) < 0.03)
                && offending.iter().any(|&v| radius(v) > 0.03)
        );
        assert_eq!(session.scene.solver.x, before);

        // With the opt-in repair the pushed cloth is relaxed back out (every vertex at most 10 mm) and admitted.
        let repair = |max: f64| CertifySettings {
            repair: Some(RepairSettings {
                max_displacement_m: max,
                clearance_m: None,
            }),
            max_steps: 512,
            ..CertifySettings::default()
        };
        let repaired_ok = |report: &Value| {
            assert_eq!(report["admitted"], true, "{report}");
            let repaired = &report["repaired"];
            assert!(repaired["vertices"].as_u64().unwrap() > 0, "{report}");
            let moved = repaired["max_displacement_m"].as_f64().unwrap();
            assert!(moved > 0.0 && moved <= 0.01, "{report}");
            assert!(
                report["no_claim"]
                    .as_str()
                    .unwrap()
                    .contains("the repair moved the live state")
            );
        };
        // The whole band shifted 15 mm off the axis is admitted once repaired; with no gravity holding it, the
        // loose band then keeps sliding round the cylinder at a few mm/s, so it is not asked to settle.
        let report = session
            .certify(&body, &pushed, repair(0.01), clock)
            .unwrap();
        eprintln!(
            "certify shifted band, repair up to 10 mm: admitted {} settled {} max speed {} repaired {}",
            report["admitted"], report["settled"], report["max_speed_m_s"], report["repaired"]
        );
        repaired_ok(&report);
        // A local dent: the band's -x side pressed radially 5 mm inside the cylinder. Repaired and settled.
        let dented: Vec<f32> = cloth
            .as_chunks::<3>()
            .0
            .iter()
            .flat_map(|&[x, y, z]| {
                let r = f64::from(x).hypot(f64::from(y));
                if f64::from(x) < -0.8 * r {
                    let s = (0.025 / r) as f32;
                    [x * s, y * s, z]
                } else {
                    [x, y, z]
                }
            })
            .collect();
        assert!(
            session
                .certify(&body, &dented, CertifySettings::default(), clock)
                .unwrap()["admitted"]
                == false
        );
        let report = session
            .certify(&body, &dented, repair(0.01), clock)
            .unwrap();
        eprintln!(
            "certify dented 5 mm in, repair up to 10 mm: admitted {} settled {} in {} steps, residual {} N, repaired {}",
            report["admitted"],
            report["settled"],
            report["steps"],
            report["residual_n"],
            report["repaired"]
        );
        repaired_ok(&report);
        assert_eq!(report["settled"], true, "{report}");
        // A 1 mm allowance cannot undo a 5 mm push: still refused, saying why.
        for state in [&pushed, &dented] {
            let report = session.certify(&body, state, repair(0.001), clock).unwrap();
            eprintln!("certify with repair up to 1 mm: {}", report["repair"]);
            assert_eq!(report["admitted"], false, "{report}");
            assert!(report["repair"]["refused"]["check"].is_string(), "{report}");
        }
        // Without a refusal there is nothing to repair.
        let report = session.certify(&body, &cloth, repair(0.01), clock).unwrap();
        assert_eq!(report["repaired"], Value::Null, "{report}");
        assert_eq!(session.scene.solver.x, before);
        // The JSON shape the page sends.
        let parsed: CertifySettings = serde_json::from_value(
            json!({"repair": {"max_displacement_m": 0.01, "clearance_m": 0.002}}),
        )
        .unwrap();
        assert_eq!(parsed.repair.unwrap().clearance_m, Some(0.002));
        let defaults: CertifySettings = serde_json::from_value(json!({"repair": {}})).unwrap();
        assert_eq!(defaults.repair.unwrap().max_displacement_m, 0.01);
        assert!(session.certify(&body, &pushed, repair(0.5), clock).is_err());

        // Wrong sizes and bad settings are errors, not reports.
        assert!(
            session
                .certify(&body[3..], &cloth, CertifySettings::default(), clock)
                .is_err()
        );
        assert!(
            session
                .certify(&body, &cloth[3..], CertifySettings::default(), clock)
                .is_err()
        );
        let zero = CertifySettings {
            max_steps: 0,
            ..CertifySettings::default()
        };
        assert!(session.certify(&body, &cloth, zero, clock).is_err());
    }
}
