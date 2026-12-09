//! Multi-cohort verification of `AnnyAnatomicalShell` (`build_anatomical_ease_shell`) on the
//! actual pinned Anny 0.6.1 `.ftxbody` asset (`FTX-K12` / `ftx-knit-k12-anny-shell-reeb-q2xs`).
//!
//! Run against the converted pinned asset:
//! `cargo test --release -p ftx-body --test knit_shell_anny -- --include-ignored --nocapture`

use std::collections::BTreeSet;

use ftx_body::knit_shell::{AnnyAnatomicalShell, serialize_anatomical_shell};
use ftx_body::{
    AnnyModel, Phenotype, Pose, age_parameter_for_years, default_model_path, pose_deltas,
};
use ftx_core::receipt::sha256_hex;
use ftx_core::shaping::{EaseProfile, KnitShellRegion, ShapingSurface};

#[test]
#[ignore = "requires converted Anny 0.6.1 .ftxbody model"]
fn anny_anatomical_shell_passes_five_cohorts_across_sleeve_torso_and_full_upper_body() {
    let path = default_model_path().expect("no model path (set FTX_ANNY_MODEL or HOME)");
    let model = AnnyModel::load(&path, false).unwrap_or_else(|r| panic!("{r}"));
    let model_bytes = std::fs::read(&path).expect("read model file");
    let model_sha = sha256_hex(&model_bytes);

    let cohorts = [
        ("infant_0.5y", 0.5_f64, 0.5_f64, 5.0_f64, 4.0_f64),
        ("toddler_2.5y", 2.5_f64, 0.5_f64, 8.0_f64, 6.0_f64),
        ("child_6y", 6.0_f64, 0.5_f64, 8.0_f64, 6.0_f64),
        ("adult_30y_male", 30.0_f64, 0.0_f64, 8.0_f64, 6.0_f64),
        ("adult_30y_female", 30.0_f64, 1.0_f64, 8.0_f64, 6.0_f64),
    ];

    let regions = [
        (
            "left_sleeve",
            KnitShellRegion::LeftSleeve,
            &["left_wrist_cuff", "left_armhole"][..],
        ),
        (
            "torso",
            KnitShellRegion::Torso,
            &["waist_hem", "left_armhole", "neck", "right_armhole"][..],
        ),
        (
            "full_upper_body",
            KnitShellRegion::FullUpperBody,
            &["left_wrist_cuff", "right_wrist_cuff", "waist_hem", "neck"][..],
        ),
    ];

    let zero_ease = EaseProfile {
        torso_radial_mm: 0.0,
        limb_radial_mm: 0.0,
        min_clearance_mm: 0.0,
        allow_negative_ease: false,
    };

    for (label, years, gender, torso_ease_mm, limb_ease_mm) in cohorts {
        let positive_ease = EaseProfile {
            torso_radial_mm: torso_ease_mm,
            limb_radial_mm: limb_ease_mm,
            min_clearance_mm: 0.0,
            allow_negative_ease: false,
        };
        let params = model.params(Phenotype {
            age: age_parameter_for_years(years),
            gender,
            ..Phenotype::default()
        });
        let rest = model.rest(&params).unwrap();
        let pose = Pose::drape();
        let deltas = pose_deltas(&model, &rest, &pose, 1.0).unwrap();
        let posed = model.pose(&rest, &deltas).unwrap();
        let shell_src = AnnyAnatomicalShell {
            model: &model,
            posed: &posed,
            source_body_sha256: model_sha.clone(),
        };

        for (region_name, region, expected_rings) in regions {
            let base = shell_src
                .build_ease_shell(region, &zero_ease)
                .unwrap_or_else(|r| panic!("{label} {region_name} 0mm failed: {r}"));
            let eased = shell_src
                .build_ease_shell(region, &positive_ease)
                .unwrap_or_else(|r| panic!("{label} {region_name} eased failed: {r}"));
            let eased_repeat = shell_src
                .build_ease_shell(region, &positive_ease)
                .unwrap_or_else(|r| panic!("{label} {region_name} repeat failed: {r}"));

            let sha1 = sha256_hex(serialize_anatomical_shell(&eased).unwrap().as_bytes());
            let sha2 = sha256_hex(
                serialize_anatomical_shell(&eased_repeat)
                    .unwrap()
                    .as_bytes(),
            );
            assert_eq!(
                sha1, sha2,
                "{label} {region_name} ease shell digest must be bit-deterministic"
            );

            // Exact named boundary openings.
            let got_names: BTreeSet<&str> = eased
                .boundary_rings
                .iter()
                .map(|r| r.name.as_str())
                .collect();
            let want_names: BTreeSet<&str> = expected_rings.iter().copied().collect();
            assert_eq!(
                got_names, want_names,
                "{label} {region_name} boundary ring names mismatch"
            );

            // Genus-zero Euler characteristic: V - E + F = 2 - B.
            let mut edges = BTreeSet::new();
            for &[a, b, c] in &eased.triangles {
                for (u, v) in [(a, b), (b, c), (c, a)] {
                    edges.insert((u.min(v), u.max(v)));
                }
            }
            let chi =
                eased.vertices_m.len() as i64 - edges.len() as i64 + eased.triangles.len() as i64;
            let expected_chi = 2 - eased.boundary_rings.len() as i64;
            assert_eq!(
                chi, expected_chi,
                "{label} {region_name} must be genus-0 (chi={chi}, expected={expected_chi})"
            );

            // Positive radial ease must strictly grow every opening perimeter relative to 0 mm.
            let mut ring_summary = Vec::new();
            for ring in &eased.boundary_rings {
                let base_ring = base
                    .boundary_rings
                    .iter()
                    .find(|r| r.name == ring.name)
                    .expect("matching base ring");
                let delta_mm = (ring.perimeter_m - base_ring.perimeter_m) * 1000.0;
                assert!(
                    delta_mm > 5.0,
                    "{label} {region_name} ring {} perimeter delta {delta_mm:.2} mm too small (base={:.1} mm, eased={:.1} mm)",
                    ring.name,
                    base_ring.perimeter_m * 1000.0,
                    ring.perimeter_m * 1000.0,
                );
                ring_summary.push(format!(
                    "{}:{:.1}->{:.1}mm(+{:.1})",
                    ring.name,
                    base_ring.perimeter_m * 1000.0,
                    ring.perimeter_m * 1000.0,
                    delta_mm
                ));
            }
            println!(
                "{label:16} {region_name:15} V={:4} F={:4} sha={} {}",
                eased.vertices_m.len(),
                eased.triangles.len(),
                &sha1[..12],
                ring_summary.join(" ")
            );
        }
    }
}
