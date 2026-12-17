//! A store establishes a fact about one receiver instance, not every
//! instance of its allocation site. Keep it only along a straight-line
//! path through rows known to preserve that receiver and its field.
use super::{Abstract, Atom, Body, Effect, ResidualProgram, Slot, Solved, views};
use crate::bytecode::{FieldLookup, Op, Register, WideInstruction};
use crate::staged::abstract_frame::{Access, Registers, Snapshot};
use crate::staged::abstract_host::HostObject;
use crate::staged::abstract_keys::ANY_KEY;
use crate::staged::abstract_objects::{ELEMENTS, Position};
use crate::staged::abstract_stage::Site;

mod path;
mod initial;
use path::Path;

/// Only a matched store and read may supply a scalar. Keep the proof
/// attached until the last live alias has been checked for retirement.
pub(in crate::staged) struct Forward {
    pub(super) store: Store,
    pub(super) path: Option<Path>,
    dst: Register,
}

impl Forward {
    pub(in crate::staged) fn apply(&self, slots: &mut Registers) {
        slots[self.dst.index()] = self.store.value;
    }
}

pub(in crate::staged) struct Reaching {
    pending: Option<Store>,
    start: usize,
}

#[derive(Clone, Copy, PartialEq)]
enum Cell {
    Named(Atom),
    Indexed(i32),
}

#[derive(Clone, Copy, PartialEq)]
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
        if !Self::field_write(ins.op()) {
            return None;
        }
        let Effect::Field { base, atom, access: Access::Store(source) } = row.effect? else { return None };
        let receiver = ins.register_b();
        let site = views::single(stage, base)?;
        // A reaching write can narrow a later read before the site-wide
        // join widens it. Keep the whole slot. Only exact_int may turn
        // this fact into a constant when the read is retired.
        let value = *row.slots.get(source.index())?;
        if value.ty.is_int32() && stage.literal_keys(site).is_some() {
            Self::own_literal(stage, site, atom)?;
        } else {
            Self::private_field(stage, site, atom)?;
            Self::value_at(stage, row, source)?;
        }
        Some(Self { pc, site, cell: Cell::Named(atom), receiver, value })
    }

    /// A singleton numeric key can already have been refined into a field.
    /// Recheck that refinement against the current shape before forwarding.
    fn element(stage: &Abstract, row: &Snapshot, index: i32) -> Option<(Site, Option<Slot>)> {
        match row.effect? {
            Effect::Element { base, write, .. } => Some((views::single(stage, base)?, write)),
            Effect::Field { base, atom: ELEMENTS, access } => {
                let site = views::single(stage, base)?;
                if stage.single_element(site)? != i64::from(index) { return None }
                let write = match access {
                    Access::Store(src) => Some(*row.slots.get(src.index())?),
                    Access::Read(..) => None,
                };
                Some((site, write))
            }
            _ => None,
        }
    }

    pub(super) fn indexed(stage: &Abstract, pc: usize, ins: WideInstruction, row: &Snapshot) -> Option<Self> {
        if !stage.closed() || stage.escaped() { return None }
        let index = super::fresh::exact_int(row.slots[ins.register_c().index()])?.as_int()?;
        let (site, Some(value)) = Self::element(stage, row, index)? else { return None };
        stage.plain_indexed_literal(site)?;
        super::fresh::exact_int(value)?;
        Some(Self { pc, site, cell: Cell::Indexed(index), receiver: ins.register_b(), value })
    }

    fn field_write(op: Op) -> bool {
        matches!(op, Op::SetField | Op::SetFieldStrict)
    }

    fn may_project(&self, op: Op) -> bool {
        self.indexed_cell() && (matches!(op, Op::GetField | Op::Binary) || Self::field_write(op))
    }

    fn indexed_cell(&self) -> bool {
        matches!(self.cell, Cell::Indexed(_))
    }

    pub(super) fn dependency(&self) -> Atom {
        match self.cell {
            Cell::Named(atom) => atom,
            Cell::Indexed(_) => crate::staged::abstract_objects::ELEMENTS,
        }
    }

    pub(super) fn value_at(stage: &Abstract, row: &Snapshot, source: Register) -> Option<Slot> {
        let value = *row.slots.get(source.index())?;
        if super::fresh::exact_int(value).is_none() { views::single(stage, value)?; }
        Some(value)
    }

    /// The field must be present on this literal even when a lookup
    /// could otherwise follow a redirect.
    pub(super) fn own_literal(stage: &Abstract, site: Site, atom: Atom) -> Option<()> {
        if !stage.closed() || stage.escaped() || stage.objects.cells.contains_key(&(site, ANY_KEY)) {
            return None;
        }
        (stage.objects.definite.contains(&(site, atom))
            && stage.private_fields(site)?.contains(&atom)).then_some(())
    }

    pub(super) fn private_field(stage: &Abstract, site: Site, atom: Atom) -> Option<()> {
        if !stage.closed() || stage.escaped() || !stage.data_field(site, atom)
            || stage.objects.cells.contains_key(&(site, ANY_KEY))
            || stage.objects.released.contains(site as usize) { return None }
        if !stage.typed_table(site) {
            let Position::Construction(..) = stage.sites[site as usize].0 else {
                return Self::own_literal(stage, site, atom);
            };
            let link = *stage.objects.links.get(&site)?;
            if !stage.private_prototype(link, views::single(stage, link)?) { return None }
        }
        Some(())
    }

    pub(super) fn returned(pc: usize, site: Site, atom: Atom, receiver: Register, value: Slot) -> Self {
        Self { pc, site, cell: Cell::Named(atom), receiver, value }
    }

    /// The first observable receiver read selects the last reaching definition.
    /// Both selection and retirement stop at the same alias and control barriers.
    pub(super) fn first_field(stage: &Abstract, source: &Body<'_>, body: &Solved, start: usize,
        receiver: Register, site: Site) -> Option<(usize, Atom, Register)> {
        for pc in start + 1..source.code.len() {
            if body.leaders.contains(pc) { return None }
            let row = body.before[pc].as_ref()?;
            let ins = source.code[pc];
            if let Some((atom, dst)) = Self::receiver_read(stage, ins, row, receiver, site) {
                return Some((pc, atom, dst))
            }
            if ins.op() == Op::Move || !Self::preserves(receiver, stage, ins, row) { return None }
        }
        None
    }

    pub(super) fn matches(&self, stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> Option<Register> {
        if let Cell::Indexed(index) = self.cell {
            if ins.op() != Op::GetIndex { return None }
            let (site, None) = Self::element(stage, row, index)? else { return None };
            if site != self.site { return None }
            let key = row.slots[ins.operand_c().register_index()?.index()];
            return (super::fresh::exact_int(key)?.as_int()? == index).then_some(ins.register_a());
        }
        let (atom, dst) = Self::receiver_read(stage, ins, row, self.receiver, self.site)?;
        (self.cell == Cell::Named(atom)).then_some(dst)
    }

    pub(super) fn receiver_read(stage: &Abstract, ins: WideInstruction, row: &Snapshot, receiver: Register, site: Site)
        -> Option<(Atom, Register)> {
        let Effect::Field { base, atom, access: Access::Read(dst, _) } = row.effect? else { return None };
        let FieldLookup::Atom { base: field, .. } = ins.field_lookup()? else { return None };
        (ins.op() == Op::GetField && field.register_index()? == receiver
            && views::single(stage, base)? == site).then_some((atom, dst))
    }

    #[cold]
    fn preserved(&self, stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> bool {
        Self::preserves(self.receiver, stage, ins, row)
    }

    #[cold]
    pub(in crate::staged) fn preserves(receiver: Register, stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> bool {
        if ins.written_registers().any(|r| r == receiver) { return false }
        match (ins.op(), row.effect) {
            (Op::LoadName, None) => stage.closed() && !stage.escaped(),
            (Op::LoadConst | Op::Move, None)
            | (Op::LoadEnvLocal | Op::LoadCapture, Some(Effect::Environment { write: false, .. })) => true,
            (Op::GetField, Some(Effect::Field { base, atom, access: Access::Read(..) })) =>
                views::single(stage, base).is_some_and(|site| {
                    matches!(stage.host(site), Some(HostObject::Globals | HostObject::Console))
                        && stage.unmodified_field(site, atom).is_some()
                }),
            _ => false,
        }
    }
}

fn allocation(stage: &Abstract, site: Site, owner: u32, block: std::ops::Range<usize>) -> Option<usize> {
    let Position::Allocation(source, at) = stage.sites[site as usize].0 else { return None };
    let pc = at as usize;
    (source == owner && block.contains(&pc)).then_some(pc)
}

impl Reaching {
    pub(in crate::staged) fn new(start: usize) -> Self { Self { start, pending: None } }

    pub(super) fn enter(&mut self, pc: usize, linear: impl FnOnce() -> bool) {
        self.start = pc;
        if self.pending.is_some() && !linear() { self.pending = None }
    }

    pub(in crate::staged) fn step(
        &mut self, stage: &Abstract, owner: u32, pc: usize, code: &[WideInstruction], rows: &[Option<Snapshot>],
    ) -> Option<Forward> {
        let ins = code[pc];
        let row = rows.get(pc)?.as_ref()?;
        if let Some(store) = self.pending.take() {
            if let Some(dst) = store.matches(stage, ins, row) {
                let path = if store.indexed_cell() {
                    Some(Path::prove(&store, stage, owner, self.start..pc, code, rows)?)
                } else { None };
                return Some(Forward { store, dst, path });
            }
            // A field projection can provide a different register for the
            // same object. Path::prove checks every intervening use.
            if store.preserved(stage, ins, row) || store.may_project(ins.op()) {
                self.pending = Some(store);
                return None;
            }
        }
        self.pending = Store::prove(stage, pc, ins, row);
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
