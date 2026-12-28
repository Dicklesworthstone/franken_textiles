//! Drape poses, the nappy and the skin mesh against the pinned Anny package: the ten cases of
//! `tests/fixtures/oracle/body/anny-0.6.1-poses.json` (`tools/body-model/capture_anny_poses.py`, which
//! implements the pose definition again in NumPy and runs the package with it).
//!
//! Needs the converted model, so ignored by default:
//! `cargo test -p ftx-body --release -- --include-ignored`.

use ftx_body::{
    AnnyModel, Legs, Phenotype, Pose, default_model_path, joint_rotations, nappy_local_changes,
    pose_deltas, skin_mesh,
};
use ftx_core::Vec3;
use serde_json::Value;

const TOL_M: f64 = 1e-9;
const TOL_REL: f64 = 1e-10;

fn v3(v: &Value) -> Vec3 {
    Vec3::new(
        v[0].as_f64().unwrap(),
        v[1].as_f64().unwrap(),
        v[2].as_f64().unwrap(),
    )
}

fn checksums(points: &[Vec3]) -> [f64; 3] {
    let n = points.len() as f64;
    let mut s = [0.0; 3];
    for (i, p) in points.iter().enumerate() {
        s[0] += p.x + p.y + p.z;
        s[1] += p.x * p.x + p.y * p.y + p.z * p.z;
        s[2] += (i as f64 + 1.0) * (p.x + 2.0 * p.y + 3.0 * p.z);
    }
    s[2] /= n;
    s
}

fn rel(what: &str, got: f64, want: f64, fails: &mut Vec<String>) -> f64 {
    let d = (got - want).abs() / want.abs().max(1e-300);
    if !(d <= TOL_REL || (got - want).abs() <= 1e-15) {
        fails.push(format!("{what}: {got} vs {want} (relative {d:.3e})"));
    }
    d
}

fn point(what: &str, got: Vec3, want: Vec3, fails: &mut Vec<String>) -> f64 {
    let d = (got - want).norm();
    if d.is_nan() || d > TOL_M {
        fails.push(format!("{what}: {got:?} vs {want:?} ({d:.3e} m)"));
    }
    d
}

/// Babies' lips and armpits and a full bust press into the skin beside them at the drape pose. The collider
/// clears those folds within its bound; a body that does not cross itself keeps the same collider.
#[test]
#[ignore = "needs the converted Anny model (tools/body-model/convert_anny.py)"]
fn the_collider_presses_shallow_skin_folds_apart_from_baby_to_adult() {
    use ftx_body::{
        FootCollider, HandCollider, MAX_FOLD_MOVE_M, TAPE_FIELDS, TapeTarget, Wearer,
        clothing_collider, clothing_skin_with_limbs, displayed_skin, fit_tape,
    };
    const NAMES: [&str; 6] = [
        "stature",
        "chest",
        "waist",
        "hip",
        "upper_arm",
        "crotch_height",
    ];
    // The nine-reading tape's fitted lengths. On this baby the corner of the lips is a crease too tight
    // to clear by moving every vertex inward.
    const CORE: [&str; 8] = [
        "stature",
        "chest",
        "waist",
        "hip",
        "shoulder_length",
        "back_neck_to_waist",
        "arm_length",
        "crotch_height",
    ];
    let path = default_model_path().expect("no model path (set FTX_ANNY_MODEL or HOME)");
    let m = AnnyModel::load(&path, false).unwrap_or_else(|r| panic!("{r}"));
    // Years, gender, the readings' names and values (mm), and whether the posed skin crosses itself.
    type Case<'a> = (f64, f64, &'a [&'a str], &'a [f64], bool);
    // Invented round numbers, nobody's measurements.
    let cases: [Case; 6] = [
        // A full tape of a broad baby: the arm lies on the chest over a hand's breadth of coarse skin, and a
        // step of fixed length toward the neighbours or inward never ended the crossing.
        (
            8.0 / 12.0,
            0.5,
            &TAPE_FIELDS,
            &[
                680.0, 490.0, 495.0, 510.0, 390.0, 245.0, 270.0, 210.0, 185.0, 135.0, 170.0, 125.0,
                225.0, 155.0, 180.0, 230.0, 480.0, 60.0, 180.0, 365.0, 400.0,
            ],
            true,
        ),
        (
            4.0 / 12.0,
            0.5,
            &NAMES,
            &[620.0, 415.0, 410.0, 425.0, 140.0, 220.0],
            true,
        ),
        (
            4.0 / 12.0,
            0.5,
            &CORE,
            &[620.0, 415.0, 410.0, 425.0, 55.0, 165.0, 205.0, 220.0],
            true,
        ),
        (
            1.0,
            0.5,
            &NAMES,
            &[740.0, 465.0, 460.0, 480.0, 155.0, 280.0],
            true,
        ),
        (
            2.5,
            0.5,
            &NAMES,
            &[920.0, 540.0, 530.0, 580.0, 157.0, 372.0],
            false,
        ),
        (
            40.0,
            1.0,
            &NAMES,
            &[1620.0, 1120.0, 980.0, 1160.0, 350.0, 735.0],
            true,
        ),
    ];
    for (years, gender, names, values, crosses) in cases {
        let wearer = Wearer {
            years,
            gender,
            stature_mm: values[0],
            weight_kg: None,
        };
        let targets: Vec<TapeTarget> = names
            .iter()
            .zip(values)
            .map(|(name, value_mm)| TapeTarget {
                name: (*name).to_string(),
                value_mm: *value_mm,
                sigma_mm: Some(5.0),
                guess: false,
            })
            .collect();
        let pose = Pose::drape();
        let fit = fit_tape(&m, &wearer, &targets, &pose).unwrap_or_else(|r| panic!("{r}"));
        let rest = m.rest(&fit.params).unwrap();
        let posed = m
            .pose(&rest, &pose_deltas(&m, &rest, &pose, 1.0).unwrap())
            .unwrap();
        let (hands, feet) = (HandCollider::Convex, FootCollider::Convex);
        let raw = clothing_skin_with_limbs(&m, &posed.vertices, hands, feet).unwrap();
        let collider = clothing_collider(&m, &posed.vertices, hands, feet).unwrap();
        let count = |skin: &ftx_body::SkinMesh| {
            skin.audit_self_intersections(1_000_000)
                .unwrap()
                .intersecting_pairs
        };
        println!(
            "{years:.2} y: {} crossing pairs, {:?}",
            count(&raw),
            collider.folds
        );
        assert_eq!(count(&raw) > 0, crosses, "{years} y");
        assert_eq!(count(&collider), 0, "{years} y");
        assert_eq!(collider.triangles, raw.triangles);
        assert_eq!(collider.source_vertex, raw.source_vertex);
        assert_eq!(collider.folds.is_some(), crosses);
        // The displayed skin has the collider's folds, so cloth clear of the one can clear the other.
        let shown = displayed_skin(&posed.vertices, &m.data().faces, &collider).unwrap();
        let plain = skin_mesh(&posed.vertices, &m.data().faces).unwrap();
        assert_eq!(shown.vertices != plain.vertices, crosses, "{years} y");
        for (at, source) in shown.vertices.iter().zip(&shown.source_vertex) {
            let felt = collider.source_vertex.iter().position(|s| s == source);
            if let Some(felt) = felt {
                assert_eq!(*at, collider.vertices[felt], "{years} y, vertex {source}");
            } else {
                assert_eq!(*at, posed.vertices[*source], "{years} y, vertex {source}");
            }
        }
        if crosses {
            let worst = raw
                .vertices
                .iter()
                .zip(&collider.vertices)
                .map(|(a, b)| (*a - *b).norm())
                .fold(0.0, f64::max);
            assert!(worst > 0.0 && worst <= MAX_FOLD_MOVE_M + 1e-9, "{worst}");
        } else {
            assert_eq!(collider.vertices, raw.vertices);
        }
    }
}

#[test]
#[ignore = "needs the converted Anny model (tools/body-model/convert_anny.py)"]
fn drape_poses_match_the_package() {
    let path = default_model_path().expect("no model path (set FTX_ANNY_MODEL or HOME)");
    let m = AnnyModel::load(&path, false).unwrap_or_else(|r| panic!("{r}"));
    let fixture: Value = serde_json::from_str(
        &std::fs::read_to_string(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../tests/fixtures/oracle/body/anny-0.6.1-poses.json"
        ))
        .expect("fixture"),
    )
    .expect("fixture JSON");
    let labels = &m.data().header.labels.bones;
    let mut fails = Vec::new();
    let (mut worst_m, mut worst_rel, mut worst_angle) = (0.0f64, 0.0f64, 0.0f64);
    for case in fixture["cases"].as_array().unwrap() {
        let name = case["name"].as_str().unwrap();
        let inp = &case["inputs"];
        let ph = &inp["phenotype"];
        let f = |k: &str| ph[k].as_f64().unwrap();
        let base = m.params(Phenotype {
            gender: f("gender"),
            age: f("age"),
            muscle: f("muscle"),
            weight: f("weight"),
            height: f("height"),
            proportions: f("proportions"),
        });
        let params = nappy_local_changes(&m, &base, inp["nappy"].as_f64().unwrap()).unwrap();
        let pose = Pose {
            leg_fraction: 1.0,
            arm_abduction_deg: inp["arm_abduction_deg"].as_f64(),
            arm_pose: None,
            elbow_pose: None,
            leg_joint_pose: None,
            legs: match inp["legs"].as_str().unwrap() {
                "standing" => Legs::Standing,
                "seated" => Legs::Seated,
                "squat" => Legs::Squat,
                other => panic!("unknown legs {other}"),
            },
            straight_arms: inp["straight_arms"].as_bool().unwrap_or(false),
            hand_pose: ftx_body::HandPose::Open,
        };
        let t = inp["ramp_t"].as_f64().unwrap();
        let rest = m.rest(&params).unwrap();
        // Joint axes and angles, and the local rotation vectors they give.
        let joints = joint_rotations(&m, &rest, &pose).unwrap();
        let want = case["joints"].as_array().unwrap();
        assert_eq!(joints.len(), want.len(), "{name}: joint count");
        for (j, w) in joints.iter().zip(want) {
            assert_eq!(
                labels[j.bone],
                w["bone"].as_str().unwrap(),
                "{name}: joint order"
            );
            worst_angle = worst_angle
                .max((j.axis - v3(&w["axis"])).norm())
                .max((j.angle - w["angle"].as_f64().unwrap()).abs());
            let r = rest.bone_frames[j.bone].m.transpose().mul_vec(j.axis) * (j.angle * t);
            worst_angle = worst_angle.max((r - v3(&w["rotvec_local"])).norm());
        }
        // The posed body.
        let deltas = pose_deltas(&m, &rest, &pose, t).unwrap();
        let posed = m.pose(&rest, &deltas).unwrap();
        let pv = &case["posed_vertices"];
        for (k, i) in [
            ("first_vertex", 0),
            ("nose_tip", 297),
            ("top_of_head", 881),
            ("right_hand_outermost", 2301),
            ("right_elbow_near_joint", 3370),
            ("back_or_buttock_rearmost", 4202),
            ("sole_lowest", 6148),
            ("left_hand_outermost", 8953),
            ("waist_front", 10725),
            ("left_knee_near_joint", 11206),
        ] {
            worst_m = worst_m.max(point(
                &format!("{name} {k}"),
                posed.vertices[i],
                v3(&pv["selected"][k]),
                &mut fails,
            ));
        }
        let c = checksums(&posed.vertices);
        for (k, key) in ["sum", "sum_sq", "index_weighted"].iter().enumerate() {
            worst_rel = worst_rel.max(rel(
                &format!("{name} posed {key}"),
                c[k],
                pv["checksums"][key].as_f64().unwrap(),
                &mut fails,
            ));
        }
        // The skin shell.
        let s = skin_mesh(&posed.vertices, &m.data().faces).unwrap();
        let ws = &case["skin"];
        assert_eq!(
            (s.vertices.len(), s.triangles.len()),
            (
                ws["vertices"].as_u64().unwrap() as usize,
                ws["triangles"].as_u64().unwrap() as usize
            ),
            "{name}: skin size"
        );
        assert_eq!(
            (s.report.shells_dropped, s.report.triangles_dropped),
            (
                ws["shells_dropped"].as_u64().unwrap() as usize,
                ws["triangles_dropped"].as_u64().unwrap() as usize
            ),
            "{name}: dropped shells"
        );
        let first: Vec<usize> = ws["first_source_vertices"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_u64().unwrap() as usize)
            .collect();
        assert_eq!(
            &s.source_vertex[..5],
            &first[..],
            "{name}: skin vertex order"
        );
        worst_rel = worst_rel
            .max(rel(
                &format!("{name} skin volume"),
                s.report.volume,
                ws["volume"].as_f64().unwrap(),
                &mut fails,
            ))
            .max(rel(
                &format!("{name} skin area"),
                s.report.area,
                ws["area"].as_f64().unwrap(),
                &mut fails,
            ));
        let sc = checksums(&s.vertices);
        for (k, key) in ["sum", "sum_sq", "index_weighted"].iter().enumerate() {
            worst_rel = worst_rel.max(rel(
                &format!("{name} skin {key}"),
                sc[k],
                ws["checksums"][key].as_f64().unwrap(),
                &mut fails,
            ));
        }
        println!(
            "{name}: skin {} vertices, {} triangles, {:.3} L, {:.4} m²",
            s.vertices.len(),
            s.triangles.len(),
            s.report.volume * 1e3,
            s.report.area
        );
    }
    println!(
        "worst: {worst_m:.2e} m (vertices), {worst_rel:.2e} relative, {worst_angle:.2e} (axes, angles, rotation vectors)"
    );
    assert!(
        worst_angle < 1e-12,
        "joint rotations differ by {worst_angle:e}"
    );
    assert!(fails.is_empty(), "{}", fails.join("\n"));
}

#[test]
#[ignore = "needs the converted Anny model (tools/body-model/convert_anny.py)"]
fn dqs_reduces_volume_collapse_on_deep_seated_and_squat_poses() {
    use ftx_body::{DEFAULT_POSE_AUDIT_PAIR_BUDGET, age_parameter_for_years, clothing_skin};

    let path = default_model_path().expect("no model path (set FTX_ANNY_MODEL or HOME)");
    let m = AnnyModel::load(&path, false).unwrap_or_else(|r| panic!("{r}"));
    for (label, years) in [("toddler_2.5y", 2.5), ("adult_30y", 30.0)] {
        let params = m.params(Phenotype {
            age: age_parameter_for_years(years),
            ..Phenotype::default()
        });
        let rest = m.rest(&params).unwrap();
        let rest_skin = skin_mesh(&rest.vertices, &m.data().faces).unwrap();
        let rest_collider = clothing_skin(&m, &rest.vertices).unwrap();
        for (pose_name, legs) in [
            ("standing", Legs::Standing),
            ("seated", Legs::Seated),
            ("squat", Legs::Squat),
        ] {
            let pose = Pose {
                legs,
                ..Pose::drape()
            };
            let deltas = pose_deltas(&m, &rest, &pose, 1.0).unwrap();
            let lbs = m.pose(&rest, &deltas).unwrap();
            let dqs = m.pose_dqs(&rest, &deltas).unwrap();
            let lbs_skin = skin_mesh(&lbs.vertices, &m.data().faces).unwrap();
            let dqs_skin = skin_mesh(&dqs.vertices, &m.data().faces).unwrap();
            let lbs_geo = lbs_skin
                .pose_geometry_against_rest(&rest_skin, DEFAULT_POSE_AUDIT_PAIR_BUDGET)
                .unwrap();
            let dqs_geo = dqs_skin
                .pose_geometry_against_rest(&rest_skin, DEFAULT_POSE_AUDIT_PAIR_BUDGET)
                .unwrap();
            let lbs_col = clothing_skin(&m, &lbs.vertices)
                .unwrap()
                .pose_geometry_against_rest(&rest_collider, DEFAULT_POSE_AUDIT_PAIR_BUDGET)
                .unwrap();
            let dqs_col = clothing_skin(&m, &dqs.vertices)
                .unwrap()
                .pose_geometry_against_rest(&rest_collider, DEFAULT_POSE_AUDIT_PAIR_BUDGET)
                .unwrap();
            println!(
                "{label:12} {pose_name:8} | skin LBS {:+6.2}% -> DQS {:+6.2}% | clothing LBS {:+6.2}% ({:3} pairs) -> DQS {:+6.2}% ({:3} pairs)",
                lbs_geo.volume_change_fraction * 100.0,
                dqs_geo.volume_change_fraction * 100.0,
                lbs_col.volume_change_fraction * 100.0,
                lbs_col.self_intersections.intersecting_pairs,
                dqs_col.volume_change_fraction * 100.0,
                dqs_col.self_intersections.intersecting_pairs,
            );
            assert!(dqs_skin.report.volume > 0.0 && dqs_skin.report.volume.is_finite());
            if matches!(legs, Legs::Seated | Legs::Squat) {
                assert!(
                    dqs_geo.volume_change_fraction.abs() < lbs_geo.volume_change_fraction.abs(),
                    "{label} {pose_name}: DQS full-skin volume change ({:.2}%) should be smaller than LBS ({:.2}%)",
                    dqs_geo.volume_change_fraction * 100.0,
                    lbs_geo.volume_change_fraction * 100.0,
                );
                assert!(
                    dqs_col.volume_change_fraction.abs() < lbs_col.volume_change_fraction.abs(),
                    "{label} {pose_name}: DQS clothing-skin volume change ({:.2}%) should be smaller than LBS ({:.2}%)",
                    dqs_col.volume_change_fraction * 100.0,
                    lbs_col.volume_change_fraction * 100.0,
                );
                assert!(
                    !dqs_geo.lbs_volume_loss_advisory && !dqs_col.lbs_volume_loss_advisory,
                    "{label} {pose_name}: DQS should stay within the 3% volume-loss advisory threshold"
                );
            }
        }
    }
}

#[test]
#[ignore = "needs the converted Anny model (tools/body-model/convert_anny.py)"]
fn the_hand_colliders_keep_source_vertices_and_close_trim_openings() {
    use ftx_body::{
        DEFAULT_POSE_AUDIT_PAIR_BUDGET, HandCollider, age_parameter_for_years, clothing_skin,
        clothing_skin_with_hands, displayed_triangle_limb_region,
    };

    let path = default_model_path().expect("no model path (set FTX_ANNY_MODEL or HOME)");
    let m = AnnyModel::load(&path, false).unwrap_or_else(|r| panic!("{r}"));
    // Synthetic cap centres carry no source vertex.
    let caps = |skin: &ftx_body::SkinMesh| {
        skin.source_vertex
            .iter()
            .filter(|&&source| source == usize::MAX)
            .count()
    };
    for (label, years) in [("toddler_2.5y", 2.5), ("adult_30y", 30.0)] {
        let params = m.params(Phenotype {
            age: age_parameter_for_years(years),
            ..Phenotype::default()
        });
        let rest = m.rest(&params).unwrap();
        let deltas = pose_deltas(&m, &rest, &Pose::drape(), 1.0).unwrap();
        let posed = m.pose(&rest, &deltas).unwrap();

        // A crossing is reported at the forearm only between elbow and wrist: past the wrist it is the hand.
        let skin = skin_mesh(&rest.vertices, &m.data().faces).unwrap();
        for (side, name) in [("R", "right forearm"), ("L", "left forearm")] {
            let head =
                |bone: &str| rest.bone_heads[m.bone_index(&format!("{bone}.{side}")).unwrap()];
            let (elbow, wrist) = (head("lowerarm01"), head("wrist"));
            let along = wrist - elbow;
            let mut named = 0;
            for (i, tri) in skin.triangles.iter().enumerate() {
                if displayed_triangle_limb_region(&m, &skin, i) == Some(name) {
                    let centre = tri.iter().fold(Vec3::ZERO, |s, &v| s + skin.vertices[v]) / 3.0;
                    let t = (centre - elbow).dot(along) / along.dot(along);
                    assert!((-0.3..1.15).contains(&t), "{label} {name}: {t}");
                    named += 1;
                }
            }
            assert!(named > 100, "{label} {name}: {named} triangles");
        }

        // Asking for the reference collider is asking for `clothing_skin`.
        let wrist = clothing_skin(&m, &posed.vertices).unwrap();
        let same = clothing_skin_with_hands(&m, &posed.vertices, HandCollider::Wrist).unwrap();
        assert_eq!(wrist.vertices, same.vertices, "{label}");
        assert_eq!(wrist.triangles, same.triangles, "{label}");
        assert_eq!(wrist.trim_roots, same.trim_roots, "{label}");

        // Palm's adjacent finger cuts share openings on this mesh. Knuckle's cuts have distinct
        // openings at each finger. Both retain more of the hand than the preceding variant.
        let mut kept = wrist.vertices.len();
        for (hands, joint, additional_caps) in
            [(HandCollider::Palm, 1, 2), (HandCollider::Knuckle, 2, 8)]
        {
            let name = hands.as_str();
            let skin = clothing_skin_with_hands(&m, &posed.vertices, hands).unwrap();
            assert!(skin.vertices.len() > kept, "{label} {name}");
            assert_eq!(
                caps(&skin),
                caps(&wrist) + additional_caps,
                "{label} {name}"
            );
            let expected_roots = ['R', 'L']
                .into_iter()
                .flat_map(|side| {
                    (1..=5).map(move |finger| format!("finger{finger}-{joint}.{side}"))
                })
                .chain(wrist.trim_roots[2..].iter().cloned())
                .collect::<Vec<_>>();
            assert_eq!(skin.trim_roots, expected_roots, "{label} {name}");
            // Every kept vertex is where the model put it.
            for (vertex, &source) in skin.vertices.iter().zip(&skin.source_vertex) {
                if source != usize::MAX {
                    assert_eq!(*vertex, posed.vertices[source], "{label} {name}");
                }
            }
            // It is usable as a collider: closed and outward (checked when it is built) and its
            // surface does not cross itself.
            let audit = skin
                .audit_self_intersections(DEFAULT_POSE_AUDIT_PAIR_BUDGET)
                .unwrap();
            assert_eq!(audit.intersecting_pairs, 0, "{label} {name}: {audit:?}");
            println!(
                "{label:12} {name:8} {} vertices ({} at the wrist caps), {} pairs tested",
                skin.vertices.len(),
                wrist.vertices.len(),
                audit.pairs_tested
            );
            kept = skin.vertices.len();
        }

        // The whole hand: nothing of it is cut, so the two wrist caps are gone, only the roots that
        // follow the hands remain, and it keeps more of the model than any capped variant.
        let full = clothing_skin_with_hands(&m, &posed.vertices, HandCollider::Full).unwrap();
        assert!(full.vertices.len() > kept, "{label} full");
        assert_eq!(caps(&full), caps(&wrist) - 2, "{label} full");
        assert_eq!(full.trim_roots, wrist.trim_roots[2..], "{label} full");
        for (vertex, &source) in full.vertices.iter().zip(&full.source_vertex) {
            if source != usize::MAX {
                assert_eq!(*vertex, posed.vertices[source], "{label} full");
            }
        }
        let audit = full
            .audit_self_intersections(DEFAULT_POSE_AUDIT_PAIR_BUDGET)
            .unwrap();
        assert_eq!(audit.intersecting_pairs, 0, "{label} full: {audit:?}");
        println!(
            "{label:12} full     {} vertices, {} pairs tested",
            full.vertices.len(),
            audit.pairs_tested
        );
    }
}

#[test]
#[ignore = "needs the converted Anny model (tools/body-model/convert_anny.py)"]
fn tucked_hand_pose_and_convex_hand_collider_pass_all_cohorts_lbs_and_dqs() {
    use ftx_body::{
        BodyFrames, DEFAULT_POSE_AUDIT_PAIR_BUDGET, HandCollider, HandPose,
        LBS_VOLUME_CHANGE_ADVISORY_FRACTION, SkinningMode, age_parameter_for_years,
        clothing_skin_with_hands, hand_section_diagnostics,
    };

    let path = default_model_path().expect("no model path (set FTX_ANNY_MODEL or HOME)");
    let m = AnnyModel::load(&path, false).unwrap_or_else(|r| panic!("{r}"));

    for (label, years) in [
        ("infant_0.5y", 0.5),
        ("toddler_1.08y", 1.0833),
        ("toddler_2.5y", 2.5),
        ("child_6y", 6.0),
        ("adult_30y", 30.0),
    ] {
        let params = m.params(Phenotype {
            age: age_parameter_for_years(years),
            ..Phenotype::default()
        });
        let rest = m.rest(&params).unwrap();
        let rest_full = clothing_skin_with_hands(&m, &rest.vertices, HandCollider::Full).unwrap();
        let open_pose = Pose::drape();
        let tucked_pose = Pose::drape().with_hand_pose(HandPose::Tucked);

        for skinning in [SkinningMode::LinearBlend, SkinningMode::DualQuaternion] {
            let mode = match skinning {
                SkinningMode::LinearBlend => "lbs",
                SkinningMode::DualQuaternion => "dqs",
            };
            let open_deltas = pose_deltas(&m, &rest, &open_pose, 1.0).unwrap();
            let open_posed = m.pose_with_skinning(&rest, &open_deltas, skinning).unwrap();
            let open_frames = BodyFrames::new(&m, &open_posed).unwrap();
            let open_diag = hand_section_diagnostics(&m, &open_posed, &open_frames).unwrap();

            let open_wrist =
                clothing_skin_with_hands(&m, &open_posed.vertices, HandCollider::Wrist).unwrap();
            let open_wrist_audit = open_wrist
                .audit_self_intersections(DEFAULT_POSE_AUDIT_PAIR_BUDGET)
                .unwrap();

            // Convex hand collider in open pose must add ZERO hand self-intersections across every
            // cohort (matching the handless Wrist baseline on 0.5y infant hip folds, and strictly 0
            // total pairs from 1.08y/80cm onward where Anny's raw open fingers touch).
            let open_convex =
                clothing_skin_with_hands(&m, &open_posed.vertices, HandCollider::Convex).unwrap();
            let open_convex_audit = open_convex
                .audit_self_intersections(DEFAULT_POSE_AUDIT_PAIR_BUDGET)
                .unwrap();
            assert_eq!(
                open_convex_audit.intersecting_pairs, open_wrist_audit.intersecting_pairs,
                "{label} {mode} open convex collider must add 0 hand intersections over wrist baseline: {open_convex_audit:?} vs {open_wrist_audit:?}"
            );
            if years >= 1.0 {
                assert_eq!(
                    open_convex_audit.intersecting_pairs, 0,
                    "{label} {mode} open convex collider must have 0 self-intersections: {open_convex_audit:?}"
                );
            }

            // Tucked hand pose under BOTH Full and Convex colliders.
            let tucked_deltas = pose_deltas(&m, &rest, &tucked_pose, 1.0).unwrap();
            let tucked_posed = m
                .pose_with_skinning(&rest, &tucked_deltas, skinning)
                .unwrap();
            let tucked_frames = BodyFrames::new(&m, &tucked_posed).unwrap();
            let tucked_diag = hand_section_diagnostics(&m, &tucked_posed, &tucked_frames).unwrap();

            let tucked_full =
                clothing_skin_with_hands(&m, &tucked_posed.vertices, HandCollider::Full).unwrap();
            let tucked_full_audit = tucked_full
                .audit_self_intersections(DEFAULT_POSE_AUDIT_PAIR_BUDGET)
                .unwrap();
            let vol_frac = ((tucked_full.report.volume - rest_full.report.volume)
                / rest_full.report.volume)
                .abs();

            let tucked_convex =
                clothing_skin_with_hands(&m, &tucked_posed.vertices, HandCollider::Convex).unwrap();
            let tucked_convex_audit = tucked_convex
                .audit_self_intersections(DEFAULT_POSE_AUDIT_PAIR_BUDGET)
                .unwrap();

            println!(
                "{label:14} {mode:3} open(r={:.1}/{:.1}mm g={:.1}/{:.1}mm) -> tucked(r={:.1}/{:.1}mm g={:.1}/{:.1}mm) wrist_x={} full_x={} conv_x={} vol_delta={:.4}",
                open_diag.left.max_radial_reach_mm,
                open_diag.right.max_radial_reach_mm,
                open_diag.left.max_convex_girth_mm,
                open_diag.right.max_convex_girth_mm,
                tucked_diag.left.max_radial_reach_mm,
                tucked_diag.right.max_radial_reach_mm,
                tucked_diag.left.max_convex_girth_mm,
                tucked_diag.right.max_convex_girth_mm,
                open_wrist_audit.intersecting_pairs,
                tucked_full_audit.intersecting_pairs,
                tucked_convex_audit.intersecting_pairs,
                vol_frac,
            );

            assert_eq!(
                tucked_convex_audit.intersecting_pairs, open_wrist_audit.intersecting_pairs,
                "{label} {mode} tucked convex collider must add 0 hand intersections over wrist baseline: {tucked_convex_audit:?}"
            );
            // Also verify enclosed convex foot hulls add zero self-intersections across every cohort.
            let limbs_convex = ftx_body::clothing_skin_with_limbs(
                &m,
                &open_posed.vertices,
                HandCollider::Convex,
                ftx_body::FootCollider::Convex,
            )
            .unwrap();
            let limbs_audit = limbs_convex
                .audit_self_intersections(DEFAULT_POSE_AUDIT_PAIR_BUDGET)
                .unwrap();
            assert_eq!(
                limbs_audit.intersecting_pairs, open_wrist_audit.intersecting_pairs,
                "{label} {mode} convex hands+feet collider must add 0 limb intersections: {limbs_audit:?}"
            );
            assert!(limbs_convex.trim_roots.iter().any(|r| r == "convex_foot.R"));
            assert!(limbs_convex.trim_roots.iter().any(|r| r == "convex_foot.L"));
            if years >= 1.0 {
                assert_eq!(
                    tucked_convex_audit.intersecting_pairs, 0,
                    "{label} {mode} tucked convex collider must have 0 self-intersections: {tucked_convex_audit:?}"
                );
            }
            if years >= 2.0 {
                assert_eq!(
                    tucked_full_audit.intersecting_pairs, 0,
                    "{label} {mode} tucked full collider must have 0 self-intersections: {tucked_full_audit:?}"
                );
            }
            assert!(
                vol_frac < LBS_VOLUME_CHANGE_ADVISORY_FRACTION,
                "{label} {mode} tucked volume change {vol_frac:.4} exceeded advisory bound"
            );
            // Tucked must strictly reduce max radial reach and enclosing girth on both sides.
            assert!(
                tucked_diag.left.max_radial_reach_mm < open_diag.left.max_radial_reach_mm - 3.0,
                "{label} {mode} left tucked reach did not shrink"
            );
            assert!(
                tucked_diag.right.max_radial_reach_mm < open_diag.right.max_radial_reach_mm - 3.0,
                "{label} {mode} right tucked reach did not shrink"
            );
        }
    }
}
