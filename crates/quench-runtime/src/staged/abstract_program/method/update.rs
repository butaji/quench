use super::{Abstract, Body, Register, Access, Effect, Element, InitialRead, Op, ResidualProgram, Site, Slot, Snapshot, Solved, Store, WideInstruction, clobbers_receiver, quiet, views};

/// Private cell effects on a normal exit. An element belongs to a distinct
/// allocation reached through an unmodified field of the same receiver.
#[derive(Clone, PartialEq)]
pub(in crate::staged::abstract_program) struct Update {
    pub(super) site: Site,
    pub(super) fields: super::super::fresh::Fields,
    pub(super) element: Option<Element>,
}

impl Update {
    #[cold]
    pub(super) fn prove(stage: &Abstract, program: &ResidualProgram, body: &Solved, quiet: &quiet::Quiet<'_>) -> Option<Self> {
        Self::plain(program, body)?;
        let f = program.function(body.source as usize);
        let mut update = None;
        let mut element = None;
        let selected = super::guard::selected(quiet.context, &body.before);
        for (pc, ins) in f.instructions().enumerate().filter(selected) {
            let row = body.before[pc].as_ref()?;
            if ins.returns_from_frame() { return None }
            match (ins.op(), row.effect) {
                (Op::Return, None) => return update,
                (Op::SetField | Op::SetThisFieldStrict, _) =>
                    update = Some(Self::store(stage, ins, row, element, update)?),
                (Op::SetIndex, _) if element.is_none() && update.is_none() =>
                    element = Some(Element::prove(stage, program, body, pc, ins, row)?),
                (Op::GetField, _) => entry_check(stage, pc, ins, row, body, update.as_ref())?,
                _ if silent(stage, body, quiet, pc, ins, row) => {}
                _ => return None,
            }
            if clobbers_receiver(stage, ins) { return None }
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

    fn extend(previous: Option<Self>, site: Site, element: Option<Element>, atom: super::Atom, value: Slot) -> Option<Self> {
        if let Some(child) = element {
            if previous.is_some() || child.parent != site || child.field == atom { return None }
            super::super::fresh::exact_int(value)?;
        }
        let result = previous.unwrap_or_else(|| Self { site, fields: Default::default(), element });
        (result.site == site).then_some(result)
    }

    pub(super) fn receiver_store(stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> Option<(Site, super::Atom, Slot)> {
        let Effect::Field { base, atom, access: Access::Store(src) } = row.effect? else { return None };
        if stage.bare.is_some() {
            if ins.op() != Op::SetField || ins.register_b().index() != 0 { return None }
        } else if ins.op() != Op::SetThisFieldStrict { return None }
        let site = views::single(stage, base)?;
        Store::private_field(stage, site, atom)?;
        Some((site, atom, Store::value_at(stage, row, src)?))
    }

    fn store(stage: &Abstract, ins: WideInstruction, row: &Snapshot, element: Option<Element>, previous: Option<Self>) -> Option<Self> {
        let (site, atom, value) = Self::receiver_store(stage, ins, row)?;
        let mut result = Self::extend(previous, site, element, atom, value)?;
        result.fields.define(atom, value);
        Some(result)
    }
}

fn silent(stage: &Abstract, body: &Solved, quiet: &quiet::Quiet<'_>, pc: usize, ins: WideInstruction, row: &Snapshot) -> bool {
    match (ins.op(), row.effect) {
        (Op::Move, None) => !ins.writes_current_this() && super::super::fresh::exact_int(row.slots[ins.register_b().index()]).is_some(),
        (Op::MakeObjectLiteral, None) => quiet::literal(stage, body, pc, ins).is_some(),
        (Op::JumpBinaryFalse, Some(Effect::Branch(false))) | (Op::LoadConst, None) => true,
        (Op::Call | Op::LoadCapture | Op::Binary, _) => quiet.admits(pc, ins, row),
        _ => false,
    }
}

fn entry_check(stage: &Abstract, pc: usize, ins: WideInstruction, row: &Snapshot, body: &Solved, update: Option<&Update>) -> Option<()> {
    if update.is_none() && super::leaf::silent(stage, row) { return Some(()) }
    let frame = body.entries.first()?.as_ref()?;
    let field = InitialRead::prove(stage, ins, row, &frame.stored)?;
    if update.is_some_and(|u| u.site != field.site || u.fields.get(field.atom).is_some()) { return None }
    Store::private_field(stage, field.site, field.atom)?;
    let value = body.normal_result(pc, ins, field.dst)?;
    if let Some(site) = views::single(stage, value) { return stage.plain_indexed_literal(site) }
    (value.ty == super::super::Type::UNDEFINED || super::super::fresh::exact_int(value).is_some()).then_some(())
}

impl Update {
    pub(super) fn projection(&self, stage: &Abstract, source: &Body<'_>, body: &Solved, pc: usize, receiver: Register) -> Option<Store> {
        let (atom, value) = self.fields.single().or_else(|| {
            let atom = Store::first_field(stage, source, body, pc, receiver)?;
            Some((atom, self.fields.get(atom)?))
        })?;
        Some(Store::returned(pc, self.site, atom, receiver, value))
    }
}

impl InitialRead {
    pub(super) fn sibling(&self, stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> Option<()> {
        let (site, atom, _) = Update::receiver_store(stage, ins, row)?;
        (site == self.site && atom != self.atom).then_some(())
    }
}
