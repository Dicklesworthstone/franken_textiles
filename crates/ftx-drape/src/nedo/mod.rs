//! Neural Deformable Optimizer (NeDO) — Zhou et al. (2026) pure-Rust, deterministic,
//! penetration-free graph neural optimizer for FrankenTextiles incremental potentials.
//!
//! Reference implementation pin: `https://github.com/zhojyu/nedo` commit
//! `ef77a7c9738d705e24c7d5644e4ef968ea6f485a` (Apache License 2.0; see `tools/nedo/PIN.md`).
//!
//! # Four-Claims Boundaries
//! - **Parity:** Established against pinned PyTorch `zhojyu/nedo` oracle fixtures
//!   (`tests/fixtures/oracle/nedo/`).
//! - **Physics:** Established by known-answer tests, exact penetration-free DAT + ACCD +
//!   domain certification, and optional second-order [`NedoPolish`] certification to `Solver::tol`.
//! - **Fit:** Never claimed by NeDO or any simulation.
//! - **Performance:** Reported only from fingerprinted benchmarks on stated hardware.

pub mod dat;
#[cfg(feature = "frankentorch")]
pub(crate) mod ft_facade;
pub mod graph;
pub mod model;
pub mod packed_gemm;
pub mod weights;

use std::ops::Range;
use std::sync::Arc;

use ftx_core::Refusal;
use serde::{Deserialize, Serialize};

pub use dat::{DEFAULT_DAT_GAMMA, DatProjection, DatSnapshot, DivisionPlane};
pub use graph::MeshGraph;
pub use model::{AxisFrame, NedoHistory, NedoScratch, forward_step, validate_component_ranges};
pub use weights::{
    INPUT_DIM, MAGIC_FTXNEDO1, MAGIC_NEDW, MAX_DEPTH, MAX_WIDTH, MIN_DEPTH, MIN_WIDTH,
    NedoCompression, NedoUpstreamProvenance, NedoWeightHeader, NedoWeights, expected_param_count,
};

/// Post-neural completion / convergence safeguarding policy for [`crate::NewtonStrategy::Nedo`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NedoPolish {
    /// Run NeDO iterations, then certify FrankenTextiles's exact `Solver::tol` gate with
    /// warm-started `ProjectedNewton` when needed. Default: guarantees exact convergence.
    #[default]
    ProjectedNewton,
    /// Run NeDO iterations, then polish with `TrustRegionSteihaug` when needed.
    TrustRegion,
    /// Explicit opt-in fixed-iteration neural rollout mode (no second-order polish): accepts the
    /// penetration-free neural iterate after `iterations` steps, publishes exact final residual,
    /// and sets `SolveReport::nedo_fixed_budget = true` (never a Newton equilibrium certificate).
    FixedIterations,
}

/// Contact truncation mode interleaved with NeDO neural updates.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NedoTruncation {
    /// Per-vertex Divide-and-Truncate (DAT) planar truncation + thickness-aware ACCD/domain gate.
    #[default]
    Dat,
    /// Global additive CCD (`Contact::step_bound`) + domain gate only (ablation / baseline).
    GlobalAccd,
}

/// Persistent per-solver NeDO runtime state carried transactionally across steps via
/// `Solver::clone()`.
#[derive(Clone, Debug)]
pub(crate) struct NedoRuntime {
    pub graph: Arc<MeshGraph>,
    pub history: NedoHistory,
    pub scratch: NedoScratch,
    pub axis_frame: AxisFrame,
    pub component_ranges: Option<Vec<Range<usize>>>,
}

impl NedoRuntime {
    pub(crate) fn new(
        graph: Arc<MeshGraph>,
        initial_scale: f64,
        axis_frame: AxisFrame,
        component_ranges: Option<Vec<Range<usize>>>,
    ) -> Result<Self, Refusal> {
        let n = graph.num_verts();
        let history = match &component_ranges {
            Some(ranges) => NedoHistory::zeros_with_components(n, initial_scale, ranges.clone())?,
            None => NedoHistory::zeros(n, initial_scale),
        };
        Ok(Self {
            graph,
            history,
            scratch: NedoScratch::default(),
            axis_frame,
            component_ranges,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ftx_core::Vec3;
    use serde::Deserialize;

    fn synthetic_provenance() -> NedoUpstreamProvenance {
        NedoUpstreamProvenance {
            repo: "synthetic".to_owned(),
            commit: "unit-test".to_owned(),
            checkpoint: "unit-test".to_owned(),
            checkpoint_sha256: "0".repeat(64),
            license: "Apache-2.0".to_owned(),
        }
    }

    #[test]
    fn param_count_matches_pinned_checkpoint() {
        assert_eq!(expected_param_count(96, 1), 113_574);
    }

    #[test]
    fn ftxnedo_round_trip_and_integrity_refusals() {
        let n = expected_param_count(8, 1);
        let params: Vec<f32> = (0..n).map(|i| ((i % 37) as f32 - 18.0) * 0.01).collect();
        let w = NedoWeights::from_raw_params(8, 1, 1e-4, 1e-5, params, synthetic_provenance())
            .expect("valid weights");

        for compress in [false, true] {
            let blob = w.to_ftxnedo_bytes(compress).expect("serialize");
            let loaded = NedoWeights::from_auto_bytes(&blob).expect("round-trip load");
            assert_eq!(loaded.payload_sha256(), w.payload_sha256());
            assert_eq!(loaded.width(), 8);
            assert_eq!(loaded.depth(), 1);
            assert_eq!(loaded.param_count(), n);

            // Corrupt a payload byte -> must fail closed on SHA-256 or inflate.
            let mut bad = blob.clone();
            let last = bad.len() - 1;
            bad[last] ^= 0x55;
            assert!(NedoWeights::from_auto_bytes(&bad).is_err());
        }

        // Non-finite parameter must fail closed.
        let mut nan_params = vec![0.0_f32; n];
        nan_params[17] = f32::NAN;
        assert!(
            NedoWeights::from_raw_params(8, 1, 1e-4, 1e-5, nan_params, synthetic_provenance())
                .is_err()
        );
    }

    #[test]
    fn nedw_raw_and_gzip_loading() {
        let n = expected_param_count(96, 1);
        let mut raw_nedw = Vec::with_capacity(20 + n * 4);
        raw_nedw.extend_from_slice(MAGIC_NEDW);
        raw_nedw.extend_from_slice(&1u32.to_le_bytes());
        raw_nedw.extend_from_slice(&(n as u32).to_le_bytes());
        raw_nedw.extend_from_slice(&1.0f32.to_le_bytes());
        raw_nedw.extend_from_slice(&1e-4f32.to_le_bytes());
        for i in 0..n {
            let v = ((i % 19) as f32 - 9.0) * 0.02;
            raw_nedw.extend_from_slice(&v.to_le_bytes());
        }
        let w_raw = NedoWeights::from_auto_bytes(&raw_nedw).expect("raw NEDW loads");
        assert_eq!(w_raw.param_count(), 113_574);

        // Wrap in RFC 1952 gzip frame and verify gunzip + CRC32 + ISIZE.
        let deflated = miniz_oxide::deflate::compress_to_vec(&raw_nedw, 6);
        let mut gz = Vec::with_capacity(18 + deflated.len());
        gz.extend_from_slice(&[0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0, 0xff]);
        gz.extend_from_slice(&deflated);
        // Compute IEEE CRC32 directly for test fixture.
        let mut crc = 0xffff_ffffu32;
        for &b in &raw_nedw {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let m = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320u32 & m);
            }
        }
        gz.extend_from_slice(&(!crc).to_le_bytes());
        gz.extend_from_slice(&(raw_nedw.len() as u32).to_le_bytes());

        let w_gz = NedoWeights::from_auto_bytes(&gz).expect("gzipped NEDW loads");
        assert_eq!(w_gz.payload_sha256(), w_raw.payload_sha256());

        // Flip a CRC bit -> must fail closed.
        let mut bad_gz = gz.clone();
        let idx = bad_gz.len() - 6;
        bad_gz[idx] ^= 1;
        assert!(NedoWeights::from_auto_bytes(&bad_gz).is_err());

        // RFC 1952 FHCRC (flag bit 0x02): valid FHCRC loads; corrupted FHCRC fails closed.
        let mut fhcrc_hdr = vec![0x1f, 0x8b, 0x08, 0x02, 0, 0, 0, 0, 0, 0xff];
        let mut hcrc = 0xffff_ffffu32;
        for &b in &fhcrc_hdr {
            hcrc ^= u32::from(b);
            for _ in 0..8 {
                let m = (hcrc & 1).wrapping_neg();
                hcrc = (hcrc >> 1) ^ (0xedb8_8320u32 & m);
            }
        }
        let fhcrc = (!hcrc & 0xffff) as u16;
        fhcrc_hdr.extend_from_slice(&fhcrc.to_le_bytes());
        let mut gz_fhcrc = fhcrc_hdr;
        gz_fhcrc.extend_from_slice(&deflated);
        gz_fhcrc.extend_from_slice(&(!crc).to_le_bytes());
        gz_fhcrc.extend_from_slice(&(raw_nedw.len() as u32).to_le_bytes());
        let w_fhcrc = NedoWeights::from_auto_bytes(&gz_fhcrc).expect("valid FHCRC loads");
        assert_eq!(w_fhcrc.payload_sha256(), w_raw.payload_sha256());

        let mut bad_fhcrc = gz_fhcrc;
        bad_fhcrc[10] ^= 0xff;
        assert!(NedoWeights::from_auto_bytes(&bad_fhcrc).is_err());

        // NedoWeights::from_file refuses non-regular paths (directories) fail-closed.
        let dir_err = NedoWeights::from_file(std::env::temp_dir()).unwrap_err();
        assert_eq!(dir_err.code, ftx_core::RefusalCode::InvalidDocument);
    }

    #[test]
    fn mesh_graph_self_loops_and_canonical_order() {
        let g = MeshGraph::from_edges(4, &[[2, 0], [0, 2], [1, 2]]).expect("graph");
        assert_eq!(g.neighbors(0), &[0, 2]);
        assert_eq!(g.neighbors(1), &[1, 2]);
        assert_eq!(g.neighbors(2), &[0, 1, 2]);
        assert_eq!(g.neighbors(3), &[3]); // isolated vertex keeps self-loop
        assert!((g.inv_degree(3) - 1.0).abs() < 1e-15);
    }

    #[test]
    fn axis_frame_is_exact_so3_rotation() {
        let v = Vec3::new(1.25, -3.5, -9.81);
        let mapped = AxisFrame::YUpCanonical.to_network(v);
        // Gravity (0, 0, -9.81) maps to (0, -9.81, 0) in y-up training frame.
        assert_eq!(mapped, [1.25, -9.81, 3.5]);
        assert_eq!(AxisFrame::YUpCanonical.from_network(mapped), v);
        let n1 = v.x * v.x + v.y * v.y + v.z * v.z;
        let n2 = mapped[0] * mapped[0] + mapped[1] * mapped[1] + mapped[2] * mapped[2];
        assert_eq!(n1, n2);
    }

    #[derive(Deserialize)]
    struct OracleDoc {
        models: Vec<OracleModel>,
        dat_vt_cases: Vec<OracleDatVt>,
        dat_ee_cases: Vec<OracleDatEe>,
    }

    #[derive(Deserialize)]
    struct OracleModel {
        id: String,
        width: usize,
        depth: usize,
        initial_scale: f64,
        layer_norm_eps: f64,
        weights_sha256: String,
        weights_f32: Vec<f32>,
        cases: Vec<OracleCase>,
    }

    #[derive(Deserialize)]
    struct OracleCase {
        name: String,
        num_verts: usize,
        edges: Vec<[usize; 2]>,
        pinned: Vec<bool>,
        steps: Vec<OracleStep>,
    }

    #[derive(Deserialize)]
    struct OracleStep {
        gradient: Vec<[f64; 3]>,
        truncation_factors: Option<Vec<f64>>,
        expected_update: Vec<[f64; 3]>,
        expected_applied_update: Vec<[f64; 3]>,
        expected_log_scale: [f64; 3],
    }

    #[derive(Deserialize)]
    struct OracleDatVt {
        name: String,
        v: [f64; 3],
        dv: [f64; 3],
        t0: [f64; 3],
        dt0: [f64; 3],
        t1: [f64; 3],
        dt1: [f64; 3],
        t2: [f64; 3],
        dt2: [f64; 3],
        gamma: f64,
        thickness: f64,
        expected: OracleDatExpected,
    }

    #[derive(Deserialize)]
    struct OracleDatEe {
        name: String,
        a0: [f64; 3],
        da0: [f64; 3],
        a1: [f64; 3],
        da1: [f64; 3],
        b0: [f64; 3],
        db0: [f64; 3],
        b1: [f64; 3],
        db1: [f64; 3],
        gamma: f64,
        thickness: f64,
        expected: OracleDatExpected,
    }

    #[derive(Deserialize)]
    struct OracleDatExpected {
        valid: bool,
        normal: [f64; 3],
        plane: [f64; 3],
        gap: f64,
        margin: f64,
        fractions: [f64; 4],
    }

    fn v3(a: [f64; 3]) -> Vec3 {
        Vec3::new(a[0], a[1], a[2])
    }

    #[test]
    fn learned_optimizer_matches_upstream_pytorch_synthetic_oracle() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/fixtures/oracle/nedo/nedo-synthetic-v1.json");
        let raw = std::fs::read_to_string(&path).expect("read synthetic oracle fixture");
        let doc: OracleDoc = serde_json::from_str(&raw).expect("parse oracle JSON");

        for model in &doc.models {
            let weights = NedoWeights::from_raw_params(
                model.width,
                model.depth,
                model.initial_scale,
                model.layer_norm_eps,
                model.weights_f32.clone(),
                synthetic_provenance(),
            )
            .expect("load oracle weights");
            assert_eq!(weights.payload_sha256(), model.weights_sha256);

            for case in &model.cases {
                let graph = MeshGraph::from_edges(case.num_verts, &case.edges).expect("graph");
                let free: Vec<[bool; 3]> = case.pinned.iter().map(|&p| [!p; 3]).collect();
                let mut history = NedoHistory::zeros(case.num_verts, weights.initial_scale());
                let mut scratch = NedoScratch::default();

                for (step_idx, step) in case.steps.iter().enumerate() {
                    let grad: Vec<Vec3> = step.gradient.iter().copied().map(v3).collect();
                    let upd = forward_step(
                        &weights,
                        &graph,
                        &grad,
                        &free,
                        AxisFrame::Identity,
                        &mut history,
                        &mut scratch,
                    )
                    .expect("forward_step");

                    let mut max_upd_err = 0.0_f64;
                    for (u, exp) in upd.iter().zip(&step.expected_update) {
                        max_upd_err = max_upd_err
                            .max((u.x - exp[0]).abs())
                            .max((u.y - exp[1]).abs())
                            .max((u.z - exp[2]).abs());
                    }
                    let mut max_ls_err = 0.0_f64;
                    for a in 0..3 {
                        max_ls_err = max_ls_err
                            .max((history.log_scale[0][a] - step.expected_log_scale[a]).abs());
                    }
                    assert!(
                        max_upd_err <= 1e-5,
                        "{} / {} step {step_idx}: max_upd_err={max_upd_err}",
                        model.id,
                        case.name
                    );
                    assert!(
                        max_ls_err <= 1e-5,
                        "{} / {} step {step_idx}: max_ls_err={max_ls_err}",
                        model.id,
                        case.name
                    );

                    if let Some(factors) = &step.truncation_factors {
                        let applied: Vec<Vec3> = upd
                            .iter()
                            .enumerate()
                            .map(|(i, &u)| {
                                if case.pinned[i] {
                                    Vec3::ZERO
                                } else {
                                    u * factors[i]
                                }
                            })
                            .collect();
                        for (a, exp) in applied.iter().zip(&step.expected_applied_update) {
                            assert!((a.x - exp[0]).abs() <= 1e-5);
                            assert!((a.y - exp[1]).abs() <= 1e-5);
                            assert!((a.z - exp[2]).abs() <= 1e-5);
                        }
                        history
                            .record_applied_update(&applied, AxisFrame::Identity)
                            .expect("record applied update");
                    }
                }
            }
        }

        // Verify DAT VT & EE separator oracle parity.
        for c in &doc.dat_vt_cases {
            let dp = dat::vt_division_plane(
                v3(c.v),
                v3(c.dv),
                [v3(c.t0), v3(c.t1), v3(c.t2)],
                [v3(c.dt0), v3(c.dt1), v3(c.dt2)],
                c.thickness,
            );
            assert_eq!(dp.is_some(), c.expected.valid, "{}", c.name);
            let dp = dp.expect("valid VT plane");
            assert!(
                (dp.normal - v3(c.expected.normal)).norm() <= 1e-12,
                "{}",
                c.name
            );
            assert!(
                (dp.plane - v3(c.expected.plane)).norm() <= 1e-12,
                "{}",
                c.name
            );
            assert!((dp.gap - c.expected.gap).abs() <= 1e-12, "{}", c.name);
            assert!((dp.margin - c.expected.margin).abs() <= 1e-12, "{}", c.name);
            let fracs = [
                dat::plane_truncation_t(v3(c.v), v3(c.dv), dp.normal, dp.plane, c.gamma, dp.margin),
                dat::plane_truncation_t(
                    v3(c.t0),
                    v3(c.dt0),
                    -dp.normal,
                    dp.plane,
                    c.gamma,
                    dp.margin,
                ),
                dat::plane_truncation_t(
                    v3(c.t1),
                    v3(c.dt1),
                    -dp.normal,
                    dp.plane,
                    c.gamma,
                    dp.margin,
                ),
                dat::plane_truncation_t(
                    v3(c.t2),
                    v3(c.dt2),
                    -dp.normal,
                    dp.plane,
                    c.gamma,
                    dp.margin,
                ),
            ];
            for (got, exp) in fracs.iter().zip(c.expected.fractions) {
                assert!((got - exp).abs() <= 1e-12, "{} frac {got} vs {exp}", c.name);
            }
        }

        for c in &doc.dat_ee_cases {
            let dp = dat::ee_division_plane(
                [v3(c.a0), v3(c.a1)],
                [v3(c.da0), v3(c.da1)],
                [v3(c.b0), v3(c.b1)],
                [v3(c.db0), v3(c.db1)],
                c.thickness,
            );
            assert_eq!(dp.is_some(), c.expected.valid, "{}", c.name);
            let dp = dp.expect("valid EE plane");
            assert!(
                (dp.normal - v3(c.expected.normal)).norm() <= 1e-12,
                "{}",
                c.name
            );
            assert!(
                (dp.plane - v3(c.expected.plane)).norm() <= 1e-12,
                "{}",
                c.name
            );
            assert!((dp.gap - c.expected.gap).abs() <= 1e-12, "{}", c.name);
            let fracs = [
                dat::plane_truncation_t(
                    v3(c.a0),
                    v3(c.da0),
                    dp.normal,
                    dp.plane,
                    c.gamma,
                    dp.margin,
                ),
                dat::plane_truncation_t(
                    v3(c.a1),
                    v3(c.da1),
                    dp.normal,
                    dp.plane,
                    c.gamma,
                    dp.margin,
                ),
                dat::plane_truncation_t(
                    v3(c.b0),
                    v3(c.db0),
                    -dp.normal,
                    dp.plane,
                    c.gamma,
                    dp.margin,
                ),
                dat::plane_truncation_t(
                    v3(c.b1),
                    v3(c.db1),
                    -dp.normal,
                    dp.plane,
                    c.gamma,
                    dp.margin,
                ),
            ];
            for (got, exp) in fracs.iter().zip(c.expected.fractions) {
                assert!((got - exp).abs() <= 1e-12, "{} frac {got} vs {exp}", c.name);
            }
        }
    }
}
