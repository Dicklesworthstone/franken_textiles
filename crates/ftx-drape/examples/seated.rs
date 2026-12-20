//! Continue a standing chart outfit through a prescribed seated bend.
//! cargo run --release -p ftx-drape --example seated -- DRAPE_DIR CHART.json MODEL.ftxbody NEW_DIR [LAST_STEP [PROGRESS.jsonl]]
//! Steps 1..=48 bend over one second. By default the cloth then settles for up to
//! another second. Append --slow-bend for a two-second bend with eased endpoints
//! (steps 1..=96), followed by the same settling time. Keep this choice on restart.
//! After the full hold, an explicit later LAST_STEP can continue an unquiet
//! checkpoint for up to 48 more steps per run. The missed deadline stays gated.
//! To continue an interrupted run, give a fresh directory,
//! the desired last step and the old progress.jsonl. Output covers this segment.
//! Append --split-next to solve the next bend interval in eight smaller steps.
//! Resuming inside such an interval automatically finishes it in eighths.
//! --max-cloth-turn-deg D refines rapid folds within the same body chords.
//! --substeps N caps each advance at 1/(48*N) seconds, including during holds.
//! --newton-tol-m-s V tightens the standing solve's correction threshold.
//! Both settings persist on restart. Changing either starts a fresh quiet count.
//! --refine-vertex V [--refine-levels 1|2] splits the spokes of one interior
//! fan at the standing state or a coarse checkpoint. Repeat the same options to resume.
//! Add --sew-refined alone with the refinement flags to produce a new standing
//! recording first. Use --sewn-start DIR with the same refinement for each bend segment.
//! Keep the standing drape's damping unless explicitly overriding its Rayleigh
//! times with --rayleigh-membrane-s S and/or --rayleigh-bending-s S.
//! Use ftx render NEW_DIR to inspect the endpoint seams and strain.
//! The legs follow the wardrobe chart proxy. No chair, floor or arm motion.

use std::error::Error;
use std::f64::consts::FRAC_PI_2;
use std::fs;
use std::io::{BufRead, BufReader, BufWriter, Write};
use std::path::Path;

use ftx_body::{
    AnnyModel, BodyFrames, FootCollider, HandCollider, Pose, Wearer, clothing_skin_with_limbs,
    fit_tape, pose_deltas, skin_mesh, tape_targets,
};
use ftx_core::{Vec3, det::sin_cos, np::percentile, receipt::sha256_hex};
use ftx_drape::animation::{ReplayContact, pc2, seam_colours, strain_colours};
use ftx_drape::damping::DampingOptions;
use ftx_drape::motion::{MotionOptions, advance_body_carried, cloth_turn_slope};
use ftx_drape::point_cache::{MAX_CACHE_BYTES, PointCache};
use ftx_drape::render::read_obj;
use ftx_drape::run::{
    DrapeBody, DrapeOptions, DrapeState, refined_placement_from_cache, restart_from_cache,
    restart_refined_from_cache,
};
use ftx_drape::scene::Scene;
use ftx_drape::start::{edge_strain, face_edges};
use ftx_drape::{ContactParams, GarmentMesh, material};
use ftx_pattern::Pattern;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const STEPS: usize = 48;
const DT: f64 = 1. / STEPS as f64;
const PARTS: usize = 8;
const TICK_S: f64 = DT / PARTS as f64;
const QUIET_SPEED_M_S: f64 = 0.001;

#[derive(Clone, Copy, PartialEq)]
enum Bend {
    Linear,
    Eased,
}

impl Bend {
    fn steps(self) -> usize {
        match self {
            Self::Linear => STEPS,
            Self::Eased => 2 * STEPS,
        }
    }

    fn fraction(self, tick: usize) -> f64 {
        let elapsed = tick.min(self.steps() * PARTS) as f64 * TICK_S;
        match self {
            Self::Linear => elapsed,
            Self::Eased => {
                // Cubic with zero endpoint slopes. Only the body target is prescribed.
                let u = elapsed * 0.5;
                u * u * (3. - 2. * u)
            }
        }
    }
}

// The standing solve still owns the source key. Refine the same initial state
// without rewriting its report, pose schedule, or material parameters.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
struct Resolution {
    substeps: usize,
    newton_tol_m_s: f64,
}

impl Resolution {
    fn check(self, source_tol: f64) -> Result<Self, &'static str> {
        if !(1..=MotionOptions::default().max_trials).contains(&self.substeps) {
            return Err("expected a positive substep count within the motion trial budget");
        }
        if !self.newton_tol_m_s.is_finite()
            || self.newton_tol_m_s <= 0.
            || self.newton_tol_m_s > source_tol
        {
            return Err(
                "Newton tolerance must be finite, positive and at most the standing tolerance",
            );
        }
        Ok(self)
    }
}

// This example always uses implicit Euler, constant barriers and a history-free
// material. Each completed line holds a whole accepted step, in welded order.
#[derive(Serialize, Deserialize)]
struct Progress {
    source: String,
    // Whole intervals completed, then elapsed eighths of the next interval.
    step: usize,
    #[serde(default)]
    eighth: usize,
    #[serde(default)]
    quiet: usize,
    x: Vec<Vec3>,
    v: Vec<Vec3>,
    // Keep the accepted solves if a later interval fails before motion.json is written.
    // They are evidence for this interval only, never inputs to a resumed solve.
    #[serde(skip_deserializing)]
    accepted_samples: Vec<Value>,
    // Like --split-next, the substep resolution may change at a checkpoint.
    max_cloth_turn_deg: Option<f64>,
    resolution: Option<Resolution>,
}

impl Progress {
    fn quiet_at(&self, previous: Resolution, next: Resolution, turn: Option<f64>) -> usize {
        if previous == next && self.max_cloth_turn_deg == turn {
            self.quiet
        } else {
            0
        }
    }

    fn tick(&self, last: usize, schedule: Bend) -> Option<usize> {
        let deadline = schedule.steps() + STEPS;
        // A diagnostic continuation must start from the failed hold. Do not let
        // a longer request skip the original endpoint and its report.
        if last > deadline && (self.step < deadline || last.saturating_sub(self.step) > STEPS) {
            return None;
        }
        last.checked_mul(PARTS)?;
        if self.step >= last
            || self.eighth >= PARTS
            || (self.step >= schedule.steps() && self.eighth != 0)
            || (self.step <= schedule.steps() && self.quiet != 0)
            || self.quiet >= 3
            || (self.quiet > 0 && !self.v.iter().all(|v| v.norm() <= QUIET_SPEED_M_S))
        {
            return None;
        }
        let tick = self.step * PARTS + self.eighth;
        (tick > 0).then_some(tick)
    }
}

fn next_tick(tick: usize, split: bool) -> usize {
    tick + if split || !tick.is_multiple_of(PARTS) {
        1
    } else {
        PARTS
    }
}

fn latest(input: impl BufRead) -> Result<Progress, Box<dyn Error>> {
    let mut previous = Vec::new();
    let mut line = Vec::new();
    let mut reader = input;
    loop {
        line.clear();
        reader.read_until(b'\n', &mut line)?;
        if !line.ends_with(b"\n") {
            if !line.is_empty() {
                eprintln!("incomplete last checkpoint, reading the previous complete step");
            }
            break;
        }
        std::mem::swap(&mut previous, &mut line);
    }
    Ok(serde_json::from_slice(&previous)?)
}

// Chart proportions from showcase/components/atelier3d/portrait.ts, in the
// solver's frame (+z up, -y forwards). Integrate the rotating tangent along
// two arcs of fixed length. Only the body is prescribed, never the cloth.
fn bend(p: Vec3, floor: f64, height: f64, fraction: f64) -> Vec3 {
    let hip = 0.563;
    let d = hip - (p.z - floor) / height;
    if d <= 0. || fraction == 0. || p.x.abs() > 0.20 * height {
        return p;
    }
    let (axis, thigh, knee): (f64, f64, f64) = if height < 1. {
        (0.077, 0.025, 0.088)
    } else {
        (0.062, 0.065, 0.072)
    };
    let offset = -p.y / height - axis;
    let radius = 0.128;
    let (s, c) = sin_cos(fraction * (d / radius).min(FRAC_PI_2));
    let inner = radius / fraction - offset;
    let mut z = hip - inner * s;
    let mut front = axis + radius / fraction - inner * c;
    let past_hip = d - radius * FRAC_PI_2;
    if past_hip > 0. {
        z -= thigh.min(past_hip) * c;
        front += thigh.min(past_hip) * s;
        let past_thigh = past_hip - thigh;
        if past_thigh > 0. {
            let outer = knee / fraction + offset;
            let (sk, ck) = sin_cos(fraction * (FRAC_PI_2 - past_thigh / knee).max(0.));
            z += outer * (sk - s) - (past_thigh - knee * FRAC_PI_2).max(0.);
            front += outer * (ck - c);
        }
    }
    Vec3::new(p.x, -front * height, floor + z * height)
}

fn motion_damping(
    report: &Value,
    membrane: Option<f64>,
    bending: Option<f64>,
) -> Result<DampingOptions, Box<dyn Error>> {
    // Serde also accepts positional struct arrays. An empty array in a damaged
    // report must not silently select default damping or standard air drag.
    let mut damping = match report["numerical"].get("damping") {
        None => DampingOptions::default(),
        Some(value) if value.is_object() && !value["air_drag"].is_array() => {
            serde_json::from_value(value.clone())?
        }
        Some(_) => return Err("expected named damping and air drag settings".into()),
    };
    damping.validate()?;
    if let Some(seconds) = membrane {
        damping.rayleigh_membrane_s = seconds;
    }
    if let Some(seconds) = bending {
        damping.rayleigh_bending_s = seconds;
    }
    damping.validate()?;
    Ok(damping)
}

fn named<T: serde::de::DeserializeOwned>(value: &Value) -> Result<T, Box<dyn Error>> {
    if !value.is_object() {
        return Err("expected named mechanical settings".into());
    }
    Ok(serde_json::from_value(value.clone())?)
}

fn motion_options(report: &Value, damping: DampingOptions) -> Result<DrapeOptions, Box<dyn Error>> {
    let n = report["numerical"]
        .as_object()
        .ok_or("missing numerical settings")?;
    // This example stores positions and velocities only. It cannot continue
    // acceleration history or independently adapted contact stiffnesses.
    for key in ["integrator", "adaptive_barrier"] {
        if n.contains_key(key) {
            return Err(format!("seated checkpoints cannot restore {key}").into());
        }
    }
    let mut opts = DrapeOptions {
        damping,
        self_contact: Some(ContactParams {
            thickness: 0.002,
            ..DrapeOptions::default().contact
        }),
        ..DrapeOptions::default()
    };
    if let Some(value) = n.get("bending_model") {
        opts.bending_model = serde_json::from_value(value.clone())?;
    }
    if let Some(value) = n.get("compression_model") {
        opts.compression_model = serde_json::from_value(value.clone())?;
    }
    if let Some(value) = report.get("compression_factor") {
        opts.compression = serde_json::from_value(value.clone())?;
    }
    if let Some(value) = n.get("newton_correction_speed_tolerance_m_s") {
        opts.tol = serde_json::from_value(value.clone())?;
    }
    if let Some(value) = n.get("construction") {
        opts.construction = named(&value["options"])?;
    }
    if let Some(value) = n.get("mesh") {
        opts.mesh = named(&value["options"])?;
    }
    if let Some(value) = n.get("stick_slip") {
        opts.stick_slip = Some(named(value)?);
    }
    if let Some(value) = n.get("self_stick_slip") {
        opts.self_stick_slip = Some(named(value)?);
    }
    opts.validate()?;
    Ok(opts)
}

fn standing_options(
    report: &Value,
    mut opts: DrapeOptions,
) -> Result<DrapeOptions, Box<dyn Error>> {
    let n = &report["numerical"];
    if n.get("newton_strategy").is_some() {
        return Err("refined sewing requires the standard projected Newton solve".into());
    }
    opts.sew_steps = serde_json::from_value(n["sew"]["steps"].clone())?;
    opts.drape_steps = serde_json::from_value(n["drape"]["steps"].clone())?;
    opts.step = serde_json::from_value(n["time_step_s"].clone())?;
    opts.max_settle_steps = 0;
    opts.time_subdivision = None;
    if let Some(tail) = n.get("settling") {
        opts.max_settle_steps = serde_json::from_value(tail["max_steps"].clone())?;
        let extra = serde_json::from_value(tail["steps"].clone())?;
        opts.drape_steps = opts
            .drape_steps
            .checked_sub(extra)
            .ok_or("invalid settling tail")?;
        if extra > opts.max_settle_steps || tail["gravity_steps"] != n["drape"]["steps"] {
            return Err("inconsistent settling schedule".into());
        }
    }
    if let Some(subdivision) = n.get("time_subdivision") {
        opts.time_subdivision = Some(named(&subdivision["policy"])?);
    }
    if opts.sew_steps == 0 || opts.drape_steps == 0 {
        return Err("expected both sewing and gravity".into());
    }
    opts.validate()?;
    Ok(opts)
}

fn check_sewn_recording(
    original: &Value,
    fine: &Value,
    map: &Value,
    source: &str,
    digest: &str,
    options: DrapeOptions,
) -> Result<(), Box<dyn Error>> {
    let receipt = &fine["local_refinement"];
    let n = &fine["numerical"];
    if receipt["source"] != source
        || receipt["pc2_sha256"] != digest
        || receipt["before_sewing"] != true
        || n["gravity_simulated"] != true
        || n["settled"] != true
        || fine["settled"] != true
        || fine["gating"] != json!([])
        || fine["self_contact"]["audit"] != "passed"
        || fine["self_contact"]["thickness_mm"] != original["self_contact"]["thickness_mm"]
        || fine["material"]["assignment_sha256"] != original["material"]["assignment_sha256"]
        || fine["cloth_offset_mm"] != original["cloth_offset_mm"]
        || n["drape"]["thickness"].as_f64().map(|t| t * 1000.)
            != original["cloth_offset_mm"].as_f64()
        || n["sew"]["steps"] != map["frames"]["sew"]
        || n["drape"]["steps"] != map["frames"]["drape"]
        || standing_options(fine, motion_options(fine, options.damping)?)? != options
        || motion_damping(fine, None, None)? != motion_damping(original, None, None)?
    {
        return Err("expected the matching, settled, ungated fine recording".into());
    }
    Ok(())
}

fn motion_mechanics(opts: &DrapeOptions) -> Value {
    let default = DrapeOptions::default();
    if opts.bending_model == default.bending_model
        && opts.compression_model == default.compression_model
        && opts.compression == default.compression
        && opts.tol == default.tol
        && opts.construction == default.construction
        && opts.mesh == default.mesh
        && opts.stick_slip.is_none()
        && opts.self_stick_slip.is_none()
    {
        return Value::Null;
    }
    json!({
        "bending_model": opts.bending_model, "compression_model": opts.compression_model,
        "compression_factor": opts.compression, "newton_correction_speed_tolerance_m_s": opts.tol,
        "construction": opts.construction, "mesh": opts.mesh,
        "stick_slip": opts.stick_slip, "self_stick_slip": opts.self_stick_slip
    })
}

fn motion_source(source: String, opts: &DrapeOptions) -> Result<String, serde_json::Error> {
    // Keep both existing source keys for runs that actually used the default laws.
    let mechanics = motion_mechanics(opts);
    let damping = opts.damping;
    if !mechanics.is_null() {
        Ok(sha256_hex(&serde_json::to_vec(&(
            source, damping, mechanics,
        ))?))
    } else if damping.is_default() {
        Ok(source)
    } else {
        Ok(sha256_hex(&serde_json::to_vec(&(source, damping))?))
    }
}

// A short loaded seam can disappear from both percentiles. Keep its
// unwelded pattern indices so the individual cut edge can be inspected.
fn strain_report(mesh: &GarmentMesh, edges: &[(usize, usize)], x: &[Vec3]) -> Value {
    let values = edge_strain(x, &mesh.verts2d, edges);
    let describe = |(k, strain): (usize, &f64)| {
        let (a, b) = edges[k];
        let boundary = mesh.index.iter().find_map(|((_, name), ids)| {
            ids.windows(2)
                .any(|pair| pair == [a, b] || pair == [b, a])
                .then_some(name)
        });
        json!({
            "strain": strain, "vertices": [a, b],
            "instance": mesh.instances[mesh.owner[a]], "boundary": boundary,
            "flat_mm": (mesh.verts2d[a] - mesh.verts2d[b]).norm(),
            "length_mm": (x[a] - x[b]).norm() * 1000.
        })
    };
    let indexed = values.iter().enumerate();
    json!({
        "p05": percentile(&values, 5.), "p95": percentile(&values, 95.),
        "min": indexed.clone().min_by(|a, b| a.1.total_cmp(b.1)).map(describe),
        "max": indexed.max_by(|a, b| a.1.total_cmp(b.1)).map(describe)
    })
}

// The centre retains its unwelded index. New rings redistribute its lumped
// inertia even though the total mass and the original rim stay fixed.
fn refinement_mechanics(scene: &Scene, centre: usize) -> Result<Value, Box<dyn Error>> {
    let solver = &scene.solver;
    let model = &solver.model;
    let hinges: f64 = (0..model.hinges.len())
        .map(|i| model.hinge_energy(i, &solver.x))
        .sum();
    let panels = solver.panel_bending_energy()?;
    let kinetic: f64 = model
        .mass
        .iter()
        .zip(&solver.v)
        .map(|(m, v)| 0.5 * m * v.norm2())
        .sum();
    if !hinges.is_finite() || !panels.is_finite() || !kinetic.is_finite() {
        return Err("non-finite refinement energy".into());
    }
    Ok(json!({
        "centre_mass_kg":model.mass[scene.weld[centre]],
        "hinge_bending_j":hinges, "panel_bending_j":panels, "kinetic_j":kinetic
    }))
}

fn check_standing(scene: &Scene, report: &Value, dir: &Path) -> Result<f64, Box<dyn Error>> {
    let mass = scene.solver.model.mass.iter().sum::<f64>();
    if (mass - report["mass_kg"].as_f64().ok_or("missing mass")?).abs() > 1e-10
        || report["cloth_offset_mm"] != scene.target_thickness * 1000.
    {
        return Err("the cloth mass or body offset changed".into());
    }
    let standing = scene.positions();
    let garment = read_obj(&fs::read_to_string(dir.join("garment.obj"))?)?;
    if garment.triangles != scene.mesh.faces
        || garment.vertices.len() != standing.len()
        || garment
            .vertices
            .iter()
            .zip(&standing)
            .any(|(v, p)| [v.x, v.y, v.z].map(|x| x as f32 as f64) != [p.x, p.y, p.z])
    {
        return Err("the cut or PC2 disagrees with the standing garment".into());
    }
    Ok(mass)
}

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    let first_flag = args
        .iter()
        .enumerate()
        .skip(5)
        .find(|(_, arg)| arg.as_encoded_bytes().starts_with(b"--"))
        .map_or(args.len(), |(index, _)| index);
    let (args, flags) = args.split_at(first_flag);
    let mut split = false;
    let mut schedule = Bend::Linear;
    let mut max_cloth_turn_deg = None;
    let mut substeps = None;
    let mut newton_tol = None;
    let mut refine_vertex = None;
    let mut refine_levels = None;
    let mut sew_refined = false;
    let mut sewn_start = None;
    let mut membrane = None;
    let mut bending = None;
    let mut flags = flags.iter();
    while let Some(arg) = flags.next() {
        let flag = arg.to_str().ok_or("expected an option")?;
        let mut number = || {
            flags
                .next()
                .and_then(|s| s.to_str()?.parse::<f64>().ok())
                .ok_or_else(|| format!("expected a number after {flag}"))
        };
        match flag {
            "--sew-refined" if !sew_refined => sew_refined = true,
            "--sewn-start" if sewn_start.is_none() => {
                sewn_start = Some(Path::new(flags.next().ok_or("expected a sewn directory")?));
            }
            "--refine-vertex" if refine_vertex.is_none() => {
                refine_vertex = Some(
                    flags
                        .next()
                        .and_then(|s| s.to_str()?.parse::<usize>().ok())
                        .ok_or("expected a zero-based garment vertex")?,
                );
            }
            "--refine-levels" if refine_levels.is_none() => {
                refine_levels = Some(
                    flags
                        .next()
                        .and_then(|s| s.to_str()?.parse::<usize>().ok())
                        .filter(|n| (1..=2).contains(n))
                        .ok_or("expected one or two refinement levels")?,
                );
            }
            "--split-next" if !split => split = true,
            "--slow-bend" if schedule == Bend::Linear => schedule = Bend::Eased,
            "--substeps" if substeps.is_none() => {
                substeps = Some(
                    flags
                        .next()
                        .and_then(|s| s.to_str()?.parse::<usize>().ok())
                        .ok_or("expected an integer after --substeps")?,
                );
            }
            "--newton-tol-m-s" if newton_tol.is_none() => newton_tol = Some(number()?),
            "--max-cloth-turn-deg" if max_cloth_turn_deg.is_none() => {
                let deg = number()?;
                cloth_turn_slope(deg)?;
                max_cloth_turn_deg = Some(deg);
            }
            "--rayleigh-membrane-s" if membrane.is_none() => membrane = Some(number()?),
            "--rayleigh-bending-s" if bending.is_none() => bending = Some(number()?),
            _ => return Err(format!("unknown or repeated option {flag}").into()),
        }
    }
    if refine_levels.is_some() && refine_vertex.is_none() {
        return Err("--refine-levels requires --refine-vertex".into());
    }
    if (sew_refined || sewn_start.is_some()) && refine_vertex.is_none() {
        return Err("sewing or loading a fine start requires --refine-vertex".into());
    }
    if sew_refined
        && (sewn_start.is_some()
            || args.len() != 5
            || split
            || schedule != Bend::Linear
            || substeps.is_some()
            || newton_tol.is_some()
            || max_cloth_turn_deg.is_some()
            || membrane.is_some()
            || bending.is_some())
    {
        return Err("--sew-refined prepares just the standing drape. Use motion options with --sewn-start DIR.".into());
    }
    if !(5..=7).contains(&args.len()) {
        return Err(
            "expected DRAPE_DIR CHART.json MODEL.ftxbody NEW_DIR [LAST_STEP [PROGRESS.jsonl]] [--split-next] [--slow-bend] [--substeps N] [--newton-tol-m-s V] [--max-cloth-turn-deg D] [--refine-vertex V [--refine-levels 1|2] [--sew-refined | --sewn-start DIR]] [--rayleigh-membrane-s S] [--rayleigh-bending-s S]"
                .into(),
        );
    }
    let end_step = schedule.steps() + STEPS;
    let last = match args.get(5) {
        Some(n) => n.to_string_lossy().parse::<usize>()?,
        None => end_step,
    };
    if last == 0 || (last > end_step && args.get(6).is_none()) {
        return Err(format!(
            "LAST_STEP must be in 1..={end_step} without a completed hold checkpoint"
        )
        .into());
    }
    let dir = Path::new(&args[1]);
    let out = Path::new(&args[4]);
    let read = |name| fs::read(dir.join(name));
    let report_bytes = read("sim_report.json")?;
    let report: Value = serde_json::from_slice(&report_bytes)?;
    let damping = motion_damping(&report, membrane, bending)?;
    let mut opts = motion_options(&report, damping)?;
    if sew_refined || sewn_start.is_some() {
        opts = standing_options(&report, opts)?;
    }
    let checkpoint = args
        .get(6)
        .map(|path| latest(BufReader::new(fs::File::open(path)?)))
        .transpose()?;
    let previous = checkpoint
        .as_ref()
        .and_then(|saved| saved.resolution)
        .unwrap_or(Resolution {
            substeps: 1,
            newton_tol_m_s: opts.tol,
        })
        .check(opts.tol)?;
    let resolution = Resolution {
        substeps: substeps.unwrap_or(previous.substeps),
        newton_tol_m_s: newton_tol.unwrap_or(previous.newton_tol_m_s),
    }
    .check(opts.tol)?;
    let options = MotionOptions {
        max_step_s: DT / resolution.substeps as f64,
        max_cloth_turn_deg,
        ..MotionOptions::default()
    };
    let bytes = fs::read(&args[2])?;
    let arm_deg = report["arm_deg"].as_f64().ok_or("missing arm angle")?;
    if report["measurements_sha256"] != sha256_hex(&bytes)
        || report["hand_collider"] != "full"
        || report["foot_collider"] != "convex"
        || report["self_contact"]["thickness_mm"] != 2.0
        || report["self_contact"]["audit"] != "passed"
        || report["numerical"]["gravity_simulated"] != true
        || report["numerical"]["settled"] != true
        || report["settled"] != true
        || report["gating"] != json!([])
    {
        return Err("expected the matching settled, ungated full-hand chart outfit".into());
    }
    let chart = serde_json::from_slice(&bytes)?;
    let model = AnnyModel::load(Path::new(&args[3]), false)?;
    let wearer = Wearer::from_measurements(&chart)?;
    let fit = fit_tape(&model, &wearer, &tape_targets(&chart)?, &Pose::drape())?;
    let pose = Pose {
        arm_abduction_deg: Some(arm_deg),
        ..Pose::drape()
    };
    let rest = model.rest(&fit.params)?;
    let posed = model.pose(&rest, &pose_deltas(&model, &rest, &pose, 1.)?)?;
    let frames = BodyFrames::new(&model, &posed)?;
    let skin = clothing_skin_with_limbs(
        &model,
        &posed.vertices,
        HandCollider::Full,
        FootCollider::Convex,
    )?;
    let mut full = skin_mesh(&posed.vertices, &model.data().faces)?;
    let original = read_obj(&fs::read_to_string(dir.join("body.obj"))?)?;
    if full.vertices != original.vertices || full.triangles != original.triangles {
        return Err("the chart and model did not reproduce the original standing body".into());
    }
    let floor = full
        .vertices
        .iter()
        .map(|p| p.z)
        .fold(f64::INFINITY, f64::min);
    let height = full.vertices.iter().map(|p| p.z - floor).fold(0., f64::max);
    if (height - 0.87).abs().min((height - 1.10).abs()) > 0.001 {
        return Err("the seated proxy only covers the two wardrobe chart heights".into());
    }
    let body = DrapeBody {
        frames: &frames,
        collision: (&skin.vertices, &skin.triangles),
        display: (&full.vertices, &full.triangles),
        arm_deg,
        arm_pose: None,
    };
    let cut = read("outfit_pattern.json")?;
    let pattern = Pattern::new(serde_json::from_slice(&cut)?);
    let inputs = material::resolve(&pattern, &opts)?;
    if !inputs.report["assignment_sha256"].is_string()
        || inputs.report["assignment_sha256"] != report["material"]["assignment_sha256"]
    {
        return Err("the original material assignment is required".into());
    }
    let map: Value = serde_json::from_slice(&read("mesh_map.json")?)?;
    let recording = read("fold.pc2")?;
    let cache = PointCache::read(&recording)?;
    let pc2_hash = sha256_hex(&recording);
    let mut sewn = None;
    let (coarse, refined) = if sew_refined || sewn_start.is_some() {
        if map["frames"]["sew"] != report["numerical"]["sew"]["steps"]
            || map["frames"]["drape"] != report["numerical"]["drape"]["steps"]
        {
            return Err("source schedule disagrees with the recording".into());
        }
        let vertex = refine_vertex.ok_or("missing refinement vertex")?;
        let levels = refine_levels.unwrap_or(1);
        let key = sha256_hex(&serde_json::to_vec(&(
            &pc2_hash,
            sha256_hex(&report_bytes),
            sha256_hex(&cut),
            vertex,
            levels,
        ))?);
        let placement =
            refined_placement_from_cache(&pattern, &body, &opts, &cache, &map, vertex, levels)?;
        if sew_refined {
            check_standing(placement.original(), &report, dir)?;
            fs::create_dir(out)?;
            let run = placement.sew(&json!({"points":[]}), |s| eprintln!("{s}"))?;
            let data = pc2(&run.fold.frames);
            let fine_map = ftx_drape::animation::mesh_map(&run.scene.mesh, &run.fold);
            let mut fine_report = run.report;
            fine_report["local_refinement"]["source"] = json!(key);
            fine_report["local_refinement"]["pc2_sha256"] = json!(sha256_hex(&data));
            fs::File::create_new(out.join("fold.pc2"))?.write_all(&data)?;
            fs::File::create_new(out.join("mesh_map.json"))?
                .write_all(&serde_json::to_vec(&fine_map)?)?;
            fs::File::create_new(out.join("sim_report.json"))?
                .write_all(&serde_json::to_vec_pretty(&fine_report)?)?;
            eprintln!("Standing gates: {}", fine_report["gating"]);
            return Ok(());
        }
        let fine_dir = sewn_start.ok_or("missing sewn start")?;
        let data = fs::read(fine_dir.join("fold.pc2"))?;
        let digest = sha256_hex(&data);
        let fine_report: Value =
            serde_json::from_slice(&fs::read(fine_dir.join("sim_report.json"))?)?;
        let fine_map: Value = serde_json::from_slice(&fs::read(fine_dir.join("mesh_map.json"))?)?;
        check_sewn_recording(&report, &fine_report, &fine_map, &key, &digest, opts)?;
        let (original, fine, patch) =
            placement.restart_sewn(&PointCache::read(&data)?, &fine_map)?;
        if fine_report["local_refinement"]["patch"] != json!(patch) {
            return Err("refinement layout changed".into());
        }
        sewn = Some((digest, fine_report));
        (original, Some((fine, patch)))
    } else if let Some(v) = refine_vertex {
        let (original, fine, patch) = restart_refined_from_cache(
            &pattern,
            &body,
            &opts,
            &cache,
            &map,
            v,
            refine_levels.unwrap_or(1),
        )?;
        (original, Some((fine, patch)))
    } else {
        (
            restart_from_cache(&pattern, &body, &opts, &cache, &map)?,
            None,
        )
    };
    let mass = check_standing(&coarse, &report, dir)?;
    let mut mechanics = if let (Some(v), Some((fine, _))) = (refine_vertex, &refined) {
        json!({
            "coarse_standing":refinement_mechanics(&coarse, v)?,
            "fine_standing":refinement_mechanics(fine, v)?,
        })
    } else {
        Value::Null
    };
    let moving_body = |vertices: &[Vec3], t| {
        vertices
            .iter()
            .map(|&p| bend(p, floor, height, t))
            .collect::<Vec<_>>()
    };
    let source = sha256_hex(&serde_json::to_vec(&(
        &pc2_hash,
        sha256_hex(&cut),
        sha256_hex(&bytes),
        &inputs.report["assignment_sha256"],
        arm_deg,
        schedule.steps(),
    ))?);
    let original_source = motion_source(source, &opts)?;
    let (mut scene, patch, source) = if let Some((fine, patch)) = refined {
        let source = sha256_hex(&serde_json::to_vec(&(
            &original_source,
            &patch,
            &fine.mesh.faces,
        ))?);
        let source = match &sewn {
            Some((hash, _)) => sha256_hex(&serde_json::to_vec(&(source, hash))?),
            None => source,
        };
        (fine, Some((coarse.weld, patch)), source)
    } else {
        (coarse, None, original_source.clone())
    };
    let standing = scene.positions();
    let mut start = 0;
    let mut quiet = 0;
    let mut transferred = false;
    if let Some(mut saved) = checkpoint {
        if let Some((weld, patch)) = &patch
            && sewn.is_none()
            && saved.source == original_source
        {
            let lift = |field: &[Vec3]| -> Result<Vec<Vec3>, Box<dyn Error>> {
                if field.len() != weld.iter().max().unwrap() + 1 {
                    return Err("wrong coarse welded field size".into());
                }
                let expanded: Vec<_> = weld.iter().map(|&w| field[w]).collect();
                let mut lifted = vec![Vec3::ZERO; scene.solver.x.len()];
                for (&w, p) in scene.weld.iter().zip(patch.transfer(&expanded)?) {
                    lifted[w] = p;
                }
                Ok(lifted)
            };
            saved.x = lift(&saved.x)?;
            saved.v = lift(&saved.v)?;
            saved.source = source.clone();
            transferred = true;
        }
        if saved.source != source
            || saved.x.len() != scene.solver.x.len()
            || saved.v.len() != scene.solver.v.len()
        {
            return Err(
                "checkpoint chart, cut, bend schedule, mechanics or damping mismatch".into(),
            );
        }
        start = saved
            .tick(last, schedule)
            .ok_or("expected an earlier unfinished step with a consistent quiet count; extra rest requires a completed hold and at most 48 more steps")?;
        if !transferred {
            quiet = saved.quiet_at(previous, resolution, max_cloth_turn_deg);
        }
        let fraction = schedule.fraction(start);
        full.vertices = moving_body(&original.vertices, fraction);
        let contact = scene.solver.contact.as_mut().ok_or("missing collider")?;
        contact
            .body
            .refit_vertices(moving_body(&skin.vertices, fraction))?;
        // The next advance audits the restored collider, cloth and self contact
        // before solving anything. The starting display is checked separately.
        scene.solver.x = saved.x;
        scene.solver.v = saved.v;
    }
    if split && start >= schedule.steps() * PARTS {
        return Err("--split-next only applies during the bend".into());
    }
    scene.solver.tol = resolution.newton_tol_m_s;
    if let Some(v) = refine_vertex {
        mechanics["segment_start"] = refinement_mechanics(&scene, v)?;
    }
    let mut samples = Vec::new();
    let mut cloth = vec![scene.positions()];
    ReplayContact::new(&full.vertices, &full.triangles)?.check(&cloth[0], &scene.mesh.faces, 0)?;
    fs::create_dir(out)?;
    let mut progress = fs::File::create_new(out.join("progress.jsonl"))?;
    let mut tick = start;
    while tick < last * PARTS {
        let next = next_tick(tick, split && tick == start);
        let dt = (next - tick) as f64 * TICK_S;
        let i = next.div_ceil(PARTS);
        let fraction = schedule.fraction(next);
        let target = moving_body(&skin.vertices, fraction);
        let motion = advance_body_carried(&mut scene.solver, &target, dt, options, 0.1)?;
        let end = moving_body(&original.vertices, fraction);
        let first_sample = samples.len();
        for sample in motion.samples {
            let u = sample.time_s / dt;
            let display: Vec<_> = full
                .vertices
                .iter()
                .zip(&end)
                .map(|(&p, &q)| p + (q - p) * u)
                .collect();
            let positions: Vec<_> = scene.weld.iter().map(|&w| sample.cloth[w]).collect();
            ReplayContact::new(&display, &full.triangles)?.check(
                &positions,
                &scene.mesh.faces,
                cloth.len(),
            )?;
            samples.push(json!({
                "step": i, "time_s": tick as f64 * TICK_S + sample.time_s,
                "max_speed_m_s": sample.max_speed_m_s, "solve": sample.solve,
            }));
            if cloth.len() >= (MAX_CACHE_BYTES - 32) / (12 * positions.len()) {
                return Err("motion exceeds PC2 budget, continue in a fresh segment".into());
            }
            cloth.push(positions);
            quiet = if i > schedule.steps() && sample.max_speed_m_s <= QUIET_SPEED_M_S {
                quiet + 1
            } else {
                0
            };
        }
        tick = next;
        full.vertices = end;
        let state = DrapeState::checkpoint(&mut scene);
        let saved = Progress {
            source: source.clone(),
            step: tick / PARTS,
            eighth: tick % PARTS,
            quiet,
            x: state.x,
            v: state.v,
            accepted_samples: samples[first_sample..].to_vec(),
            max_cloth_turn_deg,
            resolution: Some(resolution),
        };
        writeln!(progress, "{}", serde_json::to_string(&saved)?)?;
        eprintln!(
            "tick {tick}/{}, {} accepted samples",
            last * PARTS,
            samples.len()
        );
        if quiet >= 3 {
            break;
        }
    }
    let mesh = &scene.mesh;
    let edges = face_edges(&mesh.faces);
    let final_x = cloth.last().unwrap();
    let mut compared = 0;
    let mut changed = 0;
    for &[a, b, c] in &mesh.faces {
        for (i, j) in [(a, b), (b, c), (c, a)] {
            let initial = (standing[i] - standing[j]).norm();
            if initial > 0.001 {
                compared += 1;
                if ((final_x[i] - final_x[j]).norm() / initial - 1.).abs() > 0.2 {
                    changed += 1;
                }
            }
        }
    }
    let mut gating = Vec::new();
    if patch.is_some() {
        gating.push("local mesh sensitivity trial");
    }
    if tick < schedule.steps() * PARTS {
        gating.push("partial pose");
    } else if quiet < 3 {
        gating.push("fewer than three quiet substeps after the bend");
    }
    if start >= end_step * PARTS {
        gating.push("the standard one-second hold ended without three quiet substeps");
    }
    let contact = scene.solver.contact.as_ref().ok_or("missing collider")?;
    let mut result = json!({
        "standing_pc2_sha256": pc2_hash, "initial_step": start / PARTS,
        "initial_eighth": start % PARTS, "final_step": tick / PARTS,
        "max_cloth_turn_deg": max_cloth_turn_deg,
        "source_newton_tol_m_s": opts.tol, "resolution": resolution,
        "max_step_s": options.max_step_s,
        "source_flags": report["flags"], "source_gating": report["gating"],
        "source_simulation_scope": report["simulation_scope"],
        "source_damping": report["numerical"]["damping"], "motion_damping": damping,
        "rayleigh_overrides_s": {"membrane": membrane, "bending": bending},
        "standing_edge_strain": strain_report(mesh, &edges, &standing),
        "final_edge_strain": strain_report(mesh, &edges, final_x),
        "triangle_edges_above_1mm": compared, "changed_over_20_pct": changed,
        "bend_steps": schedule.steps(), "bend_duration_s": schedule.steps() as f64 * DT,
        "bend_profile": if schedule == Bend::Eased { "smoothstep" } else { "linear" },
        "bend_fraction": schedule.fraction(tick), "quiet_substeps": quiet,
        "motion_gating": gating, "quiet_speed_m_s": QUIET_SPEED_M_S,
        "gap_query_range_m": 0.001,
        "final_nearby_body_gap_m": contact.min_gap(&scene.solver.x, 0.001),
        "final_nearby_self_gap_m": contact.min_self_gap(&scene.solver.x, 0.001),
        "samples_after_initial_frame": samples,
        "initial_state": if start == 0 { "standing PC2 at rest" } else { "checkpoint positions and velocities" },
        "scope": "Prescribed chart legs and fixed arm pose. Rayleigh overrides are uncalibrated. No chair, floor, fit or static equilibrium claim.",
    });
    if let (Some((_, patch)), Some(v)) = (patch, refine_vertex) {
        mechanics["segment_end"] = refinement_mechanics(&scene, v)?;
        result["local_refinement"] = json!({
            "patch": patch, "from_coarse_checkpoint": transferred,
            "mechanics": mechanics,
            "mass_kg": scene.solver.model.mass.iter().sum::<f64>(),
            "standing_mass_kg": mass, "mesh": ftx_drape::animation::pattern_mesh_map(mesh),
        });
        if let Some((hash, fine_report)) = sewn {
            result["local_refinement"]["original_pc2_sha256"] = json!(pc2_hash);
            result["standing_pc2_sha256"] = json!(hash);
            result["source_flags"] = fine_report["flags"].clone();
            result["source_simulation_scope"] = fine_report["simulation_scope"].clone();
        }
    }
    let mechanics = motion_mechanics(&opts);
    if !mechanics.is_null() {
        result["motion_mechanics"] = mechanics;
    }
    let style = pattern.raw()["style"].as_str().unwrap_or("");
    for (name, colours) in [
        ("garment.obj", seam_colours(mesh, style)),
        ("garment_strain.obj", strain_colours(mesh, final_x)),
    ] {
        let mut file = BufWriter::new(fs::File::create_new(out.join(name))?);
        for (p, [r, g, b]) in final_x.iter().zip(colours) {
            writeln!(file, "v {} {} {} {r} {g} {b}", p.x, p.y, p.z)?;
        }
        for [a, b, c] in &mesh.faces {
            writeln!(file, "f {} {} {}", a + 1, b + 1, c + 1)?;
        }
        file.flush()?;
    }
    fs::File::create_new(out.join("body.obj"))?.write_all(full.to_obj().as_bytes())?;
    fs::File::create_new(out.join("motion.pc2"))?.write_all(&pc2(&cloth))?;
    fs::File::create_new(out.join("motion.json"))?
        .write_all(&serde_json::to_vec_pretty(&result)?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn standing_replay_preserves_the_requested_schedule_and_refuses_foreign_or_gated_runs() {
        let original = json!({
            "material":{"assignment_sha256":"same cloth"},
            "cloth_offset_mm":1.0, "self_contact":{"thickness_mm":2.0},
            "numerical":{
                "sew":{"steps":12},"drape":{"steps":153},
                "time_step_s":1./24.,
                "time_subdivision":{"policy":{"max_trials":4096,"max_halvings":8}},
                "settling":{"steps":3,"gravity_steps":153,"max_steps":256}
            }
        });
        let opts = standing_options(
            &original,
            motion_options(&original, DampingOptions::default()).unwrap(),
        )
        .unwrap();
        assert_eq!(
            (opts.sew_steps, opts.drape_steps, opts.max_settle_steps),
            (12, 150, 256)
        );
        assert_eq!(opts.time_subdivision.unwrap().max_trials, 4096);
        let mut fine = original.clone();
        fine["local_refinement"] =
            json!({"source":"left","pc2_sha256":"data","before_sewing":true});
        fine["settled"] = json!(true);
        fine["gating"] = json!([]);
        fine["self_contact"]["audit"] = json!("passed");
        let n = &mut fine["numerical"];
        n["settled"] = json!(true);
        n["gravity_simulated"] = json!(true);
        n["drape"] = json!({"steps":150,"thickness":0.001});
        n["settling"] = json!({"steps":0,"gravity_steps":150,"max_steps":256});
        let map = json!({"frames":{"sew":12,"drape":150}});
        let accepts = |report: &Value| {
            check_sewn_recording(&original, report, &map, "left", "data", opts).is_ok()
        };
        assert!(accepts(&fine));
        for (field, value) in [
            ("/local_refinement/source", json!("right")),
            ("/local_refinement/pc2_sha256", json!("old")),
            ("/local_refinement/before_sewing", json!(false)),
            ("/gating", json!(["unsettled"])),
            ("/self_contact/audit", json!("unchecked")),
            ("/numerical/drape/thickness", json!(0.00099)),
            ("/numerical/time_step_s", json!(0.02)),
            ("/numerical/settling/steps", json!(151)),
            ("/numerical/time_subdivision/policy/max_halvings", json!(7)),
            ("/numerical/settled", json!(false)),
        ] {
            let mut changed = fine.clone();
            *changed.pointer_mut(field).unwrap() = value;
            assert!(!accepts(&changed), "{field}");
        }
    }

    #[test]
    fn local_strain_identifies_a_reversed_boundary_in_flat_units() {
        let doc = include_str!("../../../tests/fixtures/materials/synthetic-scenario-pattern.json");
        let pattern = Pattern::new(serde_json::from_str(doc).unwrap());
        let mesh = ftx_drape::build_garment(&pattern, 10.).unwrap();
        let x: Vec<_> = mesh
            .verts2d
            .iter()
            .map(|p| Vec3::new(p.x * 0.0009, p.y * 0.0012, 0.))
            .collect();
        let left = &mesh.index[&("band".into(), "left".into())];
        let bottom = &mesh.index[&("band".into(), "bottom".into())];
        let edges = [(left[1], left[0]), (bottom[0], bottom[1])];
        let report = strain_report(&mesh, &edges, &x);
        let max = &report["max"];
        assert_eq!(max["instance"], "band");
        assert_eq!(max["boundary"], "left");
        assert_eq!(max["vertices"], json!([left[1], left[0]]));
        assert!((max["strain"].as_f64().unwrap() - 0.2).abs() < 1e-12);
        assert!((max["length_mm"].as_f64().unwrap() - 12.).abs() < 1e-12);
        assert_eq!(max["flat_mm"], 10.);
        assert_eq!(report["min"]["boundary"], "bottom");
        assert!((report["min"]["strain"].as_f64().unwrap() + 0.1).abs() < 1e-12);
    }

    #[test]
    fn motion_preserves_recorded_drag_and_only_overrides_requested_times() {
        let report = json!({"numerical": {"damping": {
            "air_drag": {"air_velocity_m_s": [0.5, 0., 0.]},
            "rayleigh_membrane_s": 0.001, "rayleigh_bending_s": 0.002
        }}});
        let recorded = motion_damping(&report, None, None).unwrap();
        assert_eq!(recorded.air_drag.unwrap().air_velocity_m_s, [0.5, 0., 0.]);
        assert_eq!(recorded.rayleigh_membrane_s, 0.001);
        assert_eq!(recorded.rayleigh_bending_s, 0.002);
        let changed = motion_damping(&report, Some(0.), None).unwrap();
        assert_eq!(changed.air_drag, recorded.air_drag);
        assert_eq!(changed.rayleigh_membrane_s, 0.);
        assert_eq!(changed.rayleigh_bending_s, 0.002);
        let key = |d| motion_source("legacy".into(), &motion_options(&report, d).unwrap()).unwrap();
        assert_ne!(key(changed), key(recorded));
        assert_ne!(key(changed), "legacy");
        assert_eq!(
            key(motion_damping(&json!({}), None, None).unwrap()),
            "legacy"
        );
    }

    #[test]
    fn standing_laws_follow_the_cloth_and_bind_the_checkpoint() {
        let law = json!({"mu_s":0.5, "mu_k":0.3, "transition_v_m_s":0.02});
        let report = json!({"compression_factor":0.3, "numerical":{
            "bending_model":"discrete_shells", "compression_model":"principal",
            "newton_correction_speed_tolerance_m_s":0.0005,
            "construction":{"options":{"hem_width_mm":16., "hem_bending_multiplier":3.}},
            "mesh":{"options":{"cvt_iterations":1}},
            "stick_slip":law, "self_stick_slip":law
        }});
        let opts = motion_options(&report, DampingOptions::default()).unwrap();
        assert_eq!(opts.bending_model, ftx_drape::BendingModel::DiscreteShells);
        assert_eq!(
            opts.compression_model,
            ftx_drape::CompressionModel::Principal
        );
        assert_eq!(opts.compression, 0.3);
        assert_eq!(opts.tol, 0.0005);
        assert_eq!(opts.construction.hem_bending_multiplier, 3.);
        assert_eq!(opts.mesh.cvt_iterations, 1);
        assert_eq!(opts.stick_slip.unwrap().mu_s, 0.5);
        assert_eq!(opts.self_stick_slip.unwrap().mu_k, 0.3);
        let key = |o: &DrapeOptions| motion_source("legacy".into(), o).unwrap();
        assert_ne!(key(&opts), "legacy");
        for field in report["numerical"].as_object().unwrap().keys() {
            let mut changed = report.clone();
            changed["numerical"].as_object_mut().unwrap().remove(field);
            let other = motion_options(&changed, opts.damping).unwrap();
            assert_ne!(key(&other), key(&opts), "{field}");
        }
        let old = json!({"numerical":{"newton_correction_speed_tolerance_m_s":0.001}});
        let default = motion_options(&old, opts.damping).unwrap();
        assert_eq!(key(&default), "legacy");
        assert!(motion_mechanics(&default).is_null());
    }

    #[test]
    fn incompatible_or_malformed_mechanics_cannot_select_defaults() {
        for report in [
            json!({"numerical":{"bending_model":null}}),
            json!({"numerical":{"compression_model":"unknown"}}),
            json!({"numerical":{}, "compression_factor":1.5}),
            json!({"numerical":{"newton_correction_speed_tolerance_m_s":0.}}),
            json!({"numerical":{"construction":{"options":[]}}}),
            json!({"numerical":{"mesh":{}}}),
            json!({"numerical":{"self_stick_slip":null}}),
            json!({"numerical":{"integrator":"generalized_alpha"}}),
            json!({"numerical":{"adaptive_barrier":{}}}),
        ] {
            assert!(motion_options(&report, DampingOptions::default()).is_err());
        }
    }

    #[test]
    fn invalid_damping_is_refused_even_if_overridden() {
        let report = json!({"numerical": {"damping": {"rayleigh_bending_s": -1.}}});
        assert!(motion_damping(&report, None, Some(0.)).is_err());
        assert!(motion_damping(&json!({}), None, Some(f64::NAN)).is_err());
        assert!(motion_damping(&json!({}), Some(-1.), None).is_err());
        for bad in [
            json!({"rayleigh_bending": 0.001}),
            json!([]),
            json!({"air_drag": []}),
        ] {
            let report = json!({"numerical": {"damping": bad}});
            assert!(motion_damping(&report, None, None).is_err());
        }
    }

    #[test]
    fn bend_keeps_the_torso_fixed_and_the_leg_axis_inextensible() {
        for (height, axis) in [(0.87, 0.077), (1.10, 0.062)] {
            let floor = -height / 2.;
            let point = |z: f64| Vec3::new(0.06 * height, -axis * height, floor + height * z);
            assert_eq!(bend(point(0.), floor, height, 0.), point(0.));
            for fraction in [DT, 0.5, 1.] {
                let at = |z| bend(point(z), floor, height, fraction);
                assert_eq!(at(0.6), point(0.6));
                assert!(at(0.).y < point(0.).y);
                assert!((at(0.).y - at(0.1).y).abs() < 1e-12);
                let mut previous = at(0.);
                for i in 1..=600 {
                    let next = at(i as f64 / 1000.);
                    assert!(((next - previous).norm() - height / 1000.).abs() < 1e-8);
                    previous = next;
                }
            }
        }
    }

    #[test]
    fn interrupted_write_keeps_only_complete_steps() {
        let state = Progress {
            source: "test".into(),
            step: 3,
            eighth: 5,
            quiet: 0,
            x: vec![Vec3::new(0., 1. / 3., -0.1)],
            v: vec![Vec3::new(0.04, 0., 0.)],
            accepted_samples: vec![json!({"time_s": 0.07}), json!({"time_s": 29. * TICK_S})],
            max_cloth_turn_deg: Some(30.),
            resolution: Some(Resolution {
                substeps: 2,
                newton_tol_m_s: 1e-4,
            }),
        };
        let line = serde_json::to_string(&state).unwrap();
        let record: Value = serde_json::from_str(&line).unwrap();
        assert_eq!(record["accepted_samples"], json!(state.accepted_samples));
        assert_eq!(record["max_cloth_turn_deg"], 30.);
        let file = format!("{line}\n{{");
        let saved = latest(file.as_bytes()).unwrap();
        assert!(saved.accepted_samples.is_empty());
        assert_eq!(saved.resolution, state.resolution);
        assert_eq!(saved.step, 3);
        assert_eq!(saved.tick(4, Bend::Linear), Some(29));
        assert_eq!(saved.x, state.x);
        assert_eq!(saved.v, state.v);
        assert!(latest(line.as_bytes()).is_err());
        assert!(latest(format!("{line}\n{{}}\n").as_bytes()).is_err());
    }

    #[test]
    fn changed_resolution_restarts_the_quiet_window_without_relaxing_the_source() {
        let state = latest(
            br#"{"step":97,"quiet":2,"x":[],"v":[],"source":"test"}
"#
            .as_slice(),
        )
        .unwrap();
        assert!(state.resolution.is_none());
        let original = Resolution {
            substeps: 1,
            newton_tol_m_s: 1e-3,
        };
        let check = |n, tol| {
            Resolution {
                substeps: n,
                newton_tol_m_s: tol,
            }
            .check(original.newton_tol_m_s)
        };
        assert_eq!(state.quiet_at(original, original, None), 2);
        assert_eq!(state.quiet_at(original, original, Some(30.)), 0);
        for finer in [check(2, 1e-3).unwrap(), check(1, 1e-4).unwrap()] {
            assert_eq!(state.quiet_at(original, finer, None), 0);
            assert_eq!(state.quiet_at(finer, finer, None), 2);
        }
        for tol in [0., -1e-4, 1e-2, f64::INFINITY, f64::NAN] {
            assert!(check(1, tol).is_err());
        }
        assert!(check(0, 1e-3).is_err());
        assert!(check(MotionOptions::default().max_trials + 1, 1e-3).is_err());
    }

    #[test]
    fn restart_finishes_only_the_interrupted_interval_in_eighths() {
        for step in [0, 15, 29, STEPS - 1] {
            let start = step * PARTS;
            let mut tick = next_tick(start, true);
            for eighth in 1..PARTS {
                assert_eq!(tick, start + eighth);
                tick = next_tick(tick, false);
            }
            assert_eq!(tick, start + PARTS);
            assert_eq!(next_tick(tick, false), start + 2 * PARTS);
        }
        let mut state =
            latest(b"{\"step\":0,\"x\":[],\"v\":[],\"source\":\"test\"}\n".as_slice()).unwrap();
        assert_eq!(state.tick(1, Bend::Linear), None);
        state.eighth = 1;
        assert_eq!(state.tick(1, Bend::Linear), Some(1));
        state.eighth = PARTS;
        assert_eq!(state.tick(2, Bend::Linear), None);
        state.eighth = 1;
        state.step = STEPS;
        assert_eq!(state.tick(96, Bend::Linear), None);
        assert_eq!(state.tick(96, Bend::Eased), Some(STEPS * PARTS + 1));
        state.eighth = 0;
        state.step = STEPS + 1;
        state.quiet = 2;
        state.v = vec![Vec3::new(0.0008, 0.0008, 0.)];
        assert_eq!(state.tick(96, Bend::Linear), None);
        state.v = vec![Vec3::new(0., 0., 0.001)];
        assert_eq!(state.tick(96, Bend::Linear), Some((STEPS + 1) * PARTS));
        assert_eq!(state.tick(96, Bend::Eased), None);
        assert_eq!(state.tick(state.step, Bend::Linear), None);
        state.quiet = 3;
        assert_eq!(state.tick(96, Bend::Linear), None);
    }

    #[test]
    fn extra_rest_requires_an_unquiet_hold_and_is_bounded_per_restart() {
        let mut state =
            latest(b"{\"step\":0,\"x\":[],\"v\":[],\"source\":\"test\"}\n".as_slice()).unwrap();
        for schedule in [Bend::Linear, Bend::Eased] {
            let end = schedule.steps() + STEPS;
            state.quiet = 0;
            state.step = end - 1;
            assert_eq!(state.tick(end + 1, schedule), None);
            state.step = end;
            assert_eq!(state.tick(end + STEPS, schedule), Some(end * PARTS));
            assert_eq!(state.tick(end + STEPS + 1, schedule), None);
            state.step += STEPS;
            assert_eq!(
                state.tick(state.step + 1, schedule),
                Some(state.step * PARTS)
            );
            state.quiet = 3;
            assert_eq!(state.tick(state.step + 1, schedule), None);
        }
    }

    #[test]
    fn eased_bend_reaches_the_same_pose_and_stays_there_for_settling() {
        let end = 2 * STEPS * PARTS;
        let fraction = |tick| Bend::Eased.fraction(tick);
        assert_eq!(fraction(0), 0.);
        assert_eq!(fraction(end / 2), 0.5);
        assert_eq!(fraction(end), 1.);
        assert_eq!(fraction(end + PARTS), 1.);
        assert!(fraction(PARTS) < DT * 0.02);
        assert!(1. - fraction(end - PARTS) < DT * 0.02);
        for tick in 1..=end {
            let increment = fraction(tick) - fraction(tick - 1);
            assert!(increment > 0. && increment <= 0.75 * TICK_S);
            assert_eq!(Bend::Linear.fraction(tick), (tick as f64 * TICK_S).min(1.));
        }
    }
}
