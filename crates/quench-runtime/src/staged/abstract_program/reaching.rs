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

/// The intermediate child disappears with its consumer. A scalar
/// lookup instead reuses the input that initialized the field.
pub(in crate::staged) enum CopyEffect {
    Child { pc: usize, consumer: usize, store: Store },
    Operand { pc: usize, consumer: usize, lookup: Option<(Site, Atom)> },
    Sibling(Store),
    Owner(Store),
    Write { pc: usize, site: Site },
    Payload { make: usize, input: Register },
    Bound { pc: usize, input: Register, atom: Atom },
}

impl CopyEffect {
    /// A private data field has no lookup effects. Its scalar need not
    /// be constant when its only user is an unobserved indexed store.
    pub(in crate::staged) fn operand(stage: &Abstract, pc: usize, consumer: usize,
        ins: WideInstruction, row: &Snapshot) -> Option<Self> {
        if ins.op() != Op::GetField || ins.returns_from_frame() { return None }
        let Effect::Field { base, atom, access: Access::Read(..) } = row.effect? else { return None };
        let site = views::single(stage, base)?;
        Store::own_literal(stage, site, atom)?;
        Store::private_field(stage, site, atom)?;
        Some(Self::Operand { pc, consumer, lookup: Some((site, atom)) })
    }
}

/// Only a matched store and read may supply a scalar. Keep the proof
/// attached until the last live alias has been checked for retirement.
pub(in crate::staged) enum Forward {
    Stored { store: Store, path: Option<Path>, dst: Register },
    Indexed { site: Site, write: usize, dst: Register, value: Slot, effect: Option<Effect>, reads: Vec<CopyEffect> },
}

impl Forward {
    pub(in crate::staged) fn identity(stage: &Abstract, read: WideInstruction, row: &Snapshot,
        write: usize, store: &Snapshot, counter: Register, destination: &Snapshot, child: Option<Store>, reads: Vec<CopyEffect>) -> Option<Self> {
        let site = Self::private_cell(stage, row, store, child)?;
        let Effect::Element { base, write: Some(_), .. } = destination.effect? else { return None };
        let target = views::single(stage, base)?;
        if target == site { return None }
        stage.plain_indexed_literal(target)?;
        let value = row.slots[counter.index()];
        Some(Self::Indexed { site, write, dst: read.register_a(), value, reads, effect: Some(Effect::Alias(counter)) })
    }

    fn private_cell(stage: &Abstract, row: &Snapshot, store: &Snapshot, child: Option<Store>) -> Option<Site> {
        if !stage.closed() || stage.escaped() { return None }
        let Effect::Element { base, write: None, .. } = row.effect? else { return None };
        let site = Store::reached_site(stage, base, child)?;
        stage.plain_indexed_literal(site)?;
        let Effect::Element { base, write: Some(_), .. } = store.effect? else { return None };
        (views::single(stage, base)? == site).then_some(site)
    }

    pub(in crate::staged) fn field(stage: &Abstract, read: WideInstruction, rows: &[Option<Snapshot>],
        pc: usize, write: usize, receiver: Register, block: std::ops::Range<usize>,
        child: Option<Store>, mut reads: Vec<CopyEffect>, code: &[WideInstruction],
        context: crate::staged::DecodeContext<'_>, proofs: Option<&super::Proofs>) -> Option<Self> {
        let Effect::Field { base, atom, access: Access::Read(..) } = rows[pc].as_ref()?.effect? else { return None };
        let site = Store::reached_site(stage, base, child)?;
        stage.plain_indexed_literal(site)?;
        let Effect::Element { base, write: Some(_), .. } = rows[write].as_ref()?.effect? else { return None };
        if views::single(stage, base)? != site { return None }
        if reads.iter().any(|effect| matches!(effect, CopyEffect::Write { site: target, .. } if *target != site)) {
            return None
        }
        let (make, _, input) = Self::payload(stage, site, Some(atom), receiver, block, rows, code, context, proofs)?;
        let value = rows[make].as_ref()?.slots[input.index()];
        reads.push(CopyEffect::Payload { make, input });
        Some(Self::Indexed { site, write, dst: read.register_a(), value, reads, effect: Some(Effect::Alias(receiver)) })
    }

    pub(super) fn payload(stage: &Abstract, site: Site, atom: Option<Atom>, receiver: Register,
        block: std::ops::Range<usize>, rows: &[Option<Snapshot>], code: &[WideInstruction],
        context: crate::staged::DecodeContext<'_>, proofs: Option<&super::Proofs>) -> Option<(usize, Atom, Register)> {
        // Locate the actual definition in this activation. A callee's
        // allocation pc belongs to a different register file.
        let make = block.rev().find(|&pc| code[pc].written_registers().any(|r| r == receiver))?;
        let ins = code[make];
        if ins.defined_register()? != receiver { return None }
        let (key, input) = if ins.op() == Op::Call {
            proofs?.payload(site, ins, rows[make].as_ref()?, context)?
        } else {
            let Position::Allocation(_, at) = stage.sites[site as usize].0 else { return None };
            if make != at as usize { return None }
            let mut fields = stage.literal_inputs(site)?;
            let field = fields.next()?;
            if fields.next().is_some() { return None }
            field
        };
        if atom.is_some_and(|a| a != key) { return None }
        let value = rows[make].as_ref()?.slots[input.index()];
        if !value.ty.is_int32() { return None }
        Some((make, key, input))
    }

    /// An identity fill supplies the observed index itself. Reuse the
    /// scalar retirement path, including its check for other observers.
    pub(in crate::staged) fn filled(stage: &Abstract, read: WideInstruction, row: &Snapshot,
        write: usize, store: &Snapshot, covered: std::ops::RangeInclusive<i64>, child: Option<Store>, reads: Vec<CopyEffect>) -> Option<Self> {
        let site = Self::private_cell(stage, row, store, child)?;
        let key = read.operand_c().register_index()?;
        let value = row.slots[key.index()];
        let range = value.ty.int_range().filter(crate::typed_ir::IntRange::fits_int32)?;
        if !covered.contains(&range.min) || !covered.contains(&range.max) { return None }
        let effect = super::fresh::exact_int(value).map_or(Effect::Alias(key), Effect::Constant);
        Some(Self::Indexed { site, write, dst: read.register_a(), value, reads, effect: Some(effect) })
    }

    pub(in crate::staged) fn apply(&self, slots: &mut Registers) {
        match self {
            Self::Stored { dst, store, .. } => slots[dst.index()] = store.value,
            Self::Indexed { dst, value, .. } => slots[dst.index()] = *value,
        }
    }

    /// Follow both receivers to a single fresh allocation in this block.
    /// A site alone can denote multiple instances across loop iterations.
    fn indexed(stage: &Abstract, owner: u32, start: usize, pc: usize, code: &[WideInstruction],
        rows: &[Option<Snapshot>]) -> Option<Self> {
        if !stage.closed() || stage.escaped() { return None }
        let read = code[pc];
        let before = rows[pc].as_ref()?;
        let Effect::Element { base, write: None, .. } = before.effect? else { return None };
        let site = views::single(stage, base)?;
        stage.plain_indexed_literal(site)?;
        let born = allocation(stage, site, owner, start..pc)?;
        let mut receiver = read.register_b();
        let key = read.operand_c().register_index()?;
        let index = before.slots[key.index()];
        if !index.ty.is_int32() { return None }
        let fixed = super::fresh::exact_int(index);
        for write in (born + 1..pc).rev() {
            let ins = code[write];
            let row = rows[write].as_ref()?;
            if ins.returns_from_frame() { return None }
            if ins.op() != Op::SetIndex {
                if ins.op() == Op::Move && ins.register_a() == receiver {
                    receiver = ins.register_b();
                } else if !Store::preserves(receiver, stage, ins, row)
                    && !(ins.op() == Op::MakeObjectLiteral && ins.register_a() != receiver)
                { return None }
                if fixed.is_none() && ins.written_registers().any(|r| r == key) { return None }
                continue
            }
            let Effect::Element { base, write: Some(value), .. } = row.effect? else { return None };
            if views::single(stage, base)? != site
                || !value.ty.is_int32() { return None }
            // Both registers must be copies of this allocation, even
            // when the temporary used by the store has been reused.
            let mut stored = ins.register_b();
            for at in (born + 1..write).rev() {
                let prior = code[at];
                if prior.op() == Op::SetIndex {
                    let base = rows[at].as_ref()?.slots[prior.register_b().index()];
                    if views::single(stage, base)? == site { return None }
                }
                for reg in [&mut stored, &mut receiver] {
                    if prior.written_registers().any(|r| r == *reg) {
                        if prior.op() != Op::Move { return None }
                        *reg = prior.register_b();
                    }
                }
            }
            if stored != code[born].register_a() || receiver != stored { return None }
            let old = row.slots[ins.register_c().index()];
            if let Some(k) = fixed {
                if super::fresh::exact_int(old)? != k { return None }
            } else if ins.register_c() != key || !old.ty.is_int32() { return None }
            let effect = if let Some(number) = super::fresh::exact_int(value) {
                Some(Effect::Constant(number))
            } else {
                let mut src = ins.register_a();
                // Compose the previous forwarded load before a temporary
                // holding its result is reused by the next consumer.
                if write > start && code[write - 1].defined_register() == Some(src)
                    && let Some(Effect::Alias(origin)) = rows[write - 1].as_ref()?.effect
                {
                    src = origin;
                }
                // The slot fact survives register reuse. Only a live
                // source can replace the read in the residual program.
                code[write + 1..pc].iter().all(|i| !i.written_registers().any(|r| r == src))
                    .then_some(Effect::Alias(src))
            };
            return Some(Self::Indexed { site, write, dst: read.register_a(), value, reads: Vec::new(), effect })
        }
        None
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
    /// A reaching field definition selects one member of the global
    /// join. Without a local proof the join itself must be a singleton.
    pub(in crate::staged) fn reached_site(stage: &Abstract, base: Slot, child: Option<Self>) -> Option<Site> {
        let Some(store) = child else { return views::single(stage, base) };
        let site = views::single(stage, store.value)?;
        stage.sites(base.value).contains(&site).then_some(site)
    }

    /// The immediately preceding literal is the reaching definition.
    /// The caller proves straight-line control between these two rows.
    pub(in crate::staged) fn literal_scalar(stage: &Abstract, pc: usize, code: &[WideInstruction],
        rows: &[Option<Snapshot>]) -> Option<(Atom, Register)> {
        Self::scalar_from(stage, pc.checked_sub(1)?, pc, code, rows)
    }

    /// The caller has discharged intervening control and temporary reads.
    pub(in crate::staged) fn scalar_from(stage: &Abstract, at: usize, pc: usize, code: &[WideInstruction],
        rows: &[Option<Snapshot>]) -> Option<(Atom, Register)> {
        let make = code[at];
        if !matches!(make.op(), Op::MakeObject2 | Op::MakeObjectLiteral)
            || make.returns_from_frame() || rows[at].as_ref()?.effect.is_some() { return None }
        let receiver = make.defined_register()?;
        let row = rows[pc].as_ref()?;
        let site = views::single(stage, row.slots[receiver.index()])?;
        let (atom, _) = Self::receiver_read(stage, code[pc], row, receiver, site)?;
        let input = Self::unique_input(stage, site, atom)?;
        if input == receiver || !rows[at].as_ref()?.slots[input.index()].ty.is_int32() { return None }
        Some((atom, input))
    }

    pub(super) fn unique_input(stage: &Abstract, site: Site, atom: Atom) -> Option<Register> {
        Self::private_field(stage, site, atom)?;
        let mut inputs = stage.literal_inputs(site)?.filter(|&(key, _)| key == atom);
        let (_, input) = inputs.next()?;
        inputs.next().is_none().then_some(input)
    }

    /// A literal defines all fields together. Select its unique reference
    /// input without treating the whole allocation as a removable write.
    pub(in crate::staged) fn literal_child(stage: &Abstract, pc: usize, make: WideInstruction,
        row: &Snapshot, after: &Snapshot) -> Option<(Self, Register)> {
        if make.returns_from_frame() || row.effect.is_some() { return None }
        let receiver = make.defined_register()?;
        let site = views::single(stage, after.slots[receiver.index()])?;
        let mut child = None;
        for (atom, input) in stage.literal_inputs(site)? {
            let value = row.slots[input.index()];
            if value.ty.is_int32() { continue }
            if child.is_some() || views::single(stage, value)? == site { return None }
            if stage.literal_keys(site)?.iter().filter(|&&key| key == atom).count() != 1 { return None }
            Self::private_field(stage, site, atom)?;
            child = Some((Self::returned(pc, site, atom, receiver, value), input));
        }
        child
    }

    /// Prove the initialization independently of which alias is read.
    /// A later lookup must still match this receiver and key.
    pub(in crate::staged) fn child(stage: &Abstract, pc: usize, init: WideInstruction,
        row: &Snapshot) -> Option<Self> {
        if init.op() != Op::SetField { return None }
        Self::prove(stage, pc, init, row)
    }

    /// An own integer assignment to another cell of the same private
    /// record cannot change the published reference.
    pub(in crate::staged) fn sibling(self, stage: &Abstract, pc: usize, ins: WideInstruction,
        row: &Snapshot) -> Option<Self> {
        let other = Self::child(stage, pc, ins, row)?;
        if other.receiver != self.receiver || other.site != self.site || other.cell == self.cell
            || !other.value.ty.is_int32() || stage.objects.links.contains_key(&other.site) { return None }
        Self::own_literal(stage, other.site, other.dependency())?;
        Self::private_field(stage, other.site, other.dependency())?;
        Some(other)
    }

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

    /// Preserving a named field needs a plain integer store. Forwarding
    /// that store into an indexed read additionally needs an exact key.
    pub(in crate::staged) fn integer_write(stage: &Abstract, ins: WideInstruction, row: &Snapshot, child: Option<Self>) -> Option<(Site, Slot)> {
        if ins.op() != Op::SetIndex || !row.slots[ins.register_c().index()].ty.is_int32() { return None }
        let (site, value) = Self::plain_write(stage, ins, row, child)?;
        value.ty.is_int32().then_some((site, value))
    }

    /// The key and receiver determine whether assignment runs guest code.
    /// Dropping an unobserved cell needs no representation for its payload.
    pub(super) fn plain_write(stage: &Abstract, ins: WideInstruction, row: &Snapshot, child: Option<Self>) -> Option<(Site, Slot)> {
        if !stage.closed() || stage.escaped() || ins.op() != Op::SetIndex || ins.returns_from_frame() { return None }
        let key = row.slots[ins.register_c().index()];
        if !stage.plain_element_key(key.ty) { return None }
        let (site, value) = match row.effect? {
            Effect::Element { base, write: Some(value), .. } => (Self::reached_site(stage, base, child)?, value),
            _ => {
                let (site, value) = Self::element(stage, row, super::fresh::exact_int(key)?.as_int()?)?;
                (site, value?)
            }
        };
        stage.plain_indexed_literal(site)?;
        Some((site, value))
    }

    /// A single-cell initializer publishes the same buffer on the
    /// fallthrough edge. The publication itself remains observable.
    pub(super) fn published_cell(stage: &Abstract, body: &Solved, code: &[WideInstruction], pc: usize) -> Option<Site> {
        let write = *code.get(pc)?;
        let publish = *code.get(pc + 1)?;
        if write.op() != Op::SetIndex || !Self::field_write(publish.op()) || body.leaders.contains(pc + 1) {
            return None
        }
        let Effect::Field { access: Access::Store(src), .. } = body.before[pc + 1].as_ref()?.effect? else { return None };
        if src != write.register_b() { return None }
        let row = body.before[pc].as_ref()?;
        let (site, _) = Self::plain_write(stage, write, row, None)?;
        super::fresh::exact_int(row.slots[write.register_c().index()])?;
        Some(site)
    }

    pub(super) fn indexed(stage: &Abstract, pc: usize, ins: WideInstruction, row: &Snapshot) -> Option<Self> {
        let (site, value) = Self::integer_write(stage, ins, row, None)?;
        let index = super::fresh::exact_int(row.slots[ins.register_c().index()])?.as_int()?;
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
        (stage.objects.definite(site, atom)
            && stage.private_fields(site)?.contains(&atom)).then_some(())
    }

    /// Only an initialized own cell can carry a named integer fact
    /// across delegation. Indexed accesses still require plain storage.
    pub(super) fn argument_field(stage: &Abstract, site: Site, atom: Atom) -> Option<()> {
        if stage.objects.links.contains_key(&site) {
            if stage.aliases_elements(atom) { return None }
            Self::own_literal(stage, site, atom)?;
        } else {
            stage.plain_indexed_literal(site)?;
        }
        Self::private_field(stage, site, atom)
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

    pub(in crate::staged) fn matches(&self, stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> Option<Register> {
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

    /// An ordinary data read can observe a store without changing the
    /// argument. Keep the read live and subscribe to its structure proof.
    pub(super) fn preserves_argument(receiver: Register, stage: &mut Abstract, ins: WideInstruction, row: &Snapshot) -> bool {
        if Self::preserves(receiver, stage, ins, row) { return true }
        matches!((ins.op(), row.effect),
            (Op::GetField, Some(Effect::Field { base, atom, access: Access::Read(..) }))
                if !ins.written_registers().any(|r| r == receiver) && stage.plain_field_read(base, atom))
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

    /// A selected fallthrough can make the preceding assignment the
    /// unique source for a nullable field, even across a block boundary.
    pub(in crate::staged) fn initialized(
        stage: &Abstract, pc: usize, code: &[WideInstruction], rows: &[Option<Snapshot>],
        linear: impl FnOnce() -> bool,
    ) -> Option<(Register, Slot)> {
        let at = pc.checked_sub(1)?;
        if !Store::field_write(code[at].op()) { return None }
        let store = Store::prove(stage, at, code[at], rows.get(at)?.as_ref()?)?;
        let dst = store.matches(stage, code[pc], rows.get(pc)?.as_ref()?)?;
        linear().then_some((dst, store.value))
    }

    pub(super) fn enter(&mut self, pc: usize, linear: impl FnOnce() -> bool) {
        self.start = pc;
        if self.pending.is_some() && !linear() { self.pending = None }
    }

    pub(in crate::staged) fn step(
        &mut self, stage: &Abstract, owner: u32, pc: usize, code: &[WideInstruction], rows: &[Option<Snapshot>],
    ) -> Option<Forward> {
        let ins = code[pc];
        let row = rows.get(pc)?.as_ref()?;
        if ins.op() == Op::GetIndex
            && let Some(proof) = Forward::indexed(stage, owner, self.start, pc, code, rows)
        {
            self.pending = None;
            return Some(proof)
        }
        if let Some(store) = self.pending.take() {
            if let Some(dst) = store.matches(stage, ins, row) {
                let path = if store.indexed_cell() {
                    Some(Path::prove(&store, stage, owner, self.start..pc, code, rows)?)
                } else { None };
                return Some(Forward::Stored { store, dst, path });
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
