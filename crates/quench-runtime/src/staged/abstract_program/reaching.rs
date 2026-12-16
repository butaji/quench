//! A store establishes a fact about one receiver instance, not every
//! instance of its allocation site. Keep it only along a straight-line
//! path through rows known to preserve that receiver and its field.
use super::{Abstract, Atom, Body, Effect, ResidualProgram, Slot, Solved, views};
use crate::bytecode::{FieldLookup, Op, Register, WideInstruction};
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_host::HostObject;
use crate::staged::abstract_keys::ANY_KEY;
use crate::staged::abstract_objects::Position;
use crate::staged::abstract_stage::Site;

#[derive(Default)]
pub(in crate::staged) struct Reaching(Option<Store>);

#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Named(Atom),
    Indexed(i32),
}

pub(in crate::staged) struct Store {
    pub(super) pc: usize,
    pub(super) site: Site,
    cell: Cell,
    receiver: Register,
    pub(in crate::staged) value: Slot,
}

impl Store {
    fn prove(stage: &Abstract, pc: usize, ins: WideInstruction, row: &Snapshot) -> Option<Self> {
        if ins.returns_from_frame() { return None }
        if ins.op() == Op::SetIndex { return Self::indexed(stage, pc, ins, row) }
        if !matches!(ins.op(), Op::SetField | Op::SetFieldStrict) {
            return None;
        }
        let Effect::Field { base, atom, access: Access::Store(source) } = row.effect? else { return None };
        let value = Self::value_at(stage, row, source)?;
        let receiver = ins.register_b();
        let site = views::single(stage, base)?;
        Self::private_field(stage, site, atom)?;
        Some(Self { pc, site, cell: Cell::Named(atom), receiver, value })
    }

    fn indexed(stage: &Abstract, pc: usize, ins: WideInstruction, row: &Snapshot) -> Option<Self> {
        let Effect::Element { base, write: Some(value), .. } = row.effect? else { return None };
        let site = views::single(stage, base)?;
        if !stage.closed() || stage.escaped() { return None }
        stage.plain_indexed_literal(site)?;
        super::fresh::exact_int(value)?;
        let index = super::fresh::exact_int(row.slots[ins.register_c().index()])?.as_int()?;
        Some(Self { pc, site, cell: Cell::Indexed(index), receiver: ins.register_b(), value })
    }

    pub(super) fn indexed_cell(&self) -> bool {
        matches!(self.cell, Cell::Indexed(_))
    }

    pub(super) fn dependency(&self) -> Atom {
        match self.cell {
            Cell::Named(atom) => atom,
            Cell::Indexed(_) => crate::staged::abstract_objects::ELEMENTS,
        }
    }

    /// An indexed write may disappear with the allocation only if the
    /// register stays private for its entire lifetime, including aliases.
    pub(super) fn local_owner(&self, stage: &Abstract, program: &ResidualProgram, source: &Body<'_>,
        body: &Solved, read: usize) -> Option<usize> {
        let Cell::Indexed(_) = self.cell else { return None };
        let Position::Allocation(owner, at) = stage.sites[self.site as usize].0 else { return None };
        let start = at as usize;
        if owner != body.source || start >= self.pc || source.code[start].op() != Op::MakeObjectLiteral
            || source.code[start].defined_register()? != self.receiver { return None }
        if source.code[read].defined_register() != Some(self.receiver)
            && !source.dead_at(program, owner, read + 1, self.receiver) { return None }
        self.isolated(stage, source, body, start, read)?;
        Some(start)
    }

    fn isolated(&self, stage: &Abstract, source: &Body<'_>, body: &Solved, start: usize, read: usize) -> Option<()> {
        for pc in start + 1..=read {
            if body.leaders.contains(pc) { return None }
            if pc == self.pc || pc == read { continue }
            let ins = source.code[pc];
            if ins.op() == Op::Move || !self.preserved(stage, ins, body.before[pc].as_ref()?) { return None }
        }
        Some(())
    }

    pub(super) fn value_at(stage: &Abstract, row: &Snapshot, source: Register) -> Option<Slot> {
        let value = *row.slots.get(source.index())?;
        if super::fresh::exact_int(value).is_none() { views::single(stage, value)?; }
        Some(value)
    }

    pub(super) fn private_field(stage: &Abstract, site: Site, atom: Atom) -> Option<()> {
        if !stage.closed() || stage.escaped() || !stage.data_field(site, atom)
            || stage.objects.cells.contains_key(&(site, ANY_KEY))
            || stage.objects.released.contains(site as usize) { return None }
        if !stage.typed_table(site) {
            let Position::Construction(..) = stage.sites[site as usize].0 else { return None };
            let link = *stage.objects.links.get(&site)?;
            if !stage.private_prototype(link, views::single(stage, link)?) { return None }
        }
        Some(())
    }

    pub(super) fn returned(pc: usize, site: Site, atom: Atom, receiver: Register, value: Slot) -> Self {
        Self { pc, site, cell: Cell::Named(atom), receiver, value }
    }

    pub(super) fn consumer(&self, stage: &Abstract, source: &super::Body<'_>, body: &super::Solved) -> Option<usize> {
        for pc in self.pc + 1..source.code.len() {
            if body.leaders.contains(pc) { return None }
            let row = body.before[pc].as_ref()?;
            let ins = source.code[pc];
            if self.matches(stage, ins, row).is_some() { return Some(pc) }
            // A copy may keep the receiver live after the read.
            if ins.op() == Op::Move || !self.preserved(stage, ins, row) { return None }
        }
        None
    }

    fn matches(&self, stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> Option<Register> {
        if let Cell::Indexed(index) = self.cell {
            let Effect::Element { base, write: None, .. } = row.effect? else { return None };
            if ins.op() != Op::GetIndex || ins.operand_b().register_index()? != self.receiver
                || views::single(stage, base)? != self.site { return None }
            let key = row.slots[ins.operand_c().register_index()?.index()];
            return (super::fresh::exact_int(key)?.as_int()? == index).then_some(ins.register_a());
        }
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
        let FieldLookup::Atom { base: field, .. } = ins.field_lookup()? else { return None };
        (ins.op() == Op::GetField && field.register_index()? == self.receiver && self.cell == Cell::Named(atom)
            && views::single(stage, base)? == self.site).then_some(dst)
    }

    #[cold]
    fn preserved(&self, stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> bool {
        if ins.written_registers().any(|r| r == self.receiver) { return false }
        match (ins.op(), row.effect) {
            (Op::LoadConst | Op::Move, None)
            | (Op::LoadEnvLocal | Op::LoadCapture, Some(Effect::Environment { write: false, .. })) => true,
            (Op::GetField, Some(Effect::Field { base, access: Access::Read(..), .. })) =>
                matches!(stage.host_value(base), Some(HostObject::Globals)),
            _ => false,
        }
    }
}

impl Reaching {
    pub(super) fn pending(&self) -> bool { self.0.is_some() }

    pub(in crate::staged) fn step(
        &mut self, stage: &Abstract, pc: usize, ins: WideInstruction, row: &Snapshot,
    ) -> Option<(Store, Register)> {
        if let Some(store) = self.0.take() {
            if let Some(dst) = store.matches(stage, ins, row) {
                return Some((store, dst));
            }
            if store.preserved(stage, ins, row) {
                self.0 = Some(store);
                return None;
            }
        }
        self.0 = Store::prove(stage, pc, ins, row);
        None
    }
}

#[cold]
pub(super) fn last_virtual_use(
    program: &ResidualProgram, source: &Body<'_>, body: &Solved, pc: usize, reg: Register,
) -> Option<usize> {
    let mut stored = false;
    for at in pc + 1..source.code.len() {
        let ins = source.code[at];
        if !super::prepared::linear(program, source, body, at) || ins.returns_from_frame() { return None }
        let row = body.before[at].as_ref()?;
        stored |= eliminated_use(program, body, ins, row, reg)?;
        if ins.written_registers().any(|r| r == reg) { return None }
        if stored && source.dead_at(program, body.source, at + 1, reg) { return Some(at) }
    }
    None
}

fn independent(program: &ResidualProgram, body: &Solved, ins: WideInstruction, reg: Register) -> bool {
    use crate::compile::liveness::{RegisterSet, transfer};
    if u32::from(program.function(body.source as usize).registers) > RegisterSet::BITS { return false }
    let (reads, _) = transfer(ins, program, &program.field_sites, &program.superinstructions);
    !reads.contains(reg.index())
}

fn eliminated_use(
    program: &ResidualProgram, body: &Solved, ins: WideInstruction, row: &Snapshot, reg: Register,
) -> Option<bool> {
    match (ins.op(), row.effect) {
        (Op::SetField | Op::SetFieldStrict, Some(Effect::Virtual)) =>
            Some([ins.register_a(), ins.register_b()].contains(&reg)),
        (Op::GetField, Some(Effect::Constant(_))) =>
            Some(matches!(ins.field_lookup()?, FieldLookup::Atom { base, .. } if base.register_index() == Some(reg))),
        (Op::Binary | Op::GetField, _) if independent(program, body, ins, reg) => Some(false),
        (_, Some(Effect::Virtual)) | (Op::JumpBinaryFalse, Some(Effect::Branch(false))) => Some(false),
        (Op::LoadConst, None) | (Op::LoadEnvLocal | Op::LoadCapture,
            Some(Effect::Environment { write: false, .. })) => Some(false),
        _ => None,
    }
}
