//! The fold-up animation and its files (spec 04 §9): the pattern board, each piece's rigid flight off it
//! and isometric roll-up onto its wrap, the zip from wrap to the sewn start, then the solver's frames;
//! written as a PC2 point cache, a mesh map and the `fabric-fold-viewer/1` payload of the browser viewer.
//!
//! Rotations come from Horn's quaternion method (the eigenvector of the largest eigenvalue of a 4 × 4
//! symmetric matrix, with the deterministic Jacobi solver) where the reference calls numpy's SVD Kabsch:
//! the same rotation for these point sets, and a quaternion directly for the slerp.

use std::fmt::Write as _;

use ftx_core::np::linspace;
use ftx_core::{Refusal, RefusalCode, Vec3, det};
use serde_json::{Value, json};

use crate::eigen::jacobi_eigh;
use crate::garment::GarmentMesh;
use crate::start::{MM, WrapPlacement, edge_strain, face_edges, roll_points};

/// Frames of the zip segment (wrap → sewn start).
pub const ZIP_FRAMES: usize = 18;
/// The reference's default fold frames.
pub const FOLD_FRAMES: usize = 70;

/// The pattern board (spec 04 §9.3): instances left to right in order, 40 mm apart, centred on x = 0, on
/// the plane y = −0.55 m, each piece's lowest point at z = 0.15 m.
#[must_use]
pub fn board_layout(mesh: &GarmentMesh) -> Vec<Vec3> {
    let mut out = vec![Vec3::ZERO; mesh.verts2d.len()];
    let mut boxes = Vec::new();
    let mut x = 0.0;
    for &(lo, hi) in &mesh.inst_range {
        if lo >= hi {
            continue;
        }
        let p = &mesh.verts2d[lo..hi];
        let (xmin, xmax) = p
            .iter()
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(a, b), q| {
                (a.min(q.x), b.max(q.x))
            });
        let ymin = p.iter().map(|q| q.y).fold(f64::INFINITY, f64::min);
        boxes.push((lo, hi, x - xmin, ymin));
        x += (xmax - xmin) + 40.0;
    }
    let total = if boxes.is_empty() { 0.0 } else { x - 40.0 };
    for (lo, hi, xoff, ymin) in boxes {
        for i in lo..hi {
            let q = mesh.verts2d[i];
            out[i] = Vec3::new(
                (q.x + xoff - total / 2.0) * MM,
                -0.55,
                (q.y - ymin) * MM + 0.15,
            );
        }
    }
    out
}

/// A unit quaternion (w, x, y, z).
type Quat = [f64; 4];

fn mean(p: &[Vec3]) -> Vec3 {
    p.iter().fold(Vec3::ZERO, |a, b| a + *b) / p.len().max(1) as f64
}

/// The rotation (as a quaternion) and translation taking point set `a` onto `b` in the least-squares
/// sense (Horn 1987).
fn horn(a: &[Vec3], b: &[Vec3]) -> (Quat, Vec3) {
    let (ca, cb) = (mean(a), mean(b));
    let mut s = [[0.0; 3]; 3];
    for (p, q) in a.iter().zip(b) {
        let (u, v) = (*p - ca, *q - cb);
        let (u, v) = ([u.x, u.y, u.z], [v.x, v.y, v.z]);
        for i in 0..3 {
            for j in 0..3 {
                s[i][j] += u[i] * v[j];
            }
        }
    }
    let n = [
        [
            s[0][0] + s[1][1] + s[2][2],
            s[1][2] - s[2][1],
            s[2][0] - s[0][2],
            s[0][1] - s[1][0],
        ],
        [
            s[1][2] - s[2][1],
            s[0][0] - s[1][1] - s[2][2],
            s[0][1] + s[1][0],
            s[2][0] + s[0][2],
        ],
        [
            s[2][0] - s[0][2],
            s[0][1] + s[1][0],
            -s[0][0] + s[1][1] - s[2][2],
            s[1][2] + s[2][1],
        ],
        [
            s[0][1] - s[1][0],
            s[2][0] + s[0][2],
            s[1][2] + s[2][1],
            -s[0][0] - s[1][1] + s[2][2],
        ],
    ];
    let flat: Vec<f64> = n.iter().flatten().copied().collect();
    let (_, vecs) = jacobi_eigh(&flat, 4);
    let mut q: Quat = std::array::from_fn(|i| vecs[i * 4 + 3]);
    if q[0] < 0.0 {
        q = q.map(|v| -v);
    }
    let t = cb - rotate(q, ca);
    (q, t)
}

fn rotate(q: Quat, v: Vec3) -> Vec3 {
    let [w, x, y, z] = q;
    let n = (w * w + x * x + y * y + z * z).sqrt();
    if !n.is_finite() || n == 0.0 {
        return v;
    }
    let (w, x, y, z) = (w / n, x / n, y / n, z / n);
    Vec3::new(
        (1.0 - 2.0 * (y * y + z * z)) * v.x
            + 2.0 * (x * y - z * w) * v.y
            + 2.0 * (x * z + y * w) * v.z,
        2.0 * (x * y + z * w) * v.x
            + (1.0 - 2.0 * (x * x + z * z)) * v.y
            + 2.0 * (y * z - x * w) * v.z,
        2.0 * (x * z - y * w) * v.x
            + 2.0 * (y * z + x * w) * v.y
            + (1.0 - 2.0 * (x * x + y * y)) * v.z,
    )
}

/// The reference's slerp (normalised lerp above a dot of 0.9995).
fn slerp(q0: Quat, q1: Quat, t: f64) -> Quat {
    let mut d: f64 = (0..4).map(|i| q0[i] * q1[i]).sum();
    let q1 = if d < 0.0 {
        d = -d;
        q1.map(|v| -v)
    } else {
        q1
    };
    if d > 0.9995 {
        let q: Quat = std::array::from_fn(|i| q0[i] + t * (q1[i] - q0[i]));
        let n = q.iter().map(|v| v * v).sum::<f64>().sqrt();
        if !n.is_finite() || n == 0.0 {
            return q0;
        }
        return q.map(|v| v / n);
    }
    let th = det::acos(d.clamp(0.0, 1.0));
    let (a, b, s) = (det::sin((1.0 - t) * th), det::sin(t * th), det::sin(th));
    if !s.is_finite() || s == 0.0 {
        return q0;
    }
    std::array::from_fn(|i| (a * q0[i] + b * q1[i]) / s)
}

/// The fold segment (spec 04 §9.3): per instance, frames before its staggered start stay on the board;
/// then a rigid flight (slerped rotation, centroid along a raised path) for u < 0.55 and the isometric
/// roll-up after.
#[must_use]
pub fn fold_frames(
    mesh: &GarmentMesh,
    places: &[WrapPlacement],
    board: &[Vec3],
    n_frames: usize,
) -> Vec<Vec<Vec3>> {
    let mut frames = vec![board.to_vec(); n_frames];
    let count = mesh.inst_range.len();
    for (idx, (&(lo, hi), p)) in mesh.inst_range.iter().zip(places).enumerate() {
        if lo >= hi {
            continue;
        }
        let pts = &mesh.verts2d[lo..hi];
        let flat = roll_points(pts, p, 0.0);
        let (q1, t) = horn(&board[lo..hi], &flat);
        let q0 = [1.0, 0.0, 0.0, 0.0];
        let c0 = mean(&board[lo..hi]);
        let target = rotate(q1, c0) + t;
        let start = if count > 1 {
            (idx as f64 * 0.35 * n_frames as f64 / (count - 1) as f64) as usize
        } else {
            0
        };
        let dur = n_frames.saturating_sub(start);
        for (f, frame) in frames.iter_mut().enumerate().skip(start) {
            let u = (f - start) as f64 / dur.saturating_sub(1).max(1) as f64;
            if u < 0.55 {
                let w = 0.5 - 0.5 * det::cos(std::f64::consts::PI * u / 0.55);
                let qf = slerp(q0, q1, w);
                let cf = c0
                    + (target - c0) * w
                    + Vec3::new(0.0, 0.0, 0.08 * det::sin(std::f64::consts::PI * w));
                for i in lo..hi {
                    frame[i] = rotate(qf, board[i] - c0) + cf;
                }
            } else {
                let k = 0.5 - 0.5 * det::cos(std::f64::consts::PI * (u - 0.55) / 0.45);
                frame[lo..hi].copy_from_slice(&roll_points(pts, p, k));
            }
        }
    }
    frames
}

/// A separate station per panel, along x. Only translate the curved pieces; a point on a
/// turning sleeve must stay clear of the next piece for its entire displayed pose.
pub(crate) fn separate_panels(frame: &mut [Vec3], ranges: &[(usize, usize)]) {
    let mut cursor = 0.0;
    let mut placed = false;
    for &(lo, hi) in ranges {
        if lo >= hi {
            continue;
        }
        let piece = &mut frame[lo..hi];
        let min = piece.iter().map(|p| p.x).fold(f64::INFINITY, f64::min);
        let max = piece.iter().map(|p| p.x).fold(f64::NEG_INFINITY, f64::max);
        for p in piece {
            p.x += cursor - min;
        }
        cursor += max - min + 0.04;
        placed = true;
    }
    if placed {
        for p in frame {
            p.x -= (cursor - 0.04) / 2.0;
        }
    }
}

/// The zip segment: `wrapped + w·(start − wrapped)` with `w = ½ − ½cos(πt)` over [`ZIP_FRAMES`] frames.
#[must_use]
pub fn zip_frames(wrapped: &[Vec3], start: &[Vec3]) -> Vec<Vec<Vec3>> {
    linspace(0.0, 1.0, ZIP_FRAMES)
        .into_iter()
        .map(|t| {
            let w = 0.5 - 0.5 * det::cos(std::f64::consts::PI * t);
            wrapped
                .iter()
                .zip(start)
                .map(|(a, b)| *a + (*b - *a) * w)
                .collect()
        })
        .collect()
}

/// The ten seam colours (spec 04 §9.4).
pub const SEAM_COLORS: [[f64; 3]; 10] = [
    [0.95, 0.75, 0.10],
    [0.10, 0.80, 0.90],
    [0.95, 0.30, 0.80],
    [0.30, 0.95, 0.30],
    [1.00, 0.50, 0.10],
    [0.60, 0.50, 1.00],
    [0.00, 0.50, 0.45],
    [0.90, 0.20, 0.20],
    [0.50, 0.30, 0.10],
    [0.15, 0.30, 0.90],
];

/// `seam_rgb` (spec 04 §9.4): each sewn vertex in its seam family's colour, the rest in the base colour
/// (navy for a bolero style, red otherwise).
#[must_use]
pub fn seam_colours(mesh: &GarmentMesh, style: &str) -> Vec<[f64; 3]> {
    let base = if style.contains("BOLERO") {
        [0.07, 0.10, 0.30]
    } else {
        [0.55, 0.06, 0.06]
    };
    let family = |id: &str| id.rsplit_once('_').map_or(id, |(a, _)| a).to_string();
    let mut names: Vec<String> = mesh.seams.iter().map(|s| family(&s.id)).collect();
    names.sort();
    names.dedup();
    let mut col = vec![base; mesh.verts2d.len()];
    for s in &mesh.seams {
        let k = names.iter().position(|n| *n == family(&s.id)).unwrap_or(0);
        for &(a, b) in &s.pairs {
            col[a] = SEAM_COLORS[k % SEAM_COLORS.len()];
            col[b] = SEAM_COLORS[k % SEAM_COLORS.len()];
        }
    }
    col
}

/// `strain_rgb` (spec 04 §9.4): per vertex the mean strain of its edges at `x`, white at 0, red at +3 %,
/// blue at −3 %.
#[must_use]
pub fn strain_colours(mesh: &GarmentMesh, x: &[Vec3]) -> Vec<[f64; 3]> {
    let edges = face_edges(&mesh.faces);
    let strain = edge_strain(x, &mesh.verts2d, &edges);
    let (mut sum, mut count) = (vec![0.0; x.len()], vec![0usize; x.len()]);
    for (&(a, b), e) in edges.iter().zip(&strain) {
        sum[a] += e;
        sum[b] += e;
        count[a] += 1;
        count[b] += 1;
    }
    (0..x.len())
        .map(|i| {
            let v = if count[i] > 0 {
                sum[i] / count[i] as f64
            } else {
                0.0
            };
            let t = (v / 0.03).clamp(-1.0, 1.0);
            [
                if t > 0.0 { 1.0 } else { 1.0 + t },
                1.0 - t.abs(),
                if t < 0.0 { 1.0 } else { 1.0 - t },
            ]
        })
        .collect()
}

/// A fold-up: every frame (board → fold → zip → sew → drape) and the segment lengths.
#[derive(Clone, Debug, Default)]
pub struct FoldUp {
    /// Positions per frame (m).
    pub frames: Vec<Vec<Vec3>>,
    /// Fold frames.
    pub fold: usize,
    /// Zip frames.
    pub zip: usize,
    /// Sew frames.
    pub sew: usize,
    /// Drape frames.
    pub drape: usize,
}

/// The PC2 point cache (spec 04 §9.1): float32, frame-major, metres.
#[must_use]
pub fn pc2(frames: &[Vec<Vec3>]) -> Vec<u8> {
    let n = frames.first().map_or(0, Vec::len);
    let mut out = Vec::with_capacity(32 + frames.len() * n * 12);
    out.extend_from_slice(b"POINTCACHE2\0");
    out.extend_from_slice(&1i32.to_le_bytes());
    out.extend_from_slice(&i32::try_from(n).unwrap_or(i32::MAX).to_le_bytes());
    out.extend_from_slice(&1.0f32.to_le_bytes());
    out.extend_from_slice(&1.0f32.to_le_bytes());
    out.extend_from_slice(
        &i32::try_from(frames.len())
            .unwrap_or(i32::MAX)
            .to_le_bytes(),
    );
    for f in frames {
        for p in f {
            for c in [p.x, p.y, p.z] {
                #[allow(clippy::cast_possible_truncation)] // float32 is the format
                out.extend_from_slice(&(c as f32).to_le_bytes());
            }
        }
    }
    out
}

/// `mesh_map.json` (spec 04 §9.2).
#[must_use]
pub fn mesh_map(mesh: &GarmentMesh, fold: &FoldUp) -> Value {
    let mut map = pattern_mesh_map(mesh);
    map["frames"] =
        json!({"fold": fold.fold, "zip": fold.zip, "sew": fold.sew, "drape": fold.drape});
    map
}

/// Pattern ownership and sampled edges in the original, unwelded garment vertex order.
#[must_use]
pub fn pattern_mesh_map(mesh: &GarmentMesh) -> Value {
    let inst_range: serde_json::Map<String, Value> = mesh
        .instances
        .iter()
        .zip(&mesh.inst_range)
        .map(|(id, &(lo, hi))| (id.clone(), json!([lo, hi])))
        .collect();
    let corners: serde_json::Map<String, Value> = mesh
        .corner
        .iter()
        .map(|((i, v), g)| (format!("{i}:{v}"), json!(g)))
        .collect();
    let edges: serde_json::Map<String, Value> = mesh
        .index
        .iter()
        .map(|((i, e), idx)| (format!("{i}/{e}"), json!(idx)))
        .collect();
    let seams: serde_json::Map<String, Value> = mesh
        .seams
        .iter()
        .map(|s| {
            (
                s.id.clone(),
                json!({"side_a": s.side_a, "side_b": s.side_b}),
            )
        })
        .collect();
    json!({
        "vertices": mesh.verts2d.len(),
        "inst_range": inst_range,
        "corners": corners,
        "edges": edges,
        "seams": seams,
        "units": "m",
    })
}

/// Source names for an offline viewer. The flat board may translate each panel
/// independently. Old caches without the original outline remain playable.
#[must_use]
pub fn viewer_panels(pattern: &ftx_pattern::Pattern, map: &Value, board: &[Vec3]) -> Option<Value> {
    let index = |v: &Value| usize::try_from(v.as_u64()?).ok();
    if index(&map["vertices"])? != board.len() || board.is_empty() {
        return None;
    }
    let mut ranges = Vec::new();
    for (id, range) in map["inst_range"].as_object()? {
        let [lo, hi] = range.as_array()?.as_slice() else {
            return None;
        };
        ranges.push((index(lo)?, index(hi)?, id));
    }
    ranges.sort_unstable();
    let mut start = 0;
    let mut panels = Vec::new();
    for (lo, hi, id) in ranges {
        if lo != start || hi <= lo || hi > board.len() {
            return None;
        }
        let inst = pattern.instance(id)?;
        let piece = &pattern.raw()["pieces"][inst.piece_index];
        let (sx, sy) = match piece["sim_scale"].as_array() {
            Some(s) => (s.first()?.as_f64()?, s.get(1)?.as_f64()?),
            None => (1., 1.),
        };
        let mut edges = Vec::new();
        let mut translation = None;
        // The mesher appends the boundary first in loop order, sharing each corner.
        let mut next = lo;
        for edge in &inst.edges {
            let key = format!("{id}/{}", edge.id);
            let samples = map["edges"][&key].as_array()?;
            let corner = |name: &str| index(&map["corners"][format!("{id}:{name}")]);
            let first = corner(&edge.from)?;
            if samples.len() < 2
                || first != next
                || samples.len() - 1 > hi - next
                || index(samples.last()?)? != corner(&edge.to)?
            {
                return None;
            }
            for sample in &samples[..samples.len() - 1] {
                if index(sample)? != next {
                    return None;
                }
                next += 1;
            }
            let p = inst.verts.get(&edge.from)?;
            let shift = board[first] - Vec3::new(p.x * sx * MM, 0., p.y * sy * MM);
            // Allow 0.01 mm for the archived float32 PC2 board.
            if !shift.is_finite() || (shift - *translation.get_or_insert(shift)).norm() > 1e-5 {
                return None;
            }
            let authored = &piece["edges"][edge.source];
            edges.push(json!({
                "id":edge.id, "samples":samples, "source":authored["id"].as_str()?,
                "from":authored["from"].as_str()?, "to":authored["to"].as_str()?,
            }));
        }
        if edges.is_empty() {
            return None;
        }
        panels.push(json!({
            "instance":id, "piece":inst.piece, "start":lo, "end":hi, "edges":edges,
        }));
        start = hi;
    }
    (start == board.len()).then_some(Value::Array(panels))
}

fn b64(bytes: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut s = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for k in 0..4 {
            if k <= chunk.len() {
                s.push(A[((n >> (18 - 6 * k)) & 63) as usize] as char);
            } else {
                s.push('=');
            }
        }
    }
    s
}

/// Everything the viewer shows besides the cloth.
pub struct ViewerExtras<'a> {
    /// A contact-admitted run cuts from separate panel studies to solver positions.
    pub contact_replay: bool,
    /// Page title (pattern `meta.title`, else `style`).
    pub title: &'a str,
    /// Pattern style (selects the base seam colour).
    pub style: &'a str,
    /// The body: vertices (m) and triangles.
    pub body: (&'a [Vec3], &'a [[usize; 3]]),
    /// Gating flags (texts).
    pub gating: Vec<String>,
    /// Advisory flags (texts).
    pub advisory: Vec<String>,
    /// Whether the drape settled.
    pub settled: bool,
    /// Arm abduction of the pose (degrees).
    pub arm_deg: f64,
}

/// The `fabric-fold-viewer/1` payload (spec 04 §9.7) of a fold-up, keeping at most `keep` frames (the
/// phase starts and the last always).
#[must_use]
pub fn viewer_payload(
    mesh: &GarmentMesh,
    fold: &FoldUp,
    extras: &ViewerExtras,
    keep: usize,
) -> Value {
    let n = fold.frames.len();
    let starts = [
        0,
        fold.fold,
        fold.fold + fold.zip,
        fold.fold + fold.zip + fold.sew,
    ];
    let physical_start = (fold.fold + fold.zip).saturating_sub(1);
    let mut kept: Vec<usize> = if n == 0 {
        Vec::new()
    } else {
        linspace(0.0, (n - 1) as f64, keep.min(n))
            .into_iter()
            .map(|v| v.round_ties_even() as usize)
            .chain(starts.iter().map(|&s| s.min(n - 1)))
            .chain(extras.contact_replay.then_some(physical_start.min(n - 1)))
            .chain(std::iter::once(n - 1))
            .collect()
    };
    kept.sort_unstable();
    kept.dedup();
    let (mut lo, mut hi) = (
        Vec3::new(f64::INFINITY, f64::INFINITY, f64::INFINITY),
        Vec3::new(f64::NEG_INFINITY, f64::NEG_INFINITY, f64::NEG_INFINITY),
    );
    for &k in &kept {
        for p in &fold.frames[k] {
            lo = Vec3::new(lo.x.min(p.x), lo.y.min(p.y), lo.z.min(p.z));
            hi = Vec3::new(hi.x.max(p.x), hi.y.max(p.y), hi.z.max(p.z));
        }
    }
    if !lo.is_finite() || !hi.is_finite() {
        lo = Vec3::ZERO;
        hi = Vec3::ZERO;
    }
    let span = [hi.x - lo.x, hi.y - lo.y, hi.z - lo.z].map(|d| d.max(1e-9));
    let (lo3, hi3) = ([lo.x, lo.y, lo.z], [hi.x, hi.y, hi.z]);
    let mut q = Vec::with_capacity(kept.len() * mesh.verts2d.len() * 6);
    for &k in &kept {
        for p in &fold.frames[k] {
            for (i, c) in [p.x, p.y, p.z].into_iter().enumerate() {
                let v = ((c - lo3[i]) / span[i] * 65535.0)
                    .round_ties_even()
                    .clamp(0.0, 65535.0);
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
                // clamped to u16
                q.extend_from_slice(&(v as u16).to_le_bytes());
            }
        }
    }
    let tris: Vec<u8> = mesh
        .faces
        .iter()
        .flatten()
        .flat_map(|&i| u32::try_from(i).unwrap_or(u32::MAX).to_le_bytes())
        .collect();
    let rgb = |c: &[[f64; 3]]| -> String {
        let bytes: Vec<u8> = c
            .iter()
            .flatten()
            .map(|v| {
                #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)] // 0..=255
                let b = (v.clamp(0.0, 1.0) * 255.0).round_ties_even() as u8;
                b
            })
            .collect();
        b64(&bytes)
    };
    let last = fold.frames.last().cloned().unwrap_or_default();
    let names = [
        "Flat pattern: the pieces leave the board and roll up",
        "Seams pulled together",
        "Sewn (no gravity yet)",
        "Draped under gravity",
    ];
    let phase: Vec<&str> = kept
        .iter()
        .map(|&k| names[starts.iter().rposition(|&s| s <= k).unwrap_or(0)])
        .collect();
    let body_v: Vec<u8> = extras
        .body
        .0
        .iter()
        .flat_map(|p| [p.x, p.y, p.z])
        .flat_map(|c| {
            #[allow(clippy::cast_possible_truncation)] // float32 is the format
            let f = c as f32;
            f.to_le_bytes()
        })
        .collect();
    let body_t: Vec<u8> = extras
        .body
        .1
        .iter()
        .flatten()
        .flat_map(|&i| u32::try_from(i).unwrap_or(u32::MAX).to_le_bytes())
        .collect();
    let r6 = |v: f64| (v * 1e6).round() / 1e6;
    let mut payload = json!({
        "schema": "fabric-fold-viewer/1",
        "title": extras.title,
        "vertices": mesh.verts2d.len(),
        "frames": kept.len(),
        "source_frames": n,
        "lo": lo3.map(r6),
        "hi": hi3.map(r6),
        "positions": b64(&q),
        "triangles": b64(&tris),
        "colours": {
            "seam_rgb": rgb(&seam_colours(mesh, extras.style)),
            "strain_rgb": rgb(&strain_colours(mesh, &last)),
        },
        "phase": phase,
        "body": {"vertices": b64(&body_v), "triangles": b64(&body_t)},
        "report": {
            "gating": extras.gating,
            "advisory": extras.advisory,
            "settled": extras.settled,
            "arm_deg": extras.arm_deg,
        },
    });
    if extras.contact_replay {
        let cut = kept.partition_point(|&k| k < physical_start);
        add_contact_replay(
            &mut payload,
            cut,
            kept[cut..].iter().flat_map(|&k| &fold.frames[k]),
            "Shape the panels separately",
        );
    }
    payload
}

/// Check cloth against itself and the full display skin, including fingers outside the collider.
/// Coordinates are rounded once as in the displayed PC2. Touching a surface is admissible.
pub struct ReplayContact {
    triangles: Vec<[Vec3; 3]>,
    boxes: Vec<(Vec3, Vec3)>,
    index: crate::bvh::QueryBvh,
    candidates: Vec<usize>,
    /// Per face: the drape's own contact surface has it too. Empty when there is no drape.
    guarded: Vec<bool>,
}

pub(crate) struct DisplayPiercing {
    pub positions: Vec<Vec3>,
    pub fraction: f64,
    pub vertex: usize,
    pub cloth_face: usize,
    pub body_face: usize,
}

impl ReplayContact {
    /// Build the static body index. Malformed vertex indices or unrepresentable coordinates refuse.
    pub fn new(vertices: &[Vec3], faces: &[[usize; 3]]) -> Result<Self, Refusal> {
        let points = display_points(vertices)?;
        let triangles = faces
            .iter()
            .map(|face| display_triangle(&points, *face))
            .collect::<Result<Vec<_>, _>>()?;
        let boxes: Vec<_> = triangles.iter().map(|t| crate::contact::aabb(t)).collect();
        let index = crate::bvh::QueryBvh::build(&boxes);
        Ok(Self {
            triangles,
            boxes,
            index,
            candidates: Vec::new(),
            guarded: Vec::new(),
        })
    }

    /// As [`Self::new`], for a drape whose cloth collides with the surface `collision`. Continuous collision
    /// detection on every Newton step takes each point round that surface and never through it. So where the
    /// straight line from a step's start to its end cuts a face both surfaces have, corner for corner, the
    /// cloth went round and only the line did not: [`Self::vertex_piercing`] passes over those faces.
    /// [`Self::check`] still tests every solved pose against all of them.
    pub(crate) fn for_drape(
        display: (&[Vec3], &[[usize; 3]]),
        collision: (&[Vec3], &[[usize; 3]]),
    ) -> Result<Self, Refusal> {
        let key = |triangle: [Vec3; 3]| {
            let mut corners = triangle.map(|p| [p.x, p.y, p.z].map(f64::to_bits));
            corners.sort_unstable();
            corners
        };
        let points = display_points(collision.0)?;
        let contact = collision
            .1
            .iter()
            .map(|face| display_triangle(&points, *face).map(key))
            .collect::<Result<std::collections::BTreeSet<_>, _>>()?;
        let mut replay = Self::new(display.0, display.1)?;
        replay.guarded = replay
            .triangles
            .iter()
            .map(|&triangle| contact.contains(&key(triangle)))
            .collect();
        Ok(replay)
    }

    /// The displayed skin may extend beyond a trimmed collider at a cuff. Only correct
    /// points within the same narrow band as the wrap push-out. The display is a soup,
    /// so a distant negative dot product cannot classify a point as being inside it.
    pub(crate) fn clear_start_band(
        &self,
        x: &mut [Vec3],
        work: &mut crate::start::RepulsionWork,
    ) -> Result<(), Refusal> {
        use crate::start::RELAX_CLEARANCE;
        let pad = Vec3::new(RELAX_CLEARANCE, RELAX_CLEARANCE, RELAX_CLEARANCE);
        let mut candidates = Vec::new();
        for p in x {
            let bounds = (*p - pad, *p + pad);
            self.index.query(bounds, &mut candidates);
            work.spend(candidates.len())?;
            let mut search = crate::nearest::NearestSearch::new();
            for &i in &candidates {
                if !crate::bvh::overlaps(bounds, self.boxes[i]) {
                    continue;
                }
                let [a, b, c] = self.triangles[i];
                if (b - a).cross(c - a).norm2() > 0.0 {
                    search.consider(*p, i, [a, b, c]);
                }
            }
            // Resolve ties before testing the clearance. Two faces at the edge
            // of the band can otherwise disagree by a rounding unit.
            let near = search.finish(*p);
            let signed = (*p - near.point).dot(near.normal);
            if near.distance < RELAX_CLEARANCE && signed < RELAX_CLEARANCE {
                *p += near.normal * (RELAX_CLEARANCE - signed);
            }
        }
        Ok(())
    }

    /// A cloth vertex crossing the open interior of a static body face along the accepted
    /// step's chord, unless the drape's own contact guards that face ([`Self::for_drape`]).
    /// A coplanar slide, boundary touch or zero-length path is admissible.
    /// Source face order determines which witness is retained. Shared vertices are tested once.
    pub(crate) fn vertex_piercing(
        &mut self,
        before: &[Vec3],
        after: &[Vec3],
        faces: &[[usize; 3]],
        remaining: &mut usize,
    ) -> Result<Option<DisplayPiercing>, Refusal> {
        use ftx_core::exact::orient3d_determinant;
        use ftx_core::intersection::{IntersectionKind, segment_triangle};
        if before.len() != after.len() {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "display sweep requires corresponding garment vertices",
            ));
        }
        let before = display_points(before)?;
        let after = display_points(after)?;
        for face in faces {
            for &vertex in face {
                if vertex >= before.len() {
                    return Err(Refusal::new(
                        RefusalCode::DegenerateGeometry,
                        "display triangle index out of range",
                    ));
                }
            }
        }
        let mut seen = vec![false; before.len()];
        for (cloth_face, face) in faces.iter().enumerate() {
            for &vertex in face {
                if std::mem::replace(&mut seen[vertex], true) || before[vertex] == after[vertex] {
                    continue;
                }
                let (p, q) = (before[vertex], after[vertex]);
                let bounds = crate::contact::aabb(&[p, q]);
                self.index.query(bounds, &mut self.candidates);
                *remaining = remaining
                    .checked_sub(self.candidates.len())
                    .ok_or_else(|| {
                        Refusal::new(
                            RefusalCode::BudgetExceeded,
                            "display sweep candidate budget exhausted",
                        )
                    })?;
                for &body_face in &self.candidates {
                    let triangle = self.triangles[body_face];
                    if self.guarded.get(body_face) == Some(&true)
                        || !crate::bvh::overlaps(bounds, self.boxes[body_face])
                        || segment_triangle(p, q, triangle) != Some(IntersectionKind::Crossing)
                    {
                        continue;
                    }
                    // The exact signs already establish opposite sides and an interior hit.
                    // Signed volumes yield its interpolation time even near cancellation.
                    let [a, b, c] = triangle.map(|v| [v.x, v.y, v.z]);
                    let u = orient3d_determinant(a, b, c, [p.x, p.y, p.z]).abs();
                    let v = orient3d_determinant(a, b, c, [q.x, q.y, q.z]).abs();
                    let denom = u + v;
                    let fraction = if denom.is_finite() && denom > 0.0 {
                        (u / denom).clamp(0.0, 1.0)
                    } else {
                        0.5
                    };
                    let positions = before
                        .iter()
                        .zip(&after)
                        .map(|(&p, &q)| p * (1.0 - fraction) + q * fraction)
                        .collect();
                    return Ok(Some(DisplayPiercing {
                        positions,
                        fraction,
                        vertex,
                        cloth_face,
                        body_face,
                    }));
                }
            }
        }
        Ok(None)
    }

    /// Return the first proper crossing in face order, with its native frame and both face IDs.
    pub fn check(
        &mut self,
        vertices: &[Vec3],
        faces: &[[usize; 3]],
        frame: usize,
    ) -> Result<(), Refusal> {
        use ftx_core::intersection::{IntersectionKind, indexed_triangle_pair, triangle_triangle};
        let points = display_points(vertices)?;
        let mut cloth_boxes = Vec::with_capacity(faces.len());
        for (cloth_id, face) in faces.iter().enumerate() {
            let cloth = display_triangle(&points, *face)?;
            let bounds = crate::contact::aabb(&cloth);
            cloth_boxes.push(bounds);
            self.index.query(bounds, &mut self.candidates);
            for &body_id in &self.candidates {
                if crate::bvh::overlaps(bounds, self.boxes[body_id])
                    && triangle_triangle(cloth, self.triangles[body_id])
                        == Some(IntersectionKind::Crossing)
                {
                    return Err(Refusal::new(RefusalCode::IntersectingTrajectory,
                        format!("physical frame {frame}: cloth triangle {cloth_id} crosses displayed body triangle {body_id}"))
                        .repair("move the hand or foot away from the garment, or revise the panel placement and drape again"));
                }
            }
        }
        // PC2 contains separate vertices on the two sides of a welded seam. Boundary
        // contact is legal. Reject an interior crossing even between incident faces.
        let cloth_index = crate::bvh::QueryBvh::build(&cloth_boxes);
        for (a, &bounds) in cloth_boxes.iter().enumerate() {
            cloth_index.query(bounds, &mut self.candidates);
            for &b in &self.candidates {
                if b > a
                    && crate::bvh::overlaps(bounds, cloth_boxes[b])
                    && indexed_triangle_pair(&points, faces[a], faces[b])
                        == Some(IntersectionKind::Crossing)
                {
                    return Err(Refusal::new(
                        RefusalCode::IntersectingTrajectory,
                        format!(
                            "physical frame {frame}: cloth triangle {a} crosses cloth triangle {b}"
                        ),
                    )
                    .repair(
                        "inspect the recorded panel positions and drape again with cloth contact",
                    ));
                }
            }
        }
        Ok(())
    }
}

fn display_points(vertices: &[Vec3]) -> Result<Vec<Vec3>, Refusal> {
    vertices
        .iter()
        .map(|p| {
            let q = Vec3::new(
                f64::from(p.x as f32),
                f64::from(p.y as f32),
                f64::from(p.z as f32),
            );
            if q.is_finite() {
                Ok(q)
            } else {
                Err(Refusal::new(
                    RefusalCode::NonFinite,
                    "unrepresentable display vertex",
                ))
            }
        })
        .collect()
}

fn display_triangle(points: &[Vec3], face: [usize; 3]) -> Result<[Vec3; 3], Refusal> {
    match face.map(|v| points.get(v).copied()) {
        [Some(a), Some(b), Some(c)] => Ok([a, b, c]),
        _ => Err(Refusal::new(
            RefusalCode::DegenerateGeometry,
            "display triangle index out of range",
        )),
    }
}

/// Preserve sub-grid clearances when creating a viewer from a solve or a saved PC2.
/// `cut` indexes the retained frames; the iterator starts at the admitted welded pose.
pub fn add_contact_replay<'a>(
    payload: &mut Value,
    cut: usize,
    points: impl Iterator<Item = &'a Vec3>,
    setup: &str,
) {
    let exact: Vec<u8> = points
        .flat_map(|p| [p.x, p.y, p.z])
        .flat_map(|coord| (coord as f32).to_le_bytes())
        .collect();
    payload["contact_replay"] = json!({"first_physical":cut, "positions_f32":b64(&exact)});
    if let Some(phases) = payload["phase"].as_array_mut() {
        for label in phases.iter_mut().take(cut) {
            *label = json!(setup);
        }
        if let Some(first) = phases.get_mut(cut) {
            *first = json!("Sewn starting position");
        }
    }
}

/// The viewer page: `template` with the payload in place of `/*__FOLD_DATA__*/null` (every `</` written
/// `<\/`), the title (`Zouave Bolero Fold-up`) and the pinned offline renderer and its MIT notice.
///
/// # Errors
/// When a required template placeholder is absent or duplicated.
pub fn viewer_html(template: &str, payload: &Value) -> Result<String, String> {
    const MARKER: &str = "/*__FOLD_DATA__*/null";
    const THREE: &str = "__FTX_THREE_MODULE__";
    const ORBIT: &str = "__FTX_ORBIT_CONTROLS__";
    const LICENSE: &str = "__FTX_VIEWER_LICENSE__";
    for marker in [MARKER, THREE, ORBIT, LICENSE] {
        if template.matches(marker).count() != 1 {
            return Err(format!(
                "the viewer template needs exactly one {marker} placeholder"
            ));
        }
    }
    // Data URLs keep both file:// downloads and blob: browser previews independent of a server.
    // Replace only the template: a user's title or flag text is never treated as a module marker.
    let template = template
        .replacen(
            THREE,
            &format!(
                "data:text/javascript;base64,{}",
                b64(include_bytes!(
                    "../../../assets/three-r160/three.module.min.js"
                ))
            ),
            1,
        )
        .replacen(
            ORBIT,
            &format!(
                "data:text/javascript;base64,{}",
                b64(include_bytes!(
                    "../../../assets/three-r160/OrbitControls.js"
                ))
            ),
            1,
        )
        .replacen(
            LICENSE,
            include_str!("../../../assets/three-r160/LICENSE"),
            1,
        );
    let data = payload.to_string().replace("</", "<\\/");
    let title = payload["title"].as_str().unwrap_or("");
    let mut name = String::new();
    for w in title.split('(').next().unwrap_or("").split_whitespace() {
        let mut c = w.chars();
        if let Some(f) = c.next() {
            if !name.is_empty() {
                name.push(' ');
            }
            let _ = write!(name, "{}{}", f.to_uppercase(), c.as_str());
        }
    }
    if name.is_empty() {
        name = "Pattern".into();
    }
    let escaped = name
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;");
    Ok(template.replacen(MARKER, &data, 1).replacen(
        "<title>Fold-up Viewer</title>",
        &format!("<title>{escaped} Fold-up</title>"),
        1,
    ))
}

/// Re-renders `html` (previously produced by [`viewer_html`] from `template`) with updated
/// `report.gating` and `report.advisory` values, preserving the exact quantized geometry, colours
/// and metadata without a float32 point-cache round-trip.
///
/// # Errors
/// When `html` does not contain a valid embedded `fabric-fold-viewer/1` payload or `template` is invalid.
pub fn sync_viewer_report(
    template: &str,
    html: &str,
    gating: &Value,
    advisory: &Value,
) -> Result<String, String> {
    const PREFIX: &str = "\nconst D = ";
    const SUFFIX: &str = ";\nconst $ = ";
    let (_, rest) = html
        .split_once(PREFIX)
        .ok_or_else(|| "viewer HTML is missing the embedded fold-data prefix".to_string())?;
    let (escaped_json, _) = rest
        .split_once(SUFFIX)
        .ok_or_else(|| "viewer HTML is missing the embedded fold-data suffix".to_string())?;
    let raw_json = escaped_json.replace("<\\/", "</");
    let mut payload: Value = serde_json::from_str(&raw_json)
        .map_err(|e| format!("embedded fold-data JSON is unreadable: {e}"))?;
    if payload["schema"] != "fabric-fold-viewer/1" {
        return Err("embedded fold-data schema is not fabric-fold-viewer/1".into());
    }
    payload["report"]["gating"] = gating.clone();
    payload["report"]["advisory"] = advisory.clone();
    viewer_html(template, &payload)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn display_start_push_uses_the_outward_face_at_a_shared_edge() {
        use crate::start::{RELAX_CLEARANCE, RepulsionWork, SelfRepulsionOptions};
        let skin = [
            Vec3::new(0., -1., 0.),
            Vec3::new(0., 1., 0.),
            Vec3::new(-1., 0., 0.),
            Vec3::new(0., 0., -1.),
        ];
        let far = Vec3::new(0.1, 0., 0.);
        for faces in [[[0, 1, 2], [1, 0, 3]], [[1, 0, 3], [0, 1, 2]]] {
            let display = ReplayContact::new(&skin, &faces).unwrap();
            let mut points = [Vec3::new(0.003, 0., 0.001), far];
            let mut work = RepulsionWork::new(SelfRepulsionOptions::default());
            display.clear_start_band(&mut points, &mut work).unwrap();
            assert_eq!(points, [Vec3::new(RELAX_CLEARANCE, 0., 0.001), far]);
        }
    }

    #[test]
    fn displayed_hand_crossing_refuses_even_with_clear_neighbouring_poses() {
        let hand = [Vec3::ZERO, Vec3::new(1., 0., 0.), Vec3::new(0., 1., 0.)];
        let mut body = ReplayContact::new(&hand, &[[0, 1, 2]]).unwrap();
        let crossed = [
            Vec3::new(0.2, 0.2, -0.2),
            Vec3::new(0.4, 0.2, 0.2),
            Vec3::new(0.2, 0.4, 0.2),
        ];
        let raised = crossed.map(|v| v + Vec3::new(0., 0., 1.));
        body.check(&raised, &[[0, 1, 2]], 87).unwrap();
        let refusal = body.check(&crossed, &[[0, 1, 2]], 88).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::IntersectingTrajectory);
        assert!(refusal.message.contains("frame 88"));
        body.check(&raised, &[[0, 1, 2]], 89).unwrap();
    }

    #[test]
    fn swept_vertex_requires_strict_piercing_and_spends_the_candidate_allowance() {
        let body = [Vec3::ZERO, Vec3::new(1., 0., 0.), Vec3::new(0., 1., 0.)];
        let mut contact = ReplayContact::new(&body, &[[0, 1, 2]]).unwrap();
        let face = [[0, 1, 2]];
        let sweep = |x, y, z| {
            [
                Vec3::new(x, y, z),
                Vec3::new(2., 0., z),
                Vec3::new(0., 2., z),
            ]
        };
        let start = sweep(0.25, 0.25, -1.);
        let end = sweep(0.25, 0.25, 3.);
        let hit = contact
            .vertex_piercing(&start, &end, &face, &mut 1)
            .unwrap()
            .unwrap();
        assert_eq!((hit.vertex, hit.cloth_face, hit.body_face), (0, 0, 0));
        assert_eq!(hit.fraction, 0.25);
        assert_eq!(hit.positions[0], Vec3::new(0.25, 0.25, 0.));
        let error = contact
            .vertex_piercing(&start, &end, &face, &mut 0)
            .err()
            .unwrap();
        assert_eq!(error.code, RefusalCode::BudgetExceeded);
        for (p, q) in [
            (start, start),
            (start, sweep(0.25, 0.25, 0.)),
            (sweep(0.25, 0., -1.), sweep(0.25, 0., 1.)),
            (sweep(0.125, 0.25, 0.), sweep(0.25, 0.25, 0.)),
        ] {
            assert!(
                contact
                    .vertex_piercing(&p, &q, &face, &mut 32)
                    .unwrap()
                    .is_none()
            );
        }
    }

    /// The solver's contact has the lower face, so only the upper one, a finger it leaves out, is swept. A
    /// solved pose that crosses either is refused.
    #[test]
    fn a_face_the_contact_surface_shares_is_left_out_of_the_line_sweep_only() {
        let square = |z| {
            [
                Vec3::new(0., 0., z),
                Vec3::new(1., 0., z),
                Vec3::new(0., 1., z),
            ]
        };
        let skin = [square(0.), square(1.)].concat();
        let faces = [[0, 1, 2], [3, 4, 5]];
        // The same corners under other numbers, and a face that shares only two of the finger's.
        let mut trimmed = [square(0.), square(1.)].concat();
        trimmed[5].z = 0.5;
        let mut contact =
            ReplayContact::for_drape((&skin, &faces), (&trimmed, &[[1, 2, 0], [3, 4, 5]])).unwrap();
        let cloth = |z| {
            [
                Vec3::new(0.25, 0.25, z),
                Vec3::new(2., 0., z + 9.),
                Vec3::new(0., 2., z + 9.),
            ]
        };
        let mut sweep = |z0, z1| {
            contact
                .vertex_piercing(&cloth(z0), &cloth(z1), &[[0, 1, 2]], &mut 8)
                .unwrap()
                .map(|hit| hit.body_face)
        };
        assert_eq!(sweep(-0.5, 0.5), None);
        assert_eq!(sweep(0.5, 1.5), Some(1));
        assert_eq!(sweep(-0.5, 1.5), Some(1));
        for z in [-0.5, 0.5] {
            assert!(contact.check(&cloth(z), &[[0, 1, 2]], 1).is_err());
        }
    }

    #[test]
    fn swept_vertex_clamps_extreme_asymmetry_and_refuses_malformed_inputs() {
        let body = [Vec3::ZERO, Vec3::new(1., 0., 0.), Vec3::new(0., 1., 0.)];
        let mut contact = ReplayContact::new(&body, &[[0, 1, 2]]).unwrap();
        let face = [[0, 1, 2]];
        let sweep = |z| {
            [
                Vec3::new(0.25, 0.25, z),
                Vec3::new(2., 0., z),
                Vec3::new(0., 2., z),
            ]
        };
        for (z0, z1) in [(-1e-6, 1e4), (-1e4, 1e-6)] {
            let hit = contact
                .vertex_piercing(&sweep(z0), &sweep(z1), &face, &mut 8)
                .unwrap()
                .unwrap();
            assert!(hit.fraction.is_finite() && (0.0..=1.0).contains(&hit.fraction));
            assert!(hit.positions.iter().all(|p| p.is_finite()));
            assert!(hit.positions[0].z.abs() < 1e-9);
        }
        assert_eq!(
            contact
                .vertex_piercing(&sweep(-1.)[..2], &sweep(1.), &face, &mut 8)
                .err()
                .unwrap()
                .code,
            RefusalCode::InvalidDocument
        );
        assert_eq!(
            contact
                .vertex_piercing(&sweep(-1.), &sweep(1.), &[[0, 1, 9]], &mut 8)
                .err()
                .unwrap()
                .code,
            RefusalCode::DegenerateGeometry
        );
        assert_eq!(
            contact
                .vertex_piercing(&sweep(f64::NAN), &sweep(1.), &face, &mut 8)
                .err()
                .unwrap()
                .code,
            RefusalCode::NonFinite
        );
    }

    #[test]
    fn recorded_cloth_can_touch_its_seam_but_cannot_cross_another_panel() {
        let mut contact = ReplayContact::new(&[], &[]).unwrap();
        let mut points = [
            Vec3::ZERO,
            Vec3::new(1., 0., 0.),
            Vec3::new(0., 1., 0.),
            Vec3::ZERO,
            Vec3::new(1., 0., 0.),
            Vec3::new(0., -1., 0.),
        ];
        let faces = [[0, 1, 2], [3, 4, 5]];
        contact.check(&points, &faces, 12).unwrap();
        points[3..].copy_from_slice(&[
            Vec3::new(0.2, 0.2, -0.2),
            Vec3::new(0.4, 0.2, 0.2),
            Vec3::new(0.2, 0.4, 0.2),
        ]);
        let err = contact.check(&points, &faces, 13).unwrap_err();
        assert_eq!(err.code, RefusalCode::IntersectingTrajectory);
        assert!(
            err.message
                .contains("13: cloth triangle 0 crosses cloth triangle 1")
        );
    }

    /// Horn's rotation recovers a known rotation and translation; slerp ends at its ends.
    #[test]
    fn horn_and_slerp() {
        let a = vec![
            Vec3::new(0.1, 0.0, 0.0),
            Vec3::new(0.0, 0.2, 0.0),
            Vec3::new(0.0, 0.0, 0.3),
            Vec3::new(0.1, 0.1, 0.1),
        ];
        let (s, c) = det::sin_cos(0.7);
        let q: Quat = [c, s * 0.6, 0.0, s * 0.8];
        let t = Vec3::new(0.3, -0.2, 0.5);
        let b: Vec<Vec3> = a.iter().map(|p| rotate(q, *p) + t).collect();
        let (q2, t2) = horn(&a, &b);
        for (p, w) in a.iter().zip(&b) {
            assert!((rotate(q2, *p) + t2 - *w).norm() < 1e-14);
        }
        let q0 = [1.0, 0.0, 0.0, 0.0];
        assert!(
            slerp(q0, q, 0.0)
                .iter()
                .zip(&q0)
                .all(|(x, y)| (x - y).abs() < 1e-15)
        );
        assert!(
            slerp(q0, q, 1.0)
                .iter()
                .zip(&q)
                .all(|(x, y)| (x - y).abs() < 1e-14)
        );
    }

    #[test]
    fn viewer_panels_trace_mirrors_and_folds_and_refuse_stale_maps() {
        let mut piece = json!({
            "id":"panel","vertices":{"a":[0,0],"b":[60,0],"c":[60,90],"d":[0,90]},
            "edges":[{"id":"hem","from":"a","to":"b"},{"id":"side","from":"b","to":"c"},
                     {"id":"top","from":"c","to":"d"},{"id":"cb","from":"d","to":"a"}],
            "placement":{"part":"torso"},"cut":{"qty":2},"sim_scale":[0.95,1.1]
        });
        for folded in [false, true] {
            if folded {
                piece["cut"] = json!({"qty":1,"on_fold":"cb"});
            }
            let pattern = ftx_pattern::Pattern::new(json!({
                "schema":"fabric-pattern/1","units":"mm","pieces":[piece],"seams":[]
            }));
            let mesh = crate::build_garment(&pattern, 12.).unwrap();
            let mut board = board_layout(&mesh);
            let mut map = pattern_mesh_map(&mesh);
            let panels = viewer_panels(&pattern, &map, &board).unwrap();
            let left = panels.as_array().unwrap().last().unwrap();
            let hem = left["edges"].as_array().unwrap().last().unwrap();
            assert_eq!(left["instance"], if folded { "panel" } else { "panel.L" });
            assert_eq!(left["piece"], "panel");
            assert_eq!(hem["id"], if folded { "hem.L" } else { "hem" });
            assert_eq!(hem["source"], "hem");
            assert_eq!(hem["from"], "a");
            assert_eq!(hem["to"], "b");
            let key = if folded { "panel/hem.L" } else { "panel.L/hem" };
            assert_eq!(hem["samples"], map["edges"][key]);
            let original = board[0];
            board[0].x += 0.001;
            assert!(viewer_panels(&pattern, &map, &board).is_none());
            board[0] = original;
            map["edges"][key][1] = json!(board.len());
            assert!(viewer_panels(&pattern, &map, &board).is_none());
        }
    }

    /// The fold of two seamed rectangles: frame 0 is the board, the last fold frame is the wrap, every
    /// roll-up frame keeps edge lengths within 1 % (an isometry up to chord vs arc), and the zip ends on
    /// the start it was given.
    #[test]
    fn fold_kinematics() {
        use crate::start::{PartFrame, wrap_points};
        let rect = |id: &str, w: f64| {
            json!({
                "id": id, "name": id,
                "vertices": {"a": [0, 0], "b": [w, 0], "c": [w, 120.0], "d": [0, 120.0]},
                "edges": [
                    {"id": "bottom", "from": "a", "to": "b"}, {"id": "right", "from": "b", "to": "c"},
                    {"id": "top", "from": "c", "to": "d"}, {"id": "left", "from": "d", "to": "a"}
                ],
                "notches": [], "cut": {"qty": 1}, "grain": [[10, 10], [10, 40]],
                "placement": {"part": "torso"}
            })
        };
        let doc = json!({
            "schema": "fabric-pattern/1", "units": "mm",
            "pieces": [rect("A", 150.0), rect("B", 130.0)],
            "seams": [{"id": "s_1", "a": "A/right", "b": "B/left"}]
        });
        let mesh = crate::build_garment(&ftx_pattern::Pattern::new(doc), 12.0).unwrap();
        let frame = PartFrame {
            origin: Vec3::ZERO,
            up: Vec3::new(0.0, 0.0, 1.0),
            front: Vec3::new(0.0, -1.0, 0.0),
            lat: Vec3::new(1.0, 0.0, 0.0),
        };
        let places: Vec<WrapPlacement> = [(0.0, 150.0), (40.0, 0.0)]
            .iter()
            .map(|&(theta_deg, x0)| WrapPlacement {
                frame,
                h0: 500.0,
                radius: 90.0,
                theta_deg,
                x0,
                mirrored: false,
                own_side: false,
                own_side_left: false,
                plane_y0: None,
                flutes: None,
                hem_lift: None,
            })
            .collect();
        let board = board_layout(&mesh);
        let frames = fold_frames(&mesh, &places, &board, FOLD_FRAMES);
        // The first instance starts its flight at frame 0 (w = 0): the board up to rounding.
        assert!(
            frames[0]
                .iter()
                .zip(&board)
                .all(|(a, b)| (*a - *b).norm() < 1e-15)
        );
        let edges = face_edges(&mesh.faces);
        for (k, (&(lo, hi), p)) in mesh.inst_range.iter().zip(&places).enumerate() {
            let wrapped = wrap_points(&mesh.verts2d[lo..hi], p);
            assert_eq!(
                &frames[FOLD_FRAMES - 1][lo..hi],
                &wrapped[..],
                "instance {k}"
            );
            for kk in [0.0, 0.3, 0.7, 0.99] {
                let r = roll_points(&mesh.verts2d[lo..hi], p, kk);
                for &(a, b) in edges.iter().filter(|e| (lo..hi).contains(&e.0)) {
                    let l3 = (r[a - lo] - r[b - lo]).norm();
                    let l2 = (mesh.verts2d[a] - mesh.verts2d[b]).norm() * MM;
                    assert!((l3 / l2 - 1.0).abs() < 0.01, "k {kk}: {l3} vs {l2}");
                }
            }
        }
        let start: Vec<Vec3> = board
            .iter()
            .map(|p| *p + Vec3::new(0.0, 0.1, 0.0))
            .collect();
        let zip = zip_frames(&board, &start);
        for mut frame in frames {
            let before = frame.clone();
            separate_panels(&mut frame, &mesh.inst_range);
            for &(lo, hi) in &mesh.inst_range {
                for i in lo..hi {
                    assert!(((frame[i] - frame[lo]) - (before[i] - before[lo])).norm() < 1e-12);
                }
            }
            for adjacent in mesh.inst_range.windows(2) {
                let [(a, b), (c, d)] = adjacent else {
                    unreachable!()
                };
                let right = frame[*a..*b]
                    .iter()
                    .map(|p| p.x)
                    .fold(f64::NEG_INFINITY, f64::max);
                let left = frame[*c..*d]
                    .iter()
                    .map(|p| p.x)
                    .fold(f64::INFINITY, f64::min);
                assert!((left - right - 0.04).abs() < 1e-12);
            }
        }
        assert_eq!(zip.len(), ZIP_FRAMES);
        assert_eq!(zip[0], board);
        assert!(
            zip[ZIP_FRAMES - 1]
                .iter()
                .zip(&start)
                .all(|(a, b)| (*a - *b).norm() < 1e-15)
        );
    }

    #[test]
    fn base64_matches_the_standard() {
        assert_eq!(b64(b""), "");
        assert_eq!(b64(b"f"), "Zg==");
        assert_eq!(b64(b"fo"), "Zm8=");
        assert_eq!(b64(b"foo"), "Zm9v");
        assert_eq!(b64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn viewer_embeds_offline_modules_without_reinterpreting_payload_text() {
        let template = include_str!("../../../assets/fold_viewer_template.html");
        let payload = json!({"title":"__FTX_THREE_MODULE__ </script><&\" (test)","schema":"fabric-fold-viewer/1"});
        let html = viewer_html(template, &payload).unwrap();
        let imports: Value = serde_json::from_str(
            html.split("<script type=\"importmap\">")
                .nth(1)
                .unwrap()
                .split("</script>")
                .next()
                .unwrap(),
        )
        .unwrap();
        for name in ["three", "three/addons/controls/OrbitControls.js"] {
            assert!(
                imports["imports"][name]
                    .as_str()
                    .unwrap()
                    .starts_with("data:text/javascript;base64,")
            );
        }
        assert_eq!(imports["imports"].as_object().unwrap().len(), 2);
        assert!(html.contains(include_str!("../../../assets/three-r160/LICENSE")));
        assert!(!html.contains("https://cdn.jsdelivr.net/"));
        assert!(!html.contains("__FTX_ORBIT_CONTROLS__"));
        assert!(!html.contains("__FTX_VIEWER_LICENSE__"));
        assert!(html.contains(&payload.to_string().replace("</", "<\\/")));
        assert!(html.contains(
            "<title>__FTX_THREE_MODULE__ &lt;/script&gt;&lt;&amp;&quot; Fold-up</title>"
        ));
    }

    #[test]
    fn viewer_refuses_missing_or_duplicated_template_markers() {
        let template = include_str!("../../../assets/fold_viewer_template.html");
        for marker in [
            "/*__FOLD_DATA__*/null",
            "__FTX_THREE_MODULE__",
            "__FTX_ORBIT_CONTROLS__",
            "__FTX_VIEWER_LICENSE__",
        ] {
            assert!(viewer_html(&template.replace(marker, ""), &json!({})).is_err());
            assert!(viewer_html(&format!("{template}{marker}"), &json!({})).is_err());
        }
    }

    #[test]
    fn empty_ranges_empty_frames_and_zero_quaternion_stay_finite_and_do_not_panic() {
        let mesh = GarmentMesh {
            instances: Vec::new(),
            verts2d: Vec::new(),
            faces: Vec::new(),
            owner: Vec::new(),
            inst_range: vec![(0, 0)],
            pairs: Vec::new(),
            seams: Vec::new(),
            corner: std::collections::BTreeMap::new(),
            index: std::collections::BTreeMap::new(),
            creases: Vec::new(),
            closure_pairs: 0,
        };
        assert!(board_layout(&mesh).is_empty());

        let mut frame = vec![Vec3::new(1.0, 2.0, 3.0)];
        separate_panels(&mut frame, &[(0, 0)]);
        assert_eq!(frame, vec![Vec3::new(1.0, 2.0, 3.0)]);
        separate_panels(&mut frame, &[(0, 0), (0, 1)]);
        assert!(frame[0].is_finite());

        assert_eq!(
            rotate([0.0; 4], Vec3::new(1.0, 2.0, 3.0)),
            Vec3::new(1.0, 2.0, 3.0)
        );
        let sq = slerp([0.0; 4], [0.0; 4], 0.5);
        assert!(sq.iter().all(|v| v.is_finite()));

        let extras = ViewerExtras {
            contact_replay: false,
            title: "Empty",
            style: "EMPTY",
            body: (&[], &[]),
            gating: vec![],
            advisory: vec![],
            settled: true,
            arm_deg: 35.0,
        };
        let payload = viewer_payload(&mesh, &FoldUp::default(), &extras, 60);
        assert_eq!(payload["frames"], 0);
        assert_eq!(payload["lo"], json!([0.0, 0.0, 0.0]));
        assert_eq!(payload["hi"], json!([0.0, 0.0, 0.0]));
    }
}
