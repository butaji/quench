//! Compose an own record read with an exact scalar read. Only the
//! intermediate identity disappears. The producer has its own effect proof.
use super::{Abstract, Atom, Body, Effect, Readers, ResidualProgram, Slot, Solution, Solved, views};
use crate::bytecode::{FieldLookup, Op};
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_host::numbers::exact_number;
use crate::staged::abstract_keys::ANY_KEY;
use crate::staged::abstract_stage::Site;

const READ_PAIR: usize = 2;

struct Own {
    site: Site,
    atom: Atom,
    cell: Slot,
}

impl Own {
    fn read(stage: &Abstract, row: &Snapshot, known: Option<Slot>) -> Option<Self> {
        let Effect::Field { base, atom, access: Access::Read(..) } = row.effect? else { return None };
        let receiver = known.unwrap_or(base);
        let site = views::single(stage, receiver)?;
        if stage.sites(base.value) != [site] { return None }
        let objects = &stage.objects;
        if objects.released.contains(site as usize) || !stage.data_field(site, atom)
            || objects.cells.contains_key(&(site, ANY_KEY)) { return None }
        if !objects.definite.contains(&(site, atom)) && !stage.has_field(receiver.value, atom) {
            return None;
        }
        let cell = *objects.cells.get(&(site, atom))?;
        Some(Self { site, atom, cell })
    }
}

/// Both a literal initializer and a constructor store can supply the
/// child. Commit only after proving the entire path and its last use.
pub(super) fn consume(
    stage: &Abstract, readers: &mut Readers, (program, source): (&ResidualProgram, &Body<'_>),
    body: &mut Solved, (index, pc): (usize, usize), child: Slot,
) -> Option<()> {
    let leaf = Leaf::prove(stage, (program, source), body, pc, child)?;
    leaf.retire(readers, body, index);
    Some(())
}

struct Leaf {
    pc: usize,
    reg: crate::bytecode::Register,
    site: Site,
    atom: Atom,
    value: crate::Value,
}

impl Leaf {
    fn prove(stage: &Abstract, (program, source): (&ResidualProgram, &Body<'_>),
        body: &Solved, pc: usize, child: Slot) -> Option<Self> {
        let site = views::single(stage, child)?;
        let first = source.code[pc];
        let second = *source.code.get(pc + 1)?;
        if first.op() != Op::GetField || second.op() != Op::GetField || body.leaders.contains(pc + 1) {
            return None;
        }
        let reg = first.defined_register()?;
        let FieldLookup::Atom { base, .. } = second.field_lookup()? else { return None };
        if base.register_index()? != reg || !source.dead_at(program, body.source, pc + READ_PAIR, reg) {
            return None;
        }
        let leaf = Own::read(stage, body.before[pc + 1].as_ref()?, Some(child))?;
        let result = body.normal_result(pc + 1, second, second.defined_register()?)?;
        let value = exact_number(leaf.cell)?;
        if leaf.site != site || exact_number(result)? != value { return None }
        Some(Self { pc: pc + 1, reg, site, atom: leaf.atom, value })
    }

    fn retire(self, readers: &mut Readers, body: &mut Solved, index: usize) {
        let row = body.before[self.pc].as_mut().unwrap();
        row.effect = Some(Effect::Constant(self.value));
        row.slots[self.reg.index()] = Slot::UNSET;
        readers.retire_read(self.site, self.atom, (index, self.pc));
    }
}

/// Validate every use before retiring any part of a private receiver.
pub(super) struct Projection {
    pc: usize,
    site: Site,
    atom: Atom,
    read: Read,
}

enum Read {
    Scalar(crate::Value),
    Nested(Leaf),
}

impl Projection {
    pub(super) fn end(&self) -> usize {
        match &self.read { Read::Scalar(_) => self.pc, Read::Nested(leaf) => leaf.pc }
    }

    pub(super) fn retire(self, readers: &mut Readers, body: &mut Solved, index: usize) {
        let effect = match self.read {
            Read::Scalar(number) => Effect::Constant(number),
            Read::Nested(leaf) => {
                leaf.retire(readers, body, index);
                Effect::Virtual
            }
        };
        body.before[self.pc].as_mut().unwrap().effect = Some(effect);
        readers.retire_read(self.site, self.atom, (index, self.pc));
    }
}

#[cold]
pub(super) fn fold(stage: &Abstract, program: &ResidualProgram, context: super::DecodeContext<'_>, solution: &mut Solution) {
    for (index, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        initial_reads(stage, program, source, body, index, &mut solution.readers, &solution.fresh);
        stored_reads(stage, program, context, source, body, index, &mut solution.readers, &solution.proofs);
    }
}

/// Forwarding proves a read, but the write must survive until all
/// observers of its dependency (including whole-object reads) are gone.
struct PendingWrite {
    pc: usize,
    site: Site,
    atom: Atom,
}

impl From<super::Store> for PendingWrite {
    fn from(store: super::Store) -> Self {
        Self { pc: store.pc, site: store.site, atom: store.dependency() }
    }
}

fn stored_reads(
    stage: &Abstract, program: &ResidualProgram, context: super::DecodeContext<'_>, source: &Body<'_>, body: &mut Solved,
    index: usize, readers: &mut Readers, proofs: &super::Proofs,
) {
    let mut reaching = super::Reaching::new(0);
    let mut pending = Vec::new();
    for (pc, &ins) in source.code.iter().enumerate() {
        if body.leaders.contains(pc) {
            reaching.enter(pc, || super::prepared::linear(program, source, body, pc));
        }
        if body.before[pc].is_none() {
            reaching = super::Reaching::new(pc + 1);
            continue;
        }
        let stored = reaching.step(stage, body.source, pc, &source.code, &body.before);
        if !matches!(ins.op(), Op::GetField | Op::GetIndex) { continue }
        let pair = (program, source);
        let at = (index, pc);
        if let Some(proof) = stored.or_else(|| source.filled_element(stage, program, context, proofs, &body.before, pc)) {
            proof.replace(stage, readers, pair, body, at, &mut pending);
        } else if ins.op() == Op::GetField {
            literal_read(stage, readers, pair, body, at);
        }
    }
    // A joined read of a replacement can also subscribe to the old
    // buffer. Retire writes after removing that read from every candidate.
    for PendingWrite { pc, site, atom } in pending {
        if readers.observers(site, atom).next().is_none() {
            body.before[pc].as_mut().unwrap().effect = Some(Effect::Virtual);
        }
    }
}

impl super::reaching::Forward {
    fn replace(self, stage: &Abstract, readers: &mut Readers, pair: (&ResidualProgram, &Body<'_>),
        body: &mut Solved, at: (usize, usize), pending: &mut Vec<PendingWrite>) -> Option<()> {
        let (program, source) = pair;
        let (store, path) = match self {
            Self::Stored { store, path, .. } => (store, path),
            Self::Indexed { site, write, value, effect, reads, .. } => {
                use crate::staged::abstract_objects::ELEMENTS;
                let effect = effect?;
                use super::CopyEffect;
                // Validate every intermediate before retiring any lookup.
                for read in &reads {
                    if let CopyEffect::Sibling(store) = *read {
                        let atom = store.dependency();
                        if readers.observers(store.site, atom).next().is_some()
                            && !readers.reads_covered(store.site, atom, |(owner, point)| {
                                owner == at.0 && reads.iter().any(|r| matches!(r,
                                    CopyEffect::Operand { pc, lookup: Some(location), .. }
                                        if *pc == point && *location == (store.site, atom)))
                            }) { return None }
                    }
                    if let CopyEffect::Child { pc, consumer, .. } | CopyEffect::Operand { pc, consumer, .. } = *read {
                        let temp = source.code[pc].defined_register()?;
                        if !source.dead_at(program, body.source, consumer + 1, temp) { return None }
                    }
                }
                if let Some(CopyEffect::Payload { make, input }) = reads.last() {
                    let Effect::Field { base, atom, .. } = body.before[at.1].as_ref()?.effect? else { return None };
                    if program.atoms.get(atom.index())?.parse::<i32>().is_ok()
                        || readers.observers(site, ELEMENTS).next().is_some() { return None }
                    let mut publication = None;
                    for read in &reads {
                        if let CopyEffect::Child { store, .. } = *read {
                            if let Some(publish) = publication {
                                if publish != store.pc { return None }
                                continue
                            }
                            if !readers.reads_covered(store.site, store.dependency(), |(owner, point)| {
                                owner == at.0 && reads.iter().any(|r| matches!(r,
                                    CopyEffect::Child { pc, store: source, .. } if *pc == point && source.pc == store.pc))
                            }) { return None }
                            publication = Some(store.pc);
                        }
                    }
                    if reads.iter().any(|r| matches!(r, CopyEffect::Owner(_))) && publication.is_none() { return None }
                    super::payload::carry(stage, pair, body, at, site, *make, (atom, *input), write, publication, &reads)?;
                    for &candidate in stage.sites(base.value) {
                        readers.retire_lookup(stage, candidate, atom, at);
                    }
                }
                let row = body.before[at.1].as_mut()?;
                if let Effect::Alias(src) = effect { row.slots[src.index()] = value; }
                // The joined read subscribed to all candidates even
                // when the reaching store proves a particular receiver.
                if let Some(Effect::Element { base, .. }) = row.effect {
                    for &candidate in stage.sites(base.value) {
                        readers.retire_read(candidate, ELEMENTS, at);
                    }
                }
                row.effect = Some(effect);
                for read in reads {
                    match read {
                        CopyEffect::Child { pc, store, .. } => {
                            readers.retire_lookup(stage, store.site, store.dependency(), (at.0, pc));
                            body.before[pc].as_mut()?.effect = Some(Effect::Virtual);
                        }
                        CopyEffect::Operand { pc, lookup, .. } => {
                            if let Some((site, atom)) = lookup {
                                readers.retire_lookup(stage, site, atom, (at.0, pc));
                            }
                            body.before[pc].as_mut()?.effect = Some(Effect::Virtual);
                        }
                        CopyEffect::Owner(store) | CopyEffect::Sibling(store) => pending.push(store.into()),
                        CopyEffect::Write { pc, site } => pending.push(PendingWrite { pc, site, atom: ELEMENTS }),
                        CopyEffect::Payload { .. } => {}
                        CopyEffect::Bound { pc, input, atom } => {
                            if let Some(Effect::Field { base, .. }) = body.before[pc].as_ref()?.effect {
                                for &candidate in stage.sites(base.value) {
                                    readers.retire_lookup(stage, candidate, atom, (at.0, pc));
                                }
                            }
                            body.before[pc].as_mut()?.effect = Some(Effect::Alias(input));
                        }
                    }
                }
                pending.push(PendingWrite { pc: write, site, atom: ELEMENTS });
                return Some(())
            }
        };
        if let Some(path) = path {
            if !stage.typed_table(store.site) && body.exits.abrupt.is_some() { return None }
            let edits = path.retire(program, source, body, at.1)?;
            store.forward(stage, readers, pair, body, at)?;
            for (pc, constant) in edits {
                let row = body.before[pc].as_mut()?;
                if let Some(Effect::Field { base, atom, .. }) = row.effect
                    && let Some(site) = views::single(stage, base)
                {
                    readers.retire_read(site, atom, (at.0, pc));
                }
                row.effect = Some(constant.map_or(Effect::Virtual, Effect::Constant));
            }
        } else {
            store.forward(stage, readers, pair, body, at)?;
            if readers.observers(store.site, store.dependency()).next().is_some() { return None }
        }
        body.before[store.pc].as_mut()?.effect = Some(Effect::Virtual);
        Some(())
    }
}

impl super::reaching::Store {
    /// Only a reaching write can supply a scalar directly. A private object
    /// requires consuming the nested read before its identity disappears.
    pub(super) fn forward(
        &self, stage: &Abstract, readers: &mut Readers, pair: (&ResidualProgram, &Body<'_>),
        body: &mut Solved, at: (usize, usize),
    ) -> Option<()> {
        self.project(stage, pair, body, at.1)?.retire(readers, body, at.0);
        Some(())
    }

    pub(super) fn project(&self, stage: &Abstract, pair: (&ResidualProgram, &Body<'_>),
        body: &Solved, pc: usize) -> Option<Projection> {
        body.before.get(pc)?.as_ref()?;
        let read = if let Some(number) = super::fresh::exact_int(self.value) {
            Read::Scalar(number)
        } else {
            Read::Nested(Leaf::prove(stage, pair, body, pc, self.value)?)
        };
        Some(Projection { pc, site: self.site, atom: self.dependency(), read })
    }
}

fn literal_read(
    stage: &Abstract, readers: &mut Readers, pair: (&ResidualProgram, &Body<'_>), body: &mut Solved,
    at: (usize, usize),
) -> Option<()> {
    let parent = Own::read(stage, body.before[at.1].as_ref()?, None)?;
    stage.private_literal(parent.site)?;
    if stage.objects.modified.contains(parent.site as usize) { return None }
    consume(stage, readers, pair, body, at, parent.cell)?;
    body.before[at.1].as_mut()?.effect = Some(Effect::Virtual);
    readers.retire_read(parent.site, parent.atom, at);
    Some(())
}

/// The interpreter has already evaluated the initial read. Keep its
/// scalar for live users or discard a guard input consumed by a known edge.
#[cold]
fn initial_reads(
    stage: &Abstract, program: &ResidualProgram, source: &Body<'_>, body: &mut Solved,
    index: usize, readers: &mut Readers, fresh: &[Option<super::fresh::Fresh>],
) {
    for (at, pair) in source.code.windows(READ_PAIR).enumerate() {
        let pc = at + 1;
        if pair[1].op() != Op::GetField || body.leaders.contains(pc) { continue }
        let Some(read) = super::fresh::Initial::prove(stage, fresh, body.source, at, [pair[0], pair[1]], [&body.before[at], &body.before[pc]]) else { continue };
        let (site, atom) = (read.site, read.atom);
        if super::reaching::Store::private_field(stage, site, atom).is_none() { continue }
        let Some(effect) = initial_effect(program, source, body, pc, read) else { continue };
        body.before[pc].as_mut().unwrap().effect = Some(effect);
        readers.retire_lookup(stage, site, atom, (index, pc));
    }
}

fn initial_effect(
    program: &ResidualProgram, source: &Body<'_>, body: &Solved, pc: usize, read: super::fresh::Initial,
) -> Option<Effect> {
    let dst = read.dst;
    let result = body.normal_result(pc, source.code[pc], dst)?;
    if read.slot.ty != super::Type::UNDEFINED {
        let value = super::fresh::exact_int(read.slot)?;
        return (super::fresh::exact_int(result)? == value).then_some(Effect::Constant(value));
    }
    let guard = pc + 1;
    (result.ty == super::Type::UNDEFINED && source.code.get(guard)?.op() == Op::JumpBinaryFalse
        && !body.leaders.contains(guard)
        && matches!(body.before[guard].as_ref()?.effect, Some(Effect::Branch(false)))
        && source.dead_at(program, body.source, guard + 1, dst)).then_some(Effect::Virtual)
}
