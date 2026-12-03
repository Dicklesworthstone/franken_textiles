//! Source-topology and intrinsic-metric regressions for knitted continuum surfaces.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::RefusalCode;
use ftx_drape::knit::{
    KnitSurfaceMesh, KnitSurfacePlacement, KnitSurfaceSide, KnitSurfaceTopology, mesh_knit_doc,
};
use ftx_pattern::knit::{
    Bed, BranchedPulloverSpec, CarrierId, GaugeSpec, KnitDoc, LoopKind, MachineProfile,
    OutlinePanelSpec, ParametricPanelSpec, ParentRef, RaglanPulloverSpec, SplitDestination,
    WearerAgeClass, compile_knit_doc, draft_branched_raglan_pullover, draft_connected_panel,
    draft_outline_panel, draft_seamless_raglan_tube, draft_shaped_panel,
    draft_short_row_neckline_panel,
};

fn gauge() -> GaugeSpec {
    GaugeSpec {
        wales_per_100mm: 25.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: MachineProfile::kniterate_7e().needle_pitch_mm,
        yarn_tex: Some(180.0),
        thickness_mm: Some(1.5),
        relaxed_after_wash: true,
    }
}

fn panel_spec() -> ParametricPanelSpec {
    ParametricPanelSpec {
        name: "source-shaped-panel".to_string(),
        wearer_age_class: WearerAgeClass::Adult,
        hem_width_mm: 32.0,
        chest_width_mm: 40.0,
        length_mm: 48.0,
        armhole_depth_mm: 16.0,
        armhole_inset_total_mm: 8.0,
        neck_width_mm: 8.0,
        neck_depth_mm: 16.0,
        rib_hem_courses: 2,
        cam_setting: 6.0,
        yarn_id: "synthetic-surface-fixture".to_string(),
        carrier_id: CarrierId("1".to_string()),
        has_hood_or_neck_drawstring: false,
    }
}

fn tube_spec(rib: bool) -> RaglanPulloverSpec {
    RaglanPulloverSpec {
        name: "source-shaped-tube".to_string(),
        wearer_age_class: WearerAgeClass::Adult,
        neck_girth_mm: 64.0,
        chest_girth_mm: 80.0,
        yoke_depth_mm: 24.0,
        body_length_below_arm_mm: 24.0,
        collar_rib_courses: if rib { 2 } else { 0 },
        hem_rib_courses: if rib { 2 } else { 0 },
        rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
        back_neck_short_row_pairs: 0,
        cam_setting: 6.0,
        yarn_id: "synthetic-surface-fixture".to_string(),
        carrier_id: CarrierId("1".to_string()),
        has_hood_or_neck_drawstring: false,
    }
}

fn surface_edges(surface: &KnitSurfaceMesh) -> BTreeSet<(usize, usize)> {
    surface
        .triangles
        .iter()
        .flat_map(|triangle| {
            [(0, 1), (1, 2), (2, 0)]
                .map(|(a, b)| (triangle[a].min(triangle[b]), triangle[a].max(triangle[b])))
        })
        .collect()
}

#[test]
fn rectangular_source_area_and_height_are_not_enlarged_to_preview_minima() {
    let mut spec = panel_spec();
    spec.hem_width_mm = 16.0;
    spec.chest_width_mm = 16.0;
    spec.length_mm = 24.0;
    spec.armhole_depth_mm = 0.0;
    spec.armhole_inset_total_mm = 0.0;
    spec.neck_width_mm = 0.0;
    spec.neck_depth_mm = 0.0;
    spec.rib_hem_courses = 0;
    let doc = draft_shaped_panel(&spec, &gauge(), &MachineProfile::kniterate_7e()).unwrap();
    let surface = mesh_knit_doc(&doc, 1_000).unwrap();
    assert_eq!(surface.topology, KnitSurfaceTopology::Panel);
    assert!(surface.course_growth_upward);
    assert_eq!(surface.vertices.len(), doc.stitches.len());
    assert_eq!(surface.vertices.len(), 4 * 7);
    assert_eq!(surface.triangles.len(), 2 * 3 * 6);
    let area: f64 = surface
        .tri_rest_m
        .iter()
        .map(|chart| (chart[1] - chart[0]).cross(chart[2] - chart[0]) * 0.5)
        .sum();
    // Four loop centres span three wale intervals; six formed courses span 24 mm.
    assert!((area - 0.012 * 0.024).abs() < 1e-15);
    assert_eq!(surface.vertices.last().unwrap().course_distance_m, 0.024);
    assert_eq!(surface.boundary_loops.len(), 1);
}

#[test]
fn ribbed_shaped_panel_preserves_neck_opening_decreases_and_exact_parent_edges() {
    let doc = draft_shaped_panel(&panel_spec(), &gauge(), &MachineProfile::kniterate_7e()).unwrap();
    assert!(doc.stitches.iter().any(|node| node.bed == Bed::Back));
    assert!(
        doc.stitches
            .iter()
            .any(|node| node.kind == LoopKind::Decrease)
    );
    let surface = mesh_knit_doc(&doc, 1_000).unwrap();
    assert_eq!(surface.topology, KnitSurfaceTopology::Panel);
    let by_id: BTreeMap<_, _> = surface
        .vertices
        .iter()
        .enumerate()
        .map(|(index, vertex)| (vertex.stitch_id, index))
        .collect();
    assert_eq!(by_id.len(), doc.stitches.len());
    let edges = surface_edges(&surface);
    for node in &doc.stitches {
        for parent in &node.parents {
            let a = by_id[&node.id];
            let b = by_id[&parent.stitch_id];
            assert!(edges.contains(&(a.min(b), a.max(b))));
        }
    }
    let held_ids: BTreeSet<u32> = doc.metadata["held_neck_stitch_ids"]
        .split(',')
        .map(|text| text.parse().unwrap())
        .collect();
    let boundary_ids: BTreeSet<u32> = surface.boundary_loops[0]
        .iter()
        .map(|&vertex| surface.vertices[vertex].stitch_id)
        .collect();
    assert!(held_ids.is_subset(&boundary_ids));
    let neck_start: u32 = doc.metadata["shoulder_start_course"].parse().unwrap();
    for triangle in &surface.triangles {
        let source = triangle.map(|vertex| &surface.vertices[vertex]);
        if source.iter().all(|vertex| vertex.course >= neck_start - 1) {
            assert!(
                source.iter().all(|vertex| vertex.logical_wale < -1)
                    || source.iter().all(|vertex| vertex.logical_wale >= 1),
                "a face must never span the held-centre neck opening: {source:?}"
            );
        }
    }
    assert_eq!(surface.boundary_loops.len(), 1);
    assert_eq!(surface.pattern_sha256, doc.canonical_sha256().unwrap());
    for (triangle, ids) in surface.triangles.iter().zip(&surface.triangle_stitch_ids) {
        assert_eq!(
            *ids,
            triangle.map(|vertex| surface.vertices[vertex].stitch_id)
        );
    }
}

fn outlined_upper_branches(heights: &[f64], base: f64, mirror: f64) -> KnitDoc {
    let width = heights.len() as f64 * 60.0 - 20.0;
    let mut outline = vec![[0.0, 0.0], [width, 0.0]];
    for (branch, &top) in heights.iter().enumerate().rev() {
        let left = branch as f64 * 60.0;
        outline.extend([[left + 40.0, top], [left, top]]);
        if branch > 0 {
            outline.extend([[left, base], [left - 20.0, base]]);
        }
    }
    let profile = MachineProfile::hand_knit(4.0);
    let draft = draft_outline_panel(
        &OutlinePanelSpec {
            name: "synthetic-mitten-or-crown".into(),
            wearer_age_class: WearerAgeClass::Child3To14,
            outline_mm: outline.into_iter().map(|[x, y]| [mirror * x, y]).collect(),
            rib_hem_courses: 0,
            cam_setting: 6.0,
            yarn_id: "synthetic-surface-fixture".into(),
            carrier_id: CarrierId("1".into()),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: Some(0.01),
        },
        &GaugeSpec {
            wales_per_100mm: 10.0,
            courses_per_100mm: 10.0,
            needle_pitch_mm: 4.0,
            ..gauge()
        },
        &profile,
    )
    .unwrap();
    assert!((draft.fidelity.area_overlap - 1.0).abs() < 1e-12);
    compile_knit_doc(&draft.doc, &profile, None, None, None).unwrap();
    draft.doc
}

#[test]
fn mitten_and_crown_surfaces_retain_independent_branch_tops_and_source_area() {
    for heights in [
        vec![100.0, 50.0],
        vec![50.0, 100.0],
        vec![50.0, 100.0, 70.0],
        vec![50.0, 80.0, 100.0, 60.0, 70.0],
    ] {
        // The last choice also binds a short branch on its very first split course.
        for base in [20.0, 30.0, 40.0] {
            for mirror in [1.0, -1.0] {
                let doc = outlined_upper_branches(&heights, base, mirror);
                let surface = mesh_knit_doc(&doc, 2_000).unwrap();
                assert_eq!(surface.vertices.len(), doc.stitches.len());
                assert_eq!(surface.topology, KnitSurfaceTopology::Panel);
                assert_eq!(surface.boundary_loops.len(), 1);
                assert_eq!(surface.pattern_sha256, doc.canonical_sha256().unwrap());
                let by_id: BTreeMap<_, _> = surface
                    .vertices
                    .iter()
                    .enumerate()
                    .map(|(vertex, node)| (node.stitch_id, vertex))
                    .collect();
                let edges = surface_edges(&surface);
                for node in &doc.stitches {
                    for parent in &node.parents {
                        let a = by_id[&node.id];
                        let b = by_id[&parent.stitch_id];
                        assert!(edges.contains(&(a.min(b), a.max(b))));
                    }
                }
                let boundary: BTreeSet<_> = surface.boundary_loops[0]
                    .iter()
                    .map(|&vertex| surface.vertices[vertex].stitch_id)
                    .collect();
                assert!(
                    doc.stitches
                        .iter()
                        .filter(|node| node.kind == LoopKind::BindOff)
                        .all(|node| boundary.contains(&node.id))
                );
                let split: u32 = doc.metadata["shoulder_start_course"].parse().unwrap();
                let mut spans: BTreeMap<_, (i32, i32)> = BTreeMap::new();
                for node in doc.stitches.iter().filter(|node| node.course == split) {
                    spans
                        .entry(&node.carrier_ids[0])
                        .and_modify(|span| {
                            span.0 = span.0.min(node.wale);
                            span.1 = span.1.max(node.wale);
                        })
                        .or_insert((node.wale, node.wale));
                }
                for triangle in &surface.triangles {
                    let nodes = triangle.map(|vertex| &surface.vertices[vertex]);
                    if nodes.iter().all(|node| node.course >= split - 1) {
                        assert!(
                            spans.values().any(|&(first, last)| nodes
                                .iter()
                                .all(|node| (first..=last).contains(&node.wale))),
                            "a face bridges the finished gap: {nodes:?}"
                        );
                    }
                }
                let area: f64 = surface
                    .tri_rest_m
                    .iter()
                    .map(|chart| (chart[1] - chart[0]).cross(chart[2] - chart[0]) * 0.5)
                    .sum();
                // Source loop centres span one pitch less than the authored outline. The broad
                // base is followed by separate 30 mm-wide strips ending at each actual bind-off.
                let expected = ((heights.len() as f64 * 60.0 - 30.0) * base
                    + heights.iter().map(|top| 30.0 * (top - base)).sum::<f64>())
                    * 1e-6;
                assert!((area - expected).abs() < 1e-14, "{area} != {expected}");
                assert_eq!(
                    surface.vertices.len() + surface.triangles.len(),
                    edges.len() + 1
                );
                let mut reordered = doc.clone();
                reordered.stitches.reverse();
                let replay = mesh_knit_doc(&reordered, 2_000).unwrap();
                assert_eq!(replay.vertices, surface.vertices);
                assert_eq!(replay.triangles, surface.triangles);
                assert_eq!(replay.tri_rest_m, surface.tri_rest_m);
                assert_eq!(replay.boundary_loops, surface.boundary_loops);
            }
        }
    }
}

#[test]
fn unfinished_or_reused_upper_branches_are_not_exempted_as_terminal_boundaries() {
    let doc = outlined_upper_branches(&[100.0, 50.0], 20.0, 1.0);
    let terminal = 5;
    let branch: Vec<_> = doc
        .stitches
        .iter()
        .filter(|node| node.course == terminal && node.kind == LoopKind::BindOff)
        .collect();
    assert!(branch.len() > 2);
    let root = branch.iter().find(|node| node.parents.len() == 1).unwrap();
    let successor = branch
        .iter()
        .find(|node| {
            node.parents
                .iter()
                .any(|parent| parent.stitch_id == root.id)
        })
        .unwrap();
    let assert_refused = |candidate: &KnitDoc, message: &str| {
        candidate.validate().unwrap();
        let refusal = mesh_knit_doc(candidate, 2_000).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::UnqualifiedProcess);
        assert!(refusal.message.contains(message), "{refusal}");
    };
    let mut broken = doc.clone();
    broken
        .stitches
        .iter_mut()
        .find(|node| node.id == successor.id)
        .unwrap()
        .parents
        .retain(|parent| parent.stack_pos == 0);
    assert_refused(&broken, "complete terminal bind-off chain");

    let mut partial = doc.clone();
    partial
        .stitches
        .iter_mut()
        .find(|node| node.id == root.id)
        .unwrap()
        .kind = LoopKind::Knit;
    assert_refused(&partial, "complete terminal bind-off chain");

    let mut dropped = doc.clone();
    for node in dropped
        .stitches
        .iter_mut()
        .filter(|node| node.course == terminal && node.kind == LoopKind::BindOff)
    {
        node.kind = LoopKind::Knit;
        node.parents.retain(|parent| parent.stack_pos == 0);
    }
    assert_refused(&dropped, "drops or holds");

    let mut returning_carrier = doc.clone();
    returning_carrier
        .stitches
        .iter_mut()
        .find(|node| node.course == terminal + 1)
        .unwrap()
        .carrier_ids = root.carrier_ids.clone();
    assert_refused(&returning_carrier, "complete terminal bind-off chain");

    let mut shared_carrier = doc.clone();
    shared_carrier
        .stitches
        .iter_mut()
        .find(|node| node.course == terminal && node.kind == LoopKind::Knit)
        .unwrap()
        .carrier_ids = root.carrier_ids.clone();
    assert_refused(&shared_carrier, "complete terminal bind-off chain");

    let mut reused = doc.clone();
    reused
        .stitches
        .iter_mut()
        .find(|node| node.course == terminal + 1)
        .unwrap()
        .parents[0]
        .stitch_id = root.id;
    assert_refused(&reused, "immediately preceding fabric loop");

    let mut wrong_parent = doc.clone();
    wrong_parent
        .stitches
        .iter_mut()
        .find(|node| node.id == successor.id)
        .unwrap()
        .parents[0]
        .stitch_id = root.parents[0].stitch_id;
    assert_refused(&wrong_parent, "complete terminal bind-off chain");

    // Declaring a broken chain held cannot turn it into a finished branch.
    broken
        .metadata
        .get_mut("held_neck_stitch_ids")
        .unwrap()
        .push_str(&format!(",{}", successor.id));
    assert_refused(&broken, "complete terminal bind-off chain");
}

#[test]
fn full_and_half_gauge_tubes_preserve_real_rings_and_logical_side_through_rib() {
    for rib in [false, true] {
        let doc =
            draft_seamless_raglan_tube(&tube_spec(rib), &gauge(), &MachineProfile::kniterate_7e())
                .unwrap();
        let surface = mesh_knit_doc(&doc, 1_000).unwrap();
        assert_eq!(surface.topology, KnitSurfaceTopology::Tube);
        assert!(!surface.course_growth_upward);
        assert_eq!(surface.vertices.len(), doc.stitches.len());
        assert_eq!(surface.boundary_loops.len(), 2);
        let edges = surface_edges(&surface);
        // A connected annulus has Euler characteristic zero, with no cap and no seam crack.
        assert_eq!(
            surface.vertices.len() + surface.triangles.len(),
            edges.len()
        );
        for ring in &surface.boundary_loops {
            let courses: BTreeSet<_> = ring
                .iter()
                .map(|&vertex| surface.vertices[vertex].course)
                .collect();
            assert_eq!(courses.len(), 1);
            let course = *courses.first().unwrap();
            assert!(surface.course_range.contains(&course));
            assert_eq!(ring.len(), surface.vertices[ring[0]].course_stitches);
        }
        if rib {
            assert!(surface.vertices.iter().any(|vertex| {
                vertex.logical_side == Some(KnitSurfaceSide::Front)
                    && doc
                        .stitches
                        .iter()
                        .any(|node| node.id == vertex.stitch_id && node.bed == Bed::Back)
            }));
        }
    }
}

#[test]
fn source_iteration_order_does_not_change_surface_correspondence() {
    let doc = draft_shaped_panel(&panel_spec(), &gauge(), &MachineProfile::kniterate_7e()).unwrap();
    let first = mesh_knit_doc(&doc, 1_000).unwrap();
    let mut reordered = doc.clone();
    reordered.stitches.reverse();
    let second = mesh_knit_doc(&reordered, 1_000).unwrap();
    assert_eq!(first.vertices, second.vertices);
    assert_eq!(first.triangles, second.triangles);
    assert_eq!(first.tri_rest_m, second.tri_rest_m);
    assert_eq!(first.boundary_loops, second.boundary_loops);
    assert_eq!(second.pattern_sha256, reordered.canonical_sha256().unwrap());
}

#[test]
fn autoknit_requires_retained_annulus_and_explicit_course_orientation() {
    let mut doc =
        draft_seamless_raglan_tube(&tube_spec(false), &gauge(), &MachineProfile::kniterate_7e())
            .unwrap();
    doc.metadata.insert(
        "pathway".to_string(),
        "autoknit_annular_intrinsic_harmonic".to_string(),
    );
    assert_eq!(
        mesh_knit_doc(&doc, 1_000).unwrap_err().code,
        RefusalCode::UnqualifiedProcess
    );
    doc.metadata
        .insert("surface_topology".to_string(), "torso_tube".to_string());
    doc.metadata.insert(
        "course_growth_direction".to_string(),
        "unplaced".to_string(),
    );
    assert_eq!(
        mesh_knit_doc(&doc, 1_000).unwrap_err().code,
        RefusalCode::UnqualifiedProcess
    );
    doc.metadata
        .insert("course_growth_direction".to_string(), "upward".to_string());
    let surface = mesh_knit_doc(&doc, 1_000).unwrap();
    assert!(surface.course_growth_upward);
    assert_eq!(surface.topology, KnitSurfaceTopology::Tube);
    assert_eq!(surface.boundary_loops.len(), 2);
    doc.metadata.insert(
        "pathway".to_string(),
        "autoknit_idt_harmonic_3d".to_string(),
    );
    assert_eq!(
        mesh_knit_doc(&doc, 1_000).unwrap_err().code,
        RefusalCode::UnqualifiedProcess
    );
}

#[test]
fn sleeve_surface_requires_exact_same_side_boundaries_and_axial_direction() {
    let original =
        draft_seamless_raglan_tube(&tube_spec(false), &gauge(), &MachineProfile::kniterate_7e())
            .unwrap();
    let baseline = mesh_knit_doc(&original, 1_000).unwrap();
    for (side, expected) in [
        ("left", KnitSurfacePlacement::LeftSleeve),
        ("right", KnitSurfacePlacement::RightSleeve),
    ] {
        for proximal in [true, false] {
            let mut doc = original.clone();
            let cuff = format!("{side}_wrist_cuff");
            let armhole = format!("{side}_armhole");
            doc.metadata.insert(
                "pathway".into(),
                "autoknit_annular_intrinsic_harmonic".into(),
            );
            doc.metadata
                .insert("surface_topology".into(), format!("{side}_sleeve_tube"));
            doc.metadata.insert(
                "source_start_boundary".into(),
                if proximal { &cuff } else { &armhole }.clone(),
            );
            doc.metadata.insert(
                "source_end_boundary".into(),
                if proximal { &armhole } else { &cuff }.clone(),
            );
            doc.metadata.insert(
                "course_growth_direction".into(),
                if proximal { "proximal" } else { "distal" }.into(),
            );
            let surface = mesh_knit_doc(&doc, 1_000).unwrap();
            assert_eq!(surface.placement, expected);
            assert_eq!(surface.course_growth_upward, proximal);
            assert_eq!(surface.topology, KnitSurfaceTopology::Tube);
            assert_eq!(surface.vertices, baseline.vertices);
            assert_eq!(surface.triangles, baseline.triangles);
            assert_eq!(surface.tri_rest_m, baseline.tri_rest_m);
            assert_eq!(surface.boundary_loops, baseline.boundary_loops);
            assert_eq!(surface.pattern_sha256, doc.canonical_sha256().unwrap());

            for (field, wrong) in [
                ("source_start_boundary", "other_armhole"),
                ("source_end_boundary", "other_wrist_cuff"),
                ("course_growth_direction", "upward"),
                ("course_growth_direction", "unplaced"),
                (
                    "course_growth_direction",
                    if proximal { "distal" } else { "proximal" },
                ),
            ] {
                let mut changed = doc.clone();
                changed.metadata.insert(field.into(), wrong.into());
                assert_eq!(
                    mesh_knit_doc(&changed, 1_000).unwrap_err().code,
                    RefusalCode::UnqualifiedProcess,
                    "{side}, {proximal}, {field}={wrong}"
                );
            }
            let mut wrong_side = doc.clone();
            wrong_side.metadata.insert(
                "surface_topology".into(),
                if side == "left" {
                    "right_sleeve_tube"
                } else {
                    "left_sleeve_tube"
                }
                .into(),
            );
            assert_eq!(
                mesh_knit_doc(&wrong_side, 1_000).unwrap_err().code,
                RefusalCode::UnqualifiedProcess
            );
            let mut missing = doc;
            missing.metadata.remove("source_start_boundary");
            assert_eq!(
                mesh_knit_doc(&missing, 1_000).unwrap_err().code,
                RefusalCode::UnqualifiedProcess
            );
        }
    }
}

#[test]
fn missing_and_reused_parent_loops_refuse_instead_of_reconstructing_bounds() {
    let doc = draft_shaped_panel(&panel_spec(), &gauge(), &MachineProfile::kniterate_7e()).unwrap();
    let mut missing = doc.clone();
    let node = missing
        .stitches
        .iter_mut()
        .find(|node| node.course == 2 && node.wale == 0)
        .unwrap();
    node.parents.clear();
    assert_eq!(
        mesh_knit_doc(&missing, 1_000).unwrap_err().code,
        RefusalCode::UnqualifiedProcess
    );
    let mut reused = doc.clone();
    let old = reused
        .stitches
        .iter()
        .find(|node| node.course == 1 && node.wale == 1)
        .unwrap()
        .id;
    reused
        .stitches
        .iter_mut()
        .find(|node| node.course == 2 && node.wale == 0)
        .unwrap()
        .parents[0]
        .stitch_id = old;
    assert_eq!(
        mesh_knit_doc(&reused, 1_000).unwrap_err().code,
        RefusalCode::UnqualifiedProcess
    );
    // Packing two separately held shoulders next to each other on the final needles
    // does not create a previous-course fabric edge across the open neck.
    let mut bridged = doc.clone();
    let terminal = bridged
        .stitches
        .iter()
        .map(|node| node.course)
        .max()
        .unwrap();
    let mut terminal_nodes: Vec<_> = bridged
        .stitches
        .iter_mut()
        .filter(|node| node.course == terminal)
        .collect();
    terminal_nodes.sort_by_key(|node| node.wale);
    let first_wale = -(terminal_nodes.len() as i32 / 2);
    for (index, node) in terminal_nodes.iter_mut().enumerate() {
        node.wale = first_wale + index as i32;
    }
    let error = mesh_knit_doc(&bridged, 1_000).unwrap_err();
    assert_eq!(error.code, RefusalCode::UnqualifiedProcess);
    assert!(error.to_string().contains("parent arcs"));
    assert_eq!(
        mesh_knit_doc(&doc, doc.stitches.len() - 1)
            .unwrap_err()
            .code,
        RefusalCode::BudgetExceeded
    );
}

#[test]
fn unsupported_short_rows_and_branch_joins_are_not_filled_with_rectangular_fabric() {
    let short =
        draft_short_row_neckline_panel(&panel_spec(), &gauge(), &MachineProfile::kniterate_7e(), 1)
            .unwrap();
    assert_eq!(
        mesh_knit_doc(&short, 1_000).unwrap_err().code,
        RefusalCode::UnqualifiedProcess
    );
    let branch = draft_branched_raglan_pullover(
        &BranchedPulloverSpec {
            torso: tube_spec(true),
            sleeve_cuff_girth_mm: 32.0,
            sleeve_upper_arm_girth_mm: 48.0,
            sleeve_length_mm: 24.0,
            cuff_rib_courses: 2,
            left_sleeve_carrier: CarrierId("2".to_string()),
            right_sleeve_carrier: CarrierId("3".to_string()),
        },
        &gauge(),
        &MachineProfile::kniterate_7e(),
    )
    .unwrap();
    assert_eq!(
        mesh_knit_doc(&branch, 2_000).unwrap_err().code,
        RefusalCode::UnqualifiedProcess
    );
}

// A hand-authored two-wale patch. Loop 1 stays on the widening edge while split 3
// creates a new interior loop; repeated split 6 retains that same original loop.
// This fixture tests topology and intrinsic area, not machine or material qualification.
fn edge_split_patch(left: bool, repeated: bool, bed: Bed) -> KnitDoc {
    let mut doc =
        draft_shaped_panel(&panel_spec(), &gauge(), &MachineProfile::kniterate_7e()).unwrap();
    let prototype = doc.stitches[0].clone();
    let mut rows = vec![
        (0, 0, 0, None),
        (1, 0, 1, None),
        (2, 1, 0, Some(0)),
        (3, 1, 1, Some(1)),
        (4, 2, 0, Some(2)),
        (5, 2, 1, Some(3)),
        (6, 2, 2, Some(1)),
    ];
    if repeated {
        rows.extend([
            (7, 3, 0, Some(4)),
            (8, 3, 1, Some(5)),
            (9, 3, 2, Some(6)),
            (10, 3, 3, Some(1)),
        ]);
    }
    doc.stitches = rows
        .into_iter()
        .map(|(id, course, wale, parent)| {
            let mut node = prototype.clone();
            node.id = id;
            node.course = course;
            node.wale = if left { -wale } else { wale };
            node.bed = bed;
            node.kind = if parent.is_some() {
                LoopKind::Knit
            } else {
                LoopKind::CastOn
            };
            node.parents = parent
                .into_iter()
                .map(|stitch_id| ParentRef {
                    stitch_id,
                    stack_pos: 0,
                })
                .collect();
            let destination = if id == 3 {
                node.kind = LoopKind::Split;
                Some(2)
            } else if repeated && id == 6 {
                node.kind = LoopKind::Increase;
                Some(3)
            } else {
                None
            };
            node.split_to = destination.map(|wale| SplitDestination {
                bed,
                wale: if left { -wale } else { wale },
            });
            node
        })
        .collect();
    doc.passes.clear();
    doc.short_row_turns.clear();
    doc.cable_groups.clear();
    doc.yarn_runs.clear();
    doc.metadata.clear();
    doc.validate().unwrap();
    doc
}

fn source_triangle_set(surface: &KnitSurfaceMesh) -> BTreeSet<[u32; 3]> {
    surface
        .triangle_stitch_ids
        .iter()
        .map(|ids| {
            let mut ids = *ids;
            ids.sort_unstable();
            ids
        })
        .collect()
}

#[test]
fn edge_split_cells_keep_both_loop_identities_and_exact_intrinsic_wedges() {
    for bed in [Bed::Front, Bed::Back] {
        for left in [false, true] {
            for repeated in [false, true] {
                let doc = edge_split_patch(left, repeated, bed);
                let surface = mesh_knit_doc(&doc, 100).unwrap();
                // The ordinary quad diagonal follows increasing wale order, so reflection
                // changes those diagonals while preserving the two split-cell triangles.
                let mut expected = if left {
                    BTreeSet::from([
                        [1, 2, 3],
                        [0, 1, 2],
                        [1, 3, 6],
                        [3, 4, 5],
                        [2, 3, 4],
                        [3, 5, 6],
                    ])
                } else {
                    BTreeSet::from([
                        [0, 2, 3],
                        [0, 1, 3],
                        [1, 3, 6],
                        [2, 4, 5],
                        [2, 3, 5],
                        [3, 5, 6],
                    ])
                };
                if repeated {
                    expected.extend(if left {
                        [
                            [1, 6, 10],
                            [4, 5, 7],
                            [5, 7, 8],
                            [5, 6, 8],
                            [6, 8, 9],
                            [6, 9, 10],
                        ]
                    } else {
                        [
                            [1, 6, 10],
                            [4, 7, 8],
                            [4, 5, 8],
                            [5, 8, 9],
                            [5, 6, 9],
                            [6, 9, 10],
                        ]
                    });
                }
                assert_eq!(source_triangle_set(&surface), expected);
                assert_eq!(surface.triangles.len(), expected.len());
                assert_eq!(surface.vertices.len(), doc.stitches.len());
                assert_eq!(surface.boundary_loops.len(), 1);
                let edges = surface_edges(&surface);
                assert_eq!(
                    surface.vertices.len() + surface.triangles.len(),
                    edges.len() + 1,
                    "the connected widening patch must remain a disk"
                );
                let by_id: BTreeMap<_, _> = surface
                    .vertices
                    .iter()
                    .enumerate()
                    .map(|(index, vertex)| (vertex.stitch_id, index))
                    .collect();
                for node in &doc.stitches {
                    let vertex = &surface.vertices[by_id[&node.id]];
                    assert_eq!(vertex.course, node.course);
                    assert_eq!(vertex.wale, node.wale);
                    for parent in &node.parents {
                        let a = by_id[&node.id];
                        let b = by_id[&parent.stitch_id];
                        assert!(edges.contains(&(a.min(b), a.max(b))));
                    }
                }
                let boundary: BTreeSet<_> = surface.boundary_loops[0]
                    .iter()
                    .map(|&vertex| surface.vertices[vertex].stitch_id)
                    .collect();
                assert!(
                    boundary.contains(&1),
                    "the original retained loop stays on the edge"
                );
                assert!(
                    !boundary.contains(&3),
                    "the new split loop becomes interior"
                );
                if repeated {
                    assert!(!boundary.contains(&6));
                }
                let area: f64 = surface
                    .tri_rest_m
                    .iter()
                    .map(|chart| {
                        let twice_area = (chart[1] - chart[0]).cross(chart[2] - chart[0]);
                        assert!(twice_area > 0.0);
                        twice_area * 0.5
                    })
                    .sum();
                // The exact polygon widens from one to two (or three) wale intervals
                // over two (or three) course intervals. No virtual loop or rectangle.
                let expected_area = if repeated { 6.0 } else { 3.0 }
                    * surface.wale_pitch_m
                    * surface.course_height_m;
                assert!((area - expected_area).abs() < 1e-15);
                let mut reordered = doc.clone();
                reordered.stitches.reverse();
                let replay = mesh_knit_doc(&reordered, 100).unwrap();
                assert_eq!(surface.vertices, replay.vertices);
                assert_eq!(surface.triangles, replay.triangles);
                assert_eq!(surface.tri_rest_m, replay.tri_rest_m);
                assert_eq!(surface.boundary_loops, replay.boundary_loops);
            }
        }
    }
}

#[test]
fn measured_connected_panel_meshes_both_widening_edges_without_new_stitches() {
    let mut spec = panel_spec();
    spec.hem_width_mm = 80.0;
    spec.chest_width_mm = 112.0;
    spec.length_mm = 160.0;
    spec.armhole_depth_mm = 0.0;
    spec.armhole_inset_total_mm = 0.0;
    spec.neck_width_mm = 0.0;
    spec.neck_depth_mm = 0.0;
    spec.rib_hem_courses = 0;
    let doc = draft_connected_panel(&spec, &gauge(), &MachineProfile::kniterate_7e()).unwrap();
    assert!(doc.stitches.iter().any(|node| {
        node.split_to
            .is_some_and(|destination| destination.wale < node.wale)
    }));
    assert!(doc.stitches.iter().any(|node| {
        node.split_to
            .is_some_and(|destination| destination.wale > node.wale)
    }));
    let surface = mesh_knit_doc(&doc, 2_000).unwrap();
    assert_eq!(surface.vertices.len(), doc.stitches.len());
    assert_eq!(surface.pattern_sha256, doc.canonical_sha256().unwrap());
    assert_eq!(surface.boundary_loops.len(), 1);
    assert_eq!(surface.topology, KnitSurfaceTopology::Panel);
    assert_eq!(
        surface.vertices.len() + surface.triangles.len(),
        surface_edges(&surface).len() + 1
    );
    assert_eq!(
        mesh_knit_doc(&doc, doc.stitches.len() - 1)
            .unwrap_err()
            .code,
        RefusalCode::BudgetExceeded
    );
}

#[test]
fn unsupported_split_ownership_and_placements_refuse_before_surface_filling() {
    let doc = edge_split_patch(false, false, Bed::Front);
    let assert_refused = |candidate: &KnitDoc, message: &str| {
        candidate.validate().unwrap();
        let refusal = mesh_knit_doc(candidate, 100).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::UnqualifiedProcess);
        assert!(refusal.message.contains(message), "{refusal}");
    };
    let mut opposite = doc.clone();
    opposite.stitches[3].split_to.as_mut().unwrap().bed = Bed::Back;
    opposite.stitches[6].bed = Bed::Back;
    assert_refused(&opposite, "same-bed");

    let mut distant = doc.clone();
    distant.stitches[3].split_to.as_mut().unwrap().wale = 3;
    distant.stitches[6].wale = 3;
    assert_refused(&distant, "one-wale");

    let mut interior = doc.clone();
    let mut outer = interior.stitches[0].clone();
    outer.id = 7;
    outer.course = 1;
    outer.wale = 3;
    interior.stitches.push(outer);
    assert_refused(&interior, "outward panel edge");

    let mut held = doc.clone();
    held.stitches[6].course = 3;
    assert_refused(&held, "next course");

    let mut misplaced = doc.clone();
    misplaced.stitches[6].wale = 3;
    assert_refused(&misplaced, "declared needles");

    let mut reused = doc.clone();
    reused.stitches[6].parents[0].stitch_id = 3;
    assert_refused(&reused, "exactly one descendant");

    let mut interrupted = edge_split_patch(false, true, Bed::Front);
    interrupted.stitches[6].kind = LoopKind::Knit;
    interrupted.stitches[6].split_to = None;
    assert_refused(&interrupted, "immediately preceding");

    let mut tube =
        draft_seamless_raglan_tube(&tube_spec(false), &gauge(), &MachineProfile::kniterate_7e())
            .unwrap();
    let candidate = tube
        .stitches
        .iter()
        .position(|node| {
            node.course > 0
                && node.kind == LoopKind::Knit
                && node.bed == Bed::Front
                && node.parents.len() == 1
                && tube.stitches.iter().all(|other| {
                    other.course != node.course || other.bed != node.bed || other.wale >= node.wale
                })
        })
        .unwrap();
    let node = &mut tube.stitches[candidate];
    node.kind = LoopKind::Increase;
    node.split_to = Some(SplitDestination {
        bed: node.bed,
        wale: node.wale - 1,
    });
    tube.validate().unwrap();
    let refusal = mesh_knit_doc(&tube, 1_000).unwrap_err();
    assert_eq!(refusal.code, RefusalCode::UnqualifiedProcess);
    assert!(refusal.message.contains("panel edge"));
}

#[test]
fn beanie_retains_actual_open_crown_and_branched_trousers_still_refuse() {
    let profile = MachineProfile::kniterate_7e();
    let gauge = GaugeSpec {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: profile.needle_pitch_mm,
        yarn_tex: Some(200.0),
        thickness_mm: Some(2.0),
        relaxed_after_wash: true,
    };
    let body = ftx_pattern::Measurements(serde_json::json!({ "head": 480.0 }));
    let beanie = ftx_pattern::knit::draft_beanie_from_body(
        &body,
        ftx_pattern::knit::BodySizingBasis::FusedMeasurements,
        &ftx_pattern::knit::BodyBeanieSpec {
            name: "test_beanie".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            head_ease_mm: -20.0,
            body_height_mm: 96.0,
            crown_depth_mm: 88.0,
            brim_rib_courses: 4,
            rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
        },
        &gauge,
        &profile,
    )
    .unwrap()
    .doc;
    let surface = mesh_knit_doc(&beanie, 5_000).unwrap();
    assert_eq!(surface.placement, KnitSurfacePlacement::Head);
    assert_eq!(surface.topology, KnitSurfaceTopology::Tube);
    assert!(surface.course_growth_upward);
    assert_eq!(surface.vertices.len(), beanie.stitches.len());
    assert_eq!(surface.boundary_loops.len(), 2);
    let edges = surface_edges(&surface);
    assert_eq!(
        surface.vertices.len() + surface.triangles.len(),
        edges.len()
    );
    let mut ring_lengths = Vec::new();
    for ring in &surface.boundary_loops {
        let course = surface.vertices[ring[0]].course;
        assert!(surface.course_range.contains(&course));
        assert!(ring.iter().all(|&i| surface.vertices[i].course == course));
        ring_lengths.push(ring.len());
    }
    ring_lengths.sort_unstable();
    assert_eq!(ring_lengths, vec![8, 92]);
    let by_id: BTreeMap<_, _> = surface
        .vertices
        .iter()
        .enumerate()
        .map(|(i, vertex)| (vertex.stitch_id, i))
        .collect();
    for stitch in &beanie.stitches {
        for parent in &stitch.parents {
            let a = by_id[&stitch.id];
            let b = by_id[&parent.stitch_id];
            assert!(edges.contains(&(a.min(b), a.max(b))));
        }
    }
    assert_eq!(surface.wale_pitch_m, 0.005);
    assert_eq!(surface.course_height_m, 0.004);
    assert_eq!(surface.pattern_sha256, beanie.canonical_sha256().unwrap());
    let mut reordered = beanie.clone();
    reordered.stitches.reverse();
    let reordered_surface = mesh_knit_doc(&reordered, 5_000).unwrap();
    assert_eq!(surface.vertices, reordered_surface.vertices);
    assert_eq!(surface.triangles, reordered_surface.triangles);
    assert_eq!(surface.tri_rest_m, reordered_surface.tri_rest_m);
    for key in ["crown_closure", "tube_structure"] {
        let mut undeclared = beanie.clone();
        undeclared.metadata.remove(key);
        let error = mesh_knit_doc(&undeclared, 5_000).unwrap_err();
        assert_eq!(error.code, RefusalCode::UnqualifiedProcess);
        assert!(error.message.contains("manual crown finishing"));
    }

    let seed_beanie = ftx_pattern::knit::draft_beanie_from_body(
        &body,
        ftx_pattern::knit::BodySizingBasis::FusedMeasurements,
        &ftx_pattern::knit::BodyBeanieSpec {
            name: "test_seed_beanie".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            head_ease_mm: -20.0,
            body_height_mm: 96.0,
            crown_depth_mm: 88.0,
            brim_rib_courses: 4,
            rib_kind: ftx_pattern::knit::RibKind::Seed,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
        },
        &gauge,
        &profile,
    )
    .unwrap()
    .doc;
    let seed_surface = mesh_knit_doc(&seed_beanie, 5_000).unwrap();
    assert_eq!(seed_surface.placement, KnitSurfacePlacement::Head);
    assert_eq!(seed_surface.topology, KnitSurfaceTopology::Tube);
    assert_eq!(seed_surface.vertices.len(), seed_beanie.stitches.len());

    let trousers = ftx_pattern::knit::draft_branched_trousers(
        &ftx_pattern::knit::BranchedTrousersSpec {
            name: "test_trousers".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            waist_girth_mm: 160.0,
            hip_girth_mm: 200.0,
            thigh_girth_mm: 120.0,
            cuff_girth_mm: 80.0,
            leg_length_below_crotch_mm: 80.0,
            crotch_to_hip_mm: 36.0,
            hip_to_waist_mm: 40.0,
            cuff_rib_courses: 2,
            waist_rib_courses: 2,
            rib_kind: ftx_pattern::knit::RibKind::Rib1x1,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".to_string(),
            left_leg_carrier: CarrierId("1".to_string()),
            right_leg_carrier: CarrierId("2".to_string()),
        },
        &gauge,
        &profile,
    )
    .unwrap();
    let trousers_err = mesh_knit_doc(&trousers, 5_000).unwrap_err();
    assert_eq!(trousers_err.code, RefusalCode::UnqualifiedProcess);
    assert!(trousers_err.message.contains("branch-aware"));
}

fn outlined_divided_hem(join_height: f64, mirror: f64) -> KnitDoc {
    let outline = vec![
        [-70.0, 0.0],
        [-20.0, 0.0],
        [-20.0, join_height],
        [20.0, join_height],
        [20.0, 0.0],
        [90.0, 0.0],
        [90.0, 200.0],
        [-70.0, 200.0],
    ];
    let profile = MachineProfile::hand_knit(4.0);
    let draft = draft_outline_panel(
        &OutlinePanelSpec {
            name: "synthetic-divided-hem".into(),
            wearer_age_class: WearerAgeClass::Child3To14,
            outline_mm: outline.into_iter().map(|[x, y]| [mirror * x, y]).collect(),
            rib_hem_courses: 0,
            cam_setting: 6.0,
            yarn_id: "synthetic-surface-fixture".into(),
            carrier_id: CarrierId("1".into()),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: Some(0.01),
        },
        &GaugeSpec {
            wales_per_100mm: 10.0,
            courses_per_100mm: 10.0,
            needle_pitch_mm: 4.0,
            ..gauge()
        },
        &profile,
    )
    .unwrap();
    assert!((draft.fidelity.area_overlap - 1.0).abs() < 1e-12);
    compile_knit_doc(&draft.doc, &profile, None, None, None).unwrap();
    draft.doc
}

#[test]
fn divided_hem_surfaces_keep_crotch_open_and_exact_source_area() {
    for join_height in [70.0, 80.0] {
        for mirror in [1.0, -1.0] {
            let doc = outlined_divided_hem(join_height, mirror);
            let join: u32 = doc.metadata["hem_join_course"].parse().unwrap();
            let surface = mesh_knit_doc(&doc, 2_000).unwrap();
            assert_eq!(surface.topology, KnitSurfaceTopology::Panel);
            assert_eq!(surface.vertices.len(), doc.stitches.len());
            assert_eq!(surface.boundary_loops.len(), 1);
            assert_eq!(surface.pattern_sha256, doc.canonical_sha256().unwrap());
            let edges = surface_edges(&surface);
            assert_eq!(
                surface.vertices.len() + surface.triangles.len(),
                edges.len() + 1,
                "divided-hem panel must remain a topological disk"
            );
            let by_id: BTreeMap<_, _> = surface
                .vertices
                .iter()
                .enumerate()
                .map(|(v, node)| (node.stitch_id, v))
                .collect();
            for node in &doc.stitches {
                for parent in &node.parents {
                    let a = by_id[&node.id];
                    let b = by_id[&parent.stitch_id];
                    assert!(edges.contains(&(a.min(b), a.max(b))));
                }
            }
            // No triangle may bridge the open crotch gap below the joining course.
            let gap_wales: BTreeSet<i32> = doc
                .stitches
                .iter()
                .filter(|n| n.course == join && n.kind == LoopKind::CastOn)
                .map(|n| n.wale)
                .collect();
            assert!(!gap_wales.is_empty());
            let boundary_ids: BTreeSet<u32> = surface.boundary_loops[0]
                .iter()
                .map(|&v| surface.vertices[v].stitch_id)
                .collect();
            for node in doc
                .stitches
                .iter()
                .filter(|n| n.course == join && n.kind == LoopKind::CastOn)
            {
                assert!(
                    boundary_ids.contains(&node.id),
                    "gap cast-on stitch {} must lie on the open crotch boundary",
                    node.id
                );
            }
            for tri in &surface.triangles {
                let nodes = tri.map(|v| &surface.vertices[v]);
                if nodes.iter().any(|n| n.course < join) {
                    assert!(
                        nodes.iter().all(|n| !gap_wales.contains(&n.wale)),
                        "triangle bridged the open divided-hem crotch: {nodes:?}"
                    );
                }
            }
            // Exact loop-centre area: two lower legs (widths 40 mm and 60 mm up to the joining
            // course) plus upper body (width 150 mm above the joining course).
            let area: f64 = surface
                .tri_rest_m
                .iter()
                .map(|chart| (chart[1] - chart[0]).cross(chart[2] - chart[0]) * 0.5)
                .sum();
            let join_y = f64::from(join) * surface.course_height_m;
            let top_y = f64::from(surface.course_range[1] - surface.course_range[0])
                * surface.course_height_m;
            let expected = (0.040 + 0.060) * join_y + 0.150 * (top_y - join_y);
            assert!((area - expected).abs() < 1e-14, "{area} != {expected}");
            let mut reordered = doc.clone();
            reordered.stitches.reverse();
            let replay = mesh_knit_doc(&reordered, 2_000).unwrap();
            assert_eq!(replay.vertices, surface.vertices);
            assert_eq!(replay.triangles, surface.triangles);
            assert_eq!(replay.tri_rest_m, surface.tri_rest_m);
            assert_eq!(replay.boundary_loops, surface.boundary_loops);
        }
    }
}

#[test]
fn divided_hem_star_and_studio_presets_mesh_as_single_boundary_disks() {
    let profile = MachineProfile::hand_knit(4.0);
    let studio_gauge = GaugeSpec {
        wales_per_100mm: 22.0,
        courses_per_100mm: 30.0,
        needle_pitch_mm: 4.0,
        ..gauge()
    };
    let mirrored = |right: &[[f64; 2]]| -> Vec<[f64; 2]> {
        let mut pts = right.to_vec();
        for &[x, y] in right.iter().rev() {
            if x != 0.0 {
                pts.push([-x, y]);
            }
        }
        pts
    };
    let star: Vec<[f64; 2]> = (0..10)
        .map(|i| {
            let angle = std::f64::consts::FRAC_PI_2 + i as f64 * std::f64::consts::PI / 5.0;
            let r = if i % 2 == 0 { 110.0 } else { 65.0 };
            let (s, c) = ftx_core::det::sin_cos(angle);
            [r * c, r * s]
        })
        .collect();
    let star_hem = star.iter().map(|p| p[1]).fold(f64::INFINITY, f64::min);
    let star_upright: Vec<[f64; 2]> = star.iter().map(|&[x, y]| [x, y - star_hem]).collect();
    let heart = mirrored(&[
        [7.0, 0.0],
        [85.0, 72.0],
        [125.0, 116.0],
        [131.0, 146.0],
        [123.0, 172.0],
        [98.0, 194.0],
        [76.0, 200.0],
        [52.0, 194.0],
        [26.0, 174.0],
        [0.0, 148.0],
    ]);
    let upside_down_heart: Vec<[f64; 2]> = heart.iter().map(|&[x, y]| [-x, 200.0 - y]).collect();
    let scoop_front = mirrored(&[
        [115.0, 0.0],
        [124.0, 145.0],
        [108.0, 152.0],
        [98.0, 172.0],
        [94.0, 195.0],
        [94.0, 250.0],
        [45.0, 250.0],
        [40.0, 220.0],
        [25.0, 202.0],
        [0.0, 197.0],
    ]);
    let scoop_ribbed = mirrored(&[
        [120.0, 0.0],
        [120.0, 28.0],
        [124.0, 145.0],
        [108.0, 152.0],
        [98.0, 172.0],
        [94.0, 195.0],
        [94.0, 250.0],
        [45.0, 250.0],
        [40.0, 220.0],
        [25.0, 202.0],
        [0.0, 197.0],
    ]);
    let crown = mirrored(&[
        [125.0, 0.0],
        [125.0, 145.0],
        [109.0, 200.0],
        [70.0, 110.0],
        [16.0, 203.0],
        [0.0, 220.0],
    ]);
    for (name, outline_mm, rib_hem_courses) in [
        ("scoop-front", scoop_front, 0u32),
        ("scoop-ribbed", scoop_ribbed, 6),
        ("heart", heart, 0),
        ("upside-down-heart", upside_down_heart, 0),
        ("three-prong-crown", crown, 0),
    ] {
        let draft = draft_outline_panel(
            &OutlinePanelSpec {
                name: name.into(),
                wearer_age_class: WearerAgeClass::Child3To14,
                outline_mm,
                rib_hem_courses,
                cam_setting: 7.0,
                yarn_id: "merino-200tex".into(),
                carrier_id: CarrierId("1".into()),
                has_hood_or_neck_drawstring: false,
                tolerance_mm: None,
            },
            &studio_gauge,
            &profile,
        )
        .unwrap_or_else(|e| panic!("preset {name} draft failed: {e}"));
        let surface = mesh_knit_doc(&draft.doc, 12_000)
            .unwrap_or_else(|e| panic!("preset {name} surface failed: {e}"));
        assert_eq!(surface.topology, KnitSurfaceTopology::Panel, "{name}");
        assert_eq!(surface.vertices.len(), draft.doc.stitches.len(), "{name}");
        assert_eq!(surface.boundary_loops.len(), 1, "{name}");
        let edges = surface_edges(&surface);
        assert_eq!(
            surface.vertices.len() + surface.triangles.len(),
            edges.len() + 1,
            "{name} must remain a topological disk"
        );
    }

    // The sharp upright 5-point star starts each lower tip at one stitch across courses 0..=1;
    // the surface builder must refuse that zero-area 1D thread rather than inventing width.
    let star_draft = draft_outline_panel(
        &OutlinePanelSpec {
            name: "five-point-star".into(),
            wearer_age_class: WearerAgeClass::Child3To14,
            outline_mm: star_upright,
            rib_hem_courses: 0,
            cam_setting: 7.0,
            yarn_id: "merino-200tex".into(),
            carrier_id: CarrierId("1".into()),
            has_hood_or_neck_drawstring: false,
            tolerance_mm: None,
        },
        &studio_gauge,
        &profile,
    )
    .unwrap();
    let star_err = mesh_knit_doc(&star_draft.doc, 12_000).unwrap_err();
    assert_eq!(star_err.code, RefusalCode::UnqualifiedProcess);
    assert!(
        star_err.message.contains("one-stitch-wide"),
        "expected honest 1D-tip refusal, got: {star_err}"
    );
}

#[test]
fn malformed_divided_hem_and_interior_caston_refuse_without_bridging() {
    let doc = outlined_divided_hem(70.0, 1.0);
    let join: u32 = doc.metadata["hem_join_course"].parse().unwrap();
    let assert_refused = |candidate: &KnitDoc, expected: &str| {
        candidate.validate().unwrap();
        let refusal = mesh_knit_doc(candidate, 2_000).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::UnqualifiedProcess);
        assert!(refusal.message.contains(expected), "{refusal}");
    };

    let mut undeclared = doc.clone();
    undeclared.metadata.remove("hem_join_course");
    undeclared.metadata.remove("hem_left_carrier");
    undeclared.metadata.remove("hem_right_carrier");
    assert_refused(&undeclared, "interior cast-on");

    let mut partial = doc.clone();
    partial.metadata.remove("hem_right_carrier");
    assert_refused(&partial, "declared together");

    let mut wrong_join_carrier = doc.clone();
    let retiring = if join.is_multiple_of(2) {
        doc.metadata["hem_right_carrier"].clone()
    } else {
        doc.metadata["hem_left_carrier"].clone()
    };
    wrong_join_carrier
        .stitches
        .iter_mut()
        .find(|n| n.course == join)
        .unwrap()
        .carrier_ids = vec![CarrierId(retiring.clone())];
    assert_refused(&wrong_join_carrier, "outside joining carrier");

    let mut reused_retired = doc.clone();
    reused_retired
        .stitches
        .iter_mut()
        .find(|n| n.course == join + 1)
        .unwrap()
        .carrier_ids = vec![CarrierId(retiring)];
    assert_refused(&reused_retired, "retired hem carrier");

    let mut no_body = doc.clone();
    no_body.stitches.retain(|n| n.course <= join);
    assert_refused(&no_body, "body course above");

    // A genuine interior eyelet CastOn in an ordinary panel still refuses.
    let mut eyelet =
        draft_shaped_panel(&panel_spec(), &gauge(), &MachineProfile::kniterate_7e()).unwrap();
    let target = eyelet
        .stitches
        .iter_mut()
        .find(|n| n.course == 2 && n.wale == 0)
        .unwrap();
    target.kind = LoopKind::CastOn;
    target.parents.clear();
    assert_refused(&eyelet, "interior cast-on");
}

#[test]
fn knit_surface_rest_positions_and_area_keep_outward_normals_for_panels_and_tubes() {
    let cross = |a: [f64; 3], b: [f64; 3]| {
        [
            a[1] * b[2] - a[2] * b[1],
            a[2] * b[0] - a[0] * b[2],
            a[0] * b[1] - a[1] * b[0],
        ]
    };
    let sub = |a: [f64; 3], b: [f64; 3]| [a[0] - b[0], a[1] - b[1], a[2] - b[2]];

    // Flat panel: every triangle lies in y = 0 with outward normal pointing toward -y.
    let panel_doc =
        draft_shaped_panel(&panel_spec(), &gauge(), &MachineProfile::kniterate_7e()).unwrap();
    let panel = mesh_knit_doc(&panel_doc, 5_000).unwrap();
    let panel_pos = panel.rest_positions_m();
    assert_eq!(panel_pos.len(), panel.vertices.len());
    assert!(panel.intrinsic_area_m2() > 0.0);
    for tri in &panel.triangles {
        let p0 = panel_pos[tri[0]];
        let p1 = panel_pos[tri[1]];
        let p2 = panel_pos[tri[2]];
        let n = cross(sub(p1, p0), sub(p2, p0));
        assert!(n[1] < 0.0, "panel triangle normal must face -y, got {n:?}");
    }

    // A downward-grown flat panel rotates in-plane and preserves the same -y outward normal.
    let mut top_down_panel = panel;
    top_down_panel.course_growth_upward = false;
    let top_down_pos = top_down_panel.rest_positions_m();
    for tri in &top_down_panel.triangles {
        let p0 = top_down_pos[tri[0]];
        let p1 = top_down_pos[tri[1]];
        let p2 = top_down_pos[tri[2]];
        let n = cross(sub(p1, p0), sub(p2, p0));
        assert!(
            n[1] < 0.0,
            "top-down panel triangle normal must still face -y, got {n:?}"
        );
    }

    // Shaped top-down torso tube: every triangle normal points radially outward from the z axis.
    let tube_doc =
        draft_seamless_raglan_tube(&tube_spec(false), &gauge(), &MachineProfile::kniterate_7e())
            .unwrap();
    let tube = mesh_knit_doc(&tube_doc, 10_000).unwrap();
    assert_eq!(tube.topology, KnitSurfaceTopology::Tube);
    let tube_pos = tube.rest_positions_m();
    assert_eq!(tube_pos.len(), tube.vertices.len());
    assert!(tube.intrinsic_area_m2() > 0.0);
    for tri in &tube.triangles {
        let p0 = tube_pos[tri[0]];
        let p1 = tube_pos[tri[1]];
        let p2 = tube_pos[tri[2]];
        let n = cross(sub(p1, p0), sub(p2, p0));
        let cx = (p0[0] + p1[0] + p2[0]) / 3.0;
        let cy = (p0[1] + p1[1] + p2[1]) / 3.0;
        let radial_dot = n[0] * cx + n[1] * cy;
        assert!(
            radial_dot > 0.0,
            "tube triangle normal must face radially outward, got dot={radial_dot} n={n:?}"
        );
    }
}
