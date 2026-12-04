//! Transfer planner & `KnitDoc` -> lossless CMU Knitout v2 compiler (`FTX-K04`).
//!
//! Compiles validated `ftx-knit/1` documents into machine-profile-adapted `KnitoutProgram`s
//! (branching carrier insertion cleanly on `has_yarn_inserting_hooks`, planning sliderless
//! bed-to-bed decrease/rib transfers within `±max_racking_quarter_pitches`, and verifying every
//! emitted stream through the V-bed VM before sealing `ftx-machine-cert/1`).

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, RefusalCode};

use super::ir::{
    Bed, CableGroup, CarrierId, CourseDir, KNITOUT_SCHEMA, KnitDoc, KnitoutHeader, KnitoutOp,
    KnitoutProgram, LoopKind, Needle, StitchNode,
};
use super::profile::{CalibrationSwatchCaps, MachineProfile, WearerAgeClass};
use super::receipts::{FourClaimsVerdict, KnitMachineCert, KnitSwatchQualification};
use super::vm::{KnitSafetyContext, VBedVmReport, profile_racking_strain, verify_knitout_program};

/// Complete verified compilation bundle returned by [`compile_knit_doc`].
#[derive(Clone, Debug)]
pub struct CompiledKnitBundle {
    /// Lossless CMU Knitout v2 AST.
    pub program: KnitoutProgram,
    /// V-bed VM verification report.
    pub vm_report: VBedVmReport,
    /// Sealed `ftx-machine-cert/1` (`hardware_execution_authorized: false`, `physical_knitting_validated: false`).
    pub cert: KnitMachineCert,
}

/// Live loop identities belong to needle addresses, not just wale indices: a circular
/// course has independent front and back stacks at every wale.
struct LoopCompiler<'a> {
    profile: &'a MachineProfile,
    live: BTreeMap<Needle, Vec<u32>>,
    /// Rack positions at which currently live cross-bed bridges were established.
    /// Mirrors the VM; `reset_rack` restores rack zero before any forming operation.
    bridge_racks: BTreeSet<i32>,
    /// Current machine bed racking in quarter-pitches; suppresses redundant rack emissions
    /// and enables batching consecutive same-rack transfers before returning to rack zero.
    current_rack: i32,
    ops: Vec<KnitoutOp>,
}

fn topology_refusal(node: &StitchNode, detail: impl std::fmt::Display) -> Refusal {
    Refusal::new(
        RefusalCode::MachineStateInfeasible,
        format!(
            "stitch {} (course {}, {:?} wale {}): {detail}",
            node.id, node.course, node.bed, node.wale
        ),
    )
    .repair("supply exact live parent loops in bottom-to-top order; split or cable operations require a supported transfer schedule")
}

impl LoopCompiler<'_> {
    fn set_rack(&mut self, rack: i32) {
        if self.current_rack != rack {
            self.ops.push(KnitoutOp::Rack {
                quarter_pitches: rack,
            });
            self.current_rack = rack;
        }
    }

    fn reset_rack(&mut self) {
        self.set_rack(0);
    }

    fn finish_bind_off(&mut self, needle: Needle) {
        self.ops.push(KnitoutOp::Pause {
            note: Some(format!(
                "Secure the final bind-off loop on {} with the yarn tail before continuing.",
                needle.knitout_token()
            )),
        });
        if self.profile.backend_kind == super::profile::MachineBackendKind::KniterateKc {
            self.ops.push(KnitoutOp::AddRollerAdvance { units: -100 });
        }
        self.ops.push(KnitoutOp::Drop { needle });
        self.live.remove(&needle);
    }

    fn is_back_side(bed: Bed) -> bool {
        matches!(bed, Bed::Back | Bed::BackSlider)
    }

    fn opposite_slider(bed: Bed) -> Bed {
        if Self::is_back_side(bed) {
            Bed::FrontSlider
        } else {
            Bed::BackSlider
        }
    }

    fn crossing_rack(from: Needle, to: Needle) -> Option<i64> {
        let from_back = Self::is_back_side(from.bed);
        let to_back = Self::is_back_side(to.bed);
        if from_back == to_back {
            return None;
        }
        if !from_back {
            Some((i64::from(from.index) - i64::from(to.index)) * 4)
        } else {
            Some((i64::from(to.index) - i64::from(from.index)) * 4)
        }
    }

    fn live_bed_counts(&self) -> [usize; 2] {
        let mut counts = [0, 0];
        for needle in self.live.keys() {
            counts[usize::from(Self::is_back_side(needle.bed))] += 1;
        }
        counts
    }

    fn observe_transfer_bridges(&mut self, rack: i32) {
        let counts = self.live_bed_counts();
        if counts.contains(&0) {
            self.bridge_racks.clear();
        } else if self.bridge_racks.is_empty() {
            self.bridge_racks.insert(rack);
        }
    }

    /// Simulate only a candidate's local crossings and return its peak rack delta.
    /// Occupancy overrides are limited to these few hooks; no full program replay
    /// or copy of the stitch graph is needed to check bridge strain and stack caps.
    fn route_cost(&self, route: &[(Needle, Needle)]) -> Option<u32> {
        let mut counts = self.live_bed_counts();
        let mut bridges = self.bridge_racks.clone();
        let mut changed = BTreeMap::new();
        let mut cost = 0;
        let rack_cost = |rack: i32, counts: [usize; 2], bridges: &BTreeSet<i32>| {
            if counts.contains(&0) {
                return Some(rack.unsigned_abs());
            }
            let delta = bridges
                .iter()
                .map(|&born| rack.abs_diff(born))
                .max()
                .unwrap_or_else(|| rack.unsigned_abs());
            let (_, strain) = profile_racking_strain(self.profile, delta);
            (strain <= self.profile.racking_yarn_breaking_elongation / 2.0)
                .then_some(delta.max(rack.unsigned_abs()))
        };
        for &(from, to) in route {
            if (from.bed.is_slider() || to.bed.is_slider()) && !self.profile.has_sliders {
                return None;
            }
            let rack = Self::crossing_rack(from, to)?;
            if rack.abs() > i64::from(self.profile.max_racking_quarter_pitches)
                || [from.index, to.index]
                    .iter()
                    .any(|&index| index < 0 || index as u32 >= self.profile.needle_count)
            {
                return None;
            }
            let rack = rack as i32;
            cost = cost.max(rack_cost(rack, counts, &bridges)?);
            let source = changed
                .get(&from)
                .copied()
                .unwrap_or_else(|| self.live.get(&from).map_or(0, Vec::len));
            let destination = changed
                .get(&to)
                .copied()
                .unwrap_or_else(|| self.live.get(&to).map_or(0, Vec::len));
            if source == 0 || source + destination > usize::from(self.profile.max_loops_per_hook) {
                return None;
            }
            counts[usize::from(Self::is_back_side(from.bed))] -= 1;
            if destination == 0 {
                counts[usize::from(Self::is_back_side(to.bed))] += 1;
            }
            changed.insert(from, 0);
            changed.insert(to, source + destination);
            if counts.contains(&0) {
                bridges.clear();
            } else if bridges.is_empty() {
                bridges.insert(rack);
            }
        }
        cost = cost.max(rack_cost(0, counts, &bridges)?);
        Some(cost)
    }

    fn cross(&mut self, from: Needle, to: Needle) -> Result<(), Refusal> {
        self.cross_inner(from, to, true)
    }

    fn cross_inner(
        &mut self,
        from: Needle,
        to: Needle,
        check_return_zero: bool,
    ) -> Result<(), Refusal> {
        if (from.bed.is_slider() || to.bed.is_slider()) && !self.profile.has_sliders {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "slider transfer requires a slider-equipped V-bed profile",
            ));
        }
        let Some(rack) = Self::crossing_rack(from, to) else {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "parent transfer requires opposite beds",
            ));
        };
        if rack.abs() > i64::from(self.profile.max_racking_quarter_pitches) {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!("parent transfer racking {rack} quarter-pitches exceeds the machine limit"),
            )
            .repair("use a machine with the required racking range or reduce the shaping step"));
        }
        let mut source = self.live.get(&from).cloned().ok_or_else(|| {
            Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "parent transfer source has no live loops",
            )
        })?;
        let destination_len = self.live.get(&to).map_or(0, Vec::len);
        if source.len() + destination_len > usize::from(self.profile.max_loops_per_hook) {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "parent transfer would exceed the machine hook-stack limit",
            ));
        }
        if check_return_zero && self.route_cost(&[(from, to)]).is_none() {
            return Err(Refusal::new(
                RefusalCode::MaterialProcessHazard,
                "parent transfer exceeds the profile's live cross-bed racking strain envelope",
            )
            .repair(
                "use smaller staged transfers through available hooks or reduce the shaping step",
            ));
        }
        self.set_rack(rack as i32);
        self.ops.push(KnitoutOp::Xfer { from, to });
        self.live.remove(&from);
        // Crossing beds reverses the transferred hook stack. A same-bed move
        // crosses twice; temporary parking also restores the original order.
        source.reverse();
        self.live.entry(to).or_default().extend(source);
        self.observe_transfer_bridges(rack as i32);
        Ok(())
    }

    fn transfer(&mut self, from: Needle, to: Needle) -> Result<(), Refusal> {
        if from == to {
            return Ok(());
        }
        if !self.profile.has_back_bed {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "parent transfer requires a second bed",
            )
            .repair("use a two-bed profile or an explicitly manual shaping workflow"));
        }
        if from.bed != to.bed {
            return self.cross(from, to);
        }

        // A same-bed move crosses twice. An intermediate near the midpoint splits
        // the rack displacement instead of placing the whole move on one crossing.
        // Admit the complete local route before emitting it, including rack-zero
        // returns and temporary parking of unrelated live stacks.
        let reach = self.profile.max_racking_quarter_pitches / 4;
        let lo = (i64::from(from.index) - i64::from(reach))
            .max(i64::from(to.index) - i64::from(reach))
            .max(0);
        let hi = (i64::from(from.index) + i64::from(reach))
            .min(i64::from(to.index) + i64::from(reach))
            .min(i64::from(self.profile.needle_count) - 1);
        if lo <= hi {
            const MAX_ROUTE_CANDIDATES: usize = 16_384;
            if hi - lo + 1 > MAX_ROUTE_CANDIDATES as i64 {
                return Err(Refusal::new(
                    RefusalCode::BudgetExceeded,
                    "parent transfer candidate range exceeds the bounded local route search",
                ));
            }
            let mut middles: Vec<i64> = (lo..=hi).collect();
            middles.sort_by_key(|&index| {
                (
                    (index - i64::from(from.index))
                        .abs()
                        .max((index - i64::from(to.index)).abs()),
                    (index - i64::from(from.index)).abs(),
                    index,
                )
            });
            let mut best: Option<(u32, Vec<(Needle, Needle)>)> = None;
            for &index in &middles {
                let middle = Needle::new(from.bed.opposite(), index as i32);
                if !self.live.contains_key(&middle) {
                    let route = vec![(from, middle), (middle, to)];
                    if let Some(cost) = self.route_cost(&route)
                        && best.as_ref().is_none_or(|(previous, _)| cost < *previous)
                    {
                        best = Some((cost, route));
                    }
                }
            }
            if let Some((_, route)) = best.take() {
                let manual_ayab_front = self.profile.backend_kind
                    == super::profile::MachineBackendKind::BrotherAyab
                    && !self.profile.automated_carriage_control
                    && from.bed == Bed::Front
                    && to.bed == Bed::Front;
                if manual_ayab_front {
                    self.reset_rack();
                    self.ops.push(KnitoutOp::Pause {
                        note: Some(format!(
                            "hand-transfer {} -> {} (manual single-bed edge decrease; keep ribber disengaged)",
                            from.knitout_token(),
                            to.knitout_token()
                        )),
                    });
                }
                for (source, target) in route {
                    self.cross_inner(source, target, false)?;
                }
                if manual_ayab_front {
                    self.reset_rack();
                }
                return Ok(());
            }

            // On slider-equipped industrial V-beds (Shima/Stoll/generic-slider-12e),
            // route full-gauge same-bed shifts cleanly through an empty opposite slider
            // hook in 2 transfers without disturbing live opposite-bed loops.
            if self.profile.has_sliders {
                let slider_bed = Self::opposite_slider(from.bed);
                for &index in &middles {
                    let middle = Needle::new(slider_bed, index as i32);
                    if !self.live.contains_key(&middle) {
                        let route = vec![(from, middle), (middle, to)];
                        if let Some(cost) = self.route_cost(&route)
                            && best.as_ref().is_none_or(|(previous, _)| cost < *previous)
                        {
                            best = Some((cost, route));
                        }
                    }
                }
                if let Some((_, route)) = best.take() {
                    for (source, target) in route {
                        self.cross_inner(source, target, false)?;
                    }
                    return Ok(());
                }
            }

            // Full-gauge tubes occupy both beds. Temporarily park the opposite
            // loop on a free nearby hook, move the requested stack, then restore
            // that unrelated loop before the next stitch is formed.
            let mut candidates = middles.len();
            for index in middles {
                let middle = Needle::new(from.bed.opposite(), index as i32);
                if !self.live.contains_key(&middle) {
                    continue;
                }
                let spare_lo = (index - i64::from(reach)).max(0);
                let spare_hi =
                    (index + i64::from(reach)).min(i64::from(self.profile.needle_count) - 1);
                for spare_index in spare_lo..=spare_hi {
                    candidates += 1;
                    if candidates > MAX_ROUTE_CANDIDATES {
                        return Err(Refusal::new(
                            RefusalCode::BudgetExceeded,
                            "parent transfer parking search exceeded its bounded local route work",
                        ));
                    }
                    let spare = Needle::new(from.bed, spare_index as i32);
                    if spare == from || spare == to || self.live.contains_key(&spare) {
                        continue;
                    }
                    let route = vec![
                        (middle, spare),
                        (from, middle),
                        (middle, to),
                        (spare, middle),
                    ];
                    if let Some(cost) = self.route_cost(&route)
                        && best.as_ref().is_none_or(|(previous, _)| cost < *previous)
                    {
                        best = Some((cost, route));
                    }
                }
            }
            if let Some((_, route)) = best {
                for (source, target) in route {
                    self.cross_inner(source, target, false)?;
                }
                return Ok(());
            }
        }
        Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "no parent-preserving transfer from {} to {} within the available hooks, racking range and live bridge-strain envelope",
                from.knitout_token(),
                to.knitout_token()
            ),
        )
        .repair("leave a free transfer hook near the shaping edge or reduce the shaping step"))
    }

    /// Move complete earlier-course parent stacks before the yarn-forming pass.
    /// A transfer into a decrease frees the next target in a sleeve shift; resolving
    /// this dependency first avoids making carrier direction dictate garment topology.
    fn prepare_course(
        &mut self,
        nodes: &[&StitchNode],
        map_needle: &impl Fn(Bed, i32) -> Needle,
    ) -> Result<(), Refusal> {
        let mut used = BTreeSet::new();
        for node in nodes {
            for parent in &node.parents {
                if !used.insert(parent.stitch_id) {
                    return Err(topology_refusal(
                        node,
                        "two stitches in one course claim the same live parent",
                    ));
                }
            }
        }
        let mut pending = nodes.to_vec();
        while !pending.is_empty() {
            let count = pending.len();
            let mut ready = Vec::new();
            let mut blocked = Vec::new();
            for node in pending {
                let target = map_needle(node.bed, node.wale);
                let mut parents = node.parents.clone();
                parents.sort_by_key(|parent| parent.stack_pos);
                let expected: Vec<_> = parents.iter().map(|parent| parent.stitch_id).collect();
                let present = self.live.get(&target).map_or(&[][..], Vec::as_slice);
                if expected.starts_with(present) {
                    // Group ready transfers that share the same direct crossing rack
                    // so the bed moves once per distinct rack instead of oscillating.
                    let rack_key = if present.len() == expected.len() {
                        (0u8, 0i64)
                    } else {
                        let first_missing = expected[present.len()];
                        match self
                            .live
                            .iter()
                            .find(|(_, stack)| stack.contains(&first_missing))
                            .and_then(|(&source, _)| Self::crossing_rack(source, target))
                        {
                            Some(rack) if rack == i64::from(self.current_rack) => (1u8, rack),
                            Some(rack) => (2u8, rack),
                            None => (3u8, 0i64),
                        }
                    };
                    ready.push((rack_key, node, target));
                } else {
                    blocked.push(node);
                }
            }
            if blocked.len() == count {
                return Err(topology_refusal(
                    blocked[0],
                    "parent placement has a cycle or a target contains undeclared loops; crossings require an explicit cable group",
                ));
            }
            ready.sort_by_key(|&(rack_key, node, _)| (rack_key, node.bed, node.wale, node.id));
            for (_, node, target) in ready {
                self.gather(node, target)?;
            }
            pending = blocked;
        }
        self.reset_rack();
        Ok(())
    }

    /// Park a declared front-bed cable on empty opposite hooks. Returning the
    /// over-group first leaves it on the front bed while the under-group crosses
    /// behind it during the second rack. Every source owns one identified loop.
    fn cable(
        &mut self,
        cable: &CableGroup,
        nodes: &[&StitchNode],
        map_needle: &impl Fn(Bed, i32) -> Needle,
    ) -> Result<(), Refusal> {
        let mut left_moves = Vec::new();
        let mut right_moves = Vec::new();
        for (from_wale, to_wale) in cable.transfers() {
            let from = map_needle(Bed::Front, from_wale);
            let to = map_needle(Bed::Front, to_wale);
            let back_main = map_needle(Bed::Back, from_wale);
            let back = if !self.live.contains_key(&back_main) {
                back_main
            } else if self.profile.has_sliders {
                map_needle(Bed::BackSlider, from_wale)
            } else {
                back_main
            };
            let node = nodes
                .iter()
                .copied()
                .find(|node| node.bed == Bed::Front && node.wale == to_wale)
                .ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::MachineStateInfeasible,
                        "cable crossing target must be a front-bed stitch in its declared course",
                    )
                })?;
            let source = self.live.get(&from).map_or(&[][..], Vec::as_slice);
            if node.kind != LoopKind::Cable
                || source.len() != 1
                || node.parents.len() != 1
                || node.parents[0].stack_pos != 0
                || node.parents[0].stitch_id != source[0]
                || self.live.contains_key(&back)
            {
                return Err(topology_refusal(
                    node,
                    "cable target must consume the opposite block's single live loop and have an empty backing hook",
                ));
            }
            if from_wale < to_wale {
                left_moves.push((from, back, to));
            } else {
                right_moves.push((from, back, to));
            }
        }
        for &(front, back, _) in left_moves.iter().chain(&right_moves) {
            self.cross(front, back)?;
        }
        let (over, under) = if cable.left_in_front {
            (&left_moves, &right_moves)
        } else {
            (&right_moves, &left_moves)
        };
        for &(_, back, target) in over.iter().chain(under) {
            self.cross(back, target)?;
        }
        self.reset_rack();
        Ok(())
    }

    fn gather(&mut self, node: &StitchNode, target: Needle) -> Result<(), Refusal> {
        let mut declared = node.parents.clone();
        declared.sort_by_key(|parent| parent.stack_pos);
        if declared
            .iter()
            .enumerate()
            .any(|(i, parent)| usize::from(parent.stack_pos) != i)
        {
            return Err(topology_refusal(
                node,
                "parent stack positions must start at zero without gaps",
            ));
        }
        let expected: Vec<u32> = declared.iter().map(|parent| parent.stitch_id).collect();
        let unique: BTreeSet<u32> = expected.iter().copied().collect();
        if unique.len() != expected.len() {
            return Err(topology_refusal(
                node,
                "the same parent loop is listed more than once",
            ));
        }
        if node.kind == LoopKind::CastOn {
            if !expected.is_empty() {
                return Err(topology_refusal(
                    node,
                    "cast-on cannot consume existing parent loops",
                ));
            }
        } else if expected.is_empty() {
            return Err(topology_refusal(
                node,
                "a knitted stitch requires at least one live parent",
            ));
        }
        if expected.len() > usize::from(self.profile.max_loops_per_hook) {
            return Err(topology_refusal(
                node,
                "declared parents exceed the machine hook-stack limit",
            ));
        }
        let present = self.live.get(&target).cloned().unwrap_or_default();
        if !expected.starts_with(&present) {
            return Err(topology_refusal(
                node,
                "target hook contains undeclared loops or a different bottom-to-top parent order",
            ));
        }
        let mut placed = present.len();
        while placed < expected.len() {
            let parent = expected[placed];
            let (source, mut stack) = self
                .live
                .iter()
                .find(|(_, stack)| stack.contains(&parent))
                .map(|(needle, stack)| (*needle, stack.clone()))
                .ok_or_else(|| {
                    topology_refusal(
                        node,
                        format!("parent {parent} was consumed already or has not been formed"),
                    )
                })?;
            // A single bed crossing reverses the entire transferred stack. Its
            // declared positions belong to the receiving hook, after that move.
            if source.bed != target.bed {
                stack.reverse();
            }
            if source == target || !expected[placed..].starts_with(&stack) {
                return Err(topology_refusal(
                    node,
                    "requested parents cannot be separated from their current hook stack",
                ));
            }
            self.transfer(source, target)?;
            placed += stack.len();
        }
        if self.live.get(&target).map_or(&[][..], Vec::as_slice) != expected.as_slice() {
            return Err(topology_refusal(
                node,
                "bed transfers cannot preserve the declared parent stack order",
            ));
        }
        Ok(())
    }
    /// A split forms the new loop at the source and keeps the old loop alive.
    /// Split at zero rack onto an empty opposing hook; a same-bed increase then
    /// transfers that retained loop outward without borrowing another live hook.
    fn split(
        &mut self,
        node: &StitchNode,
        source: Needle,
        destination: Needle,
        direction: CourseDir,
    ) -> Result<(), Refusal> {
        if !self.profile.has_back_bed {
            return Err(topology_refusal(
                node,
                "split increases require two main beds",
            ));
        }
        let parking = Needle::new(source.bed.opposite(), source.index);
        if destination.bed != source.bed && destination != parking {
            return Err(topology_refusal(
                node,
                "opposite-bed split destinations must align with the source at rack zero",
            ));
        }
        if self.live.contains_key(&parking) || self.live.contains_key(&destination) {
            return Err(topology_refusal(
                node,
                "split destination and opposing transfer hook must be empty",
            ));
        }
        let mut retained = self.live.get(&source).cloned().ok_or_else(|| {
            topology_refusal(node, "split source must contain its declared live parent")
        })?;
        if retained.len() != 1 || retained[0] != node.parents[0].stitch_id {
            return Err(topology_refusal(
                node,
                "split source must contain exactly its one declared parent",
            ));
        }
        self.reset_rack();
        self.ops.push(KnitoutOp::Split {
            dir: direction,
            from: source,
            to: parking,
            carriers: node.carrier_ids.clone(),
        });
        retained.reverse();
        self.live.insert(parking, retained);
        self.live.insert(source, vec![node.id]);
        self.bridge_racks.insert(0);
        if destination != parking {
            self.cross(parking, destination)?;
            self.reset_rack();
        }
        Ok(())
    }
}

struct ShoulderBranch {
    carrier: CarrierId,
    initial: CourseDir,
    first_wale: Option<i32>,
    last_wale: Option<i32>,
}

/// Two separately carried lower stretches, followed by one front-bed joining course.
/// Every prefix loop is accounted for in the next source course; the empty gap has no held loops.
struct DividedHemSchedule {
    join: u32,
    carriers: [CarrierId; 2],
    joining: CarrierId,
}

impl DividedHemSchedule {
    fn read(doc: &KnitDoc) -> Result<Option<Self>, Refusal> {
        let keys = ["hem_join_course", "hem_left_carrier", "hem_right_carrier"];
        if !keys.iter().any(|key| doc.metadata.contains_key(*key)) {
            return Ok(None);
        }
        let invalid = |detail: &str| {
            Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!("divided hem: {detail}"),
            )
            .repair("supply two independently carried front-bed stretches from course 0, then one complete joining course consuming every preceding loop")
        };
        if keys.iter().any(|key| !doc.metadata.contains_key(*key)) {
            return Err(invalid(
                "join course and both hem carriers must be declared together",
            ));
        }
        let join = doc.metadata["hem_join_course"]
            .parse::<u32>()
            .ok()
            .filter(|course| *course > 0)
            .ok_or_else(|| invalid("join course must be a positive source course"))?;
        let carriers = [
            CarrierId::new(doc.metadata["hem_left_carrier"].clone())?,
            CarrierId::new(doc.metadata["hem_right_carrier"].clone())?,
        ];
        if carriers[0] == carriers[1] {
            return Err(invalid("the lower stretches require different carriers"));
        }
        if !doc.passes.is_empty()
            || !doc.short_row_turns.is_empty()
            || !doc.cable_groups.is_empty()
            || doc.metadata.contains_key("shoulder_start_course")
            || doc.metadata.contains_key("upper_branch_carriers")
        {
            return Err(invalid(
                "explicit passes, short rows, cables and a later upper split are not supported in the two-to-one hem construction",
            ));
        }
        let source: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
        if source.len() != doc.stitches.len() {
            return Err(invalid("stitch identities must be unique"));
        }
        let mut courses: BTreeMap<u32, Vec<&StitchNode>> = BTreeMap::new();
        for node in &doc.stitches {
            courses.entry(node.course).or_default().push(node);
        }
        if courses.range(..=join).count() as u64 != u64::from(join) + 1 {
            return Err(invalid(
                "every source course from cast-on through the join must be present",
            ));
        }
        // Ordinary flat courses run Plus on even courses. Keep the primary carrier at the outside
        // edge that this direction needs: left for an even join, right for an odd join.
        let joining = carriers[usize::from(!join.is_multiple_of(2))].clone();
        let other = &carriers[usize::from(join.is_multiple_of(2))];
        for (_, nodes) in
            courses.range((std::ops::Bound::Excluded(join), std::ops::Bound::Unbounded))
        {
            if nodes.iter().any(|node| node.carrier_ids.contains(other)) {
                return Err(invalid(
                    "the second hem carrier must retire before the join and cannot be reused above it",
                ));
            }
            let mut wales: Vec<_> = nodes.iter().map(|node| node.wale).collect();
            wales.sort_unstable();
            if wales
                .windows(2)
                .any(|pair| i64::from(pair[1]) - i64::from(pair[0]) != 1)
            {
                return Err(invalid(
                    "every course above the join must remain one contiguous flat stretch; later splits are unsupported",
                ));
            }
        }
        let mut previous_ids = BTreeSet::new();
        let mut previous_wales = BTreeSet::new();
        for (&course, nodes) in courses.range(..=join) {
            let mut sections: [Vec<&StitchNode>; 2] = [Vec::new(), Vec::new()];
            let mut consumed = BTreeSet::new();
            for &node in nodes {
                if node.bed != Bed::Front
                    || node.split_to.is_some()
                    || !matches!(
                        node.kind,
                        LoopKind::CastOn | LoopKind::Knit | LoopKind::Decrease
                    )
                    || node.carrier_ids.len() != 1
                {
                    return Err(invalid(
                        "lower stretches and the join require front-bed cast-on, knit or decrease stitches with one carrier",
                    ));
                }
                let Some(branch) = carriers
                    .iter()
                    .position(|carrier| node.carrier_ids[0] == *carrier)
                else {
                    return Err(invalid(
                        "every lower stitch must use its declared hem carrier",
                    ));
                };
                if course == join && node.carrier_ids[0] != joining {
                    return Err(invalid(
                        "the joining course must use the carrier at its outside starting edge",
                    ));
                }
                if (node.kind == LoopKind::CastOn) != node.parents.is_empty()
                    || (course == 0 && node.kind != LoopKind::CastOn)
                    || (node.kind == LoopKind::CastOn && previous_wales.contains(&node.wale))
                {
                    return Err(invalid(
                        "cast-ons must begin on empty needles; every other lower stitch needs its live parents",
                    ));
                }
                for parent in &node.parents {
                    let Some(old) = source.get(&parent.stitch_id) else {
                        return Err(invalid("a lower stitch names a nonexistent parent loop"));
                    };
                    if old.course.checked_add(1) != Some(course)
                        || !consumed.insert(parent.stitch_id)
                        || (course < join && old.carrier_ids != node.carrier_ids)
                    {
                        return Err(invalid(
                            "each preceding loop must be consumed exactly once, within its own carrier stretch before the join",
                        ));
                    }
                }
                sections[branch].push(node);
            }
            if consumed != previous_ids {
                return Err(invalid(
                    "a lower course strands or invents a preceding loop",
                ));
            }
            for section in &mut sections {
                section.sort_by_key(|node| node.wale);
                if section
                    .windows(2)
                    .any(|pair| i64::from(pair[1].wale) - i64::from(pair[0].wale) != 1)
                {
                    return Err(invalid(
                        "each carrier must work one contiguous stretch of needles",
                    ));
                }
            }
            if course < join {
                let (Some(left), Some(right)) = (sections[0].last(), sections[1].first()) else {
                    return Err(invalid(
                        "both lower stretches must remain present until the join",
                    ));
                };
                if i64::from(left.wale) + 1 >= i64::from(right.wale) {
                    return Err(invalid(
                        "the left and right stretches must remain separate and ordered before the join",
                    ));
                }
            }
            previous_ids = nodes.iter().map(|node| node.id).collect();
            previous_wales = nodes.iter().map(|node| node.wale).collect();
        }
        Ok(Some(Self {
            join,
            carriers,
            joining,
        }))
    }

    fn initial_direction(&self, carrier: &CarrierId) -> CourseDir {
        if *carrier == self.joining {
            CourseDir::Plus
        } else {
            CourseDir::Minus
        }
    }
}

/// Texture application must preserve the checked lower stretches and their joining course.
pub(super) fn divided_hem_join_course(doc: &KnitDoc) -> Result<Option<u32>, Refusal> {
    Ok(DividedHemSchedule::read(doc)?.map(|schedule| schedule.join))
}

impl ShoulderBranch {
    fn contains(&self, wale: i32) -> bool {
        self.first_wale.is_none_or(|first| wale >= first)
            && self.last_wale.is_none_or(|last| wale <= last)
    }
}

/// A bounded flat neckline or upper fork. Gap identities are checked against the actual live hooks;
/// metadata alone never exempts an arbitrary stranded loop from the final graph check.
struct ShoulderSchedule {
    start: u32,
    held: BTreeSet<u32>,
    gaps: Vec<(i32, i32)>,
    branches: Vec<ShoulderBranch>,
    finish_held_at_split: bool,
}

impl ShoulderSchedule {
    fn read(doc: &KnitDoc) -> Result<Option<Self>, Refusal> {
        let Some(start) = doc.metadata.get("shoulder_start_course") else {
            return Ok(None);
        };
        let invalid = || {
            Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "neckline schedule must identify separate branch carriers and every held gap loop",
        ).repair("redraft the neckline with separate carriers and explicit held-gap stitch identities")
        };
        let start = start.parse::<u32>().map_err(|_| invalid())?;
        let previous_course = doc
            .stitches
            .iter()
            .filter(|node| node.course < start)
            .map(|node| node.course)
            .max()
            .ok_or_else(invalid)?;
        if !doc.stitches.iter().any(|node| node.course == start) {
            return Err(invalid());
        }
        let carrier = |key: &str| {
            doc.metadata
                .get(key)
                .ok_or_else(invalid)
                .and_then(|value| CarrierId::new(value.clone()))
        };
        let extended = doc.metadata.get("upper_branch_carriers");
        let carriers = if let Some(ids) = extended {
            let carriers: Vec<_> = ids
                .split(',')
                .map(CarrierId::new)
                .collect::<Result<_, _>>()?;
            if carriers.len() < 3 {
                return Err(invalid());
            }
            carriers
        } else {
            vec![
                carrier("left_shoulder_carrier")?,
                carrier("right_shoulder_carrier")?,
            ]
        };
        if carriers.iter().collect::<BTreeSet<_>>().len() != carriers.len() {
            return Err(invalid());
        }
        let mut directions = Vec::with_capacity(carriers.len());
        for (index, carrier) in carriers.iter().enumerate() {
            let direction = match doc
                .metadata
                .get(&format!("shoulder_initial_direction_{}", carrier.as_str()))
                .map(String::as_str)
            {
                Some("plus") => CourseDir::Plus,
                Some("minus") => CourseDir::Minus,
                _ => return Err(invalid()),
            };
            if extended.is_none()
                && direction
                    != if index == 0 {
                        CourseDir::Plus
                    } else {
                        CourseDir::Minus
                    }
            {
                return Err(invalid());
            }
            directions.push(direction);
        }
        let mut held = BTreeSet::new();
        let mut wales = BTreeSet::new();
        for value in doc
            .metadata
            .get("held_neck_stitch_ids")
            .ok_or_else(invalid)?
            .split(',')
        {
            let id = value.parse::<u32>().map_err(|_| invalid())?;
            if !held.insert(id) {
                return Err(invalid());
            }
        }
        let mut found = 0;
        for node in doc.stitches.iter().filter(|node| held.contains(&node.id)) {
            if node.course != previous_course || node.bed != Bed::Front {
                return Err(invalid());
            }
            found += 1;
            wales.insert(node.wale);
        }
        if found != held.len() || found != wales.len() {
            return Err(invalid());
        }
        let mut gaps: Vec<(i32, i32)> = Vec::new();
        for wale in wales {
            if let Some((_, last)) = gaps.last_mut()
                && i64::from(wale) == i64::from(*last) + 1
            {
                *last = wale;
            } else {
                gaps.push((wale, wale));
            }
        }
        if gaps.len() + 1 != carriers.len() {
            return Err(invalid());
        }
        let mut branches = Vec::with_capacity(carriers.len());
        for (index, (carrier, initial)) in carriers.into_iter().zip(directions).enumerate() {
            let first_wale = if index > 0 {
                Some(gaps[index - 1].1.checked_add(1).ok_or_else(invalid)?)
            } else {
                None
            };
            let last_wale = gaps
                .get(index)
                .map(|gap| gap.0.checked_sub(1).ok_or_else(invalid))
                .transpose()?;
            branches.push(ShoulderBranch {
                carrier,
                initial,
                first_wale,
                last_wale,
            });
        }
        let finish_held_at_split = match doc.metadata.get("held_gap_finishing").map(String::as_str)
        {
            None => false,
            Some("manual_before_branches") => true,
            _ => return Err(invalid()),
        };
        if extended.is_some() && !finish_held_at_split {
            return Err(invalid());
        }
        for node in doc.stitches.iter().filter(|node| node.course >= start) {
            let branch = branches
                .iter()
                .find(|branch| branch.contains(node.wale))
                .ok_or_else(invalid)?;
            if node.bed != Bed::Front
                || node.carrier_ids.as_slice() != std::slice::from_ref(&branch.carrier)
                || node
                    .parents
                    .iter()
                    .any(|parent| held.contains(&parent.stitch_id))
            {
                return Err(invalid());
            }
        }
        Ok(Some(Self {
            start,
            held,
            gaps,
            branches,
            finish_held_at_split,
        }))
    }
}

pub(super) type UpperBranchDirections = (u32, BTreeMap<CarrierId, CourseDir>);

/// Returns the checked dividing course and per-branch initial directions whenever a document
/// declares an explicit split-shoulder or multi-branch upper schedule (`shoulder_start_course`
/// or `upper_branch_carriers`), so `KnitDoc::validate` admits carrier switches across
/// independent upper branches while still requiring each branch to alternate strictly.
pub(super) fn split_branch_directions(
    doc: &KnitDoc,
) -> Result<Option<UpperBranchDirections>, Refusal> {
    if doc.metadata.contains_key("upper_branch_carriers") {
        return manual_upper_branch_directions(doc);
    }
    if !doc.metadata.contains_key("shoulder_start_course") {
        return Ok(None);
    }
    let Ok(Some(schedule)) = ShoulderSchedule::read(doc) else {
        return Ok(None);
    };
    Ok(Some((
        schedule.start,
        schedule
            .branches
            .into_iter()
            .map(|branch| (branch.carrier, branch.initial))
            .collect(),
    )))
}

/// Retain the same checked branch identities when a body texture rebuilds explicit passes for the whole panel.
pub(super) fn manual_upper_branch_directions(
    doc: &KnitDoc,
) -> Result<Option<UpperBranchDirections>, Refusal> {
    if !doc.metadata.contains_key("upper_branch_carriers") {
        return Ok(None);
    }
    let schedule = ShoulderSchedule::read(doc)?.ok_or_else(|| {
        Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "upper branch carriers require an explicit dividing course",
        )
    })?;
    if !schedule.finish_held_at_split {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "independent upper-branch passes require manual gap finishing before the branches begin",
        ));
    }
    Ok(Some((
        schedule.start,
        schedule
            .branches
            .into_iter()
            .map(|branch| (branch.carrier, branch.initial))
            .collect(),
    )))
}

fn validate_qualified_gauge(
    doc: &KnitDoc,
    profile: &MachineProfile,
    qualification: &KnitSwatchQualification,
) -> Result<(), Refusal> {
    if !doc.gauge.relaxed_after_wash {
        return Err(Refusal::new(
            RefusalCode::UnqualifiedProcess,
            "production knit sizing must use the washed and blocked swatch gauge",
        )
        .repair("draft with the relaxed gauge measured in the selected swatch qualification"));
    }
    for (field, actual, qualified) in [
        (
            "needle_pitch_mm",
            doc.gauge.needle_pitch_mm,
            profile.needle_pitch_mm,
        ),
        (
            "wales_per_100mm",
            doc.gauge.wales_per_100mm,
            qualification.wales_per_100mm,
        ),
        (
            "courses_per_100mm",
            doc.gauge.courses_per_100mm,
            qualification.courses_per_100mm,
        ),
    ] {
        if actual != qualified {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                format!(
                    "production knit {field} ({actual}) disagrees with the qualified machine/swatch value ({qualified})",
                ),
            )
            .repair("use the selected machine and measured swatch values, or qualify the changed process independently"));
        }
    }
    if let Some(thickness) = doc.gauge.thickness_mm
        && thickness != qualification.thickness_mm
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "production knit thickness disagrees with the selected swatch qualification",
        )
        .repair(
            "retain the measured swatch thickness or leave unprovided document thickness unknown",
        ));
    }
    if let Some(stitch) = doc
        .stitches
        .iter()
        .find(|stitch| stitch.cam_stitch_setting.setting != qualification.cam_stitch_setting)
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            format!(
                "stitch {} uses cam setting {}, but its swatch was qualified at {}",
                stitch.id,
                stitch.cam_stitch_setting.setting,
                qualification.cam_stitch_setting,
            ),
        )
        .repair("use the qualified stitch-cam setting throughout this document, or qualify the other settings independently"));
    }
    if let Some(stitch) = doc
        .stitches
        .iter()
        .find(|stitch| stitch.cam_stitch_setting.machine_family != profile.id)
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            format!(
                "stitch {} declares machine family '{}', but the selected machine is '{}'",
                stitch.id, stitch.cam_stitch_setting.machine_family, profile.id,
            ),
        )
        .repair("use stitch-cam settings from the selected machine family"));
    }
    Ok(())
}

fn validate_short_row_turns(doc: &KnitDoc) -> Result<(), Refusal> {
    if doc.short_row_turns.is_empty() {
        return Ok(());
    }
    if doc.passes.is_empty() {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "short rows require explicit ordered passes and real turnaround stitches",
        )
        .repair(
            "provide a tuck on a held loop at each anchored turn, then knit it off on rejoining",
        ));
    }
    let nodes: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
    let mut seen = BTreeSet::new();
    for turn in &doc.short_row_turns {
        if !seen.insert((turn.course, turn.turn_wale)) {
            return Err(Refusal::new(
                RefusalCode::InvalidDocument,
                "duplicate short-row turn",
            ));
        }
        let candidates: Vec<_> = doc
            .passes
            .iter()
            .enumerate()
            .filter(|(_, pass)| {
                let last = nodes[pass.stitch_ids.last().expect("validated nonempty pass")];
                last.course == turn.course && last.wale == turn.turn_wale
            })
            .collect();
        let [(index, pass)] = candidates.as_slice() else {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "short-row turn must identify exactly one pass endpoint",
            ));
        };
        let last = nodes[pass.stitch_ids.last().expect("validated nonempty pass")];
        let next = doc
            .passes
            .iter()
            .skip(*index + 1)
            .find(|next| nodes[&next.stitch_ids[0]].carrier_ids == last.carrier_ids)
            .ok_or_else(|| {
                topology_refusal(last, "short-row yarn never returns from its declared turn")
            })?;
        let first = nodes[&next.stitch_ids[0]];
        let returns_inside = match next.direction {
            CourseDir::Plus => first.wale > last.wale,
            CourseDir::Minus => first.wale < last.wale,
        };
        if turn.dir_after != pass.direction.reversed()
            || next.direction != turn.dir_after
            || !returns_inside
            || first.bed != last.bed
            || (turn.anchored && (last.kind != LoopKind::Tuck || last.parents.is_empty()))
        {
            return Err(topology_refusal(
                last,
                "short-row anchor and return direction disagree with the actual yarn-forming passes",
            ));
        }
    }
    Ok(())
}

/// Compiles a [`KnitDoc`] into a verified [`KnitoutProgram`] and sealed [`KnitMachineCert`].
///
/// # Errors
/// Fails closed if qualification is required and missing/mismatched, if target bed width is exceeded,
/// or if any of the 7 V-bed VM safety/child-safety checks fail.
pub fn compile_knit_doc(
    doc: &KnitDoc,
    profile: &MachineProfile,
    qualification: Option<&KnitSwatchQualification>,
    expected_material_sha256: Option<&str>,
    drape_receipt_sha256: Option<String>,
) -> Result<CompiledKnitBundle, Refusal> {
    doc.validate()?;
    profile.validate()?;
    let machine_sha256 = profile.canonical_sha256()?;

    if profile.needle_count > i32::MAX as u32 {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "machine bed exceeds the signed needle-address range",
        ));
    }
    let production = doc.wearer_age_class != WearerAgeClass::CalibrationSwatchOnly;
    if let Some(retained) = doc.metadata.get("material_sha256")
        && expected_material_sha256 != Some(retained.as_str())
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "the selected material digest disagrees with the knit document's retained material identity",
        )
        .repair("select the original material or draft a new document with the replacement qualification"));
    }
    let qual_sha = if let Some(q) = qualification {
        let material = if production {
            expected_material_sha256
                .filter(|value| !value.trim().is_empty())
                .ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::UnqualifiedProcess,
                        "production qualification requires the independently selected material digest",
                    )
                    .repair("supply the exact active material digest; do not copy an unrelated swatch identity")
                })?
        } else {
            expected_material_sha256.unwrap_or(&q.material_sha256)
        };
        q.validate_for_production(material, &machine_sha256)?;
        if let Some(retained_lot) = doc.metadata.get("yarn_lot_id")
            && retained_lot != &q.yarn_lot_id
        {
            return Err(Refusal::new(
                RefusalCode::VerificationMismatch,
                "the knit document's retained yarn lot disagrees with the supplied qualification",
            ));
        }
        if production {
            validate_qualified_gauge(doc, profile, q)?;
        }
        Some(q.canonical_sha256()?)
    } else if production && profile.requires_calibration_swatch {
        return Err(Refusal::new(
            RefusalCode::UnqualifiedProcess,
            format!(
                "production knit compilation for machine '{}' requires a washed KnitSwatchQualification",
                profile.id
            ),
        )
        .repair("measure a washed calibration swatch and provide its qualification and exact active material digest"));
    } else {
        None
    };

    if let Some(retained) = doc.metadata.get("qualification_sha256")
        && qual_sha.as_ref() != Some(retained)
    {
        return Err(Refusal::new(
            RefusalCode::VerificationMismatch,
            "the knit document was drafted with a different swatch qualification",
        )
        .repair("select the original qualification, or draft again from the changed swatch"));
    }

    validate_short_row_turns(doc)?;
    let mut cables_by_course: BTreeMap<u32, Vec<&CableGroup>> = BTreeMap::new();
    let mut cable_targets = BTreeSet::new();
    for cable in &doc.cable_groups {
        cables_by_course
            .entry(cable.course)
            .or_default()
            .push(cable);
        for &wale in cable.left_wales.iter().chain(&cable.right_wales) {
            cable_targets.insert((cable.course, Bed::Front, wale));
        }
    }
    for node in &doc.stitches {
        if (node.kind == LoopKind::Cable)
            != cable_targets.remove(&(node.course, node.bed, node.wale))
        {
            return Err(topology_refusal(
                node,
                "every cable stitch must match exactly one declared cable target",
            ));
        }
        let setting = node.cam_stitch_setting.setting;
        let tenths = setting * 10.0;
        if !tenths.is_finite()
            || tenths < f64::from(i32::MIN)
            || tenths > f64::from(i32::MAX)
            || setting != tenths.round() / 10.0
        {
            return Err(topology_refusal(
                node,
                "cam setting cannot be represented exactly in the Knitout AST's integer tenths",
            ));
        }
        if node.bed.is_slider()
            || !matches!(
                node.kind,
                LoopKind::CastOn
                    | LoopKind::Tuck
                    | LoopKind::Slip
                    | LoopKind::Knit
                    | LoopKind::Purl
                    | LoopKind::Cable
                    | LoopKind::Split
                    | LoopKind::Increase
                    | LoopKind::Decrease
                    | LoopKind::BindOff
            )
        {
            return Err(topology_refusal(
                node,
                "this loop operation has no supported parent-preserving lowering",
            ));
        }
        for carrier in &node.carrier_ids {
            if !profile.carrier_ids.contains(carrier) {
                return Err(Refusal::new(
                    RefusalCode::MachineStateInfeasible,
                    format!(
                        "stitch {} uses carrier '{}' unavailable on machine '{}'",
                        node.id,
                        carrier.as_str(),
                        profile.id
                    ),
                )
                .repair("map stitch carriers to MachineProfile.carrier_ids"));
            }
        }
    }

    if !cable_targets.is_empty() {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "a declared cable crossing has no matching front-bed stitch",
        ));
    }

    // Group stitches deterministically by course
    let mut by_course: BTreeMap<u32, Vec<&StitchNode>> = BTreeMap::new();
    let mut min_wale = i32::MAX;
    let mut max_wale = i32::MIN;
    let mut used_carriers: BTreeSet<CarrierId> = BTreeSet::new();
    let mut last_carrier_course = BTreeMap::new();
    let mut referenced_parents: BTreeSet<u32> = BTreeSet::new();
    for st in &doc.stitches {
        by_course.entry(st.course).or_default().push(st);
        min_wale = min_wale.min(st.wale);
        max_wale = max_wale.max(st.wale);
        if let Some(destination) = st.split_to {
            min_wale = min_wale.min(destination.wale);
            max_wale = max_wale.max(destination.wale);
        }
        for parent in &st.parents {
            referenced_parents.insert(parent.stitch_id);
        }
        if st.kind != LoopKind::Slip {
            for c in &st.carrier_ids {
                used_carriers.insert(c.clone());
                last_carrier_course
                    .entry(c.clone())
                    .and_modify(|last: &mut u32| {
                        *last = (*last).max(st.course);
                    })
                    .or_insert(st.course);
            }
        }
    }
    if used_carriers.is_empty() {
        used_carriers.insert(profile.carrier_ids[0].clone());
    }
    let carriers_vec: Vec<CarrierId> = used_carriers.into_iter().collect();
    let mut explicit_schedule: BTreeMap<u32, Vec<(CourseDir, &StitchNode)>> = BTreeMap::new();
    if !doc.passes.is_empty() {
        let nodes: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
        for pass in &doc.passes {
            for id in &pass.stitch_ids {
                let node = nodes[id];
                explicit_schedule
                    .entry(node.course)
                    .or_default()
                    .push((pass.direction, node));
            }
        }
    }

    // Center pattern on the machine bed (`0..needle_count`) without i32 subtraction overflow
    let span_i64 = i64::from(max_wale) - i64::from(min_wale) + 1;
    if span_i64 > i64::from(profile.needle_count) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            format!(
                "pattern requires {span_i64} needles but machine '{}' has only {}",
                profile.id, profile.needle_count
            ),
        ));
    }
    let span_needles = span_i64 as u32;
    let bed_offset_i64 = i64::from((profile.needle_count - span_needles) / 2) - i64::from(min_wale);
    let map_needle = |bed: Bed, wale: i32| -> Needle {
        Needle::new(bed, (i64::from(wale) + bed_offset_i64) as i32)
    };

    let mut ops: Vec<KnitoutOp> = Vec::new();
    ops.push(KnitoutOp::Comment {
        text: format!("FrankenTextiles ftx-knit/1 -> Knitout v2 ({})", doc.name),
    });

    if profile.min_carrier_spacing > 0 {
        ops.push(KnitoutOp::CarrierSpacing {
            needles: profile.min_carrier_spacing,
        });
    }
    if doc.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
        if profile.automated_carriage_control {
            ops.push(KnitoutOp::SpeedNumber { speed: 150 });
        }
        ops.push(KnitoutOp::Comment {
            text: format!(
                "CalibrationSwatchOnly safety caps: speed <= {:.0}%, takedown <= {:.0}%",
                CalibrationSwatchCaps::MAX_SPEED_FRACTION * 100.0,
                CalibrationSwatchCaps::MAX_TAKEDOWN_FRACTION * 100.0
            ),
        });
    }

    let last_course = *by_course
        .last_key_value()
        .expect("validated nonempty document")
        .0;
    let divided_hem = DividedHemSchedule::read(doc)?;
    let shoulders = ShoulderSchedule::read(doc)?;
    if let Some(schedule) = &shoulders
        && !schedule.finish_held_at_split
    {
        let held_courses = last_course.saturating_sub(schedule.start).saturating_add(1);
        if held_courses > profile.max_roller_imbalance_courses {
            return Err(Refusal::new(
                RefusalCode::MaterialProcessHazard,
                format!("neckline roller imbalance spans {held_courses} source courses, exceeding the machine holding cap {}", profile.max_roller_imbalance_courses),
            ).repair("reduce the held neckline depth or use a separately verified manual holding/finishing workflow"));
        }
    }
    let mut compiler = LoopCompiler {
        profile,
        live: BTreeMap::new(),
        bridge_racks: BTreeSet::new(),
        current_rack: 0,
        ops,
    };
    let mut flat_dir = CourseDir::Plus;
    let mut last_cam_int: Option<i32> = None;
    let mut active_carriers = BTreeSet::new();
    let mut active_carrier_yarn: BTreeMap<CarrierId, String> = BTreeMap::new();
    let mut hooked_since: BTreeMap<CarrierId, _> = BTreeMap::new();
    let mut next_carrier_direction = BTreeMap::new();
    let mut last_pass_dir = None;
    let mut previous_layout: Option<bool> = None;
    let source_nodes: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
    type InfantPass<'a> = (&'a StitchNode, CourseDir, BTreeSet<(Needle, u32)>);
    let mut last_infant_pass: BTreeMap<Vec<CarrierId>, InfantPass<'_>> = BTreeMap::new();
    let mut last_formed_id: BTreeMap<Needle, u32> = BTreeMap::new();
    let mut retained_final_slip_parents: BTreeSet<u32> = BTreeSet::new();
    let mut finished_shoulder_carriers = BTreeSet::new();
    for (&course_idx, nodes) in &by_course {
        // Each source course pays its own 100-unit Kniterate roller advance; intra-pass
        // suppression must never leak across course boundaries when consecutive courses share
        // direction and carrier (for example explicit single-direction schedules).
        let mut last_forming_segment: Option<(CourseDir, Vec<CarrierId>, u8, i32, bool)> = None;
        let explicit = explicit_schedule.get(&course_idx);
        let mut addresses = BTreeSet::new();
        let mut wales = BTreeSet::new();
        for node in nodes {
            if !addresses.insert((node.bed, node.wale)) {
                return Err(topology_refusal(
                    node,
                    "duplicate needle address in one course",
                ));
            }
            wales.insert(node.wale);
        }
        let circular = explicit.is_none() && nodes.len() > wales.len();
        if circular && nodes.len() != 2 * wales.len() {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                format!("course {course_idx} mixes partial tubes and flat rows"),
            )
            .repair("supply complete paired front/back courses or separate flat panels"));
        }
        if explicit.is_none() && previous_layout.is_some_and(|previous| previous != circular) {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "tube-to-panel joins and splits require an explicit supported schedule",
            )
            .repair("compile a complete tube or flat panel as one document"));
        }
        if explicit.is_none() {
            previous_layout = Some(circular);
        }

        let mut sorted: Vec<&StitchNode> = nodes.clone();
        let shoulder = shoulders
            .as_ref()
            .filter(|schedule| course_idx >= schedule.start);
        let hem_prefix = divided_hem
            .as_ref()
            .filter(|schedule| course_idx < schedule.join);
        let mut directions = BTreeMap::new();
        if let Some(schedule) = divided_hem
            .as_ref()
            .filter(|schedule| course_idx == schedule.join)
            && next_carrier_direction.get(&schedule.joining) != Some(&flat_dir)
        {
            return Err(topology_refusal(
                nodes[0],
                "the joining hem carrier must begin at its existing outside edge",
            ));
        }
        if let Some(schedule) = shoulder
            && course_idx == schedule.start
        {
            let held: BTreeSet<_> = compiler
                .live
                .iter()
                .filter(|(needle, _)| {
                    needle.bed == Bed::Front
                        && schedule.gaps.iter().any(|&(first, last)| {
                            needle.index >= map_needle(Bed::Front, first).index
                                && needle.index <= map_needle(Bed::Front, last).index
                        })
                })
                .flat_map(|(_, stack)| stack.iter().copied())
                .collect();
            if held != schedule.held {
                return Err(topology_refusal(
                    nodes[0],
                    "declared held neckline identities do not match the live center hooks",
                ));
            }
            if schedule.finish_held_at_split {
                let needles: Vec<_> = compiler
                    .live
                    .iter()
                    .filter(|(_, stack)| {
                        !stack.is_empty() && stack.iter().all(|id| schedule.held.contains(id))
                    })
                    .map(|(needle, _)| *needle)
                    .collect();
                compiler.reset_rack();
                compiler.ops.push(KnitoutOp::Pause {
                    note: Some(format!(
                        "Manually secure and bind off all {} gap loops (stitch IDs {:?}) before working the separate branches; only then continue to release their hooks.",
                        schedule.held.len(), schedule.held
                    )),
                });
                for needle in needles {
                    if profile.backend_kind == super::profile::MachineBackendKind::KniterateKc {
                        compiler
                            .ops
                            .push(KnitoutOp::AddRollerAdvance { units: -100 });
                    }
                    compiler.ops.push(KnitoutOp::Drop { needle });
                    compiler.live.remove(&needle);
                }
            }
        }
        if let Some(schedule) = explicit {
            sorted.clear();
            for &(direction, node) in schedule {
                directions.insert(node.id, direction);
                sorted.push(node);
            }
        } else if let Some(schedule) = hem_prefix {
            let mut sections = Vec::with_capacity(2);
            for carrier in &schedule.carriers {
                let dir = next_carrier_direction
                    .get(carrier)
                    .copied()
                    .unwrap_or_else(|| schedule.initial_direction(carrier));
                let mut section: Vec<_> = nodes
                    .iter()
                    .copied()
                    .filter(|node| node.carrier_ids.as_slice() == std::slice::from_ref(carrier))
                    .collect();
                section.sort_by_key(|node| node.wale);
                if dir == CourseDir::Minus {
                    section.reverse();
                }
                sections.push((dir, section));
            }
            sorted.clear();
            let mut previous = last_pass_dir;
            while !sections.is_empty() {
                let next = sections
                    .iter()
                    .position(|(dir, _)| previous != Some(*dir))
                    .unwrap_or(0);
                let (dir, section) = sections.remove(next);
                for node in section {
                    directions.insert(node.id, dir);
                    sorted.push(node);
                }
                previous = Some(dir);
            }
        } else if let Some(schedule) = shoulder {
            if circular {
                return Err(topology_refusal(
                    nodes[0],
                    "held-center shoulders require a flat front-bed panel",
                ));
            }
            let mut sections = Vec::new();
            for branch in &schedule.branches {
                let (carrier, initial) = (&branch.carrier, branch.initial);
                let dir = next_carrier_direction
                    .get(carrier)
                    .copied()
                    .unwrap_or(initial);
                if course_idx == schedule.start && dir != initial {
                    return Err(topology_refusal(
                        nodes[0],
                        "the shoulder carrier must begin at its existing outer edge",
                    ));
                }
                let mut section: Vec<_> = nodes
                    .iter()
                    .copied()
                    .filter(|node| node.carrier_ids.as_slice() == std::slice::from_ref(carrier))
                    .collect();
                if section.is_empty() && finished_shoulder_carriers.contains(carrier) {
                    continue;
                }
                section.sort_by_key(|node| node.wale);
                if section.is_empty()
                    || finished_shoulder_carriers.contains(carrier)
                    || section
                        .windows(2)
                        .any(|pair| i64::from(pair[1].wale) - i64::from(pair[0].wale) != 1)
                {
                    return Err(topology_refusal(
                        nodes[0],
                        "each shoulder needs one contiguous pass with its own carrier",
                    ));
                }
                if dir == CourseDir::Minus {
                    section.reverse();
                }
                sections.push((dir, section));
            }
            // Alternate branch directions wherever possible. For the legacy two shoulders this retains the
            // previous pass order, so the VM still counts both passes when aging their held center loops.
            sorted.clear();
            let mut previous = last_pass_dir;
            while !sections.is_empty() {
                let next = sections
                    .iter()
                    .position(|(dir, _)| previous != Some(*dir))
                    .unwrap_or(0);
                let (dir, section) = sections.remove(next);
                for node in section {
                    directions.insert(node.id, dir);
                    sorted.push(node);
                }
                previous = Some(dir);
            }
        } else if circular {
            sorted.sort_by(|a, b| {
                a.bed.cmp(&b.bed).then_with(|| {
                    if a.bed == Bed::Front {
                        a.wale.cmp(&b.wale)
                    } else {
                        b.wale.cmp(&a.wale)
                    }
                })
            });
        } else {
            sorted.sort_by(|a, b| match flat_dir {
                CourseDir::Plus => a.wale.cmp(&b.wale),
                CourseDir::Minus => b.wale.cmp(&a.wale),
            });
        }

        let binding_off = sorted.iter().any(|node| node.kind == LoopKind::BindOff);
        let bind_off_carriers: BTreeSet<_> = sorted
            .iter()
            .filter(|node| node.kind == LoopKind::BindOff)
            .flat_map(|node| node.carrier_ids.iter().cloned())
            .collect();
        if binding_off
            && (by_course.last_key_value().map(|(course, _)| *course) != Some(course_idx)
                || sorted.iter().any(|node| node.kind != LoopKind::BindOff))
            && (shoulder.is_none()
                || bind_off_carriers.iter().any(|carrier| {
                    last_carrier_course.get(carrier) != Some(&course_idx)
                        || sorted.iter().any(|node| {
                            node.carrier_ids.contains(carrier) && node.kind != LoopKind::BindOff
                        })
                }))
        {
            return Err(Refusal::new(
                RefusalCode::MachineStateInfeasible,
                "bind-off must form one complete final course or finish every stitch of a terminal shoulder carrier",
            )
            .repair(
                "finish shaping before the chain and do not reuse a shoulder carrier after binding it off",
            ));
        }

        let mut course_carrier_yarn: BTreeMap<CarrierId, String> = BTreeMap::new();
        for node in &sorted {
            if node.kind == LoopKind::Slip {
                continue;
            }
            for carrier in &node.carrier_ids {
                if let Some(prev) = course_carrier_yarn.get(carrier) {
                    if prev != &node.yarn_id {
                        return Err(Refusal::new(
                            RefusalCode::MachineStateInfeasible,
                            format!(
                                "course {course_idx}: carrier '{}' mixes yarns '{}' and '{}' in one course",
                                carrier.as_str(),
                                prev,
                                node.yarn_id
                            ),
                        )
                        .repair("assign one yarn per carrier per course"));
                    }
                } else {
                    course_carrier_yarn.insert(carrier.clone(), node.yarn_id.clone());
                }
            }
        }
        for (carrier, next_yarn) in &course_carrier_yarn {
            if let Some(prev_yarn) = active_carrier_yarn.get(carrier).cloned()
                && prev_yarn != *next_yarn
            {
                if profile.automated_carriage_control {
                    return Err(Refusal::new(
                        RefusalCode::MachineStateInfeasible,
                        format!(
                            "course {course_idx}: automated machine '{}' cannot swap yarn on carrier '{}' from '{}' to '{}' without an explicit yarn-change unit",
                            profile.id,
                            carrier.as_str(),
                            prev_yarn,
                            next_yarn
                        ),
                    )
                    .repair("assign an unused carrier to the second yarn"));
                }
                compiler.reset_rack();
                if active_carriers.remove(carrier) {
                    if hooked_since.remove(carrier).is_some() {
                        compiler.ops.push(KnitoutOp::ReleaseHook {
                            carriers: vec![carrier.clone()],
                        });
                    }
                    compiler.ops.push(if profile.has_yarn_inserting_hooks {
                        KnitoutOp::OutHook {
                            carriers: vec![carrier.clone()],
                        }
                    } else {
                        KnitoutOp::Out {
                            carriers: vec![carrier.clone()],
                        }
                    });
                }
                active_carrier_yarn.remove(carrier);
                next_carrier_direction.remove(carrier);
                compiler.ops.push(KnitoutOp::Pause {
                    note: Some(format!(
                        "Manual yarn change on carrier {}: unthread '{}' and thread '{}' before continuing.",
                        carrier.as_str(),
                        prev_yarn,
                        next_yarn
                    )),
                });
                last_forming_segment = None;
            }
        }

        if let Some(cables) = cables_by_course.get(&course_idx) {
            for cable in cables {
                compiler.cable(cable, nodes, &map_needle)?;
            }
        }
        if binding_off {
            let knitting: Vec<_> = sorted
                .iter()
                .copied()
                .filter(|node| node.kind != LoopKind::BindOff)
                .collect();
            compiler.prepare_course(&knitting, &map_needle)?;
        } else {
            compiler.prepare_course(&sorted, &map_needle)?;
        }

        let mut shoulder_bind_chains = BTreeMap::new();
        for (position, node) in sorted.iter().copied().enumerate() {
            if node.kind == LoopKind::BindOff {
                let mut parents = node.parents.clone();
                parents.sort_by_key(|parent| parent.stack_pos);
                let preceding = if shoulder.is_some() || explicit.is_some() {
                    shoulder_bind_chains.insert(node.carrier_ids[0].clone(), node.id)
                } else {
                    position.checked_sub(1).map(|index| sorted[index].id)
                };
                let expected_count = if preceding.is_none() { 1 } else { 2 };
                if parents.len() != expected_count
                    || (preceding.is_some()
                        && parents.last().map(|parent| parent.stitch_id) != preceding)
                {
                    return Err(topology_refusal(
                        node,
                        "bind-off must consume its own old loop, then the preceding same-course bind-off loop",
                    ));
                }
            }
            let dir = if let Some(dir) = directions.get(&node.id) {
                *dir
            } else if circular {
                if node.bed == Bed::Front {
                    CourseDir::Plus
                } else {
                    CourseDir::Minus
                }
            } else {
                flat_dir
            };
            let needle = map_needle(node.bed, node.wale);
            if node.kind == LoopKind::Slip {
                compiler.gather(node, needle)?;
                compiler.reset_rack();
                if referenced_parents.contains(&node.id) {
                    if node.parents.len() != 1 {
                        return Err(topology_refusal(
                            node,
                            "a referenced slip ID must name one physical loop; retain the separate parent identities of a held stack",
                        ));
                    }
                    compiler.live.insert(needle, vec![node.id]);
                } else if course_idx == last_course {
                    for parent in &node.parents {
                        retained_final_slip_parents.insert(parent.stitch_id);
                    }
                }
                continue;
            }
            if doc.wearer_age_class.is_infant()
                && let Some((previous, previous_dir, held_needles)) =
                    last_infant_pass.get(&node.carrier_ids)
                && *previous_dir != dir
                && previous.bed == node.bed
                && (previous.kind != LoopKind::Tuck || previous.parents.is_empty())
                && held_needles.iter().any(|&(held_needle, formed_id)| {
                    held_needle != needle
                        && last_formed_id.get(&held_needle) == Some(&formed_id)
                        && compiler.live.contains_key(&held_needle)
                })
            {
                return Err(Refusal::new(
                    RefusalCode::MaterialProcessHazard,
                    format!("infant short-row return after stitch {} leaves live interior loops without a real tuck anchor", previous.id),
                ).repair("tuck into a held loop before reversing, then knit the old loop and anchor off together"));
            }
            for carrier in &node.carrier_ids {
                if active_carriers.insert(carrier.clone()) {
                    if profile.has_yarn_inserting_hooks {
                        // A V-bed machine has one physical yarn-inserting hook: release any
                        // previously held carrier before inserting a new carrier on the hook.
                        let held_others: Vec<_> = hooked_since.keys().cloned().collect();
                        for prev in held_others {
                            compiler.ops.push(KnitoutOp::ReleaseHook {
                                carriers: vec![prev.clone()],
                            });
                            hooked_since.remove(&prev);
                        }
                        hooked_since.insert(carrier.clone(), course_idx);
                        compiler.ops.push(KnitoutOp::InHook {
                            carriers: vec![carrier.clone()],
                        });
                    } else {
                        compiler.ops.push(KnitoutOp::In {
                            carriers: vec![carrier.clone()],
                        });
                    }
                    active_carrier_yarn.insert(carrier.clone(), node.yarn_id.clone());
                }
                next_carrier_direction.insert(carrier.clone(), dir.reversed());
            }
            let ops_before_gather = compiler.ops.len();
            compiler.gather(node, needle)?;
            compiler.reset_rack();
            let gathered_ops = compiler.ops.len() > ops_before_gather;
            let cam_int = (node.cam_stitch_setting.setting * 10.0).round() as i32;
            if last_cam_int != Some(cam_int) {
                compiler.ops.push(KnitoutOp::Stitch {
                    leading: cam_int,
                    trailing: cam_int,
                });
                last_cam_int = Some(cam_int);
            }
            let is_tuck = matches!(node.kind, LoopKind::CastOn | LoopKind::Tuck);
            let is_split = node.split_to.is_some();
            if is_split {
                // Kniterate splits already default to 0 roller advance; never emit -100 before a
                // split. If this logical pass already paid its 100-unit advance, mark the segment
                // broken so any subsequent knit/tuck in the same pass emits -100 instead.
                if let Some((previous_dir, carriers, _, _, broken)) = &mut last_forming_segment
                    && *previous_dir == dir
                    && carriers == &node.carrier_ids
                {
                    *broken = true;
                } else {
                    last_forming_segment = None;
                }
            } else {
                let operation_kind = u8::from(is_tuck);
                if profile.backend_kind == super::profile::MachineBackendKind::KniterateKc
                    && last_forming_segment.as_ref().is_some_and(
                        |(previous_dir, carriers, previous_kind, cam, broken)| {
                            *previous_dir == dir
                                && carriers == &node.carrier_ids
                                && (*previous_kind != operation_kind
                                    || *cam != cam_int
                                    || *broken
                                    || gathered_ops
                                    || node.kind == LoopKind::BindOff)
                        },
                    )
                {
                    // Kniterate's default is 100 roller units per physical knit/tuck segment.
                    // Extra knit/tuck or transferred bind-off segments in this logical pass must
                    // not repeatedly pull held fabric down.
                    compiler
                        .ops
                        .push(KnitoutOp::AddRollerAdvance { units: -100 });
                }
                last_forming_segment = Some((
                    dir,
                    node.carrier_ids.clone(),
                    operation_kind,
                    cam_int,
                    false,
                ));
            }
            if let Some(destination) = node.split_to {
                let dst = map_needle(destination.bed, destination.wale);
                let retained_formed = last_formed_id.get(&needle).copied();
                compiler.split(node, needle, dst, dir)?;
                if let Some(prev_formed) = retained_formed {
                    last_formed_id.insert(dst, prev_formed);
                }
                last_formed_id.insert(needle, node.id);
            } else {
                compiler.ops.push(if is_tuck {
                    KnitoutOp::Tuck {
                        dir,
                        needle,
                        carriers: node.carrier_ids.clone(),
                    }
                } else {
                    KnitoutOp::Knit {
                        dir,
                        needle,
                        carriers: node.carrier_ids.clone(),
                    }
                });
                if node.kind == LoopKind::Tuck {
                    compiler.live.entry(needle).or_default().push(node.id);
                } else {
                    compiler.live.insert(needle, vec![node.id]);
                }
                last_formed_id.insert(needle, node.id);
            }
            if !compiler.live_bed_counts().contains(&0) {
                compiler.bridge_racks.insert(0);
            }
            if doc.wearer_age_class.is_infant() {
                let held_needles = compiler
                    .live
                    .iter()
                    .filter_map(|(&address, stack)| {
                        if address.bed != needle.bed {
                            return None;
                        }
                        if hem_prefix.is_some()
                            && !stack
                                .iter()
                                .any(|id| source_nodes[id].carrier_ids == node.carrier_ids)
                        {
                            // The checked lower stretches are independent until the joining course.
                            // A complete pass on one is not a short-row turn inside the other.
                            return None;
                        }
                        if let Some(schedule) = shoulder {
                            let branch = schedule
                                .branches
                                .iter()
                                .find(|branch| branch.contains(node.wale))
                                .expect("validated branch node");
                            if branch.first_wale.is_some_and(|first| {
                                address.index < map_needle(Bed::Front, first).index
                            }) || branch.last_wale.is_some_and(|last| {
                                address.index > map_needle(Bed::Front, last).index
                            }) {
                                return None;
                            }
                        }
                        let beyond = match dir {
                            CourseDir::Plus => address.index > needle.index,
                            CourseDir::Minus => address.index < needle.index,
                        };
                        if !beyond {
                            return None;
                        }
                        let has_older = stack.iter().any(|id| {
                            source_nodes[id].course < node.course
                                && !shoulders
                                    .as_ref()
                                    .is_some_and(|schedule| schedule.held.contains(id))
                        });
                        if has_older {
                            last_formed_id
                                .get(&address)
                                .copied()
                                .map(|formed_id| (address, formed_id))
                        } else {
                            None
                        }
                    })
                    .collect();
                last_infant_pass.insert(node.carrier_ids.clone(), (node, dir, held_needles));
            }
            last_pass_dir = Some(dir);
        }

        if course_idx != last_course && binding_off {
            let schedule = shoulder.expect("early bind-off requires a shoulder schedule");
            for carrier in &bind_off_carriers {
                let terminal = shoulder_bind_chains[carrier];
                let branch = schedule
                    .branches
                    .iter()
                    .find(|branch| &branch.carrier == carrier)
                    .expect("validated branch carrier");
                let remaining: Vec<_> = compiler
                    .live
                    .iter()
                    .filter(|(_, stack)| {
                        stack
                            .iter()
                            .any(|id| branch.contains(source_nodes[id].wale))
                    })
                    .collect();
                let [(needle, stack)] = remaining.as_slice() else {
                    return Err(topology_refusal(
                        nodes[0],
                        "early shoulder bind-off strands unconsumed branch loops",
                    ));
                };
                if stack.as_slice() != [terminal] {
                    return Err(topology_refusal(
                        nodes[0],
                        "early shoulder bind-off must leave only its final chain loop",
                    ));
                }
                let needle = **needle;
                compiler.reset_rack();
                compiler.finish_bind_off(needle);
                finished_shoulder_carriers.insert(carrier.clone());
            }
        } else if course_idx != last_course
            && profile.backend_kind == super::profile::MachineBackendKind::BrotherAyab
            && !profile.automated_carriage_control
            && let Some(schedule) = shoulder
            && schedule.finish_held_at_split
            && course_idx >= schedule.start
        {
            for branch in &schedule.branches {
                if finished_shoulder_carriers.contains(&branch.carrier)
                    || last_carrier_course.get(&branch.carrier) != Some(&course_idx)
                {
                    continue;
                }
                let mut branch_needles: Vec<Needle> = compiler
                    .live
                    .iter()
                    .filter(|(_, stack)| {
                        stack
                            .iter()
                            .any(|id| branch.contains(source_nodes[id].wale))
                    })
                    .map(|(needle, _)| *needle)
                    .collect();
                branch_needles.sort_by_key(|needle| (needle.bed, needle.index));
                if branch_needles.is_empty() {
                    continue;
                }
                for needle in &branch_needles {
                    let stack = &compiler.live[needle];
                    if stack.len() != 1 || source_nodes[&stack[0]].course != course_idx {
                        return Err(topology_refusal(
                            nodes[0],
                            "early manual shoulder bind-off strands unconsumed loops from an earlier course",
                        ));
                    }
                }
                compiler.reset_rack();
                let hook_list = branch_needles
                    .iter()
                    .map(|needle| needle.knitout_token())
                    .collect::<Vec<_>>()
                    .join(", ");
                compiler.ops.push(KnitoutOp::Pause {
                    note: Some(format!(
                        "Manually secure and bind off early-finished shoulder on hooks [{hook_list}] (carrier {}) before releasing them to A-position.",
                        branch.carrier.as_str()
                    )),
                });
                for needle in branch_needles {
                    compiler.ops.push(KnitoutOp::Drop { needle });
                    compiler.live.remove(&needle);
                }
                finished_shoulder_carriers.insert(branch.carrier.clone());
            }
        }

        let ready_hooks: Vec<_> = hooked_since
            .iter()
            .filter(|(_, start)| **start < course_idx)
            .map(|(carrier, _)| carrier.clone())
            .collect();
        for carrier in ready_hooks {
            compiler.ops.push(KnitoutOp::ReleaseHook {
                carriers: vec![carrier.clone()],
            });
            hooked_since.remove(&carrier);
        }
        if by_course.last_key_value().map(|(last, _)| *last) != Some(course_idx) {
            let retired: Vec<_> = active_carriers
                .iter()
                .filter(|carrier| last_carrier_course.get(*carrier) == Some(&course_idx))
                .cloned()
                .collect();
            for carrier in retired {
                if hooked_since.remove(&carrier).is_some() {
                    compiler.ops.push(KnitoutOp::ReleaseHook {
                        carriers: vec![carrier.clone()],
                    });
                }
                compiler.ops.push(if profile.has_yarn_inserting_hooks {
                    KnitoutOp::OutHook {
                        carriers: vec![carrier.clone()],
                    }
                } else {
                    KnitoutOp::Out {
                        carriers: vec![carrier.clone()],
                    }
                });
                active_carriers.remove(&carrier);
            }
        }
        if !circular {
            flat_dir = flat_dir.reversed();
        }
    }

    for carrier in hooked_since.keys() {
        compiler.ops.push(KnitoutOp::ReleaseHook {
            carriers: vec![carrier.clone()],
        });
    }

    let final_ids: BTreeSet<u32> = by_course
        .last_key_value()
        .into_iter()
        .flat_map(|(_, nodes)| nodes.iter().map(|node| node.id))
        .chain(retained_final_slip_parents.iter().copied())
        .collect();
    compiler.reset_rack();
    if compiler.live.values().flatten().any(|id| {
        !final_ids.contains(id)
            && !shoulders
                .as_ref()
                .is_some_and(|schedule| schedule.held.contains(id))
    }) {
        return Err(Refusal::new(
            RefusalCode::MachineStateInfeasible,
            "the final course strands unconsumed loops from an earlier course",
        )
        .repair(
            "include every removed edge loop in a decrease or explicit bind-off parent chain",
        ));
    }

    // A bind-off chain consumes its predecessor as an explicit same-course parent.
    // Secure its last loop before dropping it; ordinary held loops require a manual
    // bind-off, including calibration swatches whose transfer prohibition is retained.
    let bind_off_ids: BTreeSet<u32> = doc
        .stitches
        .iter()
        .filter(|node| node.kind == LoopKind::BindOff)
        .map(|node| node.id)
        .collect();
    let finished: Vec<Needle> = compiler
        .live
        .iter()
        .filter(|(_, stack)| stack.len() == 1 && bind_off_ids.contains(&stack[0]))
        .map(|(needle, _)| *needle)
        .collect();
    for needle in finished {
        compiler.finish_bind_off(needle);
    }
    let requires_manual_bind_off = !compiler.live.is_empty();
    if requires_manual_bind_off {
        compiler.ops.push(KnitoutOp::Pause {
            note: Some(format!(
                "Manually secure and bind off the {} occupied hooks before removing the fabric; no automatic bind-off was compiled for these loops.",
                compiler.live.len()
            )),
        });
    }
    let mut ops = compiler.ops;

    // Park all carriers cleanly
    if profile.has_yarn_inserting_hooks {
        for c in &active_carriers {
            ops.push(KnitoutOp::OutHook {
                carriers: vec![c.clone()],
            });
        }
    } else {
        for c in &active_carriers {
            ops.push(KnitoutOp::Out {
                carriers: vec![c.clone()],
            });
        }
    }

    // AYAB manual controls include source yarn and gauge that Knitout loop
    // operations cannot encode. Bind those exact inputs into the sealed program.
    // Other backends retain their existing program bytes.
    let mut extra = BTreeMap::new();
    if profile.backend_kind == super::profile::MachineBackendKind::BrotherAyab {
        extra.insert(
            super::ir::KNIT_SOURCE_SHA256_HEADER.to_string(),
            doc.compilation_source_sha256()?,
        );
    }
    let program = KnitoutProgram {
        schema: KNITOUT_SCHEMA.to_string(),
        header: KnitoutHeader {
            machine: profile.id.clone(),
            gauge: format!("{:.1}", profile.gauge_e),
            width: profile.needle_count,
            position: "Center".to_string(),
            carriers: carriers_vec,
            extra,
        },
        ops,
    };

    let ctx = KnitSafetyContext {
        wearer_age_class: doc.wearer_age_class,
        blocked_wale_pitch_mm: doc.gauge.blocked_wale_pitch_mm(),
        source_doc: Some(doc),
        speed_fraction: if doc.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
            Some(CalibrationSwatchCaps::MAX_SPEED_FRACTION)
        } else {
            None
        },
        takedown_fraction: if doc.wearer_age_class == WearerAgeClass::CalibrationSwatchOnly {
            Some(CalibrationSwatchCaps::MAX_TAKEDOWN_FRACTION)
        } else {
            None
        },
    };
    let vm_report = verify_knitout_program(&program, profile, &ctx)?;

    let mut limitations = Vec::new();
    if requires_manual_bind_off {
        limitations.push(
            "Live loops remain on the machine; the final operator pause requires manual bind-off before fabric removal.".to_string(),
        );
    }
    if let Some(schedule) = &shoulders {
        limitations.push(if schedule.finish_held_at_split {
            "The gap loops require manual securing and bind-off at the explicit pause before the separate branches are knitted. This operator-assisted construction is not an automatic gap bind-off or a physical-fit claim.".to_string()
        } else {
            "The center neckline loops remain on hold while separately carried shoulders are knitted and chain-bound off. Finish the held neckline manually; no physical-fit claim is made.".to_string()
        });
    }
    if profile.backend_kind.is_opaque_proprietary() {
        limitations.push(
            "Tier-B proprietary target: emitted Knitout v2 handoff IR only; vendor software must perform machine binary compilation.".to_string(),
        );
    }
    if !profile.automated_carriage_control {
        limitations.push(
            "Manual-carriage machine: operator advances carriage and performs manual rib/shaping transfers per synchronized checklist.".to_string(),
        );
    }

    let cert = KnitMachineCert::seal(
        vm_report.program_sha256.clone(),
        machine_sha256,
        qual_sha,
        drape_receipt_sha256,
        doc.wearer_age_class,
        profile.automated_carriage_control,
        vm_report.checks_passed.clone(),
        limitations,
        FourClaimsVerdict {
            parity_basis: "knitout_v2_vm_verified".to_string(),
            physics_basis: "discrete_vbed_kinematics_and_safety_bounds".to_string(),
            fit_claimed: false,
            performance_basis: "unbenchmarked".to_string(),
        },
    )?;

    Ok(CompiledKnitBundle {
        program,
        vm_report,
        cert,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knit::draft::{ParametricPanelSpec, draft_calibration_swatch, draft_shaped_panel};
    use crate::knit::ir::GaugeSpec;
    use crate::materials::{Evidence, Source};

    #[test]
    fn calibration_swatch_compiles_for_kniterate_without_inhook_and_passes_vm() {
        let prof = MachineProfile::kniterate_7e();
        let doc = draft_calibration_swatch(&prof, "wool-200tex", 30, 12, &[6.0, 8.0]).unwrap();
        let bundle = compile_knit_doc(&doc, &prof, None, None, None).unwrap();
        let text = bundle.program.to_knitout_text().unwrap();
        assert!(text.contains("\nin 1\n"));
        assert!(!text.contains("inhook"));
        assert!(!bundle.cert.hardware_execution_authorized);
        assert!(!bundle.cert.physical_knitting_validated);
        assert_eq!(bundle.vm_report.total_transfers, 0);
        bundle.cert.verify_integrity().unwrap();
    }

    #[test]
    fn shaped_panel_with_transfers_and_child_gates_compiles_and_enforces_drawstring_ban() {
        let prof = MachineProfile::kniterate_7e();
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: prof.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let mut spec = ParametricPanelSpec {
            name: "toddler_panel".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            hem_width_mm: 180.0,
            chest_width_mm: 180.0,
            length_mm: 120.0,
            armhole_depth_mm: 40.0,
            armhole_inset_total_mm: 30.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 4,
            cam_setting: 8.0,
            yarn_id: "merino-180tex".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let doc = draft_shaped_panel(&spec, &gauge, &prof).unwrap();
        // Without qualification -> UnqualifiedProcess!
        let err = compile_knit_doc(&doc, &prof, None, None, None).unwrap_err();
        assert_eq!(err.code, RefusalCode::UnqualifiedProcess);

        let qual = KnitSwatchQualification {
            id: "sw-merino".to_string(),
            material_sha256: "mat-123".to_string(),
            machine_sha256: prof.canonical_sha256().unwrap(),
            yarn_lot_id: "lot-1".to_string(),
            was_washed_and_blocked: true,
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            thickness_mm: 2.0,
            cam_stitch_setting: 8.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: None,
            yarn_intake_drift_eps: Some(0.002),
            yarn_intake_drift_sigma_eta: Some(0.015),
            evidence: Evidence::Measured,
            source: Source {
                reference: "local:sw-merino".to_string(),
                accessed_on: "2026-11-27".to_string(),
                note: "washed swatch".to_string(),
            },
            method: "flat dry 24h".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: false,
        };
        let bundle = compile_knit_doc(&doc, &prof, Some(&qual), Some("mat-123"), None).unwrap();
        assert!(bundle.vm_report.total_transfers > 0);
        bundle.cert.verify_integrity().unwrap();
        let mut bound = doc.clone();
        bound.metadata.insert(
            "qualification_sha256".into(),
            qual.canonical_sha256().unwrap(),
        );
        let replay = compile_knit_doc(&bound, &prof, Some(&qual), Some("mat-123"), None).unwrap();
        assert_eq!(
            replay.cert.qualification_sha256,
            bundle.cert.qualification_sha256
        );
        let mut changed_source = qual.clone();
        changed_source.method.push_str(" revised");
        assert_eq!(
            compile_knit_doc(&bound, &prof, Some(&changed_source), Some("mat-123"), None)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );
        // Legacy drafts without a frozen qualification can still be checked against a new source.
        assert!(
            compile_knit_doc(&doc, &prof, Some(&changed_source), Some("mat-123"), None).is_ok()
        );
        // A swatch belonging to this machine is not evidence for a different sizing gauge,
        // thickness, or cam setting. Every ordinary compiler consumer shares this admission.
        for field in [
            "wales",
            "courses",
            "pitch",
            "thickness",
            "cam",
            "machine_family",
            "washed",
        ] {
            let mut changed = doc.clone();
            match field {
                "wales" => changed.gauge.wales_per_100mm += 1.0,
                "courses" => changed.gauge.courses_per_100mm += 1.0,
                "pitch" => changed.gauge.needle_pitch_mm += 0.1,
                "thickness" => changed.gauge.thickness_mm = Some(3.0),
                "cam" => {
                    // Check a non-first stitch: a matching initial cam does not qualify a
                    // different later setting that the old compiler would silently admit.
                    changed
                        .stitches
                        .last_mut()
                        .unwrap()
                        .cam_stitch_setting
                        .setting += 1.0;
                }
                "machine_family" => {
                    changed
                        .stitches
                        .last_mut()
                        .unwrap()
                        .cam_stitch_setting
                        .machine_family = "different-machine".to_string();
                }
                "washed" => changed.gauge.relaxed_after_wash = false,
                _ => unreachable!(),
            }
            let refusal =
                compile_knit_doc(&changed, &prof, Some(&qual), Some("mat-123"), None).unwrap_err();
            assert_eq!(
                refusal.code,
                if field == "washed" {
                    RefusalCode::UnqualifiedProcess
                } else {
                    RefusalCode::VerificationMismatch
                },
                "changed {field} must not reuse the original swatch qualification",
            );
            assert!(!refusal.repairs.is_empty());
        }
        let mut unknown_thickness = doc.clone();
        unknown_thickness.gauge.thickness_mm = None;
        assert!(
            compile_knit_doc(
                &unknown_thickness,
                &prof,
                Some(&qual),
                Some("mat-123"),
                None
            )
            .is_ok()
        );
        let unchanged = compile_knit_doc(&doc, &prof, Some(&qual), Some("mat-123"), None).unwrap();
        assert_eq!(bundle.cert.cert_sha256, unchanged.cert.cert_sha256);

        // Calibration must remain able to explore several cam settings before a relaxed
        // garment gauge exists; an optional existing qualification does not change its role.
        let stepped = draft_calibration_swatch(&prof, "merino-180tex", 12, 4, &[6.0, 8.0]).unwrap();
        assert!(!stepped.gauge.relaxed_after_wash);
        assert!(compile_knit_doc(&stepped, &prof, Some(&qual), Some("mat-123"), None).is_ok());

        assert_eq!(
            compile_knit_doc(&doc, &prof, Some(&qual), None, None)
                .unwrap_err()
                .code,
            RefusalCode::UnqualifiedProcess
        );

        // Drawstring on child garment MUST fail closed!
        spec.has_hood_or_neck_drawstring = true;
        let bad_doc = draft_shaped_panel(&spec, &gauge, &prof).unwrap();
        let err =
            compile_knit_doc(&bad_doc, &prof, Some(&qual), Some("mat-123"), None).unwrap_err();
        assert_eq!(err.code, RefusalCode::MaterialProcessHazard);
    }

    #[test]
    fn shima_profile_uses_inhook_and_releasehook() {
        let prof = MachineProfile::shima_seiki_12e_handoff();
        let doc = draft_calibration_swatch(&prof, "sportswear-68tex", 24, 10, &[20.0]).unwrap();
        let bundle = compile_knit_doc(&doc, &prof, None, None, None).unwrap();
        let txt = bundle.program.to_knitout_text().unwrap();
        assert!(txt.contains("inhook 1\n"));
        assert!(txt.contains("releasehook 1\n"));
        assert!(txt.contains("outhook 1\n"));
    }

    #[test]
    fn compile_validates_optional_swatch_qual_and_handles_extreme_wale_span() {
        let prof = MachineProfile::kniterate_7e();
        let mut doc = draft_calibration_swatch(&prof, "merino-180tex", 12, 4, &[7.0]).unwrap();
        let bad_qual = KnitSwatchQualification {
            id: "bad".to_string(),
            material_sha256: "mat".to_string(),
            machine_sha256: "wrong-machine-hash".to_string(),
            yarn_lot_id: "lot".to_string(),
            was_washed_and_blocked: true,
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            thickness_mm: 2.0,
            cam_stitch_setting: 7.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: None,
            yarn_intake_drift_eps: None,
            yarn_intake_drift_sigma_eta: None,
            evidence: Evidence::Measured,
            source: Source {
                reference: "local:sw".to_string(),
                accessed_on: "2026-11-27".to_string(),
                note: "sw".to_string(),
            },
            method: "flat dry".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: false,
        };
        assert_eq!(
            compile_knit_doc(&doc, &prof, Some(&bad_qual), None, None)
                .unwrap_err()
                .code,
            RefusalCode::VerificationMismatch
        );

        // Extreme wale indices must return MachineStateInfeasible cleanly, never overflow i32
        doc.stitches[0].wale = i32::MIN + 1;
        doc.stitches[1].wale = i32::MAX - 1;
        assert_eq!(
            compile_knit_doc(&doc, &prof, None, None, None)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
    }

    #[test]
    fn compile_refuses_decrease_exceeding_machine_racking_limit() {
        let mut prof = MachineProfile::kniterate_7e();
        prof.max_racking_quarter_pitches = 0; // double-bed machine with zero racking
        let gauge = GaugeSpec {
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            needle_pitch_mm: prof.needle_pitch_mm,
            yarn_tex: Some(180.0),
            thickness_mm: Some(2.0),
            relaxed_after_wash: true,
        };
        let doc = draft_shaped_panel(
            &ParametricPanelSpec {
                name: "shaped_zero_rack".to_string(),
                wearer_age_class: WearerAgeClass::Adult,
                hem_width_mm: 220.0,
                chest_width_mm: 220.0,
                length_mm: 180.0,
                armhole_depth_mm: 60.0,
                armhole_inset_total_mm: 40.0,
                neck_width_mm: 0.0,
                neck_depth_mm: 0.0,
                rib_hem_courses: 0,
                cam_setting: 8.0,
                yarn_id: "merino-180tex".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            &gauge,
            &prof,
        )
        .unwrap();
        let qual = KnitSwatchQualification {
            id: "sw-zero-rack".to_string(),
            material_sha256: "mat-123".to_string(),
            machine_sha256: prof.canonical_sha256().unwrap(),
            yarn_lot_id: "lot-1".to_string(),
            was_washed_and_blocked: true,
            wales_per_100mm: 24.0,
            courses_per_100mm: 32.0,
            thickness_mm: 2.0,
            cam_stitch_setting: 8.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: None,
            yarn_intake_drift_eps: Some(0.002),
            yarn_intake_drift_sigma_eta: Some(0.015),
            evidence: Evidence::Measured,
            source: Source {
                reference: "local:sw".to_string(),
                accessed_on: "2026-11-27".to_string(),
                note: "washed swatch".to_string(),
            },
            method: "flat dry".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: false,
        };
        let err = compile_knit_doc(&doc, &prof, Some(&qual), Some("mat-123"), None).unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);
        assert!(err.message.contains("racking"));
    }
    fn topology_node(
        id: u32,
        course: u32,
        wale: i32,
        bed: Bed,
        kind: LoopKind,
        parents: &[u32],
    ) -> StitchNode {
        StitchNode {
            id,
            course,
            wale,
            bed,
            kind,
            parents: parents
                .iter()
                .enumerate()
                .map(|(position, parent)| crate::knit::ParentRef {
                    stitch_id: *parent,
                    stack_pos: position as u8,
                })
                .collect(),
            split_to: None,
            carrier_ids: vec![CarrierId("1".to_string())],
            yarn_id: "synthetic".to_string(),
            cam_stitch_setting: crate::knit::CamStitchSetting {
                setting: 4.0,
                machine_family: MachineProfile::hand_knit(4.0).id,
            },
            yarn_length_mm: None,
        }
    }

    fn topology_doc(stitches: Vec<StitchNode>) -> KnitDoc {
        KnitDoc {
            schema: crate::knit::KNIT_SCHEMA.to_string(),
            name: "synthetic loop topology".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            gauge: GaugeSpec {
                wales_per_100mm: 25.0,
                courses_per_100mm: 25.0,
                needle_pitch_mm: 4.0,
                yarn_tex: None,
                thickness_mm: Some(1.0),
                relaxed_after_wash: true,
            },
            stitches,
            short_row_turns: Vec::new(),
            passes: Vec::new(),
            cable_groups: Vec::new(),
            yarn_runs: Vec::new(),
            has_hood_or_neck_drawstring: false,
            metadata: BTreeMap::new(),
        }
    }

    // Independent replay associates each emitted loop-forming operation with a
    // hand-authored expected node order. Transfers must preserve every identity,
    // and each knit must consume exactly the source graph's ordered parents.
    fn replay_parentage(
        doc: &KnitDoc,
        program: &KnitoutProgram,
        order: &[u32],
    ) -> BTreeMap<Needle, Vec<u32>> {
        let nodes: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
        let mut hooks: BTreeMap<Needle, Vec<u32>> = BTreeMap::new();
        let mut formed = 0;
        for op in &program.ops {
            match op {
                KnitoutOp::Tuck { needle, .. } | KnitoutOp::Knit { needle, .. } => {
                    let node = nodes[&order[formed]];
                    let actual = hooks.remove(needle).unwrap_or_default();
                    let mut parents = node.parents.clone();
                    parents.sort_by_key(|parent| parent.stack_pos);
                    let expected: Vec<_> = parents.iter().map(|parent| parent.stitch_id).collect();
                    assert_eq!(actual, expected, "parents of stitch {}", node.id);
                    assert_eq!(
                        matches!(op, KnitoutOp::Tuck { .. }),
                        matches!(node.kind, LoopKind::CastOn | LoopKind::Tuck)
                    );
                    let mut result = if node.kind == LoopKind::Tuck {
                        actual
                    } else {
                        Vec::new()
                    };
                    result.push(node.id);
                    hooks.insert(*needle, result);
                    formed += 1;
                }
                KnitoutOp::Xfer { from, to } => {
                    let mut stack = hooks.remove(from).expect("transfer must move live loops");
                    stack.reverse();
                    hooks.entry(*to).or_default().extend(stack);
                }
                KnitoutOp::Split { from, to, .. } => {
                    let node = nodes[&order[formed]];
                    let mut old = hooks.remove(from).expect("split needs a live parent");
                    assert_eq!(old, vec![node.parents[0].stitch_id]);
                    assert!(matches!(node.kind, LoopKind::Split | LoopKind::Increase));
                    assert!(
                        !hooks.contains_key(to),
                        "split cannot overwrite a live loop"
                    );
                    old.reverse();
                    hooks.insert(*to, old);
                    hooks.insert(*from, vec![node.id]);
                    formed += 1;
                }
                KnitoutOp::Drop { needle } => {
                    assert!(hooks.remove(needle).is_some());
                }
                _ => {}
            }
        }
        assert_eq!(formed, order.len());
        hooks
    }

    fn anchored_short_row_doc() -> KnitDoc {
        use Bed::Front as F;
        use LoopKind::{BindOff, CastOn, Knit, Tuck};
        let mut stitches = Vec::new();
        for wale in 0..6 {
            stitches.push(topology_node(wale, 0, wale as i32, F, CastOn, &[]));
            stitches.push(topology_node(wale + 6, 1, wale as i32, F, Knit, &[wale]));
        }
        stitches.extend([
            topology_node(12, 2, 0, F, Knit, &[6]),
            topology_node(13, 2, 1, F, Knit, &[7]),
            topology_node(14, 2, 2, F, Knit, &[8]),
            topology_node(15, 2, 3, F, Knit, &[9]),
            // This anchor retains loop 10. It does not consume it or replace it.
            topology_node(16, 2, 4, F, Tuck, &[10]),
            topology_node(17, 3, 3, F, Knit, &[15]),
            topology_node(18, 3, 2, F, Knit, &[14]),
            topology_node(19, 3, 1, F, Knit, &[13]),
            topology_node(20, 3, 0, F, Knit, &[12]),
            topology_node(21, 4, 0, F, Knit, &[20]),
            topology_node(22, 4, 1, F, Knit, &[19]),
            topology_node(23, 4, 2, F, Knit, &[18]),
            topology_node(24, 4, 3, F, Knit, &[17]),
            // Rejoining must knit the held loop and its tuck together, in that order.
            topology_node(25, 4, 4, F, Knit, &[10, 16]),
            topology_node(26, 4, 5, F, Knit, &[11]),
            topology_node(27, 5, 5, F, BindOff, &[26]),
            topology_node(28, 5, 4, F, BindOff, &[25, 27]),
            topology_node(29, 5, 3, F, BindOff, &[24, 28]),
            topology_node(30, 5, 2, F, BindOff, &[23, 29]),
            topology_node(31, 5, 1, F, BindOff, &[22, 30]),
            topology_node(32, 5, 0, F, BindOff, &[21, 31]),
        ]);
        let mut doc = topology_doc(stitches);
        doc.passes = [
            (CourseDir::Plus, vec![0, 1, 2, 3, 4, 5]),
            (CourseDir::Minus, vec![11, 10, 9, 8, 7, 6]),
            (CourseDir::Plus, vec![12, 13, 14, 15, 16]),
            (CourseDir::Minus, vec![17, 18, 19, 20]),
            (CourseDir::Plus, vec![21, 22, 23, 24, 25, 26]),
            (CourseDir::Minus, vec![27, 28, 29, 30, 31, 32]),
        ]
        .into_iter()
        .map(|(direction, stitch_ids)| crate::knit::KnitPass {
            direction,
            stitch_ids,
        })
        .collect();
        doc.short_row_turns.push(crate::knit::ShortRowTurn {
            course: 2,
            turn_wale: 4,
            dir_after: CourseDir::Minus,
            anchored: true,
        });
        doc
    }

    #[test]
    fn anchored_short_rows_retain_the_held_loop_and_knit_off_the_real_tuck() {
        let doc = anchored_short_row_doc();
        let profile = MachineProfile::hand_knit(4.0);
        let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let order = [
            0, 1, 2, 3, 4, 5, 11, 10, 9, 8, 7, 6, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21, 22, 23,
            24, 25, 26, 27, 28, 29, 30, 31, 32,
        ];
        assert!(replay_parentage(&doc, &bundle.program, &order).is_empty());
        assert_eq!(bundle.vm_report.estimated_courses, 6);
        assert_eq!(
            bundle
                .program
                .ops
                .iter()
                .filter(|op| matches!(op, KnitoutOp::Tuck { .. }))
                .count(),
            7
        );
        let mut missing_anchor = doc.clone();
        missing_anchor
            .stitches
            .iter_mut()
            .find(|node| node.id == 16)
            .unwrap()
            .kind = LoopKind::Knit;
        assert!(
            compile_knit_doc(&missing_anchor, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("anchor")
        );
        let mut omitted_held_loop = doc.clone();
        omitted_held_loop
            .stitches
            .iter_mut()
            .find(|node| node.id == 25)
            .unwrap()
            .parents
            .remove(0);
        assert_eq!(
            compile_knit_doc(&omitted_held_loop, &profile, None, None, None)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        let mut excessive_hold = profile;
        excessive_hold.max_roller_imbalance_courses = 1;
        assert!(compile_knit_doc(&doc, &excessive_hold, None, None, None).is_err());
    }

    #[test]
    fn explicit_passes_require_complete_causal_directional_order() {
        let original = anchored_short_row_doc();
        for defect in [
            "missing",
            "duplicate",
            "wrong_direction",
            "hidden_return",
            "wrong_course",
        ] {
            let mut doc = original.clone();
            match defect {
                "missing" => {
                    doc.passes[0].stitch_ids.pop();
                }
                "duplicate" => {
                    doc.passes[0].stitch_ids.push(5);
                }
                "wrong_direction" => {
                    doc.passes[0].stitch_ids.reverse();
                }
                "hidden_return" => {
                    doc.passes[1].direction = CourseDir::Plus;
                    doc.passes[1].stitch_ids.reverse();
                }
                "wrong_course" => {
                    doc.passes[0].stitch_ids[0] = 6;
                }
                _ => unreachable!(),
            }
            assert_eq!(
                doc.validate().unwrap_err().code,
                RefusalCode::InvalidDocument,
                "{defect}"
            );
        }
        // Old documents omit the additive schedule field and keep their canonical form.
        let legacy = topology_doc(vec![topology_node(
            0,
            0,
            0,
            Bed::Front,
            LoopKind::CastOn,
            &[],
        )]);
        let value = serde_json::to_value(&legacy).unwrap();
        assert!(value.get("passes").is_none());
        let decoded: KnitDoc = serde_json::from_value(value).unwrap();
        assert!(decoded.passes.is_empty());
        assert_eq!(
            decoded.canonical_sha256().unwrap(),
            legacy.canonical_sha256().unwrap()
        );
    }

    #[test]
    fn infant_interior_returns_require_real_anchors_even_without_metadata_or_passes() {
        let profile = MachineProfile::hand_knit(4.0);
        let mut anchored = anchored_short_row_doc();
        anchored.wearer_age_class = WearerAgeClass::InfantUnder3;
        compile_knit_doc(&anchored, &profile, None, None, None).unwrap();
        anchored.short_row_turns.clear();
        compile_knit_doc(&anchored, &profile, None, None, None).unwrap();
        let mut unanchored = anchored.clone();
        unanchored.stitches.retain(|node| node.id != 16);
        unanchored.passes[2].stitch_ids.retain(|id| *id != 16);
        unanchored
            .stitches
            .iter_mut()
            .find(|node| node.id == 25)
            .unwrap()
            .parents
            .retain(|parent| parent.stitch_id != 16);
        for legacy in [false, true] {
            let mut doc = unanchored.clone();
            if legacy {
                doc.passes.clear();
            }
            let refusal = compile_knit_doc(&doc, &profile, None, None, None).unwrap_err();
            assert_eq!(refusal.code, RefusalCode::MaterialProcessHazard);
            assert!(refusal.message.contains("real tuck anchor"));
        }
        let mut manual_center = neckline_doc();
        manual_center.wearer_age_class = WearerAgeClass::InfantUnder3;
        compile_knit_doc(&manual_center, &profile, None, None, None).unwrap();
    }

    #[test]
    fn kniterate_extra_forming_segments_and_final_drops_have_explicit_zero_takedown() {
        use Bed::Front as F;
        use LoopKind::{CastOn, Knit};
        let profile = MachineProfile::kniterate_7e();
        let qualification = topology_qualification(&profile);
        let widening = topology_doc(vec![
            topology_node(0, 0, 1, F, CastOn, &[]),
            topology_node(1, 0, 2, F, CastOn, &[]),
            topology_node(2, 1, 3, F, CastOn, &[]),
            topology_node(3, 1, 2, F, Knit, &[1]),
            topology_node(4, 1, 1, F, Knit, &[0]),
            topology_node(5, 1, 0, F, CastOn, &[]),
            topology_node(6, 2, 0, F, Knit, &[5]),
            topology_node(7, 2, 1, F, Knit, &[4]),
            topology_node(8, 2, 2, F, Knit, &[3]),
            topology_node(9, 2, 3, F, Knit, &[2]),
        ]);
        for (mut doc, expected_corrections) in [(anchored_short_row_doc(), 7), (widening, 2)] {
            doc.gauge.needle_pitch_mm = profile.needle_pitch_mm;
            for node in &mut doc.stitches {
                node.cam_stitch_setting.machine_family = profile.id.clone();
            }
            let bundle = compile_knit_doc(
                &doc,
                &profile,
                Some(&qualification),
                Some("synthetic-topology-material"),
                None,
            )
            .unwrap();
            let corrections: Vec<_> = bundle
                .program
                .ops
                .iter()
                .enumerate()
                .filter_map(|(index, op)| match op {
                    KnitoutOp::AddRollerAdvance { units } => Some((index, *units)),
                    _ => None,
                })
                .collect();
            assert_eq!(corrections.len(), expected_corrections);
            for (index, units) in corrections {
                assert_eq!(units, -100);
                assert!(matches!(
                    bundle.program.ops[index + 1],
                    KnitoutOp::Knit { .. } | KnitoutOp::Tuck { .. } | KnitoutOp::Drop { .. }
                ));
            }
            // The short-row specimen has six logical passes: its additional tuck,
            // five bind-off segments, and final drop explicitly add no take-down.
            if !doc.short_row_turns.is_empty() {
                assert_eq!(bundle.vm_report.estimated_courses, 6);
            }
        }
        let swatch = draft_calibration_swatch(&profile, "synthetic", 8, 2, &[4.0]).unwrap();
        let bundle = compile_knit_doc(&swatch, &profile, None, None, None).unwrap();
        assert!(
            !bundle
                .program
                .ops
                .iter()
                .any(|op| matches!(op, KnitoutOp::AddRollerAdvance { .. }))
        );
    }

    #[test]
    fn explicit_passes_cannot_hide_same_slot_or_changed_carrier_sweeps() {
        let original = anchored_short_row_doc();
        let mut same_slot = original.clone();
        same_slot
            .stitches
            .push(topology_node(33, 0, 0, Bed::Back, LoopKind::CastOn, &[]));
        same_slot.passes[0].stitch_ids.insert(1, 33);
        assert_eq!(
            same_slot.validate().unwrap_err().code,
            RefusalCode::InvalidDocument
        );

        let mut continued = original.clone();
        continued.passes[0].stitch_ids = vec![0, 1, 2];
        continued.passes.insert(
            1,
            crate::knit::KnitPass {
                direction: CourseDir::Plus,
                stitch_ids: vec![3, 4, 5],
            },
        );
        continued.validate().unwrap();
        let mut different_carrier = continued.clone();
        for node in &mut different_carrier.stitches {
            if (3..=5).contains(&node.id) {
                node.carrier_ids = vec![CarrierId("2".to_string())];
            }
        }
        assert_eq!(
            different_carrier.validate().unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        let mut different_cam = continued;
        for node in &mut different_cam.stitches {
            if (3..=5).contains(&node.id) {
                node.cam_stitch_setting.setting = 5.0;
            }
        }
        assert_eq!(
            different_cam.validate().unwrap_err().code,
            RefusalCode::InvalidDocument
        );
    }

    #[test]
    fn compiler_preserves_tenth_cam_settings_and_refuses_finer_rounding() {
        let profile = MachineProfile::kniterate_7e();
        let doc = draft_calibration_swatch(&profile, "synthetic", 8, 2, &[7.5]).unwrap();
        let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        assert!(bundle.program.ops.iter().any(|op| matches!(
            op,
            KnitoutOp::Stitch {
                leading: 75,
                trailing: 75
            }
        )));
        let mut too_precise = doc;
        too_precise.stitches[0].cam_stitch_setting.setting = 6.04;
        assert!(
            compile_knit_doc(&too_precise, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("integer tenths")
        );
    }

    #[test]
    fn flat_decrease_and_bind_off_preserve_exact_parent_loops() {
        use Bed::Front as F;
        use LoopKind::{BindOff, CastOn, Decrease, Knit};
        let doc = topology_doc(vec![
            topology_node(0, 0, 0, F, CastOn, &[]),
            topology_node(1, 0, 1, F, CastOn, &[]),
            topology_node(2, 0, 2, F, CastOn, &[]),
            topology_node(3, 1, 1, F, Decrease, &[1, 0]),
            topology_node(4, 1, 2, F, Knit, &[2]),
            topology_node(5, 2, 1, F, BindOff, &[3]),
            topology_node(6, 2, 2, F, BindOff, &[4, 5]),
        ]);
        let bundle =
            compile_knit_doc(&doc, &MachineProfile::hand_knit(4.0), None, None, None).unwrap();
        assert!(replay_parentage(&doc, &bundle.program, &[0, 1, 2, 4, 3, 5, 6]).is_empty());
        assert!(bundle.program.ops.windows(2).any(|pair| {
            matches!(pair[0], KnitoutOp::Pause { .. }) && matches!(pair[1], KnitoutOp::Drop { .. })
        }));
    }

    #[test]
    fn tube_rounds_and_bind_off_keep_both_beds_and_restore_parked_loops() {
        use Bed::{Back as B, Front as F};
        use LoopKind::{BindOff, CastOn, Knit, Purl};
        let mut doc = topology_doc(vec![
            topology_node(0, 0, 0, F, CastOn, &[]),
            topology_node(1, 0, 1, F, CastOn, &[]),
            topology_node(2, 0, 0, B, CastOn, &[]),
            topology_node(3, 0, 1, B, CastOn, &[]),
            topology_node(4, 1, 0, F, Knit, &[0]),
            topology_node(5, 1, 1, F, Knit, &[1]),
            topology_node(6, 1, 0, B, Purl, &[2]),
            topology_node(7, 1, 1, B, Purl, &[3]),
            topology_node(8, 2, 0, F, BindOff, &[4]),
            topology_node(9, 2, 1, F, BindOff, &[5, 8]),
            topology_node(10, 2, 1, B, BindOff, &[7, 9]),
            topology_node(11, 2, 0, B, BindOff, &[6, 10]),
        ]);
        let profile = MachineProfile::hand_knit(4.0);
        let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        assert!(
            replay_parentage(
                &doc,
                &bundle.program,
                &[0, 1, 3, 2, 4, 5, 7, 6, 8, 9, 10, 11]
            )
            .is_empty()
        );
        let passes: Vec<_> = bundle
            .program
            .ops
            .iter()
            .filter_map(|op| match op {
                KnitoutOp::Tuck { needle, dir, .. } | KnitoutOp::Knit { needle, dir, .. } => {
                    Some((needle.bed, *dir))
                }
                _ => None,
            })
            .collect();
        assert_eq!(
            &passes[..4],
            &[
                (F, CourseDir::Plus),
                (F, CourseDir::Plus),
                (B, CourseDir::Minus),
                (B, CourseDir::Minus)
            ]
        );
        assert_eq!(bundle.vm_report.estimated_courses, 6);
        doc.stitches.reverse();
        let reordered = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        assert_eq!(bundle.program, reordered.program);
    }

    #[test]
    fn tubular_rib_keeps_logical_sides_separate_while_alternating_physical_beds() {
        use crate::knit::draft::{RaglanPulloverSpec, draft_seamless_raglan_tube};
        let profile = MachineProfile::hand_knit(4.0);
        let gauge = topology_doc(vec![]).gauge;
        let spec = RaglanPulloverSpec {
            name: "synthetic tubular rib topology".to_string(),
            wearer_age_class: WearerAgeClass::Child3To14,
            neck_girth_mm: 64.0,
            chest_girth_mm: 80.0,
            yoke_depth_mm: 16.0,
            body_length_below_arm_mm: 16.0,
            collar_rib_courses: 2,
            hem_rib_courses: 2,
            rib_kind: crate::knit::RibKind::Rib1x1,
            back_neck_short_row_pairs: 0,
            cam_setting: 4.0,
            yarn_id: "synthetic".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let doc = draft_seamless_raglan_tube(&spec, &gauge, &profile).unwrap();
        let nodes: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
        for (index, pass) in doc.passes.iter().enumerate() {
            assert_eq!(
                pass.direction,
                if index % 2 == 0 {
                    CourseDir::Plus
                } else {
                    CourseDir::Minus
                }
            );
            for id in &pass.stitch_ids {
                let node = nodes[id];
                assert_eq!(node.wale.rem_euclid(2), (index % 2) as i32);
                for parent in &node.parents {
                    let older = nodes[&parent.stitch_id];
                    if older.course < node.course {
                        assert_eq!(older.wale, node.wale, "rib transfer cannot swap tube sides");
                    }
                }
            }
        }
        for pass in &doc.passes[2..6] {
            let beds: BTreeSet<_> = pass.stitch_ids.iter().map(|id| nodes[id].bed).collect();
            assert_eq!(beds, BTreeSet::from([Bed::Front, Bed::Back]));
        }
        let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let order: Vec<_> = doc
            .passes
            .iter()
            .flat_map(|pass| pass.stitch_ids.iter().copied())
            .collect();
        assert!(replay_parentage(&doc, &bundle.program, &order).is_empty());
        assert_eq!(bundle.vm_report.estimated_courses, doc.passes.len() as u32);
        assert!(bundle.vm_report.total_transfers > 0);
        let actual_dirs: Vec<_> = bundle
            .program
            .ops
            .iter()
            .filter_map(|op| match op {
                KnitoutOp::Knit { dir, .. } | KnitoutOp::Tuck { dir, .. } => Some(*dir),
                _ => None,
            })
            .collect();
        let expected_dirs: Vec<_> = doc
            .passes
            .iter()
            .flat_map(|pass| std::iter::repeat_n(pass.direction, pass.stitch_ids.len()))
            .collect();
        assert_eq!(actual_dirs, expected_dirs);
    }

    fn branched_spec() -> crate::knit::draft::BranchedPulloverSpec {
        crate::knit::draft::BranchedPulloverSpec {
            torso: crate::knit::draft::RaglanPulloverSpec {
                name: "synthetic three-branch pullover".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                neck_girth_mm: 64.0,
                chest_girth_mm: 96.0,
                yoke_depth_mm: 32.0,
                body_length_below_arm_mm: 32.0,
                collar_rib_courses: 2,
                hem_rib_courses: 2,
                rib_kind: crate::knit::RibKind::Rib1x1,
                back_neck_short_row_pairs: 0,
                cam_setting: 4.0,
                yarn_id: "synthetic".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            },
            sleeve_cuff_girth_mm: 32.0,
            sleeve_upper_arm_girth_mm: 48.0,
            sleeve_length_mm: 48.0,
            cuff_rib_courses: 2,
            left_sleeve_carrier: CarrierId("2".to_string()),
            right_sleeve_carrier: CarrierId("3".to_string()),
        }
    }

    #[test]
    fn three_tube_pullover_joins_real_sleeve_parents_and_retires_unused_carriers() {
        use crate::knit::draft::draft_branched_raglan_pullover;
        let mut profile = MachineProfile::hand_knit(4.0);
        profile.min_carrier_spacing = 2;
        let gauge = topology_doc(Vec::new()).gauge;
        let spec = branched_spec();
        let doc = draft_branched_raglan_pullover(&spec, &gauge, &profile).unwrap();
        assert_eq!(doc.metadata["body_start_course"], "6");
        assert_eq!(doc.metadata["sleeve_start_course"], "0");
        assert_eq!(doc.metadata["connected_split_count"], "8");
        assert!(doc.stitches.iter().all(|node| {
            node.kind != LoopKind::CastOn
                || node.course
                    == if node.carrier_ids[0] == spec.torso.carrier_id {
                        6
                    } else {
                        0
                    }
        }));
        assert_eq!(
            doc.metadata["boundary_rings"],
            "waist_hem,neck,left_wrist_cuff,right_wrist_cuff"
        );
        let join_course: u32 = doc.metadata["join_course"].parse().unwrap();
        assert_eq!(join_course, 15);
        let nodes: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
        let join_nodes: Vec<_> = doc
            .stitches
            .iter()
            .filter(|node| node.course == join_course && node.parents.len() == 2)
            .collect();
        assert_eq!(join_nodes.len(), 4);
        for node in join_nodes {
            assert_eq!(node.kind, LoopKind::Decrease);
            let parent_carriers: BTreeSet<_> = node
                .parents
                .iter()
                .map(|parent| nodes[&parent.stitch_id].carrier_ids[0].clone())
                .collect();
            assert_eq!(parent_carriers.len(), 2);
            assert!(parent_carriers.contains(&spec.torso.carrier_id));
            assert!(
                parent_carriers.contains(&spec.left_sleeve_carrier)
                    || parent_carriers.contains(&spec.right_sleeve_carrier)
            );
        }
        let mut uses = BTreeMap::<u32, usize>::new();
        for node in &doc.stitches {
            // A split keeps its parent alive at the new edge. Only its later
            // knit-off consumes that identity; no post-cuff cast-ons fill gaps.
            if node.split_to.is_some() {
                continue;
            }
            for parent in &node.parents {
                *uses.entry(parent.stitch_id).or_default() += 1;
            }
        }
        let terminal_id = doc.stitches.last().unwrap().id;
        for node in &doc.stitches {
            assert_eq!(
                uses.get(&node.id).copied().unwrap_or(0),
                usize::from(node.id != terminal_id),
                "branch loop {} is neither copied nor discarded",
                node.id
            );
        }
        let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let order: Vec<_> = doc
            .passes
            .iter()
            .flat_map(|pass| pass.stitch_ids.iter().copied())
            .collect();
        assert!(replay_parentage(&doc, &bundle.program, &order).is_empty());
        assert_eq!(bundle.vm_report.estimated_courses, doc.passes.len() as u32);
        // A sleeve widens one logical wale: the previous odd back edge to the
        // new even front edge spans three slots, hence two skipped positions.
        let effective_pitch = gauge.blocked_wale_pitch_mm().max(profile.needle_pitch_mm);
        let mut last_wale = BTreeMap::<CarrierId, i32>::new();
        let mut largest_gap = 0;
        for id in &order {
            let node = nodes[id];
            if let Some(previous) = last_wale.insert(node.carrier_ids[0].clone(), node.wale) {
                largest_gap = largest_gap.max((node.wale - previous).abs().saturating_sub(1));
            }
        }
        assert_eq!(largest_gap, 2);
        assert_eq!(
            bundle.vm_report.max_float_mm,
            f64::from(largest_gap) * effective_pitch
        );
        assert!(bundle.vm_report.max_float_mm <= profile.child_float_cap_mm);
        let mut formed = 0;
        let mut retired = BTreeSet::new();
        for op in &bundle.program.ops {
            match op {
                KnitoutOp::Out { carriers } | KnitoutOp::OutHook { carriers } => {
                    retired.extend(carriers.iter().cloned());
                }
                KnitoutOp::Knit { .. } | KnitoutOp::Tuck { .. } | KnitoutOp::Split { .. } => {
                    if nodes[&order[formed]].course == join_course {
                        assert!(retired.contains(&spec.torso.carrier_id));
                        assert!(retired.contains(&spec.right_sleeve_carrier));
                        assert!(!retired.contains(&spec.left_sleeve_carrier));
                    }
                    formed += 1;
                }
                _ => {}
            }
        }
        bundle.cert.verify_integrity().unwrap();
        assert!(!bundle.cert.hardware_execution_authorized);
    }

    fn topology_qualification(profile: &MachineProfile) -> KnitSwatchQualification {
        KnitSwatchQualification {
            id: "synthetic-topology-qualification".to_string(),
            material_sha256: "synthetic-topology-material".to_string(),
            machine_sha256: profile.canonical_sha256().unwrap(),
            yarn_lot_id: "synthetic-test-lot".to_string(),
            was_washed_and_blocked: true,
            wales_per_100mm: 25.0,
            courses_per_100mm: 25.0,
            thickness_mm: 1.0,
            cam_stitch_setting: 4.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: None,
            yarn_intake_drift_eps: Some(0.0),
            yarn_intake_drift_sigma_eta: Some(0.01),
            evidence: Evidence::Measured,
            source: Source {
                reference: "test:synthetic-topology-qualification".to_string(),
                accessed_on: "2026-11-27".to_string(),
                note: "Synthetic admission fixture only; no physical machine experiment."
                    .to_string(),
            },
            method: "synthetic test values".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: false,
        }
    }

    #[test]
    fn sleeve_splits_keep_their_own_branch_when_cast_on_is_staggered() {
        let profile = MachineProfile::hand_knit(4.0);
        let gauge = topology_doc(Vec::new()).gauge;
        for cuff_rib in [0, 2] {
            let mut spec = branched_spec();
            spec.cuff_rib_courses = cuff_rib;
            spec.torso.body_length_below_arm_mm = 96.0;
            let doc = crate::knit::draft_branched_raglan_pullover(&spec, &gauge, &profile).unwrap();
            let sleeve_start: u32 = doc.metadata["sleeve_start_course"].parse().unwrap();
            assert!(sleeve_start > 0);
            let nodes: BTreeMap<_, _> = doc.stitches.iter().map(|node| (node.id, node)).collect();
            let mut adjacent_body = false;
            let mut split_count = 0;
            for source in doc.stitches.iter().filter(|node| node.split_to.is_some()) {
                split_count += 1;
                let destination = source.split_to.unwrap();
                assert!(source.course > sleeve_start + cuff_rib);
                assert_ne!(source.carrier_ids[0], spec.torso.carrier_id);
                assert_eq!(
                    nodes[&source.parents[0].stitch_id].carrier_ids,
                    source.carrier_ids
                );
                let edge = doc
                    .stitches
                    .iter()
                    .find(|node| {
                        node.course == source.course + 1
                            && node.bed == destination.bed
                            && node.wale == destination.wale
                    })
                    .unwrap();
                assert_eq!(edge.carrier_ids, source.carrier_ids);
                assert_eq!(edge.parents, source.parents);
                adjacent_body |= doc.stitches.iter().any(|node| {
                    node.course == source.course
                        && node.bed == destination.bed
                        && node.wale.abs_diff(destination.wale) == 2
                        && node.carrier_ids[0] == spec.torso.carrier_id
                });
            }
            assert_eq!(split_count, 8);
            assert!(
                adjacent_body,
                "exercise a sleeve edge beside the independently carried torso"
            );
            assert!(doc.stitches.iter().all(|node| {
                node.kind != LoopKind::CastOn
                    || node.course
                        == if node.carrier_ids[0] == spec.torso.carrier_id {
                            0
                        } else {
                            sleeve_start
                        }
            }));
            let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
            let readback =
                crate::knit::parse_knitout(&bundle.program.to_knitout_text().unwrap()).unwrap();
            let order: Vec<_> = doc
                .passes
                .iter()
                .flat_map(|pass| pass.stitch_ids.iter().copied())
                .collect();
            assert!(replay_parentage(&doc, &readback, &order).is_empty());
        }
    }

    fn split_doc(source_bed: Bed, destination_bed: Bed) -> KnitDoc {
        let destination_wale = i32::from(source_bed == destination_bed);
        let mut split = topology_node(1, 1, 0, source_bed, LoopKind::Split, &[0]);
        split.split_to = Some(crate::knit::SplitDestination {
            bed: destination_bed,
            wale: destination_wale,
        });
        let mut doc = topology_doc(vec![
            topology_node(0, 0, 0, source_bed, LoopKind::CastOn, &[]),
            split,
            topology_node(2, 2, 0, source_bed, LoopKind::Knit, &[1]),
            topology_node(
                3,
                2,
                destination_wale,
                destination_bed,
                LoopKind::Knit,
                &[0],
            ),
        ]);
        if source_bed != destination_bed {
            let (front, back) = if source_bed == Bed::Front {
                (2, 3)
            } else {
                (3, 2)
            };
            doc.passes = [
                (CourseDir::Plus, vec![0]),
                (CourseDir::Minus, vec![1]),
                (CourseDir::Plus, vec![front]),
                (CourseDir::Minus, vec![back]),
            ]
            .into_iter()
            .map(|(direction, stitch_ids)| crate::knit::KnitPass {
                direction,
                stitch_ids,
            })
            .collect();
        }
        doc
    }

    #[test]
    fn split_increases_preserve_new_and_retained_loop_identities_after_readback() {
        for profile in [
            MachineProfile::kniterate_7e(),
            MachineProfile::generic_vbed_12e(),
        ] {
            let qualification = topology_qualification(&profile);
            for source in [Bed::Front, Bed::Back] {
                for destination in [source, source.opposite()] {
                    let mut doc = split_doc(source, destination);
                    doc.gauge.needle_pitch_mm = profile.needle_pitch_mm;
                    for node in &mut doc.stitches {
                        node.cam_stitch_setting.machine_family = profile.id.clone();
                    }
                    let bundle = compile_knit_doc(
                        &doc,
                        &profile,
                        Some(&qualification),
                        Some("synthetic-topology-material"),
                        None,
                    )
                    .unwrap();
                    let read_back =
                        crate::knit::parse_knitout(&bundle.program.to_knitout_text().unwrap())
                            .unwrap();
                    assert_eq!(read_back, bundle.program);
                    let order = if source == Bed::Back && destination == Bed::Front {
                        [0, 1, 3, 2]
                    } else {
                        [0, 1, 2, 3]
                    };
                    let live = replay_parentage(&doc, &read_back, &order);
                    assert_eq!(
                        live.values().flatten().copied().collect::<BTreeSet<_>>(),
                        BTreeSet::from([2, 3])
                    );
                    assert_eq!(
                        read_back
                            .ops
                            .iter()
                            .filter(|op| matches!(op, KnitoutOp::Split { .. }))
                            .count(),
                        1
                    );
                    assert!(!bundle.cert.physical_knitting_validated);
                    assert!(!bundle.cert.hardware_execution_authorized);
                    let again = compile_knit_doc(
                        &doc,
                        &profile,
                        Some(&qualification),
                        Some("synthetic-topology-material"),
                        None,
                    )
                    .unwrap();
                    assert_eq!(again.program, bundle.program);
                }
            }
        }
    }

    #[test]
    fn split_increases_refuse_ambiguous_occupied_unreachable_or_stranded_loops() {
        let profile = MachineProfile::hand_knit(4.0);
        let valid = split_doc(Bed::Front, Bed::Front);
        let mut implicit_transition = split_doc(Bed::Front, Bed::Back);
        implicit_transition.passes.clear();
        assert!(
            compile_knit_doc(&implicit_transition, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("tube-to-panel")
        );
        let mut missing = valid.clone();
        missing.stitches[1].split_to = None;
        assert_eq!(
            missing.validate().unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        let mut ordinary = valid.clone();
        ordinary.stitches[1].kind = LoopKind::Knit;
        assert_eq!(
            ordinary.validate().unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        let mut colliding = valid.clone();
        colliding.stitches[3].course = 1;
        assert!(
            colliding
                .validate()
                .unwrap_err()
                .message
                .contains("same course")
        );
        let mut occupied = valid.clone();
        occupied
            .stitches
            .push(topology_node(10, 0, 0, Bed::Back, LoopKind::CastOn, &[]));
        occupied.passes = [
            (CourseDir::Plus, vec![0]),
            (CourseDir::Minus, vec![10]),
            (CourseDir::Plus, vec![1]),
            (CourseDir::Minus, vec![3, 2]),
        ]
        .into_iter()
        .map(|(direction, stitch_ids)| crate::knit::KnitPass {
            direction,
            stitch_ids,
        })
        .collect();
        assert!(
            compile_knit_doc(&occupied, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("empty")
        );
        let mut reused = valid.clone();
        reused.stitches[3].parents[0].stitch_id = 1;
        assert!(
            compile_knit_doc(&reused, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("same live parent")
        );
        let mut stranded = valid.clone();
        stranded.stitches.pop();
        assert!(
            compile_knit_doc(&stranded, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("strands")
        );
        let mut unreachable = valid.clone();
        unreachable.stitches[1].split_to.as_mut().unwrap().wale = 100;
        unreachable.stitches[3].wale = 100;
        assert!(compile_knit_doc(&unreachable, &profile, None, None, None).is_err());
        let mut outside = valid.clone();
        outside.stitches[1].split_to.as_mut().unwrap().wale = i32::MAX;
        assert!(
            compile_knit_doc(&outside, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("needles")
        );
        let mut single_bed = profile;
        single_bed.has_back_bed = false;
        assert!(compile_knit_doc(&valid, &single_bed, None, None, None).is_err());
    }

    #[test]
    fn measured_connected_panel_widens_without_unattached_edge_cast_ons() {
        let profile = MachineProfile::kniterate_7e();
        let mut gauge = topology_doc(Vec::new()).gauge;
        gauge.needle_pitch_mm = profile.needle_pitch_mm;
        let spec = ParametricPanelSpec {
            name: "synthetic connected sleeve panel".to_string(),
            wearer_age_class: WearerAgeClass::Adult,
            hem_width_mm: 80.0,
            chest_width_mm: 112.0,
            length_mm: 160.0,
            armhole_depth_mm: 0.0,
            armhole_inset_total_mm: 0.0,
            neck_width_mm: 0.0,
            neck_depth_mm: 0.0,
            rib_hem_courses: 0,
            cam_setting: 4.0,
            yarn_id: "synthetic".to_string(),
            carrier_id: CarrierId("1".to_string()),
            has_hood_or_neck_drawstring: false,
        };
        let plain = draft_shaped_panel(&spec, &gauge, &profile).unwrap();
        let doc = crate::knit::draft_connected_panel(&spec, &gauge, &profile).unwrap();
        assert_eq!(doc.stitches.len(), plain.stitches.len());
        assert_eq!(doc.yarn_runs, plain.yarn_runs);
        assert_eq!(doc.metadata["connected_split_count"], "8");
        assert!(
            doc.stitches
                .iter()
                .all(|node| node.course == 0 || node.kind != LoopKind::CastOn)
        );
        let qualification = topology_qualification(&profile);
        let bundle = compile_knit_doc(
            &doc,
            &profile,
            Some(&qualification),
            Some("synthetic-topology-material"),
            None,
        )
        .unwrap();
        let mut order: Vec<_> = doc.stitches.iter().collect();
        order.sort_by(|a, b| {
            a.course.cmp(&b.course).then_with(|| {
                if a.course % 2 == 0 {
                    a.wale.cmp(&b.wale)
                } else {
                    b.wale.cmp(&a.wale)
                }
            })
        });
        let order: Vec<_> = order.iter().map(|node| node.id).collect();
        assert!(replay_parentage(&doc, &bundle.program, &order).is_empty());
        assert_eq!(
            bundle
                .program
                .ops
                .iter()
                .filter(|op| matches!(op, KnitoutOp::Split { .. }))
                .count(),
            8
        );
        // Kniterate splits default to 0 roller advance; emitting AddRollerAdvance(-100) before a
        // split would produce a negative KCode roller advance and fail export.
        for window in bundle.program.ops.windows(2) {
            if let KnitoutOp::AddRollerAdvance { units } = window[0] {
                assert_eq!(units, -100);
                assert!(
                    !matches!(window[1], KnitoutOp::Split { .. }),
                    "Kniterate split must never follow AddRollerAdvance(-100)"
                );
            }
        }
        // 16 mm quantizes to the drafter's six-course floor, the same panel as
        // 24 mm. The mixed scheduler keeps the four splits that have an
        // established parent and cast-ons the other four. It does not discard
        // every split, and it does not record increase_fallback_reason unless
        // no edge can be split at all.
        let mut too_fast = spec.clone();
        too_fast.length_mm = 16.0;
        let fallback = crate::knit::draft_connected_panel(&too_fast, &gauge, &profile).unwrap();
        assert_eq!(
            fallback
                .metadata
                .get("increase_construction")
                .map(String::as_str),
            Some("connected_splits_and_cast_ons")
        );
        assert_eq!(
            fallback
                .metadata
                .get("connected_split_count")
                .map(String::as_str),
            Some("4")
        );
        assert_eq!(
            fallback
                .metadata
                .get("cast_on_increase_count")
                .map(String::as_str),
            Some("4")
        );
        assert!(!fallback.metadata.contains_key("increase_fallback_reason"));
        compile_knit_doc(
            &fallback,
            &profile,
            Some(&qualification),
            Some("synthetic-topology-material"),
            None,
        )
        .unwrap();
        let mut steep = spec.clone();
        steep.length_mm = 24.0;
        let mixed = crate::knit::draft_connected_panel(&steep, &gauge, &profile).unwrap();
        assert_eq!(
            mixed.metadata["increase_construction"],
            "connected_splits_and_cast_ons"
        );
        assert_eq!(mixed.metadata["connected_split_count"], "4");
        assert_eq!(mixed.metadata["cast_on_increase_count"], "4");
        let bundle = compile_knit_doc(
            &mixed,
            &profile,
            Some(&qualification),
            Some("synthetic-topology-material"),
            None,
        )
        .unwrap();
        assert_eq!(
            bundle
                .program
                .ops
                .iter()
                .filter(|op| matches!(op, KnitoutOp::Split { .. }))
                .count(),
            4
        );

        // At the steepest all-connected taper the old rounded schedule tried
        // to widen on the first course above the rib or cast-on.
        for rib in [0, 6] {
            let mut panel = spec.clone();
            panel.hem_width_mm = 160.0;
            panel.chest_width_mm = 440.0;
            panel.rib_hem_courses = rib;
            panel.length_mm = 4.0 * f64::from(rib + 71);
            let doc = crate::knit::draft_connected_panel(&panel, &gauge, &profile).unwrap();
            assert_eq!(doc.metadata["connected_split_count"], "70");
            assert_eq!(doc.metadata["cast_on_increase_count"], "0");
            assert_eq!(doc.metadata["chest_stitch_count"], "110");
            let courses: Vec<_> = doc
                .stitches
                .iter()
                .filter(|node| node.wale < 0 && node.kind == LoopKind::Increase)
                .map(|node| node.course)
                .collect();
            assert_eq!(courses, (rib + 1..rib + 71).step_by(2).collect::<Vec<_>>());
            compile_knit_doc(
                &doc,
                &profile,
                Some(&qualification),
                Some("synthetic-topology-material"),
                None,
            )
            .unwrap();
        }
    }

    #[test]
    fn new_topologies_compile_for_qualified_gripper_and_hooked_machine_profiles() {
        use crate::knit::draft::{
            apply_cable_crossings, draft_branched_raglan_pullover, draft_short_row_neckline_panel,
        };
        let mut generic = MachineProfile::shima_seiki_12e_handoff();
        generic.id = "test-generic-vbed-12e".to_string();
        generic.name = "Synthetic hooked V-bed 12E capability fixture".to_string();
        generic.backend_kind = crate::knit::MachineBackendKind::KnitoutV2;
        generic.has_sliders = false;
        for profile in [MachineProfile::kniterate_7e(), generic] {
            let mut gauge = topology_doc(Vec::new()).gauge;
            gauge.needle_pitch_mm = profile.needle_pitch_mm;
            let qualification = topology_qualification(&profile);
            let branch =
                draft_branched_raglan_pullover(&branched_spec(), &gauge, &profile).unwrap();
            let mut panel_spec = ParametricPanelSpec {
                name: "qualified topology fixture".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                hem_width_mm: 120.0,
                chest_width_mm: 120.0,
                length_mm: 80.0,
                armhole_depth_mm: 48.0,
                armhole_inset_total_mm: 16.0,
                neck_width_mm: 40.0,
                neck_depth_mm: 16.0,
                rib_hem_courses: 2,
                cam_setting: 4.0,
                yarn_id: "synthetic".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            };
            let neckline =
                draft_short_row_neckline_panel(&panel_spec, &gauge, &profile, 1).unwrap();
            panel_spec.neck_width_mm = 0.0;
            panel_spec.neck_depth_mm = 0.0;
            let plain = draft_shaped_panel(&panel_spec, &gauge, &profile).unwrap();
            let cable = apply_cable_crossings(
                &plain,
                &[CableGroup {
                    course: 4,
                    left_wales: vec![-2, -1],
                    right_wales: vec![0, 1],
                    left_in_front: true,
                }],
            )
            .unwrap();
            for doc in [branch, neckline, cable] {
                let bundle = compile_knit_doc(
                    &doc,
                    &profile,
                    Some(&qualification),
                    Some("synthetic-topology-material"),
                    None,
                )
                .unwrap();
                if let Some(count) = doc.metadata.get("connected_split_count") {
                    assert_eq!(
                        bundle
                            .program
                            .ops
                            .iter()
                            .filter(|op| matches!(op, KnitoutOp::Split { .. }))
                            .count(),
                        count.parse::<usize>().unwrap(),
                    );
                    let order: Vec<_> = doc
                        .passes
                        .iter()
                        .flat_map(|pass| pass.stitch_ids.iter().copied())
                        .collect();
                    assert!(replay_parentage(&doc, &bundle.program, &order).is_empty());
                }
                assert!(bundle.vm_report.total_transfers > 0);
                assert!(!bundle.cert.physical_knitting_validated);
                assert!(!bundle.cert.hardware_execution_authorized);
                assert!(bundle.program.ops.iter().any(|op| {
                    if profile.has_yarn_inserting_hooks {
                        matches!(op, KnitoutOp::InHook { .. })
                    } else {
                        matches!(op, KnitoutOp::In { .. })
                    }
                }));
                let mut reordered = doc.clone();
                reordered.stitches.reverse();
                let second = compile_knit_doc(
                    &reordered,
                    &profile,
                    Some(&qualification),
                    Some("synthetic-topology-material"),
                    None,
                )
                .unwrap();
                assert_eq!(
                    bundle.program.to_knitout_text().unwrap(),
                    second.program.to_knitout_text().unwrap()
                );
            }
        }
    }

    #[test]
    fn branched_pullover_refuses_missing_carriers_width_and_unformable_yoke_steps() {
        use crate::knit::draft::draft_branched_raglan_pullover;
        let profile = MachineProfile::hand_knit(4.0);
        let gauge = topology_doc(Vec::new()).gauge;
        let mut spec = branched_spec();
        spec.right_sleeve_carrier = spec.torso.carrier_id.clone();
        assert_eq!(
            draft_branched_raglan_pullover(&spec, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        spec = branched_spec();
        let mut too_short = spec.clone();
        too_short.torso.body_length_below_arm_mm = 4.0;
        assert_eq!(
            draft_branched_raglan_pullover(&too_short, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
        let mut too_small = spec.clone();
        too_small.sleeve_cuff_girth_mm = 4.0;
        assert_eq!(
            draft_branched_raglan_pullover(&too_small, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
        let mut long_hem = spec.clone();
        long_hem.torso.hem_rib_courses = 9;
        assert_eq!(
            draft_branched_raglan_pullover(&long_hem, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::OutOfRange
        );
        let mut narrow = profile.clone();
        narrow.needle_count = 40;
        assert_eq!(
            draft_branched_raglan_pullover(&spec, &gauge, &narrow)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        let mut abrupt_sleeve = spec.clone();
        abrupt_sleeve.sleeve_length_mm = 16.0;
        abrupt_sleeve.sleeve_upper_arm_girth_mm = 128.0;
        let failure = draft_branched_raglan_pullover(&abrupt_sleeve, &gauge, &profile).unwrap_err();
        assert_eq!(failure.code, RefusalCode::MachineStateInfeasible);
        assert!(failure.message.contains("connected sleeve increases"));
        spec.torso.chest_girth_mm = 400.0;
        spec.sleeve_upper_arm_girth_mm = 240.0;
        spec.torso.yoke_depth_mm = 16.0;
        assert_eq!(
            draft_branched_raglan_pullover(&spec, &gauge, &profile)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
    }

    #[test]
    fn cables_exchange_real_parents_and_preserve_the_declared_over_under_order() {
        use crate::knit::draft::apply_cable_crossings;
        use Bed::Front as F;
        use LoopKind::{BindOff, CastOn, Knit};
        let mut stitches = Vec::new();
        for wale in 0..6 {
            stitches.push(topology_node(wale, 0, wale as i32, F, CastOn, &[]));
            stitches.push(topology_node(wale + 6, 1, wale as i32, F, Knit, &[wale]));
            stitches.push(topology_node(
                wale + 12,
                2,
                wale as i32,
                F,
                Knit,
                &[wale + 6],
            ));
        }
        for position in 0..6 {
            let id = 18 + position;
            let wale = 5 - position;
            let mut parents = vec![12 + wale];
            if position > 0 {
                parents.push(id - 1);
            }
            stitches.push(topology_node(id, 3, wale as i32, F, BindOff, &parents));
        }
        let plain = topology_doc(stitches);
        let profile = MachineProfile::hand_knit(4.0);
        let mut programs = Vec::new();
        for left_in_front in [true, false] {
            let group = CableGroup {
                course: 1,
                left_wales: vec![1, 2],
                right_wales: vec![3, 4],
                left_in_front,
            };
            let doc = apply_cable_crossings(&plain, &[group]).unwrap();
            let expected = [(7, 3), (8, 4), (9, 1), (10, 2)];
            for (id, parent) in expected {
                let node = doc.stitches.iter().find(|node| node.id == id).unwrap();
                assert_eq!(node.kind, LoopKind::Cable);
                assert_eq!(node.parents[0].stitch_id, parent);
            }
            let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
            assert!(
                replay_parentage(
                    &doc,
                    &bundle.program,
                    &[
                        0, 1, 2, 3, 4, 5, 11, 10, 9, 8, 7, 6, 12, 13, 14, 15, 16, 17, 18, 19, 20,
                        21, 22, 23
                    ]
                )
                .is_empty()
            );
            let first_return = bundle
                .program
                .ops
                .iter()
                .find_map(|op| match op {
                    KnitoutOp::Xfer { from, to } if from.bed == Bed::Back => Some((*from, *to)),
                    _ => None,
                })
                .unwrap();
            assert_eq!(
                first_return.1.index - first_return.0.index,
                if left_in_front { 2 } else { -2 }
            );
            let mut too_little_rack = profile.clone();
            too_little_rack.max_racking_quarter_pitches = 4;
            assert!(compile_knit_doc(&doc, &too_little_rack, None, None, None).is_err());
            let mut unstated_crossing = doc.clone();
            unstated_crossing.cable_groups.clear();
            for node in &mut unstated_crossing.stitches {
                if node.kind == LoopKind::Cable {
                    node.kind = LoopKind::Knit;
                }
            }
            assert!(
                compile_knit_doc(&unstated_crossing, &profile, None, None, None)
                    .unwrap_err()
                    .message
                    .contains("cycle")
            );
            programs.push(bundle.program);
        }
        assert_ne!(programs[0].ops, programs[1].ops);
    }

    #[test]
    fn unequal_cable_blocks_preserve_every_loop_and_both_crossing_directions() {
        use crate::knit::draft::apply_cable_crossings;
        use Bed::Front;
        use LoopKind::{CastOn, Knit};

        let mut stitches = Vec::new();
        for id in 0..3 {
            stitches.push(topology_node(id, 0, id as i32, Front, CastOn, &[]));
            stitches.push(topology_node(id + 3, 1, id as i32, Front, Knit, &[id]));
        }
        let plain = topology_doc(stitches);
        let profile = MachineProfile::hand_knit(4.0);
        for (left, right, expected) in [
            (vec![0, 1], vec![2], [2, 0, 1]),
            (vec![0], vec![1, 2], [1, 2, 0]),
        ] {
            for left_in_front in [false, true] {
                let group = CableGroup {
                    course: 1,
                    left_wales: left.clone(),
                    right_wales: right.clone(),
                    left_in_front,
                };
                let doc = apply_cable_crossings(&plain, &[group]).unwrap();
                let mut row: Vec<_> = doc.stitches.iter().filter(|n| n.course == 1).collect();
                row.sort_by_key(|node| node.wale);
                for (node, parent) in row.into_iter().zip(expected) {
                    assert_eq!(node.kind, LoopKind::Cable);
                    assert_eq!(node.parents[0].stitch_id, parent);
                }
                let compiled = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
                let text = compiled.program.to_knitout_text().unwrap();
                let readback = crate::knit::parse_knitout(&text).unwrap();
                let live = replay_parentage(&doc, &readback, &[0, 1, 2, 5, 4, 3]);
                assert_eq!(
                    live.values().flatten().copied().collect::<BTreeSet<_>>(),
                    BTreeSet::from([3, 4, 5])
                );
                let returns: Vec<_> = readback
                    .ops
                    .iter()
                    .filter_map(|op| match op {
                        KnitoutOp::Xfer { from, to } if from.bed == Bed::Back => {
                            Some(to.index - from.index)
                        }
                        _ => None,
                    })
                    .collect();
                let left_moves = vec![right.len() as i32; left.len()];
                let right_moves = vec![-(left.len() as i32); right.len()];
                let order = if left_in_front {
                    [left_moves, right_moves]
                } else {
                    [right_moves, left_moves]
                };
                assert_eq!(returns, order.concat());
            }
        }
    }

    #[test]
    fn cable_groups_refuse_overlap_irregular_blocks_and_false_parent_maps() {
        use crate::knit::draft::apply_cable_crossings;
        use Bed::Front as F;
        use LoopKind::{CastOn, Knit};
        let mut stitches = Vec::new();
        for wale in 0..4 {
            stitches.push(topology_node(wale, 0, wale as i32, F, CastOn, &[]));
            stitches.push(topology_node(wale + 4, 1, wale as i32, F, Knit, &[wale]));
        }
        let plain = topology_doc(stitches);
        let group = CableGroup {
            course: 1,
            left_wales: vec![0, 1],
            right_wales: vec![2, 3],
            left_in_front: true,
        };
        let mut duplicate = apply_cable_crossings(&plain, std::slice::from_ref(&group)).unwrap();
        duplicate.cable_groups.push(group.clone());
        assert_eq!(
            duplicate.validate().unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        let mut irregular = group.clone();
        irregular.right_wales = vec![2, 4];
        assert_eq!(
            irregular.validate().unwrap_err().code,
            RefusalCode::InvalidDocument
        );
        let mut false_map = apply_cable_crossings(&plain, &[group]).unwrap();
        false_map
            .stitches
            .iter_mut()
            .find(|node| node.id == 4)
            .unwrap()
            .parents[0]
            .stitch_id = 0;
        assert!(
            compile_knit_doc(
                &false_map,
                &MachineProfile::hand_knit(4.0),
                None,
                None,
                None
            )
            .unwrap_err()
            .message
            .contains("opposite block")
        );
    }

    #[test]
    fn compiler_refuses_reused_and_stranded_parents_and_incomplete_bind_off() {
        use Bed::Front as F;
        use LoopKind::{BindOff, CastOn, Knit};
        let profile = MachineProfile::hand_knit(4.0);
        let mut doc = topology_doc(vec![
            topology_node(0, 0, 0, F, CastOn, &[]),
            topology_node(1, 0, 1, F, CastOn, &[]),
            topology_node(2, 1, 0, F, Knit, &[0]),
            topology_node(3, 1, 1, F, Knit, &[0]),
        ]);
        assert_eq!(
            compile_knit_doc(&doc, &profile, None, None, None)
                .unwrap_err()
                .code,
            RefusalCode::MachineStateInfeasible
        );
        doc.stitches.pop();
        assert!(
            compile_knit_doc(&doc, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("strands")
        );
        doc.stitches.push(topology_node(3, 1, 1, F, Knit, &[1]));
        doc.stitches[2].kind = BindOff;
        doc.stitches[3].kind = BindOff;
        assert!(
            compile_knit_doc(&doc, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("preceding")
        );
    }

    #[test]
    fn opposite_bed_transfers_reverse_stacks_and_same_bed_moves_restore_order() {
        let profile = MachineProfile::hand_knit(4.0);
        let front = Needle::new(Bed::Front, 10);
        let back = Needle::new(Bed::Back, 10);
        let mut compiler = LoopCompiler {
            profile: &profile,
            live: BTreeMap::from([(front, vec![0, 1])]),
            bridge_racks: BTreeSet::new(),
            current_rack: 0,
            ops: Vec::new(),
        };
        compiler.cross(front, back).unwrap();
        assert_eq!(compiler.live[&back], vec![1, 0]);
        compiler.cross(back, front).unwrap();
        assert_eq!(compiler.live[&front], vec![0, 1]);
        compiler.live.insert(back, vec![2]);
        compiler
            .transfer(front, Needle::new(Bed::Front, 11))
            .unwrap();
        assert_eq!(compiler.live[&Needle::new(Bed::Front, 11)], vec![0, 1]);
        assert_eq!(compiler.live[&back], vec![2]);
    }

    #[test]
    fn tuck_stack_parent_order_follows_the_receiving_bed() {
        use LoopKind::{CastOn, Decrease, Tuck};

        let profile = MachineProfile::hand_knit(4.0);
        for source in [Bed::Front, Bed::Back] {
            for target in [source, source.opposite()] {
                let parents = if source == target { [0, 1] } else { [1, 0] };
                let wale = i32::from(source == target);
                let mut doc = topology_doc(vec![
                    topology_node(0, 0, 0, source, CastOn, &[]),
                    topology_node(1, 1, 0, source, Tuck, &[0]),
                    topology_node(2, 2, wale, target, Decrease, &parents),
                ]);
                let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
                let text = bundle.program.to_knitout_text().unwrap();
                let readback = crate::knit::parse_knitout(&text).unwrap();
                let live = replay_parentage(&doc, &readback, &[0, 1, 2]);
                assert_eq!(live.len(), 1);
                let (needle, stack) = live.first_key_value().unwrap();
                assert_eq!(needle.bed, target);
                assert_eq!(stack.as_slice(), &[2]);

                let node = &mut doc.stitches[2];
                node.parents[0].stack_pos = 1;
                node.parents[1].stack_pos = 0;
                assert_eq!(
                    compile_knit_doc(&doc, &profile, None, None, None)
                        .unwrap_err()
                        .code,
                    RefusalCode::MachineStateInfeasible
                );
            }
        }
    }

    #[test]
    fn midpoint_transfer_preserves_stacks_and_passes_the_unchanged_strain_gate() {
        let profile = MachineProfile::hand_knit(4.0);
        let from = Needle::new(Bed::Front, 10);
        let target = Needle::new(Bed::Front, 14);
        let other = Needle::new(Bed::Back, 20);
        let aligned = Needle::new(Bed::Back, 10);
        let carrier = CarrierId("1".to_string());
        let program = |transfers: &[KnitoutOp]| {
            let mut ops = vec![KnitoutOp::In {
                carriers: vec![carrier.clone()],
            }];
            for needle in [from, from, target, other] {
                ops.push(KnitoutOp::Tuck {
                    dir: CourseDir::Plus,
                    needle,
                    carriers: vec![carrier.clone()],
                });
            }
            ops.extend_from_slice(transfers);
            ops.push(KnitoutOp::Out {
                carriers: vec![carrier.clone()],
            });
            KnitoutProgram {
                schema: KNITOUT_SCHEMA.to_string(),
                header: KnitoutHeader {
                    machine: profile.id.clone(),
                    gauge: format!("{:.1}", profile.gauge_e),
                    width: profile.needle_count,
                    position: "Center".to_string(),
                    carriers: vec![carrier.clone()],
                    extra: BTreeMap::new(),
                },
                ops,
            }
        };
        let context = KnitSafetyContext {
            wearer_age_class: WearerAgeClass::Adult,
            blocked_wale_pitch_mm: 5.0,
            source_doc: None,
            speed_fraction: None,
            takedown_fraction: None,
        };
        let old_route = [
            KnitoutOp::Rack { quarter_pitches: 0 },
            KnitoutOp::Xfer { from, to: aligned },
            KnitoutOp::Rack { quarter_pitches: 0 },
            KnitoutOp::Rack {
                quarter_pitches: 16,
            },
            KnitoutOp::Xfer {
                from: aligned,
                to: target,
            },
            KnitoutOp::Rack { quarter_pitches: 0 },
        ];
        let refusal = verify_knitout_program(&program(&old_route), &profile, &context).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::MaterialProcessHazard);
        assert!(refusal.message.contains("strain"));

        let original = BTreeMap::from([(from, vec![0, 1]), (target, vec![2]), (other, vec![3])]);
        let mut compiler = LoopCompiler {
            profile: &profile,
            live: original,
            bridge_racks: BTreeSet::from([0]),
            current_rack: 0,
            ops: Vec::new(),
        };
        compiler.transfer(from, target).unwrap();
        compiler.reset_rack();
        assert_eq!(compiler.live[&target], vec![2, 0, 1]);
        assert_eq!(compiler.live[&other], vec![3]);
        assert_eq!(compiler.live.len(), 2);
        let racks: Vec<_> = compiler
            .ops
            .iter()
            .filter_map(|op| match op {
                KnitoutOp::Rack { quarter_pitches } => Some(*quarter_pitches),
                _ => None,
            })
            .collect();
        assert_eq!(racks, vec![-8, 8, 0]);
        let verified = verify_knitout_program(&program(&compiler.ops), &profile, &context).unwrap();
        assert_eq!(verified.total_transfers, 2);

        // Eight pitches cannot be split into two strain-admitted crossings by
        // this local planner. Do not emit a failed partial route or weaken the VM.
        let mut impossible = LoopCompiler {
            profile: &profile,
            live: BTreeMap::from([(from, vec![0, 1]), (other, vec![3])]),
            bridge_racks: BTreeSet::from([0]),
            current_rack: 0,
            ops: Vec::new(),
        };
        let before = impossible.live.clone();
        let refusal = impossible
            .transfer(from, Needle::new(Bed::Front, 18))
            .unwrap_err();
        assert_eq!(refusal.code, RefusalCode::MachineStateInfeasible);
        assert_eq!(impossible.live, before);
        assert!(impossible.ops.is_empty());
    }

    #[test]
    fn transfer_route_retains_nonzero_bridge_birth_racks_until_one_bed_is_empty() {
        let profile = MachineProfile::hand_knit(4.0);
        let from = Needle::new(Bed::Front, 10);
        let mut compiler = LoopCompiler {
            profile: &profile,
            live: BTreeMap::from([(from, vec![0]), (Needle::new(Bed::Front, 20), vec![1])]),
            bridge_racks: BTreeSet::new(),
            current_rack: 0,
            ops: Vec::new(),
        };
        let back = Needle::new(Bed::Back, 12);
        compiler.cross(from, back).unwrap();
        assert_eq!(compiler.bridge_racks, BTreeSet::from([-8]));
        // Absolute rack +8 is ordinarily small, but it is four pitches away
        // from the still-live bridge born at rack -8.
        assert!(
            compiler
                .route_cost(&[(back, Needle::new(Bed::Front, 14))])
                .is_none()
        );
        compiler.cross(back, from).unwrap();
        assert!(compiler.bridge_racks.is_empty());
    }

    fn divided_hem_doc(join: u32) -> KnitDoc {
        let left = if join.is_multiple_of(2) { "1" } else { "2" };
        let right = if join.is_multiple_of(2) { "2" } else { "1" };
        let mut stitches = Vec::new();
        let mut live = BTreeMap::new();
        let mut next_id = 0;
        for course in 0..=join {
            let mut wales = if course < join {
                vec![0, 1, 4, 5]
            } else {
                (0..6).collect()
            };
            if course == join && !course.is_multiple_of(2) {
                wales.reverse();
            }
            let mut next_live = BTreeMap::new();
            for wale in wales {
                let parents: Vec<_> = live.get(&wale).copied().into_iter().collect();
                let kind = if parents.is_empty() {
                    LoopKind::CastOn
                } else {
                    LoopKind::Knit
                };
                let mut node = topology_node(next_id, course, wale, Bed::Front, kind, &parents);
                node.carrier_ids = vec![CarrierId(
                    if course == join {
                        "1"
                    } else if wale < 2 {
                        left
                    } else {
                        right
                    }
                    .to_string(),
                )];
                stitches.push(node);
                next_live.insert(wale, next_id);
                next_id += 1;
            }
            live = next_live;
        }
        let mut wales: Vec<_> = (0..6).collect();
        if !(join + 1).is_multiple_of(2) {
            wales.reverse();
        }
        let mut preceding = None;
        for wale in wales {
            let mut parents = vec![live[&wale]];
            parents.extend(preceding);
            stitches.push(topology_node(
                next_id,
                join + 1,
                wale,
                Bed::Front,
                LoopKind::BindOff,
                &parents,
            ));
            preceding = Some(next_id);
            next_id += 1;
        }
        let mut doc = topology_doc(stitches);
        doc.wearer_age_class = WearerAgeClass::InfantUnder3;
        doc.metadata
            .insert("hem_join_course".to_string(), join.to_string());
        doc.metadata
            .insert("hem_left_carrier".to_string(), left.to_string());
        doc.metadata
            .insert("hem_right_carrier".to_string(), right.to_string());
        doc
    }

    #[test]
    fn divided_hems_join_from_either_outside_edge_and_preserve_exact_loops() {
        // Hand-authored lowering orders exercise both carrier directions independently of the compiler.
        let cases: [(u32, &[u32]); 3] = [
            (1, &[1, 0, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15]),
            (
                2,
                &[
                    0, 1, 3, 2, 6, 7, 5, 4, 8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19,
                ],
            ),
            (
                3,
                &[
                    1, 0, 2, 3, 7, 6, 4, 5, 9, 8, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19, 20, 21,
                    22, 23,
                ],
            ),
        ];
        for (join, order) in cases {
            for inserting_hooks in [false, true] {
                let mut profile = MachineProfile::hand_knit(4.0);
                // Synthetic lifecycle capability, not a physically qualified machine.
                profile.has_yarn_inserting_hooks = inserting_hooks;
                let mut doc = divided_hem_doc(join);
                assert_eq!(divided_hem_join_course(&doc).unwrap(), Some(join));
                let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
                assert!(replay_parentage(&doc, &bundle.program, order).is_empty());
                assert_eq!(bundle.vm_report.max_float_mm, 0.0);
                assert!(!bundle.cert.hardware_execution_authorized);
                let mut formed = 0;
                let mut retired_at = None;
                for op in &bundle.program.ops {
                    match op {
                        KnitoutOp::Knit { .. } | KnitoutOp::Tuck { .. } => formed += 1,
                        KnitoutOp::Out { carriers } | KnitoutOp::OutHook { carriers }
                            if carriers[0].as_str() == "2" =>
                        {
                            retired_at = Some(formed)
                        }
                        _ => {}
                    }
                }
                assert_eq!(
                    retired_at,
                    Some(join * 4),
                    "retire the second yarn before joining its loops"
                );
                doc.stitches.reverse();
                assert_eq!(
                    bundle.program,
                    compile_knit_doc(&doc, &profile, None, None, None)
                        .unwrap()
                        .program
                );
            }
        }
    }

    #[test]
    fn divided_hem_decreases_consume_all_parents_before_and_during_join() {
        use Bed::Front as F;
        use LoopKind::{BindOff, CastOn, Decrease, Knit};
        let mut nodes = vec![
            topology_node(0, 0, 0, F, CastOn, &[]),
            topology_node(1, 0, 1, F, CastOn, &[]),
            topology_node(2, 0, 2, F, CastOn, &[]),
            topology_node(3, 0, 6, F, CastOn, &[]),
            topology_node(4, 0, 7, F, CastOn, &[]),
            topology_node(5, 0, 8, F, CastOn, &[]),
            topology_node(6, 1, 1, F, Decrease, &[1, 0]),
            topology_node(7, 1, 2, F, Knit, &[2]),
            topology_node(8, 1, 6, F, Knit, &[3]),
            topology_node(9, 1, 7, F, Decrease, &[4, 5]),
            topology_node(10, 2, 2, F, Decrease, &[7, 6]),
            topology_node(11, 2, 3, F, CastOn, &[]),
            topology_node(12, 2, 4, F, CastOn, &[]),
            topology_node(13, 2, 5, F, CastOn, &[]),
            topology_node(14, 2, 6, F, Decrease, &[8, 9]),
            topology_node(15, 3, 6, F, BindOff, &[14]),
            topology_node(16, 3, 5, F, BindOff, &[13, 15]),
            topology_node(17, 3, 4, F, BindOff, &[12, 16]),
            topology_node(18, 3, 3, F, BindOff, &[11, 17]),
            topology_node(19, 3, 2, F, BindOff, &[10, 18]),
        ];
        for node in nodes
            .iter_mut()
            .filter(|node| [3, 4, 5, 8, 9].contains(&node.id))
        {
            node.carrier_ids = vec![CarrierId("2".to_string())];
        }
        let mut doc = divided_hem_doc(2);
        doc.stitches = nodes;
        let profile = MachineProfile::hand_knit(4.0);
        let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        assert!(
            replay_parentage(
                &doc,
                &bundle.program,
                &[
                    0, 1, 2, 5, 4, 3, 8, 9, 7, 6, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19
                ]
            )
            .is_empty()
        );
        assert_eq!(bundle.vm_report.max_float_mm, 0.0);
    }

    #[test]
    fn divided_hems_compile_for_qualified_kniterate_without_authorizing_hardware() {
        let profile = MachineProfile::kniterate_7e();
        let qualification = topology_qualification(&profile);
        for join in [2, 3] {
            let mut doc = divided_hem_doc(join);
            doc.gauge.needle_pitch_mm = profile.needle_pitch_mm;
            for node in &mut doc.stitches {
                node.cam_stitch_setting.machine_family = profile.id.clone();
            }
            let bundle = compile_knit_doc(
                &doc,
                &profile,
                Some(&qualification),
                Some("synthetic-topology-material"),
                None,
            )
            .unwrap();
            assert_eq!(bundle.vm_report.max_float_mm, 0.0);
            assert_eq!(
                crate::knit::parse_knitout(&bundle.program.to_knitout_text().unwrap()).unwrap(),
                bundle.program
            );
            assert!(!bundle.cert.hardware_execution_authorized);
            assert!(!bundle.cert.physical_knitting_validated);
            bundle.cert.verify_integrity().unwrap();
        }
    }

    #[test]
    fn divided_hem_schedule_refuses_forged_loops_regions_and_carrier_reuse() {
        let profile = MachineProfile::hand_knit(4.0);
        let assert_refused = |doc: KnitDoc| {
            let err = compile_knit_doc(&doc, &profile, None, None, None).unwrap_err();
            assert!(err.message.contains("divided hem"), "{err}");
        };
        for value in ["0", "4294967295", "not-a-course"] {
            let mut doc = divided_hem_doc(2);
            doc.metadata
                .insert("hem_join_course".to_string(), value.to_string());
            assert_refused(doc);
        }
        let mut missing = divided_hem_doc(2);
        missing.metadata.remove("hem_right_carrier");
        assert_refused(missing);
        let mut same_carrier = divided_hem_doc(2);
        same_carrier
            .metadata
            .insert("hem_right_carrier".to_string(), "1".to_string());
        assert_refused(same_carrier);
        let mut cross_parent = divided_hem_doc(2);
        cross_parent.stitches[4].parents[0].stitch_id = 2;
        cross_parent.stitches[6].parents[0].stitch_id = 0;
        assert_refused(cross_parent);
        let mut duplicate_parent = divided_hem_doc(2);
        duplicate_parent.stitches[5].parents[0].stitch_id = 0;
        assert_refused(duplicate_parent);
        let mut gap = divided_hem_doc(2);
        gap.stitches[10].wale = 6;
        assert_refused(gap);
        let mut stranded = divided_hem_doc(2);
        let mut extra = topology_node(100, 1, 6, Bed::Front, LoopKind::CastOn, &[]);
        extra.carrier_ids = vec![CarrierId("2".to_string())];
        stranded.stitches.push(extra);
        assert_refused(stranded);
        let mut wrong_join_carrier = divided_hem_doc(2);
        for node in wrong_join_carrier
            .stitches
            .iter_mut()
            .filter(|node| node.course == 2)
        {
            node.carrier_ids = vec![CarrierId("2".to_string())];
        }
        assert_refused(wrong_join_carrier);
        let mut reused = divided_hem_doc(2);
        reused.stitches.last_mut().unwrap().carrier_ids = vec![CarrierId("2".to_string())];
        assert_refused(reused);
        let mut ended = divided_hem_doc(2);
        ended.stitches[4].kind = LoopKind::BindOff;
        assert_refused(ended);
        let mut upper_split = divided_hem_doc(2);
        upper_split
            .metadata
            .insert("shoulder_start_course".to_string(), "3".to_string());
        assert_refused(upper_split);
        let mut undeclared_split = divided_hem_doc(2);
        for node in undeclared_split
            .stitches
            .iter_mut()
            .filter(|node| node.course > 2 && node.wale >= 3)
        {
            node.wale += 1;
        }
        assert_refused(undeclared_split);
    }

    fn neckline_doc() -> KnitDoc {
        use Bed::Front as F;
        use LoopKind::{BindOff, CastOn, Knit};
        let mut stitches = Vec::new();
        for wale in 0..6 {
            stitches.push(topology_node(wale, 0, wale as i32, F, CastOn, &[]));
            stitches.push(topology_node(wale + 6, 1, wale as i32, F, Knit, &[wale]));
        }
        stitches.extend([
            topology_node(12, 2, 0, F, Knit, &[6]),
            topology_node(13, 2, 1, F, Knit, &[7]),
            topology_node(14, 2, 5, F, Knit, &[11]),
            topology_node(15, 2, 4, F, Knit, &[10]),
            topology_node(16, 3, 1, F, BindOff, &[13]),
            topology_node(17, 3, 0, F, BindOff, &[12, 16]),
            topology_node(18, 3, 4, F, BindOff, &[15]),
            topology_node(19, 3, 5, F, BindOff, &[14, 18]),
        ]);
        for node in &mut stitches {
            if [14, 15, 18, 19].contains(&node.id) {
                node.carrier_ids = vec![CarrierId("2".to_string())];
            }
        }
        let mut doc = topology_doc(stitches);
        doc.wearer_age_class = WearerAgeClass::Child3To14;
        for (key, value) in [
            ("shoulder_start_course", "2"),
            ("held_neck_stitch_ids", "8,9"),
            ("left_shoulder_carrier", "1"),
            ("right_shoulder_carrier", "2"),
            ("shoulder_initial_direction_1", "plus"),
            ("shoulder_initial_direction_2", "minus"),
        ] {
            doc.metadata.insert(key.to_string(), value.to_string());
        }
        doc
    }

    #[test]
    fn separate_shoulders_preserve_held_center_and_bind_off_without_a_neck_float() {
        let mut profile = MachineProfile::hand_knit(4.0);
        // Synthetic capability variant exercises delayed inserting hooks without claiming
        // a tested physical knitting machine or reusing an unrelated qualification.
        profile.has_yarn_inserting_hooks = true;
        let mut doc = neckline_doc();
        let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        let held = replay_parentage(
            &doc,
            &bundle.program,
            &[
                0, 1, 2, 3, 4, 5, 11, 10, 9, 8, 7, 6, 12, 13, 14, 15, 18, 19, 16, 17,
            ],
        );
        assert_eq!(
            held.values().flatten().copied().collect::<BTreeSet<_>>(),
            BTreeSet::from([8, 9])
        );
        assert_eq!(bundle.vm_report.max_float_mm, 0.0);
        assert_eq!(bundle.vm_report.estimated_courses, 6);
        let mut formed = 0;
        let mut second_in = None;
        let mut second_release = None;
        for op in &bundle.program.ops {
            match op {
                KnitoutOp::Knit { .. } | KnitoutOp::Tuck { .. } => formed += 1,
                KnitoutOp::InHook { carriers } if carriers[0].as_str() == "2" => {
                    second_in = Some(formed)
                }
                KnitoutOp::ReleaseHook { carriers } if carriers[0].as_str() == "2" => {
                    second_release = Some(formed)
                }
                _ => {}
            }
        }
        assert_eq!(
            second_in,
            Some(14),
            "second yarn starts only at the neckline"
        );
        assert_eq!(
            second_release,
            Some(20),
            "second inserting hook stays until its next course"
        );
        assert!(bundle.program.ops.iter().any(|op| matches!(op,
            KnitoutOp::Pause { note: Some(note) } if note.contains("2 occupied hooks"))));
        assert!(
            bundle
                .cert
                .limitations
                .iter()
                .any(|text| text.contains("held neckline"))
        );
        doc.stitches.reverse();
        assert_eq!(
            bundle.program,
            compile_knit_doc(&doc, &profile, None, None, None)
                .unwrap()
                .program
        );
    }

    fn unequal_shoulders_doc() -> KnitDoc {
        let mut doc = neckline_doc();
        for node in &mut doc.stitches {
            if [18, 19].contains(&node.id) {
                node.kind = LoopKind::Knit;
                node.parents.truncate(1);
            }
        }
        for mut node in [
            topology_node(20, 4, 5, Bed::Front, LoopKind::BindOff, &[19]),
            topology_node(21, 4, 4, Bed::Front, LoopKind::BindOff, &[18, 20]),
        ] {
            node.carrier_ids = vec![CarrierId("2".to_string())];
            doc.stitches.push(node);
        }
        doc
    }

    #[test]
    fn one_shoulder_binds_off_before_the_other_and_retires_only_after_securing() {
        for hooked in [false, true] {
            let mut profile = MachineProfile::hand_knit(4.0);
            profile.has_yarn_inserting_hooks = hooked;
            let mut doc = unequal_shoulders_doc();
            let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
            let held = replay_parentage(
                &doc,
                &bundle.program,
                &[
                    0, 1, 2, 3, 4, 5, 11, 10, 9, 8, 7, 6, 12, 13, 14, 15, 18, 19, 16, 17, 20, 21,
                ],
            );
            assert_eq!(
                held.values().flatten().copied().collect::<BTreeSet<_>>(),
                BTreeSet::from([8, 9])
            );
            let ops = &bundle.program.ops;
            let first_drop = ops
                .iter()
                .position(|op| matches!(op, KnitoutOp::Drop { .. }))
                .unwrap();
            assert!(
                matches!(&ops[first_drop - 1], KnitoutOp::Pause { note: Some(note) }
                if note.contains("Secure the final bind-off loop"))
            );
            let retired = ops
                .iter()
                .position(|op| {
                    matches!(op,
                    KnitoutOp::Out { carriers } | KnitoutOp::OutHook { carriers }
                        if carriers[0].as_str() == "1")
                })
                .unwrap();
            assert!(first_drop < retired);
            assert_eq!(
                ops[retired + 1..]
                    .iter()
                    .filter(|op| matches!(op, KnitoutOp::Knit { carriers, .. }
                        if carriers[0].as_str() == "2"))
                    .count(),
                2,
                "the other shoulder continues after the short branch is secured and retired"
            );
            assert_eq!(bundle.vm_report.max_float_mm, 0.0);
            assert!(!bundle.cert.hardware_execution_authorized);
            assert!(!bundle.cert.physical_knitting_validated);
            doc.stitches.reverse();
            assert_eq!(
                bundle.program,
                compile_knit_doc(&doc, &profile, None, None, None)
                    .unwrap()
                    .program
            );
        }
    }

    #[test]
    fn early_shoulder_bind_off_refuses_stranded_loops_mixed_stitches_and_reuse() {
        let profile = MachineProfile::hand_knit(4.0);
        let mut stranded = unequal_shoulders_doc();
        stranded.stitches.retain(|node| node.id != 17);
        assert!(
            compile_knit_doc(&stranded, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("strands")
        );
        let mut mixed = unequal_shoulders_doc();
        let node = mixed
            .stitches
            .iter_mut()
            .find(|node| node.id == 17)
            .unwrap();
        node.kind = LoopKind::Knit;
        node.parents.truncate(1);
        assert!(
            compile_knit_doc(&mixed, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("terminal shoulder carrier")
        );
        let mut reused = unequal_shoulders_doc();
        reused
            .stitches
            .push(topology_node(22, 4, 0, Bed::Front, LoopKind::CastOn, &[]));
        assert!(
            compile_knit_doc(&reused, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("terminal shoulder carrier")
        );
        let mut missing = unequal_shoulders_doc();
        missing.stitches.retain(|node| ![16, 17].contains(&node.id));
        assert!(
            compile_knit_doc(&missing, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("each shoulder needs one contiguous pass")
        );
    }

    #[test]
    fn neckline_metadata_cannot_hide_stranded_loops_or_bypass_holding_limits() {
        let profile = MachineProfile::hand_knit(4.0);
        let mut missing_held = neckline_doc();
        missing_held
            .metadata
            .insert("held_neck_stitch_ids".to_string(), "8".to_string());
        assert!(
            compile_knit_doc(&missing_held, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("strands")
        );
        for (key, value) in [
            ("held_neck_stitch_ids", "6,9"),
            ("held_neck_stitch_ids", "8,8,9"),
            ("left_shoulder_carrier", "2"),
            ("shoulder_initial_direction_2", "plus"),
        ] {
            let mut bad = neckline_doc();
            bad.metadata.insert(key.to_string(), value.to_string());
            assert_eq!(
                compile_knit_doc(&bad, &profile, None, None, None)
                    .unwrap_err()
                    .code,
                RefusalCode::MachineStateInfeasible
            );
        }
        let mut wrong_chain = neckline_doc();
        wrong_chain
            .stitches
            .iter_mut()
            .find(|node| node.id == 19)
            .unwrap()
            .parents[1]
            .stitch_id = 16;
        assert!(
            compile_knit_doc(&wrong_chain, &profile, None, None, None)
                .unwrap_err()
                .message
                .contains("preceding")
        );
        let mut tight_holding = profile;
        // Two source courses still require four independently carried shoulder passes.
        tight_holding.max_roller_imbalance_courses = 3;
        let refusal =
            compile_knit_doc(&neckline_doc(), &tight_holding, None, None, None).unwrap_err();
        assert_eq!(refusal.code, RefusalCode::MaterialProcessHazard);
        assert!(refusal.message.contains("roller imbalance"));
        let mut course_gap = neckline_doc();
        for node in &mut course_gap.stitches {
            if node.course == 3 {
                node.course = 100;
            }
        }
        let refusal = compile_knit_doc(
            &course_gap,
            &MachineProfile::hand_knit(4.0),
            None,
            None,
            None,
        )
        .unwrap_err();
        assert_eq!(refusal.code, RefusalCode::MaterialProcessHazard);
        assert!(refusal.message.contains("source courses"));
    }

    #[test]
    fn drafted_short_row_shoulders_rejoin_anchors_and_preserve_armhole_decreases() {
        use crate::knit::draft::draft_short_row_neckline_panel;
        let profile = MachineProfile::hand_knit(4.0);
        let gauge = topology_doc(Vec::new()).gauge;
        for length_mm in [80.0, 84.0] {
            let spec = ParametricPanelSpec {
                name: "synthetic anchored shoulders".to_string(),
                wearer_age_class: WearerAgeClass::Child3To14,
                hem_width_mm: 120.0,
                chest_width_mm: 120.0,
                length_mm,
                armhole_depth_mm: 48.0,
                armhole_inset_total_mm: 16.0,
                neck_width_mm: 40.0,
                neck_depth_mm: 40.0,
                rib_hem_courses: 2,
                cam_setting: 4.0,
                yarn_id: "synthetic".to_string(),
                carrier_id: CarrierId("1".to_string()),
                has_hood_or_neck_drawstring: false,
            };
            let doc = draft_short_row_neckline_panel(&spec, &gauge, &profile, 2).unwrap();
            assert_eq!(doc.short_row_turns.len(), 4);
            let held: BTreeSet<u32> = doc.metadata["held_neck_stitch_ids"]
                .split(',')
                .map(|value| value.parse().unwrap())
                .collect();
            let mut uses = BTreeMap::<u32, usize>::new();
            for node in &doc.stitches {
                if node.kind != LoopKind::Tuck {
                    for parent in &node.parents {
                        *uses.entry(parent.stitch_id).or_default() += 1;
                    }
                }
            }
            let terminals: BTreeSet<_> = doc
                .stitches
                .iter()
                .filter(|node| node.kind == LoopKind::BindOff && !uses.contains_key(&node.id))
                .map(|node| node.id)
                .collect();
            assert_eq!(terminals.len(), 2);
            for node in &doc.stitches {
                assert_eq!(
                    uses.get(&node.id).copied().unwrap_or(0),
                    usize::from(!held.contains(&node.id) && !terminals.contains(&node.id)),
                    "one actual consumption per non-held loop {}",
                    node.id
                );
            }
            let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
            let order: Vec<_> = doc
                .passes
                .iter()
                .flat_map(|pass| pass.stitch_ids.iter().copied())
                .collect();
            let remaining = replay_parentage(&doc, &bundle.program, &order);
            assert_eq!(
                remaining
                    .values()
                    .flatten()
                    .copied()
                    .collect::<BTreeSet<_>>(),
                held
            );
            assert_eq!(bundle.vm_report.max_float_mm, 0.0);
            assert!(
                doc.stitches
                    .iter()
                    .any(|node| node.kind == LoopKind::Decrease)
            );
            assert!(draft_short_row_neckline_panel(&spec, &gauge, &profile, 5).is_err());
        }
    }

    #[test]
    fn connected_edges_compile_with_short_row_turns_and_retain_the_exact_neck_loops() {
        let profile = MachineProfile::hand_knit(4.0);
        let gauge = topology_doc(Vec::new()).gauge;
        for length_mm in [160.0, 164.0] {
            let spec = ParametricPanelSpec {
                name: "connected edges and anchored neckline".into(),
                wearer_age_class: WearerAgeClass::Child3To14,
                hem_width_mm: 96.0,
                chest_width_mm: 120.0,
                length_mm,
                armhole_depth_mm: 48.0,
                armhole_inset_total_mm: 16.0,
                neck_width_mm: 40.0,
                neck_depth_mm: 40.0,
                rib_hem_courses: 2,
                cam_setting: 4.0,
                yarn_id: "synthetic".into(),
                carrier_id: CarrierId("1".into()),
                has_hood_or_neck_drawstring: false,
            };
            let original =
                crate::knit::draft_short_row_neckline_panel(&spec, &gauge, &profile, 2).unwrap();
            let doc =
                crate::knit::draft_connected_neckline_panel(&spec, &gauge, &profile, 2).unwrap();
            assert_eq!(doc.passes, original.passes);
            assert_eq!(doc.short_row_turns, original.short_row_turns);
            assert_eq!(doc.yarn_runs, original.yarn_runs);
            assert_eq!(doc.short_row_turns.len(), 4);
            assert_eq!(doc.metadata["connected_split_count"], "6");
            assert!(
                doc.stitches
                    .iter()
                    .all(|node| node.course == 0 || node.kind != LoopKind::CastOn)
            );
            let expected_held: BTreeSet<u32> = original.metadata["held_neck_stitch_ids"]
                .split(',')
                .map(|id| id.parse().unwrap())
                .collect();
            let compiled = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
            let text = compiled.program.to_knitout_text().unwrap();
            let readback = crate::knit::parse_knitout(&text).unwrap();
            let order: Vec<_> = doc
                .passes
                .iter()
                .flat_map(|pass| pass.stitch_ids.iter().copied())
                .collect();
            let remaining = replay_parentage(&doc, &readback, &order);
            assert_eq!(
                remaining
                    .values()
                    .flatten()
                    .copied()
                    .collect::<BTreeSet<_>>(),
                expected_held
            );
        }
    }

    #[test]
    fn drafted_necklines_compile_with_both_primary_carrier_sides() {
        let profile = MachineProfile::hand_knit(4.0);
        let gauge = topology_doc(Vec::new()).gauge;
        for length_mm in [48.0, 52.0] {
            let doc = draft_shaped_panel(
                &ParametricPanelSpec {
                    name: "synthetic separate shoulders".to_string(),
                    wearer_age_class: WearerAgeClass::Child3To14,
                    hem_width_mm: 80.0,
                    chest_width_mm: 80.0,
                    length_mm,
                    armhole_depth_mm: 0.0,
                    armhole_inset_total_mm: 0.0,
                    neck_width_mm: 24.0,
                    neck_depth_mm: 8.0,
                    rib_hem_courses: 2,
                    cam_setting: 4.0,
                    yarn_id: "synthetic".to_string(),
                    carrier_id: CarrierId("1".to_string()),
                    has_hood_or_neck_drawstring: false,
                },
                &gauge,
                &profile,
            )
            .unwrap();
            let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
            assert_eq!(bundle.vm_report.max_float_mm, 0.0);
            assert_eq!(
                bundle
                    .program
                    .ops
                    .iter()
                    .filter(|op| matches!(op, KnitoutOp::Drop { .. }))
                    .count(),
                2
            );
            bundle.cert.verify_integrity().unwrap();
        }
    }

    #[test]
    fn calibration_swatch_emits_speed_number_only_for_motorized_carriages() {
        for manual in [
            MachineProfile::brother_kh930_ayab(),
            MachineProfile::brother_kh270_ayab(),
            MachineProfile::hand_knit(4.0),
        ] {
            let doc = draft_calibration_swatch(&manual, "synthetic-yarn", 8, 4, &[5.0]).unwrap();
            let bundle = compile_knit_doc(&doc, &manual, None, None, None).unwrap();
            assert!(
                !bundle
                    .program
                    .ops
                    .iter()
                    .any(|op| matches!(op, KnitoutOp::SpeedNumber { .. })),
                "{} must not emit motorized x-speed-number",
                manual.id
            );
        }
        for motorized in [
            MachineProfile::kniterate_7e(),
            MachineProfile::generic_vbed_12e(),
        ] {
            let doc = draft_calibration_swatch(&motorized, "synthetic-yarn", 8, 4, &[5.0]).unwrap();
            let bundle = compile_knit_doc(&doc, &motorized, None, None, None).unwrap();
            assert!(
                bundle
                    .program
                    .ops
                    .iter()
                    .any(|op| matches!(op, KnitoutOp::SpeedNumber { speed: 150 })),
                "{} should emit motorized calibration x-speed-number",
                motorized.id
            );
        }
    }

    #[test]
    fn kniterate_split_roller_suppression_covers_leading_and_mid_pass_splits() {
        use Bed::Front as F;
        use LoopKind::{CastOn, Increase, Knit};
        let profile = MachineProfile::kniterate_7e();
        let qualification = topology_qualification(&profile);
        // Course 0 (Plus): CastOn f0, f1, f2.
        // Course 1 (Minus): leading Split at f2 (dest f3), then Knit f1, then Knit f0.
        //   - Leading Split pays 0 roller; following Knit f1 pays the pass's 100 roller ONCE.
        //   - No AddRollerAdvance(-100) may appear in Course 1.
        // Course 2 (Plus): Knit f0, mid-pass Split at f1 (dest f4? no, use 4 wales: Knit f0,
        //   Knit f1, Split f2 -> dest f4? Wait: keep f3 live!). Use f0..f3 on Course 2:
        //   Knit f0, Knit f1, Knit f2, Split f3 -> f4 (trailing split, no Knit after) vs
        //   Course 2 (Plus): Knit f0, Knit f1, Knit f2, Knit f3 (plain row after Course 1 split).
        let mut doc = topology_doc(vec![
            topology_node(0, 0, 0, F, CastOn, &[]),
            topology_node(1, 0, 1, F, CastOn, &[]),
            topology_node(2, 0, 2, F, CastOn, &[]),
            StitchNode {
                split_to: Some(crate::knit::SplitDestination { bed: F, wale: 3 }),
                ..topology_node(3, 1, 2, F, Increase, &[2])
            },
            topology_node(4, 1, 1, F, Knit, &[1]),
            topology_node(5, 1, 0, F, Knit, &[0]),
            topology_node(6, 2, 0, F, Knit, &[5]),
            topology_node(7, 2, 1, F, Knit, &[4]),
            topology_node(8, 2, 2, F, Knit, &[3]),
            topology_node(9, 2, 3, F, Knit, &[2]),
        ]);
        doc.gauge.needle_pitch_mm = profile.needle_pitch_mm;
        for node in &mut doc.stitches {
            node.cam_stitch_setting.machine_family = profile.id.clone();
        }
        let bundle = compile_knit_doc(
            &doc,
            &profile,
            Some(&qualification),
            Some("synthetic-topology-material"),
            None,
        )
        .unwrap();
        assert_eq!(
            bundle
                .program
                .ops
                .iter()
                .filter(|op| matches!(op, KnitoutOp::Split { .. }))
                .count(),
            1
        );
        assert!(
            !bundle
                .program
                .ops
                .iter()
                .any(|op| matches!(op, KnitoutOp::AddRollerAdvance { .. })),
            "leading Split followed by Knit in Course 1 must pay 100 roller once on the Knit without emitting -100"
        );

        // Now place a mid-pass Split in Course 1 (Minus): Knit f2, Split f1 -> f3?
        // Shift left instead: CastOn f1, f2, f3 -> Course 1 (Minus): Knit f3, Split f2 -> f0?
        // Keep adjacent destination: CastOn f0, f2, f3 -> Course 1 (Minus): Knit f3, Split f2 -> f1, Knit f0.
        // Mid-pass Split breaks the already-paid Knit f3 segment, so Knit f0 MUST emit -100,
        // while the Split itself must NEVER follow -100.
        let mut mid_split = topology_doc(vec![
            topology_node(0, 0, 0, F, CastOn, &[]),
            topology_node(1, 0, 2, F, CastOn, &[]),
            topology_node(2, 0, 3, F, CastOn, &[]),
            topology_node(3, 1, 3, F, Knit, &[2]),
            StitchNode {
                split_to: Some(crate::knit::SplitDestination { bed: F, wale: 1 }),
                ..topology_node(4, 1, 2, F, Increase, &[1])
            },
            topology_node(5, 1, 0, F, Knit, &[0]),
            topology_node(6, 2, 0, F, Knit, &[5]),
            topology_node(7, 2, 1, F, Knit, &[1]),
            topology_node(8, 2, 2, F, Knit, &[4]),
            topology_node(9, 2, 3, F, Knit, &[3]),
        ]);
        mid_split.gauge.needle_pitch_mm = profile.needle_pitch_mm;
        for node in &mut mid_split.stitches {
            node.cam_stitch_setting.machine_family = profile.id.clone();
        }
        let mid_bundle = compile_knit_doc(
            &mid_split,
            &profile,
            Some(&qualification),
            Some("synthetic-topology-material"),
            None,
        )
        .unwrap();
        let roller_ops: Vec<_> = mid_bundle
            .program
            .ops
            .iter()
            .enumerate()
            .filter_map(|(i, op)| match op {
                KnitoutOp::AddRollerAdvance { units } => Some((i, *units)),
                _ => None,
            })
            .collect();
        assert_eq!(
            roller_ops.len(),
            1,
            "mid-pass Knit -> Split -> Knit must emit exactly one -100 before the trailing Knit"
        );
        assert_eq!(roller_ops[0].1, -100);
        assert!(matches!(
            mid_bundle.program.ops[roller_ops[0].0 + 1],
            KnitoutOp::Knit { .. }
        ));
    }

    #[test]
    fn slip_stitches_preserve_held_loops_and_enforce_child_float_caps() {
        use Bed::Front as F;
        use LoopKind::{CastOn, Knit, Slip};

        let profile = MachineProfile::hand_knit(4.0);
        // Alternating linen-stitch swatch (6 wales x 4 courses):
        // c0: CastOn all; c1 (+): k0, sl1, k2, sl3, k4, k5; c2 (-): k5, k4, sl3, k2, sl1, k0; c3 (+): all knit.
        let mut stitches = Vec::new();
        for w in 0..6 {
            stitches.push(topology_node(w, 0, w as i32, F, CastOn, &[]));
        }
        for w in 0..6 {
            let kind = if w == 1 || w == 3 { Slip } else { Knit };
            stitches.push(topology_node(6 + w, 1, w as i32, F, kind, &[w]));
        }
        for w in 0..6 {
            let kind = if w == 2 || w == 4 { Slip } else { Knit };
            stitches.push(topology_node(12 + w, 2, w as i32, F, kind, &[6 + w]));
        }
        for w in 0..6 {
            stitches.push(topology_node(18 + w, 3, w as i32, F, Knit, &[12 + w]));
        }
        let mut doc = topology_doc(stitches);
        doc.wearer_age_class = WearerAgeClass::InfantUnder3;
        let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        // Single-stitch slips produce a 1-needle float (5.0 mm at 20 wales/100mm) <= 12 mm cap.
        assert!(bundle.vm_report.max_float_mm > 0.0);
        assert!(bundle.vm_report.max_float_mm <= profile.child_float_cap_mm);
        let knit_count = bundle
            .program
            .ops
            .iter()
            .filter(|op| matches!(op, KnitoutOp::Knit { .. }))
            .count();
        // 18 non-cast-on stitches minus 4 slipped stitches = 14 physical knits.
        assert_eq!(knit_count, 14);

        // A 4-stitch consecutive slip float (4 * 5 mm = 20 mm > 12 mm) MUST refuse on child/infant!
        let mut wide_float = Vec::new();
        for w in 0..6 {
            wide_float.push(topology_node(w, 0, w as i32, F, CastOn, &[]));
        }
        for w in 0..6 {
            let kind = if (1..=4).contains(&w) { Slip } else { Knit };
            wide_float.push(topology_node(6 + w, 1, w as i32, F, kind, &[w]));
        }
        for w in 0..6 {
            wide_float.push(topology_node(12 + w, 2, w as i32, F, Knit, &[6 + w]));
        }
        let mut wide_doc = topology_doc(wide_float);
        wide_doc.wearer_age_class = WearerAgeClass::Child3To14;
        let err = compile_knit_doc(&wide_doc, &profile, None, None, None).unwrap_err();
        assert_eq!(err.code, RefusalCode::MaterialProcessHazard);
        assert!(err.message.contains("float"));

        // An unanchored infant short row disguised with trailing Slip nodes MUST still refuse!
        let mut hidden_short_row = Vec::new();
        for w in 0..6 {
            hidden_short_row.push(topology_node(w, 0, w as i32, F, CastOn, &[]));
        }
        for w in 0..6 {
            let kind = if w >= 3 { Slip } else { Knit };
            hidden_short_row.push(topology_node(6 + w, 1, w as i32, F, kind, &[w]));
        }
        for w in 0..6 {
            let kind = if w >= 3 { Slip } else { Knit };
            hidden_short_row.push(topology_node(12 + w, 2, w as i32, F, kind, &[6 + w]));
        }
        for w in 0..6 {
            hidden_short_row.push(topology_node(18 + w, 3, w as i32, F, Knit, &[12 + w]));
        }
        let mut infant_sr = topology_doc(hidden_short_row);
        infant_sr.wearer_age_class = WearerAgeClass::InfantUnder3;
        let sr_err = compile_knit_doc(&infant_sr, &profile, None, None, None).unwrap_err();
        assert_eq!(sr_err.code, RefusalCode::MaterialProcessHazard);
        assert!(sr_err.message.contains("short-row"));
    }

    #[test]
    fn slip_alias_cannot_collapse_a_live_tuck_stack_into_one_parent() {
        use Bed::Front as F;
        use LoopKind::{CastOn, Knit, Slip, Tuck};
        let profile = MachineProfile::hand_knit(4.0);
        let mut doc = topology_doc(vec![
            topology_node(0, 0, 0, F, CastOn, &[]),
            topology_node(1, 1, 0, F, Tuck, &[0]),
            topology_node(2, 2, 0, F, Slip, &[0, 1]),
            topology_node(3, 3, 0, F, Knit, &[2]),
        ]);
        let error = compile_knit_doc(&doc, &profile, None, None, None).unwrap_err();
        assert_eq!(error.code, RefusalCode::MachineStateInfeasible);
        assert!(error.message.contains("one physical loop"));

        // A slip can hold several loops, but subsequent formation must name
        // their unchanged identities and bottom-to-top order separately.
        doc.stitches[3].parents = vec![
            crate::knit::ParentRef {
                stitch_id: 0,
                stack_pos: 0,
            },
            crate::knit::ParentRef {
                stitch_id: 1,
                stack_pos: 1,
            },
        ];
        let bundle = compile_knit_doc(&doc, &profile, None, None, None).unwrap();
        assert_eq!(bundle.vm_report.max_loops_on_hook, 2);
        let hooks = replay_parentage(&doc, &bundle.program, &[0, 1, 3]);
        assert_eq!(
            hooks.values().flatten().copied().collect::<Vec<_>>(),
            vec![3]
        );
    }

    #[test]
    fn batched_same_rack_transfers_eliminate_redundant_rack_zero_cycles() {
        use Bed::{Back as B, Front as F};
        use LoopKind::{Cable, CastOn, Knit, Purl};

        let profile = MachineProfile::hand_knit(4.0);
        // 1) 1x1 rib -> front-bed jersey transition: all 6 back-to-front xfers sit at rack 0,
        //    so ZERO Rack ops should be emitted.
        let mut rib_nodes = Vec::new();
        for w in 0..12 {
            let bed = if w % 2 == 0 { F } else { B };
            rib_nodes.push(topology_node(w, 0, w as i32, bed, CastOn, &[]));
            let kind = if bed == F { Knit } else { Purl };
            rib_nodes.push(topology_node(12 + w, 1, w as i32, bed, kind, &[w]));
            rib_nodes.push(topology_node(24 + w, 2, w as i32, F, Knit, &[12 + w]));
        }
        let rib_doc = topology_doc(rib_nodes);
        let rib_bundle = compile_knit_doc(&rib_doc, &profile, None, None, None).unwrap();
        let rib_racks: Vec<_> = rib_bundle
            .program
            .ops
            .iter()
            .filter(|op| matches!(op, KnitoutOp::Rack { .. }))
            .collect();
        assert_eq!(
            rib_racks.len(),
            0,
            "aligned rib-to-jersey transfer at rack 0 must emit zero redundant Rack ops"
        );
        assert_eq!(rib_bundle.vm_report.total_transfers, 6);

        // 2) 2x2 front-bed cable crossing: 4 zero-rack parks + 2 over-returns (+8) + 2 under-returns (-8) + rack 0
        //    must emit exactly 3 Rack ops ([8, -8, 0]) instead of 16.
        let mut cable_nodes = Vec::new();
        for w in 0..8 {
            cable_nodes.push(topology_node(w, 0, w as i32, F, CastOn, &[]));
            cable_nodes.push(topology_node(8 + w, 1, w as i32, F, Knit, &[w]));
        }
        // Course 2: wales 2,3 cross in front of wales 4,5 -> targets 2<-4, 3<-5, 4<-2, 5<-3
        for w in 0..8 {
            let (kind, parent) = match w {
                2 => (Cable, 8 + 4),
                3 => (Cable, 8 + 5),
                4 => (Cable, 8 + 2),
                5 => (Cable, 8 + 3),
                _ => (Knit, 8 + w),
            };
            cable_nodes.push(topology_node(16 + w, 2, w as i32, F, kind, &[parent]));
        }
        let mut cable_doc = topology_doc(cable_nodes);
        cable_doc.cable_groups.push(CableGroup {
            course: 2,
            left_wales: vec![2, 3],
            right_wales: vec![4, 5],
            left_in_front: true,
        });
        let cable_bundle = compile_knit_doc(&cable_doc, &profile, None, None, None).unwrap();
        let cable_racks: Vec<i32> = cable_bundle
            .program
            .ops
            .iter()
            .filter_map(|op| match op {
                KnitoutOp::Rack { quarter_pitches } => Some(*quarter_pitches),
                _ => None,
            })
            .collect();
        assert_eq!(
            cable_racks,
            vec![8, -8, 0],
            "2x2 cable crossing should batch into 3 rack moves (+8, -8, 0)"
        );
        assert_eq!(cable_bundle.vm_report.total_transfers, 8);
    }

    #[test]
    fn slider_beds_route_full_gauge_tube_transfers_and_circular_cables() {
        use Bed::{Back as B, BackSlider as BS, Front as F};
        use LoopKind::{Cable, CastOn, Decrease, Knit};

        // 1) Full-gauge tube (f0..f31 and b0..b31 ALL occupied) shifting an interior front stitch
        //    f15 -> f16 on generic-slider-12e must route via BackSlider in 2 transfers without
        //    disturbing any back-bed hook, and pass full V-bed VM verification.
        let mut slider = MachineProfile::generic_slider_12e();
        slider.requires_calibration_swatch = false;
        let mut sliderless = MachineProfile::generic_vbed_12e();
        sliderless.requires_calibration_swatch = false;

        let mut live = BTreeMap::new();
        for i in 0..32i32 {
            live.insert(Needle::new(F, i), vec![i as u32]);
            live.insert(Needle::new(B, i), vec![(100 + i) as u32]);
        }
        let mut compiler = LoopCompiler {
            profile: &slider,
            live: live.clone(),
            bridge_racks: BTreeSet::from([0]),
            current_rack: 0,
            ops: Vec::new(),
        };
        let from = Needle::new(F, 15);
        let to = Needle::new(F, 16);
        compiler.transfer(from, to).unwrap();
        compiler.reset_rack();
        let xfers: Vec<_> = compiler
            .ops
            .iter()
            .filter_map(|op| match op {
                KnitoutOp::Xfer { from, to } => Some((*from, *to)),
                _ => None,
            })
            .collect();
        assert_eq!(
            xfers.len(),
            2,
            "slider transfer should take exactly 2 xfers"
        );
        assert!(
            xfers.iter().any(|(a, b)| a.bed == BS || b.bed == BS),
            "full-gauge front shift must route through BackSlider"
        );
        assert_eq!(compiler.live[&to], vec![16, 15]);
        // Every back-bed hook must remain completely untouched
        for i in 0..32i32 {
            assert_eq!(compiler.live[&Needle::new(B, i)], vec![(100 + i) as u32]);
        }

        // 2) Full-gauge circular 2x2 front cable (with live back-bed tube stitches underneath!)
        //    compiles cleanly on generic-slider-12e using BackSlider and refuses on sliderless V-bed.
        let mut nodes = Vec::new();
        let mut next_id = 0u32;
        let mut front_prev = BTreeMap::new();
        let mut back_prev = BTreeMap::new();
        for w in 0..8i32 {
            nodes.push(topology_node(next_id, 0, w, F, CastOn, &[]));
            front_prev.insert(w, next_id);
            next_id += 1;
            nodes.push(topology_node(next_id, 0, w, B, CastOn, &[]));
            back_prev.insert(w, next_id);
            next_id += 1;
        }
        let mut front_c1 = BTreeMap::new();
        let mut back_c1 = BTreeMap::new();
        for w in 0..8i32 {
            nodes.push(topology_node(next_id, 1, w, F, Knit, &[front_prev[&w]]));
            front_c1.insert(w, next_id);
            next_id += 1;
            nodes.push(topology_node(next_id, 1, w, B, Knit, &[back_prev[&w]]));
            back_c1.insert(w, next_id);
            next_id += 1;
        }
        for w in 0..8i32 {
            let (kind, parent) = match w {
                2 => (Cable, front_c1[&4]),
                3 => (Cable, front_c1[&5]),
                4 => (Cable, front_c1[&2]),
                5 => (Cable, front_c1[&3]),
                _ => (Knit, front_c1[&w]),
            };
            nodes.push(topology_node(next_id, 2, w, F, kind, &[parent]));
            next_id += 1;
            nodes.push(topology_node(next_id, 2, w, B, Knit, &[back_c1[&w]]));
            next_id += 1;
        }
        let mut tube_cable = topology_doc(nodes);
        tube_cable.gauge.needle_pitch_mm = slider.needle_pitch_mm;
        for st in &mut tube_cable.stitches {
            st.cam_stitch_setting.machine_family = slider.id.clone();
        }
        tube_cable.cable_groups.push(CableGroup {
            course: 2,
            left_wales: vec![2, 3],
            right_wales: vec![4, 5],
            left_in_front: true,
        });

        let compiled = compile_knit_doc(&tube_cable, &slider, None, None, None).unwrap();
        let used_slider = compiled.program.ops.iter().any(|op| {
            matches!(
                op,
                KnitoutOp::Xfer { from, to } if from.bed.is_slider() || to.bed.is_slider()
            )
        });
        assert!(
            used_slider,
            "circular full-gauge cable must park on BackSlider"
        );
        assert_eq!(compiled.vm_report.total_transfers, 8);

        // Sliderless machine must refuse circular full-gauge cable with occupied back hooks!
        let mut tube_no_slider = tube_cable.clone();
        for st in &mut tube_no_slider.stitches {
            st.cam_stitch_setting.machine_family = sliderless.id.clone();
        }
        let err = compile_knit_doc(&tube_no_slider, &sliderless, None, None, None).unwrap_err();
        assert_eq!(err.code, RefusalCode::MachineStateInfeasible);

        // Full-gauge interior decrease in a tube also compiles cleanly on slider V-bed
        let mut dec_nodes = Vec::new();
        let mut did = 0u32;
        let mut fp = BTreeMap::new();
        let mut bp = BTreeMap::new();
        for w in 0..8i32 {
            dec_nodes.push(topology_node(did, 0, w, F, CastOn, &[]));
            fp.insert(w, did);
            did += 1;
            dec_nodes.push(topology_node(did, 0, w, B, CastOn, &[]));
            bp.insert(w, did);
            did += 1;
        }
        // Course 1 narrows left edge on both beds (0..=7 -> 1..=7)
        for w in 1..8i32 {
            if w == 1 {
                dec_nodes.push(topology_node(did, 1, w, F, Decrease, &[fp[&1], fp[&0]]));
                did += 1;
                dec_nodes.push(topology_node(did, 1, w, B, Decrease, &[bp[&1], bp[&0]]));
                did += 1;
            } else {
                dec_nodes.push(topology_node(did, 1, w, F, Knit, &[fp[&w]]));
                did += 1;
                dec_nodes.push(topology_node(did, 1, w, B, Knit, &[bp[&w]]));
                did += 1;
            }
        }
        let mut dec_doc = topology_doc(dec_nodes);
        dec_doc.gauge.needle_pitch_mm = slider.needle_pitch_mm;
        for st in &mut dec_doc.stitches {
            st.cam_stitch_setting.machine_family = slider.id.clone();
        }
        let dec_bundle = compile_knit_doc(&dec_doc, &slider, None, None, None).unwrap();
        assert_eq!(dec_bundle.vm_report.total_transfers, 4);
    }

    #[test]
    fn automated_machine_refuses_mid_program_carrier_yarn_swap_and_same_course_mix() {
        let kniterate = MachineProfile::kniterate_7e();
        let kh930 = MachineProfile::brother_kh930_ayab();
        let mut nodes = Vec::new();
        let mut id = 0u32;
        let mut prev = BTreeMap::new();
        for w in 0..4i32 {
            nodes.push(topology_node(id, 0, w, Bed::Front, LoopKind::CastOn, &[]));
            prev.insert(w, id);
            id += 1;
        }
        for w in 0..4i32 {
            let mut st = topology_node(id, 1, w, Bed::Front, LoopKind::Knit, &[prev[&w]]);
            st.yarn_id = "contrast-yarn".to_string();
            nodes.push(st);
            id += 1;
        }
        let mut doc = topology_doc(nodes);

        let qual_for = |prof: &MachineProfile| KnitSwatchQualification {
            id: format!("sw-{}", prof.id),
            material_sha256: "mat-yarn-swap-test".to_string(),
            machine_sha256: prof.canonical_sha256().unwrap(),
            yarn_lot_id: "synthetic".to_string(),
            was_washed_and_blocked: true,
            wales_per_100mm: 25.0,
            courses_per_100mm: 25.0,
            thickness_mm: 1.0,
            cam_stitch_setting: 4.0,
            wick_dispersion_mm: None,
            shrinkage_axial_pct: None,
            yarn_intake_drift_eps: Some(0.0),
            yarn_intake_drift_sigma_eta: Some(0.01),
            evidence: Evidence::Estimate,
            source: Source {
                reference: "test:yarn-swap-refusal".to_string(),
                accessed_on: "2026-12-03".to_string(),
                note: "synthetic software test fixture".to_string(),
            },
            method: "synthetic software test fixture".to_string(),
            conditioning: BTreeMap::new(),
            allow_estimates: true,
        };

        // Automated 7E Kniterate must refuse swapping yarn on carrier "1" mid-program.
        doc.gauge.needle_pitch_mm = kniterate.needle_pitch_mm;
        for st in &mut doc.stitches {
            st.cam_stitch_setting.machine_family = kniterate.id.clone();
        }
        let k_qual = qual_for(&kniterate);
        let auto_err = compile_knit_doc(
            &doc,
            &kniterate,
            Some(&k_qual),
            Some("mat-yarn-swap-test"),
            None,
        )
        .unwrap_err();
        assert_eq!(auto_err.code, RefusalCode::MachineStateInfeasible);
        assert!(
            auto_err.message.contains("cannot swap yarn"),
            "{}",
            auto_err.message
        );

        // Manual KH-930 allows cross-course yarn swap on carrier "A" via Out + Pause + In,
        // but still refuses mixing two yarns on the same carrier within a single course.
        doc.gauge.needle_pitch_mm = kh930.needle_pitch_mm;
        for st in &mut doc.stitches {
            st.carrier_ids = vec![CarrierId("A".to_string())];
            st.cam_stitch_setting.machine_family = kh930.id.clone();
        }
        let b_qual = qual_for(&kh930);
        let manual_ok = compile_knit_doc(
            &doc,
            &kh930,
            Some(&b_qual),
            Some("mat-yarn-swap-test"),
            None,
        )
        .unwrap();
        assert!(manual_ok.program.ops.iter().any(|op| matches!(
            op,
            KnitoutOp::Pause { note: Some(n) } if n.contains("Manual yarn change on carrier A")
        )));

        // Mix two yarns on carrier "A" inside course 1 -> must refuse even on manual KH-930.
        if let Some(st) = doc
            .stitches
            .iter_mut()
            .find(|s| s.course == 1 && s.wale == 0)
        {
            st.yarn_id = "synthetic".to_string();
        }
        let mix_err = compile_knit_doc(
            &doc,
            &kh930,
            Some(&b_qual),
            Some("mat-yarn-swap-test"),
            None,
        )
        .unwrap_err();
        assert_eq!(mix_err.code, RefusalCode::MachineStateInfeasible);
        assert!(
            mix_err.message.contains("mixes yarns"),
            "{}",
            mix_err.message
        );

        // A non-automated profile with yarn-inserting hooks releases the hook before swapping yarn.
        let mut hooked_manual = kh930.clone();
        hooked_manual.id = "test-hooked-manual".to_string();
        hooked_manual.has_yarn_inserting_hooks = true;
        hooked_manual.requires_calibration_swatch = false;
        if let Some(st) = doc
            .stitches
            .iter_mut()
            .find(|s| s.course == 1 && s.wale == 0)
        {
            st.yarn_id = "contrast-yarn".to_string();
        }
        for st in &mut doc.stitches {
            st.cam_stitch_setting.machine_family = hooked_manual.id.clone();
        }
        let hooked_ok = compile_knit_doc(&doc, &hooked_manual, None, None, None).unwrap();
        assert!(
            hooked_ok
                .program
                .ops
                .iter()
                .any(|op| matches!(op, KnitoutOp::ReleaseHook { .. }))
        );
        assert!(
            hooked_ok
                .program
                .ops
                .iter()
                .any(|op| matches!(op, KnitoutOp::OutHook { .. }))
        );
    }
}
