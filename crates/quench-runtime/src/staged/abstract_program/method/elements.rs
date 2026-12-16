//! An indexed effect can leave a method only through a proven child of
//! its receiver. Site equality alone does not establish that ownership.
use super::{Abstract, Access, Atom, Body, Effect, FieldLookup, InitialRead, Op, Register, ResidualProgram, Site, Snapshot, Solved, Store, WideInstruction, views};
use crate::staged::abstract_objects::Position;
use super::leaf::Definition;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Element {
    pub(super) producer: u32,
    pub(super) definition: Definition,
    pub(super) parent: Site,
    pub(super) field: Atom,
    pub(super) store: Store,
}

impl Element {
    #[cold]
    pub(super) fn prove(stage: &Abstract, program: &ResidualProgram, body: &Solved, pc: usize,
        ins: WideInstruction, row: &Snapshot) -> Option<Self> {
        let store = Store::indexed(stage, pc, ins, row)?;
        let base = ins.register_b();
        let f = program.function(body.source as usize);
        let def = (0..pc).rev().find(|&at| f.instruction_at(at).written_registers().any(|r| r == base))?;
        let load = f.instruction_at(def);
        let entry = body.entries.first()?.as_ref()?;
        let read = InitialRead::prove(stage, load, body.before[def].as_ref()?, &entry.stored)?;
        if read.dst != base || read.site == store.site { return None }
        // A write after loading the base could redirect the caller's path.
        for prior in body.before[def + 1..pc].iter().flatten() {
            if matches!(prior.effect, Some(Effect::Field { atom, access: Access::Store(_), .. }) if atom == read.atom) {
                return None
            }
        }
        Some(Self { producer: read.producer, definition: Definition::Entry, parent: read.site, field: read.atom, store })
    }

    /// A call is an allocation edge only when its exact result supplies the
    /// private field. A site can name multiple invocations of the builder.
    #[cold]
    pub(super) fn assigned(&self, stage: &Abstract, program: &ResidualProgram, body: &Solved,
        quiet: &super::quiet::Quiet<'_>) -> Option<()> {
        let Position::Allocation(owner, _) = stage.sites[self.store.site as usize].0 else { return None };
        if owner == body.source { return self.owned(stage, program, body) }
        let f = program.function(body.source as usize);
        let store = body.before[..self.store.pc].iter().rposition(|row| {
            matches!(row.as_ref().and_then(|r| r.effect),
                Some(Effect::Field { atom, access: Access::Store(_), .. }) if atom == self.field)
        })?;
        let pc = store.checked_sub(1)?;
        let Some(Effect::Direct(id)) = body.before[pc].as_ref()?.effect else { return None };
        let call = f.instruction_at(pc);
        if call.op() != Op::Call || body.leaders.contains(store) || !quiet.builds(id as usize) { return None }
        let child = call.defined_register()?;
        self.initial_store(stage, body, store, child)
    }

    #[cold]
    pub(super) fn owned(&self, stage: &Abstract, program: &ResidualProgram, body: &Solved) -> Option<()> {
        let Position::Allocation(owner, at) = stage.sites[self.store.site as usize].0 else { return None };
        if owner != body.source { return None }
        let f = program.function(owner as usize);
        let child = allocated(f.instruction_at(at as usize))?;
        for pc in at as usize + 1..body.before.len() {
            let ins = f.instruction_at(pc);
            body.before[pc].as_ref()?;
            if body.leaders.contains(pc) { return None }
            if super::Update::is_store(ins.op()) {
                return self.initial_store(stage, body, pc, child);
            }
            if ins.op() == Op::MakeObjectLiteral {
                return self.initial_literal(stage, ins, body.normal_result(pc, ins, ins.defined_register()?)?, child);
            }
            if ins.op() != Op::LoadConst || ins.defined_register()? == child { return None }
        }
        None
    }

    #[cold]
    fn initial_store(&self, stage: &Abstract, body: &Solved, pc: usize, child: Register) -> Option<()> {
        let row = body.before[pc].as_ref()?;
        // The fresh allocation must supply the final definition too.
        for later in body.before[pc + 1..].iter().flatten() {
            if let Some(Effect::Field { atom, access: Access::Store(_), .. }) = later.effect
                && atom == self.field { return None }
        }
        let Effect::Field { base, atom, access: Access::Store(src) } = row.effect? else { return None };
        (src == child && atom == self.field && views::single(stage, base)? == self.parent).then_some(())
    }

    #[cold]
    fn initial_literal(&self, stage: &Abstract, ins: WideInstruction, parent: super::Slot, child: Register) -> Option<()> {
        let keys = stage.literal_keys(self.parent)?;
        let index = keys.iter().position(|&k| k == self.field)?;
        if keys[index + 1..].contains(&self.field) { return None }
        (views::single(stage, parent)? == self.parent && ins.register_b().index() + index == child.index()).then_some(())
    }

    pub(super) fn projection(&self, stage: &Abstract, ins: WideInstruction, row: &Snapshot, receiver: Register) -> Option<Register> {
        let FieldLookup::Atom { base: operand, .. } = ins.field_lookup()? else { return None };
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
        (ins.op() == Op::GetField && operand.register_index()? == receiver && self.field == atom
            && views::single(stage, base)? == self.parent).then_some(dst)
    }

    #[cold]
    pub(super) fn consumer(&self, stage: &Abstract, source: &Body<'_>, body: &Solved, receiver: Register, after: usize)
        -> Option<(usize, usize)> {
        let load = after + 1;
        if body.leaders.contains(load) || source.code[after].defined_register()? == receiver { return None }
        let child = self.projection(stage, *source.code.get(load)?, body.before[load].as_ref()?, receiver)?;
        for pc in load + 1..source.code.len() {
            let ins = source.code[pc];
            if body.leaders.contains(pc) || ins.returns_from_frame() { return None }
            if ins.op() == Op::LoadConst && ins.defined_register()? != child { continue }
            if ins.operand_b().register_index()? != child { return None }
            self.store.matches(stage, ins, body.before[pc].as_ref()?)?;
            return Some((load, pc));
        }
        None
    }

    pub(super) fn retire(&self, stage: &Abstract, readers: &mut super::super::Readers,
        pair: (&ResidualProgram, &Body<'_>), body: &mut Solved, index: usize, (load, read): (usize, usize)) -> Option<()> {
        let (program, source) = pair;
        let child = source.code[load].defined_register()?;
        if source.code[read].defined_register() != Some(child)
            && !source.dead_at(program, body.source, read + 1, child) { return None }
        self.store.forward(stage, readers, pair, body, (index, read))?;
        body.before[load].as_mut()?.effect = Some(Effect::Virtual);
        readers.retire_read(self.parent, self.field, (index, load));
        Some(())
    }
}

fn allocated(ins: WideInstruction) -> Option<Register> {
    if ins.op() != Op::MakeObjectLiteral { return None }
    ins.defined_register()
}
