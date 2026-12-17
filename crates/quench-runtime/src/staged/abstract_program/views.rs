//! Elide views when every observer has a proven result. Reject escaping sites independently, including uses
//! through joins that no longer retain a unique receiver.
use super::{Abstract, BitSet, Effect, ResidualProgram, Slot, Solved, Type};
use crate::bytecode::{Algebra, fold};
use crate::bytecode::{Op, WideInstruction};
use crate::compile::liveness::{RegisterSet, transfer};
use crate::staged::Operation;
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_host::numbers::exact_number;
use crate::staged::abstract_objects::Contents;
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

pub(super) fn objects(stage: &Abstract, slot: Slot) -> Option<&[Site]> {
    let sites = stage.sites(slot.value);
    (!sites.is_empty() && slot.ty == Type::language(crate::ValueType::Object)).then_some(sites)
}

/// A private indexed access is ordinary only if every possible receiver
/// has plain lookup semantics. A join need not identify a unique record.
pub(super) fn plain_indexed(stage: &Abstract, slot: Slot) -> Option<&[Site]> {
    let sites = objects(stage, slot)?;
    for &site in sites {
        stage.plain_indexed_literal(site)?;
    }
    Some(sites)
}

pub(super) fn single(stage: &Abstract, slot: Slot) -> Option<Site> {
    let &[site] = objects(stage, slot)? else { return None };
    Some(site)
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
    let keep = candidates(stage);
    let mut demand = Demand {
        folded: keep.clone(),
        local: keep.clone(),
        keep,
        inputs: Vec::new(),
        contents: Contents::default(),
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
    let (keep, folded) = demand.resolve();
    for (index, pc, site, effect) in edits {
        if keep.contains(site as usize) {
            let body = solved[index].as_mut().unwrap();
            body.before[pc].as_mut().unwrap().effect = Some(if folded.contains(site as usize) {
                effect.0
            } else {
                effect.1
            });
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
/// Every use of a backing must agree on one representation. Prefer
/// constants to local bytes, and keep escaping objects materialized.
struct Demand {
    folded: BitSet,
    local: BitSet,
    keep: BitSet,
    inputs: Vec<(Site, Site)>,
    contents: Contents,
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

    fn observe_inputs(
        &mut self,
        stage: &Abstract,
        program: &ResidualProgram,
        instruction: WideInstruction,
        row: &Snapshot,
        allowed: Option<Site>,
    ) {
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
            self.observe(stage, slot, allowed);
        }
    }

    fn resolve(mut self) -> (BitSet, BitSet) {
        // Keep only actual copy edges. Most sites have no view at all.
        self.contents.invalidate(&mut self.folded);
        self.local.union_with(&self.folded);
        self.keep.intersect_with(&self.local);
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
        (self.keep, self.folded)
    }
}

/// Checks one body under its own file's tables: `program` is the file that defines its function.
fn check_body(
    stage: &Abstract,
    set: &ProgramSet<'_>,
    body: &Solved,
    demand: &mut Demand,
    edit: impl FnMut(usize, Site, (Effect, Effect)),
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
    fold(
        function,
        CheckViews {
            stage,
            set,
            program,
            body,
            demand,
            edit,
        },
    );
    true
}

/// The view check of one body as a fold algebra over its instructions in pc order: each block
/// starts a fresh contents demand, and each reached instruction offers its candidate edit.
struct CheckViews<'a, F> {
    stage: &'a Abstract,
    set: &'a ProgramSet<'a>,
    program: &'a ResidualProgram,
    body: &'a Solved,
    demand: &'a mut Demand,
    edit: F,
}

impl<F: FnMut(usize, Site, (Effect, Effect))> Algebra for CheckViews<'_, F> {
    type Out = ();

    fn instr(&mut self, pc: usize, instruction: WideInstruction) {
        if pc == 0 || self.body.leaders.contains(pc) {
            self.demand.contents.enter_block();
        }
        let Some(row) = &self.body.before[pc] else {
            return;
        };
        let allowed = candidate(
            self.stage,
            self.set,
            self.body,
            (pc, instruction),
            row,
            self.demand,
        )
        .map(|(site, effect)| {
            (self.edit)(pc, site, effect);
            site
        });
        self.demand
            .observe_inputs(self.stage, self.program, instruction, row, allowed);
    }

    fn finish(self) {}
}

fn candidate(
    stage: &Abstract,
    set: &ProgramSet<'_>,
    body: &Solved,
    (pc, instruction): (usize, WideInstruction),
    row: &Snapshot,
    demand: &mut Demand,
) -> Option<(Site, (Effect, Effect))> {
    if let Some(operation) = Operation::decode_element(instruction) {
        return element(stage, set, operation, row, demand);
    }
    if let Some(Effect::FreshView(site)) = row.effect {
        demand.contents.fresh(stage, site);
        let backing = stage.backing(site)?;
        return demand.choose(backing, Some(Effect::Virtual), stage.local_bytes(site));
    }
    let (site, effect) = transport(stage, body, (pc, instruction), row)?;
    Some((site, (effect, effect)))
}

fn transport(
    stage: &Abstract,
    body: &Solved,
    (pc, instruction): (usize, WideInstruction),
    row: &Snapshot,
) -> Option<(Site, Effect)> {
    if instruction.op().is_define_array_element() {
        let slot = *row.slots.get(instruction.register_b().index())?;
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
    let name = stage.objects.names.get(atom.index())?;
    crate::vm::typed_array::accessors::geometry_getter(name)?;
    let backing = stage.backing(site)?;
    let result = body.normal_result(pc, instruction, dst)?;
    if single(stage, result) == Some(backing) {
        return Some((backing, Effect::Virtual));
    }
    Some((backing, Effect::Constant(exact_number(result)?)))
}

impl Demand {
    fn choose(
        &mut self,
        site: Site,
        folded: Option<Effect>,
        local: Option<Effect>,
    ) -> Option<(Site, (Effect, Effect))> {
        if folded.is_none() {
            self.folded.remove(site as usize);
        }
        if local.is_none() {
            self.local.remove(site as usize);
        }
        Some((site, (folded.or(local)?, local.or(folded)?)))
    }
}

fn element(
    stage: &Abstract,
    set: &ProgramSet<'_>,
    operation: Operation<(), ()>,
    row: &Snapshot,
    demand: &mut Demand,
) -> Option<(Site, (Effect, Effect))> {
    let slot = |register: crate::bytecode::Register| row.slots.get(register.index()).copied();
    let (base, key, value) = match operation {
        Operation::ElementRead { base, key, .. } => (base, key.register_index()?, None),
        Operation::ElementWrite {
            value, base, key, ..
        } => (base, key, Some(slot(value)?)),
        _ => return None,
    };
    let site = single(stage, slot(base)?)?;
    let range = slot(key)?.integer_range()?;
    let local = stage.local_element(site, range, value.is_some());
    let folded = if let Some(value) = value {
        if value.ty == Type::NEVER || !value.ty.is_subtype(Type::NUMBER) {
            return None;
        }
        exact_number(value)
            .and_then(|n| n.as_number())
            .and_then(|number| demand.contents.write(stage, site, range, number))
            .map(|_| Effect::Virtual)
    } else {
        demand
            .contents
            .read(stage, set, site, range)
            .map(|(_, number)| Effect::Constant(number))
    };
    demand.choose(stage.backing(site)?, folded, local)
}
