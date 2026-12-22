//! Skin folds of a posed clothing collider. Skinning gives no flesh contact, so a baby's lips, a full arm
//! against the chest or a full bust can push a few millimetres into the skin beside it, and a collider that
//! crosses itself has no inside or outside for cloth. Where that happens both sides give way until they
//! clear: a bulge sinks, a crease fills, and flat skin retreats inward. (Moving every vertex inward along its
//! own normal closes a tight crease, such as the corner of the lips, on itself.) The move is bounded and
//! reported; a deeper overlap is left as it was, for the consumer's surface audit to refuse. A skin that does
//! not cross itself is returned unchanged, bit for bit. The displayed and measured skin never moves.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, Vec3};
use serde::Serialize;

use crate::drape::{
    DEFAULT_POSE_AUDIT_PAIR_BUDGET, FootCollider, HandCollider, SkinMesh, clothing_skin_with_limbs,
    self_crossings,
};
use crate::model::AnnyModel;

/// The farthest a collider vertex may retreat to clear a skin fold (m).
pub const MAX_FOLD_MOVE_M: f64 = 5e-3;
const STEP_M: f64 = 2.5e-4;
/// A vertex beside a moved one follows it, less this fraction of their distance, so no crater forms.
const SPREAD: f64 = 0.5;
/// How far a crossing vertex heads inward as well as toward the mean of its neighbours, in mean edge
/// lengths. It decides the direction only where the skin is flat and that mean is the vertex itself.
const INWARD: f64 = 0.5;
/// Twice the steps a straight move to [`MAX_FOLD_MOVE_M`] takes. A vertex may turn as it goes, so its
/// distance alone does not end the search.
const MAX_STEPS: usize = 40;

/// Where and how far a collider was pressed in to stop it crossing itself.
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
    let start = vertices.to_vec();
    let mut beside: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    let mut around: Vec<Vec<usize>> = vec![Vec::new(); start.len()];
    for (f, t) in triangles.iter().enumerate() {
        for k in 0..3 {
            around[t[k]].push(f);
            beside
                .entry(t[k])
                .or_default()
                .extend([t[(k + 1) % 3], t[(k + 2) % 3]]);
        }
    }
    let mut shift = vec![Vec3::ZERO; start.len()];
    let mut moved = start.clone();
    let mut crossings = crossings.to_vec();
    let mut steps = 0;
    while !crossings.is_empty() {
        if steps == MAX_STEPS {
            return Ok(None);
        }
        steps += 1;
        let pressed: BTreeSet<usize> = crossings
            .iter()
            .flat_map(|&[a, b]| [triangles[a], triangles[b]])
            .flatten()
            .collect();
        for &v in &pressed {
            let (at, near) = (moved[v], &beside[&v]);
            let (mut toward, mut reach) = (Vec3::ZERO, 0.0);
            for &u in near {
                toward += moved[u] - at;
                reach += (moved[u] - at).norm();
            }
            let mut normal = Vec3::ZERO;
            for &f in &around[v] {
                let [a, b, c] = triangles[f].map(|i| moved[i]);
                normal += (b - a).cross(c - a);
            }
            let way = (toward - normal.normalized() * (INWARD * reach)) / near.len() as f64;
            shift[v] += way.normalized() * STEP_M;
        }
        let mut pending: Vec<usize> = pressed.into_iter().collect();
        while let Some(v) = pending.pop() {
            let gone = shift[v].norm();
            for &u in &beside[&v] {
                let follow = gone - SPREAD * (start[v] - start[u]).norm();
                if follow > shift[u].norm() + 1e-12 {
                    shift[u] = shift[v] * (follow / gone);
                    pending.push(u);
                }
            }
        }
        if shift.iter().any(|s| s.norm() > MAX_FOLD_MOVE_M + 1e-12) {
            return Ok(None);
        }
        for (v, &s) in shift.iter().enumerate() {
            moved[v] = start[v] + s;
        }
        crossings = self_crossings(&moved, triangles, DEFAULT_POSE_AUDIT_PAIR_BUDGET)?.1;
    }
    vertices.copy_from_slice(&moved);
    Ok(Some(shift.iter().map(|s| s.norm()).collect()))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Two closed 20 mm cubes whose facing sides overlap by `overlap` metres; the second is smaller across.
    fn cubes(overlap: f64) -> (Vec<Vec3>, Vec<[usize; 3]>) {
        let faces = [
            [0, 2, 1],
            [0, 3, 2],
            [4, 5, 6],
            [4, 6, 7],
            [0, 1, 5],
            [0, 5, 4],
            [1, 2, 6],
            [1, 6, 5],
            [2, 3, 7],
            [2, 7, 6],
            [3, 0, 4],
            [3, 4, 7],
        ];
        let (mut vertices, mut triangles) = (Vec::new(), Vec::new());
        for (x0, inset) in [(0.0, 0.0), (0.02 - overlap, 0.004)] {
            let base = vertices.len();
            for z in [inset, 0.02 - inset] {
                for (x, y) in [(0.0, 0.0), (0.02, 0.0), (0.02, 1.0), (0.0, 1.0)] {
                    vertices.push(Vec3::new(x0 + x, inset + y * (0.02 - 2.0 * inset), z));
                }
            }
            triangles.extend(faces.map(|t| t.map(|i| base + i)));
        }
        (vertices, triangles)
    }

    fn crossing(vertices: &[Vec3], triangles: &[[usize; 3]]) -> Vec<[usize; 2]> {
        self_crossings(vertices, triangles, 1000).unwrap().1
    }

    #[test]
    fn a_shallow_overlap_is_pressed_apart_and_the_rest_stays() {
        let (mut vertices, triangles) = cubes(0.002);
        let before = vertices.clone();
        let pairs = crossing(&vertices, &triangles);
        assert!(!pairs.is_empty());
        let depth = press_apart(&mut vertices, &triangles, &pairs)
            .unwrap()
            .unwrap();
        assert!(crossing(&vertices, &triangles).is_empty());
        for (v, &d) in depth.iter().enumerate() {
            assert!(d <= MAX_FOLD_MOVE_M);
            assert!(((vertices[v] - before[v]).norm() - d).abs() < 1e-12);
        }
        // Both sides give way.
        assert!(depth[..8].iter().any(|&d| d > 0.0) && depth[8..].iter().any(|&d| d > 0.0));
    }

    #[test]
    fn a_deep_overlap_and_a_clear_surface_are_left_alone() {
        for overlap in [0.016, -0.001] {
            let (mut vertices, triangles) = cubes(overlap);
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
