//! Wearer age classification, calibration swatch caps, and knitting machine hardware profiles.

use std::collections::BTreeSet;

use ftx_core::receipt::canonical_json_sha256;
use ftx_core::{Refusal, RefusalCode};
use serde::{Deserialize, Serialize};

use super::ir::CarrierId;

/// Required, non-defaulting wearer age classification governing child-safety gates.
///
/// Deliberately has NO `Default` implementation so callers cannot silently downgrade an infant
/// garment to adult rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WearerAgeClass {
    /// Children under 3 years: strict float, eyelet aperture, cut-tail, drawstring, and fastness gates.
    InfantUnder3,
    /// Children 3 to 14 years: strict drawstring (EN 14682) and snag-float gates.
    Child3To14,
    /// Adult wearer (standard machine and garment safety checks).
    Adult,
    /// Non-wearable stepped calibration swatch ONLY (hard-capped geometry, speed, and takedown).
    CalibrationSwatchOnly,
}

impl WearerAgeClass {
    /// True if child-garment safety gates apply.
    #[must_use]
    pub const fn is_child(self) -> bool {
        matches!(self, Self::InfantUnder3 | Self::Child3To14)
    }

    /// True if infant (<3 yr) stricter caps (cut tails, eyelet aperture, wet rubbing/saliva fastness) apply.
    #[must_use]
    pub const fn is_infant(self) -> bool {
        matches!(self, Self::InfantUnder3)
    }
}

/// Hard numeric safety caps enforced on every [`WearerAgeClass::CalibrationSwatchOnly`] program.
pub struct CalibrationSwatchCaps;

impl CalibrationSwatchCaps {
    /// Maximum active needles in a calibration swatch.
    pub const MAX_NEEDLES: u32 = 80;
    /// Maximum courses in a calibration swatch.
    pub const MAX_COURSES: u32 = 200;
    /// Maximum carriage speed fraction of machine maximum (`0.50`).
    pub const MAX_SPEED_FRACTION: f64 = 0.50;
    /// Maximum takedown / roller tension fraction (`0.60`).
    pub const MAX_TAKEDOWN_FRACTION: f64 = 0.60;
    /// Maximum yarn length per swatch, in metres (`40.0 m`).
    pub const MAX_YARN_M: f64 = 40.0;
    /// Transfers are forbidden in uncalibrated swatches.
    pub const ALLOW_TRANSFERS: bool = false;
    /// Bed racking is forbidden in uncalibrated swatches.
    pub const ALLOW_RACK: bool = false;
}

/// Supported knitting target backend classes (Tier A open vs Tier B proprietary handoff).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MachineBackendKind {
    /// Open CMU Knitout v2 (`.k`) intermediate interchange format.
    KnitoutV2,
    /// Kniterate 7E flatbed machine (`.kc`, open `knitout-backend-kniterate` dialect).
    KniterateKc,
    /// Brother KH-930 / KH-270 with open AYAB shield (1-bit indexed PNG + checklist).
    BrotherAyab,
    /// Human hand-knitting CYC vector chart & instructions (PDF / SVG).
    HandKnitChart,
    /// Tier B proprietary Shima Seiki (handoff Knitout v2 ONLY — direct binary refused).
    ShimaSeikiHandoff,
    /// Tier B proprietary Stoll (handoff Knitout v2 ONLY — direct binary refused).
    StollHandoff,
}

impl MachineBackendKind {
    /// True if direct proprietary machine binary emission MUST be refused (`OpaqueProprietaryTarget`).
    #[must_use]
    pub const fn is_opaque_proprietary(self) -> bool {
        matches!(self, Self::ShimaSeikiHandoff | Self::StollHandoff)
    }
}

/// Nominal carriage and mechanism timing kinematics used to synthesize a Regime III
/// [`crate::dye::Regime3IntakeTimeline`] from a verified Knitout program (`FTX-K03`).
///
/// These timings represent software scheduling estimates, never calibrated physical machine speed
/// measurements.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MachineTimingKinematics {
    /// Nominal linear carriage speed across the needle bed, in m/s (`> 0`).
    pub carriage_speed_m_s: f64,
    /// Turnaround dwell duration when reversing carriage direction, in seconds (`>= 0`).
    pub reversal_dwell_s: f64,
    /// Duration of one bed-to-bed transfer (`xfer`) cycle, in seconds (`>= 0`).
    pub xfer_cycle_s: f64,
    /// Duration of one needle-bed racking step (`rack`), in seconds (`>= 0`).
    pub rack_cycle_s: f64,
    /// Nominal operator/program pause dwell budget (`pause`), in seconds (`>= 0`).
    pub pause_budget_s: f64,
}

impl Default for MachineTimingKinematics {
    fn default() -> Self {
        Self {
            carriage_speed_m_s: 0.40,
            reversal_dwell_s: 0.35,
            xfer_cycle_s: 0.90,
            rack_cycle_s: 0.45,
            pause_budget_s: 2.0,
        }
    }
}

impl MachineTimingKinematics {
    /// Validates finite, physically nonnegative timing kinematics (`carriage_speed_m_s > 0`).
    ///
    /// # Errors
    /// [`RefusalCode::NonFinite`] or [`RefusalCode::OutOfRange`].
    pub fn validate(&self) -> Result<(), Refusal> {
        for (name, val) in [
            ("timing.carriage_speed_m_s", self.carriage_speed_m_s),
            ("timing.reversal_dwell_s", self.reversal_dwell_s),
            ("timing.xfer_cycle_s", self.xfer_cycle_s),
            ("timing.rack_cycle_s", self.rack_cycle_s),
            ("timing.pause_budget_s", self.pause_budget_s),
        ] {
            Refusal::finite(name, val)?;
        }
        if self.carriage_speed_m_s <= 0.0
            || self.reversal_dwell_s < 0.0
            || self.xfer_cycle_s < 0.0
            || self.rack_cycle_s < 0.0
            || self.pause_budget_s < 0.0
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "machine timing kinematics require carriage_speed_m_s > 0 and nonnegative dwell/cycle budgets",
            ));
        }
        Ok(())
    }
}

const fn default_supports_pause() -> bool {
    true
}

const fn default_bed_gap_mm() -> f64 {
    6.0
}

const fn default_racking_breaking_elongation() -> f64 {
    0.25
}

/// Typed hardware capability and safety envelope for a knitting machine or manual process.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MachineProfile {
    /// Stable profile identifier.
    pub id: String,
    /// Human-readable machine name.
    pub name: String,
    /// Target backend classification.
    pub backend_kind: MachineBackendKind,
    /// Total needles per bed.
    pub needle_count: u32,
    /// Machine gauge in needles per inch (`E`).
    pub gauge_e: f64,
    /// Physical needle spacing in mm (`25.4 / gauge_e`).
    pub needle_pitch_mm: f64,
    /// True if machine has a back needle bed (V-bed or ribber).
    pub has_back_bed: bool,
    /// True if machine has dedicated transfer sliders (`fs`/`bs`).
    pub has_sliders: bool,
    /// True if machine has motorized yarn-inserting hooks (`inhook`/`releasehook`/`outhook`).
    /// False for Kniterate (grippers `in`/`out`) and Brother AYAB.
    pub has_yarn_inserting_hooks: bool,
    /// True if carriage motion is motorized/automated; false for manual-carriage AYAB and hand knitting.
    pub automated_carriage_control: bool,
    /// True if the target accepts Knitout `pause` directives.
    #[serde(default = "default_supports_pause")]
    pub supports_pause: bool,
    /// True if the target has motorized presser-foot control (`x-presser-mode`).
    #[serde(default)]
    pub supports_presser: bool,
    /// True if racking offsets must be whole needle pitches (`quarter_pitches % 4 == 0`, e.g. Kniterate).
    #[serde(default)]
    pub requires_whole_pitch_racking: bool,
    /// Available yarn carrier identifiers.
    pub carrier_ids: Vec<CarrierId>,
    /// Minimum needle clearance between parked/active carriers (e.g. `2` on Kniterate).
    pub min_carrier_spacing: u32,
    /// Maximum absolute racking in integer quarter-pitches (e.g. `16` = `±4` full pitches on Kniterate).
    pub max_racking_quarter_pitches: i32,
    /// Nominal front-to-back needle-bed gap `g` in mm used in `sqrt(g^2 + (rp/4 * p)^2)` racking strain checks.
    #[serde(default = "default_bed_gap_mm")]
    pub bed_gap_mm: f64,
    /// Reference yarn breaking elongation fraction used for racking strain `SF >= 2.0` gating (`strain <= e_break / 2`).
    #[serde(default = "default_racking_breaking_elongation")]
    pub racking_yarn_breaking_elongation: f64,
    /// Maximum simultaneous loops permitted on one needle hook.
    pub max_loops_per_hook: u8,
    /// Maximum consecutive tucked loops without knitting off.
    pub max_tuck_stack: u8,
    /// Valid dimensionless cam stitch setting range `[min, max]`.
    pub cam_setting_range: [f64; 2],
    /// Recommended yarn linear density range `[min_tex, max_tex]`.
    pub recommended_tex_range: [f64; 2],
    /// Maximum course-count imbalance between left and right short-row regions before roller warning/refusal.
    pub max_roller_imbalance_courses: u32,
    /// Maximum single-span interior float length for child garments, in mm (default `12.0 mm`).
    pub child_float_cap_mm: f64,
    /// Maximum interior cut-tail length for infant garments, in mm (default `20.0 mm`).
    pub infant_tail_cap_mm: f64,
    /// Maximum decorative eyelet aperture diameter for infant garments, in mm (default `6.0 mm`).
    pub infant_eyelet_cap_mm: f64,
    /// True if production garment compilation requires a qualified swatch matching `material_sha256` & `machine_sha256`.
    pub requires_calibration_swatch: bool,
    /// Nominal carriage/transfer/rack/pause timing kinematics for Regime III intake-timeline synthesis.
    #[serde(default)]
    pub timing: MachineTimingKinematics,
}

impl MachineProfile {
    /// Resolves a built-in knitting machine profile by canonical ID or alias, including
    /// parameterized hand-knitting IDs (`"hand-knit-4.0mm"`, `"hand-knit-5.5mm"`, etc., in
    /// `0.1 mm` steps from `1.0 mm` to `25.0 mm`).
    #[must_use]
    pub fn from_id(id: &str) -> Option<Self> {
        match id {
            "kniterate-7e" | "kniterate" => Some(Self::kniterate_7e()),
            "brother-kh930-ayab" | "brother-kh930" | "kh930" => Some(Self::brother_kh930_ayab()),
            "brother-kh270-ayab" | "brother-kh270" | "kh270" => Some(Self::brother_kh270_ayab()),
            "generic-vbed-12e" => Some(Self::generic_vbed_12e()),
            "generic-slider-12e" => Some(Self::generic_slider_12e()),
            "shima-seiki-12e-handoff" | "shima-12e" | "shima" => {
                Some(Self::shima_seiki_12e_handoff())
            }
            "stoll-12e-handoff" | "stoll-12e" | "stoll" => Some(Self::stoll_12e_handoff()),
            "hand-knit" | "hand" => Some(Self::hand_knit(4.0)),
            _ => Self::parse_hand_knit_id(id),
        }
    }

    fn parse_hand_knit_id(id: &str) -> Option<Self> {
        let raw = id.strip_prefix("hand-knit-")?.strip_suffix("mm")?;
        let (whole_str, frac_digit) = match raw.split_once('.') {
            Some((whole, frac)) => {
                if frac.len() != 1 {
                    return None;
                }
                let digit = frac.as_bytes()[0];
                if !digit.is_ascii_digit() {
                    return None;
                }
                (whole, u32::from(digit - b'0'))
            }
            None => (raw, 0),
        };
        if whole_str.is_empty()
            || whole_str.len() > 2
            || (whole_str.len() > 1 && whole_str.starts_with('0'))
            || !whole_str.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        let whole: u32 = whole_str.parse().ok()?;
        let tenths = whole * 10 + frac_digit;
        if !(10..=250).contains(&tenths) {
            return None;
        }
        Some(Self::hand_knit(f64::from(tenths) / 10.0))
    }

    /// Kniterate 7E flatbed V-bed profile (`252` needles, 6 gripper carriers, `±4` whole pitches, dial `0..=15`).
    #[must_use]
    pub fn kniterate_7e() -> Self {
        Self {
            id: "kniterate-7e".to_string(),
            name: "Kniterate 7E Flatbed V-Bed (Open knitout-backend-kniterate dialect)".to_string(),
            backend_kind: MachineBackendKind::KniterateKc,
            needle_count: 252,
            gauge_e: 7.0,
            needle_pitch_mm: 25.4 / 7.0,
            has_back_bed: true,
            has_sliders: false,
            has_yarn_inserting_hooks: false,
            automated_carriage_control: true,
            supports_pause: true,
            supports_presser: false,
            requires_whole_pitch_racking: true,
            carrier_ids: (1..=6).map(|i| CarrierId(i.to_string())).collect(),
            min_carrier_spacing: 2,
            max_racking_quarter_pitches: 16, // +-4 integer pitches
            bed_gap_mm: 6.0,
            racking_yarn_breaking_elongation: 0.25,
            max_loops_per_hook: 3,
            max_tuck_stack: 3,
            cam_setting_range: [0.0, 15.0],
            recommended_tex_range: [60.0, 450.0],
            max_roller_imbalance_courses: 8,
            child_float_cap_mm: 12.0,
            infant_tail_cap_mm: 20.0,
            infant_eyelet_cap_mm: 6.0,
            requires_calibration_swatch: true,
            timing: MachineTimingKinematics {
                carriage_speed_m_s: 0.40,
                reversal_dwell_s: 0.35,
                xfer_cycle_s: 0.90,
                rack_cycle_s: 0.45,
                pause_budget_s: 2.0,
            },
        }
    }

    /// Brother KH-930 standard-gauge (`4.5 mm`, `200` needles) with open AYAB shield (manual carriage).
    #[must_use]
    pub fn brother_kh930_ayab() -> Self {
        Self {
            id: "brother-kh930-ayab".to_string(),
            name: "Brother KH-930 Standard Gauge (4.5 mm, AYAB Manual Carriage)".to_string(),
            backend_kind: MachineBackendKind::BrotherAyab,
            needle_count: 200,
            gauge_e: 25.4 / 4.5,
            needle_pitch_mm: 4.5,
            has_back_bed: true, // optional KR-850 ribber
            has_sliders: false,
            has_yarn_inserting_hooks: false,
            automated_carriage_control: false,
            supports_pause: true,
            supports_presser: false,
            requires_whole_pitch_racking: false,
            carrier_ids: vec![CarrierId("A".to_string()), CarrierId("B".to_string())],
            min_carrier_spacing: 0,
            max_racking_quarter_pitches: 16,
            bed_gap_mm: 4.5,
            racking_yarn_breaking_elongation: 0.25,
            max_loops_per_hook: 3,
            max_tuck_stack: 3,
            cam_setting_range: [0.0, 10.0],
            recommended_tex_range: [50.0, 260.0],
            max_roller_imbalance_courses: 12,
            child_float_cap_mm: 12.0,
            infant_tail_cap_mm: 20.0,
            infant_eyelet_cap_mm: 6.0,
            requires_calibration_swatch: true,
            timing: MachineTimingKinematics {
                carriage_speed_m_s: 0.30,
                reversal_dwell_s: 0.60,
                xfer_cycle_s: 2.50,
                rack_cycle_s: 1.00,
                pause_budget_s: 4.0,
            },
        }
    }

    /// Brother KH-270 bulky-gauge (`9.0 mm`, `114` needles) with open AYAB shield (manual carriage).
    #[must_use]
    pub fn brother_kh270_ayab() -> Self {
        Self {
            id: "brother-kh270-ayab".to_string(),
            name: "Brother KH-270 Bulky Gauge (9.0 mm, AYAB Manual Carriage)".to_string(),
            backend_kind: MachineBackendKind::BrotherAyab,
            needle_count: 114,
            gauge_e: 25.4 / 9.0,
            needle_pitch_mm: 9.0,
            has_back_bed: false,
            has_sliders: false,
            has_yarn_inserting_hooks: false,
            automated_carriage_control: false,
            supports_pause: true,
            supports_presser: false,
            requires_whole_pitch_racking: true,
            carrier_ids: vec![CarrierId("A".to_string()), CarrierId("B".to_string())],
            min_carrier_spacing: 0,
            max_racking_quarter_pitches: 0,
            bed_gap_mm: 9.0,
            racking_yarn_breaking_elongation: 0.25,
            max_loops_per_hook: 3,
            max_tuck_stack: 3,
            cam_setting_range: [0.0, 10.0],
            recommended_tex_range: [220.0, 1000.0],
            max_roller_imbalance_courses: 12,
            child_float_cap_mm: 12.0,
            infant_tail_cap_mm: 20.0,
            infant_eyelet_cap_mm: 6.0,
            requires_calibration_swatch: true,
            timing: MachineTimingKinematics {
                carriage_speed_m_s: 0.25,
                reversal_dwell_s: 0.65,
                xfer_cycle_s: 3.00,
                rack_cycle_s: 1.00,
                pause_budget_s: 4.0,
            },
        }
    }

    /// Generic industrial 12E V-bed Knitout v2 profile (`600` needles, yarn-inserting hooks, no sliders, `supports_pause`).
    #[must_use]
    pub fn generic_vbed_12e() -> Self {
        Self {
            id: "generic-vbed-12e".to_string(),
            name: "Generic 12E V-Bed Industrial (Knitout v2, Yarn-Inserting Hooks)".to_string(),
            backend_kind: MachineBackendKind::KnitoutV2,
            needle_count: 600,
            gauge_e: 12.0,
            needle_pitch_mm: 25.4 / 12.0,
            has_back_bed: true,
            has_sliders: false,
            has_yarn_inserting_hooks: true,
            automated_carriage_control: true,
            supports_pause: true,
            supports_presser: true,
            requires_whole_pitch_racking: false,
            carrier_ids: (1..=10).map(|i| CarrierId(i.to_string())).collect(),
            min_carrier_spacing: 1,
            max_racking_quarter_pitches: 48,
            bed_gap_mm: 3.5,
            racking_yarn_breaking_elongation: 0.25,
            max_loops_per_hook: 4,
            max_tuck_stack: 4,
            cam_setting_range: [0.0, 99.0],
            recommended_tex_range: [20.0, 140.0],
            max_roller_imbalance_courses: 10,
            child_float_cap_mm: 12.0,
            infant_tail_cap_mm: 20.0,
            infant_eyelet_cap_mm: 6.0,
            requires_calibration_swatch: true,
            timing: MachineTimingKinematics {
                carriage_speed_m_s: 0.80,
                reversal_dwell_s: 0.20,
                xfer_cycle_s: 0.45,
                rack_cycle_s: 0.25,
                pause_budget_s: 1.5,
            },
        }
    }

    /// Generic industrial 12E slider-bed Knitout v2 profile (`600` needles, yarn-inserting hooks + transfer sliders, `supports_pause`).
    #[must_use]
    pub fn generic_slider_12e() -> Self {
        let mut prof = Self::generic_vbed_12e();
        prof.id = "generic-slider-12e".to_string();
        prof.name = "Generic 12E Slider V-Bed Industrial (Knitout v2, Hooks + Transfer Sliders)"
            .to_string();
        prof.has_sliders = true;
        prof
    }

    /// Human hand-knitting profile at a stated needle diameter in mm.
    #[must_use]
    pub fn hand_knit(needle_mm: f64) -> Self {
        Self {
            id: format!("hand-knit-{needle_mm:.1}mm"),
            name: format!("Human Hand Knitting ({needle_mm:.1} mm needles)"),
            backend_kind: MachineBackendKind::HandKnitChart,
            needle_count: 1000,
            gauge_e: 25.4 / needle_mm.max(1.0),
            needle_pitch_mm: needle_mm.max(1.0),
            has_back_bed: true,
            has_sliders: false,
            has_yarn_inserting_hooks: false,
            automated_carriage_control: false,
            supports_pause: true,
            supports_presser: false,
            requires_whole_pitch_racking: false,
            carrier_ids: (1..=8).map(|i| CarrierId(i.to_string())).collect(),
            min_carrier_spacing: 0,
            max_racking_quarter_pitches: 32,
            bed_gap_mm: needle_mm.max(1.0) * 1.5,
            racking_yarn_breaking_elongation: 0.25,
            max_loops_per_hook: 4,
            max_tuck_stack: 4,
            cam_setting_range: [1.0, 25.0],
            recommended_tex_range: [30.0, 2000.0],
            max_roller_imbalance_courses: 64,
            child_float_cap_mm: 12.0,
            infant_tail_cap_mm: 20.0,
            infant_eyelet_cap_mm: 6.0,
            requires_calibration_swatch: false,
            timing: MachineTimingKinematics {
                carriage_speed_m_s: 0.05,
                reversal_dwell_s: 1.50,
                xfer_cycle_s: 4.00,
                rack_cycle_s: 2.00,
                pause_budget_s: 5.0,
            },
        }
    }

    /// Shima Seiki 12E Tier-B handoff profile (emits verified Knitout v2 ONLY; direct binary refused).
    #[must_use]
    pub fn shima_seiki_12e_handoff() -> Self {
        Self {
            id: "shima-seiki-12e-handoff".to_string(),
            name: "Shima Seiki 12E Fine Gauge (Knitout v2 Handoff Only)".to_string(),
            backend_kind: MachineBackendKind::ShimaSeikiHandoff,
            needle_count: 600,
            gauge_e: 12.0,
            needle_pitch_mm: 25.4 / 12.0,
            has_back_bed: true,
            has_sliders: true,
            has_yarn_inserting_hooks: true,
            automated_carriage_control: true,
            supports_pause: true,
            supports_presser: true,
            requires_whole_pitch_racking: false,
            carrier_ids: (1..=10).map(|i| CarrierId(i.to_string())).collect(),
            min_carrier_spacing: 1,
            max_racking_quarter_pitches: 48,
            bed_gap_mm: 3.5,
            racking_yarn_breaking_elongation: 0.25,
            max_loops_per_hook: 4,
            max_tuck_stack: 4,
            cam_setting_range: [0.0, 99.0],
            recommended_tex_range: [20.0, 140.0],
            max_roller_imbalance_courses: 10,
            child_float_cap_mm: 12.0,
            infant_tail_cap_mm: 20.0,
            infant_eyelet_cap_mm: 6.0,
            requires_calibration_swatch: true,
            timing: MachineTimingKinematics {
                carriage_speed_m_s: 1.00,
                reversal_dwell_s: 0.18,
                xfer_cycle_s: 0.40,
                rack_cycle_s: 0.22,
                pause_budget_s: 1.5,
            },
        }
    }

    /// Stoll 12E Tier-B handoff profile (emits verified Knitout v2 ONLY; direct `SINTRAL` binary refused).
    #[must_use]
    pub fn stoll_12e_handoff() -> Self {
        Self {
            id: "stoll-12e-handoff".to_string(),
            name: "Stoll 12E Fine Gauge (Knitout v2 Handoff Only)".to_string(),
            backend_kind: MachineBackendKind::StollHandoff,
            needle_count: 600,
            gauge_e: 12.0,
            needle_pitch_mm: 25.4 / 12.0,
            has_back_bed: true,
            has_sliders: true,
            has_yarn_inserting_hooks: true,
            automated_carriage_control: true,
            supports_pause: true,
            supports_presser: true,
            requires_whole_pitch_racking: false,
            carrier_ids: (1..=10).map(|i| CarrierId(i.to_string())).collect(),
            min_carrier_spacing: 1,
            max_racking_quarter_pitches: 48,
            bed_gap_mm: 3.5,
            racking_yarn_breaking_elongation: 0.25,
            max_loops_per_hook: 4,
            max_tuck_stack: 4,
            cam_setting_range: [0.0, 20.0],
            recommended_tex_range: [20.0, 140.0],
            max_roller_imbalance_courses: 10,
            child_float_cap_mm: 12.0,
            infant_tail_cap_mm: 20.0,
            infant_eyelet_cap_mm: 6.0,
            requires_calibration_swatch: true,
            timing: MachineTimingKinematics {
                carriage_speed_m_s: 1.00,
                reversal_dwell_s: 0.18,
                xfer_cycle_s: 0.40,
                rack_cycle_s: 0.22,
                pause_budget_s: 1.5,
            },
        }
    }

    /// Returns a copy of this profile's carriage/mechanism timing kinematics (`self.timing`).
    #[must_use]
    pub const fn timing_kinematics(&self) -> MachineTimingKinematics {
        self.timing
    }

    /// Derives a deterministic, machine-profile-native uncalibrated default gauge directly from
    /// `self.needle_pitch_mm` for exploratory drafting when the caller supplies neither explicit
    /// `--wales`/`--courses` nor a washed [`super::KnitSwatchQualification`].
    ///
    /// Always sets `relaxed_after_wash: false` and `yarn_tex: None`: this is a needle-pitch
    /// geometric prior (0.60 wales/pitch, 0.80 courses/pitch, rounded to 0.5 per 100 mm), NEVER a
    /// measured yarn gauge or production qualification.
    #[must_use]
    pub fn default_uncalibrated_gauge(&self) -> super::ir::GaugeSpec {
        let pitch = self.needle_pitch_mm.max(0.5);
        let round_half = |raw: f64| ((raw * 2.0).round().max(2.0)) / 2.0;
        let wales_per_100mm = round_half(60.0 / pitch);
        let courses_per_100mm = round_half(80.0 / pitch);
        super::ir::GaugeSpec {
            wales_per_100mm,
            courses_per_100mm,
            needle_pitch_mm: self.needle_pitch_mm,
            yarn_tex: None,
            thickness_mm: Some(2.0),
            relaxed_after_wash: false,
        }
    }

    /// Validates internal invariants of this machine profile.
    ///
    /// # Errors
    /// [`RefusalCode::InvalidDocument`] or [`RefusalCode::OutOfRange`].
    pub fn validate(&self) -> Result<(), Refusal> {
        if self.id.trim().is_empty() || self.needle_count == 0 || self.carrier_ids.is_empty() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "machine profile requires non-empty id, needle_count > 0, and >= 1 carrier",
            ));
        }
        let mut seen_carriers = BTreeSet::new();
        for cid in &self.carrier_ids {
            CarrierId::new(cid.as_str())?;
            if !seen_carriers.insert(cid.as_str()) {
                return Err(Refusal::new(
                    RefusalCode::InvalidDocument,
                    format!(
                        "machine profile contains duplicate carrier '{}'",
                        cid.as_str()
                    ),
                ));
            }
        }
        for (name, val) in [
            ("gauge_e", self.gauge_e),
            ("needle_pitch_mm", self.needle_pitch_mm),
            ("bed_gap_mm", self.bed_gap_mm),
            (
                "racking_yarn_breaking_elongation",
                self.racking_yarn_breaking_elongation,
            ),
            ("cam_setting_range[0]", self.cam_setting_range[0]),
            ("cam_setting_range[1]", self.cam_setting_range[1]),
            ("recommended_tex_range[0]", self.recommended_tex_range[0]),
            ("recommended_tex_range[1]", self.recommended_tex_range[1]),
            ("child_float_cap_mm", self.child_float_cap_mm),
            ("infant_tail_cap_mm", self.infant_tail_cap_mm),
            ("infant_eyelet_cap_mm", self.infant_eyelet_cap_mm),
        ] {
            Refusal::finite(name, val)?;
        }
        if self.gauge_e <= 0.0
            || self.needle_pitch_mm <= 0.0
            || self.bed_gap_mm <= 0.0
            || self.racking_yarn_breaking_elongation <= 0.0
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "machine gauge_e, needle_pitch_mm, bed_gap_mm, and racking_yarn_breaking_elongation must be positive",
            ));
        }
        if self.max_loops_per_hook == 0
            || self.max_tuck_stack == 0
            || self.max_racking_quarter_pitches < 0
            || self.child_float_cap_mm <= 0.0
            || self.infant_tail_cap_mm <= 0.0
            || self.infant_eyelet_cap_mm <= 0.0
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "machine hook/tuck limits, racking cap, and child safety caps must be valid positive bounds",
            ));
        }
        if self.cam_setting_range[0] > self.cam_setting_range[1]
            || self.recommended_tex_range[0] <= 0.0
            || self.recommended_tex_range[0] > self.recommended_tex_range[1]
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                "invalid cam_setting_range or recommended_tex_range",
            ));
        }
        self.timing.validate()?;
        Ok(())
    }

    /// Canonical SHA-256 digest of this hardware profile.
    ///
    /// # Errors
    /// Same as [`canonical_json_sha256`].
    pub fn canonical_sha256(&self) -> Result<String, Refusal> {
        canonical_json_sha256(self)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_profile_validate_rejects_invalid_racking_geometry_and_timing() {
        let base = MachineProfile::kniterate_7e();
        base.validate().unwrap();

        let mut nan_gap = base.clone();
        nan_gap.bed_gap_mm = f64::NAN;
        assert_eq!(nan_gap.validate().unwrap_err().code, RefusalCode::NonFinite);

        let mut zero_gap = base.clone();
        zero_gap.bed_gap_mm = 0.0;
        assert_eq!(
            zero_gap.validate().unwrap_err().code,
            RefusalCode::OutOfRange
        );

        let mut nan_elong = base.clone();
        nan_elong.racking_yarn_breaking_elongation = f64::NAN;
        assert_eq!(
            nan_elong.validate().unwrap_err().code,
            RefusalCode::NonFinite
        );

        let mut zero_elong = base.clone();
        zero_elong.racking_yarn_breaking_elongation = 0.0;
        assert_eq!(
            zero_elong.validate().unwrap_err().code,
            RefusalCode::OutOfRange
        );

        let mut bad_timing = base;
        bad_timing.timing.carriage_speed_m_s = 0.0;
        assert_eq!(
            bad_timing.validate().unwrap_err().code,
            RefusalCode::OutOfRange
        );
    }

    #[test]
    fn machine_profile_from_id_resolves_canonical_and_parameterized_hand_knit_ids() {
        for (id, expected_id, expected_pitch) in [
            ("hand-knit", "hand-knit-4.0mm", 4.0),
            ("hand", "hand-knit-4.0mm", 4.0),
            ("hand-knit-4.0mm", "hand-knit-4.0mm", 4.0),
            ("hand-knit-4mm", "hand-knit-4.0mm", 4.0),
            ("hand-knit-3.5mm", "hand-knit-3.5mm", 3.5),
            ("hand-knit-1.0mm", "hand-knit-1.0mm", 1.0),
            ("hand-knit-25.0mm", "hand-knit-25.0mm", 25.0),
            ("kniterate-7e", "kniterate-7e", 25.4 / 7.0),
            ("brother-kh930", "brother-kh930-ayab", 4.5),
            ("shima", "shima-seiki-12e-handoff", 25.4 / 12.0),
            ("stoll", "stoll-12e-handoff", 25.4 / 12.0),
        ] {
            let profile = MachineProfile::from_id(id).expect(id);
            assert_eq!(profile.id, expected_id);
            assert!((profile.needle_pitch_mm - expected_pitch).abs() <= 1e-12);
            profile.validate().unwrap();
        }
        for invalid in [
            "",
            "hand-knit-",
            "hand-knit-mm",
            "hand-knit-0.9mm",
            "hand-knit-0.5mm",
            "hand-knit-25.1mm",
            "hand-knit-4.25mm",
            "hand-knit-4.00mm",
            "hand-knit-04.0mm",
            "hand-knit-4.mm",
            "hand-knit-.5mm",
            "hand-knit-+4.0mm",
            "hand-knit--4.0mm",
            "hand-knit- 4.0mm",
            "hand-knit-4.0mm ",
            "hand-knit-NaNmm",
            "hand-knit-bogus",
        ] {
            assert!(
                MachineProfile::from_id(invalid).is_none(),
                "expected invalid machine ID '{invalid}' to refuse"
            );
        }
    }

    #[test]
    fn default_uncalibrated_gauge_scales_monotonically_with_machine_pitch_and_never_claims_washed()
    {
        let profiles = [
            MachineProfile::generic_vbed_12e(),
            MachineProfile::shima_seiki_12e_handoff(),
            MachineProfile::stoll_12e_handoff(),
            MachineProfile::kniterate_7e(),
            MachineProfile::hand_knit(4.0),
            MachineProfile::brother_kh930_ayab(),
            MachineProfile::brother_kh270_ayab(),
        ];
        let mut prev_pitch = 0.0_f64;
        let mut prev_wales = f64::INFINITY;
        for prof in &profiles {
            let g = prof.default_uncalibrated_gauge();
            g.validate().unwrap();
            assert!(!g.relaxed_after_wash);
            assert!(g.yarn_tex.is_none());
            assert!((g.needle_pitch_mm - prof.needle_pitch_mm).abs() <= 1e-12);
            if prof.needle_pitch_mm > prev_pitch + 1e-9 {
                assert!(
                    g.wales_per_100mm < prev_wales,
                    "coarser machine '{}' ({:.3} mm) must have fewer wales/100mm than finer machine ({} >= {})",
                    prof.id,
                    prof.needle_pitch_mm,
                    g.wales_per_100mm,
                    prev_wales
                );
            }
            prev_pitch = prof.needle_pitch_mm;
            prev_wales = g.wales_per_100mm;
        }
        // Kniterate 7E default must be native 7E gauge (16.5 w/100mm, 22.0 c/100mm), never 12E 24/32.
        let k7 = MachineProfile::kniterate_7e().default_uncalibrated_gauge();
        assert!((k7.wales_per_100mm - 16.5).abs() <= 1e-12);
        assert!((k7.courses_per_100mm - 22.0).abs() <= 1e-12);
        // 12E industrial default must be finer (28.5 w/100mm, 38.0 c/100mm).
        let g12 = MachineProfile::generic_vbed_12e().default_uncalibrated_gauge();
        assert!((g12.wales_per_100mm - 28.5).abs() <= 1e-12);
        assert!((g12.courses_per_100mm - 38.0).abs() <= 1e-12);
    }
}
