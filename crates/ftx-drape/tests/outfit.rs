//! Joint cloth dynamics and source isolation. All specimens and bodies here are synthetic.
use ftx_core::{Vec3, det};
use ftx_drape::outfit::{Garment, Input, SCHEMA, prepare};
use ftx_drape::run::{DrapeBody, DrapeOptions};
use ftx_drape::scene::PartFrames;
use ftx_drape::{Body, PartFrame};
use ftx_pattern::textile_import::resolve_fabric;
use serde_json::{Value, json};

#[path = "outfit/material_bands.rs"]
mod material_bands;

fn sheet() -> Value {
    let raw: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/materials/synthetic-friction-sliding.json"
    ))
    .unwrap();
    raw["target"]["materials"][0].clone()
}
fn panel(radius: f64) -> Value {
    json!({"schema":"fabric-pattern/1","units":"mm","style":"SYNTHETIC",
        "fabric":{"material":sheet()},"seams":[],"pieces":[{
            "id":"panel","material":"shell label","cut":{"qty":1},
            "vertices":{"a":[0,0],"b":[20,0],"c":[20,20],"d":[0,20]},
            "edges":[{"id":"bottom","from":"a","to":"b"},{"id":"right","from":"b","to":"c"},
                {"id":"top","from":"c","to":"d"},{"id":"left","from":"d","to":"a"}],
            "grain":[[0,0],[0,20]],"placement":{"part":"torso","radius_mm":radius,"x0":10}}]})
}
fn input() -> Input {
    Input {
        schema: SCHEMA.into(),
        garments: vec![
            Garment {
                id: "inner".into(),
                pattern: panel(40.0),
            },
            Garment {
                id: "outer".into(),
                pattern: panel(41.3),
            },
        ],
        interfaces: vec![],
        layered: false,
    }
}
fn options() -> DrapeOptions {
    DrapeOptions {
        spacing: 10.0,
        sew_steps: 3,
        drape_steps: 3,
        step: 0.001,
        self_contact: Some(DrapeOptions::default().contact),
        ..DrapeOptions::default()
    }
}
struct Form;
impl PartFrames for Form {
    fn frame(&self, _: &str) -> Option<PartFrame> {
        Some(PartFrame {
            origin: Vec3::ZERO,
            up: Vec3::new(0., 0., 1.),
            front: Vec3::new(0., -1., 0.),
            lat: Vec3::new(1., 0., 0.),
        })
    }
    fn landmark_h(&self, _: &str, _: &str) -> Option<f64> {
        Some(20.)
    }
    fn section_radius(&self, _: &str, _: f64) -> f64 {
        30.
    }
}
fn skin() -> Body {
    let mut vertices = Vec::new();
    for z in [-0.02, 0.12] {
        for i in 0..16 {
            let (s, c) = det::sin_cos(i as f64 * std::f64::consts::TAU / 16.);
            vertices.push(Vec3::new(0.03 * c, 0.03 * s, z));
        }
    }
    let mut tris = Vec::new();
    for i in 0..16 {
        let j = (i + 1) % 16;
        tris.extend([[i, j, j + 16], [i, j + 16, i + 16]]);
    }
    Body::new(vertices, tris, 0.01).unwrap()
}
fn body(b: &Body) -> DrapeBody<'_> {
    DrapeBody {
        frames: &Form,
        collision: (&b.vertices, &b.triangles),
        display: (&b.vertices, &b.triangles),
        arm_deg: 35.,
        arm_pose: None,
    }
}

#[test]
fn joint_run_preserves_source_geometry_materials_mass_and_independent_ownership() {
    let input = input();
    let before = serde_json::to_vec(&input).unwrap();
    let composed = prepare(&input, &options()).unwrap();
    let p = composed.pattern().raw();
    assert_eq!(p["pieces"][0]["id"], "inner::panel");
    assert_eq!(p["pieces"][1]["id"], "outer::panel");
    for (i, g) in input.garments.iter().enumerate() {
        for field in ["vertices", "edges", "grain", "placement", "cut"] {
            assert_eq!(g.pattern["pieces"][0][field], p["pieces"][i][field]);
        }
        assert!(p["pieces"][i]["fabric"]["material"]["expected_sha256"].is_string());
    }
    let skin = skin();
    let run = composed
        .drape(&json!({}), &body(&skin), &options(), |_| {})
        .unwrap();
    assert_eq!(run.scene.mesh.instances, ["inner::panel", "outer::panel"]);
    assert_eq!(run.report["outfit"]["fit_claim"], false);
    assert!(
        run.report["outfit"]["triangle_garment"]
            .as_array()
            .unwrap()
            .iter()
            .any(|v| v == 1)
    );
    let masses = run.report["outfit"]["garment_mass_kg"].as_array().unwrap();
    assert!((masses[0].as_f64().unwrap() - 0.00008).abs() < 1e-12);
    assert!((masses[1].as_f64().unwrap() - 0.00008).abs() < 1e-12);
    assert!((run.report["mass_kg"].as_f64().unwrap() - 0.00016).abs() < 1e-12);
    run.scene
        .solver
        .contact
        .as_ref()
        .unwrap()
        .audit_self_contact(&run.scene.solver.x)
        .unwrap();
    assert_eq!(before, serde_json::to_vec(&input).unwrap());
    let repeat = composed
        .drape(&json!({}), &body(&skin), &options(), |_| {})
        .unwrap();
    assert_eq!(run.scene.solver.x, repeat.scene.solver.x);
    assert_eq!(run.report, repeat.report);
}

#[test]
fn duplicate_source_names_mirror_and_fold_references_stay_with_their_own_garment() {
    let mut input = input();
    for g in &mut input.garments {
        g.pattern["pieces"][0]["cut"]["qty"] = json!(2);
        let mut folded = g.pattern["pieces"][0].clone();
        folded["id"] = json!("fold");
        folded["cut"] = json!({"qty":1,"on_fold":"left"});
        g.pattern["pieces"].as_array_mut().unwrap().push(folded);
        g.pattern["seams"] = json!([
            {"id":"join","a":"panel.R/top","b":"panel.L/bottom","reverse":false,"ratio":1},
            {"id":"join-fold","a":"fold/bottom.R+bottom.L","b":"panel.R/right","sim":false}
        ]);
    }
    // Use a single unfolded half-edge so that its reference is a valid consecutive path.
    for g in &mut input.garments {
        g.pattern["seams"][1]["a"] = json!("fold/top.R");
        g.pattern["closures"] =
            json!([{"id":"cf","a":"panel.R","b":"panel.L","points":[[[15,10],[15,10]]]}]);
    }
    let composed = prepare(&input, &options()).unwrap();
    let p = composed.pattern();
    // A closure joins its own garment's instances under the same namespace as its seams.
    assert_eq!(p.raw()["closures"][0]["a"], "inner::panel.R");
    assert_eq!(p.raw()["closures"][1]["b"], "outer::panel.L");
    assert_eq!(
        p.raw()["closures"][1]["points"],
        json!([[[15, 10], [15, 10]]])
    );
    let mut stray = input.clone();
    stray.garments[0].pattern["closures"][0]["b"] = json!("ghost");
    assert!(
        prepare(&stray, &options()).is_err(),
        "an unknown closure instance refuses"
    );
    assert_eq!(p.raw()["seams"][0]["a"], "inner::panel.R/top");
    assert_eq!(p.raw()["seams"][2]["a"], "outer::panel.R/top");
    assert_eq!(p.raw()["seams"][0]["reverse"], false);
    assert_eq!(p.raw()["seams"][1]["a"], "inner::fold/top.R");
    for s in p.seams() {
        let (a, _) = p.side(s.side_ref("a").unwrap()).unwrap();
        let (b, _) = p.side(s.side_ref("b").unwrap()).unwrap();
        assert_eq!(a.piece.split("::").next(), b.piece.split("::").next());
    }
}

fn pair(input: &Input, mu: f64) -> Value {
    let hashes: Vec<_> = input
        .garments
        .iter()
        .map(|g| {
            resolve_fabric(&g.pattern["fabric"])
                .unwrap()
                .unwrap()
                .sha256()
                .to_owned()
        })
        .collect();
    json!({"materials":hashes,"friction":{"value":mu,"unit":"1","source":"test","evidence":"estimate","method":"Synthetic pair, not measured"},
        "sources":{"test":{"reference":"test:outfit-pair","accessed_on":"2026-10-20","note":"Synthetic friction only"}},"allow_estimates":true})
}

#[test]
fn unlike_garments_need_exact_pair_evidence_and_never_inherit_a_global_coefficient() {
    let mut input = input();
    input.garments[1].pattern["fabric"]["material"]["record"]["properties"]["areal_density"]["value"] =
        json!(0.4);
    assert!(
        prepare(&input, &options())
            .err()
            .unwrap()
            .message
            .contains("pairwise")
    );
    input.interfaces.push(pair(&input, 0.12));
    let p = prepare(&input, &options()).unwrap();
    let resolved = ftx_drape::material::resolve(p.pattern(), &options()).unwrap();
    assert_eq!(resolved.report["self_friction_matrix"][0][1], 0.12);
    assert_eq!(resolved.report["self_friction_matrix"][1][0], 0.12);
    input.garments[1].pattern["fabric"]["material"]["record"]["properties"]["areal_density"]["value"] =
        json!(0.5);
    assert!(prepare(&input, &options()).is_err());
}

#[test]
fn joint_contact_changes_inter_garment_slip_without_changing_geometry_or_mass() {
    let skin = skin();
    let solve = |mu| {
        let mut input = input();
        // Distinct source records allow changing only the cross-interface coefficient.
        input.garments[1].pattern["fabric"]["material"]["id"] = json!("second");
        input.garments[1].pattern["fabric"]["material"]["record"]["id"] = json!("second");
        input.interfaces.push(pair(&input, mu));
        let prepared = prepare(&input, &options()).unwrap();
        let r = prepared
            .drape(&json!({}), &body(&skin), &options(), |_| {})
            .unwrap();
        let fixed: Vec<_> = r
            .scene
            .mesh
            .owner
            .iter()
            .map(|&o| [o == 0, true, true])
            .collect();
        let mut x = r.scene.solver.x;
        for (v, &w) in r.scene.weld.iter().enumerate() {
            x[w] = r.scene.start.relaxed[v];
        }
        let mut solver = ftx_drape::Solver::new(r.scene.solver.model, x, &fixed, Vec3::ZERO);
        solver.contact = r.scene.solver.contact;
        solver = solver.with_self_contact(options().contact).unwrap();
        solver.tol = 1e-8;
        for (i, v) in solver.v.iter_mut().enumerate() {
            if r.scene.mesh.owner[i] == 1 {
                v.x = 0.01;
            }
        }
        solver
    };
    let mut a = solve(0.0);
    let mut b = solve(0.8);
    assert_eq!(a.x, b.x);
    assert_eq!(a.v, b.v);
    assert_eq!(a.model.mass, b.model.mass);
    assert_eq!(a.model.membranes, b.model.membranes);
    let start: f64 = a.x.iter().map(|v| v.x).sum();
    for _ in 0..5 {
        assert!(a.step(0.001).unwrap().converged);
        assert!(b.step(0.001).unwrap().converged);
        b.contact
            .as_ref()
            .unwrap()
            .audit_self_contact(&b.x)
            .unwrap();
    }
    let free = a.x.iter().map(|v| v.x).sum::<f64>() - start;
    let drag = b.x.iter().map(|v| v.x).sum::<f64>() - start;
    assert!(free > 0.0 && drag.abs() < free * 0.8, "{free} vs {drag}");
}

#[test]
fn missing_physics_cannot_turn_into_a_successful_frozen_overlay() {
    let mut options = options();
    options.self_contact = None;
    assert!(
        prepare(&input(), &options)
            .err()
            .unwrap()
            .message
            .contains("self-contact")
    );
    for change in [
        (|i: &mut Input| i.garments[1].id = i.garments[0].id.clone()) as fn(&mut Input),
        |i| i.garments[0].pattern["pieces"][0]["placement"] = Value::Null,
        |i| i.garments[0].pattern["fabric"] = json!({"areal_g_m2":200}),
        |i| i.garments[0].pattern["meta"] = json!({"solved":{"elastic_cut_mm":100}}),
        |i| i.garments[0].pattern["attached_mass"] = json!([]),
        |i| {
            i.garments[0].pattern["seams"] =
                json!([{"id":"cross","a":"outer::panel/top","b":"panel/bottom"}])
        },
        |i| i.garments[0].pattern["pieces"][0]["sim"] = json!(false),
        |i| i.schema = "wrong".into(),
    ] {
        let mut i = input();
        change(&mut i);
        assert!(
            prepare(
                &i,
                &DrapeOptions {
                    self_contact: Some(options.contact),
                    ..options
                }
            )
            .is_err()
        );
    }
}

#[test]
fn a_plain_draft_in_an_outfit_is_told_which_fabric_fields_and_what_to_do() {
    let mut i = input();
    let id = i.garments[1].id.clone();
    i.garments[1].pattern["fabric"] =
        json!({"id":"shell","areal_g_m2":380,"bending_Nm":0.00012,"tensile_N_m":10000.0});
    let refusal = prepare(&i, &options()).err().unwrap();
    for word in [id.as_str(), "areal_g_m2", "bending_Nm", "tensile_N_m"] {
        assert!(refusal.message.contains(word), "{}", refusal.message);
    }
    assert!(refusal.repairs[0].contains("--material-bindings"));
}

#[test]
fn coincident_garment_starts_refuse_instead_of_inventing_layer_offsets() {
    let mut input = input();
    input.garments[1].pattern = input.garments[0].pattern.clone();
    let prepared = prepare(&input, &options()).unwrap();
    let skin = skin();
    let mut refusal_state = None;
    let refusal = prepared
        .drape_observed(
            &json!({}),
            &body(&skin),
            &options(),
            |_| {},
            &mut refusal_state,
        )
        .err()
        .expect("coincident starts must refuse");
    assert_eq!(refusal.code, ftx_core::RefusalCode::IntersectingStart);
    let state = refusal_state.expect("the rejected cloth pose must be inspectable");
    assert_eq!((state.phase, state.accepted_steps), ("start", 0));
    let [a, b] = state
        .start_crossing_faces
        .unwrap()
        .map(|i| state.mesh.faces[i]);
    let name = |face: [usize; 3]| state.mesh.instances[state.mesh.owner[face[0]]].as_str();
    assert_eq!([name(a), name(b)], ["inner::panel", "outer::panel"]);
    assert!(
        refusal
            .repairs
            .iter()
            .any(|r| r.contains("inner::panel") && r.contains("outer::panel")),
        "start self-contact refusal must name owning piece instances for library callers: {:?}",
        refusal.repairs
    );
    assert!(
        ftx_core::intersection::indexed_triangle_pair(&state.positions, a, b).is_some(),
        "the exported state must contain the indexed crossing reported by the solver"
    );
}

fn bands() -> Input {
    let mut input = input();
    for (i, g) in input.garments.iter_mut().enumerate() {
        let radius = if i == 0 { 40.0 } else { 44.0 };
        let width = radius * std::f64::consts::PI;
        let mut front = g.pattern["pieces"][0].clone();
        front["id"] = json!("front");
        front["vertices"] = json!({"a":[0,0],"b":[width,0],"c":[width,20],"d":[0,20]});
        front["placement"] =
            json!({"part":"torso","radius_mm":radius,"x0":width/2.0,"theta_deg":0});
        let mut back = front.clone();
        back["id"] = json!("back");
        back["placement"]["theta_deg"] = json!(180);
        g.pattern["pieces"] = json!([front, back]);
        g.pattern["seams"] = json!([
            {"id":"right","a":"front/right","b":"back/left"},
            {"id":"left","a":"back/right","b":"front/left"}
        ]);
    }
    input
}

fn casing_outfit() -> Input {
    let mut input = input();
    for (i, garment) in input.garments.iter_mut().enumerate() {
        let radius = [40.0, 44.0][i];
        let width = std::f64::consts::TAU * radius;
        // The inner rest is shorter than the 30 mm body's circumference; the outer is slack.
        let fraction = [0.7, 1.1][i];
        let piece = &mut garment.pattern["pieces"][0];
        piece["id"] = json!("waistband");
        piece["role"] = json!("waistband");
        piece["vertices"] = json!({"a":[0,0],"b":[width,0],"c":[width,20],"d":[0,20]});
        piece["edges"] = json!([
            {"id":"bottom","from":"a","to":"b"}, {"id":"end_r","from":"b","to":"c"},
            {"id":"top","from":"c","to":"d"}, {"id":"end_l","from":"d","to":"a"}
        ]);
        piece["placement"]["x0"] = json!(width / 2.0);
        piece["placement"]["radius_mm"] = json!(radius);
        piece["sim_scale"] = json!([0.9, 1]);
        garment.pattern["seams"] = json!([
            {"id":"close","a":"waistband/end_r","b":"waistband/end_l","reverse":true}
        ]);
        garment.pattern["meta"] = json!({"style":{"elastic_overlap":10.0},
            "solved":{"elastic_cut_mm":width*fraction+10.0}});
        garment.pattern["fabric"]["material"]["record"]["properties"]["friction_skin"]["value"] =
            json!([0.12, 0.6][i]);
    }
    input.interfaces.push(pair(&input, 0.2));
    input
}

#[test]
fn independent_casings_drive_joint_physics_and_replay_without_merging_grip_or_loads() {
    use ftx_drape::scene::{elastic_casing, elastic_casings};
    let mut input = casing_outfit();
    input.garments[1].pattern["attached_mass"] = attachment(
        0.003,
        json!([{"instance":"waistband","vertex":"b","fraction":1.0}]),
    );
    let before = serde_json::to_vec(&input).unwrap();
    let opts = DrapeOptions {
        spacing: 24.0,
        elastic_hold_steps: 2,
        ..options()
    };
    let prepared = prepare(&input, &opts).unwrap();
    let casings = elastic_casings(prepared.pattern(), opts.elastic_ea).unwrap();
    assert_eq!(casings.len(), 2);
    for (i, casing) in casings.iter().enumerate() {
        let source = ftx_pattern::Pattern::new(input.garments[i].pattern.clone());
        assert_eq!(
            casing.length.to_bits(),
            elastic_casing(&source, opts.elastic_ea)
                .unwrap()
                .length
                .to_bits()
        );
        assert_eq!(
            casing.load_instances,
            [format!("{}::waistband", input.garments[i].id)]
        );
        assert_eq!(
            prepared.pattern().raw()["pieces"][i]["sim_scale"],
            json!([0.9, 1])
        );
    }
    let skin = skin();
    let run = prepared
        .drape(&json!({}), &body(&skin), &opts, |_| {})
        .unwrap();
    assert_eq!(run.scene.elastic_rings.len(), 4);
    assert_eq!(run.scene.elastic_groups.len(), 2);
    assert!(run.report.get("elastic").is_none());
    let rows = run.report["elastics"].as_array().unwrap();
    assert_eq!(rows.len(), 2);
    let windows = run.report["elastic_observation_windows"]
        .as_array()
        .unwrap();
    assert_eq!(windows.len(), 2);
    let continued = prepared
        .drape(
            &json!({}),
            &body(&skin),
            &DrapeOptions {
                max_settle_steps: 4,
                ..opts
            },
            |_| {},
        )
        .unwrap();
    assert!(continued.drape.steps > opts.drape_steps);
    for window in continued.report["elastic_observation_windows"]
        .as_array()
        .unwrap()
    {
        assert_eq!(
            window["window"]["duration_s"],
            continued.drape.steps as f64 * opts.step
        );
        assert_eq!(window["window"]["samples"], continued.drape.steps + 1);
        assert_eq!(
            window["declared_hold"]["first_gravity_step"],
            continued.drape.steps - 1
        );
        assert_eq!(
            window["declared_hold"]["last_gravity_step"],
            continued.drape.steps
        );
        assert_eq!(window["declared_hold"]["duration_s"], 2. * opts.step);
    }
    for (i, group) in run.scene.elastic_groups.iter().enumerate() {
        assert_eq!(windows[i]["instance"], casings[i].instance);
        let hold = &windows[i]["declared_hold"];
        assert_eq!(hold["status"], "available");
        assert_eq!(hold["duration_s"], 2.0 * opts.step);
        assert_eq!(hold["samples"], 3);
        assert_eq!(hold["first_gravity_step"], 2);
        assert_eq!(hold["last_gravity_step"], 3);
        assert_eq!(
            hold["quiet_at_1_mm_s"],
            run.drape.samples[1..]
                .iter()
                .all(|s| s.max_speed_m_s <= 1e-3)
        );
        assert_eq!(
            windows[i]["window"]["duration_s"],
            opts.drape_steps as f64 * opts.step
        );
        assert_eq!(windows[i]["window"]["samples"], opts.drape_steps + 1);
        assert!(
            windows[i]["window"]["signed_vertical_displacement_m"]
                .as_f64()
                .unwrap()
                .is_finite()
        );
        assert_eq!(group.rings.len(), 2);
        for ring in &run.scene.elastic_rings[group.rings.clone()] {
            let length: f64 = run.scene.solver.model.elastics[ring.clone()]
                .iter()
                .map(|s| s.rest)
                .sum();
            assert!((length - casings[i].length).abs() < 1e-12);
        }
        let expected = std::f64::consts::TAU * [40.0, 44.0][i] * 20.0 * 1e-6 * 0.2
            + if i == 1 { 0.003 } else { 0.0 };
        let actual: f64 = group
            .loaded_vertices
            .iter()
            .map(|&v| run.scene.solver.model.mass[v])
            .sum();
        assert!((actual - expected).abs() < 1e-12);
        assert_eq!(rows[i]["friction_mu"], json!([0.12, 0.6][i]));
        assert_eq!(
            rows[i]["weight_n"],
            json!(ftx_core::py::round(expected * 9.81, 3))
        );
        assert_eq!(rows[i]["instance"], casings[i].instance);
        assert_eq!(rows[i]["ea_n"], opts.elastic_ea);
    }
    assert!(run.report["elastics"][0]["tension_n"].as_f64().unwrap() > 0.0);
    assert_eq!(run.report["elastics"][1]["tension_n"], 0.0);
    assert!(
        run.scene.elastic_groups[0]
            .loaded_vertices
            .iter()
            .all(|v| !run.scene.elastic_groups[1].loaded_vertices.contains(v))
    );
    let restored = ftx_pattern::Pattern::new(
        serde_json::from_slice(&serde_json::to_vec(prepared.pattern().raw()).unwrap()).unwrap(),
    );
    let replay = ftx_drape::run::drape(&restored, &json!({}), &body(&skin), &opts, |_| {}).unwrap();
    assert_eq!(run.scene.solver.x, replay.scene.solver.x);
    let ordinary = ftx_drape::run::drape(
        &restored,
        &json!({}),
        &body(&skin),
        &DrapeOptions {
            elastic_hold_steps: 0,
            ..opts
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(
        run.scene.solver.x, ordinary.scene.solver.x,
        "report-only hold selection must not alter the trajectory"
    );
    assert!(
        ordinary.report["elastic_observation_windows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["declared_hold"]["status"] == "not_requested")
    );
    assert_eq!(
        run.report["elastic_observation_windows"],
        replay.report["elastic_observation_windows"]
    );
    let sewing_only = ftx_drape::run::drape(
        &restored,
        &json!({}),
        &body(&skin),
        &DrapeOptions {
            sew_steps: 6,
            drape_steps: 0,
            elastic_hold_steps: 0,
            ..opts
        },
        |_| {},
    )
    .unwrap();
    assert!(
        sewing_only.report["elastic_observation_windows"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["window"]["status"] == "not_simulated")
    );
    assert_eq!(
        run.scene.solver.model.elastics,
        replay.scene.solver.model.elastics
    );
    assert_eq!(run.report["elastics"], replay.report["elastics"]);
    assert_eq!(before, serde_json::to_vec(&input).unwrap());
    let disabled = DrapeOptions {
        elastic_ea: 0.0,
        ..opts
    };
    // The authored .9 scale no longer closes this synthetic fixed-radius band when no elastic
    // restores its cut geometry. Keep that refusal; do not untangle it or bypass contact checks.
    assert_eq!(
        prepared
            .drape(&json!({}), &body(&skin), &disabled, |_| {})
            .err()
            .unwrap()
            .code,
        ftx_core::RefusalCode::IntersectingStart
    );
    let mut cut_geometry = input.clone();
    for garment in &mut cut_geometry.garments {
        garment.pattern["pieces"][0]["sim_scale"] = json!([1, 1]);
    }
    let no_elastic = prepare(&cut_geometry, &disabled)
        .unwrap()
        .drape(&json!({}), &body(&skin), &disabled, |_| {})
        .unwrap();
    assert!(no_elastic.scene.solver.model.elastics.is_empty());
    assert!(no_elastic.scene.elastic_groups.is_empty());
    assert_ne!(run.scene.solver.x, no_elastic.scene.solver.x);
}

#[test]
fn legacy_single_casing_retains_its_physics_and_singular_report() {
    let input = casing_outfit();
    let pattern = ftx_pattern::Pattern::new(input.garments[0].pattern.clone());
    let opts = DrapeOptions {
        spacing: 24.0,
        ..options()
    };
    let skin = skin();
    let legacy = ftx_drape::run::drape(&pattern, &json!({}), &body(&skin), &opts, |_| {}).unwrap();
    assert!(legacy.report["elastic"]["tension_n"].as_f64().unwrap() > 0.0);
    assert!(legacy.report.get("elastics").is_none());
    let c = ftx_drape::scene::elastic_casing(&pattern, opts.elastic_ea).unwrap();
    let mut explicit = pattern.raw().clone();
    explicit["meta"]["solved"] = json!({"elastic_casings":[{
        "instance":c.instance,"relaxed_m":c.length,"load_instances":c.load_instances}]});
    let normalized = ftx_drape::run::drape(
        &ftx_pattern::Pattern::new(explicit),
        &json!({}),
        &body(&skin),
        &opts,
        |_| {},
    )
    .unwrap();
    assert_eq!(legacy.scene.solver.x, normalized.scene.solver.x);
    assert_eq!(
        legacy.scene.solver.model.elastics,
        normalized.scene.solver.model.elastics
    );
    for field in [
        "relaxed_mm",
        "length_mm",
        "rings_mm",
        "stretch_pct",
        "tension_n",
        "grip_n",
        "weight_n",
        "holds",
        "ea_n",
    ] {
        assert_eq!(
            legacy.report["elastic"][field], normalized.report["elastics"][0][field],
            "{field}"
        );
    }
    // The uniform legacy report did not expose this additional field; preserve its wire shape.
    assert!(legacy.report["elastic"].get("friction_mu").is_none());
    assert_eq!(normalized.report["elastics"][0]["friction_mu"], 0.12);
}

#[test]
fn casing_declarations_reject_ambiguous_unknown_duplicate_and_disabled_invalid_sources() {
    use ftx_drape::scene::elastic_casings;
    let prepared = prepare(&casing_outfit(), &options()).unwrap();
    for change in [
        (|v: &mut Value| v["meta"]["solved"]["elastic_cut_mm"] = json!(200)) as fn(&mut Value),
        |v| v["meta"]["solved"]["elastic_casings"][0]["relaxed_m"] = json!(-1),
        |v| v["meta"]["solved"]["elastic_casings"][0]["instance"] = json!("absent"),
        |v| {
            v["meta"]["solved"]["elastic_casings"][0]["load_instances"] =
                json!(["outer::waistband"])
        },
        |v| {
            v["meta"]["solved"]["elastic_casings"][1] =
                v["meta"]["solved"]["elastic_casings"][0].clone()
        },
        |v| v["pieces"][0]["sim"] = json!(false),
    ] {
        let mut raw = prepared.pattern().raw().clone();
        change(&mut raw);
        for ea in [0.0, 15.0] {
            assert!(elastic_casings(&ftx_pattern::Pattern::new(raw.clone()), ea).is_err());
        }
    }
}

#[test]
fn drafted_trousers_keep_their_original_casing_in_a_jacket_outfit() {
    let drafts: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/oracle/pattern/drafts.json"
    ))
    .unwrap();
    let mut input = input();
    for (garment, id) in input
        .garments
        .iter_mut()
        .zip(["zouave_bolero-920", "zouave_trousers-920"])
    {
        let case = drafts["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap();
        garment.pattern = case["input"]["pattern"].clone();
        // An explicit synthetic material only for composition software, not these garments' textiles.
        garment.pattern["fabric"] = json!({"material":sheet()});
    }
    let prepared = prepare(&input, &options()).unwrap();
    let casings = ftx_drape::scene::elastic_casings(prepared.pattern(), 15.0).unwrap();
    assert_eq!(casings.len(), 1);
    assert!(casings[0].instance.starts_with("outer::"));
    assert!(
        casings[0]
            .load_instances
            .iter()
            .all(|i| i.starts_with("outer::"))
    );
    assert_eq!(
        prepared.receipt()["garments"][1]["meta"],
        input.garments[1].pattern["meta"]
    );
}

#[test]
fn outfit_prepare_accepts_bound_drafted_patterns_with_descriptive_fabric_metadata() {
    let drafts: Value = serde_json::from_str(include_str!(
        "../../../tests/fixtures/oracle/pattern/drafts.json"
    ))
    .unwrap();
    let selection: ftx_pattern::material_catalog::Selection =
        serde_json::from_value(sheet()).unwrap();
    let changes = ftx_pattern::material_binding::Changes {
        schema: "ftx-material-bindings/1".into(),
        default: Some(selection),
        ..Default::default()
    };
    let mut outfit = input();
    for (garment, id) in outfit
        .garments
        .iter_mut()
        .zip(["zouave_bolero-920", "zouave_trousers-920"])
    {
        let case = drafts["cases"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["id"] == id)
            .unwrap();
        let bound = changes
            .apply(&ftx_pattern::Pattern::new(case["input"]["pattern"].clone()))
            .unwrap();
        garment.pattern = bound["pattern"].clone();
    }
    // Real drafted patterns bound via `Changes::apply` retain standard descriptive metadata
    // (`id`, `name`, `kind`, `width_mm`, `sim_note`) alongside `material`.
    assert!(outfit.garments[0].pattern["fabric"]["name"].is_string());
    assert!(outfit.garments[0].pattern["fabric"]["kind"].is_string());
    assert!(outfit.garments[0].pattern["fabric"]["width_mm"].is_number());
    assert!(outfit.garments[0].pattern["fabric"]["sim_note"].is_string());
    outfit.garments[1].pattern["fabric"]["notes"] = json!("descriptive garment note");

    let prepared = prepare(&outfit, &options()).unwrap();
    let casings = ftx_drape::scene::elastic_casings(prepared.pattern(), 15.0).unwrap();
    assert_eq!(casings.len(), 1);
    assert!(casings[0].instance.starts_with("outer::"));

    // Legacy physics coefficients, inferred layers, unknown extensions and invalid metadata types
    // must remain refused fail-closed.
    for (key, value) in [
        ("areal_g_m2", json!(380)),
        ("tensile_N_m", json!(10000.0)),
        ("bending_Nm", json!(1.2e-4)),
        ("layers", json!(["shell", "lining"])),
        ("custom_ext", json!(true)),
        ("width_mm", json!(0.0)),
        ("width_mm", json!(-1500.0)),
        ("width_mm", json!("1500")),
        ("name", json!(42)),
        ("kind", json!(false)),
        ("sim_note", json!([])),
        ("notes", json!(99)),
        ("notes", json!({"areal_g_m2": 380})),
        ("id", json!(123)),
        ("role", json!("fill")),
        ("role", json!("loose_fill")),
        ("role", json!("bogus")),
        ("role", json!(123)),
        ("role", json!("laminate")),
    ] {
        let mut bad = outfit.clone();
        bad.garments[0].pattern["fabric"][key] = value.clone();
        assert!(
            prepare(&bad, &options()).is_err(),
            "fabric.{key} = {value} should be refused"
        );
        // Even when every piece explicitly overrides piece.fabric, invalid root fabric.role or
        // metadata must still fail closed rather than being silently dropped.
        let mut override_all = bad;
        for piece in override_all.garments[0].pattern["pieces"]
            .as_array_mut()
            .unwrap()
        {
            piece["fabric"] = json!({"material": sheet()});
        }
        assert!(
            prepare(&override_all, &options()).is_err(),
            "fabric.{key} = {value} should still be refused when every piece overrides piece.fabric"
        );
    }
}

#[test]
fn two_sewn_bands_weld_independently_and_continue_on_the_same_moving_body() {
    let input = bands();
    let opts = DrapeOptions {
        spacing: 24.0,
        ..options()
    };
    let prepared = prepare(&input, &opts).unwrap();
    let skin = skin();
    let mut joint = prepared
        .drape(&json!({}), &body(&skin), &opts, |_| {})
        .unwrap();
    assert!(joint.scene.weld.len() > joint.scene.solver.model.mass.len());
    assert_eq!(prepared.pattern().seams().len(), 4);
    let masses = joint.report["outfit"]["garment_mass_kg"]
        .as_array()
        .unwrap();
    for (mass, radius) in masses.iter().zip([40.0, 44.0]) {
        let expected = std::f64::consts::TAU * radius * 20.0 * 1e-6 * 0.2;
        assert!((mass.as_f64().unwrap() - expected).abs() < 1e-12);
    }
    let before_mass = joint.scene.solver.model.mass.clone();
    let target: Vec<_> = skin
        .vertices
        .iter()
        .map(|v| *v + Vec3::new(0.0, 0.0, 0.00001))
        .collect();
    let motion = ftx_drape::motion::advance_body(
        &mut joint.scene.solver,
        &target,
        0.001,
        Default::default(),
    )
    .unwrap();
    assert!(!motion.samples.is_empty());
    assert_eq!(before_mass, joint.scene.solver.model.mass);
    let contact = joint.scene.solver.contact.as_ref().unwrap();
    assert_eq!(contact.body.vertices, target);
    contact.audit_self_contact(&joint.scene.solver.x).unwrap();
}

#[test]
fn shared_interface_evidence_is_coalesced_but_conflicting_sources_are_not_overwritten() {
    let mut input = input();
    input.garments[1].pattern["fabric"]["material"]["record"]["name"] = json!("Distinct specimen");
    let interface = pair(&input, 0.2);
    input.garments[0].pattern["fabric"]["interfaces"] = json!([interface]);
    input.garments[1].pattern["fabric"]["interfaces"] = json!([interface]);
    input.interfaces.push(interface.clone());
    let prepared = prepare(&input, &options()).unwrap();
    assert_eq!(
        prepared.pattern().raw()["fabric"]["interfaces"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    input.interfaces[0]["friction"]["value"] = json!(0.7);
    assert!(
        prepare(&input, &options())
            .err()
            .unwrap()
            .message
            .contains("conflicting")
    );
    input.interfaces = vec![interface.clone(), interface];
    assert!(
        prepare(&input, &options())
            .err()
            .unwrap()
            .message
            .contains("duplicate")
    );
}

fn attachment(mass: f64, targets: Value) -> Value {
    json!({"schema":"ftx-attached-mass/1","groups":[{
        "extra":{"id":"ornament","mass":{"value":mass,"unit":"kg","source":"test",
            "evidence":"estimate","method":"Synthetic total accessory-group mass",
            "bounds":[mass*0.9,mass*1.1],"conditions":{"purpose":"software regression"}},
            "sources":{"test":{"reference":"test:outfit-mass","accessed_on":"2026-10-21",
                "note":"Synthetic, not a measured accessory or attachment-strength qualification"}},
            "allow_estimates":true},"targets":targets}]})
}

// Two closed sleeves joined end-to-end. The shared seam is one mechanical degree of freedom,
// but each panel and each accessory allocation still has its own authored mass owner.
fn scoped_casing_pattern() -> Value {
    let mut raw = casing_outfit().garments[0].pattern.clone();
    let width = std::f64::consts::TAU * 40.0;
    raw["pieces"][0]
        .as_object_mut()
        .unwrap()
        .remove("sim_scale");
    let mut skirt = raw["pieces"][0].clone();
    skirt["id"] = json!("skirt");
    skirt["vertices"] = json!({"a":[0,-40],"b":[width,-40],"c":[width,0],"d":[0,0]});
    skirt["fabric"] = json!({"material":sheet()});
    skirt["fabric"]["material"]["record"]["properties"]["areal_density"]["value"] = json!(0.8);
    raw["pieces"].as_array_mut().unwrap().push(skirt);
    raw["seams"] = json!([
        {"id":"close_band","a":"waistband/end_r","b":"waistband/end_l","reverse":true},
        {"id":"close_skirt","a":"skirt/end_r","b":"skirt/end_l","reverse":true},
        {"id":"join","a":"waistband/bottom","b":"skirt/top","reverse":true}
    ]);
    raw["meta"] = json!({"solved":{"elastic_casings":[{
        "instance":"waistband","relaxed_m":width*0.99/1000.0,
        "load_instances":["waistband"]
    }]}});
    raw["attached_mass"] = attachment(
        0.003,
        json!([
            {"instance":"waistband","vertex":"a","fraction":0.25},
            {"instance":"skirt","vertex":"d","fraction":0.75}
        ]),
    );
    raw
}

#[test]
fn casing_load_scope_does_not_borrow_mass_across_a_welded_seam() {
    let raw = scoped_casing_pattern();
    let pattern = ftx_pattern::Pattern::new(raw);
    let skin = skin();
    let run = ftx_drape::run::drape(
        &pattern,
        &json!({}),
        &body(&skin),
        &DrapeOptions {
            self_contact: None,
            spacing: 12.0,
            ..options()
        },
        |_| {},
    )
    .unwrap();
    let targets = &run
        .scene
        .solver
        .model
        .attached_mass_report()
        .unwrap()
        .unwrap()
        .groups[0]
        .targets;
    assert_eq!(
        targets[0].solver_vertex, targets[1].solver_vertex,
        "fixture must put independently owned accessories on one welded vertex"
    );
    let expected = std::f64::consts::TAU * 40.0 * 20.0 * 1e-6 * 0.2 + 0.003 * 0.25;
    assert_eq!(
        run.report["elastics"][0]["weight_n"],
        json!(ftx_core::py::round(expected * 9.81, 3))
    );
    let group = &run.scene.elastic_groups[0];
    assert!((group.loaded_mass_kg - expected).abs() < 1e-14);
    assert!((group.loaded_attached_mass_kg - 0.003 * 0.25).abs() < 1e-14);
    let borrowed: f64 = group
        .loaded_vertices
        .iter()
        .map(|&v| run.scene.solver.model.mass[v])
        .sum();
    assert!(
        borrowed > 2.0 * expected,
        "fixture must expose the original overcount"
    );
    assert_eq!(
        run.report["elastics"][0]["load_mass"]["inertial_kg"],
        group.loaded_mass_kg
    );
    assert_eq!(
        run.report["elastics"][0]["load_mass"]["attached_kg"],
        group.loaded_attached_mass_kg
    );
}

#[test]
fn source_scopes_partition_shared_seam_mass_without_changing_the_dynamics() {
    let mut raw = scoped_casing_pattern();
    let width = std::f64::consts::TAU * 40.0;
    raw["meta"]["solved"]["elastic_casings"]
        .as_array_mut()
        .unwrap()
        .push(json!({
            "instance":"skirt", "relaxed_m":width*0.99/1000.0, "load_instances":["skirt"]
        }));
    let skin = skin();
    let opts = DrapeOptions {
        self_contact: None,
        spacing: 12.0,
        ..options()
    };
    let solve = |raw| {
        ftx_drape::run::drape(
            &ftx_pattern::Pattern::new(raw),
            &json!({}),
            &body(&skin),
            &opts,
            |_| {},
        )
        .unwrap()
    };
    let partitioned = solve(raw.clone());
    let groups = &partitioned.scene.elastic_groups;
    assert!(
        groups[0]
            .loaded_vertices
            .iter()
            .any(|v| groups[1].loaded_vertices.contains(v))
    );
    let expectations = [width * 20e-6 * 0.2 + 0.00075, width * 40e-6 * 0.8 + 0.00225];
    for (group, expected) in groups.iter().zip(expectations) {
        assert!((group.loaded_mass_kg - expected).abs() < 1e-14);
    }
    let accounted: f64 = groups.iter().map(|g| g.loaded_mass_kg).sum();
    let model_mass: f64 = partitioned.scene.solver.model.mass.iter().sum();
    assert!((accounted - model_mass).abs() < 1e-14);
    for entry in raw["meta"]["solved"]["elastic_casings"]
        .as_array_mut()
        .unwrap()
    {
        entry["load_instances"] = json!(["waistband", "skirt"]);
    }
    let whole = solve(raw);
    // Load domains qualify an ideal-ring comparison; they do not infer load transfer or edit forces.
    assert_eq!(partitioned.scene.solver.x, whole.scene.solver.x);
    assert_eq!(partitioned.scene.solver.v, whole.scene.solver.v);
    assert_eq!(
        partitioned.scene.solver.model.mass,
        whole.scene.solver.model.mass
    );
    assert_eq!(partitioned.fold.frames, whole.fold.frames);
    for group in &whole.scene.elastic_groups {
        assert_eq!(group.loaded_mass_kg, model_mass);
    }
}

#[test]
fn casing_source_mass_survives_refinement_and_excludes_neighbor_density_changes() {
    let raw = scoped_casing_pattern();
    let skin = skin();
    let solve = |raw, spacing| {
        ftx_drape::run::drape(
            &ftx_pattern::Pattern::new(raw),
            &json!({}),
            &body(&skin),
            &DrapeOptions {
                self_contact: None,
                spacing,
                ..options()
            },
            |_| {},
        )
        .unwrap()
    };
    let coarse = solve(raw.clone(), 24.0);
    let fine = solve(raw.clone(), 12.0);
    assert_ne!(
        coarse.scene.solver.model.mass.len(),
        fine.scene.solver.model.mass.len()
    );
    assert!(
        (coarse.scene.elastic_groups[0].loaded_mass_kg
            - fine.scene.elastic_groups[0].loaded_mass_kg)
            .abs()
            < 1e-14
    );
    let mut heavier = raw;
    heavier["pieces"][1]["fabric"]["material"]["record"]["properties"]["areal_density"]["value"] =
        json!(8.0);
    let heavy = solve(heavier, 12.0);
    assert_eq!(
        heavy.scene.elastic_groups[0].loaded_mass_kg,
        fine.scene.elastic_groups[0].loaded_mass_kg
    );
    assert!(
        heavy.scene.solver.model.mass.iter().sum::<f64>()
            > fine.scene.solver.model.mass.iter().sum::<f64>()
    );
}

#[test]
fn explicit_casing_loads_cannot_silently_omit_an_inactive_instance() {
    let mut raw = scoped_casing_pattern();
    raw["meta"]["solved"]["elastic_casings"][0]["load_instances"] = json!(["waistband", "skirt"]);
    for mutate in [
        (|v: &mut Value| v["pieces"][1]["sim"] = json!(false)) as fn(&mut Value),
        |v| {
            v["pieces"][1].as_object_mut().unwrap().remove("placement");
        },
    ] {
        let mut invalid = raw.clone();
        mutate(&mut invalid);
        for ea in [0.0, 15.0] {
            let error =
                ftx_drape::scene::elastic_casings(&ftx_pattern::Pattern::new(invalid.clone()), ea)
                    .unwrap_err();
            assert!(error.message.contains("active placed"), "{error}");
        }
    }
}

#[test]
fn accessory_evidence_and_mirrored_folded_targets_survive_namespacing_exactly() {
    let mut input = input();
    for (i, g) in input.garments.iter_mut().enumerate() {
        g.pattern["pieces"][0]["cut"]["qty"] = json!(2);
        let mut folded = g.pattern["pieces"][0].clone();
        folded["id"] = json!("fold");
        folded["cut"] = json!({"qty":1,"on_fold":"left"});
        g.pattern["pieces"].as_array_mut().unwrap().push(folded);
        g.pattern["attached_mass"] = attachment(
            0.003 * (i + 1) as f64,
            json!([{"instance":"panel.R","vertex":"b","fraction":0.25},
                {"instance":"panel.L","vertex":"b","fraction":0.25},
                {"instance":"fold","vertex":"b.L","fraction":0.5}]),
        );
    }
    let original = serde_json::to_vec(&input).unwrap();
    let prepared = prepare(&input, &options()).unwrap();
    for (i, g) in input.garments.iter().enumerate() {
        let raw = &g.pattern["attached_mass"];
        let mut expected = raw["groups"][0].clone();
        let id = format!("{}::ornament", g.id);
        expected["extra"]["id"] = json!(id);
        for target in expected["targets"].as_array_mut().unwrap() {
            target["instance"] = json!(format!(
                "{}::{}",
                g.id,
                target["instance"].as_str().unwrap()
            ));
        }
        assert_eq!(
            prepared.pattern().raw()["attached_mass"]["groups"][i],
            expected
        );
        let mapping = &prepared.receipt()["garments"][i]["attached_mass"];
        assert_eq!(mapping["groups"]["ornament"], id);
        assert_eq!(
            mapping["source_input_sha256"],
            ftx_core::receipt::sha256_hex(&serde_json::to_vec(raw).unwrap())
        );
    }
    assert_eq!(original, serde_json::to_vec(&input).unwrap());
}

#[test]
fn joint_sewn_accessories_change_inertia_once_and_survive_motion() {
    let mut input = bands();
    let opts = DrapeOptions {
        spacing: 24.0,
        ..options()
    };
    let skin = skin();
    let plain = prepare(&input, &opts)
        .unwrap()
        .drape(&json!({}), &body(&skin), &opts, |_| {})
        .unwrap();
    for (g, mass) in input.garments.iter_mut().zip([0.003, 0.002]) {
        g.pattern["attached_mass"] = attachment(
            mass,
            json!([{"instance":"front","vertex":"b","fraction":0.25},
                {"instance":"back","vertex":"a","fraction":0.75}]),
        );
    }
    let prepared = prepare(&input, &opts).unwrap();
    let mut loaded = prepared
        .drape(&json!({}), &body(&skin), &opts, |_| {})
        .unwrap();
    assert_eq!(plain.scene.mesh.faces, loaded.scene.mesh.faces);
    assert_eq!(plain.scene.mesh.verts2d, loaded.scene.mesh.verts2d);
    assert_eq!(plain.scene.weld, loaded.scene.weld);
    assert_eq!(plain.scene.start.relaxed, loaded.scene.start.relaxed);
    assert_eq!(
        plain.scene.solver.model.membranes,
        loaded.scene.solver.model.membranes
    );
    assert_eq!(plain.report["mass_kg"], loaded.report["mass_kg"]); // sheet-only legacy metric
    assert_ne!(plain.scene.solver.x, loaded.scene.solver.x);
    let report = loaded
        .scene
        .solver
        .model
        .attached_mass_report()
        .unwrap()
        .unwrap();
    assert!((report.attached_mass_kg - 0.005).abs() < 1e-15);
    assert!(report.mass_balance_residual_kg.abs() < 1e-15);
    let mut added = vec![0.0; loaded.scene.solver.model.mass.len()];
    for (i, (group, mass)) in report.groups.iter().zip([0.003, 0.002]).enumerate() {
        assert_eq!(group.id, format!("{}::ornament", input.garments[i].id));
        assert_eq!(
            group.targets[0].solver_vertex,
            group.targets[1].solver_vertex
        );
        assert_ne!(group.targets[0].mesh_vertex, group.targets[1].mesh_vertex);
        added[group.targets[0].solver_vertex] += mass; // ONE group, not mass per target
        assert_eq!(loaded.report["outfit"]["garment_attached_mass_kg"][i], mass);
        let inertial = loaded.report["outfit"]["garment_mass_kg"][i]
            .as_f64()
            .unwrap();
        let cloth = plain.report["outfit"]["garment_mass_kg"][i]
            .as_f64()
            .unwrap();
        assert!((inertial - cloth - mass).abs() < 1e-15);
    }
    assert_ne!(
        report.groups[0].targets[0].solver_vertex,
        report.groups[1].targets[0].solver_vertex
    );
    for ((&base, &with), &extra) in plain
        .scene
        .solver
        .model
        .mass
        .iter()
        .zip(&loaded.scene.solver.model.mass)
        .zip(&added)
    {
        assert!((with - base - extra).abs() < 1e-15);
    }
    let before = serde_json::to_value(report).unwrap();
    let mass = loaded.scene.solver.model.mass.clone();
    let target: Vec<_> = skin
        .vertices
        .iter()
        .map(|p| *p + Vec3::new(0., 0., 0.00001))
        .collect();
    ftx_drape::motion::advance_body(&mut loaded.scene.solver, &target, 0.001, Default::default())
        .unwrap();
    assert_eq!(mass, loaded.scene.solver.model.mass);
    assert_eq!(
        before,
        serde_json::to_value(
            loaded
                .scene
                .solver
                .model
                .attached_mass_report()
                .unwrap()
                .unwrap()
        )
        .unwrap()
    );
    loaded
        .scene
        .solver
        .contact
        .as_ref()
        .unwrap()
        .audit_self_contact(&loaded.scene.solver.x)
        .unwrap();
}

#[test]
fn invalid_or_inactive_accessories_refuse_before_simulation_instead_of_disappearing() {
    let mut good = input();
    good.garments[0].pattern["attached_mass"] = attachment(
        0.003,
        json!([{"instance":"panel","vertex":"b","fraction":1}]),
    );
    for change in [
        (|p: &mut Value| p["attached_mass"]["groups"][0]["extra"]["allow_estimates"] = json!(false))
            as fn(&mut Value),
        |p| p["attached_mass"]["groups"][0]["extra"]["mass"] = Value::Null,
        |p| p["attached_mass"]["groups"][0]["targets"][0]["fraction"] = json!(0.5),
        |p| p["attached_mass"]["groups"][0]["targets"][0]["instance"] = json!("outer::panel"),
        |p| p["attached_mass"]["groups"][0]["targets"][0]["vertex"] = json!("absent"),
        |p| p["attached_mass"]["groups"][0]["extra"]["mass"]["source"] = json!("absent"),
        |p| {
            let mut other = p["pieces"][0].clone();
            other["id"] = json!("active");
            p["pieces"].as_array_mut().unwrap().push(other);
            p["pieces"][0]["sim"] = json!(false);
        },
    ] {
        let mut bad = good.clone();
        change(&mut bad.garments[0].pattern);
        assert!(prepare(&bad, &options()).is_err());
    }
    assert!(prepare(&good, &options()).is_ok());
}

#[test]
fn attachment_limits_are_outfit_wide_and_empty_groups_leave_physics_unchanged() {
    let mut input = input();
    let baseline = prepare(&input, &options()).unwrap();
    input.garments[0].pattern["attached_mass"] =
        json!({"schema":"ftx-attached-mass/1","groups":[]});
    assert_eq!(
        baseline.pattern().raw(),
        prepare(&input, &options()).unwrap().pattern().raw()
    );
    for garment in &mut input.garments {
        let mut attached = attachment(
            0.003,
            json!([{"instance":"panel","vertex":"a","fraction":1}]),
        );
        let first = attached["groups"][0].clone();
        attached["groups"] = Value::Array(
            (0..513)
                .map(|i| {
                    let mut group = first.clone();
                    group["extra"]["id"] = json!(format!("weight-{i}"));
                    group
                })
                .collect(),
        );
        garment.pattern["attached_mass"] = attached;
    }
    assert!(
        prepare(&input, &options())
            .err()
            .unwrap()
            .message
            .contains("1024 groups")
    );
}

/// A drape that refuses after its first step hands back the cloth as it last was; one that refuses
/// before any step hands back nothing; and the refusal is the same with or without an observer.
#[test]
fn a_refused_phase_leaves_the_last_accepted_state_to_look_at() {
    use ftx_core::RefusalCode;
    use ftx_drape::run::{drape, drape_observed};
    use ftx_drape::stepping::SubdivisionOptions;

    let skin = skin();
    let pattern = ftx_pattern::Pattern::new(panel(40.0));
    // Six trials are the fewest the three sewing and three gravity steps may ask for, so the budget runs
    // out no later than the first settling step.
    let opts = DrapeOptions {
        max_settle_steps: 4,
        time_subdivision: Some(SubdivisionOptions {
            max_trials: 6,
            ..SubdivisionOptions::default()
        }),
        ..options()
    };
    let mut refused = None;
    let refusal = drape_observed(
        &pattern,
        &json!({}),
        &body(&skin),
        &opts,
        |_| {},
        &mut refused,
    )
    .err()
    .expect("the trial budget cannot cover a settling step");
    assert_eq!(
        refusal.code,
        RefusalCode::BudgetExceeded,
        "{}",
        refusal.message
    );
    let state = refused.expect("a refusal after the first step keeps the last accepted state");
    assert!(["sew", "drape", "settle"].contains(&state.phase));
    assert!(state.accepted_steps < 4);
    assert_eq!(state.positions.len(), state.mesh.verts2d.len());
    assert!(state.positions.iter().all(|p| p.is_finite()));
    // The cloth is where the solver left it: round the body, not back on the flat pattern.
    assert!(state.positions.iter().all(|p| p.x.hypot(p.y) > 0.03));

    let plain = drape(&pattern, &json!({}), &body(&skin), &opts, |_| {})
        .err()
        .expect("the same run refuses without an observer");
    assert_eq!(
        (plain.code, &plain.message),
        (refusal.code, &refusal.message)
    );

    // A pattern with nothing to place refuses before any step: there is no state to show.
    let mut unplaced = panel(40.0);
    unplaced["pieces"][0]
        .as_object_mut()
        .unwrap()
        .remove("placement");
    unplaced["pieces"][0]["sim"] = json!(false);
    let mut nothing = Some(state);
    assert!(
        drape_observed(
            &ftx_pattern::Pattern::new(unplaced),
            &json!({}),
            &body(&skin),
            &opts,
            |_| {},
            &mut nothing
        )
        .is_err()
    );
    assert!(nothing.is_none());
}

/// A crossing in the accepted proxy start must be found before the sewing/draping schedule runs.
/// The full display body can retain fingers and feet omitted from that proxy.
#[test]
fn a_display_crossing_recovers_the_latest_clear_relaxation_checkpoint() {
    use ftx_drape::NearestTree;
    use ftx_drape::animation::{FOLD_FRAMES, ReplayContact, ZIP_FRAMES};
    use ftx_drape::run::drape;
    use ftx_drape::start::{RELAX_CLEARANCE, RELAX_PUSH_OUT_ITERS, relax};

    let skin = skin();
    let pattern = ftx_pattern::Pattern::new(panel(40.0));
    // A short zero-gravity schedule isolates start admission from later garment motion.
    let opts = DrapeOptions {
        sew_steps: 6,
        drape_steps: 0,
        step: 1e-7,
        ..options()
    };
    let clear = drape(&pattern, &json!({}), &body(&skin), &opts, |_| {}).unwrap();
    let original = clear.scene.start.relax_iterations;
    assert_eq!(original, ftx_drape::start::RELAX_ITERS);
    assert_eq!(clear.scene.start_backtracked_from, None);
    let first_physical = FOLD_FRAMES + ZIP_FRAMES - 1;
    let initial = &clear.fold.frames[first_physical];
    assert_eq!(initial, &clear.scene.start.relaxed);
    let tree = NearestTree::new(skin.vertices.clone(), skin.triangles.clone()).unwrap();
    let early = relax(
        &clear.scene.mesh,
        &clear.scene.start.presewn,
        &clear.scene.start.groups,
        &tree,
        RELAX_PUSH_OUT_ITERS,
        RELAX_CLEARANCE,
        &clear.scene.start.gather_weights,
    );
    let earlier_surface = NearestTree::new(early.clone(), clear.scene.mesh.faces.clone()).unwrap();
    // Place a small displayed protrusion through a final face, entirely inside a ball that does
    // not touch the earlier cloth surface. This is a real triangle crossing, not a mocked audit.
    let (face, middle, separation) = clear
        .scene
        .mesh
        .faces
        .iter()
        .map(|face| {
            let middle = (initial[face[0]] + initial[face[1]] + initial[face[2]]) / 3.0;
            (*face, middle, earlier_surface.nearest(middle).distance)
        })
        .max_by(|a, b| a.2.total_cmp(&b.2))
        .unwrap();
    assert!(
        separation > 1e-6,
        "distinct relaxation surfaces: {separation}"
    );
    let edge = initial[face[1]] - initial[face[0]];
    let normal = edge.cross(initial[face[2]] - initial[face[0]]);
    let radius = separation * 0.25;
    let tangent = edge * (radius / edge.norm());
    let normal = normal * (radius / normal.norm());
    let mut vertices = skin.vertices.clone();
    let mut triangles = skin.triangles.clone();
    let n = vertices.len();
    vertices.extend([
        middle - normal,
        middle + normal + tangent,
        middle + normal - tangent,
    ]);
    triangles.push([n, n + 1, n + 2]);
    let with_protrusion = DrapeBody {
        frames: &Form,
        collision: (&skin.vertices, &skin.triangles),
        display: (&vertices, &triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    let mut audit = ReplayContact::new(&vertices, &triangles).unwrap();
    audit
        .check(&early, &clear.scene.mesh.faces, first_physical)
        .expect("the earlier checkpoint clears the displayed protrusion");
    assert!(
        audit
            .check(initial, &clear.scene.mesh.faces, first_physical)
            .is_err()
    );

    let mut expected = None;
    let mut positions = clear.scene.start.presewn.clone();
    for iterations in (RELAX_PUSH_OUT_ITERS..original).step_by(RELAX_PUSH_OUT_ITERS) {
        positions = relax(
            &clear.scene.mesh,
            &positions,
            &clear.scene.start.groups,
            &tree,
            RELAX_PUSH_OUT_ITERS,
            RELAX_CLEARANCE,
            &clear.scene.start.gather_weights,
        );
        if audit
            .check(&positions, &clear.scene.mesh.faces, first_physical)
            .is_ok()
        {
            expected = Some((iterations, positions.clone()));
        }
    }
    let (iterations, positions) = expected.expect("at least the first checkpoint is clear");
    let recovered = drape(&pattern, &json!({}), &with_protrusion, &opts, |_| {})
        .expect("display-only crossing must try existing earlier relaxation checkpoints");
    assert_eq!(recovered.scene.start_backtracked_from, Some(original));
    assert_eq!(recovered.scene.start.relax_iterations, iterations);
    assert_eq!(recovered.fold.frames[first_physical], positions);
    assert_eq!(recovered.scene.mesh.verts2d, clear.scene.mesh.verts2d);
    assert_eq!(recovered.scene.mesh.faces, clear.scene.mesh.faces);
    assert_eq!(recovered.scene.weld, clear.scene.weld);
    assert_eq!(
        recovered.scene.solver.model.rest,
        clear.scene.solver.model.rest
    );
    assert_eq!(
        recovered.scene.solver.model.mass,
        clear.scene.solver.model.mass
    );
    assert_eq!(
        recovered.report["start_repair"]["rejected_relax_iters"],
        original
    );
    assert_eq!(
        recovered.report["start_repair"]["accepted_relax_iters"],
        iterations
    );
    for (index, frame) in recovered
        .fold
        .frames
        .iter()
        .enumerate()
        .skip(first_physical)
    {
        audit
            .check(frame, &recovered.scene.mesh.faces, index)
            .unwrap();
    }

    // The body-only path does not opt into displayed-surface admission or change its start.
    let body_only = drape(
        &pattern,
        &json!({}),
        &with_protrusion,
        &DrapeOptions {
            self_contact: None,
            ..opts
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(body_only.scene.start_backtracked_from, None);
    assert_eq!(body_only.scene.start.relax_iterations, original);
    assert_eq!(body_only.fold.frames[first_physical], *initial);
}

#[test]
fn an_initial_display_crossing_refuses_before_sewing_and_returns_the_exact_start() {
    use ftx_core::RefusalCode;
    use ftx_drape::animation::{FOLD_FRAMES, ZIP_FRAMES};
    use ftx_drape::run::{drape, drape_observed};

    let skin = skin();
    let pattern = ftx_pattern::Pattern::new(panel(40.0));
    let opts = options();
    // The ordinary run establishes the actual welded, relaxed start, without a second placement model.
    let clear = drape(&pattern, &json!({}), &body(&skin), &opts, |_| {}).unwrap();
    let first_physical = FOLD_FRAMES + ZIP_FRAMES - 1;
    let initial = &clear.fold.frames[first_physical];
    let middle = initial.iter().fold(Vec3::ZERO, |sum, p| sum + *p) * (1.0 / initial.len() as f64);
    let outward = Vec3::new(middle.x, middle.y, 0.0) * (1.0 / middle.x.hypot(middle.y));
    // The same wearer with a thin "finger" through that spot, drawn but not collided with.
    let mut vertices = skin.vertices.clone();
    let mut triangles = skin.triangles.clone();
    let n = vertices.len();
    vertices.extend([
        middle - outward * 0.012,
        middle + outward * 0.012 + Vec3::new(0.0, 0.0, 0.0015),
        middle + outward * 0.012 - Vec3::new(0.0, 0.0, 0.0015),
    ]);
    triangles.push([n, n + 1, n + 2]);
    let with_finger = DrapeBody {
        frames: &Form,
        collision: (&skin.vertices, &skin.triangles),
        display: (&vertices, &triangles),
        arm_deg: 35.,
        arm_pose: None,
    };

    let mut progress = Vec::new();
    let mut refused = None;
    let refusal = drape_observed(
        &pattern,
        &json!({}),
        &with_finger,
        &opts,
        |line| progress.push(line.to_string()),
        &mut refused,
    )
    .err()
    .expect("cloth through the displayed finger must refuse");
    assert_eq!(
        refusal.code,
        RefusalCode::IntersectingTrajectory,
        "{}",
        refusal.message
    );
    assert!(
        !progress.iter().any(|line| {
            line.starts_with("sew:") || line.starts_with("drape:") || line.starts_with("settling:")
        }),
        "a known invalid start must not run the physical schedule: {progress:?}"
    );
    let state = refused.expect("the crossing frame is handed back");
    assert_eq!(state.phase, "sew");
    assert_eq!(state.accepted_steps, 0);
    assert_eq!(state.positions.len(), state.mesh.verts2d.len());
    assert_eq!(state.positions, *initial);
    assert_eq!(state.mesh.faces, clear.scene.mesh.faces);
    assert_eq!(state.mesh.instances, clear.scene.mesh.instances);
    assert_eq!(state.start_fallback, None);
    assert_eq!(state.start_unrelaxed_p95, None);
    assert!(
        refusal
            .message
            .contains(&format!("physical frame {first_physical}:")),
        "{}",
        refusal.message
    );
    let plain = drape(&pattern, &json!({}), &with_finger, &opts, |_| {})
        .err()
        .expect("the start also refuses without an observer");
    assert_eq!((plain.code, plain.message), (refusal.code, refusal.message));
}

#[test]
fn a_later_display_crossing_still_returns_the_recorded_frame() {
    use ftx_core::RefusalCode;
    use ftx_drape::animation::{FOLD_FRAMES, ReplayContact, ZIP_FRAMES};
    use ftx_drape::run::{drape, drape_observed};

    let skin = skin();
    let pattern = ftx_pattern::Pattern::new(panel(40.0));
    let opts = options();
    let clear = drape(&pattern, &json!({}), &body(&skin), &opts, |_| {}).unwrap();
    let first_sewn = FOLD_FRAMES + ZIP_FRAMES;
    let initial = &clear.fold.frames[first_sewn - 1];
    let final_frame = clear.fold.frames.last().unwrap();
    let floor = |points: &[Vec3]| points.iter().map(|p| p.z).fold(f64::INFINITY, f64::min);
    let (initial_floor, final_floor) = (floor(initial), floor(final_frame));
    assert!(initial_floor - final_floor > 1e-6);
    // A thin displayed surface lies wholly below the initial cloth, but its lower edge falls through
    // that surface during gravity. Checking only the start would incorrectly accept this run.
    let mut middle =
        initial.iter().fold(Vec3::ZERO, |sum, p| sum + *p) * (1.0 / initial.len() as f64);
    middle.z = (initial_floor + final_floor) / 2.0;
    let half_height = (initial_floor - final_floor) / 8.0;
    let outward = Vec3::new(middle.x, middle.y, 0.0) * (1.0 / middle.x.hypot(middle.y));
    let mut vertices = skin.vertices.clone();
    let mut triangles = skin.triangles.clone();
    let n = vertices.len();
    vertices.extend([
        middle - outward * 0.012,
        middle + outward * 0.012 + Vec3::new(0.0, 0.0, half_height),
        middle + outward * 0.012 - Vec3::new(0.0, 0.0, half_height),
    ]);
    triangles.push([n, n + 1, n + 2]);
    let mut check = ReplayContact::new(&vertices, &triangles).unwrap();
    check
        .check(initial, &clear.scene.mesh.faces, first_sewn - 1)
        .expect("the unchanged start is clear of the later obstruction");
    let expected = clear
        .fold
        .frames
        .iter()
        .enumerate()
        .skip(first_sewn)
        .find_map(|(index, positions)| {
            check
                .check(positions, &clear.scene.mesh.faces, index)
                .err()
                .map(|refusal| (index, positions, refusal))
        })
        .expect("a later physical frame crosses the displayed obstruction");
    let with_obstruction = DrapeBody {
        frames: &Form,
        collision: (&skin.vertices, &skin.triangles),
        display: (&vertices, &triangles),
        arm_deg: 35.,
        arm_pose: None,
    };
    let mut progress = Vec::new();
    let mut refused = None;
    let refusal = drape_observed(
        &pattern,
        &json!({}),
        &with_obstruction,
        &opts,
        |line| progress.push(line.to_string()),
        &mut refused,
    )
    .err()
    .expect("the complete physical trajectory remains audited");
    assert_eq!(refusal.code, RefusalCode::IntersectingTrajectory);
    assert_eq!(refusal.message, expected.2.message);
    // Display audit runs per accepted step inside `run_phase_audited`, so the run completes `sew:`
    // and aborts mid-drape before emitting a completed `drape:` summary.
    assert!(progress.iter().any(|line| line.starts_with("sew:")));
    assert!(!progress.iter().any(|line| line.starts_with("drape:")));
    let state = refused.expect("the later crossing frame is retained");
    assert_eq!(state.phase, "drape");
    assert_eq!(
        state.accepted_steps,
        expected.0 + 1 - first_sewn - opts.sew_steps
    );
    assert_eq!(state.positions, *expected.1);
}

/// A garment's applied piece left out of the simulation (`sim: false`, such as a trouser stripe) is not meshed in a
/// standalone drape, so its legacy waistband casing carries no load on it; composed into an outfit, the casing must
/// still compose and load only the meshed instances.
#[test]
fn legacy_casing_beside_an_unsimulated_piece_loads_only_meshed_instances() {
    use ftx_drape::scene::elastic_casings;
    let mut input = casing_outfit();
    let pieces = input.garments[1].pattern["pieces"].as_array_mut().unwrap();
    let mut stripe = pieces[0].clone();
    stripe["id"] = json!("stripe");
    stripe["sim"] = json!(false);
    let object = stripe.as_object_mut().unwrap();
    object.remove("placement");
    object.remove("role");
    pieces.push(stripe);
    let prepared = prepare(&input, &options()).unwrap();
    let casings = elastic_casings(prepared.pattern(), options().elastic_ea).unwrap();
    assert_eq!(casings.len(), 2);
    assert_eq!(casings[1].load_instances, ["outer::waistband"]);
}

/// A layered request lists its garments from the innermost out. The coincident starts that refuse unlayered are
/// lifted apart (the outer garment's torso panel radially outside the inner one's cloth), admitted and recorded; the
/// composed pieces carry their layer, and a source piece may not claim one.
#[test]
fn layered_garment_starts_are_lifted_apart_in_their_declared_order() {
    let mut input = input();
    input.garments[1].pattern = input.garments[0].pattern.clone();
    let unlayered = prepare(&input, &options()).unwrap();
    assert!(
        unlayered.pattern().raw()["pieces"]
            .as_array()
            .unwrap()
            .iter()
            .all(|p| p.get("outfit_layer").is_none()),
        "an unlayered request marks no layers"
    );
    input.layered = true;
    let prepared = prepare(&input, &options()).unwrap();
    let raw = prepared.pattern().raw();
    assert_eq!(raw["pieces"][0]["outfit_layer"], 0);
    assert_eq!(raw["pieces"][1]["outfit_layer"], 1);
    let skin = skin();
    let run = prepared
        .drape(&json!({}), &body(&skin), &options(), |_| {})
        .unwrap();
    assert_eq!(
        run.report["start_layer_repair"]["basis"],
        "declared_outfit_layer_separation"
    );
    assert!(
        run.report["flags"]
            .as_array()
            .unwrap()
            .iter()
            .any(|f| f.as_str().is_some_and(|f| f.contains("declared layers")))
    );
    run.scene
        .solver
        .contact
        .as_ref()
        .unwrap()
        .audit_self_contact(&run.scene.solver.x)
        .unwrap();
    let mut claimed = input.clone();
    claimed.garments[0].pattern["pieces"][0]["outfit_layer"] = json!(3);
    assert!(prepare(&claimed, &options()).is_err());
}
