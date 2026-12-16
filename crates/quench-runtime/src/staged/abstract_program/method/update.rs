use super::{Abstract, Body, Register, Access, Effect, Element, InitialRead, Op, ResidualProgram, Site, Slot, Snapshot, Solved, Store, WideInstruction, clobbers_receiver, quiet, views};

/// Private cell effects on a normal exit. An element belongs to a distinct
/// allocation reached through a proven definition on that receiver.
#[derive(Clone, PartialEq)]
pub(in crate::staged::abstract_program) struct Update {
    pub(super) site: Site,
    pub(super) fields: super::super::fresh::Fields,
    pub(super) element: Option<Element>,
}

impl Update {
    #[cold]
    pub(super) fn prove(stage: &Abstract, program: &ResidualProgram, body: &Solved, quiet: &quiet::Quiet<'_>, proofs: &quiet::Proofs) -> Option<Self> {
        Self::plain(program, body)?;
        let f = program.function(body.source as usize);
        let mut update = None;
        let mut element = None;
        for (pc, ins) in super::guard::selected(quiet.context, &body.before, f.instructions()) {
            let row = body.before[pc].as_ref()?;
            if ins.returns_from_frame() { return None }
            match (ins.op(), row.effect) {
                (Op::Return, None) => return Self::finish(stage, program, body, quiet, update?, element),
                (Op::SetField | Op::SetThisFieldStrict, _) =>
                    update = Some(Self::store(stage, ins, row, element, update)?),
                (Op::SetIndex, _) if element.is_none() =>
                    element = Some(Element::prove(stage, program, body, pc, ins, row)?),
                (Op::GetField, _) => entry_check(stage, pc, ins, row, body, update.as_ref())?,
                _ if proofs.admits(ins, row) || silent(stage, body, quiet, pc, ins, row) => {}
                _ => return None,
            }
            if clobbers_receiver(stage, ins) { return None }
        }
        None
    }

    /// Constructor ownership is checked against the producer at retirement.
    /// A method-local allocation must already be private on this exit.
    fn finish(stage: &Abstract, program: &ResidualProgram, body: &Solved, quiet: &quiet::Quiet<'_>, mut update: Self, element: Option<Element>) -> Option<Self> {
        let Some(mut child) = element else { return Some(update) };
        if child.parent != update.site { return None }
        if let Some(object) = update.fields.get(child.field) {
            if views::single(stage, object)? != child.store.site { return None }
            child.assigned(stage, program, body, quiet)?;
            child.definition = super::leaf::Definition::Assigned(object);
        }
        update.element = Some(child);
        Some(update)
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
            if child.parent != site || child.field == atom { return None }
            super::super::fresh::exact_int(value)?;
        }
        let result = previous.unwrap_or_else(|| Self { site, fields: Default::default(), element: None });
        (result.site == site).then_some(result)
    }

    pub(super) fn is_store(op: Op) -> bool { matches!(op, Op::SetField | Op::SetThisFieldStrict) }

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
    if super::leaf::silent(stage, row) { return Some(()) }
    let frame = body.entries.first()?.as_ref()?;
    let field = InitialRead::prove(stage, ins, row, &frame.stored)?;
    Store::private_field(stage, field.site, field.atom)?;
    let value = body.normal_result(pc, ins, field.dst)?;
    if let Some(update) = update {
        if update.site != field.site { return None }
        if let Some(written) = update.fields.get(field.atom) {
            if written != value { return None }
            return stage.plain_indexed_literal(views::single(stage, written)?)
        }
    }
    if let Some(site) = views::single(stage, value) { return stage.plain_indexed_literal(site) }
    (value.ty == super::super::Type::UNDEFINED || super::super::fresh::exact_int(value).is_some()).then_some(())
}

impl Update {
    pub(super) fn projection(&self, stage: &Abstract, source: &Body<'_>, body: &Solved, pc: usize, receiver: Register) -> Option<Store> {
        let (atom, value) = self.fields.single().or_else(|| {
            let atom = Store::first_field(stage, source, body, pc, receiver)?;
            Some((atom, self.fields.get(atom)?))
        })?;
        // The parent load belongs to the indexed projection if its child is read.
        if self.element.is_some_and(|e| e.field == atom) { return None }
        Some(Store::returned(pc, self.site, atom, receiver, value))
    }
}
