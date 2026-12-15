//! Continue a standing chart outfit through a prescribed seated bend.
//! cargo run --release -p ftx-drape --example seated -- DRAPE_DIR CHART.json MODEL.ftxbody NEW_DIR [LAST_STEP]
//! Steps 1..=48 bend over one second. By default the cloth then settles for up to
//! another second. A partial run is useful for inspecting the first bad pose.
//! The legs follow the wardrobe chart proxy. No chair, floor or arm motion.

use std::error::Error;
use std::f64::consts::FRAC_PI_2;
use std::fs;
use std::io::Write;
use std::path::Path;

use ftx_body::{
    AnnyModel, BodyFrames, FootCollider, HandCollider, Pose, Wearer, clothing_skin_with_limbs,
    fit_tape, pose_deltas, skin_mesh, tape_targets,
};
use ftx_core::{Vec3, det::sin_cos, np::percentile, receipt::sha256_hex};
use ftx_drape::animation::{ReplayContact, pc2, seam_colours};
use ftx_drape::motion::{MotionOptions, advance_body_carried};
use ftx_drape::point_cache::PointCache;
use ftx_drape::render::read_obj;
use ftx_drape::run::{DrapeBody, DrapeOptions, restart_from_cache};
use ftx_drape::start::{edge_strain, face_edges};
use ftx_drape::{ContactParams, material};
use ftx_pattern::Pattern;
use serde_json::{Value, json};

const STEPS: usize = 48;
const DT: f64 = 1. / STEPS as f64;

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

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().collect();
    if !(5..=6).contains(&args.len()) {
        return Err("expected DRAPE_DIR CHART.json MODEL.ftxbody NEW_DIR [LAST_STEP]".into());
    }
    let last = match args.get(5) {
        Some(n) => n.to_string_lossy().parse::<usize>()?,
        None => STEPS * 2,
    };
    if !(1..=STEPS * 2).contains(&last) {
        return Err("LAST_STEP must be in 1..=96".into());
    }
    let dir = Path::new(&args[1]);
    let out = Path::new(&args[4]);
    let read = |name| fs::read(dir.join(name));
    let report: Value = serde_json::from_slice(&read("sim_report.json")?)?;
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
    let pattern = Pattern::new(serde_json::from_slice(&read("outfit_pattern.json")?)?);
    let opts = DrapeOptions {
        self_contact: Some(ContactParams {
            thickness: 0.002,
            ..DrapeOptions::default().contact
        }),
        ..DrapeOptions::default()
    };
    let inputs = material::resolve(&pattern, &opts)?;
    if !inputs.report["assignment_sha256"].is_string()
        || inputs.report["assignment_sha256"] != report["material"]["assignment_sha256"]
    {
        return Err("the original material assignment is required".into());
    }
    let map = serde_json::from_slice(&read("mesh_map.json")?)?;
    let recording = read("fold.pc2")?;
    let cache = PointCache::read(&recording)?;
    let mut scene = restart_from_cache(&pattern, &body, &opts, &cache, &map)?;
    let mass = scene.solver.model.mass.iter().sum::<f64>();
    if (mass - report["mass_kg"].as_f64().ok_or("missing mass")?).abs() > 1e-10
        || report["cloth_offset_mm"] != scene.target_thickness * 1000.
    {
        return Err("the cloth mass or body offset changed".into());
    }
    let standing = scene.positions();
    let mesh = &scene.mesh;
    let edges = face_edges(&mesh.faces);
    let strain = |x| {
        let values = edge_strain(x, &mesh.verts2d, &edges);
        json!({"p05": percentile(&values, 5.), "p95": percentile(&values, 95.)})
    };
    let moving_body = |vertices: &[Vec3], t| {
        vertices
            .iter()
            .map(|&p| bend(p, floor, height, t))
            .collect::<Vec<_>>()
    };
    let mut samples = Vec::new();
    let mut cloth = vec![standing.clone()];
    let mut quiet = 0;
    ReplayContact::new(&full.vertices, &full.triangles)?.check(&standing, &mesh.faces, 0)?;
    fs::create_dir(out)?;
    let options = MotionOptions {
        max_step_s: DT,
        ..MotionOptions::default()
    };
    for i in 1..=last {
        let fraction = i.min(STEPS) as f64 * DT;
        let target = moving_body(&skin.vertices, fraction);
        let motion = advance_body_carried(&mut scene.solver, &target, DT, options, 0.1)?;
        let end = moving_body(&original.vertices, fraction);
        for sample in motion.samples {
            let u = sample.time_s / DT;
            let display: Vec<_> = full
                .vertices
                .iter()
                .zip(&end)
                .map(|(&p, &q)| p + (q - p) * u)
                .collect();
            let positions: Vec<_> = scene.weld.iter().map(|&w| sample.cloth[w]).collect();
            ReplayContact::new(&display, &full.triangles)?.check(
                &positions,
                &mesh.faces,
                cloth.len(),
            )?;
            samples.push(json!({
                "step": i, "time_s": (i - 1) as f64 * DT + sample.time_s,
                "max_speed_m_s": sample.max_speed_m_s, "solve": sample.solve,
            }));
            cloth.push(positions);
            quiet = if i > STEPS && sample.max_speed_m_s <= 0.001 {
                quiet + 1
            } else {
                0
            };
        }
        full.vertices = end;
        eprintln!("step {i}/{last}, {} accepted samples", samples.len());
        if quiet >= 3 {
            break;
        }
    }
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
    let result = json!({
        "standing_pc2_sha256": sha256_hex(&recording),
        "source_flags": report["flags"], "source_gating": report["gating"],
        "source_simulation_scope": report["simulation_scope"],
        "standing_edge_strain": strain(&standing), "final_edge_strain": strain(final_x),
        "triangle_edges_above_1mm": compared, "changed_over_20_pct": changed,
        "bend_fraction": last.min(STEPS) as f64 * DT, "quiet_substeps": quiet,
        "samples_after_standing": samples,
        "scope": "At-rest restart, prescribed chart legs and fixed arm pose. No chair, floor, fit or static equilibrium claim.",
    });
    let colours = seam_colours(mesh, pattern.raw()["style"].as_str().unwrap_or(""));
    let mut file = fs::File::create_new(out.join("garment.obj"))?;
    for (p, [r, g, b]) in final_x.iter().zip(colours) {
        writeln!(file, "v {} {} {} {r} {g} {b}", p.x, p.y, p.z)?;
    }
    for [a, b, c] in &mesh.faces {
        writeln!(file, "f {} {} {}", a + 1, b + 1, c + 1)?;
    }
    fs::File::create_new(out.join("body.obj"))?.write_all(full.to_obj().as_bytes())?;
    fs::File::create_new(out.join("motion.pc2"))?.write_all(&pc2(&cloth))?;
    fs::File::create_new(out.join("motion.json"))?
        .write_all(&serde_json::to_vec_pretty(&result)?)?;
    Ok(())
}
