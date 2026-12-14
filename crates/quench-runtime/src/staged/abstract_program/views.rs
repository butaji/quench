//! A view construction is unobservable when every use just reads a
//! proven dimension. Reject escaping sites independently, including uses
//! through joins that no longer retain a unique receiver.
use super::{Abstract, BitSet, Effect, Slot, Solved, Type};
use crate::bytecode::{Op, WideInstruction};
use crate::compile::liveness::{RegisterSet, transfer};
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_host::numbers::exact_number;
use crate::staged::abstract_stage::Site;
use crate::staged::program_set::ProgramSet;

impl Abstract {
    pub fn virtual_view(&self, slot: Slot) -> bool {
        group(self, slot).is_some_and(|site| self.objects.virtual_views.contains(site as usize))
    }
}

fn group(stage: &Abstract, slot: Slot) -> Option<Site> {
    stage.backing(single(stage, slot)?)
}

fn single(stage: &Abstract, slot: Slot) -> Option<Site> {
    let &[site] = stage.sites(slot.value) else {
        return None;
    };
    (slot.ty == Type::language(crate::ValueType::Object)).then_some(site)
}

#[cold]
pub(super) fn scalarize(
    stage: &mut Abstract,
    set: &ProgramSet<'_>,
    solved: &mut [Option<Solved>],
) {
    stage.objects.virtual_views.clear();
    if stage.objects.views.is_empty() || stage.objects.exposed_view_prototype || stage.escaped() {
        return;
    }
    let mut demand = Demand {
        keep: candidates(stage),
        inputs: Vec::new(),
    };
    let mut edits = Vec::new();
    for (index, body) in solved.iter().enumerate() {
        let Some(body) = body else { continue };
        if !check_body(stage, set, body, &mut demand, |pc, site, effect| {
            edits.push((index, pc, site, effect));
        }) {
            return;
        }
    }
    let keep = demand.resolve();
    for (index, pc, site, effect) in edits {
        if keep.contains(site as usize) {
            let body = solved[index].as_mut().unwrap();
            body.before[pc].as_mut().unwrap().effect = Some(effect);
        }
    }
    stage.objects.virtual_views = keep;
}

fn candidates(stage: &Abstract) -> BitSet {
    let mut keep = BitSet::new(stage.sites.len());
    for site in stage.objects.view_inputs.iter() {
        if !stage.objects.released.contains(site) {
            keep.insert(site);
        }
    }
    for view in stage.objects.views.values() {
        if !stage.objects.released.contains(view.backing as usize) {
            keep.insert(view.backing as usize);
        }
    }
    for view in stage.objects.views.values() {
        if view.length.is_none() {
            keep.remove(view.backing as usize);
        }
    }
    keep
}

/// A materialized copy needs its source. The source can be observable
/// independently, so demand flows only from the destination to its inputs.
struct Demand {
    keep: BitSet,
    inputs: Vec<(Site, Site)>,
}

impl Demand {
    fn observe(&mut self, stage: &Abstract, slot: Slot, consumer: Option<Site>) {
        if let (Some(dst), Some(src)) = (consumer, group(stage, slot)) {
            if dst != src {
                self.inputs.push((dst, src));
            }
            return;
        }
        for &site in stage.reachable_sites(slot.value) {
            if let Some(backing) = stage.backing(site) {
                self.keep.remove(backing as usize);
            }
        }
    }

    fn resolve(mut self) -> BitSet {
        // Keep only actual copy edges. Most sites have no view at all.
        self.inputs.sort_unstable();
        self.inputs.dedup();
        let mut pending = BitSet::default();
        for &(site, _) in &self.inputs {
            if !self.keep.contains(site as usize) {
                pending.insert_growing(site as usize);
            }
        }
        crate::dataflow::propagate(pending, |site, work| {
            let first = self
                .inputs
                .partition_point(|&(dst, _)| (dst as usize) < site);
            for &(dst, src) in &self.inputs[first..] {
                if dst as usize != site {
                    break;
                }
                let source = src as usize;
                if self.keep.contains(source) {
                    self.keep.remove(source);
                    work.insert_growing(source);
                }
            }
        });
        self.keep
    }
}

/// Checks one body under its own file's tables: `program` is the file that defines its function.
fn check_body(
    stage: &Abstract,
    set: &ProgramSet<'_>,
    body: &Solved,
    demand: &mut Demand,
    mut edit: impl FnMut(usize, Site, Effect),
) -> bool {
    let (program, _) = set.function(body.source);
    let function = set.record(body.source);
    if u32::from(function.registers) > RegisterSet::BITS {
        return false;
    }
    demand.observe(stage, body.returned, None);
    if let Some(thrown) = body.exits.abrupt {
        demand.observe(stage, thrown, None);
    }
    for (pc, instruction) in function.instructions().enumerate() {
        let Some(row) = &body.before[pc] else {
            continue;
        };
        let allowed =
            candidate(stage, set, body, (pc, instruction), row).map(|(site, effect)| {
                edit(pc, site, effect);
                site
            });
        let (reads, _) = transfer(
            instruction,
            program,
            &program.field_sites,
            &program.superinstructions,
        );
        for index in reads.members() {
            let Some(&slot) = row.slots.get(index) else {
                continue;
            };
            demand.observe(stage, slot, allowed);
        }
    }
    true
}

fn candidate(
    stage: &Abstract,
    set: &ProgramSet<'_>,
    body: &Solved,
    (pc, instruction): (usize, WideInstruction),
    row: &Snapshot,
) -> Option<(Site, Effect)> {
    if instruction.op() == Op::GetIndex {
        return element(stage, set, instruction, row);
    }
    if let Some(Effect::FreshView(site)) = row.effect {
        return Some((stage.backing(site)?, Effect::Virtual));
    }
    if instruction.op().is_define_array_element() {
        let slot = *row.slots.get(usize::from(instruction.register_b()))?;
        let site = single(stage, slot)?;
        return stage
            .objects
            .view_inputs
            .contains(site as usize)
            .then_some((site, Effect::Virtual));
    }
    if matches!(
        instruction.op(),
        Op::Move | Op::MakeArray | Op::MakeConstArray
    ) && row.returned.is_none()
    {
        let slot = body.normal_result(pc, instruction, instruction.result_register())?;
        return Some((group(stage, slot)?, Effect::Virtual));
    }
    getter(stage, body, (pc, instruction), row)
}

fn getter(
    stage: &Abstract,
    body: &Solved,
    (pc, instruction): (usize, WideInstruction),
    row: &Snapshot,
) -> Option<(Site, Effect)> {
    let Some(Effect::Field {
        base,
        atom,
        access: Access::Read(dst, _),
    }) = row.effect
    else {
        return None;
    };
    let site = single(stage, base)?;
    if !stage.objects.views.contains_key(&site) || instruction.op() != Op::GetField {
        return None;
    }
    let name = stage.objects.names.get(atom as usize)?;
    crate::vm::typed_array::accessors::geometry_getter(name)?;
    let backing = stage.backing(site)?;
    let result = body.normal_result(pc, instruction, dst)?;
    if single(stage, result) == Some(backing) {
        return Some((backing, Effect::Virtual));
    }
    Some((backing, Effect::Constant(exact_number(result)?)))
}

/// The element read of global function `source`. A constant array's elements are typed under the files
/// that hold them (`ProgramSet::constant_at`).
fn element(
    stage: &Abstract,
    set: &ProgramSet<'_>,
    instruction: WideInstruction,
    row: &Snapshot,
) -> Option<(Site, Effect)> {
    let base = instruction.operand_b().register_index()?;
    let key = instruction.operand_c().register_index()?;
    let site = single(stage, *row.slots.get(usize::from(base))?)?;
    let range = row.slots.get(usize::from(key))?.integer_range()?;
    let number = stage.initial_read(set, site, range)?;
    Some((stage.backing(site)?, Effect::Constant(number)))
}
