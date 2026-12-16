//! Bind a fresh instance to a direct invocation. Only the argument actually
//! receiving the instance can import its initial fields at method entry.
use super::{Atom, Body, DecodeContext, ResidualProgram, Slot, Solution, Solved, nested, observers, quiet, reaching::Store};
use super::{Abstract, Calls, Effect, Stored, fresh::Fresh, views};
use crate::bytecode::{FieldBase, FieldLookup, Op, Register, WideInstruction};
use crate::staged::{Arguments, Invocation, Receiver};
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_stage::Site;

pub(in crate::staged) struct Origin {
    producer: u32,
    pc: usize,
    site: Site,
    receiver: Register,
}

const SETUP: usize = 3;

impl Origin {
    #[cold]
    pub(in crate::staged) fn bind(
        stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        leaders: &crate::bitset::BitSet, pc: usize, invocation: Invocation,
    ) -> Option<Self> {
        let start = pc.checked_sub(SETUP)?;
        if (start + 1..=pc).any(|i| leaders.contains(i)) || code[pc].op() != Op::Call { return None }
        let [make, copy, lookup] = code[start..pc] else { return None };
        let Effect::Direct(producer) = rows.get(start)?.as_ref()?.effect? else { return None };
        let receiver = Self::resolve(stage, make, copy, lookup, invocation)?;
        let row = rows.get(pc - 1)?.as_ref()?;
        let Effect::Field { base, access: Access::Read(..), .. } = row.effect? else { return None };
        let site = views::single(stage, base)?;
        Some(Self { producer, pc: start, site, receiver })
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
            let Arguments::Window { first, count: 1 } = call.arguments else { return None };
            (make.op() == Op::Call && first == alias).then_some(())
        } else {
            (make.op() == Op::Construct && call.receiver == Receiver::Register(alias)).then_some(())
        }
    }

    pub(in crate::staged) fn fact(self) -> Stored {
        Stored::Receiver(self.site, self.producer)
    }
}

/// The origin is stable before the producer has a summary. Subscribe at
/// the consumer so later refinement never gets lost at the entry join.
pub(in crate::staged) fn entry(
    calls: &Calls, stage: &mut Abstract, ins: WideInstruction, row: &Snapshot, stored: &[Stored],
) -> Option<Register> {
    let field = InitialRead::prove(stage, ins, row, stored)?;
    stage.watch(super::readers::Location::InitialFields(field.producer));
    let missing = match calls.fresh[field.producer as usize].as_ref()? {
        Fresh::Constructed(init) => init.field(field.site, field.atom)?.ty == super::Type::UNDEFINED,
        Fresh::Literal(site, keys) => *site == field.site && keys.contains(&field.atom)
            && stage.initially_absent(field.base, field.site, field.atom),
    };
    missing.then_some(field.dst)
}

struct InitialRead {
    producer: u32,
    site: Site,
    atom: Atom,
    base: Slot,
    dst: Register,
}

impl InitialRead {
    #[cold]
    fn prove(stage: &Abstract, ins: WideInstruction, row: &Snapshot, stored: &[Stored]) -> Option<Self> {
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
        let FieldLookup::Atom { base: operand, .. } = ins.field_lookup()? else { return None };
        let site = views::single(stage, base)?;
        let producer = stored.iter().find_map(|fact| match *fact {
            Stored::Receiver(at, producer) if at == site => Some(producer),
            _ => None,
        })?;
        if stage.bare.is_some() {
            if operand.register_index()?.index() != 0 { return None }
        } else if operand != FieldBase::THIS { return None }
        Some(Self { producer, site, atom, base, dst })
    }
}

/// A method whose only externally observable effect on normal exit is a
/// single write to its receiver. Every supported branch falls through.
struct Update {
    site: Site,
    atom: Atom,
    child: Slot,
}

impl Update {
    #[cold]
    fn prove(stage: &Abstract, program: &ResidualProgram, body: &Solved, quiet: &quiet::Quiet<'_>) -> Option<Self> {
        Self::plain(program, body)?;
        let f = program.function(body.source as usize);
        let mut update = None;
        for (pc, ins) in f.instructions().enumerate() {
            let row = body.before[pc].as_ref()?;
            if ins.returns_from_frame() { return None }
            match (ins.op(), row.effect) {
                (Op::Return, None) => return update,
                (Op::SetField | Op::SetThisFieldStrict, _) if update.is_none() =>
                    update = Some(Self::store(stage, ins, row)?),
                (Op::GetField, _) if pc == 0 => {
                    entry_check(stage, ins, row, body)?;
                }
                (Op::JumpBinaryFalse, Some(Effect::Branch(false))) | (Op::LoadConst, None) => {}
                (Op::Call | Op::LoadCapture, _) if quiet.admits(pc, ins, row) => {}
                _ => return None,
            }
            if stage.bare.is_some() && ins.written_registers().any(|r| r.index() == 0) { return None }
        }
        None
    }

    fn plain(program: &ResidualProgram, body: &Solved) -> Option<()> {
        let f = program.function(body.source as usize);
        if !f.handlers.is_empty() || f.kind.is_async() || f.kind.is_generator()
            || body.exits.abrupt.is_some() || !body.edge_checks.is_empty()
            || f.rest || f.arguments_slot.is_some() { return None }
        Some(())
    }

    fn store(stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> Option<Self> {
        let Effect::Field { base, atom, access: Access::Store(src) } = row.effect? else { return None };
        if stage.bare.is_some() {
            if ins.op() != Op::SetField || ins.register_b().index() != 0 { return None }
        } else if ins.op() != Op::SetThisFieldStrict { return None }
        let site = views::single(stage, base)?;
        Store::private_field(stage, site, atom)?;
        let child = row.slots[src.index()];
        views::single(stage, child)?;
        Some(Self { site, atom, child })
    }
}

fn entry_check(stage: &Abstract, ins: WideInstruction, row: &Snapshot, body: &Solved) -> Option<()> {
    let frame = body.entries.first()?.as_ref()?;
    let field = InitialRead::prove(stage, ins, row, &frame.stored)?;
    Store::private_field(stage, field.site, field.atom)?;
    (body.normal_result(0, ins, field.dst)?.ty == super::Type::UNDEFINED).then_some(())
}

struct Chain {
    origin: Origin,
    method: Atom,
    store: Store,
}

impl Chain {
    fn prove(stage: &Abstract, ctx: DecodeContext<'_>, body: &Solved, source: &Body<'_>,
        pc: usize, updates: &[Option<Update>], results: &[Option<observers::PrivateResult>]) -> Option<Self> {
        let Effect::Direct(id) = body.before[pc].as_ref()?.effect? else { return None };
        let update = updates[id as usize].as_ref()?;
        let call = Invocation::of(source.code[pc], ctx)?;
        let origin = Origin::bind(stage, &source.code, &body.before, &body.leaders, pc, call)?;
        let result = results[origin.producer as usize].as_ref()?;
        if !origin.private(stage, body, result) || origin.site != update.site { return None }
        let Effect::Field { atom: method, .. } = body.before[pc - 1].as_ref()?.effect? else { return None };
        let store = Store::returned(pc, update.site, update.atom, origin.receiver, update.child);
        Some(Self { origin, method, store })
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
        let read = self.store.consumer(stage, source, body)?;
        self.private_uses(program, source, body, read)?;
        let pc = self.store.pc;
        nested::consume(stage, readers, (program, source), body, (index, read), self.store.child)?;
        for at in (self.origin.pc..=pc).chain([read]) {
            body.before[at].as_mut().unwrap().effect = Some(Effect::Virtual);
        }
        readers.retire_read(self.origin.site, self.method, (index, pc - 1));
        if let Some(link) = stage.objects.links.get(&self.origin.site)
            && let Some(parent) = views::single(stage, *link)
        {
            readers.retire_read(parent, self.method, (index, pc - 1));
        }
        Some(())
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
    let updates: Vec<_> = solution.solved.iter().map(|b| Update::prove(stage, program, b.as_ref()?, &quiet)).collect();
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
