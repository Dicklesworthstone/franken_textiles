//! Prescribed mesh motion with adaptive implicit cloth response (plan §9.5, §11.4).
//!
//! Each accepted substep admits the body displacement, solves against its endpoint with
//! body-relative friction, then checks the simultaneous cloth/body chord. The entire request
//! commits or refuses, including collider, velocities, friction history and solver caches.
//! This bounded continuation is not IPC's augmented-Lagrangian large-motion method.

use ftx_core::{Refusal, RefusalCode, Vec3};

use crate::collider::audit_surface;
use crate::distance::point_triangle_closest;
use crate::nearest::NearestTree;
use crate::{SolveReport, Solver};

/// Work and temporal-resolution policy. These are numerical limits, not fitted fabric data.
#[derive(Clone, Copy, Debug)]
pub struct MotionOptions {
    /// Maximum physical time per accepted substep (s).
    pub max_step_s: f64,
    /// Optional angular resolution in degrees, strictly between 0 and 90. Each cloth face's
    /// normal must stay within this angle of its substep start throughout the linear chord.
    /// Finer resolution retries the physical solve and can change the accepted trajectory.
    pub max_cloth_turn_deg: Option<f64>,
    /// Total candidate attempts, including rejected trials and subdivisions.
    pub max_trials: usize,
    /// Candidate-pair cap per swept query or body-surface audit. Overflow refuses the whole
    /// request, never truncates.
    pub max_pairs: usize,
    /// Maximum retained vertex positions across all output samples (body + cloth). When using
    /// `advance_body_with_dissipation`, each retained triangle-work scalar also consumes one
    /// vertex-equivalent unit; ordinary motion does not retain or charge those extra arrays.
    pub max_sample_vertices: usize,
    /// Newton tolerance (the units of `Solver::tol`: m/s for a dynamic step) for every substep that
    /// ends before the request does; `None` keeps the solver's own. The substep that lands on the
    /// target always converges to the solver's tolerance. A work policy, not a physical parameter:
    /// looser intermediate solves change the path the cloth takes and, through friction and
    /// buckling, can change where it ends.
    pub intermediate_tol: Option<f64>,
}

impl Default for MotionOptions {
    fn default() -> Self {
        Self {
            max_step_s: 1.0 / 60.0,
            max_cloth_turn_deg: None,
            max_trials: 512,
            max_pairs: 1_000_000,
            max_sample_vertices: 4_000_000,
            intermediate_tol: None,
        }
    }
}

/// One accepted substep. Render these samples rather than an untested chord over the whole request.
#[derive(Clone, Debug)]
pub struct MotionSample {
    /// Physical time since this request began (s).
    pub time_s: f64,
    /// Cloth positions (m).
    pub cloth: Vec<Vec3>,
    /// Prescribed body positions (m), in the original vertex order.
    pub body: Vec<Vec3>,
    /// Converged implicit solve at this substep, before any qualified endpoint mass/impulse transfer.
    pub solve: SolveReport,
    /// Maximum instantaneous cloth speed at this solved endpoint (m/s), before any qualified
    /// endpoint mass/impulse transfer. Taken from the solver's velocities, not displacement
    /// averaged over the requested move or rounded viewer positions.
    pub max_speed_m_s: f64,
    /// Cumulative accepted irreversible membrane work in retained triangle order, joules.
    /// Present only when explicitly captured and a permanent membrane law is bound. This includes
    /// work before the motion request; heat consumers must subtract their initial accepted baseline.
    pub membrane_plastic_dissipation_j: Option<Vec<f64>>,
    /// Cumulative accepted physical Maxwell dashpot work, joules in retained triangle order.
    /// Only explicitly requested captures allocate this array. Initial drape work is included;
    /// consumers must subtract their own baseline. Numerical integration loss is excluded.
    pub membrane_relaxation_dissipation_j: Option<Vec<f64>>,
    /// Cumulative accepted irreversible source-panel bending work in retained triangle order.
    /// Inactive triangles are zero; initial drape work is included for explicit baseline removal.
    pub bending_plastic_dissipation_j: Option<Vec<f64>>,
    /// Active body barrier stiffness `kappa` (N/m) that equilibrated this accepted substep when
    /// adaptive barrier scaling is enabled (`None` when adaptive barrier scaling is disabled).
    pub body_kappa_n_m: Option<f64>,
    /// Active cloth–cloth barrier stiffness `kappa` (N/m) that equilibrated this accepted substep
    /// when both self-contact and adaptive barrier scaling are enabled.
    pub self_kappa_n_m: Option<f64>,
}

/// Independently requested physical-work samples. Each retained scalar counts against the existing
/// motion sample budget; inactive laws allocate no array. No thermal conversion is inferred.
#[derive(Clone, Copy, Debug, Default)]
pub struct DissipationCapture {
    /// Capture accepted irreversible permanent membrane work.
    pub plastic: bool,
    /// Capture accepted physical Maxwell viscous work, excluding numerical dissipation.
    pub relaxation: bool,
    /// Capture accepted irreversible bending work, excluding recoverable panel storage.
    pub bending: bool,
}

/// Returned only after the ENTIRE target motion succeeds.
#[derive(Clone, Debug)]
pub struct MotionReport {
    /// Attempt count; rejected attempts are included.
    pub trials: usize,
    /// CCD and body-surface candidates tested in successful queries, including rejected trials.
    pub pairs_tested: u64,
    /// Accepted endpoint samples; the initial state is the caller's original solver state.
    pub samples: Vec<MotionSample>,
    /// Attempts rejected before their solve: an irregular body path, the body's own clearance, or
    /// the motion bound.
    pub rejected_before_solve: usize,
    /// Attempts whose solve failed: Newton did not converge, or its start was intersecting.
    pub rejected_unsolved: usize,
    /// Attempts solved and then rejected by the continuous, crossing or endpoint-gap checks.
    pub rejected_after_solve: usize,
    /// Newton iterations of the attempts in `rejected_after_solve` and of unconverged solves that
    /// returned a report (a refused solve reports none).
    pub rejected_newton_iterations: usize,
}

fn invalid(message: &str) -> Refusal {
    Refusal::new(RefusalCode::OutOfRange, message)
}

/// Validate a requested cloth turn and return the slope of its normal cone.
///
/// # Errors
/// Refuses angles outside (0, 90) degrees or without a finite positive slope.
pub fn cloth_turn_slope(deg: f64) -> Result<f64, Refusal> {
    if !(deg > 0.0 && deg < 90.0) {
        return Err(invalid(
            "max_cloth_turn_deg must be strictly between 0 and 90",
        ));
    }
    let slope = ftx_core::det::tan(deg.to_radians());
    if !slope.is_finite() || slope <= 0.0 {
        return Err(invalid("max_cloth_turn_deg is outside numerical range"));
    }
    Ok(slope)
}

// A sufficient (not necessary) no-collapse check on the entire linear face trajectory:
// n(t)=n0+t*n1+t²*n2. Require its projection on n0 to stay positively separated from zero.
// Conservative rounding margin deliberately refuses ill-conditioned/large-turning chords.
fn regular_path(start: &[Vec3], end: &[Vec3], tris: &[[usize; 3]], turn_tan: Option<f64>) -> bool {
    tris.iter().all(|&[a, b, c]| {
        let (u, v) = (start[b] - start[a], start[c] - start[a]);
        let (du, dv) = ((end[b] - end[a]) - u, (end[c] - end[a]) - v);
        let n = u.cross(v);
        let a0 = n.dot(n);
        let a1 = n.dot(du.cross(v) + u.cross(dv));
        let a2 = n.dot(du.cross(dv));
        let mut min = a0.min(a0 + a1 + a2);
        if a2 > 0.0 {
            let t = -a1 / (2.0 * a2);
            if t > 0.0 && t < 1.0 {
                min = min.min(a0 + t * (a1 + t * a2));
            }
        }
        let magnitude = n.norm() * (u.norm() + du.norm()) * (v.norm() + dv.norm());
        if !(magnitude.is_finite() && min.is_finite() && min > 256.0 * f64::EPSILON * magnitude) {
            return false;
        }
        let Some(slope) = turn_tan else {
            return true;
        };
        // The unnormalized normal is a quadratic Bezier curve with controls
        // u×v, (u×v_end + u_end×v)/2, u_end×v_end. A convex cone containing
        // all three contains the whole curve, even if the endpoints agree.
        let (ue, ve) = (end[b] - end[a], end[c] - end[a]);
        let inside = |m: Vec3| {
            let axial = n.dot(m);
            let radial = n.cross(m).norm();
            axial.is_finite() && axial > 0.0 && radial.is_finite() && radial <= slope * axial
        };
        inside(ue.cross(ve)) && inside((u.cross(ve) + ue.cross(v)) * 0.5)
    })
}

/// Advance cloth while the current body's vertices follow a linear trajectory to `target` over
/// `duration_s`. Topology and thickness stay fixed. Use successive short keyframes to describe
/// articulated poses/rotations; no anatomical mapping, pose interpolation or inverse dynamics is
/// guessed here. Prescribed work can increase cloth energy; this is not a free-system energy test.
///
/// The existing frankensim-derived BVH, sparse LDLT/Newton, material, self-contact and friction
/// kernels are reused. Candidate bodies retain their topology and refit their geometry query trees.
/// Rejects motion it cannot complete within the stated budgets. Caller-visible state is unchanged
/// on ANY error, including late errors after internally accepted steps. The initial, target and
/// trial body surfaces are audited for self-intersection with exact shared-feature predicates.
/// Nonincident body features additionally pass additive CCD on every accepted linear chord,
/// separately from face noncollapse. Anatomical validity and curved paths are not certified.
///
/// # Errors
/// Invalid state/options/topology, non-finite arithmetic, invalid start contact, exhausted work or
/// output budgets, and motion that cannot be advanced with converged, collision-free steps.
pub fn advance_body(
    solver: &mut Solver,
    target: &[Vec3],
    duration_s: f64,
    options: MotionOptions,
) -> Result<MotionReport, Refusal> {
    advance_body_impl(
        solver,
        target,
        duration_s,
        options,
        DissipationCapture::default(),
    )
}

/// Advance the same checked body motion while retaining cumulative accepted irreversible membrane
/// work at every accepted sample. Rejected trials contribute no work. Ordinary `advance_body`
/// callers retain their existing geometry-only output allocation and no triangle-work arrays.
/// Each captured scalar counts as one vertex-equivalent against `options.max_sample_vertices`.
/// Capture supplies no conversion fraction and does not itself heat any thermal state.
///
/// # Errors
/// The same physical, topology and budget failures as `advance_body`, plus stale material history.
/// Any failure leaves the complete caller-visible solver state unchanged.
pub fn advance_body_with_dissipation(
    solver: &mut Solver,
    target: &[Vec3],
    duration_s: f64,
    options: MotionOptions,
) -> Result<MotionReport, Refusal> {
    advance_body_impl(
        solver,
        target,
        duration_s,
        options,
        DissipationCapture {
            plastic: true,
            relaxation: false,
            bending: false,
        },
    )
}

/// Advance the ordinary checked motion while capturing only the requested material-work channels.
/// Selected histories are read after accepted substeps; no work from failed trials is retained. The
/// geometry-only and existing plastic-only APIs preserve their original output allocation policy.
///
/// # Errors
/// As `advance_body`, including stale history or exhaustion of the combined geometry/work budget.
/// Every error leaves the entire input solver unchanged.
pub fn advance_body_with_work(
    solver: &mut Solver,
    target: &[Vec3],
    duration_s: f64,
    options: MotionOptions,
    capture: DissipationCapture,
) -> Result<MotionReport, Refusal> {
    advance_body_impl(solver, target, duration_s, options, capture)
}

/// [`advance_body`] where each substep's Newton solve starts with the cloth carried along by the
/// body: every cloth vertex within `carry_radius_m` of the body moves with the body point nearest
/// it at the request's start (its barycentric share of the nearest triangle's displacement), fading
/// linearly to no motion between half the radius and the radius. The substep is admitted by the
/// same continuous collision bound, on the joint chord of the carried cloth and the moving body,
/// instead of the body sweeping into cloth that stands still; that is what lets a limb move more
/// than the current cloth gap per substep. Positions, velocities and every post-solve check are
/// the solver's own, exactly as in [`advance_body`]: the carry is only where Newton starts.
/// Implicit-Euler material histories advance once after the converged solve; inertia, damping and
/// friction still use the accepted state. Generalized-alpha retains accepted acceleration or
/// initializes it against the accepted body pose before seeding its elastic Newton solve.
///
/// # Errors
/// As [`advance_body`], and a radius that is not finite and positive.
pub fn advance_body_carried(
    solver: &mut Solver,
    target: &[Vec3],
    duration_s: f64,
    options: MotionOptions,
    carry_radius_m: f64,
) -> Result<MotionReport, Refusal> {
    advance_body_carried_with_work(
        solver,
        target,
        duration_s,
        options,
        DissipationCapture::default(),
        carry_radius_m,
    )
}

/// [`advance_body_carried`] with explicitly requested accepted material-work channels.
/// Carry changes only the checked Newton starting guess; reference geometry, physical velocities,
/// constitutive history and captured work still come from the converged mechanical solve.
/// Implicit-Euler material histories use the same transactional solve and commit; Generalized-alpha
/// supports the carried guess but continues to refuse material-history laws.
///
/// # Errors
/// As [`advance_body_with_work`], plus a non-finite or non-positive carry radius. A refused
/// request leaves the whole solver unchanged, including work accepted in earlier trial substeps.
pub fn advance_body_carried_with_work(
    solver: &mut Solver,
    target: &[Vec3],
    duration_s: f64,
    options: MotionOptions,
    capture: DissipationCapture,
    carry_radius_m: f64,
) -> Result<MotionReport, Refusal> {
    advance_body_coupled_with_carry(
        solver,
        target,
        duration_s,
        options,
        capture,
        Some(carry_radius_m),
        &mut (),
        |_, _, _| Ok(()),
    )
}

fn advance_body_impl(
    solver: &mut Solver,
    target: &[Vec3],
    duration_s: f64,
    options: MotionOptions,
    capture: DissipationCapture,
) -> Result<MotionReport, Refusal> {
    advance_body_coupled(
        solver,
        target,
        duration_s,
        options,
        capture,
        &mut (),
        |_, _, _| Ok(()),
    )
}

/// Where each cloth vertex goes over the whole request if it moves with the body point nearest it
/// at the start (see [`advance_body_carried`]); zero beyond `radius`.
fn carry_field(
    cloth: &[Vec3],
    body_start: &[Vec3],
    body_end: &[Vec3],
    triangles: &[[usize; 3]],
    radius: f64,
) -> Result<Vec<Vec3>, Refusal> {
    let tree = NearestTree::new(body_start.to_vec(), triangles.to_vec())?;
    Ok(cloth
        .iter()
        .map(|&p| {
            let near = tree.nearest(p);
            let weight = ((radius - near.distance) / (0.5 * radius)).clamp(0.0, 1.0);
            if !(weight.is_finite() && weight > 0.0) {
                return Vec3::ZERO;
            }
            let [a, b, c] = triangles[near.triangle];
            let (w, _) = point_triangle_closest(p, body_start[a], body_start[b], body_start[c]);
            let moved = (body_end[a] - body_start[a]) * w[0]
                + (body_end[b] - body_start[b]) * w[1]
                + (body_end[c] - body_start[c]) * w[2];
            if moved.is_finite() {
                moved * weight
            } else {
                Vec3::ZERO
            }
        })
        .collect())
}

// A coupled consumer runs only after the geometric/contact checks have accepted a trial. Its
// private state and the solver commit together at the end of the entire segment. The consumer
// may update mass, velocity and history through a source-qualified endpoint transfer. It must not
// change already checked geometry; the next mechanical interval sees the accepted transfer impulse.
pub(crate) fn advance_body_coupled<S: Clone>(
    solver: &mut Solver,
    target: &[Vec3],
    duration_s: f64,
    options: MotionOptions,
    capture: DissipationCapture,
    state: &mut S,
    accept: impl FnMut(&mut Solver, &MotionSample, &mut S) -> Result<(), Refusal>,
) -> Result<MotionReport, Refusal> {
    advance_body_coupled_with_carry(
        solver, target, duration_s, options, capture, None, state, accept,
    )
}

// The existing accepted-step transaction also owns carried starting guesses. In particular, a
// later thermal/mass-transfer refusal cannot publish the trial cloth, impulse or liquid history.
#[allow(clippy::too_many_arguments)]
pub(crate) fn advance_body_coupled_with_carry<S: Clone>(
    solver: &mut Solver,
    target: &[Vec3],
    duration_s: f64,
    options: MotionOptions,
    capture: DissipationCapture,
    carry_radius_m: Option<f64>,
    state: &mut S,
    accept: impl FnMut(&mut Solver, &MotionSample, &mut S) -> Result<(), Refusal>,
) -> Result<MotionReport, Refusal> {
    advance_body_inner(
        solver,
        target,
        duration_s,
        options,
        capture,
        carry_radius_m,
        state,
        accept,
    )
}

fn max_vertex_speed(velocities: &[Vec3]) -> f64 {
    velocities.iter().map(|v| v.norm()).fold(0.0, |acc, speed| {
        if acc.is_nan() || speed.is_nan() {
            f64::NAN
        } else {
            acc.max(speed)
        }
    })
}

#[allow(clippy::too_many_arguments)]
fn advance_body_inner<S: Clone>(
    solver: &mut Solver,
    target: &[Vec3],
    duration_s: f64,
    options: MotionOptions,
    capture: DissipationCapture,
    carry_radius_m: Option<f64>,
    state: &mut S,
    mut accept: impl FnMut(&mut Solver, &MotionSample, &mut S) -> Result<(), Refusal>,
) -> Result<MotionReport, Refusal> {
    if carry_radius_m.is_some_and(|radius| !radius.is_finite() || radius <= 0.0) {
        return Err(invalid(
            "the cloth carry radius must be finite and positive",
        ));
    }
    solver.model.check_attached_mass()?;
    solver.check_constitutive_models()?;
    if !duration_s.is_finite()
        || !(1e-9..=60.0).contains(&duration_s)
        || !options.max_step_s.is_finite()
        || !(1e-9..=1.0).contains(&options.max_step_s)
        || !(1..=100_000).contains(&options.max_trials)
        || !(1..=10_000_000).contains(&options.max_pairs)
        || !(1..=100_000_000).contains(&options.max_sample_vertices)
    {
        return Err(invalid("invalid motion time or work/sample budget"));
    }
    if options
        .intermediate_tol
        .is_some_and(|tol| !tol.is_finite() || tol <= 0.0)
    {
        return Err(invalid(
            "the intermediate Newton tolerance must be finite and positive",
        ));
    }
    let turn_tan = options
        .max_cloth_turn_deg
        .map(cloth_turn_slope)
        .transpose()?;
    let original = solver
        .contact
        .as_ref()
        .ok_or_else(|| invalid("body motion requires a collider"))?;
    if original.body.triangles.is_empty()
        || original.body.vertices.len() != target.len()
        || solver.x.len() != solver.model.rest.len()
        || solver.v.len() != solver.x.len()
        || solver
            .model
            .membranes
            .iter()
            .map(|e| e.v)
            .ne(original.cloth.triangles.iter().copied())
    {
        return Err(invalid(
            "body motion requires unchanged body and cloth topology",
        ));
    }
    if !solver.gravity.is_finite()
        || solver.v.iter().any(|p| !p.is_finite())
        || !solver.tol.is_finite()
        || solver.tol <= 0.0
        || solver.max_newton == 0
    {
        return Err(invalid(
            "body motion requires a finite state and positive Newton policy",
        ));
    }
    let start_audit = original.body.audit_self_intersections(options.max_pairs)?;
    // These exact endpoints and the topology are fixed for this request. Count
    // only queries actually run, even when a trial to the target is retried.
    let stationary = original.body.vertices == target;
    let mut audited_pairs = start_audit.pairs_tested as u64;
    if !stationary {
        audited_pairs +=
            audit_surface(target, &original.body.triangles, options.max_pairs)?.pairs_tested as u64;
    }
    let initial_bound = original.motion_bound(
        &solver.x,
        &solver.x,
        &original.body.vertices,
        options.max_pairs,
    )?;
    original.audit_self_contact(&solver.x)?;
    if original.first_intersection(&solver.x).is_some() {
        return Err(Refusal::new(
            RefusalCode::IntersectingStart,
            "body motion starts with intersecting cloth",
        ));
    }
    let start_body = original.body.vertices.clone();
    let triangles = original.body.triangles.clone();
    let carry = match carry_radius_m {
        // Keep the same warm-start path without building a nearest-point tree
        // to interpolate a field of zero displacements.
        Some(_) if stationary => Some(vec![Vec3::ZERO; solver.x.len()]),
        Some(radius) => Some(carry_field(
            &solver.x,
            &start_body,
            target,
            &triangles,
            radius,
        )?),
        None => None,
    };
    let plastic_count = if capture.plastic {
        solver
            .membrane_plastic_dissipation_j()?
            .map_or(0, |values| values.len())
    } else {
        0
    };
    let relaxation_count = if capture.relaxation {
        solver
            .membrane_relaxation_dissipation_j()?
            .map_or(0, |values| values.len())
    } else {
        0
    };
    let bending_count = if capture.bending {
        solver
            .bending_plastic_dissipation_j()?
            .map_or(0, |v| v.len())
    } else {
        0
    };
    let count = target
        .len()
        .checked_add(solver.x.len())
        .and_then(|n| n.checked_add(plastic_count))
        .and_then(|n| n.checked_add(relaxation_count))
        .and_then(|n| n.checked_add(bending_count))
        .ok_or_else(|| invalid("sample size overflow"))?;
    // Borrow the original until the first acceptance. Only trial solves need
    // a writable copy, and nothing reaches the caller before the last one.
    let mut accepted = None;
    let mut coupled = state.clone();
    let mut report = MotionReport {
        trials: 0,
        pairs_tested: audited_pairs + initial_bound.pairs_tested as u64,
        samples: Vec::new(),
        rejected_before_solve: 0,
        rejected_unsolved: 0,
        rejected_after_solve: 0,
        rejected_newton_iterations: 0,
    };
    let mut time = 0.0;
    let mut time_error = 0.0;
    let mut stationary_sweep_checked = false;
    let mut step = options.max_step_s.min(duration_s);
    while time < duration_s {
        if report.trials == options.max_trials {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                "body motion trial budget exceeded; state unchanged",
            ));
        }
        if report.samples.len() >= options.max_sample_vertices / count {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                "body motion sample budget exceeded; state unchanged",
            ));
        }
        report.trials += 1;
        let remaining = duration_s - time;
        // Compensate accepted additions only. Even 24 increments of 1/24 s can
        // leave a false 25th trial. The final subtraction rounds at the scale
        // of the request, while the mechanical step remains the requested h.
        let increment = step - time_error;
        let last = remaining <= increment + 4.0 * f64::EPSILON * duration_s;
        let h = if last { remaining } else { step };
        if h <= duration_s * 1e-12 || time + h == time {
            return Err(Refusal::new(
                RefusalCode::NotConverged,
                "body motion stalled; use slower, shorter pose keyframes",
            ));
        }
        let end_time = if last { duration_s } else { time + increment };
        let end: Vec<_> = if end_time == duration_s {
            target.to_vec()
        } else {
            start_body
                .iter()
                .zip(target)
                .map(|(a, b)| *a + (*b - *a) * (end_time / duration_s))
                .collect()
        };
        let work = accepted.as_ref().unwrap_or(solver);
        let c = work.contact.as_ref().expect("checked collider is retained");
        // A non-regular body chord is subdivided before any distance derivative runs on it.
        if !regular_path(&c.body.vertices, &end, &triangles, None) {
            report.rejected_before_solve += 1;
            step = h * 0.5;
            continue;
        }
        // Subdivision cannot repair an invalid point on the prescribed body trajectory. Refuse
        // the entire request, including any prior internally accepted cloth or thermal steps.
        if !stationary && end_time != duration_s {
            let endpoint_audit = audit_surface(&end, &triangles, options.max_pairs)?;
            report.pairs_tested += endpoint_audit.pairs_tested as u64;
        }
        // Even an unmoving body must pass the swept feature and budget tests
        // once. Only that body's self-query repeats. Cloth still moves below.
        if !stationary_sweep_checked {
            let body_safe = c.body.self_motion_bound(&end, options.max_pairs)?;
            report.pairs_tested += body_safe.pairs_tested as u64;
            if body_safe.fraction < 1.0 {
                report.rejected_before_solve += 1;
                step = h * (0.8 * body_safe.fraction).min(0.5);
                continue;
            }
            stationary_sweep_checked = stationary;
        }
        // With a carry, Newton starts from the cloth moved along with the body over this substep and
        // the bound covers that joint chord; otherwise the body sweeps toward cloth at rest.
        let guess = carry.as_ref().map(|field| {
            let share = (end_time - time) / duration_s;
            let moved: Vec<Vec3> = work
                .x
                .iter()
                .zip(field)
                .map(|(p, d)| *p + *d * share)
                .collect();
            work.keep_fixed(&moved)
        });
        let safe = c.motion_bound(
            &work.x,
            guess.as_deref().unwrap_or(&work.x),
            &end,
            options.max_pairs,
        )?;
        report.pairs_tested += safe.pairs_tested as u64;
        if safe.fraction < 1.0 {
            report.rejected_before_solve += 1;
            step = h * (0.8 * safe.fraction).min(0.5);
            continue;
        }
        let mut trial = work.clone();
        // Only the substep that lands on the target is held to the solver's own tolerance.
        if end_time != duration_s
            && let Some(tol) = options.intermediate_tol
        {
            trial.tol = tol;
        }
        trial
            .contact
            .as_mut()
            .expect("checked collider is retained")
            .body
            .refit_vertices(end)?;
        let solved = match &guess {
            Some(guess) => trial.step_at_body_with_guess(h, Some(c), guess),
            None => trial.step_at_body(h, Some(c)),
        };
        trial.tol = work.tol;
        let (solve, max_speed_m_s) = match solved {
            Ok(r) => {
                let max_speed_m_s = if r.converged
                    && r.energy_start.is_finite()
                    && r.energy_end.is_finite()
                    && r.residual.is_finite()
                    && trial.v.iter().all(|p| p.is_finite())
                {
                    max_vertex_speed(&trial.v)
                } else {
                    f64::NAN
                };
                if max_speed_m_s.is_finite() {
                    (r, max_speed_m_s)
                } else {
                    report.rejected_unsolved += 1;
                    report.rejected_newton_iterations += r.iterations;
                    step = h * 0.5;
                    continue;
                }
            }
            Err(e)
                if matches!(
                    e.code,
                    RefusalCode::NotConverged | RefusalCode::IntersectingStart
                ) =>
            {
                report.rejected_unsolved += 1;
                step = h * 0.5;
                continue;
            }
            Err(e) => return Err(e),
        };
        let new_c = trial
            .contact
            .as_ref()
            .expect("checked collider is retained");
        let continuous =
            c.motion_bound(&work.x, &trial.x, &new_c.body.vertices, options.max_pairs)?;
        report.pairs_tested += continuous.pairs_tested as u64;
        if continuous.fraction < 1.0
            || !regular_path(&work.x, &trial.x, &c.cloth.triangles, turn_tan)
            || new_c.first_intersection(&trial.x).is_some()
        {
            report.rejected_after_solve += 1;
            report.rejected_newton_iterations += solve.iterations;
            step = h * 0.5;
            continue;
        }
        // Explicit endpoint gap audit also catches representational changes after CCD arithmetic.
        if new_c
            .min_gap(&trial.x, new_c.params.dhat)
            .is_some_and(|g| !g.is_finite() || g <= 0.0)
        {
            report.rejected_after_solve += 1;
            report.rejected_newton_iterations += solve.iterations;
            step = h * 0.5;
            continue;
        }
        time_error = (end_time - time) - increment;
        time = end_time;
        let (body_kappa_n_m, self_kappa_n_m) = if new_c.adaptive_barrier().is_some() {
            (
                Some(new_c.params.kappa),
                new_c.self_contact_params().map(|p| p.kappa),
            )
        } else {
            (None, None)
        };
        let sample = MotionSample {
            time_s: time,
            cloth: trial.x.clone(),
            body: new_c.body.vertices.clone(),
            solve,
            max_speed_m_s,
            membrane_plastic_dissipation_j: if capture.plastic {
                trial.membrane_plastic_dissipation_j()?
            } else {
                None
            },
            membrane_relaxation_dissipation_j: if capture.relaxation {
                trial.membrane_relaxation_dissipation_j()?
            } else {
                None
            },
            bending_plastic_dissipation_j: if capture.bending {
                trial.bending_plastic_dissipation_j()?
            } else {
                None
            },
            body_kappa_n_m,
            self_kappa_n_m,
        };
        let pre_v =
            (trial.integrator != crate::TimeIntegrator::ImplicitEuler).then(|| trial.v.clone());
        let pre_mass = (trial.integrator != crate::TimeIntegrator::ImplicitEuler)
            .then(|| trial.model.mass.clone());
        accept(&mut trial, &sample, &mut coupled)?;
        if pre_v.as_deref().is_some_and(|v| v != trial.v.as_slice())
            || pre_mass
                .as_deref()
                .is_some_and(|m| m != trial.model.mass.as_slice())
        {
            trial.reset_acceleration();
        }
        if let Some(contact) = trial.contact.as_mut() {
            contact.adapt_barrier_stiffness(&trial.x);
        }
        report.samples.push(sample);
        accepted = Some(trial);
        step = (h * 2.0).min(options.max_step_s);
    }
    *solver = accepted.expect("a positive duration requires an accepted step");
    *state = coupled;
    Ok(report)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normal_cone_checks_the_interior_even_when_the_end_turn_is_small() {
        let face = [[0, 1, 2]];
        let start = [Vec3::ZERO, Vec3::new(1., 0., 0.), Vec3::new(0., 1., 0.)];
        // Nearly a half-turn in the plane with a small lift. At the midpoint
        // the two short edges amplify that lift into a steeply tilted normal.
        let end = [
            Vec3::ZERO,
            Vec3::new(-1., 0.1, 0.1),
            Vec3::new(-0.1, -1., 0.),
        ];
        let middle = std::array::from_fn::<_, 3, _>(|i| (start[i] + end[i]) * 0.5);
        let slope = ftx_core::det::tan(30_f64.to_radians());
        let tilt = |x: [Vec3; 3]| {
            let n = x[1].cross(x[2]);
            Vec3::new(n.x, n.y, 0.).norm() / n.z
        };
        assert!(tilt(end) < slope && tilt(middle) > slope);
        assert!(regular_path(&start, &end, &face, None));
        assert!(!regular_path(&start, &end, &face, Some(slope)));
    }

    #[test]
    fn max_vertex_speed_never_hides_nan_velocity_as_quiet() {
        assert_eq!(max_vertex_speed(&[]), 0.0);
        assert_eq!(
            max_vertex_speed(&[Vec3::new(3.0, 4.0, 0.0), Vec3::new(0.0, 1.0, 0.0)]),
            5.0
        );
        assert!(
            max_vertex_speed(&[Vec3::new(0.0, 0.0, 0.0), Vec3::new(f64::NAN, 0.0, 0.0)]).is_nan()
        );
        assert!(
            max_vertex_speed(&[Vec3::new(0.0, 0.0, f64::INFINITY), Vec3::new(1.0, 0.0, 0.0)])
                .is_infinite()
        );
        // Finite components whose squared norm overflows must not pass as finite speeds.
        assert!(!max_vertex_speed(&[Vec3::new(1e200, 1e200, 1e200)]).is_finite());
    }
}
