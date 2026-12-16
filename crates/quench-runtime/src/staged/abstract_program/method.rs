//! Bind a fresh instance to a direct invocation. Only the argument actually
//! receiving the instance can import its initial fields at method entry.
use super::{Atom, Body, DecodeContext, ResidualProgram, Slot, Solution, Solved, observers, quiet, reaching::Store};
use super::{Abstract, Calls, Effect, Stored, views};
use crate::bytecode::{FieldBase, FieldLookup, Op, Register, RegisterWindow, WideInstruction};
use crate::staged::{Arguments, Invocation, Receiver};
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_stage::Site;

pub(in crate::staged) struct Origin {
    lookup: usize,
    producer: u32,
    pc: usize,
    site: Site,
    receiver: Register,
}

mod elements;
mod post;
pub(in crate::staged) use post::Post;
use elements::Element;

const SETUP: usize = 3;

/// The receiver occupies the first argument in a bare call and a separate
/// register otherwise. Each remaining argument must have its own inert
/// definition, in order, without replacing any part of the method binding.
fn payload(stage: &Abstract, call: Invocation) -> Option<impl ExactSizeIterator<Item = Register>> {
    let Arguments::Window { first, count } = call.arguments else { return None };
    let mut args = RegisterWindow { base: first, count }.registers();
    if stage.bare.is_some() { args.next()?; }
    Some(args)
}

fn constants(args: impl Iterator<Item = Register>, code: &[WideInstruction], rows: &[Option<Snapshot>],
    first: usize, protected: [Register; 3]) -> Option<()> {
    for (at, dst) in (first..).zip(args) {
        let ins = code[at];
        if ins.op() != Op::LoadConst || ins.defined_register()? != dst
            || protected.contains(&dst) || rows.get(at)?.as_ref()?.effect.is_some() { return None }
    }
    Some(())
}

fn receiver_site(stage: &Abstract, row: &Snapshot) -> Option<Site> {
    let Effect::Field { base, access: Access::Read(..), .. } = row.effect? else { return None };
    views::single(stage, base)
}

impl Origin {
    #[cold]
    pub(in crate::staged) fn bind(
        stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        leaders: &crate::bitset::BitSet, pc: usize, invocation: Invocation,
    ) -> Option<Self> {
        let args = payload(stage, invocation)?;
        let lookup_pc = pc.checked_sub(args.len() + 1)?;
        let start = lookup_pc.checked_sub(SETUP - 1)?;
        if (start + 1..=pc).any(|i| leaders.contains(i)) || code[pc].op() != Op::Call { return None }
        let [make, copy, lookup] = code[start..=lookup_pc] else { return None };
        let Effect::Direct(producer) = rows.get(start)?.as_ref()?.effect? else { return None };
        let receiver = Self::resolve(stage, make, copy, lookup, invocation)?;
        let protected = [receiver, copy.defined_register()?, lookup.defined_register()?];
        constants(args, code, rows, lookup_pc + 1, protected)?;
        let site = receiver_site(stage, rows.get(lookup_pc)?.as_ref()?)?;
        Some(Self { lookup: lookup_pc, producer, pc: start, site, receiver })
    }

    fn resolve(stage: &Abstract, make: WideInstruction, copy: WideInstruction, lookup: WideInstruction, invocation: Invocation) -> Option<Register> {
        let receiver = make.defined_register()?;
        if copy.op() != Op::Move || copy.register_b() != receiver || lookup.op() != Op::GetField { return None }
        let alias = copy.defined_register()?;
        let method = lookup.defined_register()?;
        if [alias, receiver].contains(&method) || super::closed::register_call(invocation)? != method { return None }
        let FieldLookup::Atom { base, .. } = lookup.field_lookup()? else { return None };
        if ![receiver, alias].contains(&base.register_index()?) { return None }
        Self::argument(stage, make, invocation, alias)?;
        Some(receiver)
    }

    fn argument(stage: &Abstract, make: WideInstruction, call: Invocation, alias: Register) -> Option<()> {
        if stage.bare.is_some() {
            let Arguments::Window { first, count: 1.. } = call.arguments else { return None };
            (make.op() == Op::Call && first == alias).then_some(())
        } else {
            (make.op() == Op::Construct && call.receiver == Receiver::Register(alias)).then_some(())
        }
    }

    pub(in crate::staged) fn fact(self) -> Stored {
        Stored::Receiver(self.site, self.producer)
    }
}

mod guard;
mod leaf;
pub(in crate::staged) use leaf::nested;
pub(in crate::staged) use guard::EntryPath;

/// The origin is stable before the producer has a summary. Subscribe at
/// the consumer so later refinement never gets lost at the entry join.
pub(in crate::staged) fn entry(
    calls: &Calls, stage: &mut Abstract, path: guard::Prefix<'_>, rows: &[Option<Snapshot>], stored: &[Stored],
) -> Option<(Register, Slot)> {
    let (ins, prefix) = path.code.split_last()?;
    let field = InitialRead::prove(stage, *ins, rows.get(prefix.len())?.as_ref()?, stored)?;
    for (pc, prior) in path.prior(rows) {
        field.preserves(stage, pc, prior, rows[pc].as_ref()?, stored)?;
    }
    stage.watch(super::readers::Location::InitialFields(field.producer));
    let fresh = calls.fresh[field.producer as usize].as_ref()?;
    let slot = fresh.field(stage, field.site, field.atom)?;
    if let Some(child) = views::single(stage, slot) {
        Store::private_field(stage, field.site, field.atom)?;
        stage.plain_indexed_literal(child)?;
        return Some((field.dst, slot));
    }
    let read = super::fresh::Initial {
        site: field.site, atom: field.atom, base: field.base, dst: field.dst, slot,
    };
    Some((field.dst, read.value(stage)?))
}

struct InitialRead {
    producer: u32,
    site: Site,
    atom: Atom,
    base: Slot,
    dst: Register,
}

#[cold]
fn clobbers_receiver(stage: &Abstract, ins: WideInstruction) -> bool {
    stage.bare.is_some() && ins.written_registers().any(|r| r.index() == 0)
}

impl InitialRead {
    #[cold]
    fn preserves(&self, stage: &Abstract, pc: usize, ins: WideInstruction, row: &Snapshot, stored: &[Stored]) -> Option<()> {
        if ins.returns_from_frame() || ins.writes_current_this() { return None }
        if clobbers_receiver(stage, ins) { return None }
        match (ins.op(), row.effect) {
            (Op::GetField, _) if leaf::silent(stage, row) => Some(()),
            (Op::GetField, _) => {
                let read = Self::prove(stage, ins, row, stored)?;
                Store::private_field(stage, read.site, read.atom)
            }
            (Op::LoadConst, None) => Some(()),
            (Op::SetIndex, _) => {
                let write = Store::indexed(stage, pc, ins, row)?;
                (write.site != self.site).then_some(())
            }
            _ => None,
        }
    }

    #[cold]
    fn prove(stage: &Abstract, ins: WideInstruction, row: &Snapshot, stored: &[Stored]) -> Option<Self> {
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
        let FieldLookup::Atom { base: operand, .. } = ins.field_lookup()? else { return None };
        let site = views::single(stage, base)?;
        let producer = leaf::producer(stored, site)?;
        if stage.bare.is_some() {
            if operand.register_index()?.index() != 0 { return None }
        } else if operand != FieldBase::THIS { return None }
        Some(Self { producer, site, atom, base, dst })
    }
}

mod update;
pub(super) use update::Update;

impl Update {
    fn projection(&self, stage: &Abstract, source: &Body<'_>, body: &Solved, pc: usize, receiver: Register) -> Option<Store> {
        let (atom, value) = self.fields.single().or_else(|| {
            let atom = Store::first_field(stage, source, body, pc, receiver)?;
            Some((atom, self.fields.get(atom)?))
        })?;
        Some(Store::returned(pc, self.site, atom, receiver, value))
    }
}

struct Chain {
    origin: Origin,
    method: Atom,
    store: Store,
    element: Option<Element>,
}

impl Chain {
    fn prove(stage: &Abstract, ctx: DecodeContext<'_>, body: &Solved, source: &Body<'_>,
        pc: usize, updates: &[Option<Update>], results: &[Option<observers::PrivateResult>]) -> Option<Self> {
        let Effect::Direct(id) = body.before[pc].as_ref()?.effect? else { return None };
        let update = updates[id as usize].as_ref()?;
        let call = Invocation::of(source.code[pc], ctx)?;
        let origin = Origin::bind(stage, &source.code, &body.before, &body.leaders, pc, call)?;
        if update.element.is_some_and(|e| e.producer != origin.producer) { return None }
        let result = results[origin.producer as usize].as_ref()?;
        if !origin.private(stage, body, result) || origin.site != update.site { return None }
        let Effect::Field { atom: method, .. } = body.before[origin.lookup].as_ref()?.effect? else { return None };
        let store = update.projection(stage, source, body, pc, origin.receiver)?;
        Some(Self { origin, method, store, element: update.element })
    }

    fn private_uses(&self, program: &ResidualProgram, source: &Body<'_>, body: &Solved, read: usize) -> Option<()> {
        let pc = self.store.pc;
        if !source.dead_at(program, body.source, read + 1, self.origin.receiver)
            && source.code[read].defined_register() != Some(self.origin.receiver) { return None }
        for ins in &source.code[self.origin.pc + 1..=pc] {
            let reg = ins.defined_register()?;
            if ins.returns_from_frame() || reg == self.origin.receiver
                || !source.dead_at(program, body.source, pc + 1, reg) { return None }
        }
        Some(())
    }

    fn apply(self, stage: &Abstract, program: &ResidualProgram, source: &Body<'_>, body: &mut Solved,
        readers: &mut super::Readers, index: usize) -> Option<()> {
        // Either write may be unobserved. Require a proven consumer for
        // at least one, then prove the receiver dies at the last such read.
        let pc = self.store.pc;
        let named = self.store.consumer(stage, source, body);
        let path = self.element.and_then(|child| {
            let pair = child.consumer(stage, source, body, self.origin.receiver, named.unwrap_or(pc))?;
            Some((child, pair))
        });
        let last = path.map(|(_, (_, end))| end).or(named)?;
        self.private_uses(program, source, body, last)?;
        if let Some((child, pair)) = path {
            child.retire(stage, readers, (program, source), body, index, pair)?;
        }
        if let Some(read) = named {
            self.store.forward(stage, readers, (program, source), body, (index, read))?;
        }
        self.retire(stage, body, readers, index);
        Some(())
    }

    fn retire(&self, stage: &Abstract, body: &mut Solved, readers: &mut super::Readers, index: usize) {
        for at in self.origin.pc..=self.store.pc {
            body.before[at].as_mut().unwrap().effect = Some(Effect::Virtual);
        }
        readers.retire_lookup(stage, self.origin.site, self.method, (index, self.origin.lookup));
    }
}

impl Origin {
    fn private(&self, stage: &Abstract, body: &Solved, result: &observers::PrivateResult) -> bool {
        match result {
            observers::PrivateResult::Literal(site) => *site == self.site,
            observers::PrivateResult::Constructed(init) => init.owns(stage, body.source, self.pc),
            _ => false,
        }
    }
}

#[cold]
pub(super) fn fold(stage: &Abstract, program: &ResidualProgram, ctx: DecodeContext<'_>, solution: &mut Solution) {
    let quiet = quiet::Quiet::new(stage, program, ctx, &solution.solved);
    let updates = summaries(stage, program, solution, &quiet);
    if updates.iter().all(Option::is_none) { return }
    let results = observers::PrivateResult::summaries(stage, program, ctx, &solution.solved, &quiet);
    let mut changed = false;
    for (index, body) in solution.solved.iter_mut().enumerate() {
        let Some(body) = body else { continue };
        let Some(source) = &solution.bodies[body.source as usize] else { continue };
        for pc in SETUP..source.code.len() {
            let Some(chain) = Chain::prove(stage, ctx, body, source, pc, &updates, &results) else { continue };
            changed |= chain.apply(stage, program, source, body, &mut solution.readers, index).is_some();
        }
    }
    if changed { solution.retain_called(stage); }
}

#[cold]
fn summaries(stage: &Abstract, program: &ResidualProgram, solution: &Solution, quiet: &quiet::Quiet<'_>) -> Vec<Option<Update>> {
    solution.solved.iter().map(|b| {
        let update = Update::prove(stage, program, b.as_ref()?, quiet)?;
        if let Some(element) = update.element {
            element.owned(stage, program, solution.solved.get(element.producer as usize)?.as_ref()?)?;
        }
        Some(update)
    }).collect()
}
