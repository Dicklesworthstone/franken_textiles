//! Times the showcase's posing session natively: the published baked body, the drape room's bolero and the
//! page's settings, then three 10° moves of the left arm. Ignored by default (it reads the site's files and
//! takes minutes); run it to measure or profile:
//!
//!   cargo test --release -p ftx-wasm --test session_timing -- --ignored --nocapture
//!
//! It asserts nothing about speed; it prints what it measured.
use std::path::Path;
use std::time::Instant;

use ftx_wasm::session::{PosableBody, Session, SessionSettings};
use serde_json::Value;

#[test]
#[ignore = "reads the showcase's published body and takes minutes; run explicitly to measure"]
fn posing_session_timing() {
    let site = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../showcase/public");
    let read = |p: &str| std::fs::read(site.join(p)).expect("a published file");
    let header = String::from_utf8(read("exhibits/pose/child-520.json")).expect("utf-8");
    let packed = read("exhibits/pose/child-520.bin.gz");
    let data =
        miniz_oxide::inflate::decompress_to_vec(&packed[10..packed.len() - 8]).expect("gzip body");
    let pattern: Value =
        serde_json::from_slice(&read("exhibits/poses/bolero-start.json")).expect("pattern");
    let fit: Value = serde_json::from_slice(&read("exhibits/poses/fit-spec.json")).expect("fit");
    let settings: SessionSettings =
        serde_json::from_str(&std::env::var("FTX_SESSION_SETTINGS").unwrap_or_else(|_| {
            // The page's SETTINGS in showcase/components/doll/PoseScene.tsx: keep the two in step.
            concat!(
                r#"{"spacing_mm":16,"sew_steps":12,"drape_steps":36,"max_settle_steps":48,"#,
                r#""time_subdivision":true,"self_contact_mm":0,"motion_carry_mm":20,"#,
                r#""motion_step_s":0.05,"motion_intermediate_tol_m_s":0.005}"#
            )
            .into()
        }))
        .expect("settings");
    let body = PosableBody::parse(&header, &data).expect("baked body");
    let base = body.base_arm_deg();
    let began = Instant::now();
    let mut session =
        Session::start(body, &pattern, &fit, settings, |_| {}).expect("opening drape");
    println!(
        "opening drape: {:.1} s, {} cloth vertices",
        began.elapsed().as_secs_f64(),
        session.summary()["cloth_vertices"]
    );
    let stride = 1 + 3 * session.summary()["cloth_vertices"].as_u64().unwrap() as usize;
    let mut left = base;
    for _ in 0..3 {
        let began = Instant::now();
        // At the page's ARM_SPEED_DEG_S, 20°/s.
        match session.advance(left + 10.0, base, 10.0 / 20.0) {
            Ok(samples) => {
                println!(
                    "move {left}° -> {}°: {} accepted steps in {:.1} s",
                    left + 10.0,
                    samples.len() / stride,
                    began.elapsed().as_secs_f64()
                );
                left += 10.0;
            }
            Err(refusal) => {
                println!(
                    "move refused after {:.1} s: {refusal}",
                    began.elapsed().as_secs_f64()
                );
                break;
            }
        }
    }
}

#[test]
#[ignore = "diagnoses ftx-01l6 (135/135 bolero refusal) natively in release mode"]
fn posing_bolero_135_135_diagnose() {
    let site = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../showcase/public");
    let read = |p: &str| std::fs::read(site.join(p)).expect("a published file");
    let header = String::from_utf8(read("exhibits/pose/child-520.json")).expect("utf-8");
    let packed = read("exhibits/pose/child-520.bin.gz");
    let data =
        miniz_oxide::inflate::decompress_to_vec(&packed[10..packed.len() - 8]).expect("gzip body");
    let pattern: Value =
        serde_json::from_slice(&read("exhibits/poses/bolero-start.json")).expect("pattern");
    let fit: Value = serde_json::from_slice(&read("exhibits/poses/fit-spec.json")).expect("fit");
    let settings: SessionSettings = serde_json::from_slice(
        &std::fs::read(
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../showcase/components/doll/pose-settings.json"),
        )
        .expect("pose-settings"),
    )
    .expect("settings");

    // 1. Run exact default pose-settings at (135, 135) with progress timestamps.
    {
        let body = PosableBody::parse(&header, &data).expect("baked body");
        let t0 = Instant::now();
        let res = Session::start_posed(body, &pattern, &fit, settings, 135.0, 135.0, |msg| {
            println!("[default {:.2}s] {msg}", t0.elapsed().as_secs_f64())
        });
        match res {
            Ok(s) => println!(
                "[default {:.2}s] OK flags={:?}",
                t0.elapsed().as_secs_f64(),
                s.summary()["report"]["gating"]
            ),
            Err(e) => println!("[default {:.2}s] ERR {e}", t0.elapsed().as_secs_f64()),
        }
    }

    // 2. Run with adaptive_barrier enabled at (135, 135).
    {
        let body = PosableBody::parse(&header, &data).expect("baked body");
        let mut s_ab = settings;
        s_ab.adaptive_barrier = Some(ftx_drape::contact::AdaptiveBarrierPolicy::default());
        let t0 = Instant::now();
        let res = Session::start_posed(body, &pattern, &fit, s_ab, 135.0, 135.0, |msg| {
            println!(
                "[adaptive_barrier {:.2}s] {msg}",
                t0.elapsed().as_secs_f64()
            )
        });
        match res {
            Ok(s) => println!(
                "[adaptive_barrier {:.2}s] OK flags={:?}",
                t0.elapsed().as_secs_f64(),
                s.summary()["report"]["gating"]
            ),
            Err(e) => println!(
                "[adaptive_barrier {:.2}s] ERR {e}",
                t0.elapsed().as_secs_f64()
            ),
        }
    }
}
