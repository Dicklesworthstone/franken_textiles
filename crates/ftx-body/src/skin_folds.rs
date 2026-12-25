//! Skin folds of a posed clothing collider. Skinning gives no flesh contact, so a baby's lips, a full arm
//! against the chest or a full bust can push a few millimetres into the skin beside it, and a collider that
//! crosses itself has no inside or outside for cloth. Where that happens both sides give way until they
//! clear. Every crossing vertex takes a small step out of the skin it is under and another toward the mean of
//! its neighbours: the first parts two sheets that lie on each other, such as the arm and the chest in the
//! armpit, and the second opens a tight crease, such as the corner of the lips, which the first alone crumples.
//! The move is bounded and reported; a deeper overlap is left as it was, for the consumer's surface audit to
//! refuse. A skin that does not cross itself is returned unchanged, bit for bit. The displayed skin takes the
//! same moves ([`displayed_skin`]); the measured skin never moves.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, Vec3};
use serde::Serialize;

use crate::drape::{
    DEFAULT_POSE_AUDIT_PAIR_BUDGET, FootCollider, HandCollider, SkinMesh, clothing_skin_with_limbs,
    self_crossings, skin_mesh,
};
use crate::model::AnnyModel;

/// The farthest a collider vertex may retreat to clear a skin fold (m). On 39 posed bodies from average to
/// 16 % broader (babies of 56 to 80 cm and adults) half needed 3 mm, nine in ten 7 mm and the worst 10.4 mm.
pub const MAX_FOLD_MOVE_M: f64 = 12e-3;
/// How far a crossing vertex moves out of the skin it is under, per step.
const STEP_M: f64 = 2.5e-4;
/// It also moves half the way to the mean of its neighbours, at most this far per step: on an adult's long
/// edges half the way is centimetres.
const MAX_PULL_M: f64 = 7.5e-4;
/// Those bodies took 20 steps at most.
const MAX_STEPS: usize = 30;

/// Where and how far a collider was moved to stop it crossing itself.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FoldRepair {
    /// Crossing triangle pairs before the repair.
    pub crossing_pairs: usize,
    /// Collider vertices moved.
    pub vertices_moved: usize,
    /// The largest move (mm), at most [`MAX_FOLD_MOVE_M`].
    pub max_move_mm: f64,
    /// The bones that carry the crossing skin (dominant skinning weight), sorted.
    pub bones: Vec<String>,
}

/// The collider cloth meets: [`clothing_skin_with_limbs`], with shallow skin folds pressed apart
/// ([`SkinMesh::folds`] records the repair).
///
/// # Errors
/// As [`clothing_skin_with_limbs`] and [`SkinMesh::audit_self_intersections`].
pub fn clothing_collider(
    model: &AnnyModel,
    vertices: &[Vec3],
    hands: HandCollider,
    feet: FootCollider,
) -> Result<SkinMesh, Refusal> {
    let mut skin = clothing_skin_with_limbs(model, vertices, hands, feet)?;
    let crossings = self_crossings(
        &skin.vertices,
        &skin.triangles,
        DEFAULT_POSE_AUDIT_PAIR_BUDGET,
    )?
    .1;
    let Some(depth) = press_apart(&mut skin.vertices, &skin.triangles, &crossings)? else {
        return Ok(skin);
    };
    let data = model.data();
    let k = data.header.counts.influences;
    let bones: BTreeSet<&str> = crossings
        .iter()
        .flat_map(|&[a, b]| [skin.triangles[a], skin.triangles[b]])
        .flatten()
        .filter_map(|v| {
            // Synthetic cap and hull vertices have no source and no bone.
            let source = skin.source_vertex[v];
            let row = data
                .vertex_bone_weights
                .get(source.checked_mul(k)?..)?
                .get(..k)?;
            let best = (0..k).fold(0, |b, j| if row[j] > row[b] { j } else { b });
            let bone = data.vertex_bone_indices[source * k + best] as usize;
            Some(data.header.labels.bones[bone].as_str())
        })
        .collect();
    skin.folds = Some(FoldRepair {
        crossing_pairs: crossings.len(),
        vertices_moved: depth.iter().filter(|&&d| d > 0.0).count(),
        max_move_mm: 1000.0 * depth.iter().fold(0.0, |a: f64, &d| a.max(d)),
        bones: bones.into_iter().map(str::to_owned).collect(),
    });
    skin.remeasure();
    Ok(skin)
}

/// The skin to draw and to check a drape against: [`skin_mesh`] of the posed body, with each fold that
/// `collider` pressed apart in the same place. Skin that passes through itself has no outside there, and
/// cloth in the gap the collider opened would always cross one side of it. The posed vertices, which are
/// what is measured, do not change; [`SkinMesh::folds`] says what was moved.
///
/// # Errors
/// As [`skin_mesh`].
pub fn displayed_skin(
    vertices: &[Vec3],
    faces: &[[u32; 3]],
    collider: &SkinMesh,
) -> Result<SkinMesh, Refusal> {
    let mut skin = skin_mesh(vertices, faces)?;
    if collider.folds.is_none() {
        return Ok(skin);
    }
    let pressed: BTreeMap<usize, Vec3> = collider
        .source_vertex
        .iter()
        .zip(&collider.vertices)
        .filter(|&(&source, &at)| vertices.get(source).is_some_and(|&from| from != at))
        .map(|(&source, &at)| (source, at))
        .collect();
    for (at, source) in skin.vertices.iter_mut().zip(&skin.source_vertex) {
        if let Some(&moved) = pressed.get(source) {
            *at = moved;
        }
    }
    skin.folds.clone_from(&collider.folds);
    skin.remeasure();
    Ok(skin)
}

/// Moves the crossing parts of a closed surface apart until nothing crosses. Returns how far each vertex
/// went, or `None`, with `vertices` untouched, when nothing crossed or [`MAX_FOLD_MOVE_M`] is not enough.
fn press_apart(
    vertices: &mut [Vec3],
    triangles: &[[usize; 3]],
    crossings: &[[usize; 2]],
) -> Result<Option<Vec<f64>>, Refusal> {
    if crossings.is_empty() {
        return Ok(None);
    }
    let mut beside: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for t in triangles {
        for k in 0..3 {
            beside
                .entry(t[k])
                .or_default()
                .extend([t[(k + 1) % 3], t[(k + 2) % 3]]);
        }
    }
    let mut moved = vertices.to_vec();
    let mut crossings = crossings.to_vec();
    for _ in 0..MAX_STEPS {
        // For every crossing vertex, the summed unit normals of the triangles its own triangles cross.
        let mut out: BTreeMap<usize, Vec3> = BTreeMap::new();
        for &[a, b] in &crossings {
            for (under, over) in [(a, b), (b, a)] {
                let [p, q, r] = triangles[over].map(|i| moved[i]);
                let normal = (q - p).cross(r - p).normalized();
                for v in triangles[under] {
                    *out.entry(v).or_insert(Vec3::ZERO) += normal;
                }
            }
        }
        let next: Vec<(usize, Vec3)> = out
            .into_iter()
            .map(|(v, way)| {
                let near = &beside[&v];
                let sum = near.iter().fold(Vec3::ZERO, |s, &u| s + moved[u]);
                let at = moved[v];
                let pull = (sum / near.len() as f64 - at) * 0.5;
                let pull = pull.normalized() * pull.norm().min(MAX_PULL_M);
                (v, at + way.normalized() * STEP_M + pull)
            })
            .collect();
        for (v, at) in next {
            moved[v] = at;
        }
        let depth: Vec<f64> = vertices
            .iter()
            .zip(&moved)
            .map(|(&from, &to)| (to - from).norm())
            .collect();
        if depth.iter().any(|&d| d > MAX_FOLD_MOVE_M) {
            return Ok(None);
        }
        crossings = self_crossings(&moved, triangles, DEFAULT_POSE_AUDIT_PAIR_BUDGET)?.1;
        if crossings.is_empty() {
            vertices.copy_from_slice(&moved);
            return Ok(Some(depth));
        }
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two closed 40 mm boxes with `n` by `n` cells a side, whose facing sides overlap by `overlap` metres; the
    /// second is smaller across.
    fn boxes(n: usize, overlap: f64) -> (Vec<Vec3>, Vec<[usize; 3]>) {
        let (mut vertices, mut triangles) = (Vec::new(), Vec::new());
        for (lo, hi) in [
            ([0.0, 0.0, 0.0], [0.04, 0.04, 0.04]),
            (
                [0.04 - overlap, 0.005, 0.003],
                [0.08 - overlap, 0.034, 0.036],
            ),
        ] {
            let mut index: BTreeMap<[usize; 3], usize> = BTreeMap::new();
            let mut corner = |c: [usize; 3]| {
                *index.entry(c).or_insert_with(|| {
                    let at = |k: usize| lo[k] + (hi[k] - lo[k]) * c[k] as f64 / n as f64;
                    vertices.push(Vec3::new(at(0), at(1), at(2)));
                    vertices.len() - 1
                })
            };
            for axis in 0..3 {
                for (level, a, b) in (0..2 * n * n).map(|i| (i / (n * n) * n, i / n % n, i % n)) {
                    let mut cell =
                        [(a, b), (a + 1, b), (a + 1, b + 1), (a, b + 1)].map(|(p, q)| {
                            let mut c = [level; 3];
                            c[(axis + 1) % 3] = p;
                            c[(axis + 2) % 3] = q;
                            corner(c)
                        });
                    if level == 0 {
                        cell.reverse();
                    }
                    let [p, q, r, s] = cell;
                    triangles.extend([[p, q, r], [p, r, s]]);
                }
            }
        }
        (vertices, triangles)
    }

    fn crossing(vertices: &[Vec3], triangles: &[[usize; 3]]) -> Vec<[usize; 2]> {
        self_crossings(vertices, triangles, DEFAULT_POSE_AUDIT_PAIR_BUDGET)
            .unwrap()
            .1
    }

    #[test]
    fn a_shallow_overlap_is_pressed_apart_and_the_rest_stays() {
        // Coarse and finer sheets, as in an armpit. At 4 mm a step of fixed length toward the neighbours or
        // inward never ended the crossing on either mesh.
        for (n, overlap) in [(4, 0.002), (4, 0.004), (6, 0.004)] {
            let (mut vertices, triangles) = boxes(n, overlap);
            let before = vertices.clone();
            let pairs = crossing(&vertices, &triangles);
            assert!(!pairs.is_empty());
            let depth = press_apart(&mut vertices, &triangles, &pairs)
                .unwrap()
                .unwrap_or_else(|| panic!("{n} cells, {overlap} m: not cleared"));
            assert!(crossing(&vertices, &triangles).is_empty());
            for (v, &d) in depth.iter().enumerate() {
                assert!(d <= MAX_FOLD_MOVE_M);
                assert!(((vertices[v] - before[v]).norm() - d).abs() < 1e-12);
            }
            // Both sides give way, and the far sides stay where they were.
            let (first, second) = depth.split_at(depth.len() / 2);
            for side in [first, second] {
                assert!(side.iter().any(|&d| d > 0.0) && side.contains(&0.0));
            }
        }
    }

    #[test]
    fn the_displayed_skin_takes_the_moves_of_a_pressed_collider_and_no_others() {
        let (vertices, triangles) = boxes(4, -0.001);
        let faces: Vec<[u32; 3]> = triangles.iter().map(|t| t.map(|i| i as u32)).collect();
        let plain = skin_mesh(&vertices, &faces).unwrap();
        let mut collider = plain.clone();
        assert_eq!(collider.vertices[5].x, 0.0, "on the face at x = 0");
        collider.vertices[5] += Vec3::new(-0.002, 0.0, 0.0);
        // A vertex the collider made itself has no source, whatever its position.
        collider.vertices.push(Vec3::new(1.0, 1.0, 1.0));
        collider.source_vertex.push(usize::MAX);
        let shown = displayed_skin(&vertices, &faces, &collider).unwrap();
        assert_eq!(shown.vertices, plain.vertices);
        assert_eq!(shown.folds, None);
        collider.folds = Some(FoldRepair {
            crossing_pairs: 1,
            vertices_moved: 1,
            max_move_mm: 2.0,
            bones: Vec::new(),
        });
        let shown = displayed_skin(&vertices, &faces, &collider).unwrap();
        assert_eq!(
            shown.vertices[..],
            collider.vertices[..plain.vertices.len()]
        );
        assert_ne!(shown.vertices, plain.vertices);
        assert_eq!(shown.triangles, plain.triangles);
        assert_eq!(shown.folds, collider.folds);
        assert!(shown.report.volume != plain.report.volume);
    }

    #[test]
    fn a_deep_overlap_and_a_clear_surface_are_left_alone() {
        for overlap in [0.016, -0.001] {
            let (mut vertices, triangles) = boxes(6, overlap);
            let before = vertices.clone();
            let pairs = crossing(&vertices, &triangles);
            assert_eq!(pairs.is_empty(), overlap < 0.0);
            assert_eq!(
                press_apart(&mut vertices, &triangles, &pairs).unwrap(),
                None
            );
            assert_eq!(vertices, before);
        }
    }
}
