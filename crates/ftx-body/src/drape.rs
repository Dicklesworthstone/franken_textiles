//! The body as the drape needs it (plan §9.5): poses as local-bone deltas, a ramp from the rest pose, a
//! nappy, and the skin as a closed, outward-wound triangle mesh with its checks.
//!
//! **Joint rotations.** Each posed joint turns its bone about its head by an angle φ about an axis `a`
//! given in the rest pose's world frame. Because a child bone's world rotation is its parent's times its
//! own (spec 05 §5.2), the local-bone delta of that joint is the rotation vector `φ·R_restᵀ·a`
//! (`R_rest` the bone's rest frame), whatever its parents do. A ramp scales every φ by t ∈ [0, 1].
//!
//! - **Arms** (`upperarm01.L/R`): the bone's rest direction `d = R_rest·ŷ` hangs θ₀ = acos(−d_z) from
//!   vertical (about 43° on Anny); abduction θ turns it in the plane of `d` and the vertical:
//!   `a = normalize(d × (0, 0, −1))`, φ = θ₀ − θ. The drape's A-pose is 35°; 50° and arms up (150°) are
//!   for ride-up checks.
//! - **Straight arms** (optional; [`Pose::drape`]): Anny's rest elbow is bent about 46° with the forearm
//!   pointing forward, and `upperarm02` sits about 10° off `upperarm01`, so no straight sleeve tube
//!   contains the arm. `upperarm02` turns onto `upperarm01`'s rest direction and `lowerarm01` onto
//!   `upperarm02`'s (each the minimal rotation, `a = normalize(d × d′)`, φ = acos(d·d′)); composed, the
//!   whole arm lies along `upperarm01`.
//! - **Elbows** (optional; [`ElbowPose`]): independent flexion β from straight, in the source rest
//!   bend plane. Keep the upper-arm alignment and change the lower-arm turn from φ to φ − β.
//!   This authors a kinematic angle, not a measured anatomical range of motion.
//! - **Legs** (about the world +X axis, the body's left): seated = hips (`upperleg01.L/R`) −90°, knees
//!   (`lowerleg01.L/R`) +90°; squat (upright trunk) = hips −100°, knees +110°, feet (`foot.L/R`) −10° so
//!   the soles stay level. [`LegJointPose`] authors these same three rotations independently on
//!   each side, without inferring a gait or an anatomical range of motion.
//!
//! **Nappy.** Anny has no nappy; [`nappy_local_changes`] adds `buttocks-volume-incr` = s and
//! `hip-scale-depth-incr` = s/2. On the 2.5-year reference girl s = 1 adds about 113 mm to the torso's
//! seat girth (measured on the Python reference); [`crate::fit::calibrate_nappy`] bisects s so the posed
//! body's [`crate::fit::seat_girth`] matches a taped `seat_over_nappy`.
//!
//! **Skin.** The converted mesh is four closed shells: the skin, two eyes and the tongue. [`skin_mesh`]
//! keeps the shell enclosing the most volume and refuses it unless every edge has exactly two triangles
//! traversing it in opposite directions, no triangle is degenerate, and the enclosed volume is positive.

use std::collections::BTreeMap;

use ftx_core::intersection::{indexed_triangle_pair, validate_mesh};
use ftx_core::{Refusal, RefusalCode, Vec3, det};
use serde::{Deserialize, Serialize};

use crate::kinematics::Affine;
use crate::model::{AnnyModel, BodyParams, RestBody};

/// Leg posture.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Legs {
    /// The rest legs.
    #[default]
    Standing,
    /// Hips and knees at 90°.
    Seated,
    /// Hips 100°, knees 110°, feet level; trunk upright.
    Squat,
}

impl Legs {
    /// Stable posture name shared by requests and reports.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Standing => "standing",
            Self::Seated => "seated",
            Self::Squat => "squat",
        }
    }

    /// Omit the legacy standing default from source request serialization.
    #[must_use]
    pub const fn is_standing(&self) -> bool {
        matches!(self, Self::Standing)
    }
}

fn is_zero_f64(value: &f64) -> bool {
    *value == 0.0
}

/// Independent signed hip, knee and ankle rotations about the source rest body's +X axis,
/// plus optional symmetric/asymmetric hip abduction outward from the midline (about world −Y on
/// the left hip and +Y on the right hip, omitted from JSON when zero).
///
/// These are absolute kinematic rotations from the rest pose, not clinical joint angles.
/// Negative hip rotation moves the thigh forward, positive knee rotation folds the lower leg
/// back, negative ankle rotation raises the toes, and positive hip abduction splays the thigh
/// outward away from the midline. The principal-angle domain of −180–180° is mathematical only;
/// body and garment contact must still admit the resulting geometry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct LegJointPose {
    /// Signed left hip rotation in degrees, −180..=180.
    pub left_hip_deg: f64,
    /// Signed left knee rotation in degrees, −180..=180.
    pub left_knee_deg: f64,
    /// Signed left ankle rotation in degrees, −180..=180.
    pub left_ankle_deg: f64,
    /// Signed right hip rotation in degrees, −180..=180.
    pub right_hip_deg: f64,
    /// Signed right knee rotation in degrees, −180..=180.
    pub right_knee_deg: f64,
    /// Signed right ankle rotation in degrees, −180..=180.
    pub right_ankle_deg: f64,
    /// Signed left hip abduction outward from the midline in degrees (about world −Y), −180..=180.
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub left_hip_abduction_deg: f64,
    /// Signed right hip abduction outward from the midline in degrees (about world +Y), −180..=180.
    #[serde(default, skip_serializing_if = "is_zero_f64")]
    pub right_hip_abduction_deg: f64,
}

// A positional array must not silently acquire left/right and hip/knee/ankle semantics.
impl<'de> Deserialize<'de> for LegJointPose {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            left_hip_deg: f64,
            left_knee_deg: f64,
            left_ankle_deg: f64,
            right_hip_deg: f64,
            right_knee_deg: f64,
            right_ankle_deg: f64,
            #[serde(default)]
            left_hip_abduction_deg: f64,
            #[serde(default)]
            right_hip_abduction_deg: f64,
        }
        struct Object;
        impl<'de> serde::de::Visitor<'de> for Object {
            type Value = LegJointPose;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object naming both hip, knee and ankle rotations")
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                map: M,
            ) -> Result<Self::Value, M::Error> {
                let fields =
                    Fields::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                Ok(LegJointPose {
                    left_hip_deg: fields.left_hip_deg,
                    left_knee_deg: fields.left_knee_deg,
                    left_ankle_deg: fields.left_ankle_deg,
                    right_hip_deg: fields.right_hip_deg,
                    right_knee_deg: fields.right_knee_deg,
                    right_ankle_deg: fields.right_ankle_deg,
                    left_hip_abduction_deg: fields.left_hip_abduction_deg,
                    right_hip_abduction_deg: fields.right_hip_abduction_deg,
                })
            }
        }
        deserializer.deserialize_map(Object)
    }
}

impl LegJointPose {
    /// Check all authored leg rotations (flexion and optional hip abduction) before evaluating a model.
    ///
    /// # Errors
    /// Non-finite or out-of-range rotation of either leg's hip, knee or ankle.
    pub fn validate(&self) -> Result<(), Refusal> {
        for (label, degrees) in self.rotations().into_iter().chain([
            ("upperleg01.L abduction", self.left_hip_abduction_deg),
            ("upperleg01.R abduction", self.right_hip_abduction_deg),
        ]) {
            Refusal::finite(&format!("{label} leg rotation"), degrees)?;
            if !(-180.0..=180.0).contains(&degrees) {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("{label} leg rotation {degrees}° is outside −180–180°"),
                ));
            }
        }
        Ok(())
    }

    fn rotations(self) -> [(&'static str, f64); 6] {
        [
            ("upperleg01.L", self.left_hip_deg),
            ("upperleg01.R", self.right_hip_deg),
            ("lowerleg01.L", self.left_knee_deg),
            ("lowerleg01.R", self.right_knee_deg),
            ("foot.L", self.left_ankle_deg),
            ("foot.R", self.right_ankle_deg),
        ]
    }
}

/// Absolute abduction of each arm from vertical, using the source model's left/right bone names.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct ArmPose {
    /// Left arm angle from vertical, in degrees, 0..=180.
    pub left_abduction_deg: f64,
    /// Right arm angle from vertical, in degrees, 0..=180.
    pub right_abduction_deg: f64,
}

// The public JSON contract names both sides. A derived struct deserializer also accepts a
// positional sequence, which would silently assign left/right meaning to an undocumented array.
impl<'de> Deserialize<'de> for ArmPose {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            left_abduction_deg: f64,
            right_abduction_deg: f64,
        }
        struct Object;
        impl<'de> serde::de::Visitor<'de> for Object {
            type Value = ArmPose;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object with left_abduction_deg and right_abduction_deg")
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                map: M,
            ) -> Result<Self::Value, M::Error> {
                let fields =
                    Fields::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                Ok(ArmPose {
                    left_abduction_deg: fields.left_abduction_deg,
                    right_abduction_deg: fields.right_abduction_deg,
                })
            }
        }
        deserializer.deserialize_map(Object)
    }
}

impl ArmPose {
    /// Check both absolute arm angles before evaluating a model.
    ///
    /// # Errors
    /// Non-finite or out-of-range abduction of either arm.
    pub fn validate(&self) -> Result<(), Refusal> {
        for (side, deg) in [
            ("left", self.left_abduction_deg),
            ("right", self.right_abduction_deg),
        ] {
            if !(0.0..=180.0).contains(&deg) {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("{side} arm abduction {deg}° is outside 0–180°"),
                ));
            }
        }
        Ok(())
    }
}

/// Independent elbow flexion from straight in each arm's source rest bend plane.
///
/// The geometric range is 0–180 degrees; it does not establish an anatomical or contact-safe pose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct ElbowPose {
    /// Left elbow flexion from straight, in degrees, 0..=180.
    pub left_flexion_deg: f64,
    /// Right elbow flexion from straight, in degrees, 0..=180.
    pub right_flexion_deg: f64,
}

// The public JSON contract names both sides. A derived struct deserializer also accepts a
// positional sequence, which would silently assign left/right meaning to an undocumented array.
impl<'de> Deserialize<'de> for ElbowPose {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            left_flexion_deg: f64,
            right_flexion_deg: f64,
        }
        struct Object;
        impl<'de> serde::de::Visitor<'de> for Object {
            type Value = ElbowPose;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str("an object with left_flexion_deg and right_flexion_deg")
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                map: M,
            ) -> Result<Self::Value, M::Error> {
                let fields =
                    Fields::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                Ok(ElbowPose {
                    left_flexion_deg: fields.left_flexion_deg,
                    right_flexion_deg: fields.right_flexion_deg,
                })
            }
        }
        deserializer.deserialize_map(Object)
    }
}

impl ElbowPose {
    /// Check both authored elbow angles before evaluating a model.
    ///
    /// # Errors
    /// Non-finite flexion or a geometric angle outside the inclusive 0–180 degree range.
    pub fn validate(&self) -> Result<(), Refusal> {
        for (side, deg) in [
            ("left", self.left_flexion_deg),
            ("right", self.right_flexion_deg),
        ] {
            Refusal::finite(&format!("{side} elbow flexion"), deg)?;
            if !(0.0..=180.0).contains(&deg) {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("{side} elbow flexion {deg}° is outside 0–180°"),
                ));
            }
        }
        Ok(())
    }
}

/// Authored rotations of the two thumb roots in their source bones' rest frames.
///
/// Each vector is an axis multiplied by an angle in radians, with magnitude at most π.
/// These controls move the existing `finger1-1.L/R` joints and their descendants; they neither
/// trim the hand nor establish a measured or anatomically qualified hand pose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize)]
pub struct ThumbPose {
    /// Left thumb's source-local rotation vector, in radians.
    pub left_rotation_vector_rad: [f64; 3],
    /// Right thumb's source-local rotation vector, in radians.
    pub right_rotation_vector_rad: [f64; 3],
}

// The public JSON contract names both sides. A derived struct deserializer also accepts a
// positional sequence, which would silently assign left/right meaning to an undocumented array.
impl<'de> Deserialize<'de> for ThumbPose {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Fields {
            left_rotation_vector_rad: [f64; 3],
            right_rotation_vector_rad: [f64; 3],
        }
        struct Object;
        impl<'de> serde::de::Visitor<'de> for Object {
            type Value = ThumbPose;

            fn expecting(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(
                    "an object with left_rotation_vector_rad and right_rotation_vector_rad",
                )
            }

            fn visit_map<M: serde::de::MapAccess<'de>>(
                self,
                map: M,
            ) -> Result<Self::Value, M::Error> {
                let fields =
                    Fields::deserialize(serde::de::value::MapAccessDeserializer::new(map))?;
                Ok(ThumbPose {
                    left_rotation_vector_rad: fields.left_rotation_vector_rad,
                    right_rotation_vector_rad: fields.right_rotation_vector_rad,
                })
            }
        }
        deserializer.deserialize_map(Object)
    }
}

impl ThumbPose {
    /// Check both source-local vectors before evaluating a model.
    ///
    /// # Errors
    /// Non-finite components or a vector whose magnitude exceeds π radians.
    pub fn validate(&self) -> Result<(), Refusal> {
        checked_thumb_rotation("left", self.left_rotation_vector_rad)?;
        checked_thumb_rotation("right", self.right_rotation_vector_rad)?;
        Ok(())
    }
}

fn checked_thumb_rotation(side: &str, values: [f64; 3]) -> Result<(Vec3, f64), Refusal> {
    if values.iter().any(|v| !v.is_finite()) {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            format!("{side} thumb rotation vector must contain only finite radians"),
        ));
    }
    // Scaling avoids overflowing large finite inputs or losing nonzero subnormal rotations.
    let scale = values.iter().fold(0.0_f64, |a, v| a.max(v.abs()));
    let angle = if scale == 0.0 {
        0.0
    } else {
        let [x, y, z] = values.map(|v| v / scale);
        scale * (x * x + y * y + z * z).sqrt()
    };
    if angle > std::f64::consts::PI {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!("{side} thumb rotation magnitude {angle} exceeds pi radians"),
        ));
    }
    Ok((Vec3::new(values[0], values[1], values[2]), angle))
}

/// Anatomical hand-posture preset for sleeve donning (`ftx-default-bolero-collider-hand-pose-2ilu`).
///
/// `Open` keeps Anny's default rest hand posture (zero hand-bone deltas). `Tucked` adducts the
/// thumb chain (`finger1-1..finger1-3`) along the palm/forearm axis and gently separates the outer
/// finger bases (`finger4-1`, `finger5-1`) using each body's own rest-pose bone directions so hand
/// girth and radial reach stay compact for long-sleeve wrapping without self-intersection across
/// infant-to-adult cohorts under either LBS or DQS skinning.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandPose {
    /// Default neutral open hand (unmodified Anny rest hand posture).
    #[default]
    Open,
    /// Compact sleeve-donning posture with thumb adducted alongside the palm.
    Tucked,
}

impl HandPose {
    /// Returns `true` for the default open hand posture.
    #[must_use]
    pub const fn is_open(self) -> bool {
        matches!(self, Self::Open)
    }

    /// Stable CLI/report identifier (`"open"` or `"tucked"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Open => "open",
            Self::Tucked => "tucked",
        }
    }

    /// Parses `"open"` or `"tucked"`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "open" => Some(Self::Open),
            "tucked" => Some(Self::Tucked),
            _ => None,
        }
    }
}

/// A drape pose.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    /// Abduction of both arms from vertical (degrees, 0–180); `None` keeps the rest arms.
    pub arm_abduction_deg: Option<f64>,
    /// Optional absolute left/right angles overriding the common arm abduction.
    pub arm_pose: Option<ArmPose>,
    /// Optional absolute flexion from straight in each source rest bend plane. This retains
    /// upper-arm alignment and overrides the lower-arm part of `straight_arms`.
    pub elbow_pose: Option<ElbowPose>,
    /// Leg posture.
    pub legs: Legs,
    /// Fraction of the selected leg rotations, 0..=1. Arms are not scaled by this control.
    pub leg_fraction: f64,
    /// Optional independent absolute joint rotations, overriding `legs` and `leg_fraction`.
    pub leg_joint_pose: Option<LegJointPose>,
    /// Straighten both elbows (and the upper arm's twist segment) onto the upper arm's line.
    pub straight_arms: bool,
    /// Hand posture preset (`Open` default preserves legacy poses bit-for-bit).
    pub hand_pose: HandPose,
}

impl Pose {
    /// The drape's default arm abduction (spec 02 `A_POSE_DEG`).
    pub const A_POSE_DEG: f64 = 35.0;
    /// Report identity for the straight-arm reference pose used to fit tape measurements.
    pub const TAPE_FIT_POSE_NAME: &'static str = "standard_straight_arm_drape_35_degrees";
    /// Arms up for ride-up checks.
    pub const ARMS_UP_DEG: f64 = 150.0;

    /// The rest pose (identity deltas).
    #[must_use]
    pub fn rest() -> Self {
        Self {
            arm_abduction_deg: None,
            arm_pose: None,
            elbow_pose: None,
            legs: Legs::Standing,
            leg_fraction: 1.0,
            leg_joint_pose: None,
            straight_arms: false,
            hand_pose: HandPose::Open,
        }
    }

    /// Standing, arms at `deg` from vertical.
    #[must_use]
    pub fn a_pose(deg: f64) -> Self {
        Self {
            arm_abduction_deg: Some(deg),
            arm_pose: None,
            elbow_pose: None,
            legs: Legs::Standing,
            leg_fraction: 1.0,
            leg_joint_pose: None,
            straight_arms: false,
            hand_pose: HandPose::Open,
        }
    }

    /// Standing, arms at [`Pose::ARMS_UP_DEG`].
    #[must_use]
    pub fn arms_up() -> Self {
        Self::a_pose(Self::ARMS_UP_DEG)
    }

    /// Seated, arms in the A-pose.
    #[must_use]
    pub fn seated() -> Self {
        Self {
            arm_abduction_deg: Some(Self::A_POSE_DEG),
            arm_pose: None,
            elbow_pose: None,
            legs: Legs::Seated,
            leg_fraction: 1.0,
            leg_joint_pose: None,
            straight_arms: false,
            hand_pose: HandPose::Open,
        }
    }

    /// Squatting, arms in the A-pose.
    #[must_use]
    pub fn squat() -> Self {
        Self {
            arm_abduction_deg: Some(Self::A_POSE_DEG),
            arm_pose: None,
            elbow_pose: None,
            legs: Legs::Squat,
            leg_fraction: 1.0,
            leg_joint_pose: None,
            straight_arms: false,
            hand_pose: HandPose::Open,
        }
    }

    /// The drape's pose: standing, arms at [`Pose::A_POSE_DEG`] and straight.
    #[must_use]
    pub fn drape() -> Self {
        Self {
            straight_arms: true,
            ..Self::a_pose(Self::A_POSE_DEG)
        }
    }

    /// Return a copy of this pose with the requested [`HandPose`].
    #[must_use]
    pub const fn with_hand_pose(mut self, hand_pose: HandPose) -> Self {
        self.hand_pose = hand_pose;
        self
    }

    /// Check authored arm/elbow angles and independent leg flexion before evaluating a model.
    ///
    /// # Errors
    /// Non-finite or out-of-range arm abduction, elbow flexion or leg fraction.
    pub fn validate(&self) -> Result<(), Refusal> {
        if let Some(deg) = self.arm_abduction_deg
            && !(0.0..=180.0).contains(&deg)
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("arm abduction {deg}° is outside 0–180°"),
            ));
        }
        if let Some(arms) = self.arm_pose {
            arms.validate()?;
        }
        if let Some(elbows) = self.elbow_pose {
            elbows.validate()?;
        }
        if let Some(legs) = self.leg_joint_pose {
            legs.validate()?;
        }
        if !(0.0..=1.0).contains(&self.leg_fraction) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("leg fraction {} is outside 0–1", self.leg_fraction),
            ));
        }
        Ok(())
    }

    /// Apply a symmetric outward hip abduction angle (degrees, −180..=180) on top of the current
    /// leg posture and fraction. Zero leaves `leg_joint_pose` unchanged so default poses stay
    /// bit-identical.
    ///
    /// # Errors
    /// Non-finite or out-of-range angle, invalid base pose, or an already-populated
    /// `leg_joint_pose`.
    pub fn with_hip_abduction_deg(mut self, deg: f64) -> Result<Self, Refusal> {
        Refusal::finite("hip abduction", deg)?;
        if !(-180.0..=180.0).contains(&deg) {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("hip abduction {deg}° is outside −180–180°"),
            ));
        }
        self.validate()?;
        if deg == 0.0 {
            return Ok(self);
        }
        if self.leg_joint_pose.is_some() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "cannot combine symmetric hip_abduction_deg with an explicit leg_joint_pose",
            ));
        }
        let (hip, knee, ankle) = match self.legs {
            Legs::Standing => (0.0, 0.0, 0.0),
            Legs::Seated => (-90.0 * self.leg_fraction, 90.0 * self.leg_fraction, 0.0),
            Legs::Squat => (
                -100.0 * self.leg_fraction,
                110.0 * self.leg_fraction,
                -10.0 * self.leg_fraction,
            ),
        };
        self.leg_joint_pose = Some(LegJointPose {
            left_hip_deg: hip,
            left_knee_deg: knee,
            left_ankle_deg: ankle,
            right_hip_deg: hip,
            right_knee_deg: knee,
            right_ankle_deg: ankle,
            left_hip_abduction_deg: deg,
            right_hip_abduction_deg: deg,
        });
        self.validate()?;
        Ok(self)
    }
}

/// One joint rotation: a bone turned about its head by `angle` (radians) about `axis` (unit, rest-pose
/// world frame).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JointRotation {
    /// Bone index.
    pub bone: usize,
    /// Axis in the rest pose's world frame.
    pub axis: Vec3,
    /// Angle (radians).
    pub angle: f64,
}

const SEATED: [(&str, f64); 4] = [
    ("upperleg01.L", -90.0),
    ("upperleg01.R", -90.0),
    ("lowerleg01.L", 90.0),
    ("lowerleg01.R", 90.0),
];

const SQUAT: [(&str, f64); 6] = [
    ("upperleg01.L", -100.0),
    ("upperleg01.R", -100.0),
    ("lowerleg01.L", 110.0),
    ("lowerleg01.R", 110.0),
    ("foot.L", -10.0),
    ("foot.R", -10.0),
];

fn bone(model: &AnnyModel, label: &str) -> Result<usize, Refusal> {
    model.bone_index(label).ok_or_else(|| {
        Refusal::new(
            RefusalCode::InvalidDocument,
            format!("the body model has no bone {label}"),
        )
    })
}

fn validate_rest_frames(model: &AnnyModel, rest: &RestBody) -> Result<(), Refusal> {
    let count = model.data().header.counts.bones;
    if rest.bone_frames.len() != count || model.data().header.labels.bones.len() != count {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "rest bone frames and model bone labels must match the model's bone count",
        ));
    }
    if rest
        .bone_frames
        .iter()
        .any(|f| !f.t.is_finite() || f.m.rows.iter().flatten().any(|v| !v.is_finite()))
    {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            "a rest bone frame holds a non-finite number",
        ));
    }
    Ok(())
}

fn rest_bone_dir(rest: &RestBody, bone_idx: usize, label: &str) -> Result<Vec3, Refusal> {
    let raw = rest.bone_frames[bone_idx].m.col(1);
    let norm = raw.norm();
    if !(norm.is_finite() && norm > 0.0) {
        return Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            format!("bone {label} has a degenerate rest axis"),
        ));
    }
    Ok(raw / norm)
}

/// The joint rotations of `pose` on this rest body, in a fixed order (arms L, R; upper-arm alignment
/// and elbow controls L, R; then legs).
///
/// # Errors
/// [`RefusalCode::OutOfRange`] for an abduction outside 0–180°; [`RefusalCode::InvalidDocument`] when
/// the model lacks a posed bone or `rest.bone_frames` disagrees with the model;
/// [`RefusalCode::NonFinite`] for non-finite rest frames; [`RefusalCode::DegenerateGeometry`] for a
/// degenerate arm bone axis, undefined abduction plane or an authored bend without a rest plane.
pub fn joint_rotations(
    model: &AnnyModel,
    rest: &RestBody,
    pose: &Pose,
) -> Result<Vec<JointRotation>, Refusal> {
    pose.validate()?;
    validate_rest_frames(model, rest)?;
    let mut out = Vec::new();
    let angles = pose.arm_pose.map_or([pose.arm_abduction_deg; 2], |arms| {
        [
            Some(arms.left_abduction_deg),
            Some(arms.right_abduction_deg),
        ]
    });
    for (label, deg) in ["upperarm01.L", "upperarm01.R"].into_iter().zip(angles) {
        let Some(deg) = deg else { continue };
        let b = bone(model, label)?;
        let d = rest_bone_dir(rest, b, label)?;
        let theta0 = det::acos((-d.z).clamp(-1.0, 1.0));
        let angle = theta0 - deg.to_radians();
        let axis_raw = d.cross(Vec3::new(0.0, 0.0, -1.0));
        let axis_norm = axis_raw.norm();
        if axis_norm <= 1e-12 {
            if angle.abs() <= 1e-12 {
                continue;
            }
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("bone {label} is vertical and has no unique abduction plane"),
            ));
        }
        out.push(JointRotation {
            bone: b,
            axis: axis_raw / axis_norm,
            angle,
        });
    }
    if pose.straight_arms || pose.elbow_pose.is_some() {
        let flexion = pose.elbow_pose.map_or([None; 2], |elbows| {
            [
                Some(elbows.left_flexion_deg),
                Some(elbows.right_flexion_deg),
            ]
        });
        for (side, flexion) in ["L", "R"].into_iter().zip(flexion) {
            let dir = |label: &str| -> Result<(usize, Vec3), Refusal> {
                let full = format!("{label}.{side}");
                let b = bone(model, &full)?;
                Ok((b, rest_bone_dir(rest, b, &full)?))
            };
            let ((_, d1), (b2, d2), (b3, d3)) =
                (dir("upperarm01")?, dir("upperarm02")?, dir("lowerarm01")?);
            for (b, from, to, flexion) in [(b2, d2, d1, None), (b3, d3, d2, flexion)] {
                let axis = from.cross(to);
                if axis.norm() > 1e-12 {
                    let rest_angle = det::acos(from.dot(to).clamp(-1.0, 1.0));
                    // Explicit zero keeps the legacy straightening arithmetic and signed zeros.
                    let angle = match flexion {
                        Some(deg) if deg != 0.0 => rest_angle - deg.to_radians(),
                        _ => rest_angle,
                    };
                    out.push(JointRotation {
                        bone: b,
                        axis: axis.normalized(),
                        angle,
                    });
                } else if pose.elbow_pose.is_some()
                    && (from.dot(to) < 0.0 || flexion.is_some_and(|deg| deg != 0.0))
                {
                    return Err(Refusal::new(
                        RefusalCode::DegenerateGeometry,
                        format!(
                            "{side} arm has no unique source rest plane for the authored elbow pose"
                        ),
                    ));
                }
            }
        }
    }
    if let Some(legs) = pose.leg_joint_pose {
        let flex_axis = Vec3::new(1.0, 0.0, 0.0);
        for (label, degrees) in legs.rotations() {
            let b = bone(model, label)?;
            let local_axis = rest.bone_frames[b].m.transpose().mul_vec(flex_axis);
            if !(local_axis.norm().is_finite() && local_axis.norm() > 0.0) {
                return Err(Refusal::new(
                    RefusalCode::DegenerateGeometry,
                    format!("bone {label} has no finite source axis for its leg rotation"),
                ));
            }
            let abduction = match label {
                "upperleg01.L" => Some((Vec3::new(0.0, -1.0, 0.0), legs.left_hip_abduction_deg)),
                "upperleg01.R" => Some((Vec3::new(0.0, 1.0, 0.0), legs.right_hip_abduction_deg)),
                _ => None,
            };
            match abduction {
                Some((abd_axis, abd_deg)) if abd_deg != 0.0 => {
                    let local_abd = rest.bone_frames[b].m.transpose().mul_vec(abd_axis);
                    if !(local_abd.norm().is_finite() && local_abd.norm() > 0.0) {
                        return Err(Refusal::new(
                            RefusalCode::DegenerateGeometry,
                            format!("bone {label} has no finite source axis for its hip abduction"),
                        ));
                    }
                    if degrees == 0.0 {
                        out.push(JointRotation {
                            bone: b,
                            axis: abd_axis,
                            angle: abd_deg.to_radians(),
                        });
                    } else {
                        let q = quat_mul(
                            axis_quat(flex_axis, degrees.to_radians()),
                            axis_quat(abd_axis, abd_deg.to_radians()),
                        );
                        let v = Vec3::new(q[1], q[2], q[3]);
                        let s = v.norm();
                        if s > 0.0 {
                            out.push(JointRotation {
                                bone: b,
                                axis: v * (1.0 / s),
                                angle: 2.0 * det::atan2(s, q[0]),
                            });
                        }
                    }
                }
                _ => {
                    // Omitted and explicitly zero leg rotations preserve untouched identity deltas.
                    if degrees != 0.0 {
                        out.push(JointRotation {
                            bone: b,
                            axis: flex_axis,
                            angle: degrees.to_radians(),
                        });
                    }
                }
            }
        }
    } else {
        let legs: &[(&str, f64)] = match pose.legs {
            Legs::Standing => &[],
            Legs::Seated => &SEATED,
            Legs::Squat => &SQUAT,
        };
        for &(label, deg) in legs {
            out.push(JointRotation {
                bone: bone(model, label)?,
                axis: Vec3::new(1.0, 0.0, 0.0),
                angle: deg.to_radians() * pose.leg_fraction,
            });
        }
    }
    if pose.hand_pose == HandPose::Tucked {
        append_tucked_hand_rotations(model, rest, &mut out)?;
    }
    Ok(out)
}

/// Deterministic anatomical sleeve-donning hand posture (`HandPose::Tucked`): adducts the thumb
/// chain (`finger1-1..finger1-3`) toward the palm centerline + gentle palmar opposition, and adds
/// slight outer-finger web separation (`finger4-1`, `finger5-1`) so infant-to-adult hands stay
/// compact and self-intersection-free under both LBS and DQS.
fn append_tucked_hand_rotations(
    model: &AnnyModel,
    rest: &RestBody,
    out: &mut Vec<JointRotation>,
) -> Result<(), Refusal> {
    let push_toward =
        |out: &mut Vec<JointRotation>, bone_idx: usize, from: Vec3, to: Vec3, max_deg: f64| {
            let axis = from.cross(to);
            let norm = axis.norm();
            if norm > 1e-12 {
                let full_angle = det::acos(from.dot(to).clamp(-1.0, 1.0));
                let angle = full_angle.min(max_deg.to_radians());
                if angle > 1e-12 {
                    out.push(JointRotation {
                        bone: bone_idx,
                        axis: axis / norm,
                        angle,
                    });
                }
            }
        };

    for side in ["L", "R"] {
        let dir = |name: &str| -> Result<(usize, Vec3), Refusal> {
            let full = format!("{name}.{side}");
            let idx = bone(model, &full)?;
            Ok((idx, rest_bone_dir(rest, idx, &full)?))
        };
        let (_, m1) = dir("metacarpal1")?;
        let (_, palm_dir) = dir("metacarpal2")?;
        let (_, m4) = dir("metacarpal4")?;
        let palm_cross = m1.cross(m4);
        let palm_norm = palm_cross.norm();
        let palm_inward = if palm_norm > 1e-12 {
            let sign = if side == "R" { 1.0 } else { -1.0 };
            (palm_cross / palm_norm) * sign
        } else {
            Vec3::ZERO
        };

        // Thumb chain: keep finger1-1 (thenar web) modest at 10° and incline slightly palmar
        // (+0.30..0.50 palm_inward) so the distal thumb clears finger2-1 cleanly across every age
        // cohort under both LBS and DQS without self-intersection.
        let (f11, d11) = dir("finger1-1")?;
        let (f12, d12) = dir("finger1-2")?;
        let (f13, d13) = dir("finger1-3")?;
        let target_base = (palm_dir + palm_inward * 0.30).normalized();
        let target_mid = (palm_dir + palm_inward * 0.50).normalized();
        let target_tip = (palm_dir + palm_inward * 0.30).normalized();
        push_toward(out, f11, d11, target_base, 10.0);
        push_toward(out, f12, d12, target_mid, 16.0);
        push_toward(out, f13, d13, target_tip, 8.0);

        // Gentle ulnar separation on finger4-1 / finger5-1 so infant/toddler finger webs
        // (finger3-1 / finger4-1) remain strictly non-intersecting under both LBS and DQS.
        let (_, d31) = dir("finger3-1")?;
        let (f41, d41) = dir("finger4-1")?;
        let (f51, d51) = dir("finger5-1")?;
        let away4 = (d41 - d31).normalized();
        if away4.norm() > 1e-12 {
            push_toward(out, f41, d41, (d41 + away4 * 0.35).normalized(), 8.0);
        }
        let away5 = (d51 - d41).normalized();
        if away5.norm() > 1e-12 {
            push_toward(out, f51, d51, (d51 + away5 * 0.30).normalized(), 6.0);
        }
    }
    Ok(())
}

#[derive(Clone, Copy)]
struct ThumbRotation {
    bone: usize,
    vector: Vec3,
    angle: f64,
}

fn thumb_local_rotations(
    model: &AnnyModel,
    rest: &RestBody,
    thumbs: &ThumbPose,
) -> Result<Vec<ThumbRotation>, Refusal> {
    let rotations = [
        (
            "finger1-1.L",
            checked_thumb_rotation("left", thumbs.left_rotation_vector_rad)?,
        ),
        (
            "finger1-1.R",
            checked_thumb_rotation("right", thumbs.right_rotation_vector_rad)?,
        ),
    ];
    validate_rest_frames(model, rest)?;
    let mut out = Vec::with_capacity(2);
    for (label, (vector, angle)) in rotations {
        if angle != 0.0 {
            out.push(ThumbRotation {
                bone: bone(model, label)?,
                vector,
                angle,
            });
        }
    }
    Ok(out)
}

fn local_joint_vector(rest: &RestBody, joint: JointRotation, t: f64) -> Vec3 {
    let axis = rest.bone_frames[joint.bone]
        .m
        .transpose()
        .mul_vec(joint.axis);
    axis * (joint.angle * t)
}

/// The existing pose's joints followed by nonzero left/right thumb-root rotations.
///
/// Thumb axes are expressed in the rest pose's world frame for inspection. Use
/// [`pose_rotation_vectors_with_thumbs`] for source-local vectors: the admitted rest frames
/// have float32 roll roundoff, so transposing a reported axis is not an exact inverse.
///
/// # Errors
/// As [`joint_rotations`] and [`ThumbPose::validate`]; malformed rest-frame dimensions,
/// non-finite rest frames, missing requested thumb bones or a degenerate transformed axis.
pub fn joint_rotations_with_thumbs(
    model: &AnnyModel,
    rest: &RestBody,
    pose: &Pose,
    thumbs: &ThumbPose,
) -> Result<Vec<JointRotation>, Refusal> {
    let thumbs = thumb_local_rotations(model, rest, thumbs)?;
    let mut out = joint_rotations(model, rest, pose)?;
    for thumb in thumbs {
        let r = thumb.vector;
        let local_axis = Vec3::new(r.x / thumb.angle, r.y / thumb.angle, r.z / thumb.angle);
        let world_axis = rest.bone_frames[thumb.bone].m.mul_vec(local_axis);
        let norm = world_axis.norm();
        if !(norm.is_finite() && norm > 0.0) {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                "a thumb's rest frame does not define a finite rotation axis",
            ));
        }
        out.push(JointRotation {
            bone: thumb.bone,
            axis: world_axis / norm,
            angle: thumb.angle,
        });
    }
    Ok(out)
}

// None preserves an untouched identity delta, including its signed-zero representation.
// Existing joints keep axis_local * (angle * t); authored thumb vectors scale directly in
// their source-local frame. Neither route round-trips thumb vectors through R_restᵀ R_rest.
fn source_pose_vectors_with_thumbs(
    model: &AnnyModel,
    rest: &RestBody,
    pose: &Pose,
    t: f64,
    thumbs: &ThumbPose,
) -> Result<Vec<Option<Vec3>>, Refusal> {
    let thumbs = thumb_local_rotations(model, rest, thumbs)?;
    let mut out = vec![None; rest.bone_frames.len()];
    for joint in joint_rotations(model, rest, pose)? {
        out[joint.bone] = Some(local_joint_vector(rest, joint, t));
    }
    for thumb in thumbs {
        out[thumb.bone] = Some(thumb.vector * t);
    }
    Ok(out)
}

/// Full-pose source-local rotation vectors, one per bone; untouched bones contain zero.
///
/// The vectors can be retained as source coordinates for continuous pose interpolation.
/// Thumb vectors are the authored values, without a world-axis round trip.
///
/// # Errors
/// As [`joint_rotations`] and [`ThumbPose::validate`]; malformed rest-frame dimensions,
/// non-finite rest frames or a missing requested thumb bone.
pub fn pose_rotation_vectors_with_thumbs(
    model: &AnnyModel,
    rest: &RestBody,
    pose: &Pose,
    thumbs: &ThumbPose,
) -> Result<Vec<Vec3>, Refusal> {
    Ok(
        source_pose_vectors_with_thumbs(model, rest, pose, 1.0, thumbs)?
            .into_iter()
            .map(|v| v.unwrap_or(Vec3::ZERO))
            .collect(),
    )
}

/// Local-bone deltas with authored thumb-root rotations, ramped from rest by `t`.
///
/// All-zero thumb controls preserve [`pose_deltas`] exactly. Other joints retain the same
/// arithmetic and untouched bones retain identity; descendants follow ordinary forward kinematics.
///
/// # Errors
/// As [`pose_rotation_vectors_with_thumbs`]; [`RefusalCode::OutOfRange`] for `t` outside 0–1.
pub fn pose_deltas_with_thumbs(
    model: &AnnyModel,
    rest: &RestBody,
    pose: &Pose,
    t: f64,
    thumbs: &ThumbPose,
) -> Result<Vec<Affine>, Refusal> {
    if !(0.0..=1.0).contains(&t) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!("pose ramp fraction {t} is outside 0–1"),
        ));
    }
    Ok(
        source_pose_vectors_with_thumbs(model, rest, pose, t, thumbs)?
            .into_iter()
            .map(|v| v.map_or(Affine::IDENTITY, |r| Affine::from_rotvec(r, Vec3::ZERO)))
            .collect(),
    )
}

/// Local-bone deltas for [`AnnyModel::pose`]: `pose` reached a fraction `t` of the way from rest.
///
/// # Errors
/// As [`joint_rotations`]; [`RefusalCode::OutOfRange`] for `t` outside 0–1.
pub fn pose_deltas(
    model: &AnnyModel,
    rest: &RestBody,
    pose: &Pose,
    t: f64,
) -> Result<Vec<Affine>, Refusal> {
    if !(0.0..=1.0).contains(&t) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!("pose ramp fraction {t} is outside 0–1"),
        ));
    }
    let mut deltas = vec![Affine::IDENTITY; rest.bone_frames.len()];
    for j in joint_rotations(model, rest, pose)? {
        let r = local_joint_vector(rest, j, t);
        deltas[j.bone] = Affine::from_rotvec(r, Vec3::ZERO);
    }
    Ok(deltas)
}

/// A trunk posture: a forward bend, a turn and a side bend, spread over the five spine bones (`spine05`, next to
/// the pelvis, up to `spine01` under the neck). Degrees about the rest pose's world axes (z up, the wearer facing
/// −y): `flexion_deg` tips the upper body forward (about +x), `twist_deg` turns it to the wearer's left (about +z),
/// `lateral_deg` bends it to the wearer's left (about +y). The pelvis and legs stay put; the arms, neck and head
/// ride on the spine. A modelling posture for draping, not a measured range of motion: the shares below put a
/// bend mostly low in the back, a turn mostly high, a side bend evenly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TorsoPose {
    /// Forward bend (degrees; negative leans back).
    #[serde(default)]
    pub flexion_deg: f64,
    /// Turn to the wearer's left (degrees; negative turns right).
    #[serde(default)]
    pub twist_deg: f64,
    /// Side bend to the wearer's left (degrees; negative bends right).
    #[serde(default)]
    pub lateral_deg: f64,
}

/// The spine bones a trunk posture rotates, pelvis upward.
pub const SPINE_BONES: [&str; 5] = ["spine05", "spine04", "spine03", "spine02", "spine01"];
const FLEXION_SHARES: [f64; 5] = [0.30, 0.25, 0.20, 0.15, 0.10];
const TWIST_SHARES: [f64; 5] = [0.10, 0.15, 0.20, 0.25, 0.30];
const LATERAL_SHARES: [f64; 5] = [0.20; 5];
/// Largest magnitudes admitted for flexion, twist and side bend (degrees). Beyond them a standing body's surface
/// folds into itself long before a garment can be judged on it; a request past them is refused, not clamped.
pub const TORSO_LIMITS_DEG: [f64; 3] = [90.0, 60.0, 40.0];

impl TorsoPose {
    /// # Errors
    /// [`RefusalCode::OutOfRange`] for a non-finite angle or one past [`TORSO_LIMITS_DEG`].
    pub fn validate(&self) -> Result<(), Refusal> {
        for ((name, value), limit) in [
            ("flexion_deg", self.flexion_deg),
            ("twist_deg", self.twist_deg),
            ("lateral_deg", self.lateral_deg),
        ]
        .into_iter()
        .zip(TORSO_LIMITS_DEG)
        {
            if !(value.is_finite() && value.abs() <= limit) {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("torso {name} {value} must be finite and within ±{limit}°"),
                ));
            }
        }
        Ok(())
    }
}

// Quaternions [w, x, y, z]: a rotation of `angle` about a unit `axis`, and the Hamilton product (b first, then a).
fn axis_quat(axis: Vec3, angle: f64) -> [f64; 4] {
    let (s, c) = det::sin_cos(angle / 2.0);
    [c, axis.x * s, axis.y * s, axis.z * s]
}
fn quat_mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}

/// The spine bones' rotations for a trunk posture: on each bone its share of the side bend, then of the forward
/// bend, then of the turn, combined into one rotation about a world axis. Neutral angles give no rotation.
///
/// # Errors
/// As [`TorsoPose::validate`]; [`RefusalCode::InvalidDocument`] when the model lacks a spine bone.
pub fn torso_rotations(
    model: &AnnyModel,
    torso: &TorsoPose,
) -> Result<Vec<JointRotation>, Refusal> {
    torso.validate()?;
    let mut out = Vec::new();
    for (i, label) in SPINE_BONES.into_iter().enumerate() {
        let q = quat_mul(
            axis_quat(
                Vec3::new(0.0, 0.0, 1.0),
                (torso.twist_deg * TWIST_SHARES[i]).to_radians(),
            ),
            quat_mul(
                axis_quat(
                    Vec3::new(1.0, 0.0, 0.0),
                    (torso.flexion_deg * FLEXION_SHARES[i]).to_radians(),
                ),
                axis_quat(
                    Vec3::new(0.0, 1.0, 0.0),
                    (torso.lateral_deg * LATERAL_SHARES[i]).to_radians(),
                ),
            ),
        );
        let v = Vec3::new(q[1], q[2], q[3]);
        let s = v.norm();
        // No rotation on this bone: nothing to look up (a neutral torso works on a model without a spine).
        if s == 0.0 {
            continue;
        }
        out.push(JointRotation {
            bone: bone(model, label)?,
            axis: v * (1.0 / s),
            angle: 2.0 * det::atan2(s, q[0]),
        });
    }
    Ok(out)
}

/// [`pose_deltas`] with a trunk posture on the spine bones, both ramped from rest by `t`. A neutral posture
/// returns [`pose_deltas`] exactly.
///
/// # Errors
/// As [`pose_deltas`] and [`torso_rotations`].
pub fn pose_deltas_with_torso(
    model: &AnnyModel,
    rest: &RestBody,
    pose: &Pose,
    t: f64,
    torso: &TorsoPose,
) -> Result<Vec<Affine>, Refusal> {
    let mut deltas = pose_deltas(model, rest, pose, t)?;
    for j in torso_rotations(model, torso)? {
        deltas[j.bone] = Affine::from_rotvec(local_joint_vector(rest, j, t), Vec3::ZERO);
    }
    Ok(deltas)
}

/// Body parameters with a nappy of size `s` added to `params`' local changes
/// (`buttocks-volume-incr` += s, `hip-scale-depth-incr` += s/2).
///
/// # Errors
/// [`RefusalCode::OutOfRange`] for a negative or non-finite `s` or a local-change vector of the wrong
/// length; [`RefusalCode::InvalidDocument`] when the model lacks the two local changes.
pub fn nappy_local_changes(
    model: &AnnyModel,
    params: &BodyParams,
    s: f64,
) -> Result<BodyParams, Refusal> {
    if !(s.is_finite() && s >= 0.0) {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!("nappy size {s} must be finite and non-negative"),
        ));
    }
    let n = model.data().header.labels.local_changes.len();
    if params.local_changes.len() != n {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!(
                "{} local changes given; the model has {n}",
                params.local_changes.len()
            ),
        ));
    }
    let mut out = params.clone();
    for (label, k) in [("buttocks-volume-incr", 1.0), ("hip-scale-depth-incr", 0.5)] {
        let i = model.local_change_index(label).ok_or_else(|| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("the body model has no local change {label}"),
            )
        })?;
        out.local_changes[i] += k * s;
    }
    Ok(out)
}

/// Checks of a skin mesh.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SkinReport {
    /// Closed shells left out (eyes, tongue).
    pub shells_dropped: usize,
    /// Triangles in the shells left out.
    pub triangles_dropped: usize,
    /// Enclosed volume (m³; positive = outward winding).
    pub volume: f64,
    /// Surface area (m²).
    pub area: f64,
    /// Smallest triangle area (m²).
    pub min_triangle_area: f64,
}

/// The skin: a closed, outward-wound triangle mesh (metres) with each vertex's index in the source mesh.
#[derive(Clone, Debug)]
pub struct SkinMesh {
    /// Vertex positions.
    pub vertices: Vec<Vec3>,
    /// Triangles (outward winding).
    pub triangles: Vec<[usize; 3]>,
    /// Index of each vertex in the source mesh.
    pub source_vertex: Vec<usize>,
    /// Bone roots selected for removal and centroid capping, in policy order.
    pub trim_roots: Vec<String>,
    /// How [`crate::clothing_collider`] pressed shallow skin folds apart, when the posed skin crossed itself.
    pub folds: Option<crate::skin_folds::FoldRepair>,
    /// Checks.
    pub report: SkinReport,
}

/// Relative enclosed-volume change (`|(posed - rest) / rest|`) above which linear-blend-skinning
/// joint collapse or expansion is flagged as an advisory in `pose_geometry` and `body_contact_proxy`.
pub const LBS_VOLUME_CHANGE_ADVISORY_FRACTION: f64 = 0.03;

/// Default candidate-pair budget for [`SkinMesh::audit_self_intersections`] and [`body_pose_geometry_json`].
pub const DEFAULT_POSE_AUDIT_PAIR_BUDGET: usize = 1_000_000;

/// Exact self-intersection summary for a closed skin or trimmed collider mesh.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SkinIntersectionAudit {
    /// Unique overlapping triangle-AABB pairs tested (`a < b`).
    pub pairs_tested: usize,
    /// Number of triangle pairs intersecting beyond a shared indexed vertex or edge.
    pub intersecting_pairs: usize,
    /// Lexicographically first intersecting face pair `[a, b]` (`a < b`), if any.
    pub first_intersecting_pair: Option<[usize; 2]>,
}

/// Rest-to-posed volume change and surface self-intersection diagnostics for a posed skin or
/// trimmed clothing collider. This is geometric mesh telemetry, not a soft-tissue or fit proof.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoseGeometryReport {
    /// Rest-pose enclosed volume (m³).
    pub rest_volume_m3: f64,
    /// Posed enclosed volume (m³).
    pub posed_volume_m3: f64,
    /// Signed relative change `(posed_volume_m3 - rest_volume_m3) / rest_volume_m3`.
    pub volume_change_fraction: f64,
    /// True when `|volume_change_fraction| > LBS_VOLUME_CHANGE_ADVISORY_FRACTION` (3 %),
    /// indicating linear-blend-skinning joint volume change without soft-tissue conservation.
    pub lbs_volume_loss_advisory: bool,
    /// Posed surface area (m²).
    pub posed_area_m2: f64,
    /// Exact self-intersection audit of the posed surface.
    pub self_intersections: SkinIntersectionAudit,
}

#[derive(Clone, Copy)]
enum BvhKind {
    Leaf { start: usize, end: usize },
    Branch { left: usize, right: usize },
}

#[derive(Clone, Copy)]
struct BvhNode {
    lo: Vec3,
    hi: Vec3,
    kind: BvhKind,
}

fn box_overlaps(a: (Vec3, Vec3), b: (Vec3, Vec3)) -> bool {
    a.0.x <= b.1.x
        && b.0.x <= a.1.x
        && a.0.y <= b.1.y
        && b.0.y <= a.1.y
        && a.0.z <= b.1.z
        && b.0.z <= a.1.z
}

fn build_bvh(
    order: &mut [usize],
    base: usize,
    boxes: &[(Vec3, Vec3)],
    mids: &[Vec3],
    nodes: &mut Vec<BvhNode>,
) -> usize {
    let (lo, hi) = order.iter().fold(
        (
            Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
            Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
        ),
        |(lo, hi), &f| {
            let (blo, bhi) = boxes[f];
            (
                Vec3::new(lo.x.min(blo.x), lo.y.min(blo.y), lo.z.min(blo.z)),
                Vec3::new(hi.x.max(bhi.x), hi.y.max(bhi.y), hi.z.max(bhi.z)),
            )
        },
    );
    if order.len() <= 8 {
        let idx = nodes.len();
        nodes.push(BvhNode {
            lo,
            hi,
            kind: BvhKind::Leaf {
                start: base,
                end: base + order.len(),
            },
        });
        return idx;
    }
    let (c_lo, c_hi) = order.iter().fold(
        (
            Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
            Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
        ),
        |(lo, hi), &f| {
            let m = mids[f];
            (
                Vec3::new(lo.x.min(m.x), lo.y.min(m.y), lo.z.min(m.z)),
                Vec3::new(hi.x.max(m.x), hi.y.max(m.y), hi.z.max(m.z)),
            )
        },
    );
    let ext = [c_hi.x - c_lo.x, c_hi.y - c_lo.y, c_hi.z - c_lo.z];
    let axis = if ext[0] >= ext[1] && ext[0] >= ext[2] {
        0
    } else if ext[1] >= ext[2] {
        1
    } else {
        2
    };
    let coord = |v: Vec3| match axis {
        0 => v.x,
        1 => v.y,
        _ => v.z,
    };
    order.sort_by(|&a, &b| coord(mids[a]).total_cmp(&coord(mids[b])).then(a.cmp(&b)));
    let mid = order.len() / 2;
    let idx = nodes.len();
    nodes.push(BvhNode {
        lo,
        hi,
        kind: BvhKind::Leaf { start: 0, end: 0 },
    });
    let (left_slice, right_slice) = order.split_at_mut(mid);
    let left = build_bvh(left_slice, base, boxes, mids, nodes);
    let right = build_bvh(right_slice, base + mid, boxes, mids, nodes);
    nodes[idx].kind = BvhKind::Branch { left, right };
    idx
}

/// Candidate pairs tested and every triangle pair `[a, b]` (`a < b`, lexicographic) that meets beyond a
/// shared indexed vertex or edge.
pub(crate) fn self_crossings(
    vertices: &[Vec3],
    triangles: &[[usize; 3]],
    max_pairs: usize,
) -> Result<(usize, Vec<[usize; 2]>), Refusal> {
    validate_mesh(vertices, triangles)?;
    let mut crossings = Vec::new();
    if triangles.len() < 2 {
        return Ok((0, crossings));
    }
    let mut boxes = Vec::with_capacity(triangles.len());
    let mut mids = Vec::with_capacity(triangles.len());
    for t in triangles {
        let [a, b, c] = t.map(|i| vertices[i]);
        let lo = Vec3::new(
            a.x.min(b.x).min(c.x),
            a.y.min(b.y).min(c.y),
            a.z.min(b.z).min(c.z),
        );
        let hi = Vec3::new(
            a.x.max(b.x).max(c.x),
            a.y.max(b.y).max(c.y),
            a.z.max(b.z).max(c.z),
        );
        boxes.push((lo, hi));
        mids.push((lo + hi) * 0.5);
    }
    let mut order: Vec<usize> = (0..triangles.len()).collect();
    let mut nodes = Vec::with_capacity(triangles.len() / 2 + 2);
    let root = build_bvh(&mut order, 0, &boxes, &mids, &mut nodes);
    let mut stack = Vec::with_capacity(64);
    let mut candidates = Vec::new();
    let mut pairs_tested = 0usize;
    for (a, &bounds) in boxes.iter().enumerate() {
        candidates.clear();
        stack.clear();
        stack.push(root);
        while let Some(node_idx) = stack.pop() {
            let node = nodes[node_idx];
            if !box_overlaps(bounds, (node.lo, node.hi)) {
                continue;
            }
            match node.kind {
                BvhKind::Leaf { start, end } => {
                    for &b in &order[start..end] {
                        if b > a && box_overlaps(bounds, boxes[b]) {
                            candidates.push(b);
                        }
                    }
                }
                BvhKind::Branch { left, right } => {
                    stack.push(right);
                    stack.push(left);
                }
            }
        }
        candidates.sort_unstable();
        for &b in &candidates {
            if pairs_tested == max_pairs {
                return Err(Refusal::new(
                    RefusalCode::BudgetExceeded,
                    format!(
                        "skin self-intersection audit exceeds its {max_pairs} candidate-pair budget"
                    ),
                )
                .repair("increase the explicit audit budget or inspect a smaller surface"));
            }
            pairs_tested += 1;
            if indexed_triangle_pair(vertices, triangles[a], triangles[b]).is_some() {
                crossings.push([a, b]);
            }
        }
    }
    Ok((pairs_tested, crossings))
}

impl SkinMesh {
    /// Explicit scope of the collision approximation; this does not qualify physical contact.
    #[must_use]
    pub fn contact_proxy_basis(&self) -> serde_json::Value {
        let mut basis = serde_json::json!({
            "policy": "dominant_bone_region_caps/1",
            "selected_trim_roots": self.trim_roots,
            "generated_cap_vertices": self.source_vertex.iter().filter(|&&i| i == usize::MAX).count(),
            "source_vertices_moved": self.folds.is_some(),
            "physical_qualification": false,
            "scope": "clothing collision only; full measurement and display skin retained; no hand, foot or facial-contact qualification"
        });
        if let Some(folds) = &self.folds {
            basis["skin_folds"] = serde_json::json!(folds);
        }
        basis
    }

    /// Area, volume and smallest triangle again, after vertices moved. The topology is unchanged.
    pub(crate) fn remeasure(&mut self) {
        let origin = self.vertices[self.triangles[0][0]];
        let (mut volume, mut area, mut min_area) = (0.0, 0.0, f64::INFINITY);
        for t in &self.triangles {
            let [a, b, c] = t.map(|i| self.vertices[i] - origin);
            volume += a.cross(b).dot(c) / 6.0;
            let ar = 0.5 * (b - a).cross(c - a).norm();
            area += ar;
            min_area = min_area.min(ar);
        }
        self.report.volume = volume;
        self.report.area = area;
        self.report.min_triangle_area = min_area;
    }

    /// [`Self::contact_proxy_basis`] augmented with rest-vs-posed enclosed-volume change diagnostics
    /// (`rest_volume_m3`, `posed_volume_m3`, `volume_change_fraction`, `lbs_volume_loss_advisory`).
    #[must_use]
    pub fn contact_proxy_basis_with_rest(&self, rest_skin: &Self) -> serde_json::Value {
        self.contact_proxy_basis_with_rest_and_skinning(rest_skin, crate::SkinningMode::LinearBlend)
    }

    /// As [`Self::contact_proxy_basis_with_rest`], additionally recording `"skinning": "dqs"` when
    /// posed with [`crate::SkinningMode::DualQuaternion`] (default LBS output stays bit-identical).
    #[must_use]
    pub fn contact_proxy_basis_with_rest_and_skinning(
        &self,
        rest_skin: &Self,
        skinning: crate::SkinningMode,
    ) -> serde_json::Value {
        let mut basis = self.contact_proxy_basis();
        if !skinning.is_lbs()
            && let Some(obj) = basis.as_object_mut()
        {
            obj.insert("skinning".into(), serde_json::json!(skinning.as_str()));
        }
        let rest_v = rest_skin.report.volume;
        let posed_v = self.report.volume;
        if rest_v.is_finite() && rest_v > 0.0 && posed_v.is_finite() {
            let frac = (posed_v - rest_v) / rest_v;
            if frac.is_finite()
                && let Some(obj) = basis.as_object_mut()
            {
                obj.insert("rest_volume_m3".into(), serde_json::json!(rest_v));
                obj.insert("posed_volume_m3".into(), serde_json::json!(posed_v));
                obj.insert("volume_change_fraction".into(), serde_json::json!(frac));
                obj.insert(
                    "lbs_volume_loss_advisory".into(),
                    serde_json::json!(frac.abs() > LBS_VOLUME_CHANGE_ADVISORY_FRACTION),
                );
            }
        }
        basis
    }

    /// Exact self-intersection audit of this mesh in lexicographic `(a, b)` face order (`a < b`).
    ///
    /// # Errors
    /// [`RefusalCode::OutOfRange`] for a zero candidate-pair budget; [`RefusalCode::BudgetExceeded`]
    /// if overlapping AABB pairs exceed `max_pairs`; or mesh validation refusals from
    /// [`ftx_core::intersection::validate_mesh`].
    pub fn audit_self_intersections(
        &self,
        max_pairs: usize,
    ) -> Result<SkinIntersectionAudit, Refusal> {
        if max_pairs == 0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "skin self-intersection audit requires a positive candidate-pair budget",
            ));
        }
        let (pairs_tested, crossings) = self_crossings(&self.vertices, &self.triangles, max_pairs)?;
        Ok(SkinIntersectionAudit {
            pairs_tested,
            intersecting_pairs: crossings.len(),
            first_intersecting_pair: crossings.first().copied(),
        })
    }

    /// Rest-to-posed volume change and exact self-intersection diagnostics against `rest_skin`.
    ///
    /// # Errors
    /// [`RefusalCode::NonFinite`] if `rest_skin`'s volume is not finite and positive or the derived
    /// volume fraction is non-finite; or refusals of [`Self::audit_self_intersections`].
    pub fn pose_geometry_against_rest(
        &self,
        rest_skin: &Self,
        max_pairs: usize,
    ) -> Result<PoseGeometryReport, Refusal> {
        let rest_volume_m3 = rest_skin.report.volume;
        let posed_volume_m3 = self.report.volume;
        if !(rest_volume_m3.is_finite() && rest_volume_m3 > 0.0 && posed_volume_m3.is_finite()) {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "rest and posed skin volumes must be finite and rest volume positive",
            ));
        }
        let volume_change_fraction = (posed_volume_m3 - rest_volume_m3) / rest_volume_m3;
        if !volume_change_fraction.is_finite() {
            return Err(Refusal::new(
                RefusalCode::NonFinite,
                "derived rest-to-posed volume change fraction is not finite",
            ));
        }
        let self_intersections = self.audit_self_intersections(max_pairs)?;
        Ok(PoseGeometryReport {
            rest_volume_m3,
            posed_volume_m3,
            volume_change_fraction,
            lbs_volume_loss_advisory: volume_change_fraction.abs()
                > LBS_VOLUME_CHANGE_ADVISORY_FRACTION,
            posed_area_m2: self.report.area,
            self_intersections,
        })
    }

    /// Wavefront OBJ text (metres, z up, 17 significant digits; 1-based indices).
    #[must_use]
    pub fn to_obj(&self) -> String {
        use std::fmt::Write;
        let mut s = String::with_capacity(64 * (self.vertices.len() + self.triangles.len()));
        let _ = writeln!(
            s,
            "# FrankenTextiles skin mesh (metres, z up, the body faces -y)"
        );
        for v in &self.vertices {
            let _ = writeln!(s, "v {:.17e} {:.17e} {:.17e}", v.x, v.y, v.z);
        }
        for t in &self.triangles {
            let _ = writeln!(s, "f {} {} {}", t[0] + 1, t[1] + 1, t[2] + 1);
        }
        s
    }
}

fn find(root: &mut [usize], mut i: usize) -> usize {
    while root[i] != i {
        root[i] = root[root[i]];
        i = root[i];
    }
    i
}

/// The skin shell of a body mesh, checked (see the module notes).
///
/// # Errors
/// [`RefusalCode::DegenerateGeometry`] for an empty mesh, an index out of range, a degenerate triangle,
/// or a skin that is open, non-manifold or inconsistently wound; [`RefusalCode::InwardWound`] for a
/// negative enclosed volume; [`RefusalCode::NonFinite`] for a non-finite vertex or derived metric.
pub fn skin_mesh(vertices: &[Vec3], faces: &[[u32; 3]]) -> Result<SkinMesh, Refusal> {
    let degenerate = |m: String| Refusal::new(RefusalCode::DegenerateGeometry, m);
    if faces.is_empty()
        || faces
            .iter()
            .flatten()
            .any(|&i| i as usize >= vertices.len())
    {
        return Err(degenerate(
            "the body mesh is empty or indexes a missing vertex".into(),
        ));
    }
    if vertices.iter().any(|v| !v.is_finite()) {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            "the body mesh has a non-finite vertex",
        ));
    }
    // Shells: triangles connected through shared vertices.
    let mut root: Vec<usize> = (0..vertices.len()).collect();
    for f in faces {
        for k in 1..3 {
            let (a, b) = (
                find(&mut root, f[0] as usize),
                find(&mut root, f[k] as usize),
            );
            root[a.max(b)] = a.min(b);
        }
    }
    // Each shell's enclosed volume; the skin encloses the most (ties to the lowest root).
    // A fixed vertex of each component is its origin, avoiding cancellation between large
    // world-coordinate tetrahedra when a small body or internal shell is translated.
    let mut shells: BTreeMap<usize, f64> = BTreeMap::new();
    for f in faces {
        let shell = find(&mut root, f[0] as usize);
        let origin = vertices[shell];
        let [a, b, c] = f.map(|i| vertices[i as usize] - origin);
        *shells.entry(shell).or_default() += a.cross(b).dot(c) / 6.0;
    }
    let (&skin, &volume) = shells
        .iter()
        .max_by(|a, b| a.1.abs().total_cmp(&b.1.abs()).then(b.0.cmp(a.0)))
        .ok_or_else(|| degenerate("the body mesh has no triangles".into()))?;
    let mut index = vec![usize::MAX; vertices.len()];
    let (mut out_v, mut source, mut tris) = (Vec::new(), Vec::new(), Vec::new());
    for f in faces {
        if find(&mut root, f[0] as usize) != skin {
            continue;
        }
        tris.push(f.map(|i| {
            let i = i as usize;
            if index[i] == usize::MAX {
                index[i] = out_v.len();
                out_v.push(vertices[i]);
                source.push(i);
            }
            index[i]
        }));
    }
    // Every directed edge once, and its reverse once: closed, manifold, consistently wound.
    let mut directed: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for t in &tris {
        for k in 0..3 {
            *directed.entry((t[k], t[(k + 1) % 3])).or_default() += 1;
        }
    }
    if let Some((&(a, b), _)) = directed
        .iter()
        .find(|&(&(a, b), &n)| n != 1 || directed.get(&(b, a)) != Some(&1))
    {
        return Err(degenerate(format!(
            "the skin is open, non-manifold or inconsistently wound at the edge {}–{}",
            source[a], source[b]
        )));
    }
    let (mut area, mut min_area) = (0.0, f64::INFINITY);
    for t in &tris {
        let (a, b, c) = (out_v[t[0]], out_v[t[1]], out_v[t[2]]);
        let ar = 0.5 * (b - a).cross(c - a).norm();
        area += ar;
        min_area = min_area.min(ar);
    }
    if !volume.is_finite() || !area.is_finite() || !min_area.is_finite() {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            "the skin's derived area or volume is not finite",
        )
        .repair("check the body mesh units and coordinate magnitudes before retrying"));
    }
    if min_area <= 1e-14 {
        return Err(degenerate(format!(
            "the skin has a degenerate triangle (area {min_area:.3e} m²)"
        )));
    }
    if volume <= 0.0 {
        return Err(Refusal::new(
            RefusalCode::InwardWound,
            format!("the skin encloses a negative volume ({volume:.6} m³): it is wound inward"),
        ));
    }
    let (shells_dropped, triangles_dropped) = (shells.len() - 1, faces.len() - tris.len());
    Ok(SkinMesh {
        vertices: out_v,
        triangles: tris,
        source_vertex: source,
        trim_roots: Vec::new(),
        folds: None,
        report: SkinReport {
            shells_dropped,
            triangles_dropped,
            volume,
            area,
            min_triangle_area: min_area,
        },
    })
}

/// The skin without the regions skinned mostly to the given bones and their descendants (the hands and
/// feet, which no garment in scope covers and whose thin fingers and toes a coarse garment mesh cannot
/// clear), each opening closed by a fan around its centroid; checked as [`skin_mesh`].
///
/// # Errors
/// [`RefusalCode::InvalidDocument`] for an unknown bone; [`RefusalCode::DegenerateGeometry`] when an
/// opening is not a simple loop; and as [`skin_mesh`].
pub fn trimmed_skin(
    model: &AnnyModel,
    vertices: &[Vec3],
    roots: &[&str],
) -> Result<SkinMesh, Refusal> {
    let data = model.data();
    let bone_count = data.header.counts.bones;
    let parents = &data.header.labels.bone_parents;
    if parents.len() != bone_count
        || data.header.labels.bones.len() != bone_count
        || parents
            .iter()
            .enumerate()
            .any(|(j, &p)| p < -1 || (p >= 0 && p as u64 >= j as u64))
    {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "body model bone labels or hierarchy do not match header counts",
        ));
    }
    let mut cut = vec![false; parents.len()];
    for label in roots {
        let r = bone(model, label)?;
        cut[r] = true;
        for j in r + 1..parents.len() {
            if let Ok(p) = usize::try_from(parents[j])
                && cut[p]
            {
                cut[j] = true;
            }
        }
    }
    let k = data.header.counts.influences;
    let expected_weights = vertices.len().checked_mul(k);
    if vertices.len() != data.header.counts.vertices
        || k == 0
        || expected_weights != Some(data.vertex_bone_weights.len())
        || expected_weights != Some(data.vertex_bone_indices.len())
        || data
            .vertex_bone_indices
            .iter()
            .any(|&b| b as usize >= parents.len())
    {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "body mesh vertices or skinning tables do not match the body model",
        ));
    }
    if data.vertex_bone_weights.iter().any(|w| !w.is_finite()) {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            "body model skinning weights hold a non-finite number",
        ));
    }
    let dropped: Vec<bool> = (0..vertices.len())
        .map(|v| {
            let row = &data.vertex_bone_weights[v * k..(v + 1) * k];
            let best = (0..k).fold(0, |b, j| if row[j] > row[b] { j } else { b });
            cut[data.vertex_bone_indices[v * k + best] as usize]
        })
        .collect();
    let trim_roots: Vec<String> = roots.iter().map(|label| (*label).to_owned()).collect();
    trimmed_skin_with_dropped(model, vertices, &dropped, CutSkin::default(), trim_roots)
}

/// The kept parts of skin triangles that a cutting plane divides. `triangles` index the vertices of
/// [`skin_mesh`] and, from its vertex count on, `vertices`: the points where the plane meets their edges.
#[derive(Default)]
struct CutSkin {
    vertices: Vec<Vec3>,
    triangles: Vec<[usize; 3]>,
}

fn trimmed_skin_with_dropped(
    model: &AnnyModel,
    vertices: &[Vec3],
    dropped: &[bool],
    cut: CutSkin,
    trim_roots: Vec<String>,
) -> Result<SkinMesh, Refusal> {
    let data = model.data();
    let skin = skin_mesh(vertices, &data.faces)?;
    let keep = |t: &[usize; 3]| t.iter().all(|&i| !dropped[skin.source_vertex[i]]);
    let mut tris: Vec<[usize; 3]> = skin.triangles.iter().filter(|t| keep(t)).copied().collect();
    let mut verts = skin.vertices.clone();
    verts.extend(cut.vertices);
    tris.extend(cut.triangles);
    // Openings: directed edges without their reverse, chained into loops.
    let mut directed: BTreeMap<(usize, usize), usize> = BTreeMap::new();
    for t in &tris {
        for e in 0..3 {
            *directed.entry((t[e], t[(e + 1) % 3])).or_default() += 1;
        }
    }
    let mut next: BTreeMap<usize, usize> = BTreeMap::new();
    for &(a, b) in directed.keys() {
        if !directed.contains_key(&(b, a)) && next.insert(b, a).is_some() {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("the trimmed skin has a pinched opening at vertex {b}"),
            ));
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    for &s in next.keys() {
        if !seen.insert(s) {
            continue;
        }
        let mut ring = vec![s];
        let mut v = next[&s];
        while v != s {
            if !seen.insert(v) || ring.len() > next.len() {
                return Err(Refusal::new(
                    RefusalCode::DegenerateGeometry,
                    "the trimmed skin has an opening that is not a simple loop",
                ));
            }
            ring.push(v);
            v = *next.get(&v).ok_or_else(|| {
                Refusal::new(
                    RefusalCode::DegenerateGeometry,
                    "the trimmed skin has an open boundary chain",
                )
            })?;
        }
        // `next` runs along the reversed boundary, so (ring[i], ring[i+1], centre) winds outward.
        let c = verts.len();
        let centre = ring.iter().fold(Vec3::ZERO, |a, &i| a + verts[i]) / ring.len() as f64;
        verts.push(centre);
        for i in 0..ring.len() {
            tris.push([ring[i], ring[(i + 1) % ring.len()], c]);
        }
    }
    let faces: Vec<[u32; 3]> = tris
        .iter()
        .map(|t| t.map(|i| u32::try_from(i).unwrap_or(u32::MAX)))
        .collect();
    let mut out = skin_mesh(&verts, &faces)?;
    // Source indices of the original mesh (cap centres and cut edges get usize::MAX).
    out.source_vertex = out
        .source_vertex
        .iter()
        .map(|&i| skin.source_vertex.get(i).copied().unwrap_or(usize::MAX))
        .collect();
    out.trim_roots = trim_roots;
    Ok(out)
}

/// Clothing collider with the wrist/foot and paired levator05 regions capped.
/// Measurement and display callers retain the complete [`skin_mesh`]. Source vertices are never
/// moved; cap centres are explicitly synthetic. This is not an anatomical/facial-contact claim.
/// The consumer must still admit the complete result through its ordinary intersection audit.
///
/// # Errors
/// As [`trimmed_skin`]; a cap is not guaranteed to produce an admissible collider.
pub fn clothing_skin(model: &AnnyModel, vertices: &[Vec3]) -> Result<SkinMesh, Refusal> {
    clothing_skin_with_hands(model, vertices, HandCollider::Wrist)
}

/// How much of each hand the clothing collider keeps.
///
/// The reference caps the body at the wrists, so no hand takes part in contact and a sleeve that reaches
/// the hand passes through it. `Palm`, `Knuckle` and `Full` are native extensions with no reference
/// counterpart. `Palm` keeps the wrist and the four metacarpals and trims the fingers at their bases, the
/// thumb included (the rig hangs the whole thumb, its metacarpal too, on `finger1-1`). `Knuckle` cuts one
/// joint further out: it also keeps the thumb's first bone and the first phalanx of each finger, where a
/// cuff that passes the wrist first meets the hand. Both leave the outer finger joints out, so cloth
/// beyond the kept part is not resolved by contact and a sleeve that covers the fingers still crosses
/// them in the displayed body.
///
/// `Full` keeps the whole hand, so the collider and the displayed body are the same surface there. The
/// fingers of the drape pose are open. A sleeve that ends 16 mm beyond the wrist landmark drapes with it. A
/// sleeve whose end lies across the open fingers, 66 mm beyond that landmark, has not been made to start:
/// the one drape tried was refused at its start,
/// and each of six other placements looked at with `ftx place` left sleeve vertices inside the hand or the
/// sleeve crossing itself (spec 05 has the cases). No finger is a measured shape; they are the model's.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HandCollider {
    /// Capped at the wrists (the reference collider; hands left out of solver contact).
    Wrist,
    /// Wrists and the four metacarpals kept. The fingers and entire thumb are trimmed at their bases.
    Palm,
    /// As `Palm`, plus the thumb's first bone and each finger's first phalanx; capped at the second joint.
    Knuckle,
    /// The whole hand, every finger joint included; nothing of the hand is cut.
    Full,
    /// Watertight 3D convex hull enclosing each hand strictly distal to the trimmed wrist cap:
    /// canonical default so solver contact covers the displayed hand (no frame-87 wrist blind spot)
    /// with zero finger-web self-intersections across all ages (including infants).
    #[default]
    Convex,
}

impl HandCollider {
    /// Returns `true` for the reference collider, capped at the wrists.
    #[must_use]
    pub const fn is_wrist(self) -> bool {
        matches!(self, Self::Wrist)
    }

    /// Returns `true` for the canonical default convex hand-hull collider.
    #[must_use]
    pub const fn is_convex(self) -> bool {
        matches!(self, Self::Convex)
    }

    /// Stable CLI/report identifier (`"wrist"`, `"palm"`, `"knuckle"`, `"full"` or `"convex"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Wrist => "wrist",
            Self::Palm => "palm",
            Self::Knuckle => "knuckle",
            Self::Full => "full",
            Self::Convex => "convex",
        }
    }

    /// Parses `"wrist"`, `"palm"`, `"knuckle"`, `"full"` or `"convex"`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "wrist" => Some(Self::Wrist),
            "palm" => Some(Self::Palm),
            "knuckle" => Some(Self::Knuckle),
            "full" => Some(Self::Full),
            "convex" => Some(Self::Convex),
            _ => None,
        }
    }

    /// The pose line a drape report carries: the arm angle and what this collider leaves out of contact.
    /// The wrist cap keeps the reference's wording.
    #[must_use]
    pub fn drape_pose_line(self, arm_deg: f64) -> String {
        match self {
            Self::Wrist => {
                format!(
                    "drape: arms at {arm_deg}° and straight, hands and feet left out of contact"
                )
            }
            Self::Palm | Self::Knuckle => format!(
                "drape: arms at {arm_deg}° and straight, hand collider {} (outer fingers and feet left out of contact)",
                self.as_str()
            ),
            Self::Full => format!(
                "drape: arms at {arm_deg}° and straight, hand collider full (feet left out of contact)"
            ),
            Self::Convex => format!(
                "drape: arms at {arm_deg}° and straight, hand collider convex (enclosed convex hand hulls; feet left out of contact)"
            ),
        }
    }

    /// Describes an explicit left/right pair without mislabelling it as the fallback angle.
    /// An absent pair preserves the reference report wording exactly.
    #[must_use]
    pub fn drape_pose_line_with_arms(self, arm_deg: f64, arms: Option<ArmPose>) -> String {
        let Some(arms) = arms else {
            return self.drape_pose_line(arm_deg);
        };
        let angles = format!(
            "left arm at {}° and right arm at {}°, both straight",
            arms.left_abduction_deg, arms.right_abduction_deg
        );
        match self {
            Self::Wrist => format!("drape: {angles}, hands and feet left out of contact"),
            Self::Palm | Self::Knuckle => format!(
                "drape: {angles}, hand collider {} (outer fingers and feet left out of contact)",
                self.as_str()
            ),
            Self::Full => format!("drape: {angles}, hand collider full (feet left out of contact)"),
            Self::Convex => format!(
                "drape: {angles}, hand collider convex (enclosed convex hand hulls; feet left out of contact)"
            ),
        }
    }

    /// Like [`Self::drape_pose_line_with_arms`], naming the foot collider as well when feet are
    /// enclosed in convex hulls (`FootCollider::Convex`, `ftx-nts7`). With `FootCollider::Ankle`
    /// this returns the exact same wording as [`Self::drape_pose_line_with_arms`].
    #[must_use]
    pub fn drape_pose_line_with_limbs(
        self,
        arm_deg: f64,
        arms: Option<ArmPose>,
        feet: FootCollider,
    ) -> String {
        if feet.is_ankle() {
            return self.drape_pose_line_with_arms(arm_deg, arms);
        }
        let angles = match arms {
            None => format!("arms at {arm_deg}° and straight"),
            Some(arms) => format!(
                "left arm at {}° and right arm at {}°, both straight",
                arms.left_abduction_deg, arms.right_abduction_deg
            ),
        };
        match self {
            Self::Wrist => format!(
                "drape: {angles}, hands left out of contact, foot collider convex (enclosed convex foot hulls)"
            ),
            Self::Palm | Self::Knuckle => format!(
                "drape: {angles}, hand collider {} (outer fingers left out of contact), foot collider convex (enclosed convex foot hulls)",
                self.as_str()
            ),
            Self::Full => format!(
                "drape: {angles}, hand collider full, foot collider convex (enclosed convex foot hulls)"
            ),
            Self::Convex => format!(
                "drape: {angles}, hand collider convex (enclosed convex hand hulls), foot collider convex (enclosed convex foot hulls)"
            ),
        }
    }

    /// The bones whose regions are cut away from each hand, right then left. None for the whole hand.
    const fn roots(self) -> &'static [&'static str] {
        match self {
            Self::Full => &[],
            Self::Wrist | Self::Convex => &["wrist.R", "wrist.L"],
            Self::Palm => &[
                "finger1-1.R",
                "finger2-1.R",
                "finger3-1.R",
                "finger4-1.R",
                "finger5-1.R",
                "finger1-1.L",
                "finger2-1.L",
                "finger3-1.L",
                "finger4-1.L",
                "finger5-1.L",
            ],
            Self::Knuckle => &[
                "finger1-2.R",
                "finger2-2.R",
                "finger3-2.R",
                "finger4-2.R",
                "finger5-2.R",
                "finger1-2.L",
                "finger2-2.L",
                "finger3-2.L",
                "finger4-2.L",
                "finger5-2.L",
            ],
        }
    }
}

/// How much of each foot enters the drape's body collider (`ftx-nts7`).
///
/// The displayed body always has feet. `FootCollider::Ankle` keeps the reference collider (feet cut
/// at `foot.R/L` and capped, so ankle cuffs have no foot surface in solver contact). `FootCollider::Convex`
/// encloses each foot in a watertight, strictly outward 3D convex hull distal to a planar ankle cut,
/// mirroring [`HandCollider::Convex`]: zero toe-web self-intersections, 100% coverage of every displayed
/// foot triangle, and no anatomical or fit claim beyond the model's shape.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FootCollider {
    /// Capped at the ankles (the reference collider; feet left out of solver contact).
    Ankle,
    /// Watertight 3D convex hull enclosing each foot strictly distal to the trimmed ankle cap.
    #[default]
    Convex,
}

impl FootCollider {
    /// Returns `true` for the reference collider, capped at the ankles.
    #[must_use]
    pub const fn is_ankle(self) -> bool {
        matches!(self, Self::Ankle)
    }

    /// Returns `true` for the enclosed convex foot-hull collider.
    #[must_use]
    pub const fn is_convex(self) -> bool {
        matches!(self, Self::Convex)
    }

    /// Stable CLI/report identifier (`"ankle"` or `"convex"`).
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Ankle => "ankle",
            Self::Convex => "convex",
        }
    }

    /// Parses `"ankle"` or `"convex"`.
    #[must_use]
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "ankle" => Some(Self::Ankle),
            "convex" => Some(Self::Convex),
            _ => None,
        }
    }
}

/// [`clothing_skin`] with a choice of hand collider. [`HandCollider::Wrist`] is exactly `clothing_skin`.
///
/// The feet and the paired levator05 regions are capped as before. All retained source vertices stay
/// at their original positions. Each boundary loop gets one synthetic cap centre. Adjacent finger cuts
/// can share a loop. For [`HandCollider::Convex`], each hand beyond its wrist cap is enclosed in a
/// closed, outward-wound 3D convex polyhedron strictly separated from the wrist cap. Consumers still
/// admit the result through their ordinary intersection audit.
///
/// # Errors
/// As [`trimmed_skin`]: an unknown finger bone in a rig without one, or an opening that is not a simple
/// loop.
pub fn clothing_skin_with_hands(
    model: &AnnyModel,
    vertices: &[Vec3],
    hands: HandCollider,
) -> Result<SkinMesh, Refusal> {
    clothing_skin_with_limbs(model, vertices, hands, FootCollider::Ankle)
}

/// [`clothing_skin`] with explicit choices for both hand and foot colliders.
///
/// Passing [`FootCollider::Ankle`] is bit-identical to [`clothing_skin_with_hands`]. Passing
/// [`FootCollider::Convex`] encloses each foot (`foot.R/L` and toes) in a closed, outward-wound 3D
/// convex polyhedron strictly separated distal to a planar ankle cap (`+0.35 mm`), using the same
/// exact-predicate hull construction as [`HandCollider::Convex`].
///
/// # Errors
/// As [`trimmed_skin`], or if a convex limb boundary loop / hull is degenerate.
pub fn clothing_skin_with_limbs(
    model: &AnnyModel,
    vertices: &[Vec3],
    hands: HandCollider,
    feet: FootCollider,
) -> Result<SkinMesh, Refusal> {
    if hands == HandCollider::Convex || feet == FootCollider::Convex {
        return convex_limb_clothing_skin(model, vertices, hands, feet);
    }
    let mut roots = hands.roots().to_vec();
    roots.extend(["foot.R", "foot.L"]);
    roots.extend(
        ["levator05.R", "levator05.L"]
            .into_iter()
            .filter(|label| model.bone_index(label).is_some()),
    );
    trimmed_skin(model, vertices, &roots)
}

/// Classify whether triangle `triangle_index` of the displayed skin belongs to a foot, hand or forearm
/// bone subtree (`"right foot"`, `"left hand"`, `"right forearm"`, …), so a displayed-body crossing
/// refusal can name the actual limb and its repair without guessing. A forearm ends at the wrist bone, so
/// a sleeve end caught just above the hand reads as the forearm.
#[must_use]
pub fn displayed_triangle_limb_region(
    model: &AnnyModel,
    display: &SkinMesh,
    triangle_index: usize,
) -> Option<&'static str> {
    let tri = *display.triangles.get(triangle_index)?;
    let data = model.data();
    let bone_count = data.header.counts.bones;
    let parents = &data.header.labels.bone_parents;
    let k = data.header.counts.influences;
    if k == 0
        || parents.len() != bone_count
        || data.vertex_bone_weights.len() != data.header.counts.vertices.checked_mul(k)?
        || data.vertex_bone_indices.len() != data.vertex_bone_weights.len()
    {
        return None;
    }
    let dom_bone = |sv: usize| -> Option<usize> {
        if sv >= data.header.counts.vertices {
            return None;
        }
        let row = &data.vertex_bone_weights[sv * k..(sv + 1) * k];
        let best = (0..k).fold(0, |b, j| if row[j] > row[b] { j } else { b });
        Some(data.vertex_bone_indices[sv * k + best] as usize)
    };
    let mut tri_bones = [None; 3];
    for (slot, v) in tri_bones.iter_mut().zip(tri) {
        let &sv = display.source_vertex.get(v)?;
        *slot = dom_bone(sv);
    }
    let in_subtree = |root_label: &str| -> bool {
        let Some(root) = model.bone_index(root_label) else {
            return false;
        };
        tri_bones.iter().flatten().any(|&b| {
            let mut cur = b;
            for _ in 0..=bone_count {
                if cur == root {
                    return true;
                }
                let Some(&p) = parents.get(cur) else {
                    return false;
                };
                match usize::try_from(p) {
                    Ok(parent) if parent < cur => cur = parent,
                    _ => return false,
                }
            }
            false
        })
    };
    for (root, name) in [
        ("foot.R", "right foot"),
        ("foot.L", "left foot"),
        ("wrist.R", "right hand"),
        ("wrist.L", "left hand"),
        // After the hands, which hang from these.
        ("lowerarm01.R", "right forearm"),
        ("lowerarm01.L", "left forearm"),
    ] {
        if in_subtree(root) {
            return Some(name);
        }
    }
    None
}

/// How far short of the hand or foot a limb may be cut (m). The plane goes where, in this reach, it is
/// farthest from every vertex, so that the triangles it divides leave no slivers.
const LIMB_CUT_WINDOW_M: f64 = 0.004;

/// Build a collider with convex 3D polyhedron enclosures on hands (`HandCollider::Convex`) and/or
/// feet (`FootCollider::Convex`): cuts every requested limb on a flat plane at most
/// [`LIMB_CUT_WINDOW_M`] proximal to the most proximal displayed hand or foot vertex, dividing the
/// skin triangles that plane crosses, caps the opening, and appends a closed, strictly outward 3D
/// convex polyhedron enclosing 100% of everything beyond the plane (`+0.35 mm` separation). The
/// skin is covered up to the plane and the polyhedron from there on, so no displayed skin but that
/// gap is out of contact.
fn convex_limb_clothing_skin(
    model: &AnnyModel,
    vertices: &[Vec3],
    hands: HandCollider,
    feet: FootCollider,
) -> Result<SkinMesh, Refusal> {
    let data = model.data();
    let bone_count = data.header.counts.bones;
    let parents = &data.header.labels.bone_parents;
    let k = data.header.counts.influences;
    if parents.len() != bone_count
        || data.header.labels.bones.len() != bone_count
        || vertices.len() != data.header.counts.vertices
        || k == 0
        || vertices.len().checked_mul(k) != Some(data.vertex_bone_weights.len())
        || vertices.len().checked_mul(k) != Some(data.vertex_bone_indices.len())
    {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            "body mesh vertices or skinning tables do not match the body model",
        ));
    }
    let dom_bone = |src_v: usize| -> usize {
        let row = &data.vertex_bone_weights[src_v * k..(src_v + 1) * k];
        let best = (0..k).fold(0, |b, j| if row[j] > row[b] { j } else { b });
        data.vertex_bone_indices[src_v * k + best] as usize
    };
    let subtree_mask = |root_names: &[&str]| -> Result<Vec<bool>, Refusal> {
        let mut mask = vec![false; bone_count];
        for label in root_names {
            let r = bone(model, label)?;
            mask[r] = true;
            for j in r + 1..bone_count {
                if let Ok(p) = usize::try_from(parents[j])
                    && mask[p]
                {
                    mask[j] = true;
                }
            }
        }
        Ok(mask)
    };

    let mut base_roots: Vec<&str> = Vec::new();
    if hands != HandCollider::Convex {
        base_roots.extend(hands.roots().iter().copied());
    }
    if feet != FootCollider::Convex {
        base_roots.extend(["foot.R", "foot.L"]);
    }
    base_roots.extend(
        ["levator05.R", "levator05.L"]
            .into_iter()
            .filter(|label| model.bone_index(label).is_some()),
    );
    let base_cut = subtree_mask(&base_roots)?;
    let mut dropped: Vec<bool> = (0..vertices.len())
        .map(|sv| base_cut[dom_bone(sv)])
        .collect();

    let full = skin_mesh(vertices, &data.faces)?;
    let mut limb_specs: Vec<(&str, &str, &str)> = Vec::with_capacity(4);
    if hands == HandCollider::Convex {
        limb_specs.extend([
            ("wrist.R", "lowerarm02.R", "convex_hand.R"),
            ("wrist.L", "lowerarm02.L", "convex_hand.L"),
        ]);
    }
    if feet == FootCollider::Convex {
        limb_specs.extend([
            ("foot.R", "lowerleg02.R", "convex_foot.R"),
            ("foot.L", "lowerleg02.L", "convex_foot.L"),
        ]);
    }
    let mut side_hulls: Vec<(Vec<Vec3>, Vec<[usize; 3]>)> = Vec::with_capacity(limb_specs.len());
    let mut cut_skin = CutSkin::default();
    let mut trim_roots: Vec<String> = Vec::with_capacity(limb_specs.len() + base_roots.len());

    for (distal_label, parent_label, convex_label) in limb_specs {
        let distal_bone = bone(model, distal_label)?;
        let in_distal_bone = subtree_mask(&[distal_label])?;
        let distal_flag: Vec<bool> = full
            .source_vertex
            .iter()
            .map(|&sv| in_distal_bone[dom_bone(sv)])
            .collect();
        let raw_distal_verts: Vec<Vec3> = full
            .vertices
            .iter()
            .zip(&distal_flag)
            .filter_map(|(&v, &h)| h.then_some(v))
            .collect();
        // Minimal synthetic rigs can declare limb bones with zero vertices attached;
        // matching `trimmed_skin`, skip enclosing a limb that has no mesh vertices.
        if raw_distal_verts.is_empty() {
            continue;
        }
        let parent_bone = match model.bone_index(parent_label) {
            Some(idx) => idx,
            None => match usize::try_from(parents[distal_bone]) {
                Ok(parent) if parent < bone_count => parent,
                _ => bone(model, parent_label)?,
            },
        };

        // Extract the exact complete boundary loop of the `!distal_flag` proximal triangles so
        // Newell's normal matches the full circumference of the wrist/ankle section.
        let mut kept_dir: std::collections::BTreeSet<(usize, usize)> =
            std::collections::BTreeSet::new();
        for &[a, b, c] in &full.triangles {
            if !distal_flag[a] && !distal_flag[b] && !distal_flag[c] {
                kept_dir.insert((a, b));
                kept_dir.insert((b, c));
                kept_dir.insert((c, a));
            }
        }
        let mut next: BTreeMap<usize, usize> = BTreeMap::new();
        for &(u, v) in &kept_dir {
            if !kept_dir.contains(&(v, u)) {
                next.insert(v, u);
            }
        }
        let mut ring_verts: Vec<Vec3> = Vec::new();
        if let Some(&start) = next.keys().next() {
            let mut cur = start;
            for _ in 0..=next.len() {
                ring_verts.push(full.vertices[cur]);
                match next.get(&cur) {
                    Some(&nxt) if nxt != start => cur = nxt,
                    _ => break,
                }
            }
        }
        if ring_verts.len() < 3 || raw_distal_verts.len() < 4 {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!("cannot extract complete boundary ring for {distal_label}"),
            ));
        }
        let ring_center =
            ring_verts.iter().copied().fold(Vec3::ZERO, |a, b| a + b) / ring_verts.len() as f64;
        let distal_center = raw_distal_verts
            .iter()
            .copied()
            .fold(Vec3::ZERO, |a, b| a + b)
            / raw_distal_verts.len() as f64;
        let ring_idx: Vec<usize> = (0..ring_verts.len()).collect();
        let n_distal =
            crate::hand_hull::ring_normal(&ring_verts, &ring_idx, distal_center - ring_center)?;

        // The cut: short of every displayed distal vertex, in the middle of the widest gap between the
        // stations of the limb's own vertices there.
        let station: Vec<f64> = full
            .vertices
            .iter()
            .map(|&v| (v - ring_center).dot(n_distal))
            .collect();
        let s_distal_min = station
            .iter()
            .zip(&distal_flag)
            .filter_map(|(&s, &h)| h.then_some(s))
            .fold(f64::INFINITY, f64::min);
        let mut levels = vec![s_distal_min - LIMB_CUT_WINDOW_M, s_distal_min];
        levels.extend(
            station
                .iter()
                .zip(&full.source_vertex)
                .filter(|&(&s, &sv)| {
                    s > s_distal_min - LIMB_CUT_WINDOW_M
                        && s < s_distal_min
                        && dom_bone(sv) == parent_bone
                })
                .map(|(&s, _)| s),
        );
        levels.sort_by(f64::total_cmp);
        let s_cut = levels
            .windows(2)
            .fold((0.0, s_distal_min), |best, w| {
                if w[1] - w[0] > best.0 {
                    (w[1] - w[0], 0.5 * (w[0] + w[1]))
                } else {
                    best
                }
            })
            .1;

        // Everything beyond the plane that the hand or foot reaches over the skin goes to the hull.
        let mut side_dropped = distal_flag;
        loop {
            let mut grew = false;
            for t in &full.triangles {
                if t.iter().any(|&v| side_dropped[v]) {
                    for &v in t {
                        if !side_dropped[v] && station[v] > s_cut {
                            side_dropped[v] = true;
                            grew = true;
                        }
                    }
                }
            }
            if !grew {
                break;
            }
        }
        let mut enclosed_verts: Vec<Vec3> = Vec::with_capacity(raw_distal_verts.len() + 64);
        for (i, &sv) in full.source_vertex.iter().enumerate() {
            if side_dropped[i] {
                dropped[sv] = true;
                enclosed_verts.push(full.vertices[i]);
            }
        }

        // Divide the triangles the plane crosses and keep their near part, in their own winding.
        let mut crossing: BTreeMap<(usize, usize), usize> = BTreeMap::new();
        let mut on_plane = |kept: usize, gone: usize| -> usize {
            *crossing.entry((kept, gone)).or_insert_with(|| {
                let (a, b) = (full.vertices[kept], full.vertices[gone]);
                let t = (s_cut - station[kept]) / (station[gone] - station[kept]);
                cut_skin.vertices.push(a + (b - a) * t);
                full.vertices.len() + cut_skin.vertices.len() - 1
            })
        };
        for t in &full.triangles {
            for e in 0..3 {
                let [i, j, l] = [t[e], t[(e + 1) % 3], t[(e + 2) % 3]];
                match [i, j, l].map(|v| side_dropped[v]) {
                    [false, true, true] => {
                        let near = [i, on_plane(i, j), on_plane(i, l)];
                        cut_skin.triangles.push(near);
                    }
                    [false, false, true] => {
                        let (from_j, from_i) = (on_plane(j, l), on_plane(i, l));
                        cut_skin.triangles.push([i, j, from_j]);
                        cut_skin.triangles.push([i, from_j, from_i]);
                    }
                    _ => {}
                }
            }
        }
        // The polyhedron starts with the skin's outline at its own plane. The outline at the cut is
        // narrower where a foot flares, and left the skin up to 0.3 mm outside.
        let gap_m = 0.00035;
        let s_hull = s_cut + gap_m;
        let mut outline: Vec<Vec3> = Vec::new();
        for t in &full.triangles {
            for e in 0..3 {
                let (i, j) = (t[e], t[(e + 1) % 3]);
                if side_dropped[j] && station[i] < s_hull && station[j] >= s_hull {
                    let (a, b) = (full.vertices[i], full.vertices[j]);
                    let t = (s_hull - station[i]) / (station[j] - station[i]);
                    outline.push(a + (b - a) * t);
                }
            }
        }
        if outline.len() < 3 {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                format!(
                    "convex limb collider {convex_label}: the cut meets only {} edges of the skin",
                    outline.len()
                ),
            ));
        }
        let hull = crate::hand_hull::build_convex_hand_component_on_plane(
            ring_center,
            n_distal,
            s_hull,
            &outline,
            &enclosed_verts,
            gap_m,
        )?;
        side_hulls.push(hull);
        trim_roots.push(convex_label.to_owned());
    }

    trim_roots.extend(base_roots.iter().map(|r| (*r).to_owned()));
    let mut body = trimmed_skin_with_dropped(model, vertices, &dropped, cut_skin, trim_roots)?;

    let mut add_vol6 = 0.0;
    let mut add_area = 0.0;
    let mut min_area = body.report.min_triangle_area;
    for (h_verts, h_tris) in side_hulls {
        let offset = body.vertices.len();
        body.vertices.extend(h_verts);
        body.source_vertex.resize(body.vertices.len(), usize::MAX);
        for [i, j, l] in h_tris {
            let tri = [offset + i, offset + j, offset + l];
            let (a, b, c) = (
                body.vertices[tri[0]],
                body.vertices[tri[1]],
                body.vertices[tri[2]],
            );
            add_vol6 += a.dot(b.cross(c));
            let ar = 0.5 * (b - a).cross(c - a).norm();
            add_area += ar;
            min_area = min_area.min(ar);
            body.triangles.push(tri);
        }
    }
    body.report.volume += add_vol6 / 6.0;
    body.report.area += add_area;
    body.report.min_triangle_area = min_area;
    Ok(body)
}

/// The posed skin of a body: rest shape from `params`, `pose` a fraction `t` of the way from rest.
///
/// # Errors
/// As [`AnnyModel::rest`], [`pose_deltas`], [`AnnyModel::pose`] and [`skin_mesh`].
pub fn posed_skin(
    model: &AnnyModel,
    params: &BodyParams,
    pose: &Pose,
    t: f64,
) -> Result<SkinMesh, Refusal> {
    posed_skin_with_skinning(model, params, pose, t, crate::SkinningMode::LinearBlend)
}

/// Posed skin with an explicit [`crate::SkinningMode`].
///
/// # Errors
/// As [`AnnyModel::rest`], [`pose_deltas`], [`AnnyModel::pose_with_skinning`] and [`skin_mesh`].
pub fn posed_skin_with_skinning(
    model: &AnnyModel,
    params: &BodyParams,
    pose: &Pose,
    t: f64,
    skinning: crate::SkinningMode,
) -> Result<SkinMesh, Refusal> {
    let rest = model.rest(params)?;
    let deltas = pose_deltas(model, &rest, pose, t)?;
    let posed = model.pose_with_skinning(&rest, &deltas, skinning)?;
    skin_mesh(&posed.vertices, &model.data().faces)
}

/// Rest-to-posed geometry diagnostics for `ftx-body/1` (`pose_geometry`): full skin volume change
/// and self-intersections, plus the trimmed [`clothing_skin`] collider when the model carries the
/// four limb cap roots (`wrist.R/L`, `foot.R/L`).
///
/// # Errors
/// As [`skin_mesh`], [`clothing_skin`] (when limb cap roots are present), and
/// [`SkinMesh::pose_geometry_against_rest`].
pub fn body_pose_geometry_json(
    model: &AnnyModel,
    rest_vertices: &[Vec3],
    posed_vertices: &[Vec3],
    posed_skin: &SkinMesh,
) -> Result<serde_json::Value, Refusal> {
    body_pose_geometry_json_with_skinning(
        model,
        rest_vertices,
        posed_vertices,
        posed_skin,
        crate::SkinningMode::LinearBlend,
    )
}

/// Rest-to-posed geometry diagnostics for `ftx-body/1` with an explicit [`crate::SkinningMode`].
/// Default [`crate::SkinningMode::LinearBlend`] output is unchanged; [`crate::SkinningMode::DualQuaternion`]
/// records `"skinning": "dqs"` and its corresponding no-claim notice.
///
/// # Errors
/// As [`body_pose_geometry_json`].
pub fn body_pose_geometry_json_with_skinning(
    model: &AnnyModel,
    rest_vertices: &[Vec3],
    posed_vertices: &[Vec3],
    posed_skin: &SkinMesh,
    skinning: crate::SkinningMode,
) -> Result<serde_json::Value, Refusal> {
    let rest_skin = skin_mesh(rest_vertices, &model.data().faces)?;
    let skin_report =
        posed_skin.pose_geometry_against_rest(&rest_skin, DEFAULT_POSE_AUDIT_PAIR_BUDGET)?;
    let has_limb_roots = ["wrist.R", "wrist.L", "foot.R", "foot.L"]
        .iter()
        .all(|label| model.bone_index(label).is_some());
    let clothing_collider = if has_limb_roots {
        let rest_collider = clothing_skin(model, rest_vertices)?;
        let posed_collider = clothing_skin(model, posed_vertices)?;
        let report = posed_collider
            .pose_geometry_against_rest(&rest_collider, DEFAULT_POSE_AUDIT_PAIR_BUDGET)?;
        let mut value = serde_json::to_value(report).map_err(|e| {
            Refusal::new(
                RefusalCode::InvalidDocument,
                format!("pose_geometry serialization: {e}"),
            )
        })?;
        if let Some(obj) = value.as_object_mut() {
            obj.insert(
                "admissible_for_drape".into(),
                serde_json::json!(report.self_intersections.intersecting_pairs == 0),
            );
            obj.insert(
                "selected_trim_roots".into(),
                serde_json::json!(posed_collider.trim_roots),
            );
        }
        value
    } else {
        serde_json::Value::Null
    };
    let mut doc = serde_json::Map::new();
    doc.insert("skin".into(), serde_json::json!(skin_report));
    doc.insert("clothing_collider".into(), clothing_collider);
    doc.insert(
        "lbs_advisory_threshold_fraction".into(),
        serde_json::json!(LBS_VOLUME_CHANGE_ADVISORY_FRACTION),
    );
    match skinning {
        crate::SkinningMode::LinearBlend => {
            doc.insert(
                "no_claim".into(),
                serde_json::json!(
                    "Linear-blend-skinning mesh diagnostics only; neither soft-tissue volume conservation nor anatomical contact clearance is claimed."
                ),
            );
        }
        crate::SkinningMode::DualQuaternion => {
            doc.insert("skinning".into(), serde_json::json!(skinning.as_str()));
            doc.insert(
                "no_claim".into(),
                serde_json::json!(
                    "Dual-quaternion skinning mesh diagnostics only; reduces linear-blend volume collapse at deep joint bends, but neither soft-tissue volume conservation nor anatomical contact clearance is claimed."
                ),
            );
        }
    }
    Ok(serde_json::Value::Object(doc))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A source-labelled arm rig with one vertex per bone. Thumb frames are rotated relative
    /// to world axes; the children and unrelated index fingers expose FK/skin propagation.
    fn thumb_fixture() -> (AnnyModel, RestBody) {
        use crate::data::AnnyData;
        use ftx_core::Mat3;

        let labels = [
            "root",
            "upperarm01.L",
            "upperarm02.L",
            "lowerarm01.L",
            "wrist.L",
            "finger1-1.L",
            "finger1-2.L",
            "finger2-1.L",
            "upperarm01.R",
            "upperarm02.R",
            "lowerarm01.R",
            "wrist.R",
            "finger1-1.R",
            "finger1-2.R",
            "finger2-1.R",
        ];
        let parents = [-1, 0, 1, 2, 3, 4, 5, 4, 0, 8, 9, 10, 11, 12, 11];
        let n = labels.len();
        let mut frames: Vec<Affine> = (0..n)
            .map(|i| Affine {
                m: Mat3::IDENTITY,
                t: Vec3::new(i as f64 * 0.1, i as f64 * 0.02, 0.1),
            })
            .collect();
        for i in [5, 6] {
            frames[i].m = Mat3::from_rows([[0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0]]);
        }
        for i in [12, 13] {
            frames[i].m = Mat3::from_rows([[0.0, 0.0, 1.0], [0.0, 1.0, 0.0], [-1.0, 0.0, 0.0]]);
        }
        let heads: Vec<Vec3> = frames.iter().map(|f| f.t).collect();
        let tails: Vec<Vec3> = frames.iter().map(|f| f.t + f.m.col(1)).collect();
        let vertices: Vec<Vec3> = heads
            .iter()
            .map(|h| *h + Vec3::new(0.03, 0.05, 0.07))
            .collect();
        let header = serde_json::from_value(serde_json::json!({
            "schema": "ftxbody/1", "model": "synthetic", "anny_version": "test",
            "configuration": "thumb FK control", "licence": "synthetic", "package_sha256": {},
            "counts": {
                "vertices": n, "faces": 0, "bones": n, "blendshapes": 0,
                "phenotype_blendshapes": 0, "local_changes": 0, "influences": 1
            },
            "phenotype": {
                "features": [], "components": [], "anchors": {}, "exposed": [], "fixed_value": 0.5
            },
            "y_axis": [0.0, 1.0, 0.0],
            "degenerate_rotation": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            "labels": {
                "blendshapes": [], "bones": labels, "bone_parents": parents, "local_changes": []
            },
            "waist_loop_final": [], "arrays": {}
        }))
        .unwrap();
        let model = AnnyModel::from_data(AnnyData {
            header,
            template_vertices: vertices.clone(),
            faces: Vec::new(),
            blendshape_row_ptr: vec![0],
            blendshape_vertex: Vec::new(),
            blendshape_delta: Vec::new(),
            phenotype_mask: Vec::new(),
            template_bone_heads: heads.clone(),
            template_bone_tails: tails.clone(),
            bone_heads_blendshapes: Vec::new(),
            bone_tails_blendshapes: Vec::new(),
            bone_rolls: vec![Mat3::IDENTITY; n],
            vertex_bone_indices: (0..n as u32).collect(),
            vertex_bone_weights: vec![1.0; n],
            base_mesh_vertex_indices: (0..n as u32).collect(),
        })
        .unwrap();
        let rest = RestBody {
            vertices,
            bone_heads: heads,
            bone_tails: tails,
            bone_frames: frames,
        };
        (model, rest)
    }

    /// Each source elbow bends 45 degrees, with opposite handedness. The upper-arm twist
    /// segment also needs 10 degrees of alignment; all rotations share a known world X axis.
    fn elbow_fixture() -> (AnnyModel, RestBody) {
        let (model, mut rest) = thumb_fixture();
        for (bone, degrees) in [(2, -10.0_f64), (3, -55.0), (9, 10.0), (10, 55.0)] {
            rest.bone_frames[bone].m =
                ftx_core::Mat3::rotation(Vec3::new(1.0, 0.0, 0.0), degrees.to_radians());
            rest.bone_tails[bone] = rest.bone_heads[bone] + rest.bone_frames[bone].m.col(1);
        }
        (model, rest)
    }

    fn assert_delta_bits(got: &[Affine], expected: &[Affine]) {
        assert_eq!(got.len(), expected.len());
        for (a, b) in got.iter().zip(expected) {
            assert_eq!(
                a.to_rows4().map(|row| row.map(f64::to_bits)),
                b.to_rows4().map(|row| row.map(f64::to_bits))
            );
        }
    }

    /// Reuse the two independent source chains, with non-world-aligned bone frames to expose
    /// a mistaken direct local-X delta. Vertices below the ankle exercise descendant skinning.
    fn leg_fixture() -> (AnnyModel, RestBody) {
        let (model, mut rest) = thumb_fixture();
        let mut data = model.data().clone();
        for (index, label) in [
            (1, "upperleg01.L"),
            (3, "lowerleg01.L"),
            (4, "foot.L"),
            (8, "upperleg01.R"),
            (10, "lowerleg01.R"),
            (11, "foot.R"),
        ] {
            data.header.labels.bones[index] = label.into();
            rest.bone_frames[index].m = ftx_core::Mat3::rotation(
                Vec3::new(0.0, 0.0, 1.0),
                (11.0 * index as f64).to_radians(),
            );
            rest.bone_tails[index] = rest.bone_heads[index] + rest.bone_frames[index].m.col(1);
        }
        (AnnyModel::from_data(data).unwrap(), rest)
    }

    #[test]
    fn leg_joint_controls_preserve_zero_and_symmetric_posture_deltas() {
        let (model, rest) = leg_fixture();
        for (legs, angles) in [
            (Legs::Standing, [0.0, 0.0, 0.0]),
            (Legs::Seated, [-90.0, 90.0, 0.0]),
            (Legs::Squat, [-100.0, 110.0, -10.0]),
        ] {
            for fraction in [0.5, 1.0] {
                let original = Pose {
                    legs,
                    leg_fraction: fraction,
                    ..Pose::rest()
                };
                let [hip, knee, ankle] = angles.map(|value| value * fraction);
                let explicit = Pose {
                    leg_joint_pose: Some(LegJointPose {
                        left_hip_deg: hip,
                        left_knee_deg: knee,
                        left_ankle_deg: ankle,
                        right_hip_deg: hip,
                        right_knee_deg: knee,
                        right_ankle_deg: ankle,
                        ..LegJointPose::default()
                    }),
                    // An absolute joint control does not scale or add the legacy shorthand.
                    legs: Legs::Squat,
                    leg_fraction: 0.23,
                    ..Pose::rest()
                };
                for ramp in [0.0, 0.35, 1.0] {
                    let expected = pose_deltas(&model, &rest, &original, ramp).unwrap();
                    assert_delta_bits(
                        &pose_deltas(&model, &rest, &explicit, ramp).unwrap(),
                        &expected,
                    );
                    assert_delta_bits(
                        &pose_deltas_with_thumbs(
                            &model,
                            &rest,
                            &explicit,
                            ramp,
                            &ThumbPose::default(),
                        )
                        .unwrap(),
                        &expected,
                    );
                }
            }
        }
    }

    #[test]
    fn leg_joint_controls_follow_independent_world_axes_and_move_foot_descendants() {
        // An independently calculated world-X rotation, without the candidate's pose helpers.
        fn turn(point: Vec3, pivot: Vec3, degrees: f64) -> Vec3 {
            let q = point - pivot;
            let (s, c) = degrees.to_radians().sin_cos();
            pivot + Vec3::new(q.x, c * q.y - s * q.z, s * q.y + c * q.z)
        }
        let (model, rest) = leg_fixture();
        for right in [[20.0, 15.0, 5.0], [0.0, 0.0, 0.0]] {
            let left = [-30.0, 50.0, -10.0];
            let pose = Pose {
                leg_joint_pose: Some(LegJointPose {
                    left_hip_deg: left[0],
                    left_knee_deg: left[1],
                    left_ankle_deg: left[2],
                    right_hip_deg: right[0],
                    right_knee_deg: right[1],
                    right_ankle_deg: right[2],
                    ..LegJointPose::default()
                }),
                ..Pose::rest()
            };
            let joints = joint_rotations(&model, &rest, &pose).unwrap();
            for pair in joints.windows(2) {
                assert_ne!(pair[0].bone, pair[1].bone);
            }
            for ramp in [0.5, 1.0] {
                let deltas = pose_deltas(&model, &rest, &pose, ramp).unwrap();
                for skinning in [
                    crate::SkinningMode::LinearBlend,
                    crate::SkinningMode::DualQuaternion,
                ] {
                    let posed = model.pose_with_skinning(&rest, &deltas, skinning).unwrap();
                    for (index, actual) in posed.vertices.iter().enumerate() {
                        let mut expected = rest.vertices[index];
                        let (hip, knee, ankle, angles) = if index >= 8 {
                            (8, 10, 11, right)
                        } else {
                            (1, 3, 4, left)
                        };
                        if index >= ankle {
                            expected = turn(expected, rest.bone_heads[ankle], angles[2] * ramp);
                        }
                        if index >= knee {
                            expected = turn(expected, rest.bone_heads[knee], angles[1] * ramp);
                        }
                        if index >= hip {
                            expected = turn(expected, rest.bone_heads[hip], angles[0] * ramp);
                        }
                        expected -= rest.bone_heads[0];
                        assert!(
                            (*actual - expected).norm() < 2e-14,
                            "{skinning:?} vertex {index}: {actual:?} != {expected:?}"
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn leg_joint_controls_require_six_named_angles_and_valid_source_bones() {
        let value = serde_json::to_value(LegJointPose::default()).unwrap();
        for key in value.as_object().unwrap().keys() {
            let mut missing = value.clone();
            missing.as_object_mut().unwrap().remove(key);
            assert!(serde_json::from_value::<LegJointPose>(missing).is_err());
            for bad in [serde_json::Value::Null, serde_json::json!("0")] {
                let mut malformed = value.clone();
                malformed[key] = bad;
                assert!(serde_json::from_value::<LegJointPose>(malformed).is_err());
            }
            for bad in [-180.01, 180.01] {
                let mut invalid = value.clone();
                invalid[key] = serde_json::json!(bad);
                let pose: LegJointPose = serde_json::from_value(invalid).unwrap();
                assert_eq!(pose.validate().unwrap_err().code, RefusalCode::OutOfRange);
            }
        }
        for malformed in [
            serde_json::json!([0, 0, 0, 0, 0, 0]),
            serde_json::json!("0,0,0,0,0,0"),
            {
                let mut extra = value.clone();
                extra["left_knee_flexion"] = serde_json::json!(0);
                extra
            },
        ] {
            assert!(serde_json::from_value::<LegJointPose>(malformed).is_err());
        }
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let mut controls = LegJointPose::default();
            for index in 0..6 {
                match index {
                    0 => controls.left_hip_deg = bad,
                    1 => controls.left_knee_deg = bad,
                    2 => controls.left_ankle_deg = bad,
                    3 => controls.right_hip_deg = bad,
                    4 => controls.right_knee_deg = bad,
                    _ => controls.right_ankle_deg = bad,
                }
                assert_eq!(
                    controls.validate().unwrap_err().code,
                    RefusalCode::NonFinite
                );
                controls = LegJointPose::default();
            }
        }
        let (model, rest) = leg_fixture();
        let pose = Pose {
            leg_joint_pose: Some(LegJointPose::default()),
            ..Pose::rest()
        };
        let mut data = model.data().clone();
        data.header.labels.bones[4] = "unlabelled-left-foot".into();
        let missing = AnnyModel::from_data(data).unwrap();
        assert_eq!(
            joint_rotations(&missing, &rest, &pose).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        let mut degenerate = rest.clone();
        degenerate.bone_frames[4].m = ftx_core::Mat3::from_rows([[0.0; 3]; 3]);
        assert_eq!(
            joint_rotations(&model, &degenerate, &pose)
                .unwrap_err()
                .code,
            RefusalCode::DegenerateGeometry
        );
    }

    #[test]
    fn leg_hip_abduction_splays_thighs_outward_and_omits_zero_from_json() {
        let default_json = serde_json::to_value(LegJointPose::default()).unwrap();
        assert!(default_json.get("left_hip_abduction_deg").is_none());
        assert!(default_json.get("right_hip_abduction_deg").is_none());

        let abducted = LegJointPose {
            left_hip_abduction_deg: 6.0,
            right_hip_abduction_deg: 4.5,
            ..LegJointPose::default()
        };
        let encoded = serde_json::to_value(abducted).unwrap();
        assert_eq!(encoded["left_hip_abduction_deg"], serde_json::json!(6.0));
        assert_eq!(encoded["right_hip_abduction_deg"], serde_json::json!(4.5));
        let decoded: LegJointPose = serde_json::from_value(encoded).unwrap();
        assert_eq!(decoded, abducted);

        for bad in [f64::NAN, f64::INFINITY, -180.01, 180.01] {
            let p_l = LegJointPose {
                left_hip_abduction_deg: bad,
                ..LegJointPose::default()
            };
            let p_r = LegJointPose {
                right_hip_abduction_deg: bad,
                ..LegJointPose::default()
            };
            assert!(p_l.validate().is_err());
            assert!(p_r.validate().is_err());
        }

        let (model, mut rest) = leg_fixture();
        // Place vertices 4 (left foot) and 11 (right foot) 0.35 m below their respective hip
        // pivots so positive abduction splays the left leg outward (+X) and right leg outward (-X).
        rest.vertices[4] = rest.bone_heads[1] + Vec3::new(0.0, 0.0, -0.35);
        rest.vertices[11] = rest.bone_heads[8] + Vec3::new(0.0, 0.0, -0.35);
        let pose = Pose {
            leg_joint_pose: Some(abducted),
            ..Pose::rest()
        };
        let deltas = pose_deltas(&model, &rest, &pose, 1.0).unwrap();
        let posed = model
            .pose_with_skinning(&rest, &deltas, crate::SkinningMode::LinearBlend)
            .unwrap();
        let left_expected = rest.bone_heads[1]
            + Vec3::new(
                0.35 * 6.0_f64.to_radians().sin(),
                0.0,
                -0.35 * 6.0_f64.to_radians().cos(),
            )
            - rest.bone_heads[0];
        let right_expected = rest.bone_heads[8]
            + Vec3::new(
                -0.35 * 4.5_f64.to_radians().sin(),
                0.0,
                -0.35 * 4.5_f64.to_radians().cos(),
            )
            - rest.bone_heads[0];
        assert!(
            (posed.vertices[4] - left_expected).norm() < 2e-14,
            "left leg abduction mismatch: got={:?} expected={:?}",
            posed.vertices[4],
            left_expected
        );
        assert!(
            (posed.vertices[11] - right_expected).norm() < 2e-14,
            "right leg abduction mismatch: got={:?} expected={:?}",
            posed.vertices[11],
            right_expected
        );
        assert!(posed.vertices[4].x > rest.vertices[4].x - rest.bone_heads[0].x + 0.03);
        assert!(posed.vertices[11].x < rest.vertices[11].x - rest.bone_heads[0].x - 0.02);

        // Negative abduction brings both thighs inward toward the midline.
        let adducted = Pose {
            leg_joint_pose: Some(LegJointPose {
                left_hip_abduction_deg: -5.0,
                right_hip_abduction_deg: -5.0,
                ..LegJointPose::default()
            }),
            ..Pose::rest()
        };
        let add_deltas = pose_deltas(&model, &rest, &adducted, 1.0).unwrap();
        let add_posed = model
            .pose_with_skinning(&rest, &add_deltas, crate::SkinningMode::LinearBlend)
            .unwrap();
        assert!(add_posed.vertices[4].x < rest.vertices[4].x - rest.bone_heads[0].x - 0.02);
        assert!(add_posed.vertices[11].x > rest.vertices[11].x - rest.bone_heads[0].x + 0.02);

        // Combined flexion + abduction emits one composed rotation per hip bone (flexion after
        // abduction, R_flex * R_abd) so seated thighs point forward (-Y) while still splaying outward.
        let combined = Pose {
            leg_joint_pose: Some(LegJointPose {
                left_hip_deg: -90.0,
                right_hip_deg: -90.0,
                left_hip_abduction_deg: 10.0,
                right_hip_abduction_deg: 6.0,
                ..LegJointPose::default()
            }),
            ..Pose::rest()
        };
        let joints = joint_rotations(&model, &rest, &combined).unwrap();
        assert_eq!(joints.len(), 2);
        assert_ne!(joints[0].bone, joints[1].bone);
        let comb_deltas = pose_deltas(&model, &rest, &combined, 1.0).unwrap();
        let comb_posed = model
            .pose_with_skinning(&rest, &comb_deltas, crate::SkinningMode::LinearBlend)
            .unwrap();
        let (tl, pl) = ((-90.0_f64).to_radians(), 10.0_f64.to_radians());
        let (tr, pr) = ((-90.0_f64).to_radians(), 6.0_f64.to_radians());
        let comb_left_expected = rest.bone_heads[1]
            + Vec3::new(
                0.35 * pl.sin(),
                0.35 * pl.cos() * tl.sin(),
                -0.35 * pl.cos() * tl.cos(),
            )
            - rest.bone_heads[0];
        let comb_right_expected = rest.bone_heads[8]
            + Vec3::new(
                -0.35 * pr.sin(),
                0.35 * pr.cos() * tr.sin(),
                -0.35 * pr.cos() * tr.cos(),
            )
            - rest.bone_heads[0];
        assert!(
            (comb_posed.vertices[4] - comb_left_expected).norm() < 2e-14,
            "combined left flexion+abduction mismatch: got={:?} expected={:?}",
            comb_posed.vertices[4],
            comb_left_expected
        );
        assert!(
            (comb_posed.vertices[11] - comb_right_expected).norm() < 2e-14,
            "combined right flexion+abduction mismatch: got={:?} expected={:?}",
            comb_posed.vertices[11],
            comb_right_expected
        );
        assert!(
            comb_posed.vertices[4].y < rest.bone_heads[1].y - rest.bone_heads[0].y - 0.30
                && comb_posed.vertices[4].x > rest.bone_heads[1].x - rest.bone_heads[0].x + 0.05
        );
        assert!(
            comb_posed.vertices[11].y < rest.bone_heads[8].y - rest.bone_heads[0].y - 0.30
                && comb_posed.vertices[11].x < rest.bone_heads[8].x - rest.bone_heads[0].x - 0.03
        );

        // Pose::with_hip_abduction_deg preserves None at 0, combines with seated/squat leg_fraction,
        // and refuses out-of-range angles or overwriting an explicit leg_joint_pose.
        assert_eq!(
            Pose::drape().with_hip_abduction_deg(0.0).unwrap(),
            Pose::drape()
        );
        let seated_splayed = Pose {
            legs: Legs::Seated,
            leg_fraction: 0.5,
            ..Pose::drape()
        }
        .with_hip_abduction_deg(6.0)
        .unwrap();
        assert_eq!(
            seated_splayed.leg_joint_pose,
            Some(LegJointPose {
                left_hip_deg: -45.0,
                left_knee_deg: 45.0,
                left_ankle_deg: 0.0,
                right_hip_deg: -45.0,
                right_knee_deg: 45.0,
                right_ankle_deg: 0.0,
                left_hip_abduction_deg: 6.0,
                right_hip_abduction_deg: 6.0,
            })
        );
        assert!(seated_splayed.with_hip_abduction_deg(3.0).is_err());
        assert!(Pose::drape().with_hip_abduction_deg(181.0).is_err());
        assert!(Pose::drape().with_hip_abduction_deg(f64::NAN).is_err());
    }

    #[test]
    fn zero_elbow_controls_preserve_straight_pose_and_thumb_bits() {
        let (model, rest) = elbow_fixture();
        let thumbs = ThumbPose {
            left_rotation_vector_rad: [0.2, -0.1, 0.05],
            right_rotation_vector_rad: [-0.1, 0.2, -0.05],
        };
        for original in [
            Pose::drape(),
            Pose {
                arm_pose: Some(ArmPose {
                    left_abduction_deg: 20.0,
                    right_abduction_deg: 80.0,
                }),
                ..Pose::drape()
            },
        ] {
            for zero in [0.0, -0.0] {
                let authored = Pose {
                    elbow_pose: Some(ElbowPose {
                        left_flexion_deg: zero,
                        right_flexion_deg: zero,
                    }),
                    ..original
                };
                assert_eq!(
                    joint_rotations(&model, &rest, &authored).unwrap(),
                    joint_rotations(&model, &rest, &original).unwrap()
                );
                for t in [0.0, 0.37, 1.0] {
                    assert_delta_bits(
                        &pose_deltas(&model, &rest, &authored, t).unwrap(),
                        &pose_deltas(&model, &rest, &original, t).unwrap(),
                    );
                    assert_delta_bits(
                        &pose_deltas_with_thumbs(&model, &rest, &authored, t, &thumbs).unwrap(),
                        &pose_deltas_with_thumbs(&model, &rest, &original, t, &thumbs).unwrap(),
                    );
                }
            }
        }
    }

    #[test]
    fn elbow_flexion_uses_absolute_independent_source_planes() {
        let (model, rest) = elbow_fixture();
        let pose = Pose {
            elbow_pose: Some(ElbowPose {
                left_flexion_deg: 90.0,
                right_flexion_deg: 30.0,
            }),
            ..Pose::rest()
        };
        let joints = joint_rotations(&model, &rest, &pose).unwrap();
        assert_eq!(joints.len(), 4);
        assert_eq!(
            joints
                .iter()
                .map(|joint| joint.bone)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            joints.len(),
            "each bone must have one delta, not a discarded additional elbow turn"
        );
        let deltas = pose_deltas(&model, &rest, &pose, 1.0).unwrap();
        for mode in [
            crate::SkinningMode::LinearBlend,
            crate::SkinningMode::DualQuaternion,
        ] {
            let posed = model.pose_with_skinning(&rest, &deltas, mode).unwrap();
            for (upper, lower, expected) in [
                (1, 3, Vec3::new(0.0, 0.0, -1.0)),
                (8, 10, Vec3::new(0.0, 3.0_f64.sqrt() * 0.5, 0.5)),
            ] {
                assert!(
                    (posed.bone_poses[upper].m.col(1) - Vec3::new(0.0, 1.0, 0.0)).norm() < 1e-14
                );
                assert!(
                    (posed.bone_poses[lower].m.col(1) - expected).norm() < 1e-14,
                    "{mode:?} lower-arm direction"
                );
            }
        }
        let mut folded = pose;
        folded.elbow_pose = Some(ElbowPose {
            left_flexion_deg: 180.0,
            right_flexion_deg: 0.0,
        });
        let folded = model
            .pose(&rest, &pose_deltas(&model, &rest, &folded, 1.0).unwrap())
            .unwrap();
        assert!((folded.bone_poses[3].m.col(1) - Vec3::new(0.0, -1.0, 0.0)).norm() < 1e-14);
        assert!((folded.bone_poses[10].m.col(1) - Vec3::new(0.0, 1.0, 0.0)).norm() < 1e-14);
    }

    #[test]
    fn elbow_flexion_moves_the_complete_forearm_and_thumb_descendants() {
        let (model, rest) = elbow_fixture();
        let thumbs = ThumbPose {
            left_rotation_vector_rad: [0.2, 0.1, -0.1],
            right_rotation_vector_rad: [-0.1, 0.2, 0.1],
        };
        let straight = Pose {
            elbow_pose: Some(ElbowPose::default()),
            ..Pose::rest()
        };
        let flexed = Pose {
            elbow_pose: Some(ElbowPose {
                left_flexion_deg: 90.0,
                right_flexion_deg: 0.0,
            }),
            ..straight
        };
        let turn = Affine::from_rotvec(
            Vec3::new(-std::f64::consts::FRAC_PI_2, 0.0, 0.0),
            Vec3::ZERO,
        );
        for mode in [
            crate::SkinningMode::LinearBlend,
            crate::SkinningMode::DualQuaternion,
        ] {
            let reference = model
                .pose_with_skinning(
                    &rest,
                    &pose_deltas_with_thumbs(&model, &rest, &straight, 1.0, &thumbs).unwrap(),
                    mode,
                )
                .unwrap();
            let actual = model
                .pose_with_skinning(
                    &rest,
                    &pose_deltas_with_thumbs(&model, &rest, &flexed, 1.0, &thumbs).unwrap(),
                    mode,
                )
                .unwrap();
            let pivot = reference.bone_poses[3].t;
            assert_eq!(actual.vertices.len(), reference.vertices.len());
            for (index, (&got, &before)) in
                actual.vertices.iter().zip(&reference.vertices).enumerate()
            {
                let expected = if (3..=7).contains(&index) {
                    pivot + turn.apply(before - pivot)
                } else {
                    before
                };
                assert!((got - expected).norm() < 2e-14, "{mode:?} vertex {index}");
            }
            let expected_wrist = pivot + turn.apply(reference.bone_poses[4].t - pivot);
            assert!((actual.bone_poses[4].t - expected_wrist).norm() < 2e-14);
        }
        let from = pose_rotation_vectors_with_thumbs(&model, &rest, &straight, &thumbs).unwrap();
        let to = pose_rotation_vectors_with_thumbs(&model, &rest, &flexed, &thumbs).unwrap();
        let halfway = Pose {
            elbow_pose: Some(ElbowPose {
                left_flexion_deg: 45.0,
                right_flexion_deg: 0.0,
            }),
            ..straight
        };
        let midpoint = pose_rotation_vectors_with_thumbs(&model, &rest, &halfway, &thumbs).unwrap();
        for ((from, to), mid) in from.iter().zip(&to).zip(&midpoint) {
            assert!((*mid - (*from + *to) * 0.5).norm() < 1e-14);
        }
    }

    #[test]
    fn elbow_controls_refuse_invalid_inputs_and_undefined_source_planes() {
        let (model, rest) = elbow_fixture();
        for value in [-1.0, 180.000001, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            for left in [true, false] {
                let mut elbows = ElbowPose::default();
                if left {
                    elbows.left_flexion_deg = value;
                } else {
                    elbows.right_flexion_deg = value;
                }
                assert!(elbows.validate().is_err());
                let pose = Pose {
                    elbow_pose: Some(elbows),
                    ..Pose::drape()
                };
                assert!(pose_deltas(&model, &rest, &pose, 0.0).is_err());
            }
        }
        for malformed in [
            serde_json::json!({}),
            serde_json::json!([0.0, 30.0]),
            serde_json::json!({"left_flexion_deg": 30.0}),
            serde_json::json!({"left_flexion_deg": null, "right_flexion_deg": 0.0}),
            serde_json::json!({"left_flexion_deg": 30.0, "right_flexion_deg": 0.0,
                "axis": [1.0, 0.0, 0.0]}),
        ] {
            assert!(serde_json::from_value::<ElbowPose>(malformed).is_err());
        }
        assert!(
            serde_json::from_str::<ElbowPose>(
                r#"{"left_flexion_deg": 0, "left_flexion_deg": 30, "right_flexion_deg": 0}"#,
            )
            .is_err()
        );
        let authored = ElbowPose {
            left_flexion_deg: 90.0,
            right_flexion_deg: 30.0,
        };
        assert_eq!(
            serde_json::from_value::<ElbowPose>(serde_json::to_value(authored).unwrap()).unwrap(),
            authored
        );
        for malformed in [
            serde_json::json!({}),
            serde_json::json!([35.0, 10.0]),
            serde_json::json!({"left_abduction_deg": 35.0}),
            serde_json::json!({"left_abduction_deg": null, "right_abduction_deg": 35.0}),
            serde_json::json!({"left_abduction_deg": 35.0, "right_abduction_deg": 10.0,
                "extra": 1.0}),
        ] {
            assert!(serde_json::from_value::<ArmPose>(malformed).is_err());
        }
        assert!(
            serde_json::from_str::<ArmPose>(
                r#"{"left_abduction_deg": 0, "left_abduction_deg": 35, "right_abduction_deg": 10}"#,
            )
            .is_err()
        );
        let arms = ArmPose {
            left_abduction_deg: 35.0,
            right_abduction_deg: 10.0,
        };
        assert_eq!(
            serde_json::from_value::<ArmPose>(serde_json::to_value(arms).unwrap()).unwrap(),
            arms
        );

        let (_, mut parallel) = thumb_fixture();
        let mut pose = Pose {
            elbow_pose: Some(ElbowPose::default()),
            ..Pose::drape()
        };
        assert_delta_bits(
            &pose_deltas(&model, &parallel, &pose, 1.0).unwrap(),
            &pose_deltas(&model, &parallel, &Pose::drape(), 1.0).unwrap(),
        );
        pose.elbow_pose.as_mut().unwrap().left_flexion_deg = 1.0;
        assert_eq!(
            joint_rotations(&model, &parallel, &pose).unwrap_err().code,
            RefusalCode::DegenerateGeometry
        );
        parallel.bone_frames[3].m =
            ftx_core::Mat3::rotation(Vec3::new(1.0, 0.0, 0.0), std::f64::consts::PI);
        pose.elbow_pose = Some(ElbowPose::default());
        assert_eq!(
            joint_rotations(&model, &parallel, &pose).unwrap_err().code,
            RefusalCode::DegenerateGeometry
        );
        let mut data = model.data().clone();
        data.header.labels.bones[3] = "other.L".into();
        let missing = AnnyModel::from_data(data).unwrap();
        assert_eq!(
            joint_rotations(&missing, &rest, &pose).unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }

    #[test]
    fn zero_thumb_controls_preserve_existing_pose_bits() {
        let (model, rest) = thumb_fixture();
        let thumbs = ThumbPose::default();
        for pose in [Pose::rest(), Pose::a_pose(35.0), Pose::drape()] {
            assert_eq!(
                joint_rotations_with_thumbs(&model, &rest, &pose, &thumbs).unwrap(),
                joint_rotations(&model, &rest, &pose).unwrap()
            );
            for t in [0.0, 0.37, 0.5, 1.0] {
                assert_delta_bits(
                    &pose_deltas_with_thumbs(&model, &rest, &pose, t, &thumbs).unwrap(),
                    &pose_deltas(&model, &rest, &pose, t).unwrap(),
                );
            }
        }
    }

    #[test]
    fn thumb_vectors_remain_source_local_through_world_reporting_and_ramps() {
        let (model, mut rest) = thumb_fixture();
        let thumbs = ThumbPose {
            left_rotation_vector_rad: [0.4, -0.3, 0.2],
            right_rotation_vector_rad: [-0.2, 0.1, -0.5],
        };
        let left = Vec3::new(0.4, -0.3, 0.2);
        let right = Vec3::new(-0.2, 0.1, -0.5);
        let joints = joint_rotations_with_thumbs(&model, &rest, &Pose::rest(), &thumbs).unwrap();
        assert_eq!(joints.len(), 2);
        assert_eq!((joints[0].bone, joints[1].bone), (5, 12));
        assert!((joints[0].axis - Vec3::new(0.3, 0.4, 0.2).normalized()).norm() < 1e-15);
        assert!((joints[1].axis - Vec3::new(-0.5, 0.1, 0.2).normalized()).norm() < 1e-15);

        // The admitted Anny roll matrices are float32-derived, not exactly orthonormal.
        // A world-axis round trip would change the authored values in this control.
        rest.bone_frames[5].m.rows[0][1] += 1e-7;
        let vectors =
            pose_rotation_vectors_with_thumbs(&model, &rest, &Pose::drape(), &thumbs).unwrap();
        assert_eq!(vectors[5], left);
        assert_eq!(vectors[12], right);
        for t in [0.0, 0.37, 0.5, 1.0] {
            let mut expected = pose_deltas(&model, &rest, &Pose::drape(), t).unwrap();
            expected[5] = Affine::from_rotvec(left * t, Vec3::ZERO);
            expected[12] = Affine::from_rotvec(right * t, Vec3::ZERO);
            assert_delta_bits(
                &pose_deltas_with_thumbs(&model, &rest, &Pose::drape(), t, &thumbs).unwrap(),
                &expected,
            );
        }
    }

    #[test]
    fn thumb_rotation_moves_descendants_without_removing_or_moving_other_skin() {
        let (model, rest) = thumb_fixture();
        let thumbs = ThumbPose {
            left_rotation_vector_rad: [0.0, 0.0, std::f64::consts::FRAC_PI_2],
            ..ThumbPose::default()
        };
        let deltas = pose_deltas_with_thumbs(&model, &rest, &Pose::rest(), 1.0, &thumbs).unwrap();
        let pivot = rest.bone_frames[5].t;
        let root = rest.bone_frames[0].t;
        let turn =
            Affine::from_rotvec(Vec3::new(0.0, 0.0, std::f64::consts::FRAC_PI_2), Vec3::ZERO);
        for mode in [
            crate::SkinningMode::LinearBlend,
            crate::SkinningMode::DualQuaternion,
        ] {
            let posed = model.pose_with_skinning(&rest, &deltas, mode).unwrap();
            assert_eq!(posed.vertices.len(), rest.vertices.len());
            for (i, (&got, &source)) in posed.vertices.iter().zip(&rest.vertices).enumerate() {
                let expected = if i == 5 || i == 6 {
                    pivot + turn.apply(source - pivot) - root
                } else {
                    source - root
                };
                assert!((got - expected).norm() < 1e-14, "{mode:?} vertex {i}");
            }
            let child_head = pivot + turn.apply(rest.bone_frames[6].t - pivot) - root;
            assert!((posed.bone_poses[6].t - child_head).norm() < 1e-14);
        }
    }

    #[test]
    fn thumb_controls_refuse_invalid_vectors_and_ramps() {
        let (model, rest) = thumb_fixture();
        for (value, code) in [
            ([f64::NAN, 0.0, 0.0], RefusalCode::NonFinite),
            ([0.0, f64::INFINITY, 0.0], RefusalCode::NonFinite),
            ([0.0, 0.0, f64::NEG_INFINITY], RefusalCode::NonFinite),
            (
                [std::f64::consts::PI + 1e-12, 0.0, 0.0],
                RefusalCode::OutOfRange,
            ),
            (
                [std::f64::consts::PI, std::f64::consts::PI, 0.0],
                RefusalCode::OutOfRange,
            ),
            ([f64::MAX; 3], RefusalCode::OutOfRange),
        ] {
            for left in [true, false] {
                let mut thumbs = ThumbPose::default();
                if left {
                    thumbs.left_rotation_vector_rad = value;
                } else {
                    thumbs.right_rotation_vector_rad = value;
                }
                assert_eq!(thumbs.validate().unwrap_err().code, code);
                assert_eq!(
                    pose_deltas_with_thumbs(&model, &rest, &Pose::rest(), 0.0, &thumbs)
                        .unwrap_err()
                        .code,
                    code
                );
            }
        }
        let thumbs = ThumbPose {
            left_rotation_vector_rad: [std::f64::consts::PI, 0.0, 0.0],
            right_rotation_vector_rad: [f64::from_bits(1), 0.0, 0.0],
        };
        thumbs.validate().unwrap();
        let vectors =
            pose_rotation_vectors_with_thumbs(&model, &rest, &Pose::rest(), &thumbs).unwrap();
        assert_eq!(vectors[12].x.to_bits(), 1);
        for t in [-0.1, 1.1, f64::NAN, f64::INFINITY] {
            assert_eq!(
                pose_deltas_with_thumbs(&model, &rest, &Pose::rest(), t, &thumbs)
                    .unwrap_err()
                    .code,
                RefusalCode::OutOfRange
            );
        }
        let json = serde_json::to_value(thumbs).unwrap();
        assert_eq!(
            serde_json::from_value::<ThumbPose>(json.clone()).unwrap(),
            thumbs
        );
        let mut unknown = json;
        unknown["left_angle_deg"] = serde_json::json!(30.0);
        assert!(serde_json::from_value::<ThumbPose>(unknown).is_err());
        for malformed in [
            serde_json::json!({}),
            serde_json::json!([[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]]),
            serde_json::json!({"left_rotation_vector_rad": [0.0, 0.0, 0.0]}),
            serde_json::json!({"left_rotation_vector_rad": null, "right_rotation_vector_rad": [0.0, 0.0, 0.0]}),
        ] {
            assert!(serde_json::from_value::<ThumbPose>(malformed).is_err());
        }
        assert!(
            serde_json::from_str::<ThumbPose>(
                r#"{"left_rotation_vector_rad":[0,0,0],"left_rotation_vector_rad":[0.1,0,0],"right_rotation_vector_rad":[0,0,0]}"#,
            )
            .is_err()
        );
    }

    #[test]
    fn thumb_pose_refuses_missing_bones_and_malformed_rest_frames() {
        let (model, rest) = thumb_fixture();
        let mut data = model.data().clone();
        data.header.labels.bones[5] = "other.L".into();
        let no_left_thumb = AnnyModel::from_data(data).unwrap();
        let mut thumbs = ThumbPose::default();
        assert_delta_bits(
            &pose_deltas_with_thumbs(&no_left_thumb, &rest, &Pose::rest(), 1.0, &thumbs).unwrap(),
            &pose_deltas(&no_left_thumb, &rest, &Pose::rest(), 1.0).unwrap(),
        );
        thumbs.left_rotation_vector_rad[0] = 0.2;
        let missing = pose_deltas_with_thumbs(&no_left_thumb, &rest, &Pose::rest(), 1.0, &thumbs)
            .unwrap_err();
        assert_eq!(missing.code, RefusalCode::InvalidDocument);
        for extra in [false, true] {
            let mut malformed = rest.clone();
            if extra {
                malformed.bone_frames.push(Affine::IDENTITY);
            } else {
                malformed.bone_frames.pop();
            }
            assert_eq!(
                pose_deltas_with_thumbs(&model, &malformed, &Pose::drape(), 1.0, &thumbs)
                    .unwrap_err()
                    .code,
                RefusalCode::InvalidDocument
            );
        }
        let mut malformed = rest;
        malformed.bone_frames[5].m.rows[0][0] = f64::NAN;
        assert_eq!(
            joint_rotations_with_thumbs(&model, &malformed, &Pose::rest(), &thumbs)
                .unwrap_err()
                .code,
            RefusalCode::NonFinite
        );
        // Plain joint_rotations and pose_deltas must enforce the same rest-frame checks and
        // refuse degenerate or vertical arm bone axes instead of emitting zero-axis rotations.
        assert_eq!(
            joint_rotations(&model, &malformed, &Pose::rest())
                .unwrap_err()
                .code,
            RefusalCode::NonFinite
        );
        let (_, mut short_rest) = thumb_fixture();
        short_rest.bone_frames.pop();
        assert_eq!(
            pose_deltas(&model, &short_rest, &Pose::drape(), 1.0)
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );
        let (_, mut vertical_arm) = thumb_fixture();
        // upperarm01.L (index 1): local +Y pointing straight down (-Z) has no unique abduction plane.
        vertical_arm.bone_frames[1].m =
            ftx_core::Mat3::from_rows([[1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0]]);
        assert_eq!(
            joint_rotations(&model, &vertical_arm, &Pose::a_pose(35.0))
                .unwrap_err()
                .code,
            RefusalCode::DegenerateGeometry
        );
        // Already at 0 deg abduction (straight down): zero angle is a no-op, not degenerate.
        assert!(
            joint_rotations(
                &model,
                &vertical_arm,
                &Pose {
                    arm_abduction_deg: None,
                    arm_pose: Some(ArmPose {
                        left_abduction_deg: 0.0,
                        right_abduction_deg: 35.0,
                    }),
                    elbow_pose: None,
                    legs: Legs::Standing,
                    leg_fraction: 1.0,
                    leg_joint_pose: None,
                    straight_arms: false,
                    hand_pose: HandPose::Open,
                },
            )
            .is_ok()
        );
        // Zero-length upperarm column refuses DegenerateGeometry instead of silently normalizing to zero.
        let (_, mut zero_arm) = thumb_fixture();
        zero_arm.bone_frames[1].m = ftx_core::Mat3::from_rows([[0.0; 3]; 3]);
        assert_eq!(
            joint_rotations(&model, &zero_arm, &Pose::drape())
                .unwrap_err()
                .code,
            RefusalCode::DegenerateGeometry
        );
        // trimmed_skin refuses mismatched vertex counts, zero influences, and non-finite weights.
        let mut wrong_verts = model.data().template_vertices.clone();
        wrong_verts.push(Vec3::ZERO);
        assert_eq!(
            trimmed_skin(&model, &wrong_verts, &["wrist.L"])
                .unwrap_err()
                .code,
            RefusalCode::InvalidDocument
        );
        let mut nan_data = model.data().clone();
        nan_data.vertex_bone_weights[0] = f64::NAN;
        let nan_model = AnnyModel::from_data(nan_data).unwrap();
        assert_eq!(
            trimmed_skin(
                &nan_model,
                &nan_model.data().template_vertices,
                &["wrist.L"]
            )
            .unwrap_err()
            .code,
            RefusalCode::NonFinite
        );
    }

    /// A unit cube (outward) at `o` with side `s`, as 12 triangles.
    fn cube(o: Vec3, s: f64, base: u32) -> (Vec<Vec3>, Vec<[u32; 3]>) {
        let v: Vec<Vec3> = (0..8)
            .map(|i| {
                o + Vec3::new(
                    f64::from(i & 1) * s,
                    f64::from((i >> 1) & 1) * s,
                    f64::from((i >> 2) & 1) * s,
                )
            })
            .collect();
        let quads = [
            [0, 2, 3, 1], // z = 0, normal −z
            [4, 5, 7, 6], // z = s, +z
            [0, 1, 5, 4], // y = 0, −y
            [2, 6, 7, 3], // y = s, +y
            [0, 4, 6, 2], // x = 0, −x
            [1, 3, 7, 5], // x = s, +x
        ];
        let f = quads
            .iter()
            .flat_map(|q| [[q[0], q[1], q[2]], [q[0], q[2], q[3]]])
            .map(|t: [u32; 3]| t.map(|i| i + base))
            .collect();
        (v, f)
    }

    /// The skin is the shell enclosing the most volume (here listed second); the small inner shell is
    /// dropped and counted; volume and area are exact for a cube.
    #[test]
    fn skin_keeps_the_largest_closed_shell() {
        let (mut v, mut f) = cube(Vec3::new(0.4, 0.4, 0.4), 0.1, 0);
        let (v2, f2) = cube(Vec3::ZERO, 1.0, 8);
        v.extend(v2);
        f.extend(f2);
        let s = skin_mesh(&v, &f).unwrap();
        assert_eq!(s.source_vertex[0], 8);
        assert_eq!((s.vertices.len(), s.triangles.len()), (8, 12));
        assert_eq!(s.report.shells_dropped, 1);
        assert_eq!(s.report.triangles_dropped, 12);
        assert!((s.report.volume - 1.0).abs() < 1e-15);
        assert!((s.report.area - 6.0).abs() < 1e-15);
    }

    #[test]
    fn skin_selection_and_volume_are_translation_invariant() {
        for origin in [
            Vec3::ZERO,
            Vec3::new(1e6, 1e6, 1e6),
            Vec3::new(-1e6, -1e6, -1e6),
            Vec3::new(1e8, -1e8, 1e8),
        ] {
            // Exactly representable offsets and sides keep input rounding out of this control.
            // The small internal shell must never displace the unit-volume outer skin.
            let (mut vertices, mut faces) =
                cube(origin + Vec3::new(0.25, 0.25, 0.25), 1.0 / 128.0, 0);
            let (outer, outer_faces) = cube(origin, 1.0, 8);
            vertices.extend(outer);
            faces.extend(outer_faces);
            for reverse in [false, true] {
                if reverse {
                    faces.reverse();
                }
                let skin = skin_mesh(&vertices, &faces).unwrap();
                assert_eq!((skin.vertices.len(), skin.triangles.len()), (8, 12));
                assert_eq!(skin.report.shells_dropped, 1);
                assert_eq!(skin.report.triangles_dropped, 12);
                let mut selected = skin.source_vertex.clone();
                selected.sort_unstable();
                assert_eq!(selected, (8..16).collect::<Vec<_>>());
                for (&point, &source) in skin.vertices.iter().zip(&skin.source_vertex) {
                    assert_eq!(point, vertices[source]);
                }
                assert!((skin.report.volume - 1.0).abs() < 1e-15);
                assert!((skin.report.area - 6.0).abs() < 1e-15);
            }
            for face in &mut faces {
                face.swap(1, 2);
            }
            assert_eq!(
                skin_mesh(&vertices, &faces).unwrap_err().code,
                RefusalCode::InwardWound
            );

            let (vertices, faces) = cube(origin, 0.125, 0);
            let skin = skin_mesh(&vertices, &faces).unwrap();
            assert!((skin.report.volume - 1.0 / 512.0).abs() < 1e-18);
            assert!((skin.report.area - 3.0 / 32.0).abs() < 1e-15);
        }
    }

    #[test]
    fn skin_refuses_non_finite_derived_geometry() {
        for side in [1.0, 1e50] {
            let (v, f) = cube(Vec3::ZERO, side, 0);
            let skin = skin_mesh(&v, &f).unwrap();
            assert!(skin.report.volume.is_finite() && skin.report.volume > 0.0);
            assert!(skin.report.area.is_finite() && skin.report.area > 0.0);
            assert!(skin.report.min_triangle_area.is_finite());
        }
        let results = [1e100, 1e155].map(|side| {
            let (v, f) = cube(Vec3::ZERO, side, 0);
            assert!(v.iter().all(|p| p.is_finite()));
            skin_mesh(&v, &f)
                .map(|skin| {
                    [
                        skin.report.volume,
                        skin.report.area,
                        skin.report.min_triangle_area,
                    ]
                })
                .map_err(|refusal| refusal.code)
        });
        assert_eq!(results, [Err(RefusalCode::NonFinite); 2]);
    }

    /// Inward winding, an open skin and a flipped triangle are refused.
    #[test]
    fn bad_skins_are_refused() {
        let (v, f) = cube(Vec3::ZERO, 1.0, 0);
        let inward: Vec<[u32; 3]> = f.iter().map(|t| [t[0], t[2], t[1]]).collect();
        assert_eq!(
            skin_mesh(&v, &inward).unwrap_err().code,
            RefusalCode::InwardWound
        );
        assert_eq!(
            skin_mesh(&v, &f[..11]).unwrap_err().code,
            RefusalCode::DegenerateGeometry
        );
        let mut flipped = f.clone();
        flipped[0] = [f[0][0], f[0][2], f[0][1]];
        assert_eq!(
            skin_mesh(&v, &flipped).unwrap_err().code,
            RefusalCode::DegenerateGeometry
        );
    }

    /// Two stacked cubes sharing an equatorial 4-vertex ring: closed, manifold, outward-wound,
    /// and when the top cap is pushed below the equator (`top_z < 0.5`), strictly self-intersecting
    /// while still enclosing a positive signed volume (`V > 0`).
    fn hourglass_prism(top_z: f64) -> SkinMesh {
        let v = vec![
            // z = 0 base (0..4)
            Vec3::new(0.0, 0.0, 0.0),
            Vec3::new(1.0, 0.0, 0.0),
            Vec3::new(1.0, 1.0, 0.0),
            Vec3::new(0.0, 1.0, 0.0),
            // z = 0.5 pinched waist (4..8)
            Vec3::new(0.25, 0.25, 0.5),
            Vec3::new(0.75, 0.25, 0.5),
            Vec3::new(0.75, 0.75, 0.5),
            Vec3::new(0.25, 0.75, 0.5),
            // z = top_z top cap (8..12)
            Vec3::new(0.4, 0.4, top_z),
            Vec3::new(0.6, 0.4, top_z),
            Vec3::new(0.6, 0.6, top_z),
            Vec3::new(0.4, 0.6, top_z),
        ];
        let mut faces = Vec::new();
        // Bottom cap (outward -z): (0, 3, 2), (0, 2, 1)
        faces.push([0, 3, 2]);
        faces.push([0, 2, 1]);
        // Lower side walls (0..4 -> 4..8, outward)
        for i in 0..4u32 {
            let j = (i + 1) % 4;
            faces.push([i, j, 4 + j]);
            faces.push([i, 4 + j, 4 + i]);
        }
        // Upper side walls (4..8 -> 8..12, outward)
        for i in 0..4u32 {
            let j = (i + 1) % 4;
            faces.push([4 + i, 4 + j, 8 + j]);
            faces.push([4 + i, 8 + j, 8 + i]);
        }
        // Top cap (outward +z): (8, 9, 10), (8, 10, 11)
        faces.push([8, 9, 10]);
        faces.push([8, 10, 11]);
        skin_mesh(&v, &faces).unwrap()
    }

    #[test]
    fn pose_geometry_detects_lbs_volume_loss_and_planted_self_intersections_matching_brute_force() {
        let rest = hourglass_prism(1.0);
        let mild = hourglass_prism(0.96); // slight compression (< 3 % volume loss)
        let collapsed = hourglass_prism(0.70); // > 3 % volume loss, non-intersecting
        let self_crossing = hourglass_prism(-0.10); // top cap pushed through z=0 base, still positive total volume!

        for skin in [&rest, &mild, &collapsed, &self_crossing] {
            let bvh = skin.audit_self_intersections(100_000).unwrap();
            // Reference O(N^2) lexicographic double loop over overlapping triangle AABBs.
            let boxes: Vec<(Vec3, Vec3)> = skin
                .triangles
                .iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| skin.vertices[i]);
                    (
                        Vec3::new(
                            a.x.min(b.x).min(c.x),
                            a.y.min(b.y).min(c.y),
                            a.z.min(b.z).min(c.z),
                        ),
                        Vec3::new(
                            a.x.max(b.x).max(c.x),
                            a.y.max(b.y).max(c.y),
                            a.z.max(b.z).max(c.z),
                        ),
                    )
                })
                .collect();
            let mut ref_tested = 0usize;
            let mut ref_hits = 0usize;
            let mut ref_first = None;
            for a in 0..skin.triangles.len() {
                for b in (a + 1)..skin.triangles.len() {
                    if box_overlaps(boxes[a], boxes[b]) {
                        ref_tested += 1;
                        if indexed_triangle_pair(
                            &skin.vertices,
                            skin.triangles[a],
                            skin.triangles[b],
                        )
                        .is_some()
                        {
                            ref_hits += 1;
                            if ref_first.is_none() {
                                ref_first = Some([a, b]);
                            }
                        }
                    }
                }
            }
            assert_eq!(bvh.pairs_tested, ref_tested);
            assert_eq!(bvh.intersecting_pairs, ref_hits);
            assert_eq!(bvh.first_intersecting_pair, ref_first);
        }

        let mild_rep = mild.pose_geometry_against_rest(&rest, 100_000).unwrap();
        assert_eq!(mild_rep.self_intersections.intersecting_pairs, 0);
        assert!(mild_rep.volume_change_fraction < 0.0 && mild_rep.volume_change_fraction > -0.03);
        assert!(!mild_rep.lbs_volume_loss_advisory);

        let collapsed_rep = collapsed
            .pose_geometry_against_rest(&rest, 100_000)
            .unwrap();
        assert_eq!(collapsed_rep.self_intersections.intersecting_pairs, 0);
        assert!(collapsed_rep.volume_change_fraction < -0.03);
        assert!(collapsed_rep.lbs_volume_loss_advisory);

        let crossing_rep = self_crossing
            .pose_geometry_against_rest(&rest, 100_000)
            .unwrap();
        assert!(crossing_rep.self_intersections.intersecting_pairs > 0);
        assert!(
            crossing_rep
                .self_intersections
                .first_intersecting_pair
                .is_some()
        );
        assert!(crossing_rep.lbs_volume_loss_advisory);

        assert_eq!(
            rest.audit_self_intersections(0).unwrap_err().code,
            RefusalCode::OutOfRange
        );
        assert_eq!(
            rest.audit_self_intersections(2).unwrap_err().code,
            RefusalCode::BudgetExceeded
        );

        let lbs_basis = mild.contact_proxy_basis_with_rest(&rest);
        assert!(lbs_basis.get("skinning").is_none());
        let dqs_basis = mild
            .contact_proxy_basis_with_rest_and_skinning(&rest, crate::SkinningMode::DualQuaternion);
        assert_eq!(dqs_basis["skinning"], "dqs");
        assert_eq!(
            dqs_basis["volume_change_fraction"],
            lbs_basis["volume_change_fraction"]
        );
    }

    #[test]
    fn the_hand_collider_names_are_stable_and_the_native_ones_cut_only_fingers() {
        assert_eq!(HandCollider::default(), HandCollider::Convex);
        for hands in [
            HandCollider::Wrist,
            HandCollider::Palm,
            HandCollider::Knuckle,
            HandCollider::Full,
            HandCollider::Convex,
        ] {
            assert_eq!(HandCollider::parse(hands.as_str()), Some(hands));
            assert_eq!(hands.is_wrist(), hands == HandCollider::Wrist);
            assert_eq!(hands.is_convex(), hands == HandCollider::Convex);
        }
        assert_eq!(HandCollider::parse("mitten"), None);
        // The whole hand cuts nothing: only the feet (and the levator regions) are still capped.
        assert_eq!(HandCollider::Full.as_str(), "full");
        assert!(HandCollider::Full.roots().is_empty());
        // A report says what each collider leaves out of contact; only full and convex cover the whole hand.
        assert_eq!(
            HandCollider::Wrist.drape_pose_line(45.0),
            "drape: arms at 45° and straight, hands and feet left out of contact"
        );
        assert_eq!(
            HandCollider::Knuckle.drape_pose_line(45.0),
            "drape: arms at 45° and straight, hand collider knuckle (outer fingers and feet left out of contact)"
        );
        assert_eq!(
            HandCollider::Full.drape_pose_line(37.5),
            "drape: arms at 37.5° and straight, hand collider full (feet left out of contact)"
        );
        assert_eq!(
            HandCollider::Convex.drape_pose_line(35.0),
            "drape: arms at 35° and straight, hand collider convex (enclosed convex hand hulls; feet left out of contact)"
        );
        for hands in [
            HandCollider::Wrist,
            HandCollider::Palm,
            HandCollider::Knuckle,
            HandCollider::Full,
            HandCollider::Convex,
        ] {
            assert_eq!(
                hands.drape_pose_line_with_arms(35.0, None),
                hands.drape_pose_line(35.0)
            );
        }
        assert_eq!(
            HandCollider::Full.drape_pose_line_with_arms(
                35.0,
                Some(ArmPose {
                    left_abduction_deg: 20.0,
                    right_abduction_deg: 80.0,
                })
            ),
            "drape: left arm at 20° and right arm at 80°, both straight, hand collider full (feet left out of contact)"
        );
        // The reference collider cuts at the two wrists, in the order `clothing_skin` always used.
        assert_eq!(HandCollider::Wrist.roots(), ["wrist.R", "wrist.L"]);
        // The native ones cut one bone of each of the five fingers on each side and nothing nearer
        // the arm: the first bone for the palm, the second for the knuckle.
        for (hands, joint) in [(HandCollider::Palm, 1), (HandCollider::Knuckle, 2)] {
            let roots = hands.roots();
            assert_eq!(roots.len(), 10);
            for (index, root) in roots.iter().enumerate() {
                let side = if index < 5 { "R" } else { "L" };
                assert_eq!(*root, format!("finger{}-{joint}.{side}", index % 5 + 1));
            }
        }
        // FootCollider labels and limb pose lines match HandCollider conventions and preserve
        // Ankle wording bit-for-bit.
        assert_eq!(FootCollider::default(), FootCollider::Convex);
        assert_eq!(FootCollider::parse("ankle"), Some(FootCollider::Ankle));
        assert_eq!(FootCollider::parse("convex"), Some(FootCollider::Convex));
        assert_eq!(FootCollider::parse("shoe"), None);
        assert!(FootCollider::Ankle.is_ankle());
        assert!(FootCollider::Convex.is_convex());
        assert_eq!(
            HandCollider::Convex.drape_pose_line_with_limbs(35.0, None, FootCollider::Ankle),
            HandCollider::Convex.drape_pose_line(35.0)
        );
        assert_eq!(
            HandCollider::Convex.drape_pose_line_with_limbs(35.0, None, FootCollider::Convex),
            "drape: arms at 35° and straight, hand collider convex (enclosed convex hand hulls), foot collider convex (enclosed convex foot hulls)"
        );
    }

    #[test]
    fn convex_foot_collider_encloses_displayed_foot_without_self_intersections() {
        // Synthetic leg+foot cylinder (right shin + protruding forefoot below ankle) plus left
        // foot bone with zero vertices (matching minimal rig handling) and wrist bones.
        let mut verts = Vec::new();
        let mut weights = Vec::new();
        let mut indices = Vec::new();
        let mut faces = Vec::new();
        let ring_n = 8usize;
        // Bone indices: 0=root, 1=lowerleg02.R, 2=foot.R, 3=toe1-1.R, 4=foot.L, 5=wrist.R, 6=wrist.L
        let rings: &[(f64, f64, f64, f64, u32)] = &[
            (0.20, 0.0, 0.04, 0.04, 0),     // upper shin (root)
            (0.10, 0.0, 0.035, 0.035, 1),   // lower shin (lowerleg02.R)
            (0.06, 0.0, 0.030, 0.030, 1),   // ankle rim (lowerleg02.R)
            (0.04, -0.02, 0.032, 0.045, 2), // instep (foot.R)
            (0.01, -0.04, 0.034, 0.065, 3), // forefoot/toes (toe1-1.R)
        ];
        for (r, &(z, cy, rx, ry, b)) in rings.iter().enumerate() {
            for k in 0..ring_n {
                let a = 2.0 * std::f64::consts::PI * k as f64 / ring_n as f64;
                let (s, c) = a.sin_cos();
                // The body model's ankle rim is not level: its vertices are up to 15 mm apart in height.
                let jag = if r == 2 && k % 2 == 0 { 0.012 } else { 0.0 };
                verts.push(Vec3::new(rx * c, cy + ry * s, z + jag));
                weights.push(1.0);
                indices.push(b);
            }
        }
        let top_c = verts.len();
        verts.push(Vec3::new(0.0, 0.0, 0.21));
        weights.push(1.0);
        indices.push(0);
        let bot_c = verts.len();
        verts.push(Vec3::new(0.0, -0.04, 0.0));
        weights.push(1.0);
        indices.push(3);
        for r in 0..rings.len() - 1 {
            let lo = r * ring_n;
            let hi = (r + 1) * ring_n;
            for k in 0..ring_n {
                let kn = (k + 1) % ring_n;
                // Ring order is CCW in XY viewed from +Z; z decreases downward, so outward normal
                // requires (lo+k, hi+k, hi+kn) and (lo+k, hi+kn, lo+kn).
                faces.push([lo + k, hi + k, hi + kn].map(|i| i as u32));
                faces.push([lo + k, hi + kn, lo + kn].map(|i| i as u32));
            }
        }
        // Top cap (normal +Z) and bottom cap (normal -Z).
        for k in 0..ring_n {
            let kn = (k + 1) % ring_n;
            faces.push([top_c, k, kn].map(|i| i as u32));
            let bot = (rings.len() - 1) * ring_n;
            faces.push([bot_c, bot + kn, bot + k].map(|i| i as u32));
        }
        let bone_names = [
            "root",
            "lowerleg02.R",
            "foot.R",
            "toe1-1.R",
            "foot.L",
            "wrist.R",
            "wrist.L",
        ];
        let bone_parents = [-1, 0, 1, 2, 0, 0, 0];
        let heads = vec![
            Vec3::new(0.0, 0.0, 0.20),
            Vec3::new(0.0, 0.0, 0.10),
            Vec3::new(0.0, 0.0, 0.05),
            Vec3::new(0.0, -0.04, 0.01),
            Vec3::new(0.1, 0.0, 0.05),
            Vec3::new(-0.2, 0.0, 0.2),
            Vec3::new(0.2, 0.0, 0.2),
        ];
        let tails = vec![
            Vec3::new(0.0, 0.0, 0.10),
            Vec3::new(0.0, 0.0, 0.05),
            Vec3::new(0.0, -0.04, 0.01),
            Vec3::new(0.0, -0.08, 0.01),
            Vec3::new(0.1, -0.04, 0.01),
            Vec3::new(-0.2, 0.0, 0.15),
            Vec3::new(0.2, 0.0, 0.15),
        ];
        let header = serde_json::from_value(serde_json::json!({
            "schema": "ftxbody/1", "model": "synthetic-foot", "anny_version": "test",
            "configuration": "convex foot test", "licence": "synthetic", "package_sha256": {},
            "counts": {
                "vertices": verts.len(), "faces": faces.len(), "bones": bone_names.len(),
                "blendshapes": 0, "phenotype_blendshapes": 0, "local_changes": 0, "influences": 1
            },
            "phenotype": {
                "features": [], "components": [], "anchors": {}, "exposed": [], "fixed_value": 0.5
            },
            "y_axis": [0.0, 1.0, 0.0],
            "degenerate_rotation": [[1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]],
            "labels": {
                "blendshapes": [], "bones": bone_names, "bone_parents": bone_parents, "local_changes": []
            },
            "waist_loop_final": [], "arrays": {}
        }))
        .unwrap();
        let data = crate::data::AnnyData {
            header,
            template_vertices: verts.clone(),
            faces,
            blendshape_row_ptr: vec![0],
            blendshape_vertex: Vec::new(),
            blendshape_delta: Vec::new(),
            phenotype_mask: Vec::new(),
            template_bone_heads: heads,
            template_bone_tails: tails,
            bone_heads_blendshapes: Vec::new(),
            bone_tails_blendshapes: Vec::new(),
            bone_rolls: vec![ftx_core::Mat3::IDENTITY; 7],
            vertex_bone_indices: indices,
            vertex_bone_weights: weights,
            base_mesh_vertex_indices: (0..verts.len() as u32).collect(),
        };
        let model = AnnyModel::from_data(data).unwrap();
        let display = skin_mesh(&verts, &model.data().faces).unwrap();
        // Verify limb region classification identifies foot.R/toe1-1.R triangles accurately.
        let foot_tris = (0..display.triangles.len())
            .filter(|&ti| {
                displayed_triangle_limb_region(&model, &display, ti) == Some("right foot")
            })
            .count();
        assert!(
            foot_tris > 0,
            "expected foot triangles to be classified as right foot"
        );
        let shin_tri = (0..display.triangles.len())
            .find(|&ti| displayed_triangle_limb_region(&model, &display, ti).is_none())
            .expect("shin triangle");
        assert_eq!(
            displayed_triangle_limb_region(&model, &display, shin_tri),
            None
        );

        let ankle =
            clothing_skin_with_limbs(&model, &verts, HandCollider::Wrist, FootCollider::Ankle)
                .unwrap();
        let convex =
            clothing_skin_with_limbs(&model, &verts, HandCollider::Wrist, FootCollider::Convex)
                .unwrap();
        assert!(convex.trim_roots.iter().any(|r| r == "convex_foot.R"));
        assert!(convex.report.volume > ankle.report.volume);
        let audit = convex
            .audit_self_intersections(DEFAULT_POSE_AUDIT_PAIR_BUDGET)
            .unwrap();
        assert_eq!(
            audit.intersecting_pairs, 0,
            "convex foot hull must have zero self-intersections: {audit:?}"
        );
        // Cloth meets the shin up to the cut and the foot from there on: all that may be bare is the
        // 0.35 mm between them, round a leg of about 220 mm.
        let bare = bare_skin_mm2(&display, &convex);
        assert!(
            bare < 0.6 * 220.0,
            "{bare:.0} mm2 of skin is out of contact"
        );
        assert!(bare_skin_mm2(&display, &ankle) > 5_000.0);
    }

    /// The area of `display` (mm²) that `collider` leaves bare: the part whose points, taken just under
    /// the skin, are outside the closed collider (winding number, van Oosterom and Strackee 1983).
    fn bare_skin_mm2(display: &SkinMesh, collider: &SkinMesh) -> f64 {
        const N: usize = 1000;
        let outside = |p: Vec3| {
            let solid_angle: f64 = collider
                .triangles
                .iter()
                .map(|t| {
                    let [a, b, c] = t.map(|i| collider.vertices[i] - p);
                    let (la, lb, lc) = (a.norm(), b.norm(), c.norm());
                    let d = la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb;
                    2.0 * a.dot(b.cross(c)).atan2(d)
                })
                .sum();
            solid_angle < 2.0 * std::f64::consts::PI
        };
        let mut bare = 0.0;
        for t in &display.triangles {
            let [a, b, c] = t.map(|i| display.vertices[i]);
            let normal = (b - a).cross(c - a);
            let (area, inward) = (0.5 * normal.norm(), -normal.normalized() * 5e-5);
            // Points spread by the plastic number (the R2 sequence). An even grid has rows millimetres
            // apart, and the strip looked for is a third of one: it read 0 to 160 mm² for one shape.
            for i in 0..N {
                let u = (0.5 + i as f64 * 0.754_877_666_246_692_7).fract();
                let v = (0.5 + i as f64 * 0.569_840_290_998_053_2).fract();
                let (u, v) = if u + v > 1.0 {
                    (1.0 - u, 1.0 - v)
                } else {
                    (u, v)
                };
                if outside(a + (b - a) * u + (c - a) * v + inward) {
                    bare += area / N as f64;
                }
            }
        }
        bare * 1e6
    }

    #[test]
    fn trimmed_skin_refuses_malformed_bone_labels_or_hierarchy_without_panicking() {
        let (model, rest) = thumb_fixture();
        // Out-of-bounds parent index must fail closed instead of panicking in cut[p].
        let mut bad_parent = model.data().clone();
        bad_parent.header.labels.bone_parents[1] = 99;
        let bad_parent_model = AnnyModel::from_data(bad_parent).unwrap();
        let err = trimmed_skin(&bad_parent_model, &rest.vertices, &["root"]).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);

        // Non-topological self-parent must fail closed.
        let mut self_parent = model.data().clone();
        self_parent.header.labels.bone_parents[1] = 1;
        let self_parent_model = AnnyModel::from_data(self_parent).unwrap();
        let err = trimmed_skin(&self_parent_model, &rest.vertices, &["root"]).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);

        // Extra bone label past bone_parents.len() must fail closed instead of panicking in cut[r].
        let mut extra_label = model.data().clone();
        extra_label.header.labels.bones.push("ghost_bone".into());
        let extra_label_model = AnnyModel::from_data(extra_label).unwrap();
        let err = trimmed_skin(&extra_label_model, &rest.vertices, &["ghost_bone"]).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
    }

    /// The thumb rig's left chain (bones 1..=5 in a line, 6 and 7 below them) relabelled as the spine, with rest
    /// frames turned off the world axes so a world-axis rotation is not a local-axis one.
    fn spine_fixture() -> (AnnyModel, RestBody) {
        let (model, mut rest) = thumb_fixture();
        let mut data = model.data().clone();
        for (index, label) in SPINE_BONES.into_iter().enumerate().map(|(i, l)| (i + 1, l)) {
            data.header.labels.bones[index] = label.into();
            rest.bone_frames[index].m = ftx_core::Mat3::rotation(
                Vec3::new(0.0, 0.0, 1.0),
                (13.0 * index as f64).to_radians(),
            );
            rest.bone_tails[index] = rest.bone_heads[index] + rest.bone_frames[index].m.col(1);
        }
        (AnnyModel::from_data(data).unwrap(), rest)
    }

    #[test]
    fn a_torso_bend_turn_or_side_bend_rotates_the_spine_chain_about_its_world_axis() {
        // Independently: rotate about `axis` through `pivot` by `degrees` (Rodrigues, std trig).
        fn turn(point: Vec3, pivot: Vec3, axis: Vec3, degrees: f64) -> Vec3 {
            let q = point - pivot;
            let (s, c) = degrees.to_radians().sin_cos();
            pivot + q * c + axis.cross(q) * s + axis * (axis.dot(q) * (1.0 - c))
        }
        let (model, rest) = spine_fixture();
        let cases = [
            (
                TorsoPose {
                    flexion_deg: 40.0,
                    ..TorsoPose::default()
                },
                Vec3::new(1.0, 0.0, 0.0),
                40.0,
                FLEXION_SHARES,
            ),
            (
                TorsoPose {
                    twist_deg: -35.0,
                    ..TorsoPose::default()
                },
                Vec3::new(0.0, 0.0, 1.0),
                -35.0,
                TWIST_SHARES,
            ),
            (
                TorsoPose {
                    lateral_deg: 25.0,
                    ..TorsoPose::default()
                },
                Vec3::new(0.0, 1.0, 0.0),
                25.0,
                LATERAL_SHARES,
            ),
        ];
        for (torso, axis, degrees, shares) in cases {
            for ramp in [0.5, 1.0] {
                let deltas =
                    pose_deltas_with_torso(&model, &rest, &Pose::rest(), ramp, &torso).unwrap();
                let posed = model.pose(&rest, &deltas).unwrap();
                // The fixture's hierarchy (thumb_fixture): one vertex per bone, each moved by every spine bone on
                // its path to the root, the nearest first.
                let parents: [i32; 15] = [-1, 0, 1, 2, 3, 4, 5, 4, 0, 8, 9, 10, 11, 12, 11];
                for (index, actual) in posed.vertices.iter().enumerate() {
                    let mut expected = rest.vertices[index];
                    let mut b = index as i32;
                    while b >= 0 {
                        let k = b as usize;
                        if (1..=5).contains(&k) {
                            expected = turn(
                                expected,
                                rest.bone_heads[k],
                                axis,
                                degrees * shares[k - 1] * ramp,
                            );
                        }
                        b = parents[k];
                    }
                    expected -= rest.bone_heads[0];
                    assert!(
                        (*actual - expected).norm() < 1e-12,
                        "{torso:?} ramp {ramp} vertex {index}: {actual:?} != {expected:?}"
                    );
                }
            }
        }
    }

    #[test]
    fn a_neutral_torso_changes_nothing_and_an_extreme_one_is_refused() {
        let (model, rest) = spine_fixture();
        let pose = Pose {
            arm_abduction_deg: Some(60.0),
            ..Pose::rest()
        };
        let plain = pose_deltas(&model, &rest, &pose, 1.0);
        let neutral = pose_deltas_with_torso(&model, &rest, &pose, 1.0, &TorsoPose::default());
        assert_eq!(format!("{plain:?}"), format!("{neutral:?}"));
        for torso in [
            TorsoPose {
                flexion_deg: 91.0,
                ..TorsoPose::default()
            },
            TorsoPose {
                twist_deg: -61.0,
                ..TorsoPose::default()
            },
            TorsoPose {
                lateral_deg: f64::NAN,
                ..TorsoPose::default()
            },
        ] {
            assert_eq!(
                torso_rotations(&model, &torso).unwrap_err().code,
                RefusalCode::OutOfRange
            );
        }
        // A model without spine bones: a neutral torso still changes nothing; a bend is refused for the missing bone.
        let (plain_model, plain_rest) = thumb_fixture();
        assert_eq!(
            format!("{:?}", pose_deltas(&plain_model, &plain_rest, &pose, 1.0)),
            format!(
                "{:?}",
                pose_deltas_with_torso(
                    &plain_model,
                    &plain_rest,
                    &pose,
                    1.0,
                    &TorsoPose::default()
                )
            )
        );
        let bend = TorsoPose {
            flexion_deg: 10.0,
            ..TorsoPose::default()
        };
        assert!(torso_rotations(&plain_model, &bend).is_err());
        let parsed: TorsoPose = serde_json::from_str(r#"{"flexion_deg": 30}"#).unwrap();
        assert_eq!(
            parsed,
            TorsoPose {
                flexion_deg: 30.0,
                ..TorsoPose::default()
            }
        );
        assert!(serde_json::from_str::<TorsoPose>(r#"{"bend": 30}"#).is_err());
    }
}
