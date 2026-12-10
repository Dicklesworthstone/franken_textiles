//! Public source-topology/material integration; all bodies and material values are synthetic.
use ftx_core::shaping::{BoundaryRing, EaseShellMesh};
use ftx_core::{RefusalCode, Vec2, Vec3, det};
use ftx_drape::knit::{
    CoupledKnitMembrane, KnitDrapeOptions, KnitSurfacePlacement, KnitSurfaceTopology,
    audit_solver_knit_patch, drape_knit_doc,
};
use ftx_drape::run::{DrapeBody, DrapeOptions};
use ftx_drape::scene::PartFrames;
use ftx_drape::{ClothModel, Membrane, PartFrame, Solver};
use ftx_pattern::knit::{
    AutoKnitConfig, CarrierId, GaugeSpec, KnitDoc, LoopKind, MachineProfile, OutlinePanelSpec,
    ParametricPanelSpec, WearerAgeClass, draft_autoknit_from_shell, draft_connected_panel,
    draft_outline_panel, draft_shaped_panel,
};
use ftx_pattern::material_catalog::ResolvedMaterial;
use ftx_pattern::materials::Evidence;
use serde_json::{Value, json};

struct TestFrames(Option<f64>);

impl PartFrames for TestFrames {
    fn frame(&self, part: &str) -> Option<PartFrame> {
        (self.0.is_some() && part == "torso").then_some(PartFrame {
            origin: Vec3::ZERO,
            up: Vec3::new(0.0, 0.0, 1.0),
            front: Vec3::new(0.0, -1.0, 0.0),
            lat: Vec3::new(1.0, 0.0, 0.0),
        })
    }
    fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
        self.0.filter(|_| part == "torso" && name == "snp")
    }
    fn section_radius(&self, _part: &str, _height: f64) -> f64 {
        0.0
    }
}

fn material_selection() -> Value {
    serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-coupled-knit.json"
    ))
    .unwrap()
}

fn selected_material(selection: Value) -> ResolvedMaterial {
    ftx_pattern::textile_import::resolve_fabric(&json!({"material":selection}))
        .unwrap()
        .unwrap()
}

fn flat_material(with_history: bool) -> ResolvedMaterial {
    let mut selection = material_selection();
    selection["record"]["knit_response"]["bending"]["parameters"]["kappa0"] =
        json!([0.0, 0.0, 0.0]);
    if !with_history {
        selection["record"]["knit_response"]
            .as_object_mut()
            .unwrap()
            .remove("hysteresis");
    }
    selected_material(selection)
}

fn wet_material_selection() -> Value {
    let mut selection = material_selection();
    let record = &mut selection["record"];
    record["structure"]["mechanical_mass_model"] =
        json!(ftx_pattern::material_mass::RETAINED_LIQUID_MODEL);
    let conditions = json!({
        "specimen":"synthetic-knit-coupon", "specimen_id":"synthetic-knit-coupon",
        "conditioning":"synthetic closed wet state", "retained_liquid_kg_m2":"0.1"
    });
    for quantity in record["properties"].as_object_mut().unwrap().values_mut() {
        quantity["conditions"] = conditions.clone();
    }
    for component in ["membrane", "bending", "hysteresis"] {
        record["knit_response"][component]["conditions"] = conditions.clone();
    }
    record["knit_response"]["bending"]["parameters"]["kappa0"] = json!([0.0, 0.0, 0.0]);
    let dry = &mut record["properties"]["areal_density"];
    dry["bounds"] = json!([0.19, 0.21]);
    dry["conditions"]["reference_area_basis"] = json!("dry_textile_reference_area");
    dry["conditions"]["mass_basis"] = json!("dry_textile_excluding_retained_liquid");
    let mut liquid = dry.clone();
    liquid["value"] = json!(0.1);
    liquid["bounds"] = json!([0.09, 0.11]);
    liquid["method"] = json!("Independent synthetic retained liquid; no measured wet-knit claim");
    liquid["conditions"]["mass_basis"] = json!("additional_retained_liquid");
    liquid["conditions"]["retention_basis"] = json!("closed_co_moving_no_exchange");
    liquid["conditions"]["qualification"] =
        json!("Synthetic fixed co-moving liquid retained on reference area");
    record["properties"]["retained_liquid_areal_density"] = liquid;
    selection
}

fn gauge(profile: &MachineProfile) -> GaugeSpec {
    GaugeSpec {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: profile.needle_pitch_mm,
        yarn_tex: Some(200.0),
        thickness_mm: Some(2.0),
        relaxed_after_wash: true,
    }
}

fn panel(width_mm: f64, length_mm: f64, rib_hem_courses: u32) -> KnitDoc {
    let profile = MachineProfile::kniterate_7e();
    draft_shaped_panel(
        &ParametricPanelSpec {
            name: "source_panel".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            hem_width_mm: width_mm,
            chest_width_mm: width_mm,
            length_mm,
            armhole_depth_mm: 0.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses,
            cam_setting: 7.0,
            yarn_id: "synthetic-yarn".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        },
        &gauge(&profile),
        &profile,
    )
    .unwrap()
}

fn cylinder(radius_m: f64, height_m: f64) -> (Vec<Vec3>, Vec<[usize; 3]>) {
    let rings = 6usize;
    let segs = 12usize;
    let mut vertices = Vec::new();
    let mut triangles = Vec::new();
    for r in 0..=rings {
        for s in 0..segs {
            let theta = std::f64::consts::TAU * s as f64 / segs as f64;
            let (sin, cos) = det::sin_cos(theta);
            vertices.push(Vec3::new(
                radius_m * cos,
                radius_m * sin,
                r as f64 / rings as f64 * height_m,
            ));
        }
    }
    for r in 0..rings {
        for s in 0..segs {
            let next = (s + 1) % segs;
            let a = r * segs + s;
            let b = r * segs + next;
            let c = (r + 1) * segs + next;
            let d = (r + 1) * segs + s;
            triangles.extend([[a, b, c], [a, c, d]]);
        }
    }
    (vertices, triangles)
}

fn body<'a>(
    frames: &'a TestFrames,
    vertices: &'a [Vec3],
    triangles: &'a [[usize; 3]],
) -> DrapeBody<'a> {
    DrapeBody {
        frames,
        collision: (vertices, triangles),
        display: (vertices, triangles),
        arm_deg: ftx_body::Pose::A_POSE_DEG,
        arm_pose: None,
    }
}

fn preparation(material: ResolvedMaterial) -> KnitDrapeOptions {
    KnitDrapeOptions {
        drape_opts: DrapeOptions {
            sew_steps: 6,
            drape_steps: 0,
            step: 1e-6,
            ..DrapeOptions::default()
        },
        material,
    }
}

#[test]
fn fitted_coupled_support_reaches_every_source_triangle_and_solver_step() {
    let mut selection = material_selection();
    let response = &mut selection["record"]["knit_response"];
    response.as_object_mut().unwrap().remove("hysteresis");
    response["bending"]["parameters"]["kappa0"] = json!([0.0, 0.0, 0.0]);
    let ranges = [[-0.01, 0.01]; 3];
    response["membrane"]["conditions"]["fitted_green_strain_range"] =
        json!(serde_json::to_string(&ranges).unwrap());
    response["membrane"]["source"] = json!("synthetic-fit");
    selection["record"]["sources"]["synthetic-fit"] = json!({
        "reference":"local:ftx-strip-coupled-knit-calibration/synthetic-support-regression",
        "accessed_on":"2026-11-28",
        "note":"Authored synthetic support for propagation testing only; no measured fit."
    });
    let doc = panel(40.0, 32.0, 0);
    let (vertices, triangles) = cylinder(0.08, 0.55);
    let frames = TestFrames(Some(500.0));
    let body = body(&frames, &vertices, &triangles);
    let mut result =
        drape_knit_doc(&doc, &body, &preparation(selected_material(selection))).unwrap();
    assert_eq!(result.material_report["fitted_strain_range"], json!(ranges));
    for triangle in 0..result.triangles.len() {
        assert_eq!(
            result
                .solver
                .model
                .membrane_domain(triangle)
                .unwrap()
                .ranges(),
            ranges
        );
    }
    // Ten percent course stretch remains well inside the production jamming hull, but is
    // outside this source's fitted support. The ordinary solver must refuse extrapolation.
    for point in &mut result.solver.x {
        point.x *= 1.1;
    }
    let refusal = result.solver.step(1e-6).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::OutOfRange);
    assert!(refusal.message.contains("outside fitted ranges"));
}

#[test]
fn actual_panel_uses_source_mass_contacts_and_all_requested_intervals() {
    let doc = panel(40.0, 32.0, 2);
    let (vertices, triangles) = cylinder(0.08, 0.55);
    let frames = TestFrames(Some(500.0));
    let body = body(&frames, &vertices, &triangles);
    let mut options = preparation(flat_material(false));
    options.drape_opts.sew_steps = 25;
    options.drape_opts.step = DrapeOptions::default().step;
    options.drape_opts.self_contact = Some(DrapeOptions::default().contact);
    let mut result = drape_knit_doc(&doc, &body, &options).unwrap();
    assert!(
        !result.is_tubular,
        "alternating rib beds do not make a closed tube"
    );
    assert_eq!(result.surface.vertices.len(), doc.stitches.len());
    assert_eq!(
        result.steps_run, 25,
        "physical intervals must not be capped at 24"
    );
    assert_eq!(result.sew_steps_run, 25);
    assert_eq!(result.drape_steps_run, 0);
    assert!(
        !result.settled,
        "zero-gravity preparation cannot establish a gravity equilibrium"
    );
    assert_eq!(result.assessment.receipt.evidence, Evidence::Estimate);
    assert!(result.solver.knit_hysteresis_report().unwrap().is_none());
    let area = result
        .solver
        .model
        .membranes
        .iter()
        .map(|e| e.area)
        .sum::<f64>();
    let mass = result.solver.model.mass.iter().sum::<f64>();
    assert!((mass - 0.2 * area).abs() < 1e-14);
    assert_eq!(result.material_report["body_offset_m"], json!(0.0003));
    assert_eq!(
        result.material_report["mechanics"]["friction_skin"],
        json!(0.2)
    );
    assert_eq!(result.material_report["self_contact_enabled"], json!(true));
    let self_contact = result
        .solver
        .contact
        .as_ref()
        .unwrap()
        .self_contact_params()
        .unwrap();
    assert_eq!(self_contact.thickness, 0.0006);
    assert_eq!(self_contact.mu, 0.3);
    assert_eq!(
        result.material_report["complete_knit_assessment"],
        json!(false)
    );

    let audit =
        audit_solver_knit_patch(&result.solver, "selvedge", &options.material, 0.005).unwrap();
    assert!(!audit.hardware_execution_authorized && !audit.fit_claimed);
    assert!(audit.selected_triangles > 0);
    assert_eq!(audit.material_sha256, options.material.sha256());
    assert_eq!(audit.pore_open_fraction, None);
    assert!(audit_solver_knit_patch(&result.solver, "collar", &options.material, 0.005).is_err());
    let mut different = material_selection();
    different["record"]["knit_response"]["membrane"]["parameters"]["q11"] = json!(181.0);
    let mismatch = selected_material(different);
    assert_eq!(
        audit_solver_knit_patch(&result.solver, "all", &mismatch, 0.005)
            .unwrap_err()
            .code,
        RefusalCode::VerificationMismatch
    );
    let mut truncated = result.solver.clone();
    truncated.x.pop();
    assert_eq!(
        audit_solver_knit_patch(&truncated, "all", &options.material, 0.005)
            .unwrap_err()
            .code,
        RefusalCode::OutOfRange
    );
    result.solver.x[0].z = f64::NAN;
    assert_eq!(
        audit_solver_knit_patch(&result.solver, "all", &options.material, 0.005)
            .unwrap_err()
            .code,
        RefusalCode::NonFinite
    );

    let with_history = drape_knit_doc(&doc, &body, &preparation(flat_material(true))).unwrap();
    let history = with_history
        .solver
        .knit_hysteresis_report()
        .unwrap()
        .unwrap();
    assert_eq!(history["accepted_steps"], json!(6));
}

#[test]
fn fixed_liquid_knit_doc_retains_source_mass_history_and_exact_replay() {
    let doc = panel(40.0, 32.0, 0);
    let (vertices, triangles) = cylinder(0.08, 0.55);
    let frames = TestFrames(Some(500.0));
    let body = body(&frames, &vertices, &triangles);
    let mut dry_options = preparation(flat_material(true));
    dry_options.drape_opts.sew_steps = 3;
    dry_options.drape_opts.drape_steps = 3;
    // Choose a step/tolerance pair where a single gravity increment (g * dt) strictly exceeds
    // the Newton velocity tolerance so the hanging panel moves and isolates the 1.5x wet mass.
    dry_options.drape_opts.step = 0.002;
    dry_options.drape_opts.tol = 1e-6;
    let dry = drape_knit_doc(&doc, &body, &dry_options).unwrap();
    assert!(dry.material_report.get("retained_liquid_mass").is_none());

    let wet_material = selected_material(wet_material_selection());
    let wet_options = KnitDrapeOptions {
        material: wet_material.clone(),
        ..dry_options
    };
    let wet = drape_knit_doc(&doc, &body, &wet_options).unwrap();
    assert_eq!(dry.triangles, wet.triangles);
    assert_eq!(dry.frames[0], wet.frames[0]);
    assert_ne!(dry.solver.x, dry.frames[0]);
    assert_ne!(wet.solver.x, wet.frames[0]);
    assert_ne!(dry.solver.x, wet.solver.x);
    let mean_z = |xs: &[Vec3]| xs.iter().map(|p| p.z).sum::<f64>() / xs.len() as f64;
    assert!(
        mean_z(&wet.solver.x) < mean_z(&dry.solver.x)
            && mean_z(&dry.solver.x) < mean_z(&dry.frames[0]),
        "1.5x wet mass must sag strictly lower under gravity than dry (init={}, dry={}, wet={})",
        mean_z(&dry.frames[0]),
        mean_z(&dry.solver.x),
        mean_z(&wet.solver.x)
    );
    for (&dry_mass, &wet_mass) in dry.solver.model.mass.iter().zip(&wet.solver.model.mass) {
        assert!((wet_mass - 1.5 * dry_mass).abs() < 1e-17);
    }
    let reference_area = wet
        .solver
        .model
        .membranes
        .iter()
        .map(|e| e.area)
        .sum::<f64>();
    let total_mass = wet.solver.model.mass.iter().sum::<f64>();
    assert!((total_mass - 0.3 * reference_area).abs() < 1e-16);
    assert_eq!(wet.material_report["total_mass_kg"], total_mass);
    let mass = &wet.material_report["retained_liquid_mass"]["mass"];
    assert_eq!(mass["dry_textile_kg_m2"], 0.2);
    assert_eq!(mass["retained_liquid_kg_m2"], 0.1);
    assert_eq!(mass["reported_total_bounds_kg_m2"], json!([0.28, 0.32]));
    let history = wet.solver.knit_hysteresis_report().unwrap().unwrap();
    assert_eq!(history["accepted_steps"], 6);
    assert!(
        wet_material
            .thermal_resistance()
            .unwrap_err()
            .message
            .contains("fixed retained-liquid")
    );

    // Replay through the original frozen selection, not a reconstructed effective density.
    let frozen = json!(wet_material.frozen_selection());
    assert_eq!(frozen["record"], wet.material_report["record"]["authored"]);
    let replay_options = KnitDrapeOptions {
        material: selected_material(frozen),
        ..wet_options
    };
    let replay = drape_knit_doc(&doc, &body, &replay_options).unwrap();
    assert_eq!(wet.material_report, replay.material_report);
    assert_eq!(wet.frames, replay.frames);
    assert_eq!(wet.solver.model.mass, replay.solver.model.mass);
    assert_eq!(
        history,
        replay.solver.knit_hysteresis_report().unwrap().unwrap()
    );
}

#[test]
fn fixed_liquid_knit_doc_requires_every_wet_law_and_retains_weaker_mass_evidence() {
    let doc = panel(40.0, 32.0, 0);
    let (vertices, triangles) = cylinder(0.08, 0.55);
    let frames = TestFrames(Some(500.0));
    let body = body(&frames, &vertices, &triangles);
    for component in ["membrane", "bending", "hysteresis"] {
        let mut selected = wet_material_selection();
        selected["record"]["knit_response"][component]["conditions"]["retained_liquid_kg_m2"] =
            json!("0");
        let refusal =
            drape_knit_doc(&doc, &body, &preparation(selected_material(selected))).unwrap_err();
        assert!(
            refusal.message.contains("wet mechanics"),
            "{component}: {refusal:?}"
        );
    }

    // Synthetic source grades isolate the evidence aggregation rule. Estimated liquid may
    // not inherit stronger dry mechanical evidence; this is not a real measured specimen.
    let mut selected = wet_material_selection();
    for (key, quantity) in selected["record"]["properties"].as_object_mut().unwrap() {
        if key != "retained_liquid_areal_density" {
            quantity["evidence"] = json!("measured");
        }
    }
    for component in ["membrane", "bending", "hysteresis"] {
        selected["record"]["knit_response"][component]["evidence"] = json!("measured");
    }
    let result = drape_knit_doc(
        &doc,
        &body,
        &preparation(selected_material(selected.clone())),
    )
    .unwrap();
    assert_eq!(result.material_report["evidence"], "estimate");
    assert_eq!(result.assessment.receipt.evidence, Evidence::Estimate);
    selected["record"]["structure"]
        .as_object_mut()
        .unwrap()
        .remove("mechanical_mass_model");
    let unselected =
        drape_knit_doc(&doc, &body, &preparation(selected_material(selected))).unwrap();
    assert!(
        unselected
            .material_report
            .get("retained_liquid_mass")
            .is_none()
    );
    assert_eq!(unselected.material_report["evidence"], "measured");
    assert_eq!(unselected.material_report["mechanics"]["areal_kg_m2"], 0.2);
}

#[test]
fn source_placement_keeps_narrow_tall_extent_and_requires_actual_frame() {
    let doc = panel(35.0, 80.0, 0);
    let (vertices, triangles) = cylinder(0.008, 0.055);
    let frames = TestFrames(Some(50.0));
    let options = preparation(flat_material(false));
    let result = drape_knit_doc(&doc, &body(&frames, &vertices, &triangles), &options).unwrap();
    let initial = &result.frames[0];
    let height = initial
        .iter()
        .map(|p| p.z)
        .fold(f64::NEG_INFINITY, f64::max)
        - initial.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let width = initial
        .iter()
        .map(|p| p.x)
        .fold(f64::NEG_INFINITY, f64::max)
        - initial.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
    let surface = &result.surface;
    let expected_height =
        f64::from(surface.course_range[1] - surface.course_range[0]) * surface.course_height_m;
    let expected_width =
        f64::from(surface.wale_range[1] - surface.wale_range[0]) * surface.wale_pitch_m;
    assert!((height - expected_height).abs() < 1e-12 && height > 0.055);
    assert!((width - expected_width).abs() < 1e-12 && width < 0.04);
    let absent = TestFrames(None);
    assert_eq!(
        drape_knit_doc(&doc, &body(&absent, &vertices, &triangles), &options)
            .unwrap_err()
            .code,
        RefusalCode::InvalidDocument
    );
}

#[test]
fn real_annular_autoknit_preserves_outward_normals_and_top_supports_in_both_directions() {
    let (source_vertices, source_triangles) = cylinder(0.013, 0.032);
    let mut shell = EaseShellMesh {
        vertices_m: source_vertices.iter().map(|p| [p.x, p.y, p.z]).collect(),
        triangles: source_triangles
            .iter()
            .map(|t| t.map(|i| i as u32))
            .collect(),
        boundary_rings: vec![
            BoundaryRing {
                name: "hem".to_string(),
                is_start: true,
                vertices: (0..12).collect(),
                perimeter_m: 0.0,
            },
            BoundaryRing {
                name: "neck".to_string(),
                is_start: false,
                vertices: (72..84).rev().collect(),
                perimeter_m: 0.0,
            },
        ],
        source_body_sha256: "synthetic-cylinder-anatomy".to_string(),
    };
    for ring in &mut shell.boundary_rings {
        ring.perimeter_m = (0..ring.vertices.len())
            .map(|i| {
                let a = source_vertices[ring.vertices[i] as usize];
                let b = source_vertices[ring.vertices[(i + 1) % ring.vertices.len()] as usize];
                (a - b).norm()
            })
            .sum();
    }
    let profile = MachineProfile::kniterate_7e();
    let config = AutoKnitConfig {
        name: "source_torso".to_string(),
        wearer_age_class: WearerAgeClass::Adult,
        yarn_id: "synthetic-yarn".to_string(),
        carrier_id: CarrierId("1".to_string()),
        cam_setting: 7.0,
        max_idt_flips: 1000,
        has_hood_or_neck_drawstring: false,
        allow_excess_girth_residual: false,
    };
    let (vertices, triangles) = cylinder(0.005, 0.055);
    let frames = TestFrames(Some(50.0));
    let options = preparation(flat_material(false));
    for upward in [true, false] {
        shell.boundary_rings[0].is_start = upward;
        shell.boundary_rings[1].is_start = !upward;
        let doc = draft_autoknit_from_shell(&shell, &gauge(&profile), &profile, &config)
            .unwrap()
            .doc;
        let result = drape_knit_doc(&doc, &body(&frames, &vertices, &triangles), &options).unwrap();
        assert_eq!(result.surface.topology, KnitSurfaceTopology::Tube);
        assert_eq!(result.surface.course_growth_upward, upward);
        let support_course = result.surface.course_range[usize::from(upward)];
        for id in result.material_report["placement"]["support_stitch_ids"]
            .as_array()
            .unwrap()
        {
            let id = id.as_u64().unwrap() as u32;
            assert_eq!(
                result
                    .surface
                    .vertices
                    .iter()
                    .find(|v| v.stitch_id == id)
                    .unwrap()
                    .course,
                support_course
            );
        }
        let initial = &result.frames[0];
        for &[a, b, c] in &result.triangles {
            let normal = (initial[b] - initial[a]).cross(initial[c] - initial[a]);
            let centre = (initial[a] + initial[b] + initial[c]) / 3.0;
            assert!(normal.dot(Vec3::new(centre.x, centre.y, 0.0)) > 0.0);
        }
    }
}

struct SleeveFrames {
    left: PartFrame,
    right: PartFrame,
}

impl PartFrames for SleeveFrames {
    fn frame(&self, part: &str) -> Option<PartFrame> {
        match part {
            "arm_L" => Some(self.left),
            "arm_R" => Some(self.right),
            // There is deliberately no torso frame or reflected-limb fallback.
            _ => None,
        }
    }

    fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
        match (part, name) {
            ("arm_L", "wrist") => Some(-80.0),
            ("arm_R", "wrist") => Some(-100.0),
            _ => None,
        }
    }

    fn section_radius(&self, _part: &str, _height: f64) -> f64 {
        // The placement must use source gauge, never enlarge itself to a body radius.
        1_000.0
    }
}

#[test]
fn source_sleeves_follow_each_actual_posed_wrist_without_resizing_or_axis_guessing() {
    let (source_vertices, source_triangles) = cylinder(0.013, 0.032);
    let frames = SleeveFrames {
        left: PartFrame {
            origin: Vec3::new(500.0, 0.0, 600.0),
            up: Vec3::new(1.0, 0.0, 0.0),
            front: Vec3::new(0.0, -1.0, 0.0),
            lat: Vec3::new(0.0, 0.0, -1.0),
        },
        right: PartFrame {
            origin: Vec3::new(-400.0, 50.0, 700.0),
            up: Vec3::new(-0.6, 0.0, 0.8),
            front: Vec3::new(0.0, -1.0, 0.0),
            lat: Vec3::new(0.8, 0.0, 0.6),
        },
    };
    let (local_body, local_triangles) = cylinder(0.004, 0.065);
    let mut body_vertices = Vec::new();
    let mut body_triangles = Vec::new();
    for part in ["arm_L", "arm_R"] {
        let frame = frames.frame(part).unwrap();
        let wrist =
            frame.origin * 0.001 + frame.up * (frames.landmark_h(part, "wrist").unwrap() * 0.001);
        let first = body_vertices.len();
        body_vertices.extend(
            local_body
                .iter()
                .map(|p| wrist + frame.lat * p.x + frame.front * p.y + frame.up * (p.z - 0.010)),
        );
        // (lat, front, up) has negative determinant, so reverse each local triangle.
        body_triangles.extend(
            local_triangles
                .iter()
                .map(|&[a, b, c]| [first + a, first + c, first + b]),
        );
    }
    let body = DrapeBody {
        frames: &frames,
        collision: (&body_vertices, &body_triangles),
        display: (&body_vertices, &body_triangles),
        arm_deg: 35.0,
        arm_pose: None,
    };
    let profile = MachineProfile::kniterate_7e();
    let config = AutoKnitConfig {
        name: "source_sleeve".into(),
        wearer_age_class: WearerAgeClass::Adult,
        yarn_id: "synthetic-yarn".into(),
        carrier_id: CarrierId("1".into()),
        cam_setting: 7.0,
        max_idt_flips: 1_000,
        has_hood_or_neck_drawstring: false,
        allow_excess_girth_residual: false,
    };
    let mut options = preparation(flat_material(false));
    options.drape_opts.sew_steps = 3;
    options.drape_opts.drape_steps = 3;
    for (side, part, expected) in [
        ("left", "arm_L", KnitSurfacePlacement::LeftSleeve),
        ("right", "arm_R", KnitSurfacePlacement::RightSleeve),
    ] {
        for proximal in [true, false] {
            let mut shell = EaseShellMesh {
                // Rotate the source axis onto global x. Anatomical boundary names, not z,
                // must determine placement on the independently posed target arm.
                vertices_m: source_vertices
                    .iter()
                    .map(|p| [p.z + 0.3, p.x + 0.2, p.y - 0.1])
                    .collect(),
                triangles: source_triangles
                    .iter()
                    .map(|t| t.map(|i| i as u32))
                    .collect(),
                boundary_rings: vec![
                    BoundaryRing {
                        name: format!("{side}_wrist_cuff"),
                        is_start: proximal,
                        vertices: (0..12).collect(),
                        perimeter_m: 0.0,
                    },
                    BoundaryRing {
                        name: format!("{side}_armhole"),
                        is_start: !proximal,
                        vertices: (72..84).rev().collect(),
                        perimeter_m: 0.0,
                    },
                ],
                source_body_sha256: "synthetic-sleeve-source".into(),
            };
            for ring in &mut shell.boundary_rings {
                ring.perimeter_m = (0..ring.vertices.len())
                    .map(|i| {
                        let a = source_vertices[ring.vertices[i] as usize];
                        let b =
                            source_vertices[ring.vertices[(i + 1) % ring.vertices.len()] as usize];
                        (a - b).norm()
                    })
                    .sum();
            }
            let doc = draft_autoknit_from_shell(&shell, &gauge(&profile), &profile, &config)
                .unwrap()
                .doc;
            let result = drape_knit_doc(&doc, &body, &options).unwrap();
            assert_eq!(result.surface.placement, expected);
            assert_eq!(result.surface.course_growth_upward, proximal);
            assert_eq!(result.surface.vertices.len(), doc.stitches.len());
            assert_eq!(result.surface.boundary_loops.len(), 2);
            assert_eq!(result.steps_run, 6);
            assert_eq!(
                result.surface.pattern_sha256,
                doc.canonical_sha256().unwrap()
            );
            let report = &result.material_report["placement"];
            assert_eq!(report["part"], json!(part));
            assert_eq!(report["landmark"], json!("wrist"));
            assert_eq!(report["tube_radius_resized"], json!(false));
            assert_eq!(report["dimensions_resized"], json!(false));
            let frame = frames.frame(part).unwrap();
            let wrist = frame.origin * 0.001
                + frame.up * (frames.landmark_h(part, "wrist").unwrap() * 0.001);
            let height = result
                .surface
                .vertices
                .iter()
                .map(|v| v.course_distance_m)
                .fold(0.0, f64::max);
            let initial = &result.frames[0];
            for (vertex, &position) in result.surface.vertices.iter().zip(initial) {
                let axial = (position - wrist).dot(frame.up);
                let expected_axial = if proximal {
                    vertex.course_distance_m
                } else {
                    height - vertex.course_distance_m
                };
                assert!((axial - expected_axial).abs() < 2e-15);
                let radial = position - wrist - frame.up * axial;
                let expected_radius = result.surface.wale_pitch_m
                    / (2.0 * det::sin(std::f64::consts::PI / vertex.course_stitches as f64));
                assert!((radial.norm() - expected_radius).abs() < 2e-15);
            }
            let support_course = result.surface.course_range[usize::from(proximal)];
            for id in report["support_stitch_ids"].as_array().unwrap() {
                let source = result
                    .surface
                    .vertices
                    .iter()
                    .find(|v| v.stitch_id == id.as_u64().unwrap() as u32)
                    .unwrap();
                assert_eq!(source.course, support_course);
            }
            for &[a, b, c] in &result.triangles {
                let normal = (initial[b] - initial[a]).cross(initial[c] - initial[a]);
                let centre = (initial[a] + initial[b] + initial[c]) / 3.0 - wrist;
                let radial = centre - frame.up * centre.dot(frame.up);
                assert!(normal.dot(radial) > 0.0);
            }
            let mass: f64 = result.solver.model.mass.iter().sum();
            let area: f64 = result.solver.model.membranes.iter().map(|m| m.area).sum();
            assert!((mass - 0.2 * area).abs() < 1e-14);

            let absent = TestFrames(Some(500.0));
            let wrong_body = self::body(&absent, &body_vertices, &body_triangles);
            let refused = drape_knit_doc(&doc, &wrong_body, &options).unwrap_err();
            assert_eq!(refused.code, RefusalCode::InvalidDocument);
            assert!(refused.message.contains(part));
        }
    }
}

#[test]
fn measured_beanie_uses_posed_head_crown_without_a_virtual_seam_or_attachment() {
    struct HeadFrames {
        frame: Option<PartFrame>,
        crown_mm: Option<f64>,
    }
    impl PartFrames for HeadFrames {
        fn frame(&self, part: &str) -> Option<PartFrame> {
            (part == "head").then_some(self.frame).flatten()
        }
        fn landmark_h(&self, part: &str, name: &str) -> Option<f64> {
            (part == "head" && name == "crown")
                .then_some(self.crown_mm)
                .flatten()
        }
        fn section_radius(&self, _part: &str, _height: f64) -> f64 {
            1000.0 // Never resize source gauge to this deliberately unrelated radius.
        }
    }
    let profile = MachineProfile::kniterate_7e();
    let doc = ftx_pattern::knit::draft_beanie_from_body(
        &ftx_pattern::Measurements(json!({"head":80.0})),
        ftx_pattern::knit::BodySizingBasis::FusedMeasurements,
        &ftx_pattern::knit::BodyBeanieSpec {
            name: "synthetic-small-open-crown".into(),
            wearer_age_class: WearerAgeClass::Adult,
            head_ease_mm: 0.0,
            body_height_mm: 16.0,
            crown_depth_mm: 16.0,
            brim_rib_courses: 2,
            rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
            cam_setting: 7.0,
            yarn_id: "synthetic-yarn".into(),
            carrier_id: CarrierId("1".into()),
        },
        &gauge(&profile),
        &profile,
    )
    .unwrap()
    .doc;
    let mut options = preparation(flat_material(false));
    options.drape_opts.sew_steps = 3;
    options.drape_opts.drape_steps = 3;
    let mut local_initial: Option<Vec<Vec3>> = None;
    for frame in [
        PartFrame {
            origin: Vec3::new(30.0, -50.0, 900.0),
            up: Vec3::new(0.0, 0.0, 1.0),
            front: Vec3::new(0.0, -1.0, 0.0),
            lat: Vec3::new(1.0, 0.0, 0.0),
        },
        PartFrame {
            origin: Vec3::new(450.0, 20.0, 700.0),
            up: Vec3::new(0.6, 0.0, 0.8),
            front: Vec3::new(0.0, -1.0, 0.0),
            lat: Vec3::new(0.8, 0.0, -0.6),
        },
    ] {
        let frames = HeadFrames {
            frame: Some(frame),
            crown_mm: Some(30.0),
        };
        // A closed independent ellipsoid: 15 mm axial semiaxis and 7 mm radial semiaxis.
        let mut vertices = vec![frame.origin * 0.001];
        let mut triangles = Vec::new();
        let segments = 12usize;
        for ring in 1..6 {
            let (sin_phi, cos_phi) = det::sin_cos(std::f64::consts::PI * ring as f64 / 6.0);
            for segment in 0..segments {
                let (sin_theta, cos_theta) =
                    det::sin_cos(std::f64::consts::TAU * segment as f64 / segments as f64);
                vertices.push(
                    frame.origin * 0.001
                        + frame.up * (0.015 * (1.0 - cos_phi))
                        + (frame.front * cos_theta + frame.lat * sin_theta) * (0.007 * sin_phi),
                );
            }
        }
        let top = vertices.len();
        vertices.push(frame.origin * 0.001 + frame.up * 0.030);
        for segment in 0..segments {
            let next = (segment + 1) % segments;
            triangles.push([0, 1 + next, 1 + segment]);
            for ring in 0..4 {
                let a = 1 + ring * segments + segment;
                let b = 1 + ring * segments + next;
                let c = b + segments;
                let d = a + segments;
                triangles.extend([[a, b, c], [a, c, d]]);
            }
            triangles.push([1 + 4 * segments + segment, 1 + 4 * segments + next, top]);
        }
        let body = DrapeBody {
            frames: &frames,
            collision: (&vertices, &triangles),
            display: (&vertices, &triangles),
            arm_deg: 35.0,
            arm_pose: None,
        };
        let result = drape_knit_doc(&doc, &body, &options).unwrap();
        assert_eq!(result.surface.placement, KnitSurfacePlacement::Head);
        assert_eq!(result.surface.boundary_loops.len(), 2);
        assert_eq!(result.surface.vertices.len(), doc.stitches.len());
        assert_eq!(
            result.surface.pattern_sha256,
            doc.canonical_sha256().unwrap()
        );
        assert_eq!(result.steps_run, 6);
        assert_eq!(result.solver.free_dofs(), 3 * doc.stitches.len());
        let report = &result.material_report["placement"];
        assert_eq!(report["part"], "head");
        assert_eq!(report["landmark"], "crown");
        assert_eq!(report["support_stitch_ids"], json!([]));
        assert_eq!(report["crown_closure_simulated"], false);
        assert_eq!(report["manual_crown_finishing_required"], true);
        assert_eq!(report["tube_radius_resized"], false);
        assert_eq!(report["dimensions_resized"], false);
        assert_eq!(
            report["crown_boundary_stitch_ids"]
                .as_array()
                .unwrap()
                .len(),
            8
        );
        let local: Vec<Vec3> = result.frames[0]
            .iter()
            .map(|&p| {
                let delta = p - frame.origin * 0.001;
                Vec3::new(
                    delta.dot(frame.front),
                    delta.dot(frame.lat),
                    delta.dot(frame.up),
                )
            })
            .collect();
        if let Some(previous) = &local_initial {
            for (a, b) in local.iter().zip(previous) {
                assert!((*a - *b).norm() < 5e-15);
            }
        } else {
            local_initial = Some(local);
        }
        let supports = report["initial_crown_anchor_stitch_ids"]
            .as_array()
            .unwrap();
        let support_height = supports
            .iter()
            .map(|id| {
                let index = result
                    .surface
                    .vertices
                    .iter()
                    .position(|v| u64::from(v.stitch_id) == id.as_u64().unwrap())
                    .unwrap();
                (result.frames[0][index] - frame.origin * 0.001).dot(frame.up)
            })
            .sum::<f64>()
            / 2.0;
        assert!(
            (support_height - 0.030 - report["crown_clearance_m"].as_f64().unwrap()).abs() < 5e-15
        );
        let area: f64 = result
            .surface
            .tri_rest_m
            .iter()
            .map(|c| 0.5 * (c[1] - c[0]).cross(c[2] - c[0]))
            .sum();
        assert!((result.solver.model.mass.iter().sum::<f64>() - 0.2 * area).abs() < 1e-15);
        for missing_frame in [false, true] {
            let absent = HeadFrames {
                frame: if missing_frame { None } else { Some(frame) },
                crown_mm: None,
            };
            let missing_body = DrapeBody {
                frames: &absent,
                ..body
            };
            let error = drape_knit_doc(&doc, &missing_body, &options).unwrap_err();
            assert!(error.message.contains("head"));
        }
    }
}

#[test]
fn patch_audit_averages_actual_nonlinear_energies_and_keeps_local_jamming_extrema() {
    let mut selection = material_selection();
    let response = selection["record"]["knit_response"]
        .as_object_mut()
        .unwrap();
    response.remove("bending");
    response.remove("hysteresis");
    let material = selected_material(selection);
    let compiled = material.coupled_knit().unwrap().unwrap();
    let law: CoupledKnitMembrane =
        serde_json::from_value(serde_json::to_value(compiled.membrane).unwrap()).unwrap();
    let rest = vec![
        Vec2::new(0.0, 0.0),
        Vec2::new(1.0, 0.0),
        Vec2::new(0.0, 1.0),
        Vec2::new(2.0, 0.0),
        Vec2::new(4.0, 0.0),
        Vec2::new(2.0, 1.0),
    ];
    let mut model = ClothModel::new(
        rest.clone(),
        &[[0, 1, 2], [3, 4, 5]],
        Membrane::orthotropic(180.0, 95.0, 0.2, 48.0, 1.0),
        0.00003,
        0.2,
    )
    .unwrap();
    model
        .set_coupled_knit_membranes(&[Some(law), Some(law)])
        .unwrap();
    let mut positions: Vec<_> = rest.iter().map(|p| Vec3::new(p.x, p.y, 0.0)).collect();
    positions[1].x = det::sqrt(1.1);
    positions[5].y = det::sqrt(1.4);
    let solver = Solver::new(model, positions, &[[false; 3]; 6], Vec3::ZERO);
    let report = audit_solver_knit_patch(&solver, "all", &material, 0.005).unwrap();
    let first = law.evaluate([0.05, 0.0, 0.0]).unwrap();
    let second = law.evaluate([0.0, 0.2, 0.0]).unwrap();
    let expected = (0.5 * first.energy_density + second.energy_density) / 1.5;
    assert!((report.energy_density_j_m2 - expected).abs() < 1e-12);
    assert!(
        (report.jamming_margin - first.jamming_margin.min(second.jamming_margin)).abs() < 1e-12
    );
    let surrogate = law.evaluate(report.macro_strain).unwrap().energy_density;
    assert!((report.energy_density_j_m2 - surrogate).abs() > 0.1);

    // A matching coupled coefficient block is insufficient if the consuming solver changes
    // either directional compression coordinate before evaluating that block.
    for (triangle, mapping) in [(0, [0.5, 1.0]), (1, [1.0, 0.5])] {
        let mut softened = solver.clone();
        softened.model.compression[triangle] = mapping;
        let refusal = audit_solver_knit_patch(&softened, "all", &material, 0.005).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::VerificationMismatch);
        assert!(refusal.message.contains("compression mapping"));
    }
    let mut missing = solver.clone();
    missing.model.compression.pop();
    assert_eq!(
        audit_solver_knit_patch(&missing, "all", &material, 0.005)
            .unwrap_err()
            .code,
        RefusalCode::VerificationMismatch
    );
}

#[test]
fn patch_audit_refuses_vector_hessian_curvature_without_changing_its_energy() {
    let mut selection = material_selection();
    let response = selection["record"]["knit_response"]
        .as_object_mut()
        .unwrap();
    response.remove("bending");
    response.remove("hysteresis");
    selection["record"]["structure"]["bending_model"] = json!(ftx_pattern::material_bending::MODEL);
    for (key, value) in [
        ("bending_warp", 0.0002),
        ("bending_weft", 0.00005),
        ("bending_coupling", 0.00001),
        ("bending_twist", 0.000025),
    ] {
        let mut quantity = selection["record"]["properties"]["bending_rigidity"].clone();
        quantity["value"] = json!(value);
        quantity["method"] = json!("Explicit synthetic directional bending fixture");
        selection["record"]["properties"][key] = quantity;
    }
    let material = selected_material(selection);
    let compiled = material.coupled_knit().unwrap().unwrap();
    let membrane: CoupledKnitMembrane =
        serde_json::from_value(serde_json::to_value(compiled.membrane).unwrap()).unwrap();
    let tensor = material.bending_response().unwrap().unwrap();
    assert!(!tensor.uses_normal());
    let rest: Vec<_> = (0..3)
        .flat_map(|y| (0..3).map(move |x| Vec2::new(f64::from(x) * 0.01, f64::from(y) * 0.01)))
        .collect();
    let mut triangles = Vec::new();
    for y in 0..2 {
        for x in 0..2 {
            let a = y * 3 + x;
            triangles.extend([[a, a + 1, a + 4], [a, a + 4, a + 3]]);
        }
    }
    let mut model = ClothModel::new(
        rest.clone(),
        &triangles,
        Membrane::orthotropic(180.0, 95.0, 0.2, 48.0, 1.0),
        0.00003,
        0.2,
    )
    .unwrap();
    model
        .set_coupled_knit_membranes(&vec![Some(membrane); triangles.len()])
        .unwrap();
    model
        .set_panel_bending(
            &rest,
            &triangles,
            &(0..rest.len()).collect::<Vec<_>>(),
            &vec![Some(tensor); triangles.len()],
        )
        .unwrap();
    let positions: Vec<_> = rest
        .iter()
        .map(|p| Vec3::new(p.x, p.y, p.x * p.x))
        .collect();
    let energy: f64 = model
        .panel_bending_patches()
        .iter()
        .map(|p| p.energy(&positions))
        .sum();
    // z = u² has vector curvature [2, 0, 0] and the 20 mm square has area 0.0004 m².
    let expected_energy = 0.5 * 0.0002 * 4.0 * 0.0004;
    assert!(
        (energy - expected_energy).abs() < 1e-16,
        "the source vector-Hessian energy remains supported"
    );
    let solver = Solver::new(model, positions, &vec![[false; 3]; rest.len()], Vec3::ZERO);
    let refusal = audit_solver_knit_patch(&solver, "all", &material, 0.005).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::UnqualifiedProcess);
    assert!(refusal.message.contains("vector-Hessian"));
    assert!(refusal.message.contains("normal-curvature"));
}

#[test]
fn unsupported_legacy_mesh_and_compression_overrides_refuse_before_placement() {
    let doc = panel(40.0, 32.0, 0);
    let absent = TestFrames(None);
    let (vertices, triangles) = cylinder(0.008, 0.055);
    let body = body(&absent, &vertices, &triangles);
    let mut spacing = preparation(flat_material(false));
    spacing.drape_opts.spacing = 6.0;
    let refused = drape_knit_doc(&doc, &body, &spacing).unwrap_err();
    assert_eq!(refused.code, RefusalCode::InvalidDocument);
    assert!(refused.message.contains("spacing"));
    let mut compression = preparation(flat_material(false));
    compression.drape_opts.compression = 0.5;
    let refused = drape_knit_doc(&doc, &body, &compression).unwrap_err();
    assert_eq!(refused.code, RefusalCode::InvalidDocument);
    assert!(refused.message.contains("compression"));
}

#[test]
fn connected_edge_increases_reach_source_bound_drape_with_selected_mass() {
    let profile = MachineProfile::kniterate_7e();
    let doc = draft_connected_panel(
        &ParametricPanelSpec {
            name: "connected_source_panel".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            hem_width_mm: 40.0,
            chest_width_mm: 60.0,
            length_mm: 64.0,
            armhole_depth_mm: 0.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "synthetic-yarn".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        },
        &gauge(&profile),
        &profile,
    )
    .unwrap();
    assert!(doc.stitches.iter().any(|node| node.split_to.is_some()));
    let (vertices, triangles) = cylinder(0.08, 0.55);
    let frames = TestFrames(Some(500.0));
    let body = body(&frames, &vertices, &triangles);
    let mut options = preparation(flat_material(false));
    options.drape_opts.drape_steps = 2;
    let result = drape_knit_doc(&doc, &body, &options).unwrap();
    assert_eq!(result.surface.topology, KnitSurfaceTopology::Panel);
    assert_eq!(
        result.surface.pattern_sha256,
        doc.canonical_sha256().unwrap()
    );
    assert_eq!(result.surface.vertices.len(), doc.stitches.len());
    assert_eq!(result.surface.boundary_loops.len(), 1);
    assert_eq!(result.triangles, result.surface.triangles);
    assert_eq!(result.sew_steps_run, 6);
    assert_eq!(result.drape_steps_run, 2);
    assert_eq!(result.steps_run, 8);
    assert_eq!(result.frames.len(), 9);
    assert_eq!(result.unconverged_steps, 0);
    assert_eq!(result.assessment.receipt.evidence, Evidence::Estimate);
    for node in &doc.stitches {
        let vertex = result
            .surface
            .vertices
            .iter()
            .find(|vertex| vertex.stitch_id == node.id)
            .unwrap();
        assert_eq!((vertex.course, vertex.wale), (node.course, node.wale));
    }
    let area: f64 = result
        .solver
        .model
        .membranes
        .iter()
        .map(|element| {
            assert!(element.area > 0.0);
            element.area
        })
        .sum();
    let mass: f64 = result.solver.model.mass.iter().sum();
    assert!((mass - 0.2 * area).abs() < 1e-14);
}

#[test]
fn independently_finished_thumb_reaches_drape_without_extra_support_or_fabric() {
    let profile = MachineProfile::hand_knit(4.0);
    let doc = draft_outline_panel(
        &OutlinePanelSpec {
            name: "synthetic-small-mitten-panel".into(),
            wearer_age_class: WearerAgeClass::Adult,
            outline_mm: vec![
                [-20.0, 0.0],
                [20.0, 0.0],
                [20.0, 24.0],
                [5.0, 24.0],
                [5.0, 12.0],
                [-5.0, 12.0],
                [-5.0, 40.0],
                [-20.0, 40.0],
            ],
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "synthetic-yarn".into(),
            carrier_id: CarrierId("1".into()),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: Some(0.01),
        },
        &gauge(&profile),
        &profile,
    )
    .unwrap()
    .doc;
    let (vertices, triangles) = cylinder(0.08, 0.55);
    let frames = TestFrames(Some(500.0));
    let body = body(&frames, &vertices, &triangles);
    let mut options = preparation(flat_material(false));
    options.drape_opts.drape_steps = 2;
    let result = drape_knit_doc(&doc, &body, &options).unwrap();
    assert_eq!(result.surface.vertices.len(), doc.stitches.len());
    assert_eq!(
        result.surface.pattern_sha256,
        doc.canonical_sha256().unwrap()
    );
    assert_eq!(result.surface.boundary_loops.len(), 1);
    assert_eq!(result.triangles, result.surface.triangles);
    assert_eq!((result.sew_steps_run, result.drape_steps_run), (6, 2));
    assert_eq!(result.unconverged_steps, 0);
    assert_eq!(result.frames.len(), 9);
    let supports = result.material_report["placement"]["support_stitch_ids"]
        .as_array()
        .unwrap();
    assert_eq!(supports.len(), 2);
    for (vertex, initial) in result.surface.vertices.iter().zip(&result.frames[0]) {
        let node = doc
            .stitches
            .iter()
            .find(|node| node.id == vertex.stitch_id)
            .unwrap();
        assert_eq!((vertex.course, vertex.wale), (node.course, node.wale));
        assert!((initial.z - (0.5 + (f64::from(node.course) - 10.0) * 0.004)).abs() < 1e-14);
        if supports.contains(&json!(node.id)) {
            assert_eq!(
                node.course, 10,
                "only the highest source course is supported"
            );
        }
        if node.kind == LoopKind::BindOff && node.course == 6 {
            assert!(
                !supports.contains(&json!(node.id)),
                "the thumb top must remain free"
            );
        }
    }
    let area: f64 = result
        .solver
        .model
        .membranes
        .iter()
        .map(|element| element.area)
        .sum();
    // Loop-centre widths: 35 mm at the base, 10 mm per branch. The thumb stops at
    // 24 mm; the main panel continues to 40 mm. No rectangle fills their gap.
    let expected = 0.035 * 0.012 + 0.010 * (0.024 - 0.012) + 0.010 * (0.040 - 0.012);
    assert!((area - expected).abs() < 1e-14);
    let mass: f64 = result.solver.model.mass.iter().sum();
    assert!((mass - 0.2 * expected).abs() < 1e-14);
    assert_eq!(
        result.material_report["placement"]["dimensions_resized"],
        false
    );
}

#[test]
fn tapered_raglan_tube_drapes_without_placement_jamming_and_passes_rung1_patch_audit() {
    use ftx_drape::cloth::local_patch_audit::{LocalPatchAuditConfig, audit_flagged_patch};
    use ftx_pattern::knit::{RaglanPulloverSpec, draft_seamless_raglan_tube};

    let profile = MachineProfile::kniterate_7e();
    let doc = draft_seamless_raglan_tube(
        &RaglanPulloverSpec {
            name: "tapered_source_raglan".to_string(),
            wearer_age_class: WearerAgeClass::InfantUnder3,
            neck_girth_mm: 160.0,
            chest_girth_mm: 200.0,
            yoke_depth_mm: 48.0,
            body_length_below_arm_mm: 24.0,
            collar_rib_courses: 0,
            hem_rib_courses: 0,
            rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
            back_neck_short_row_pairs: 0,
            cam_setting: 7.0,
            yarn_id: "synthetic-yarn".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        },
        &gauge(&profile),
        &profile,
    )
    .unwrap();
    let (vertices, triangles) = cylinder(0.020, 0.25);
    let frames = TestFrames(Some(200.0));
    let mut options = preparation(flat_material(false));
    options.drape_opts.sew_steps = 4;
    options.drape_opts.drape_steps = 2;
    options.drape_opts.step = 1e-4;
    let result = drape_knit_doc(&doc, &body(&frames, &vertices, &triangles), &options).unwrap();
    assert_eq!(result.surface.topology, KnitSurfaceTopology::Tube);
    assert_eq!(
        result.material_report["placement"]["shaped_tube_intrinsic_relaxation"],
        json!(true)
    );
    assert_eq!(
        result.material_report["placement"]["tube_radius_resized"],
        json!(false)
    );
    assert_eq!(
        result.material_report["placement"]["dimensions_resized"],
        json!(false)
    );
    let initial = &result.frames[0];
    let mut rings_by_course: std::collections::BTreeMap<u32, Vec<(usize, usize)>> =
        std::collections::BTreeMap::new();
    for (vi, vertex) in result.surface.vertices.iter().enumerate() {
        rings_by_course
            .entry(vertex.course)
            .or_default()
            .push((vertex.course_position, vi));
    }
    for (course, mut ring) in rings_by_course {
        ring.sort_by_key(|&(pos, _)| pos);
        let placed_perimeter: f64 = (0..ring.len())
            .map(|k| (initial[ring[k].1] - initial[ring[(k + 1) % ring.len()].1]).norm())
            .sum();
        let rest_perimeter = (ring.len() as f64) * result.surface.wale_pitch_m;
        let rel_err = (placed_perimeter - rest_perimeter).abs() / rest_perimeter;
        assert!(
            rel_err < 0.06,
            "course {course} placed perimeter {placed_perimeter:.4}m drifted from authored gauge circumference {rest_perimeter:.4}m (rel={rel_err:.3})"
        );
    }
    assert!(
        result.assessment.receipt.jamming_margin > 0.1,
        "shaped raglan must stay comfortably inside yarn jamming hull (got {:.3})",
        result.assessment.receipt.jamming_margin
    );
    for zone in ["all", "boundary"] {
        let audit = audit_flagged_patch(&result, &doc, zone, &LocalPatchAuditConfig::default())
            .unwrap_or_else(|e| panic!("tubular Rung-1 audit for zone '{zone}' failed: {e:?}"));
        assert!(audit.pre_relax_isotopy_valid);
        assert!(audit.post_relax_isotopy_valid);
        assert!(!audit.hardware_execution_authorized);
        assert!(!audit.physical_knitting_validated);
        assert!(!audit.fit_claimed);
        assert_eq!(audit.evidence, Evidence::Estimate);
        assert!(audit.shell_center_curvature_m_inv[1].abs() > 1.0);
    }
}

#[test]
fn half_gauge_ribbed_raglan_and_tapered_frustum_sleeves_drape_and_audit_cleanly() {
    use ftx_drape::cloth::local_patch_audit::{LocalPatchAuditConfig, audit_flagged_patch};
    use ftx_pattern::knit::{RaglanPulloverSpec, draft_seamless_raglan_tube};

    let profile = MachineProfile::kniterate_7e();
    // 1. Half-gauge ribbed tapered raglan tube (exercises physical vs logical wale midpoint and
    //    alternating rib beds through shaped-tube intrinsic relaxation + Rung-1 patch audit).
    let rib_doc = draft_seamless_raglan_tube(
        &RaglanPulloverSpec {
            name: "ribbed_tapered_raglan".to_string(),
            wearer_age_class: WearerAgeClass::InfantUnder3,
            neck_girth_mm: 160.0,
            chest_girth_mm: 200.0,
            yoke_depth_mm: 48.0,
            body_length_below_arm_mm: 24.0,
            collar_rib_courses: 2,
            hem_rib_courses: 2,
            rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
            back_neck_short_row_pairs: 0,
            cam_setting: 7.0,
            yarn_id: "synthetic-yarn".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        },
        &gauge(&profile),
        &profile,
    )
    .unwrap();
    let (vertices, triangles) = cylinder(0.020, 0.25);
    let frames = TestFrames(Some(200.0));
    let mut options = preparation(flat_material(false));
    options.drape_opts.sew_steps = 4;
    options.drape_opts.drape_steps = 2;
    options.drape_opts.step = 1e-4;
    let rib_drape =
        drape_knit_doc(&rib_doc, &body(&frames, &vertices, &triangles), &options).unwrap();
    assert_eq!(rib_drape.surface.topology, KnitSurfaceTopology::Tube);
    assert_eq!(
        rib_drape.material_report["placement"]["shaped_tube_intrinsic_relaxation"],
        json!(true)
    );
    let rib_audit = audit_flagged_patch(
        &rib_drape,
        &rib_doc,
        "all",
        &LocalPatchAuditConfig::default(),
    )
    .unwrap();
    assert!(rib_audit.pre_relax_isotopy_valid && rib_audit.post_relax_isotopy_valid);
    assert!(!rib_audit.hardware_execution_authorized && !rib_audit.fit_claimed);

    // 2. Tapered frustum AutoKnit tube in BOTH upward (widening increases) and downward
    //    (narrowing decreases) course growth directions.
    let rings = 6usize;
    let segs = 12usize;
    let mut frustum_verts = Vec::new();
    let mut frustum_tris = Vec::new();
    for r in 0..=rings {
        let t = r as f64 / rings as f64;
        let rad = 0.015 + 0.008 * t;
        let z = t * 0.048;
        for s in 0..segs {
            let theta = std::f64::consts::TAU * s as f64 / segs as f64;
            let (sin, cos) = det::sin_cos(theta);
            frustum_verts.push(Vec3::new(rad * cos, rad * sin, z));
        }
    }
    for r in 0..rings {
        for s in 0..segs {
            let next = (s + 1) % segs;
            let (a, b, c, d) = (
                r * segs + s,
                r * segs + next,
                (r + 1) * segs + next,
                (r + 1) * segs + s,
            );
            frustum_tris.extend([[a, b, c], [a, c, d]]);
        }
    }
    let mut shell = EaseShellMesh {
        vertices_m: frustum_verts.iter().map(|p| [p.x, p.y, p.z]).collect(),
        triangles: frustum_tris.iter().map(|t| t.map(|i| i as u32)).collect(),
        boundary_rings: vec![
            BoundaryRing {
                name: "hem".to_string(),
                is_start: true,
                vertices: (0..segs as u32).collect(),
                perimeter_m: 0.0,
            },
            BoundaryRing {
                name: "neck".to_string(),
                is_start: false,
                vertices: ((rings * segs) as u32..((rings + 1) * segs) as u32)
                    .rev()
                    .collect(),
                perimeter_m: 0.0,
            },
        ],
        source_body_sha256: "synthetic-tapered-frustum".to_string(),
    };
    for ring in &mut shell.boundary_rings {
        ring.perimeter_m = (0..ring.vertices.len())
            .map(|i| {
                let a = frustum_verts[ring.vertices[i] as usize];
                let b = frustum_verts[ring.vertices[(i + 1) % ring.vertices.len()] as usize];
                (a - b).norm()
            })
            .sum();
    }
    let cfg = AutoKnitConfig {
        name: "tapered_frustum_torso".to_string(),
        wearer_age_class: WearerAgeClass::Adult,
        yarn_id: "synthetic-yarn".to_string(),
        carrier_id: CarrierId("1".to_string()),
        cam_setting: 7.0,
        max_idt_flips: 1_000,
        has_hood_or_neck_drawstring: false,
        allow_excess_girth_residual: false,
    };
    let (body_v, body_t) = cylinder(0.008, 0.12);
    let body_frames = TestFrames(Some(80.0));
    for upward in [true, false] {
        shell.boundary_rings[0].is_start = upward;
        shell.boundary_rings[1].is_start = !upward;
        let doc = draft_autoknit_from_shell(&shell, &gauge(&profile), &profile, &cfg)
            .unwrap()
            .doc;
        let res = drape_knit_doc(&doc, &body(&body_frames, &body_v, &body_t), &options).unwrap();
        assert_eq!(res.surface.topology, KnitSurfaceTopology::Tube);
        assert_eq!(res.surface.course_growth_upward, upward);
        assert_eq!(
            res.material_report["placement"]["shaped_tube_intrinsic_relaxation"],
            json!(true)
        );
        let audit =
            audit_flagged_patch(&res, &doc, "all", &LocalPatchAuditConfig::default()).unwrap();
        assert!(audit.pre_relax_isotopy_valid && audit.post_relax_isotopy_valid);
    }
}

#[test]
fn generalized_alpha_knit_drape_resets_acceleration_at_gravity_onset() {
    let mut selection = material_selection();
    selection["record"]["knit_response"]
        .as_object_mut()
        .unwrap()
        .remove("hysteresis");
    let material = selected_material(selection);
    let doc = panel(40.0, 32.0, 0);
    let (vertices, triangles) = cylinder(0.08, 0.55);
    let frames = TestFrames(Some(500.0));
    let drape_body = body(&frames, &vertices, &triangles);
    let integrator = ftx_drape::TimeIntegrator::GeneralizedAlpha { rho_inf: 0.5 };
    let base = DrapeOptions {
        sew_steps: 6,
        drape_steps: 0,
        step: 0.01,
        integrator,
        ..DrapeOptions::default()
    };
    let sew_only = drape_knit_doc(
        &doc,
        &drape_body,
        &KnitDrapeOptions {
            drape_opts: base,
            material: material.clone(),
        },
    )
    .unwrap();
    let full = drape_knit_doc(
        &doc,
        &drape_body,
        &KnitDrapeOptions {
            drape_opts: DrapeOptions {
                drape_steps: 2,
                ..base
            },
            material,
        },
    )
    .unwrap();

    // Stepping from the post-sew state with explicit reset_acceleration() must match bit-for-bit.
    let mut expected = sew_only.solver.clone();
    expected.gravity = Vec3::new(0.0, 0.0, -ftx_drape::run::GRAVITY);
    expected.friction_rounds = base.lag_rounds[1];
    expected.reset_acceleration();
    expected.step(base.step).unwrap();
    expected.step(base.step).unwrap();
    assert_eq!(full.solver.x, expected.x);

    // Without reset_acceleration(), stale zero-gravity acceleration alters the first gravity step.
    let mut stale = sew_only.solver;
    stale.gravity = Vec3::new(0.0, 0.0, -ftx_drape::run::GRAVITY);
    stale.friction_rounds = base.lag_rounds[1];
    stale.step(base.step).unwrap();
    stale.step(base.step).unwrap();
    assert_ne!(
        full.solver.x, stale.x,
        "test fixture must develop non-zero sew acceleration so missing reset_acceleration is detected"
    );
}
