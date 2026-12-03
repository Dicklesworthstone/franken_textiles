//! Source-bound continuum surfaces for admitted stitch graphs.
//!
//! Vertices are stitch-loop centres, one per source node. Free boundaries therefore follow
//! the outer loop centres; this discretization does not invent a half-stitch selvedge extension.
//! Faces join actual adjacent course loops and their owned parent arcs, never a filled bounding
//! rectangle. Rib bed changes do not change a loop's logical side of a declared tube.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Bound;

use ftx_core::{Refusal, RefusalCode, Vec2, det};
use ftx_pattern::knit::{Bed, CarrierId, KnitDoc, LoopKind, StitchNode};
use serde::{Deserialize, Serialize};

/// Topology admitted by the stitch-centre surface builder.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnitSurfaceTopology {
    /// A connected open panel, including held gaps and branches that bind off independently.
    Panel,
    /// A declared, connected torso, sleeve or beanie tube with two uncapped boundary rings.
    Tube,
}

/// Anatomical frame explicitly identified by an admitted drafting pathway.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnitSurfacePlacement {
    /// Existing torso tube or front-hanging panel placement.
    Torso,
    /// Source annulus bounded by the left wrist cuff and left armhole.
    LeftSleeve,
    /// Source annulus bounded by the right wrist cuff and right armhole.
    RightSleeve,
    /// Bottom-up beanie with its actual small open crown requiring separate manual finishing.
    Head,
}

/// Logical fabric side, independent of which needle bed temporarily holds a rib loop.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KnitSurfaceSide {
    /// Logical front half of a circular course.
    Front,
    /// Logical back half of a circular course.
    Back,
}

/// Exact source identity and course coordinates of one loop-centre vertex.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KnitSurfaceVertex {
    /// Unchanged source node identity.
    pub stitch_id: u32,
    /// Unchanged source course index.
    pub course: u32,
    /// Original physical needle coordinate; retained without half-gauge normalization.
    pub wale: i32,
    /// Logical tube side, or `None` for an open panel.
    pub logical_side: Option<KnitSurfaceSide>,
    /// Fabric wale index after an explicitly declared half-gauge layout is normalized.
    pub logical_wale: i32,
    /// Positive material-u distance along course growth, in metres.
    pub course_distance_m: f64,
    /// Index in the course contour: increasing wales for a panel; front ascending then
    /// back descending for a tube. This is not the machine's execution order.
    pub course_position: usize,
    /// Actual count of source loops in this course, including both logical tube sides.
    pub course_stitches: usize,
}

/// A deterministic surface with exact node and triangle source correspondence.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct KnitSurfaceMesh {
    /// Exact canonical hash of the source document used to construct this surface.
    pub pattern_sha256: String,
    /// Validated physical fabric topology.
    pub topology: KnitSurfaceTopology,
    /// Actual body part selected from the source's named boundary pair.
    pub placement: KnitSurfacePlacement,
    /// Whether course growth follows the selected body's frame `up` axis (proximal for a sleeve).
    pub course_growth_upward: bool,
    /// One loop-centre vertex per source node, in deterministic geometric course order.
    pub vertices: Vec<KnitSurfaceVertex>,
    /// Oriented manifold faces indexing the source-bound vertices.
    pub triangles: Vec<[usize; 3]>,
    /// Intrinsic charts in metres. Material +u is course growth (wale direction); +v
    /// is opposite the ordered course contour. Every triangle has positive chart area.
    /// Shared edges have the same metric on both incident triangles. A shaped tube need
    /// not admit one globally flat chart.
    pub tri_rest_m: Vec<[Vec2; 3]>,
    /// Source stitch IDs in exactly the same order as each triangle's vertices.
    pub triangle_stitch_ids: Vec<[u32; 3]>,
    /// Actual oriented topological boundaries, indexing `vertices`; no caps or virtual seams.
    pub boundary_loops: Vec<Vec<usize>>,
    /// Inclusive unchanged source course range.
    pub course_range: [u32; 2],
    /// Inclusive unchanged source physical wale range.
    pub wale_range: [i32; 2],
    /// Qualified blocked gauge converted from millimetres to metres, without clamping.
    pub wale_pitch_m: f64,
    /// Qualified blocked course height in metres, without clamping.
    pub course_height_m: f64,
}

impl KnitSurfaceMesh {
    /// Deterministic rest-gauge 3D stitch-centre coordinates in metres (z up, wearer facing `-y`).
    ///
    /// Panels lie flat in the `y = 0` plane centered horizontally on `wale_range`; tubes wrap
    /// each course into a regular polygon of chord length `wale_pitch_m` with outward-pointing
    /// triangle normals. Rest geometry only: no body placement, cloth draping, or fit claim.
    #[must_use]
    pub fn rest_positions_m(&self) -> Vec<[f64; 3]> {
        let is_tube = self.topology == KnitSurfaceTopology::Tube;
        let center_wale = 0.5 * (f64::from(self.wale_range[0]) + f64::from(self.wale_range[1]));
        let shaped_tube = is_tube
            && self.vertices.first().is_some_and(|first| {
                self.vertices.iter().any(|v| {
                    v.course_stitches != first.course_stitches
                        || (v.course_position == 0 && v.logical_wale != first.logical_wale)
                })
            });
        let orientation = if self.course_growth_upward { 1.0 } else { -1.0 };
        let max_distance = self
            .vertices
            .iter()
            .map(|v| v.course_distance_m)
            .fold(0.0_f64, f64::max);

        let mut positions = Vec::with_capacity(self.vertices.len());
        for v in &self.vertices {
            let z = if self.course_growth_upward {
                v.course_distance_m
            } else {
                max_distance - v.course_distance_m
            };
            let pos = if is_tube {
                let count = v.course_stitches as f64;
                let radius = self.wale_pitch_m / (2.0 * det::sin(std::f64::consts::PI / count));
                let p = if shaped_tube {
                    v.course_position as f64 + 0.5
                } else {
                    v.course_position as f64
                };
                let theta = orientation * std::f64::consts::TAU * p / count;
                let (s, c) = det::sin_cos(theta);
                [radius * s, -radius * c, z]
            } else {
                let x = orientation * (f64::from(v.logical_wale) - center_wale) * self.wale_pitch_m;
                [x, 0.0, z]
            };
            positions.push(pos);
        }
        positions
    }

    /// Total intrinsic rest fabric area in square metres across all continuum triangles.
    #[must_use]
    pub fn intrinsic_area_m2(&self) -> f64 {
        self.tri_rest_m
            .iter()
            .map(|chart| (chart[1] - chart[0]).cross(chart[2] - chart[0]) * 0.5)
            .sum()
    }
}

#[derive(Clone, Debug)]
struct Course {
    vertices: Vec<usize>,
    first_wale: i32,
    last_wale: i32,
}

#[derive(Clone, Copy, Debug)]
struct EdgeSplitCell {
    source_parent: usize,
    split: usize,
    source_child: usize,
    retained_child: usize,
}

#[derive(Clone, Copy, Debug)]
struct DividedHemJoin {
    join_course: u32,
    left_last_parent: usize,
    right_first_parent: usize,
}

fn unsupported(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::UnqualifiedProcess, message)
}

/// Builds an intrinsic continuum mesh from admitted parent-loop topology.
///
/// This bounded surface pathway admits ordinary cast-on/knit/purl/decrease/bind-off panels,
/// same-bed outward edge split increases, independently bound-off upper branches, two-to-one
/// divided-hem panel joins, and explicitly declared torso, sleeve and beanie tubes. Split
/// cells retain both original loop identities and require both descendants in the next course. It refuses
/// branched tube joins, cable crossings, tuck/short-row schedules, undeclared parent reuse, omitted
/// live-loop ownership, and unknown circular layouts. A caller's vertex budget is a refusal bound,
/// never a silent decimation request.
///
/// # Errors
/// Invalid source, unsupported topology, degenerate intrinsic triangles, or exceeded budget.
pub fn mesh_knit_doc(doc: &KnitDoc, max_vertices: usize) -> Result<KnitSurfaceMesh, Refusal> {
    doc.validate()?;
    if max_vertices == 0 || doc.stitches.len() > max_vertices {
        return Err(Refusal::new(
            RefusalCode::BudgetExceeded,
            format!(
                "source knit surface requires {} stitch vertices; explicit budget is {max_vertices}",
                doc.stitches.len()
            ),
        ));
    }
    let pathway = doc.metadata.get("pathway").map(String::as_str);
    let (topology, course_growth_upward, placement) = match pathway {
        Some("top_down_shaped_torso_tube") => (
            KnitSurfaceTopology::Tube,
            false,
            KnitSurfacePlacement::Torso,
        ),
        Some("autoknit_annular_intrinsic_harmonic") => {
            let direction = doc
                .metadata
                .get("course_growth_direction")
                .map(String::as_str);
            let (upward, placement) = match doc.metadata.get("surface_topology").map(String::as_str)
            {
                Some("torso_tube") => {
                    let upward = match direction {
                        Some("upward") => true,
                        Some("downward") => false,
                        _ => {
                            return Err(unsupported(
                                "AutoKnit source does not declare a vertically placeable tube orientation",
                            ));
                        }
                    };
                    (upward, KnitSurfacePlacement::Torso)
                }
                Some("left_sleeve_tube" | "right_sleeve_tube") => {
                    let left = doc.metadata["surface_topology"] == "left_sleeve_tube";
                    let (cuff, armhole, placement) = if left {
                        (
                            "left_wrist_cuff",
                            "left_armhole",
                            KnitSurfacePlacement::LeftSleeve,
                        )
                    } else {
                        (
                            "right_wrist_cuff",
                            "right_armhole",
                            KnitSurfacePlacement::RightSleeve,
                        )
                    };
                    let start = doc
                        .metadata
                        .get("source_start_boundary")
                        .map(String::as_str);
                    let end = doc.metadata.get("source_end_boundary").map(String::as_str);
                    let upward = match (start, end, direction) {
                        (Some(a), Some(b), Some("proximal")) if a == cuff && b == armhole => true,
                        (Some(a), Some(b), Some("distal")) if a == armhole && b == cuff => false,
                        _ => {
                            return Err(unsupported(
                                "AutoKnit sleeve placement requires its exact same-side wrist cuff/armhole pair and matching proximal/distal course growth",
                            ));
                        }
                    };
                    (upward, placement)
                }
                _ => {
                    return Err(unsupported(
                        "AutoKnit drape requires an explicitly retained torso or sleeve annulus",
                    ));
                }
            };
            (KnitSurfaceTopology::Tube, upward, placement)
        }
        Some("autoknit_idt_harmonic_3d") => {
            return Err(unsupported(
                "legacy AutoKnit documents lack source-annulus validation; regenerate from the retained source shell",
            ));
        }
        Some("bottom_up_three_tube_raglan") => {
            return Err(unsupported(
                "branched sleeve/torso joins need a branch-aware surface; a torso rectangle is not their geometry",
            ));
        }
        Some("bottom_up_two_leg_trousers") => {
            return Err(unsupported(
                "branched leg/waist trouser joins need a branch-aware surface; a single tube or rectangle is not their geometry",
            ));
        }
        Some("body_sized_tubular_beanie") => {
            if doc.metadata.get("crown_closure").map(String::as_str)
                != Some("manual_permanent_sewn_seam_required")
                || !matches!(
                    doc.metadata.get("tube_structure").map(String::as_str),
                    Some(
                        "half_gauge_1x1_rib"
                            | "half_gauge_rib_2x2"
                            | "half_gauge_garter"
                            | "half_gauge_seed"
                    )
                )
            {
                return Err(unsupported(
                    "beanie surface requires its declared half-gauge tube and separate manual crown finishing; no sewn cap is inferred",
                ));
            }
            (KnitSurfaceTopology::Tube, true, KnitSurfacePlacement::Head)
        }
        _ => (
            KnitSurfaceTopology::Panel,
            true,
            KnitSurfacePlacement::Torso,
        ),
    };
    let half_gauge = match doc.metadata.get("tube_structure").map(String::as_str) {
        None => false,
        Some(
            "half_gauge_1x1_rib" | "half_gauge_rib_2x2" | "half_gauge_garter" | "half_gauge_seed",
        ) if topology == KnitSurfaceTopology::Tube => true,
        Some(layout) => {
            return Err(unsupported(format!(
                "knit surface does not admit tube layout '{layout}'"
            )));
        }
    };
    if !doc.short_row_turns.is_empty() || !doc.cable_groups.is_empty() {
        return Err(unsupported(
            "anchored short rows and cable crossings require their own intrinsic surface cells",
        ));
    }
    for node in &doc.stitches {
        if !matches!(
            node.kind,
            LoopKind::CastOn
                | LoopKind::Knit
                | LoopKind::Purl
                | LoopKind::Decrease
                | LoopKind::BindOff
                | LoopKind::Increase
                | LoopKind::Split
        ) {
            return Err(unsupported(format!(
                "source stitch {} has unsupported surface cell {:?}",
                node.id, node.kind
            )));
        }
        if node.bed.is_slider() {
            return Err(unsupported(
                "a fabric loop cannot be a slider surface vertex",
            ));
        }
    }
    let course_min = doc.stitches.iter().map(|node| node.course).min().unwrap();
    let course_max = doc.stitches.iter().map(|node| node.course).max().unwrap();
    let wale_min = doc.stitches.iter().map(|node| node.wale).min().unwrap();
    let wale_max = doc.stitches.iter().map(|node| node.wale).max().unwrap();
    let wale_pitch_m = doc.gauge.blocked_wale_pitch_mm() * 0.001;
    let course_height_m = doc.gauge.blocked_course_height_mm() * 0.001;
    let mut nodes_by_course: BTreeMap<u32, Vec<&StitchNode>> = BTreeMap::new();
    for node in &doc.stitches {
        nodes_by_course.entry(node.course).or_default().push(node);
    }
    let side_and_wale = |node: &StitchNode| {
        if topology == KnitSurfaceTopology::Panel {
            (None, node.wale)
        } else if half_gauge {
            (
                Some(if node.wale.rem_euclid(2) == 0 {
                    KnitSurfaceSide::Front
                } else {
                    KnitSurfaceSide::Back
                }),
                node.wale.div_euclid(2),
            )
        } else {
            (
                Some(if node.bed == Bed::Front {
                    KnitSurfaceSide::Front
                } else {
                    KnitSurfaceSide::Back
                }),
                node.wale,
            )
        }
    };
    let mut vertices = Vec::with_capacity(doc.stitches.len());
    let mut source_nodes = Vec::with_capacity(doc.stitches.len());
    let mut id_to_vertex = BTreeMap::new();
    let mut courses = BTreeMap::new();
    for (&course, nodes) in &mut nodes_by_course {
        nodes.sort_by_key(|node| {
            let (side, wale) = side_and_wale(node);
            (
                side,
                if side == Some(KnitSurfaceSide::Back) {
                    -i64::from(wale)
                } else {
                    i64::from(wale)
                },
                node.id,
            )
        });
        let mut occupied = BTreeSet::new();
        let mut contour = Vec::with_capacity(nodes.len());
        for (position, node) in nodes.iter().enumerate() {
            let (side, wale) = side_and_wale(node);
            if !occupied.insert((side, wale)) {
                return Err(unsupported(format!(
                    "course {course} has overlapping logical surface loops; declare a supported circular layout"
                )));
            }
            let vertex = vertices.len();
            id_to_vertex.insert(node.id, vertex);
            contour.push(vertex);
            vertices.push(KnitSurfaceVertex {
                stitch_id: node.id,
                course,
                wale: node.wale,
                logical_side: side,
                logical_wale: wale,
                course_distance_m: f64::from(course - course_min) * course_height_m,
                course_position: position,
                course_stitches: nodes.len(),
            });
            source_nodes.push(*node);
        }
        let first_wale = occupied.iter().map(|(_, wale)| *wale).min().unwrap();
        let last_wale = occupied.iter().map(|(_, wale)| *wale).max().unwrap();
        if topology == KnitSurfaceTopology::Tube {
            let side_width = i64::from(last_wale) - i64::from(first_wale) + 1;
            if side_width < 2 || side_width * 2 != nodes.len() as i64 {
                return Err(unsupported(format!(
                    "tube course {course} must have two complete equal-width logical sides"
                )));
            }
            for side in [KnitSurfaceSide::Front, KnitSurfaceSide::Back] {
                for wale in first_wale..=last_wale {
                    if !occupied.contains(&(Some(side), wale)) {
                        return Err(unsupported("tube course has an unrepresented opening"));
                    }
                }
            }
            if nodes
                .iter()
                .any(|node| node.carrier_ids != nodes[0].carrier_ids)
            {
                return Err(unsupported(
                    "independently fed tube components require an explicit branch surface",
                ));
            }
        }
        courses.insert(
            course,
            Course {
                vertices: contour,
                first_wale,
                last_wale,
            },
        );
    }
    let mut held = BTreeSet::new();
    if let Some(ids) = doc.metadata.get("held_neck_stitch_ids") {
        for text in ids.split(',').filter(|text| !text.is_empty()) {
            let id = text.parse::<u32>().map_err(|_| {
                Refusal::new(RefusalCode::InvalidDocument, "invalid held neck stitch ID")
            })?;
            let &vertex = id_to_vertex.get(&id).ok_or_else(|| {
                Refusal::new(RefusalCode::InvalidDocument, "unknown held neck stitch ID")
            })?;
            if !held.insert(vertex) || topology != KnitSurfaceTopology::Panel {
                return Err(unsupported("invalid held neck topology declaration"));
            }
        }
    }
    let split_cells =
        edge_split_cells(&source_nodes, &vertices, &courses, &id_to_vertex, topology)?;
    let finished_branches =
        terminal_panel_branches(&source_nodes, &vertices, &courses, &id_to_vertex, topology)?;
    let divided_hem = divided_hem_join(
        doc,
        &source_nodes,
        &vertices,
        &courses,
        &id_to_vertex,
        topology,
    )?;
    let retained_anchors: BTreeMap<_, _> = split_cells
        .iter()
        .map(|cell| (cell.retained_child, cell.split))
        .collect();
    let split_children: BTreeMap<_, _> = split_cells
        .iter()
        .map(|cell| (cell.split, [cell.source_child, cell.retained_child]))
        .collect();
    let mut parents = vec![Vec::new(); vertices.len()];
    for (vertex, node) in source_nodes.iter().enumerate() {
        for parent in &node.parents {
            let original_parent = id_to_vertex[&parent.stitch_id];
            // A split forms a new source loop while the original parent survives at the new
            // edge. The next contour shares the split anchor, but its extra boundary cell
            // below retains the real, possibly older, parent-to-child edge as well.
            let parent_vertex = retained_anchors
                .get(&vertex)
                .filter(|&&split| source_nodes[split].parents[0].stitch_id == parent.stitch_id)
                .copied()
                .unwrap_or(original_parent);
            let parent_node = source_nodes[parent_vertex];
            if parent_node.course == node.course {
                let a = vertices[vertex].course_position;
                let b = vertices[parent_vertex].course_position;
                let adjacent = if topology == KnitSurfaceTopology::Tube {
                    a.abs_diff(b) == 1 || a.abs_diff(b) + 1 == vertices[vertex].course_stitches
                } else {
                    vertices[vertex]
                        .logical_wale
                        .abs_diff(vertices[parent_vertex].logical_wale)
                        == 1
                };
                if node.kind != LoopKind::BindOff
                    || parent_node.kind != LoopKind::BindOff
                    || !adjacent
                {
                    return Err(unsupported(
                        "same-course surface parents must be adjacent terminal bind-off loops",
                    ));
                }
                continue;
            }
            if parent_node.course.checked_add(1) != Some(node.course)
                || parent_node.kind == LoopKind::BindOff
                || vertices[vertex].logical_side != vertices[parent_vertex].logical_side
                || held.contains(&parent_vertex)
                || held.contains(&original_parent)
            {
                return Err(unsupported(format!(
                    "stitch {} does not consume an admitted immediately preceding fabric loop",
                    node.id
                )));
            }
            parents[vertex].push(parent_vertex);
        }
        parents[vertex].sort_by_key(|&parent| vertices[parent].course_position);
        if parents[vertex].windows(2).any(|pair| {
            vertices[pair[0]].course_position + 1 != vertices[pair[1]].course_position
                || (topology == KnitSurfaceTopology::Panel
                    && i64::from(vertices[pair[0]].logical_wale) + 1
                        != i64::from(vertices[pair[1]].logical_wale))
        }) {
            return Err(unsupported(
                "a decrease must own one contiguous previous-course arc",
            ));
        }
        if parents[vertex].is_empty() != (node.kind == LoopKind::CastOn) {
            return Err(unsupported(format!(
                "stitch {} does not have the parent ownership required by its surface cell",
                node.id
            )));
        }
    }
    if courses[&course_min]
        .vertices
        .iter()
        .any(|&vertex| source_nodes[vertex].kind != LoopKind::CastOn)
    {
        return Err(unsupported(
            "the first fabric contour must consist of cast-on loops",
        ));
    }
    let mut triangles = Vec::new();
    let mut last_course: Option<u32> = None;
    for (&course, contour) in &courses {
        let Some(previous_number) = last_course else {
            last_course = Some(course);
            continue;
        };
        if previous_number.checked_add(1) != Some(course) {
            return Err(unsupported(
                "missing source courses require explicit held-loop surface cells",
            ));
        }
        let previous: &Course = &courses[&previous_number];
        let prev_wales: BTreeSet<i32> = if topology == KnitSurfaceTopology::Panel {
            previous
                .vertices
                .iter()
                .map(|&v| vertices[v].logical_wale)
                .collect()
        } else {
            BTreeSet::new()
        };
        let mut consumed = BTreeMap::new();
        for &vertex in &contour.vertices {
            for &parent in &parents[vertex] {
                if let Some(&first_child) = consumed.get(&parent) {
                    let admitted_split = split_children.get(&parent).is_some_and(|children| {
                        children.contains(&first_child) && children.contains(&vertex)
                    });
                    if !admitted_split {
                        return Err(unsupported(
                            "a parent loop is consumed by multiple surface cells",
                        ));
                    }
                } else {
                    consumed.insert(parent, vertex);
                }
            }
            if parents[vertex].is_empty() {
                let blocked = if topology == KnitSurfaceTopology::Tube {
                    vertices[vertex].logical_wale >= previous.first_wale
                        && vertices[vertex].logical_wale <= previous.last_wale
                } else {
                    prev_wales.contains(&vertices[vertex].logical_wale)
                };
                if blocked {
                    return Err(unsupported(
                        "interior cast-on loops need an explicit eyelet/increase surface cell",
                    ));
                }
            }
            for pair in parents[vertex].windows(2) {
                triangles.push([pair[0], vertex, pair[1]]);
            }
            if let Some(&split) = retained_anchors.get(&vertex) {
                let original_parent = id_to_vertex[&source_nodes[split].parents[0].stitch_id];
                triangles.push([original_parent, split, vertex]);
            }
        }
        if previous.vertices.iter().any(|vertex| {
            !consumed.contains_key(vertex)
                && !held.contains(vertex)
                && !finished_branches.contains(vertex)
        }) {
            return Err(unsupported(
                "the source drops or holds a previous-course loop without an admitted boundary declaration",
            ));
        }
        if topology == KnitSurfaceTopology::Tube {
            connect_arc(
                &contour.vertices,
                true,
                None,
                &parents,
                &vertices,
                &mut triangles,
            )?;
        } else {
            let hem_gap = divided_hem
                .filter(|hem| hem.join_course == course)
                .map(|hem| (hem.left_last_parent, hem.right_first_parent));
            for arc in panel_arcs(&contour.vertices, &vertices) {
                connect_arc(arc, false, hem_gap, &parents, &vertices, &mut triangles)?;
            }
        }
        last_course = Some(course);
    }
    let mut tri_rest_m = Vec::with_capacity(triangles.len());
    for triangle in &mut triangles {
        let chart = triangle_chart(
            *triangle,
            &vertices,
            topology,
            wale_pitch_m,
            course_height_m,
        )?;
        let signed_area = (chart[1] - chart[0]).cross(chart[2] - chart[0]);
        if !signed_area.is_finite() || signed_area.abs() <= 1e-24 {
            return Err(Refusal::new(
                RefusalCode::DegenerateGeometry,
                "stitch topology produced a degenerate intrinsic surface cell",
            ));
        }
        if signed_area < 0.0 {
            triangle.swap(1, 2);
            tri_rest_m.push([chart[0], chart[2], chart[1]]);
        } else {
            tri_rest_m.push(chart);
        }
    }
    let boundary_loops = audit_surface(&triangles, &tri_rest_m, vertices.len(), topology)?;
    let triangle_stitch_ids = triangles
        .iter()
        .map(|triangle| triangle.map(|vertex| vertices[vertex].stitch_id))
        .collect();
    Ok(KnitSurfaceMesh {
        pattern_sha256: doc.canonical_sha256()?,
        topology,
        placement,
        course_growth_upward,
        vertices,
        triangles,
        tri_rest_m,
        triangle_stitch_ids,
        boundary_loops,
        course_range: [course_min, course_max],
        wale_range: [wale_min, wale_max],
        wale_pitch_m,
        course_height_m,
    })
}

/// A disappearing upper branch is a completed chain, not an exemption for arbitrary dropped loops.
/// Its whole contiguous course belongs to one retiring carrier; every loop takes its own previous
/// fabric loop and (except at one end) the adjacent chain predecessor. The surface retains those
/// source vertices as its free upper boundary, without inventing a cap or a stitch above them.
fn terminal_panel_branches(
    source_nodes: &[&StitchNode],
    vertices: &[KnitSurfaceVertex],
    courses: &BTreeMap<u32, Course>,
    id_to_vertex: &BTreeMap<u32, usize>,
    topology: KnitSurfaceTopology,
) -> Result<BTreeSet<usize>, Refusal> {
    let mut finished = BTreeSet::new();
    if topology != KnitSurfaceTopology::Panel {
        return Ok(finished);
    }
    let last_course = *courses.last_key_value().unwrap().0;
    if !source_nodes
        .iter()
        .any(|node| node.course < last_course && node.kind == LoopKind::BindOff)
    {
        return Ok(finished);
    }
    let mut last_carrier_course = BTreeMap::new();
    let mut carrier_course_counts = BTreeMap::new();
    for node in source_nodes {
        for carrier in &node.carrier_ids {
            last_carrier_course.insert(carrier, node.course);
            *carrier_course_counts
                .entry((carrier, node.course))
                .or_insert(0usize) += 1;
        }
    }
    for (&course, contour) in courses.range(..last_course) {
        let mut start = 0;
        for end in 1..=contour.vertices.len() {
            if end < contour.vertices.len()
                && i64::from(vertices[contour.vertices[end - 1]].logical_wale) + 1
                    == i64::from(vertices[contour.vertices[end]].logical_wale)
            {
                continue;
            }
            let arc = &contour.vertices[start..end];
            start = end;
            if !arc
                .iter()
                .any(|&vertex| source_nodes[vertex].kind == LoopKind::BindOff)
            {
                continue;
            }
            let refuse = || {
                unsupported(format!(
                    "course {course} must finish an entire independently carried branch with one complete terminal bind-off chain"
                ))
            };
            let first = source_nodes[arc[0]];
            if arc.len() < 2 || first.carrier_ids.len() != 1 {
                return Err(refuse());
            }
            let carrier = &first.carrier_ids[0];
            if last_carrier_course[carrier] != course
                || carrier_course_counts[&(carrier, course)] != arc.len()
                || arc.iter().any(|&vertex| {
                    let node = source_nodes[vertex];
                    node.kind != LoopKind::BindOff || node.carrier_ids != first.carrier_ids
                })
            {
                return Err(refuse());
            }
            let chain_start =
                arc.iter()
                    .position(|&vertex| {
                        source_nodes[vertex].parents.iter().all(|parent| {
                            source_nodes[id_to_vertex[&parent.stitch_id]].course < course
                        })
                    })
                    .ok_or_else(refuse)?;
            if chain_start != 0 && chain_start + 1 != arc.len() {
                return Err(refuse());
            }
            for (position, &vertex) in arc.iter().enumerate() {
                let node = source_nodes[vertex];
                let predecessor = if position == chain_start {
                    None
                } else if chain_start == 0 {
                    Some(arc[position - 1])
                } else {
                    Some(arc[position + 1])
                };
                if node.parents.len() != 1 + usize::from(predecessor.is_some()) {
                    return Err(refuse());
                }
                let fabric = node
                    .parents
                    .iter()
                    .find(|parent| parent.stack_pos == 0)
                    .ok_or_else(refuse)?;
                let fabric = source_nodes[id_to_vertex[&fabric.stitch_id]];
                if fabric.course.checked_add(1) != Some(course)
                    || fabric.wale != node.wale
                    || fabric.kind == LoopKind::BindOff
                {
                    return Err(refuse());
                }
                if let Some(predecessor) = predecessor
                    && !node.parents.iter().any(|parent| {
                        parent.stack_pos == 1 && parent.stitch_id == source_nodes[predecessor].id
                    })
                {
                    return Err(refuse());
                }
            }
            finished.extend(arc.iter().copied());
        }
    }
    Ok(finished)
}

fn edge_split_cells(
    source_nodes: &[&StitchNode],
    vertices: &[KnitSurfaceVertex],
    courses: &BTreeMap<u32, Course>,
    id_to_vertex: &BTreeMap<u32, usize>,
    topology: KnitSurfaceTopology,
) -> Result<Vec<EdgeSplitCell>, Refusal> {
    let mut consumers: BTreeMap<(u32, u32), Vec<usize>> = BTreeMap::new();
    for (vertex, node) in source_nodes.iter().enumerate() {
        for parent in &node.parents {
            if source_nodes[id_to_vertex[&parent.stitch_id]].course < node.course {
                consumers
                    .entry((parent.stitch_id, node.course))
                    .or_default()
                    .push(vertex);
            }
        }
    }
    let mut cells = Vec::new();
    let mut retained_children = BTreeSet::new();
    for (split, node) in source_nodes.iter().enumerate() {
        let Some(destination) = &node.split_to else {
            continue;
        };
        let contour = &courses[&node.course];
        let grows_left = i64::from(destination.wale) + 1 == i64::from(node.wale)
            && contour.vertices.first() == Some(&split);
        let grows_right = i64::from(node.wale) + 1 == i64::from(destination.wale)
            && contour.vertices.last() == Some(&split);
        if topology != KnitSurfaceTopology::Panel
            || destination.bed != node.bed
            || !(grows_left || grows_right)
        {
            return Err(unsupported(
                "split surface cells require a same-bed, one-wale outward panel edge increase",
            ));
        }
        let next_course = node
            .course
            .checked_add(1)
            .ok_or_else(|| unsupported("a split surface cell requires a following course"))?;
        let source_parent = id_to_vertex[&node.parents[0].stitch_id];
        let descendant = |id| -> Result<usize, Refusal> {
            match consumers.get(&(id, next_course)).map(Vec::as_slice) {
                Some(&[vertex]) => Ok(vertex),
                _ => Err(unsupported(
                    "each split loop must have exactly one descendant in the next course",
                )),
            }
        };
        let source_child = descendant(node.id)?;
        let retained_child = descendant(node.parents[0].stitch_id)?;
        for (child, wale) in [
            (source_child, node.wale),
            (retained_child, destination.wale),
        ] {
            let child_node = source_nodes[child];
            let earlier_parents = child_node
                .parents
                .iter()
                .filter(|parent| source_nodes[id_to_vertex[&parent.stitch_id]].course < next_course)
                .count();
            if child_node.bed != node.bed || child_node.wale != wale || earlier_parents != 1 {
                return Err(unsupported(
                    "a split surface cell must knit its source and retained loops at their declared needles without merging them",
                ));
            }
        }
        if !retained_children.insert(retained_child) {
            return Err(unsupported(
                "a retained loop belongs to multiple split cells",
            ));
        }
        cells.push(EdgeSplitCell {
            source_parent,
            split,
            source_child,
            retained_child,
        });
    }
    for cell in &cells {
        if retained_children.contains(&cell.split) {
            // Repeated edge increases can retain the same old loop across several courses.
            // Each declared one-course cell still supplies its own source vertex and triangle.
            continue;
        }
        let parent = &vertices[cell.source_parent];
        let split = &vertices[cell.split];
        let previous = &courses[&parent.course];
        let grows_left = source_nodes[cell.split].split_to.as_ref().unwrap().wale < split.wale;
        let edge = if grows_left {
            previous.vertices.first()
        } else {
            previous.vertices.last()
        };
        if parent.course.checked_add(1) != Some(split.course)
            || parent.logical_wale != split.logical_wale
            || edge != Some(&cell.source_parent)
        {
            return Err(unsupported(
                "a split surface cell must retain the established previous-course edge loop",
            ));
        }
    }
    Ok(cells)
}

fn panel_arcs<'a>(contour: &'a [usize], vertices: &[KnitSurfaceVertex]) -> Vec<&'a [usize]> {
    let mut arcs = Vec::new();
    let mut start = 0;
    for end in 1..=contour.len() {
        let end_of_arc = end == contour.len()
            || i64::from(vertices[contour[end]].logical_wale)
                - i64::from(vertices[contour[end - 1]].logical_wale)
                != 1;
        if end_of_arc {
            arcs.push(&contour[start..end]);
            start = end;
        }
    }
    arcs
}

/// Validates a two-to-one divided-hem panel construction (two independently carried front-bed
/// lower stretches joined across an empty gap by one joining course, with the second carrier
/// retired and at least one body course above the join). The surface keeps the gap open below the
/// joining course rather than bridging it with synthetic triangles.
fn divided_hem_join(
    doc: &KnitDoc,
    source_nodes: &[&StitchNode],
    vertices: &[KnitSurfaceVertex],
    courses: &BTreeMap<u32, Course>,
    id_to_vertex: &BTreeMap<u32, usize>,
    topology: KnitSurfaceTopology,
) -> Result<Option<DividedHemJoin>, Refusal> {
    let keys = ["hem_join_course", "hem_left_carrier", "hem_right_carrier"];
    if !keys.iter().any(|key| doc.metadata.contains_key(*key)) {
        return Ok(None);
    }
    let refuse = |detail: &str| unsupported(format!("divided hem surface: {detail}"));
    if topology != KnitSurfaceTopology::Panel {
        return Err(refuse("divided hems apply only to open panels"));
    }
    if keys.iter().any(|key| !doc.metadata.contains_key(*key)) {
        return Err(refuse(
            "join course and both hem carriers must be declared together",
        ));
    }
    let join_course = doc.metadata["hem_join_course"]
        .parse::<u32>()
        .ok()
        .filter(|&course| course > 0)
        .ok_or_else(|| refuse("join course must be a positive source course"))?;
    let left_carrier = CarrierId::new(doc.metadata["hem_left_carrier"].clone())?;
    let right_carrier = CarrierId::new(doc.metadata["hem_right_carrier"].clone())?;
    if left_carrier == right_carrier {
        return Err(refuse("the lower stretches require different carriers"));
    }
    if !doc.passes.is_empty()
        || doc.metadata.contains_key("shoulder_start_course")
        || doc.metadata.contains_key("upper_branch_carriers")
        || doc.metadata.contains_key("held_neck_stitch_ids")
    {
        return Err(refuse(
            "explicit passes and upper splits are not supported in a divided-hem surface",
        ));
    }
    let (&first_course, _) = courses.first_key_value().unwrap();
    let (&last_course, _) = courses.last_key_value().unwrap();
    if first_course != 0
        || courses.range(..=join_course).count() as u64 != u64::from(join_course) + 1
    {
        return Err(refuse(
            "every source course from cast-on through the join must be present",
        ));
    }
    if join_course >= last_course {
        return Err(refuse(
            "a divided-hem join requires at least one body course above the joining course",
        ));
    }
    let (joining, retiring) = if join_course.is_multiple_of(2) {
        (&left_carrier, &right_carrier)
    } else {
        (&right_carrier, &left_carrier)
    };
    let mut prev_wales = BTreeSet::new();
    let mut prev_left = BTreeSet::new();
    let mut prev_right = BTreeSet::new();
    let mut left_last_parent = 0;
    let mut right_first_parent = 0;
    for (&course, contour) in courses.range(..=join_course) {
        let arcs = panel_arcs(&contour.vertices, vertices);
        if course < join_course {
            if arcs.len() != 2 {
                return Err(refuse(
                    "every course below the join must have two separate lower stretches",
                ));
            }
            let left_arc = arcs[0];
            let right_arc = arcs[1];
            if i64::from(vertices[*left_arc.last().unwrap()].logical_wale) + 1
                >= i64::from(vertices[right_arc[0]].logical_wale)
            {
                return Err(refuse(
                    "the left and right lower stretches must remain separated before the join",
                ));
            }
            for (arc, carrier) in [(left_arc, &left_carrier), (right_arc, &right_carrier)] {
                for &vertex in arc {
                    let node = source_nodes[vertex];
                    if node.bed != Bed::Front
                        || node.split_to.is_some()
                        || !matches!(
                            node.kind,
                            LoopKind::CastOn | LoopKind::Knit | LoopKind::Decrease
                        )
                        || node.carrier_ids.len() != 1
                        || node.carrier_ids[0] != *carrier
                    {
                        return Err(refuse(
                            "lower stretches require front-bed cast-on, knit or decrease stitches on their declared carrier",
                        ));
                    }
                    if (course == 0 && node.kind != LoopKind::CastOn)
                        || (node.kind == LoopKind::CastOn && prev_wales.contains(&node.wale))
                    {
                        return Err(refuse("lower cast-on loops must start on empty needles"));
                    }
                    for parent in &node.parents {
                        let parent_node = source_nodes[id_to_vertex[&parent.stitch_id]];
                        if parent_node.course.checked_add(1) != Some(course)
                            || parent_node.carrier_ids != node.carrier_ids
                        {
                            return Err(refuse(
                                "lower loops must consume parents within their own carrier stretch",
                            ));
                        }
                    }
                }
            }
            prev_wales = contour
                .vertices
                .iter()
                .map(|&v| source_nodes[v].wale)
                .collect();
            prev_left = left_arc.iter().copied().collect();
            prev_right = right_arc.iter().copied().collect();
            left_last_parent = *left_arc.last().unwrap();
            right_first_parent = right_arc[0];
        } else {
            if arcs.len() != 1 {
                return Err(refuse(
                    "the joining course must form one contiguous stretch",
                ));
            }
            let mut seen_left = false;
            let mut seen_right = false;
            for &vertex in arcs[0] {
                let node = source_nodes[vertex];
                if node.bed != Bed::Front
                    || node.split_to.is_some()
                    || !matches!(
                        node.kind,
                        LoopKind::CastOn | LoopKind::Knit | LoopKind::Decrease
                    )
                    || node.carrier_ids.len() != 1
                    || node.carrier_ids[0] != *joining
                {
                    return Err(refuse(
                        "the joining course must use the outside joining carrier with front-bed cast-on, knit or decrease stitches",
                    ));
                }
                if node.kind == LoopKind::CastOn && prev_wales.contains(&node.wale) {
                    return Err(refuse(
                        "joining cast-on loops must occupy empty gap needles",
                    ));
                }
                if !node.parents.is_empty() {
                    let all_left = node
                        .parents
                        .iter()
                        .all(|p| prev_left.contains(&id_to_vertex[&p.stitch_id]));
                    let all_right = node
                        .parents
                        .iter()
                        .all(|p| prev_right.contains(&id_to_vertex[&p.stitch_id]));
                    if all_left && !seen_right {
                        seen_left = true;
                    } else if all_right && seen_left {
                        seen_right = true;
                    } else {
                        return Err(refuse(
                            "the joining course must consume the left lower stretch before the right lower stretch",
                        ));
                    }
                }
            }
            if !(seen_left && seen_right) {
                return Err(refuse(
                    "the joining course must consume both lower stretches",
                ));
            }
        }
    }
    for (_, contour) in courses.range((Bound::Excluded(join_course), Bound::Unbounded)) {
        if panel_arcs(&contour.vertices, vertices).len() != 1 {
            return Err(refuse(
                "every course above the join must remain one contiguous flat stretch",
            ));
        }
        if contour
            .vertices
            .iter()
            .any(|&v| source_nodes[v].carrier_ids.contains(retiring))
        {
            return Err(refuse(
                "the retired hem carrier cannot be reused above the join",
            ));
        }
    }
    Ok(Some(DividedHemJoin {
        join_course,
        left_last_parent,
        right_first_parent,
    }))
}

fn connect_arc(
    current: &[usize],
    closed: bool,
    hem_gap: Option<(usize, usize)>,
    parents: &[Vec<usize>],
    vertices: &[KnitSurfaceVertex],
    triangles: &mut Vec<[usize; 3]>,
) -> Result<(), Refusal> {
    if current.len() < 2 {
        return Err(unsupported(
            "a one-stitch-wide fabric branch has no continuum surface",
        ));
    }
    let anchors: Vec<usize> = (0..current.len())
        .filter(|&index| !parents[current[index]].is_empty())
        .collect();
    if anchors.is_empty() {
        return Err(unsupported(
            "a new independent cast-on requires a separate surface component",
        ));
    }
    let join = |left: usize, right: usize, triangles: &mut Vec<[usize; 3]>| {
        let a = *parents[current[left]].last().unwrap();
        let b = parents[current[right % current.len()]][0];
        if !closed && hem_gap == Some((a, b)) {
            // Keep the open crotch gap between the two lower stretches free below the joining
            // course; any gap cast-on loops join the continuum through the course above.
            return Ok(());
        }
        if !closed && right > left + 1 {
            return Err(unsupported(
                "interior cast-on loops need an explicit eyelet/increase surface cell",
            ));
        }
        if a == b {
            // Parent sharing has already been restricted to the two exact descendants of
            // one declared edge split. Their wedge has one anchor, not a degenerate quad.
            for index in left..right {
                triangles.push([
                    a,
                    current[(index + 1) % current.len()],
                    current[index % current.len()],
                ]);
            }
            return Ok(());
        }
        let previous_count = vertices[a].course_stitches;
        let is_next = vertices[a].course_position + 1 == vertices[b].course_position
            || (closed
                && vertices[a].course_position + 1 == previous_count
                && vertices[b].course_position == 0);
        let crosses_panel_gap = !closed
            && i64::from(vertices[a].logical_wale) + 1 != i64::from(vertices[b].logical_wale);
        if !is_next || crosses_panel_gap {
            return Err(unsupported(
                "adjacent new stitches have crossing, disconnected, or missing parent arcs",
            ));
        }
        // Split multi-stitch increases symmetrically across the two adjacent parent anchors so
        // seam increases do not synthesize a long diagonal spanning two inserted loops. For an
        // ordinary single-interval quad (`right == left + 1`), `split == right` is unchanged.
        let split = if right - left <= 1 {
            right
        } else {
            left + (right - left).div_ceil(2)
        };
        for index in left..split {
            triangles.push([
                a,
                current[(index + 1) % current.len()],
                current[index % current.len()],
            ]);
        }
        triangles.push([a, b, current[split % current.len()]]);
        for index in split..right {
            triangles.push([
                b,
                current[(index + 1) % current.len()],
                current[index % current.len()],
            ]);
        }
        Ok(())
    };
    for pair in anchors.windows(2) {
        join(pair[0], pair[1], triangles)?;
    }
    if closed {
        join(
            *anchors.last().unwrap(),
            anchors[0] + current.len(),
            triangles,
        )?;
    } else {
        let first = anchors[0];
        let a = parents[current[first]][0];
        for index in 0..first {
            triangles.push([a, current[index + 1], current[index]]);
        }
        let last = *anchors.last().unwrap();
        let a = *parents[current[last]].last().unwrap();
        for index in last..current.len() - 1 {
            triangles.push([a, current[index + 1], current[index]]);
        }
    }
    Ok(())
}

fn triangle_chart(
    triangle: [usize; 3],
    vertices: &[KnitSurfaceVertex],
    topology: KnitSurfaceTopology,
    pitch: f64,
    height: f64,
) -> Result<[Vec2; 3], Refusal> {
    if topology == KnitSurfaceTopology::Panel {
        return Ok(triangle.map(|vertex| {
            Vec2::new(
                vertices[vertex].course_distance_m,
                -f64::from(vertices[vertex].logical_wale) * pitch,
            )
        }));
    }
    let edge_length = |a: usize, b: usize| {
        let a = &vertices[a];
        let b = &vertices[b];
        // A logical side retains its authored wale spacing. Across a circular side seam,
        // the two adjacent edge loops are one wale pitch apart. This is the intrinsic
        // metric of two course charts joined by a one-pitch seam strip; no body radius or
        // placed 3D stretch enters it. The diagonal's squared transverse components add.
        let horizontal = (i64::from(a.logical_wale) - i64::from(b.logical_wale)) as f64 * pitch;
        let across_seam_squared = if a.logical_side == b.logical_side {
            0.0
        } else {
            pitch * pitch
        };
        let vertical = f64::from(a.course.abs_diff(b.course)) * height;
        det::sqrt(horizontal * horizontal + across_seam_squared + vertical * vertical)
    };
    let (mut a, mut b, other) = [(0, 1, 2), (1, 2, 0), (2, 0, 1)]
        .into_iter()
        .find(|&(a, b, _)| vertices[triangle[a]].course == vertices[triangle[b]].course)
        .ok_or_else(|| unsupported("surface triangle has no source course edge"))?;
    let pa = vertices[triangle[a]].course_position;
    let pb = vertices[triangle[b]].course_position;
    let count = vertices[triangle[a]].course_stitches;
    if (pa + 1) % count != pb {
        if (pb + 1) % count != pa {
            return Err(unsupported("surface triangle skips a source course loop"));
        }
        std::mem::swap(&mut a, &mut b);
    }
    let distance_a = edge_length(triangle[a], triangle[other]);
    let distance_b = edge_length(triangle[b], triangle[other]);
    let projection =
        (distance_a * distance_a + pitch * pitch - distance_b * distance_b) / (2.0 * pitch);
    let altitude_squared = distance_a * distance_a - projection * projection;
    if !altitude_squared.is_finite() || altitude_squared <= 1e-24 {
        return Err(unsupported(
            "source gauge and shaping exceed the admitted intrinsic surface cell geometry",
        ));
    }
    let sign = if vertices[triangle[other]].course > vertices[triangle[a]].course {
        1.0
    } else {
        -1.0
    };
    let mut chart = [Vec2::ZERO; 3];
    chart[a] = Vec2::ZERO;
    chart[b] = Vec2::new(0.0, -pitch);
    chart[other] = Vec2::new(sign * det::sqrt(altitude_squared), -projection);
    Ok(chart)
}

fn audit_surface(
    triangles: &[[usize; 3]],
    charts: &[[Vec2; 3]],
    vertex_count: usize,
    topology: KnitSurfaceTopology,
) -> Result<Vec<Vec<usize>>, Refusal> {
    type EdgeIncidence = Vec<(usize, usize, f64)>;
    let mut edges: BTreeMap<(usize, usize), EdgeIncidence> = BTreeMap::new();
    let mut used = BTreeSet::new();
    let mut neighbors = vec![BTreeSet::new(); vertex_count];
    for (triangle, chart) in triangles.iter().zip(charts) {
        for (a, b) in [(0, 1), (1, 2), (2, 0)] {
            let from = triangle[a];
            let to = triangle[b];
            used.insert(from);
            neighbors[from].insert(to);
            neighbors[to].insert(from);
            edges
                .entry((from.min(to), from.max(to)))
                .or_default()
                .push((from, to, (chart[b] - chart[a]).norm()));
        }
    }
    if used.len() != vertex_count {
        return Err(unsupported(
            "source stitch vertices are orphaned from the continuum surface",
        ));
    }
    let mut visited = BTreeSet::new();
    let mut pending = vec![0];
    while let Some(vertex) = pending.pop() {
        if visited.insert(vertex) {
            pending.extend(neighbors[vertex].iter().copied());
        }
    }
    if visited.len() != vertex_count {
        return Err(unsupported(
            "disconnected fabrics require independent placed surfaces",
        ));
    }
    let mut boundary_next = BTreeMap::new();
    let mut boundary_incoming = BTreeSet::new();
    for incident in edges.values() {
        match *incident.as_slice() {
            [(from, to, _)] => {
                if boundary_next.insert(from, to).is_some() || !boundary_incoming.insert(to) {
                    return Err(unsupported(
                        "source surface has a non-manifold boundary vertex",
                    ));
                }
            }
            [(a, b, length_a), (c, d, length_b)]
                if a == d
                    && b == c
                    && (length_a - length_b).abs() <= 1e-10 * length_a.max(1e-9) => {}
            _ => {
                return Err(unsupported(
                    "source surface has a non-manifold edge or inconsistent adjacent intrinsic metrics",
                ));
            }
        }
    }
    if boundary_next.keys().copied().collect::<BTreeSet<_>>() != boundary_incoming {
        return Err(unsupported("source surface has an open boundary chain"));
    }
    let mut boundary_loops = Vec::new();
    while let Some((&start, _)) = boundary_next.first_key_value() {
        let mut ring = Vec::new();
        let mut vertex = start;
        loop {
            ring.push(vertex);
            vertex = boundary_next.remove(&vertex).ok_or_else(|| {
                unsupported("source surface boundary is not a simple oriented loop")
            })?;
            if vertex == start {
                break;
            }
        }
        if ring.len() < 3 {
            return Err(unsupported(
                "surface boundary has fewer than three source loops",
            ));
        }
        boundary_loops.push(ring);
    }
    let expected = if topology == KnitSurfaceTopology::Tube {
        2
    } else {
        1
    };
    if boundary_loops.len() != expected {
        return Err(unsupported(format!(
            "source surface has {} boundary loops, expected {expected} for {topology:?}",
            boundary_loops.len()
        )));
    }
    Ok(boundary_loops)
}
