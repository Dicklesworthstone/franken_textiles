//! D-optimal Fisher-information excitation advisor (`F = J^T Sigma^{-1} J`) for textile bench
//! characterization protocols.
//!
//! Uses the production gripped-strip finite-element equilibrium solver and exact implicit-function-
//! theorem (IFT) adjoint pullback (identical to [`super::fit`]) to compute parameter sensitivity
//! Jacobians BEFORE cutting swatches. Catches rank-deficient protocols (such as 2-axis warp/weft-
//! only tests leaving 45° shear unidentifiable) and recommends minimal D-optimal additions.
//!
//! Four-Claims honesty boundary:
//! - Nominal planning parameters (`nominal_membrane`, `scalar_bench`) are a local linearization
//!   point for experimental design ONLY, never a measured material property or fit claim.

use ftx_core::{Refusal, RefusalCode, Vec3, det, receipt::sha256_hex};
use ftx_pattern::material_bench_kit::{GRAVITY_M_S2, PEIRCE_ANGLE_DEG, peirce_factor};
use ftx_pattern::material_calibration::Partition;
use serde::{Deserialize, Serialize};

use super::experiment::{Controls, Fixture, invalid, solve_law_with_solver};
use crate::{Membrane, Solver};

/// Versioned schema for Fisher-information experimental design requests.
pub const DOE_DESIGN_SCHEMA: &str = "ftx-doe-design/1";
/// Versioned schema for Fisher-information experimental design reports.
pub const DOE_REPORT_SCHEMA: &str = "ftx-doe-report/1";

const MEMBRANE_NAMES: [&str; 4] = [
    "warp_stiffness",
    "weft_stiffness",
    "poisson_warp_weft",
    "shear_stiffness",
];

const ALL_SEVEN_NAMES: [&str; 7] = [
    "warp_stiffness",
    "weft_stiffness",
    "poisson_warp_weft",
    "shear_stiffness",
    "bending_rigidity",
    "friction_skin",
    "friction_self",
];

/// One planned load/extension station on a clamped strip cut.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StripStationSpec {
    /// Prescribed grip extension fraction (`delta_L / L_0`, strictly positive).
    pub extension_fraction: f64,
    /// Expected force measurement noise standard deviation in newtons (`> 0`).
    pub force_sigma_n: f64,
    /// Optional expected mid-gauge transverse width photo measurement sigma in metres (`> 0`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width_sigma_m: Option<f64>,
}

/// One planned directional strip cut in a candidate protocol.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StripCutSpec {
    /// Cut identifier (e.g. `"warp_0deg"`, `"weft_90deg"`, `"bias_45deg"`).
    pub id: String,
    /// Actual strip geometry, warp axis orientation, and FE mesh density.
    pub fixture: Fixture,
    /// Planned extension stations along this cut.
    pub stations: Vec<StripStationSpec>,
}

/// Optional scalar bench protocols to extend the 4-parameter membrane Fisher analysis to all
/// 7 mechanics parameters (`warp, weft, poisson, shear, bending_rigidity, friction_skin, friction_self`).
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ScalarBenchProtocol {
    /// Nominal areal density for Peirce cantilever sensitivity planning, kg/m².
    pub areal_kg_m2: f64,
    /// Nominal bending rigidity for planning, N·m.
    pub bending_nm: f64,
    /// Planned Peirce overhang repeat count (`0` marks bending unmeasured / rank-deficient).
    pub peirce_repeats: usize,
    /// Expected overhang reading sigma, metres (`> 0`).
    pub peirce_overhang_sigma_m: f64,
    /// Peirce incline angle in degrees (default `41.5`).
    #[serde(default = "default_peirce_angle")]
    pub peirce_angle_deg: f64,
    /// Nominal skin friction coefficient for planning.
    pub friction_skin: f64,
    /// Planned skin inclined-plane sled repeat count (`0` marks skin friction unmeasured).
    pub skin_repeats: usize,
    /// Expected slip-angle reading sigma in degrees (`> 0`).
    pub skin_angle_sigma_deg: f64,
    /// Nominal self-contact friction coefficient for planning.
    pub friction_self: f64,
    /// Planned self inclined-plane sled repeat count (`0` marks self friction unmeasured).
    pub self_repeats: usize,
    /// Expected slip-angle reading sigma in degrees (`> 0`).
    pub self_angle_sigma_deg: f64,
}

fn default_peirce_angle() -> f64 {
    PEIRCE_ANGLE_DEG
}

fn default_max_cond() -> f64 {
    1e6
}

fn default_true() -> bool {
    true
}

/// Request to evaluate Fisher information and D-optimal additions for a candidate test protocol.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DesignRequest {
    /// Must equal `ftx-doe-design/1`.
    pub schema: String,
    /// Planning linearization point `[warp_n_m, weft_n_m, poisson_warp_weft, shear_n_m]`.
    /// This is a planning prior only, NEVER a measured material record.
    pub nominal_membrane: [f64; 4],
    /// Candidate clamped-strip cuts and load stations.
    pub cuts: Vec<StripCutSpec>,
    /// Optional scalar bench channels to analyze the complete 7-parameter mechanics Fisher matrix.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scalar_bench: Option<ScalarBenchProtocol>,
    /// Production FE strip solver controls.
    #[serde(default)]
    pub controls: Controls,
    /// Maximum condition number on the relative Fisher matrix to declare full identifiability.
    #[serde(default = "default_max_cond")]
    pub max_condition_number: f64,
    /// Evaluate candidate minimal additions and rank by D-optimality gain.
    #[serde(default = "default_true")]
    pub recommend_additional_steps: bool,
}

/// Per-parameter Cramér–Rao lower bound entry.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ParameterCrlb {
    /// Canonical parameter name.
    pub parameter: String,
    /// Planning linearization value used to evaluate local sensitivity.
    pub nominal_value: f64,
    /// Raw Fisher diagonal entry `F_{ii}`.
    pub fisher_diagonal: f64,
    /// Physical Cramér–Rao lower bound `sqrt((F^{-1})_{ii})` when full rank (`None` when singular).
    pub cramer_rao_sigma: Option<f64>,
    /// Relative CRLB `cramer_rao_sigma / |nominal_value|` when full rank.
    pub relative_crlb: Option<f64>,
    /// True when the parameter is well-excited and not dominated by a weak/null mode.
    pub identifiable: bool,
}

/// One nullspace or near-nullspace mode of the relative Fisher matrix.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct UnidentifiableMode {
    /// Eigenvalue of the relative Fisher matrix along this direction.
    pub eigenvalue: f64,
    /// Ratio of this eigenvalue to the maximum relative Fisher eigenvalue.
    pub ratio_to_max_eigenvalue: f64,
    /// Dominant `(parameter_name, loading)` pairs in this unidentifiable direction.
    pub loadings: Vec<(String, f64)>,
}

/// One candidate incremental bench experiment scored by exact D-optimality gain.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct RecommendedAddition {
    /// Stable candidate action identifier.
    pub id: String,
    /// Human-readable recommendation describing the minimal cut/measurement to add.
    pub description: String,
    /// Numerical rank before adding this step.
    pub rank_before: usize,
    /// Numerical rank after adding this step.
    pub rank_after: usize,
    /// Whether the protocol achieves full identifiability after adding this step.
    pub identifiable_after: bool,
    /// D-optimality gain `Delta log det(F_rel + 1e-9 I)`.
    pub delta_regularized_log_det: f64,
    /// Exact relative `log det(F_rel)` after adding this step when full rank.
    pub relative_log_det_after: Option<f64>,
    /// Relative condition number after adding this step when full rank.
    pub condition_number_after: Option<f64>,
}

/// Complete Fisher-information experimental design diagnostic report.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DesignReport {
    /// Schema identifier (`ftx-doe-report/1`).
    pub schema: String,
    /// SHA-256 digest of the canonical serialized request.
    pub request_sha256: String,
    /// Number of target mechanical parameters (`4` membrane-only or `7` full mechanics).
    pub parameter_count: usize,
    /// Total scalar observation channels included in `F = J^T Sigma^{-1} J`.
    pub observation_channels: usize,
    /// Numerical rank of the relative Fisher matrix.
    pub rank: usize,
    /// True when full rank and relative condition number is within `max_condition_number`.
    pub identifiable: bool,
    /// Physical `log det(F)` when full rank.
    pub raw_log_det_f: Option<f64>,
    /// Dimensionless relative `log det(diag(theta) F diag(theta))` when full rank.
    pub relative_log_det_f: Option<f64>,
    /// Regularized relative `log det(F_rel + 1e-9 I)` used for D-optimal ranking.
    pub regularized_relative_log_det_f: f64,
    /// Relative Fisher condition number `lambda_max / lambda_min` when full rank.
    pub relative_condition_number: Option<f64>,
    /// Descending eigenvalues of the relative Fisher matrix.
    pub relative_eigenvalues: Vec<f64>,
    /// Exact physical Fisher information matrix `F = J^T Sigma^{-1} J`.
    pub fisher_matrix: Vec<Vec<f64>>,
    /// Per-parameter Cramér–Rao lower bounds and identifiability flags.
    pub parameters: Vec<ParameterCrlb>,
    /// Detected nullspace or ill-conditioned parameter combinations.
    pub unidentifiable_combinations: Vec<UnidentifiableMode>,
    /// Ranked minimal D-optimal protocol additions.
    pub recommended_additions: Vec<RecommendedAddition>,
    /// Total gripped-strip FE forward equilibrium solves executed.
    pub forward_solves: usize,
    /// Total IFT adjoint sensitivity solves executed.
    pub adjoint_solves: usize,
    /// Always `true`: sensitivities are evaluated at a local planning prior, not measured constants.
    pub planning_prior_only: bool,
    /// Always `false`: experimental design never claims garment fit.
    pub fit_claim: bool,
    /// Always `false`: experimental design precedes physical coupon validation.
    pub empirical_validation_claim: bool,
}

/// Deterministic symmetric Jacobi eigendecomposition for small matrices (`n <= 7`).
/// Returns `(eigenvalues_desc, eigenvectors_cols_desc)` where `v[row][col]` is eigenvector `col`.
fn symmetric_jacobi_eigen(a_in: &[Vec<f64>]) -> (Vec<f64>, Vec<Vec<f64>>) {
    let n = a_in.len();
    let mut a = a_in.to_vec();
    let mut v = vec![vec![0.0_f64; n]; n];
    for (i, row) in v.iter_mut().enumerate() {
        row[i] = 1.0;
    }
    let mut scale = 0.0_f64;
    for row in &a {
        for &val in row {
            if !val.is_finite() {
                return (vec![0.0; n], v);
            }
            scale = scale.max(val.abs());
        }
    }
    if scale == 0.0 {
        return (vec![0.0; n], v);
    }
    let tol = 1e-14 * scale;
    // Up to 300 single-pair rotations (~14 full cyclic sweeps on a 7x7 Fisher matrix).
    for _rot in 0..300 {
        let mut max_off = 0.0_f64;
        let mut p = 0usize;
        let mut q = 0usize;
        for (i, row_i) in a.iter().enumerate().take(n) {
            for (j, &a_ij) in row_i.iter().enumerate().take(n).skip(i + 1) {
                let val = a_ij.abs();
                if val > max_off {
                    max_off = val;
                    p = i;
                    q = j;
                }
            }
        }
        if !max_off.is_finite() || max_off <= tol {
            break;
        }
        let app = a[p][p];
        let aqq = a[q][q];
        let apq = a[p][q];
        let theta = 0.5 * det::atan2(2.0 * apq, aqq - app);
        let (s, c) = det::sin_cos(theta);
        for k in 0..n {
            if k != p && k != q {
                let akp = a[k][p];
                let akq = a[k][q];
                let new_kp = c * akp - s * akq;
                let new_kq = s * akp + c * akq;
                a[k][p] = new_kp;
                a[p][k] = new_kp;
                a[k][q] = new_kq;
                a[q][k] = new_kq;
            }
        }
        a[p][p] = c * c * app - 2.0 * s * c * apq + s * s * aqq;
        a[q][q] = s * s * app + 2.0 * s * c * apq + c * c * aqq;
        a[p][q] = 0.0;
        a[q][p] = 0.0;
        for row in &mut v {
            let vip = row[p];
            let viq = row[q];
            row[p] = c * vip - s * viq;
            row[q] = s * vip + c * viq;
        }
    }
    let mut order: Vec<usize> = (0..n).collect();
    order.sort_by(|&i, &j| a[j][j].total_cmp(&a[i][i]));
    let eigs: Vec<f64> = order.iter().map(|&i| a[i][i].max(0.0)).collect();
    let mut vecs = vec![vec![0.0_f64; n]; n];
    for (new_col, &old_col) in order.iter().enumerate() {
        for r in 0..n {
            vecs[r][new_col] = v[r][old_col];
        }
    }
    (eigs, vecs)
}

fn validate_nominal_membrane(nom: [f64; 4]) -> Result<Membrane, Refusal> {
    let [e1, e2, nu12, g12] = nom;
    if nom.iter().any(|v| !v.is_finite()) || e1 <= 0.0 || e2 <= 0.0 || g12 <= 0.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "nominal_membrane [warp, weft, poisson, shear] requires finite positive E1, E2, G12",
        ));
    }
    let stab = 1.0 - nu12 * nu12 * (e2 / e1);
    if !stab.is_finite() || stab <= 0.05 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            format!("nominal_membrane violates orthotropic stability (1 - nu12*nu21 = {stab:.4})"),
        ));
    }
    Ok(Membrane::orthotropic(e1, e2, nu12, g12, 1.0))
}

/// Evaluate exact weighted sensitivity rows `[d y / d E1, d y / d E2, d y / d nu12, d y / d G12] / sigma`
/// for one strip cut using the production gripped-strip FE solver + IFT adjoint pullback.
fn evaluate_cut_rows(
    cut: &StripCutSpec,
    nominal: [f64; 4],
    membrane: Membrane,
    controls: &Controls,
    forward_solves: &mut usize,
    adjoint_solves: &mut usize,
) -> Result<Vec<[f64; 4]>, Refusal> {
    if cut.id.trim().is_empty() {
        return Err(invalid("strip cut id must be non-empty"));
    }
    cut.fixture.validate()?;
    if cut.stations.is_empty() || cut.stations.len() > 16 {
        return Err(invalid(format!(
            "strip cut '{}' requires 1..=16 stations",
            cut.id
        )));
    }
    let [e1, e2, nu12, g12] = nominal;
    let [nx, ny] = cut.fixture.cells;
    let n_verts = (nx + 1) * (ny + 1);
    let zero_verts = vec![Vec3::ZERO; n_verts];
    let mut upper_weights = vec![Vec3::ZERO; n_verts];
    for (i, w) in upper_weights.iter_mut().enumerate() {
        if i / (nx + 1) == ny {
            *w = Vec3::new(0.0, 1.0, 0.0);
        }
    }
    let zeros_p = [0.0_f64; 4];

    let mut rows = Vec::new();
    let mut pullback_row = |solver: &mut Solver,
                            dj_dx: &[Vec3],
                            reaction_weights: &[Vec3],
                            sigma: f64|
     -> Result<[f64; 4], Refusal> {
        let grad = solver.membrane_parameter_gradient_with_reactions(
            dj_dx,
            reaction_weights,
            &zeros_p,
            |kin, pull| {
                let a = kin.area;
                let e = kin.eff_strain;
                let w = kin.w_sep;
                pull[0] += a * e[0] * w[0];
                pull[1] += a * e[1] * w[1];
                pull[2] += a * (e[1] * w[0] + e[0] * w[1]);
                pull[3] += a * e[2] * w[2];
                Ok(())
            },
        )?;
        *adjoint_solves += 1;
        let d_ortho = crate::adjoint::orthotropic_chain_rule(
            e1,
            e2,
            nu12,
            g12,
            [
                grad.d_theta[0],
                grad.d_theta[1],
                grad.d_theta[2],
                grad.d_theta[3],
            ],
        )?;
        let out = d_ortho.map(|v| v / sigma);
        if out.iter().any(|v| !v.is_finite()) {
            return Err(invalid("DOE adjoint sensitivity overflow"));
        }
        Ok(out)
    };

    for st in &cut.stations {
        if !st.extension_fraction.is_finite()
            || st.extension_fraction <= 0.0
            || st.extension_fraction >= 1.0
        {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!(
                    "cut '{}' extension_fraction {} must lie in (0, 1)",
                    cut.id, st.extension_fraction
                ),
            ));
        }
        if !st.force_sigma_n.is_finite() || st.force_sigma_n <= 0.0 {
            return Err(Refusal::new(
                RefusalCode::OutOfRange,
                format!("cut '{}' force_sigma_n must be finite and positive", cut.id),
            ));
        }
        let (_state, mut solver) = solve_law_with_solver(
            &cut.fixture,
            membrane,
            None,
            None,
            st.extension_fraction,
            controls,
        )?;
        *forward_solves += 1;
        rows.push(pullback_row(
            &mut solver,
            &zero_verts,
            &upper_weights,
            st.force_sigma_n,
        )?);
        if let Some(sig_w) = st.width_sigma_m {
            if !sig_w.is_finite() || sig_w <= 0.0 {
                return Err(Refusal::new(
                    RefusalCode::OutOfRange,
                    format!("cut '{}' width_sigma_m must be finite and positive", cut.id),
                ));
            }
            let mid = (ny / 2) * (nx + 1);
            let chord = solver.x[mid + nx] - solver.x[mid];
            let dist = chord.norm();
            if !dist.is_finite() || dist <= 0.0 {
                return Err(invalid("degenerate mid-gauge width in DOE adjoint"));
            }
            let unit = chord / dist;
            let mut dj_dx = vec![Vec3::ZERO; n_verts];
            dj_dx[mid + nx] = unit;
            dj_dx[mid] = -unit;
            rows.push(pullback_row(&mut solver, &dj_dx, &zero_verts, sig_w)?);
        }
    }
    Ok(rows)
}

fn scalar_bench_fisher_diagonals(sb: &ScalarBenchProtocol) -> Result<[f64; 3], Refusal> {
    if ![
        sb.areal_kg_m2,
        sb.bending_nm,
        sb.peirce_overhang_sigma_m,
        sb.peirce_angle_deg,
        sb.friction_skin,
        sb.skin_angle_sigma_deg,
        sb.friction_self,
        sb.self_angle_sigma_deg,
    ]
    .iter()
    .all(|v| v.is_finite())
        || sb.areal_kg_m2 <= 0.0
        || sb.bending_nm <= 0.0
        || sb.peirce_overhang_sigma_m <= 0.0
        || !(30.0..=60.0).contains(&sb.peirce_angle_deg)
        || sb.friction_skin < 0.0
        || sb.skin_angle_sigma_deg <= 0.0
        || sb.friction_self < 0.0
        || sb.self_angle_sigma_deg <= 0.0
    {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "scalar_bench parameters and measurement sigmas must be finite and positive",
        ));
    }
    let pf = peirce_factor(sb.peirce_angle_deg);
    let lo = det::cbrt(sb.bending_nm / (sb.areal_kg_m2 * GRAVITY_M_S2)) / pf;
    let dlo_dg = lo / (3.0 * sb.bending_nm);
    let f_bend = (sb.peirce_repeats as f64) * (dlo_dg / sb.peirce_overhang_sigma_m).powi(2);

    let deg_to_rad = std::f64::consts::PI / 180.0;
    let dth_dmu_skin = 1.0 / (1.0 + sb.friction_skin * sb.friction_skin);
    let f_skin =
        (sb.skin_repeats as f64) * (dth_dmu_skin / (sb.skin_angle_sigma_deg * deg_to_rad)).powi(2);

    let dth_dmu_self = 1.0 / (1.0 + sb.friction_self * sb.friction_self);
    let f_self =
        (sb.self_repeats as f64) * (dth_dmu_self / (sb.self_angle_sigma_deg * deg_to_rad)).powi(2);

    Ok([f_bend, f_skin, f_self])
}

struct SpectralSummary {
    rank: usize,
    identifiable: bool,
    raw_log_det: Option<f64>,
    rel_log_det: Option<f64>,
    reg_rel_log_det: f64,
    rel_cond: Option<f64>,
    rel_eigs: Vec<f64>,
    parameters: Vec<ParameterCrlb>,
    unidentifiable_modes: Vec<UnidentifiableMode>,
}

fn summarize_fisher(
    f_raw: &[Vec<f64>],
    names: &[&str],
    nominals: &[f64],
    max_cond: f64,
) -> SpectralSummary {
    let n = names.len();
    let scales: Vec<f64> = nominals.iter().map(|&v| v.abs().max(1e-3)).collect();
    let mut f_rel = vec![vec![0.0_f64; n]; n];
    for i in 0..n {
        for j in 0..n {
            f_rel[i][j] = scales[i] * f_raw[i][j] * scales[j];
        }
    }
    let (eigs, vecs) = symmetric_jacobi_eigen(&f_rel);
    let max_eig = eigs.first().copied().unwrap_or(0.0);
    let tol = (1e-8 * max_eig).max(1e-12);
    let rank = eigs.iter().filter(|&&e| e > tol).count();
    let reg_rel_log_det: f64 = eigs.iter().map(|&e| det::ln(e + 1e-9)).sum();

    let (rel_log_det, raw_log_det, rel_cond, inv_rel) = if rank == n && max_eig > 0.0 {
        let min_eig = eigs[n - 1];
        let cond = max_eig / min_eig;
        let rld: f64 = eigs.iter().map(|&e| det::ln(e)).sum();
        let scale_log: f64 = scales.iter().map(|&s| det::ln(s)).sum();
        let raw_ld = rld - 2.0 * scale_log;
        let mut inv = vec![vec![0.0_f64; n]; n];
        for i in 0..n {
            for j in 0..n {
                let mut sum = 0.0;
                for k in 0..n {
                    sum += vecs[i][k] * vecs[j][k] / eigs[k];
                }
                inv[i][j] = sum;
            }
        }
        (Some(rld), Some(raw_ld), Some(cond), Some(inv))
    } else {
        (None, None, None, None)
    };
    let identifiable = rank == n && rel_cond.is_some_and(|c| c <= max_cond);

    let mut unidentifiable_modes = Vec::new();
    let weak_tol = (1e-6 * max_eig).max(1e-12);
    for (k, &eig) in eigs.iter().enumerate() {
        if eig <= weak_tol || (rel_cond.is_some_and(|c| c > max_cond) && eig < max_eig / max_cond) {
            let mut loadings: Vec<(String, f64)> = (0..n)
                .map(|i| (names[i].to_owned(), vecs[i][k]))
                .filter(|(_, w)| w.abs() >= 0.05)
                .collect();
            loadings.sort_by(|a, b| b.1.abs().total_cmp(&a.1.abs()));
            unidentifiable_modes.push(UnidentifiableMode {
                eigenvalue: eig,
                ratio_to_max_eigenvalue: if max_eig > 0.0 { eig / max_eig } else { 0.0 },
                loadings,
            });
        }
    }

    let parameters: Vec<ParameterCrlb> = (0..n)
        .map(|i| {
            let (sigma, rel) = match &inv_rel {
                Some(inv) if inv[i][i].is_finite() && inv[i][i] >= 0.0 => {
                    let rel_s = det::sqrt(inv[i][i]);
                    (Some(scales[i] * rel_s), Some(rel_s))
                }
                _ => (None, None),
            };
            let param_ident = sigma.is_some()
                && !unidentifiable_modes.iter().any(|m| {
                    m.loadings
                        .iter()
                        .any(|(name, load)| name == names[i] && load.abs() >= 0.35)
                });
            ParameterCrlb {
                parameter: names[i].to_owned(),
                nominal_value: nominals[i],
                fisher_diagonal: f_raw[i][i],
                cramer_rao_sigma: sigma,
                relative_crlb: rel,
                identifiable: param_ident,
            }
        })
        .collect();

    SpectralSummary {
        rank,
        identifiable,
        raw_log_det,
        rel_log_det,
        reg_rel_log_det,
        rel_cond,
        rel_eigs: eigs,
        parameters,
        unidentifiable_modes,
    }
}

fn add_membrane_rows_to_fisher(f: &mut [Vec<f64>], rows: &[[f64; 4]]) {
    for row in rows {
        for i in 0..4 {
            for j in 0..4 {
                f[i][j] += row[i] * row[j];
            }
        }
    }
}

/// Analyze a candidate textile bench protocol's Fisher information `F = J^T Sigma^{-1} J`,
/// Cramér–Rao lower bounds, unidentifiable parameter combinations, and ranked minimal D-optimal
/// additions before cutting swatches.
///
/// # Errors
/// Refuses invalid schema, unstable nominal prior, degenerate fixtures, or non-positive sigmas.
pub fn analyze_design(req: &DesignRequest) -> Result<DesignReport, Refusal> {
    if req.schema != DOE_DESIGN_SCHEMA {
        return Err(invalid(format!(
            "unsupported DOE design schema '{}'; expected '{DOE_DESIGN_SCHEMA}'",
            req.schema
        )));
    }
    if !req.max_condition_number.is_finite() || req.max_condition_number <= 1.0 {
        return Err(Refusal::new(
            RefusalCode::OutOfRange,
            "max_condition_number must be finite and > 1.0",
        ));
    }
    if req.cuts.len() > 24 {
        return Err(invalid("DOE design supports at most 24 strip cuts"));
    }
    let membrane = validate_nominal_membrane(req.nominal_membrane)?;
    let req_bytes = serde_json::to_vec(req).map_err(|e| invalid(e.to_string()))?;
    let request_sha256 = sha256_hex(&req_bytes);

    let (names, nominals): (&[&str], Vec<f64>) = match &req.scalar_bench {
        Some(sb) => (
            &ALL_SEVEN_NAMES,
            vec![
                req.nominal_membrane[0],
                req.nominal_membrane[1],
                req.nominal_membrane[2],
                req.nominal_membrane[3],
                sb.bending_nm,
                sb.friction_skin.max(0.05),
                sb.friction_self.max(0.05),
            ],
        ),
        None => (&MEMBRANE_NAMES, req.nominal_membrane.to_vec()),
    };
    let n = names.len();
    let mut f_raw = vec![vec![0.0_f64; n]; n];
    let mut forward_solves = 0usize;
    let mut adjoint_solves = 0usize;
    let mut obs_channels = 0usize;

    for cut in &req.cuts {
        let rows = evaluate_cut_rows(
            cut,
            req.nominal_membrane,
            membrane,
            &req.controls,
            &mut forward_solves,
            &mut adjoint_solves,
        )?;
        obs_channels += rows.len();
        add_membrane_rows_to_fisher(&mut f_raw, &rows);
    }

    if let Some(sb) = &req.scalar_bench {
        let diags = scalar_bench_fisher_diagonals(sb)?;
        f_raw[4][4] += diags[0];
        f_raw[5][5] += diags[1];
        f_raw[6][6] += diags[2];
        obs_channels += sb.peirce_repeats + sb.skin_repeats + sb.self_repeats;
    }

    let base = summarize_fisher(&f_raw, names, &nominals, req.max_condition_number);
    let mut recommended_additions = Vec::new();

    if req.recommend_additional_steps {
        let ref_fixture = req
            .cuts
            .first()
            .map(|c| c.fixture.clone())
            .unwrap_or(Fixture {
                gauge_length_m: 0.15,
                width_m: 0.05,
                warp_axis: [0.0, 1.0],
                cells: [4, 8],
            });
        let ref_force_sigma = req
            .cuts
            .first()
            .and_then(|c| c.stations.first())
            .map_or(0.05, |s| s.force_sigma_n);
        let ref_width_sigma = req
            .cuts
            .iter()
            .flat_map(|c| c.stations.iter())
            .find_map(|s| s.width_sigma_m)
            .unwrap_or(0.0002);
        let inv_sqrt2 = 1.0 / det::sqrt(2.0);
        let c30 = det::cos(30.0 * std::f64::consts::PI / 180.0);
        let s30 = det::sin(30.0 * std::f64::consts::PI / 180.0);

        let strip_candidates: Vec<(&str, &str, StripCutSpec)> = vec![
            (
                "add_bias_45deg_strip",
                "Add a 45 deg bias clamped strip (3% and 6% grip extension, force + mid-width) to excite shear_stiffness G12",
                StripCutSpec {
                    id: "cand_bias_45".into(),
                    fixture: Fixture {
                        warp_axis: [inv_sqrt2, inv_sqrt2],
                        ..ref_fixture.clone()
                    },
                    stations: vec![
                        StripStationSpec {
                            extension_fraction: 0.03,
                            force_sigma_n: ref_force_sigma,
                            width_sigma_m: Some(ref_width_sigma),
                        },
                        StripStationSpec {
                            extension_fraction: 0.06,
                            force_sigma_n: ref_force_sigma,
                            width_sigma_m: Some(ref_width_sigma),
                        },
                    ],
                },
            ),
            (
                "add_warp_0deg_width_photo",
                "Add mid-gauge transverse width photo measurement on a 0 deg warp strip (3% and 6% extension) to identify poisson_warp_weft",
                StripCutSpec {
                    id: "cand_warp_0_width".into(),
                    fixture: Fixture {
                        warp_axis: [0.0, 1.0],
                        ..ref_fixture.clone()
                    },
                    stations: vec![
                        StripStationSpec {
                            extension_fraction: 0.03,
                            force_sigma_n: ref_force_sigma,
                            width_sigma_m: Some(ref_width_sigma),
                        },
                        StripStationSpec {
                            extension_fraction: 0.06,
                            force_sigma_n: ref_force_sigma,
                            width_sigma_m: Some(ref_width_sigma),
                        },
                    ],
                },
            ),
            (
                "add_weft_90deg_strip",
                "Add a 90 deg weft clamped strip (3% and 6% grip extension, force + mid-width) to identify weft_stiffness E2",
                StripCutSpec {
                    id: "cand_weft_90".into(),
                    fixture: Fixture {
                        warp_axis: [1.0, 0.0],
                        ..ref_fixture.clone()
                    },
                    stations: vec![
                        StripStationSpec {
                            extension_fraction: 0.03,
                            force_sigma_n: ref_force_sigma,
                            width_sigma_m: Some(ref_width_sigma),
                        },
                        StripStationSpec {
                            extension_fraction: 0.06,
                            force_sigma_n: ref_force_sigma,
                            width_sigma_m: Some(ref_width_sigma),
                        },
                    ],
                },
            ),
            (
                "add_offaxis_30deg_strip",
                "Add a 30 deg off-axis clamped strip (3% and 6% extension) to tighten shear-warp coupling conditioning",
                StripCutSpec {
                    id: "cand_offaxis_30".into(),
                    fixture: Fixture {
                        warp_axis: [s30, c30],
                        ..ref_fixture
                    },
                    stations: vec![
                        StripStationSpec {
                            extension_fraction: 0.03,
                            force_sigma_n: ref_force_sigma,
                            width_sigma_m: None,
                        },
                        StripStationSpec {
                            extension_fraction: 0.06,
                            force_sigma_n: ref_force_sigma,
                            width_sigma_m: None,
                        },
                    ],
                },
            ),
        ];

        for (cid, desc, cut_spec) in strip_candidates {
            let rows = evaluate_cut_rows(
                &cut_spec,
                req.nominal_membrane,
                membrane,
                &req.controls,
                &mut forward_solves,
                &mut adjoint_solves,
            )?;
            let mut f_trial = f_raw.clone();
            add_membrane_rows_to_fisher(&mut f_trial, &rows);
            let after = summarize_fisher(&f_trial, names, &nominals, req.max_condition_number);
            recommended_additions.push(RecommendedAddition {
                id: cid.to_owned(),
                description: desc.to_owned(),
                rank_before: base.rank,
                rank_after: after.rank,
                identifiable_after: after.identifiable,
                delta_regularized_log_det: after.reg_rel_log_det - base.reg_rel_log_det,
                relative_log_det_after: after.rel_log_det,
                condition_number_after: after.rel_cond,
            });
        }

        if let Some(sb) = &req.scalar_bench {
            // Check scalar bench additions whenever any scalar channel has 0 planned repeats.
            let scalar_cands = [
                (
                    sb.peirce_repeats == 0,
                    "add_peirce_41_5deg_overhang",
                    "Add 5 ASTM D1388 Peirce 41.5 deg cantilever overhang repeats to identify bending_rigidity",
                    4usize,
                    ScalarBenchProtocol {
                        peirce_repeats: 5,
                        ..sb.clone()
                    },
                ),
                (
                    sb.skin_repeats == 0,
                    "add_inclined_plane_skin_friction",
                    "Add 5 inclined-plane slip-angle repeats on body/form counterface to identify friction_skin",
                    5usize,
                    ScalarBenchProtocol {
                        skin_repeats: 5,
                        ..sb.clone()
                    },
                ),
                (
                    sb.self_repeats == 0,
                    "add_inclined_plane_self_friction",
                    "Add 5 fabric-on-fabric inclined-plane slip-angle repeats to identify friction_self",
                    6usize,
                    ScalarBenchProtocol {
                        self_repeats: 5,
                        ..sb.clone()
                    },
                ),
            ];
            for (needed, cid, desc, idx, trial_sb) in scalar_cands {
                if !needed {
                    continue;
                }
                let diags = scalar_bench_fisher_diagonals(&trial_sb)?;
                let mut f_trial = f_raw.clone();
                f_trial[idx][idx] += diags[idx - 4];
                let after = summarize_fisher(&f_trial, names, &nominals, req.max_condition_number);
                recommended_additions.push(RecommendedAddition {
                    id: cid.to_owned(),
                    description: desc.to_owned(),
                    rank_before: base.rank,
                    rank_after: after.rank,
                    identifiable_after: after.identifiable,
                    delta_regularized_log_det: after.reg_rel_log_det - base.reg_rel_log_det,
                    relative_log_det_after: after.rel_log_det,
                    condition_number_after: after.rel_cond,
                });
            }
        }

        recommended_additions.sort_by(|a, b| {
            let rg_a = a.rank_after.saturating_sub(a.rank_before);
            let rg_b = b.rank_after.saturating_sub(b.rank_before);
            rg_b.cmp(&rg_a)
                .then_with(|| {
                    b.delta_regularized_log_det
                        .total_cmp(&a.delta_regularized_log_det)
                })
                .then_with(|| a.id.cmp(&b.id))
        });
    }

    Ok(DesignReport {
        schema: DOE_REPORT_SCHEMA.into(),
        request_sha256,
        parameter_count: n,
        observation_channels: obs_channels,
        rank: base.rank,
        identifiable: base.identifiable,
        raw_log_det_f: base.raw_log_det,
        relative_log_det_f: base.rel_log_det,
        regularized_relative_log_det_f: base.reg_rel_log_det,
        relative_condition_number: base.rel_cond,
        relative_eigenvalues: base.rel_eigs,
        fisher_matrix: f_raw,
        parameters: base.parameters,
        unidentifiable_combinations: base.unidentifiable_modes,
        recommended_additions,
        forward_solves,
        adjoint_solves,
        planning_prior_only: true,
        fit_claim: false,
        empirical_validation_claim: false,
    })
}

/// Diagnose the Fisher information and D-optimal next step of an existing `ftx-strip-calibration/1`
/// FIT protocol directly (e.g. catching 2-axis Sperl `SJ1` warp/weft-only shear unidentifiability).
///
/// # Errors
/// Refuses invalid scalar bounds or non-scalar strip inputs lacking `[E1, E2, nu12, G12]` bounds.
pub fn analyze_strip_fit_input(input: &super::fit::Input) -> Result<DesignReport, Refusal> {
    if input.parameter_bounds.len() < 4 {
        return Err(invalid(
            "analyze_strip_fit_input requires 4 scalar orthotropic parameter_bounds [warp, weft, poisson, shear]",
        ));
    }
    let mid = |b: [f64; 2]| 0.5 * (b[0] + b[1]);
    let nominal = [
        mid(input.parameter_bounds[0]),
        mid(input.parameter_bounds[1]),
        mid(input.parameter_bounds[2]),
        mid(input.parameter_bounds[3]),
    ];
    let cuts: Vec<StripCutSpec> = input
        .experiments
        .iter()
        .filter(|e| e.partition == Partition::Fit)
        .map(|e| StripCutSpec {
            id: e.id.clone(),
            fixture: e.fixture.clone(),
            stations: e
                .observations
                .iter()
                .map(|o| StripStationSpec {
                    extension_fraction: o.extension_fraction,
                    force_sigma_n: o.scale_n,
                    width_sigma_m: o.mid_width.as_ref().map(|w| w.scale_m),
                })
                .collect(),
        })
        .collect();
    let req = DesignRequest {
        schema: DOE_DESIGN_SCHEMA.into(),
        nominal_membrane: nominal,
        cuts,
        scalar_bench: None,
        controls: input.controls.clone(),
        max_condition_number: 1e6,
        recommend_additional_steps: true,
    };
    analyze_design(&req)
}

/// Build a planning `DesignRequest` from a [`ftx_pattern::material_bench_kit::BenchKitRequest`]
/// using clearly flagged planning-nominal stiffnesses (never a measured material claim).
#[must_use]
pub fn design_from_bench_kit_request(
    req: &ftx_pattern::material_bench_kit::BenchKitRequest,
) -> DesignRequest {
    let w_m = req.strip_width_mm * 1e-3;
    let g_m = req.strip_gauge_mm * 1e-3;
    let inv_sqrt2 = 1.0 / det::sqrt(2.0);
    let mut cuts = vec![
        StripCutSpec {
            id: "warp_0deg".into(),
            fixture: Fixture {
                gauge_length_m: g_m,
                width_m: w_m,
                warp_axis: [0.0, 1.0],
                cells: [4, 8],
            },
            stations: vec![
                StripStationSpec {
                    extension_fraction: 0.03,
                    force_sigma_n: 0.05,
                    width_sigma_m: Some(0.0002),
                },
                StripStationSpec {
                    extension_fraction: 0.06,
                    force_sigma_n: 0.05,
                    width_sigma_m: Some(0.0002),
                },
            ],
        },
        StripCutSpec {
            id: "weft_90deg".into(),
            fixture: Fixture {
                gauge_length_m: g_m,
                width_m: w_m,
                warp_axis: [1.0, 0.0],
                cells: [4, 8],
            },
            stations: vec![
                StripStationSpec {
                    extension_fraction: 0.03,
                    force_sigma_n: 0.05,
                    width_sigma_m: Some(0.0002),
                },
                StripStationSpec {
                    extension_fraction: 0.06,
                    force_sigma_n: 0.05,
                    width_sigma_m: Some(0.0002),
                },
            ],
        },
    ];
    if req.include_bias_45 {
        cuts.push(StripCutSpec {
            id: "bias_45deg".into(),
            fixture: Fixture {
                gauge_length_m: g_m,
                width_m: w_m,
                warp_axis: [inv_sqrt2, inv_sqrt2],
                cells: [4, 8],
            },
            stations: vec![
                StripStationSpec {
                    extension_fraction: 0.03,
                    force_sigma_n: 0.05,
                    width_sigma_m: None,
                },
                StripStationSpec {
                    extension_fraction: 0.06,
                    force_sigma_n: 0.05,
                    width_sigma_m: None,
                },
            ],
        });
    }
    DesignRequest {
        schema: DOE_DESIGN_SCHEMA.into(),
        nominal_membrane: [1000.0, 800.0, 0.25, 200.0],
        cuts,
        scalar_bench: Some(ScalarBenchProtocol {
            areal_kg_m2: 0.20,
            bending_nm: 3.0e-5,
            peirce_repeats: req.min_repeats,
            peirce_overhang_sigma_m: 0.001,
            peirce_angle_deg: PEIRCE_ANGLE_DEG,
            friction_skin: 0.40,
            skin_repeats: req.min_repeats,
            skin_angle_sigma_deg: 0.5,
            friction_self: 0.50,
            self_repeats: req.min_repeats,
            self_angle_sigma_deg: 0.5,
        }),
        controls: Controls::default(),
        max_condition_number: 1e6,
        recommend_additional_steps: true,
    }
}

/// Build a construction-specific 7-parameter planning `DesignRequest` from a Plan §25.1
/// [`ftx_pattern::material_bench_kit::Plan25TrioSpec`].
///
/// Uses the archetype's planning-only nominal stiffness/friction priors and recommended strain
/// stations; never constitutes a measured material claim (`planning_prior_only: true`).
#[must_use]
pub fn design_from_plan_25_spec(
    spec: &ftx_pattern::material_bench_kit::Plan25TrioSpec,
) -> DesignRequest {
    let req = &spec.request;
    let w_m = req.strip_width_mm * 1e-3;
    let g_m = req.strip_gauge_mm * 1e-3;
    let inv_sqrt2 = 1.0 / det::sqrt(2.0);
    // Scale force measurement noise realistically to each archetype's load range (~0.5% of max).
    let peak_strain = spec
        .recommended_strain_stations
        .iter()
        .copied()
        .fold(0.03_f64, f64::max);
    let force_sigma_n = (spec.planning_nominal_membrane[0] * w_m * peak_strain * 0.005).max(0.02);
    let stations_with_width = |with_width: bool| -> Vec<StripStationSpec> {
        spec.recommended_strain_stations
            .iter()
            .map(|&ext| StripStationSpec {
                extension_fraction: ext,
                force_sigma_n,
                width_sigma_m: if with_width { Some(0.0002) } else { None },
            })
            .collect()
    };
    let mut cuts = vec![
        StripCutSpec {
            id: "axis_0deg".into(),
            fixture: Fixture {
                gauge_length_m: g_m,
                width_m: w_m,
                warp_axis: [0.0, 1.0],
                cells: [4, 8],
            },
            stations: stations_with_width(true),
        },
        StripCutSpec {
            id: "axis_90deg".into(),
            fixture: Fixture {
                gauge_length_m: g_m,
                width_m: w_m,
                warp_axis: [1.0, 0.0],
                cells: [4, 8],
            },
            stations: stations_with_width(true),
        },
    ];
    if req.include_bias_45 {
        cuts.push(StripCutSpec {
            id: "bias_45deg".into(),
            fixture: Fixture {
                gauge_length_m: g_m,
                width_m: w_m,
                warp_axis: [inv_sqrt2, inv_sqrt2],
                cells: [4, 8],
            },
            stations: stations_with_width(false),
        });
    }
    DesignRequest {
        schema: DOE_DESIGN_SCHEMA.into(),
        nominal_membrane: spec.planning_nominal_membrane,
        cuts,
        scalar_bench: Some(ScalarBenchProtocol {
            areal_kg_m2: spec.planning_areal_kg_m2,
            bending_nm: spec.planning_bending_nm,
            peirce_repeats: req.min_repeats,
            peirce_overhang_sigma_m: 0.001,
            peirce_angle_deg: PEIRCE_ANGLE_DEG,
            friction_skin: spec.planning_friction_skin,
            skin_repeats: req.min_repeats,
            skin_angle_sigma_deg: 0.5,
            friction_self: spec.planning_friction_self,
            self_repeats: req.min_repeats,
            self_angle_sigma_deg: 0.5,
        }),
        controls: Controls::default(),
        max_condition_number: 1e6,
        recommend_additional_steps: true,
    }
}

/// Evaluate exact 7-parameter Fisher D-optimal identifiability on all three Plan §25.1 archetypes
/// (`woven_linen`, `bovine_leather`, `performance_knit`).
///
/// # Errors
/// Refuses if any archetype fails design analysis or fails to achieve full 7/7 identifiability.
pub fn check_plan_25_trio_designs() -> Result<Vec<(String, DesignReport)>, Refusal> {
    let mut out = Vec::with_capacity(3);
    for spec in ftx_pattern::material_bench_kit::plan_25_trio_specs() {
        let _ = ftx_pattern::material_bench_kit::generate_bench_kit(&spec.request)?;
        let design = design_from_plan_25_spec(&spec);
        let report = analyze_design(&design)?;
        if report.parameter_count != 7 || report.rank != 7 || !report.identifiable {
            return Err(invalid(format!(
                "Plan 25 trio preset '{}' failed 7/7 Fisher identifiability (rank={}/{}, identifiable={})",
                spec.archetype, report.rank, report.parameter_count, report.identifiable
            )));
        }
        out.push((spec.archetype, report));
    }
    Ok(out)
}

/// Dispatch JSON input for `--check-design` across `ftx-doe-design/1`, `ftx-strip-calibration/1`,
/// a Plan §25.1 archetype preset (`{"preset":"woven_linen"|"bovine_leather"|"performance_knit"}`),
/// or a [`ftx_pattern::material_bench_kit::BenchKitRequest`].
///
/// # Errors
/// Refuses invalid JSON or unsupported request schema.
pub fn analyze_design_json(raw: &str) -> Result<DesignReport, Refusal> {
    let val: serde_json::Value = serde_json::from_str(raw).map_err(|e| invalid(e.to_string()))?;
    if let Some(preset) = val.get("preset").and_then(serde_json::Value::as_str) {
        let spec = ftx_pattern::material_bench_kit::plan_25_trio_spec_by_key(preset)
            .ok_or_else(|| {
                invalid(format!(
                    "unknown design-check preset '{preset}'; expected 'woven_linen', 'bovine_leather', or 'performance_knit'"
                ))
            })?;
        let _ = ftx_pattern::material_bench_kit::generate_bench_kit(&spec.request)?;
        let design = design_from_plan_25_spec(&spec);
        return analyze_design(&design);
    }
    match val.get("schema").and_then(serde_json::Value::as_str) {
        Some(DOE_DESIGN_SCHEMA) => {
            let req: DesignRequest =
                serde_json::from_value(val).map_err(|e| invalid(e.to_string()))?;
            analyze_design(&req)
        }
        Some("ftx-strip-calibration/1") => {
            let input: super::fit::Input =
                serde_json::from_value(val).map_err(|e| invalid(e.to_string()))?;
            analyze_strip_fit_input(&input)
        }
        None => {
            let req: ftx_pattern::material_bench_kit::BenchKitRequest =
                serde_json::from_value(val).map_err(|e| invalid(e.to_string()))?;
            // Validate the bench-kit request first (PII, geometry, ISO date, repeats).
            let _ = ftx_pattern::material_bench_kit::generate_bench_kit(&req)?;
            let design = design_from_bench_kit_request(&req);
            analyze_design(&design)
        }
        Some(other) => Err(invalid(format!(
            "unsupported design-check schema '{other}'; expected '{DOE_DESIGN_SCHEMA}', 'ftx-strip-calibration/1', or a bench-kit request"
        ))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(warp_axis: [f64; 2]) -> Fixture {
        Fixture {
            gauge_length_m: 0.15,
            width_m: 0.05,
            warp_axis,
            cells: [4, 8],
        }
    }

    #[test]
    fn fisher_detects_rank_deficient_two_axis_protocol_and_recommends_45deg_bias() {
        // 2-axis protocol (0 deg warp + 90 deg weft only, WITH mid-width -> E1, E2, nu12 excited, G12 NOT excited!).
        let req_2axis = DesignRequest {
            schema: DOE_DESIGN_SCHEMA.into(),
            nominal_membrane: [1200.0, 900.0, 0.25, 220.0],
            cuts: vec![
                StripCutSpec {
                    id: "warp_0deg".into(),
                    fixture: fixture([0.0, 1.0]),
                    stations: vec![
                        StripStationSpec {
                            extension_fraction: 0.03,
                            force_sigma_n: 0.05,
                            width_sigma_m: Some(0.0002),
                        },
                        StripStationSpec {
                            extension_fraction: 0.06,
                            force_sigma_n: 0.05,
                            width_sigma_m: Some(0.0002),
                        },
                    ],
                },
                StripCutSpec {
                    id: "weft_90deg".into(),
                    fixture: fixture([1.0, 0.0]),
                    stations: vec![
                        StripStationSpec {
                            extension_fraction: 0.03,
                            force_sigma_n: 0.05,
                            width_sigma_m: Some(0.0002),
                        },
                        StripStationSpec {
                            extension_fraction: 0.06,
                            force_sigma_n: 0.05,
                            width_sigma_m: Some(0.0002),
                        },
                    ],
                },
            ],
            scalar_bench: None,
            controls: Controls::default(),
            max_condition_number: 1e6,
            recommend_additional_steps: true,
        };
        let rep_2 = analyze_design(&req_2axis).unwrap();
        assert!(rep_2.planning_prior_only);
        assert!(!rep_2.fit_claim);
        assert!(
            !rep_2.identifiable,
            "2-axis warp/weft protocol must NOT be shear-identifiable: {rep_2:?}"
        );
        // On a gripped strip, tiny clamp-corner shear gives tiny F_44 << F_11, so either rank < 4
        // or shear dominates the weak/unidentifiable mode with huge condition number / tiny eigenvalue.
        assert!(
            !rep_2.unidentifiable_combinations.is_empty(),
            "2-axis protocol must flag an unidentifiable/weakly-identifiable shear mode"
        );
        let weak_names: Vec<&str> = rep_2
            .unidentifiable_combinations
            .iter()
            .flat_map(|m| m.loadings.iter().map(|(k, _)| k.as_str()))
            .collect();
        assert!(
            weak_names.contains(&"shear_stiffness"),
            "weak mode must name shear_stiffness, got {weak_names:?}"
        );
        // Top D-optimal recommendation MUST be 45 deg bias strip!
        let top = rep_2
            .recommended_additions
            .first()
            .expect("must emit D-optimal recommendation");
        assert_eq!(
            top.id, "add_bias_45deg_strip",
            "expected 45 deg bias strip as top D-optimal addition, got {:?}",
            rep_2.recommended_additions
        );
        assert!(top.identifiable_after);
        assert!(top.delta_regularized_log_det > 1.0);

        // Now add the 45 deg bias strip + all 3 scalar benches -> full 7-parameter identifiability!
        let inv_sqrt2 = 1.0 / det::sqrt(2.0);
        let mut req_7 = req_2axis;
        req_7.cuts.push(StripCutSpec {
            id: "bias_45deg".into(),
            fixture: fixture([inv_sqrt2, inv_sqrt2]),
            stations: vec![
                StripStationSpec {
                    extension_fraction: 0.03,
                    force_sigma_n: 0.05,
                    width_sigma_m: Some(0.0002),
                },
                StripStationSpec {
                    extension_fraction: 0.06,
                    force_sigma_n: 0.05,
                    width_sigma_m: Some(0.0002),
                },
            ],
        });
        req_7.scalar_bench = Some(ScalarBenchProtocol {
            areal_kg_m2: 0.21,
            bending_nm: 3.5e-5,
            peirce_repeats: 5,
            peirce_overhang_sigma_m: 0.001,
            peirce_angle_deg: 41.5,
            friction_skin: 0.40,
            skin_repeats: 5,
            skin_angle_sigma_deg: 0.5,
            friction_self: 0.53,
            self_repeats: 5,
            self_angle_sigma_deg: 0.5,
        });
        let rep_7 = analyze_design(&req_7).unwrap();
        assert_eq!(rep_7.parameter_count, 7);
        assert_eq!(rep_7.rank, 7);
        assert!(
            rep_7.identifiable,
            "3-axis + 3 scalar benches must be 7-parameter identifiable: {rep_7:?}"
        );
        assert!(rep_7.raw_log_det_f.is_some());
        assert!(rep_7.relative_log_det_f.is_some());
        assert!(
            rep_7.relative_condition_number.unwrap() < 1e6,
            "unexpectedly high condition number: {:?}",
            rep_7.relative_condition_number
        );
        assert!(rep_7.parameters.iter().all(|p| {
            p.identifiable
                && p.cramer_rao_sigma.is_some()
                && p.relative_crlb.is_some_and(|r| r < 0.25)
        }));
        // Verify exact symmetry of F = J^T Sigma^{-1} J.
        for i in 0..7 {
            for j in 0..7 {
                assert!((rep_7.fisher_matrix[i][j] - rep_7.fisher_matrix[j][i]).abs() <= 1e-12);
            }
        }
    }

    #[test]
    fn seven_parameter_doe_flags_missing_scalar_friction_and_recommends_it() {
        let inv_sqrt2 = 1.0 / det::sqrt(2.0);
        let req = DesignRequest {
            schema: DOE_DESIGN_SCHEMA.into(),
            nominal_membrane: [1200.0, 900.0, 0.25, 220.0],
            cuts: vec![
                StripCutSpec {
                    id: "warp".into(),
                    fixture: fixture([0.0, 1.0]),
                    stations: vec![StripStationSpec {
                        extension_fraction: 0.04,
                        force_sigma_n: 0.05,
                        width_sigma_m: Some(0.0002),
                    }],
                },
                StripCutSpec {
                    id: "weft".into(),
                    fixture: fixture([1.0, 0.0]),
                    stations: vec![StripStationSpec {
                        extension_fraction: 0.04,
                        force_sigma_n: 0.05,
                        width_sigma_m: Some(0.0002),
                    }],
                },
                StripCutSpec {
                    id: "bias".into(),
                    fixture: fixture([inv_sqrt2, inv_sqrt2]),
                    stations: vec![StripStationSpec {
                        extension_fraction: 0.04,
                        force_sigma_n: 0.05,
                        width_sigma_m: None,
                    }],
                },
            ],
            scalar_bench: Some(ScalarBenchProtocol {
                areal_kg_m2: 0.21,
                bending_nm: 3.5e-5,
                peirce_repeats: 5,
                peirce_overhang_sigma_m: 0.001,
                peirce_angle_deg: 41.5,
                friction_skin: 0.40,
                skin_repeats: 0, // intentionally omitted!
                skin_angle_sigma_deg: 0.5,
                friction_self: 0.53,
                self_repeats: 5,
                self_angle_sigma_deg: 0.5,
            }),
            controls: Controls::default(),
            max_condition_number: 1e6,
            recommend_additional_steps: true,
        };
        let rep = analyze_design(&req).unwrap();
        assert_eq!(rep.rank, 6);
        assert!(!rep.identifiable);
        assert_eq!(
            rep.recommended_additions[0].id,
            "add_inclined_plane_skin_friction"
        );
        assert!(rep.recommended_additions[0].identifiable_after);
    }

    #[test]
    fn symmetric_jacobi_eigen_converges_on_large_scale_7x7_matrix() {
        // Dense 7x7 SPD matrix at ~1e9 Fisher-matrix scale with wide eigenvalue spread (1e9..1e1).
        // Under the old 80-rotation cap and unscaled 1e-15 cutoff, off-diagonal residual stalled.
        let n = 7usize;
        let mut q = vec![vec![0.0_f64; n]; n];
        // Build an orthogonal matrix from deterministic Householder reflections.
        for (i, row) in q.iter_mut().enumerate() {
            row[i] = 1.0;
        }
        let householder_vecs = [
            [1.0, -2.0, 0.5, 1.5, -0.75, 2.25, -1.25],
            [-0.5, 1.25, 2.0, -1.0, 1.75, -0.25, 0.75],
            [0.75, 0.5, -1.5, 2.25, 0.25, 1.0, -2.0],
        ];
        for h in &householder_vecs {
            let norm2: f64 = h.iter().map(|x| x * x).sum();
            let mut next = q.clone();
            for c in 0..n {
                let dot: f64 = (0..n).map(|r| h[r] * q[r][c]).sum();
                let factor = 2.0 * dot / norm2;
                for r in 0..n {
                    next[r][c] = q[r][c] - factor * h[r];
                }
            }
            q = next;
        }
        let target_eigs = [1.0e9, 3.0e7, 5.0e6, 2.0e5, 8.0e3, 4.0e2, 1.5e1];
        let mut a = vec![vec![0.0_f64; n]; n];
        for i in 0..n {
            for j in 0..n {
                let mut s = 0.0;
                for (k, &lam) in target_eigs.iter().enumerate() {
                    s += q[i][k] * lam * q[j][k];
                }
                a[i][j] = s;
            }
        }
        let (eigs, vecs) = symmetric_jacobi_eigen(&a);
        for (&got, &want) in eigs.iter().zip(&target_eigs) {
            let rel = (got - want).abs() / want.max(1.0);
            assert!(
                rel < 1e-6,
                "eigenvalue mismatch: got={got:.6e} want={want:.6e} rel={rel:.3e}"
            );
        }
        // Verify A * V == V * diag(eigs) and V^T * V == I.
        let mut max_res = 0.0_f64;
        for c in 0..n {
            for r in 0..n {
                let av: f64 = (0..n).map(|k| a[r][k] * vecs[k][c]).sum();
                let lv = eigs[c] * vecs[r][c];
                max_res = max_res.max((av - lv).abs());
            }
        }
        assert!(
            max_res <= 1e-11 * target_eigs[0],
            "eigen-residual too large: {max_res:.3e}"
        );
        for i in 0..n {
            for j in 0..n {
                let dot: f64 = (0..n).map(|r| vecs[r][i] * vecs[r][j]).sum();
                let expected = if i == j { 1.0 } else { 0.0 };
                assert!(
                    (dot - expected).abs() < 1e-12,
                    "eigenvectors not orthonormal at ({i},{j}): {dot}"
                );
            }
        }
    }

    #[test]
    fn plan_25_trio_designs_all_achieve_full_rank_7_of_7_and_preset_json_dispatch_works() {
        let reports = check_plan_25_trio_designs().unwrap();
        assert_eq!(reports.len(), 3);
        for (arch, rep) in &reports {
            assert_eq!(rep.parameter_count, 7, "{arch} must target 7 parameters");
            assert_eq!(rep.rank, 7, "{arch} must achieve full rank 7/7");
            assert!(rep.identifiable, "{arch} must be identifiable");
            assert!(rep.planning_prior_only);
            assert!(!rep.fit_claim);
        }
        let linen_json = analyze_design_json(r#"{"preset":"woven_linen"}"#).unwrap();
        assert_eq!(linen_json.rank, 7);
        assert!(linen_json.identifiable);
        assert!(analyze_design_json(r#"{"preset":"nonexistent"}"#).is_err());
    }
}
