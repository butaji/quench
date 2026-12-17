use super::{Abstract, Access, Effect, Element, InitialRead, Op, ResidualProgram, Site, Slot, Snapshot, Solved, Store, WideInstruction, clobbers_receiver, quiet, views};

/// Private cell effects on a normal exit. An element belongs to a distinct
/// allocation reached through a proven definition on that receiver.
#[derive(Clone, PartialEq)]
pub(in crate::staged::abstract_program) struct Update {
    pub(super) site: Site,
    pub(super) fields: super::super::fresh::Fields,
    pub(super) element: Option<Element>,
}

impl Update {
    /// A proven exit is an overlay on this invocation's own definitions.
    /// A write always shadows the initializer, even if its value is unknown.
    pub(super) fn field(&self, stage: &Abstract, atom: super::Atom, initial: Option<&super::super::fresh::Fresh>) -> Option<Slot> {
        if let Some(value) = self.fields.get(atom) { return Some(value) }
        Store::private_field(stage, self.site, atom)?;
        let value = initial?.field(stage, self.site, atom)?;
        super::super::fresh::exact_int(value)?;
        Some(value)
    }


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
        let (site, atom, src) = Self::receiver_target(stage, ins, row)?;
        Some((site, atom, Store::value_at(stage, row, src)?))
    }

    fn receiver_target(stage: &Abstract, ins: WideInstruction, row: &Snapshot) -> Option<(Site, super::Atom, super::Register)> {
        let Effect::Field { base, atom, access: Access::Store(src) } = row.effect? else { return None };
        if stage.bare.is_some() {
            if ins.op() != Op::SetField || ins.register_b().index() != 0 { return None }
        } else if ins.op() != Op::SetThisFieldStrict { return None }
        let site = views::single(stage, base)?;
        Store::private_field(stage, site, atom)?;
        Some((site, atom, src))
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
    (value.ty.is_subtype(super::super::Type::NULLISH) || super::super::fresh::exact_int(value).is_some()).then_some(())
}

/// A conditional exit can be composed with itself only after proving its
/// entry predicate and that the written value makes that predicate false.
pub(super) enum Transfer {
    Once(Update),
    Initialize { write: Update, base: Slot, missing: super::super::Type },
}

impl Transfer {
    pub(super) fn update(&self) -> &Update {
        match self {
            Self::Once(write) | Self::Initialize { write, .. } => write,
        }
    }

    pub(super) fn initialized(&self, stage: &mut Abstract, fresh: &super::super::fresh::Fresh) -> Option<super::Atom> {
        let Self::Initialize { write, base, missing } = self else { return None };
        let (atom, _) = write.fields.single()?;
        let super::super::fresh::Fresh::Literal(site, _) = fresh else { return None };
        if *site != write.site { return None }
        let seed = fresh.field(stage, *site, atom)?;
        if !seed.ty.is_subtype(*missing) { return None }
        if stage.typed_table(*site) && !stage.initially_absent(*base, *site, atom) { return None }
        Some(atom)
    }

    /// An absence guard and its fresh child form one transfer.
    /// Leave the continuation to the consumer. It may read another field.
    pub(super) fn prefix(stage: &Abstract, code: &[WideInstruction], rows: &[Option<Snapshot>],
        quiet: &quiet::Quiet<'_>) -> Option<(Self, usize)> {
        let ctx = quiet.context;
        use crate::staged::{Comparison, Operation};
        use super::super::Type;
        let &[read, branch, ..] = code else { return None };
        if read.op() != Op::GetField || branch.op() != Op::JumpBinaryFalse { return None }
        let (base, atom, dst) = InitialRead::receiver(stage, read, rows[0].as_ref()?)?;
        let site = views::single(stage, base)?;
        if dst.index() <= usize::from(stage.bare.is_some()) { return None }
        let Operation::CompareJump { comparison, left, right, .. } =
            Operation::<(), ()>::decode(branch, ctx)? else { return None };
        let constant = if left.register_index() == Some(dst) { right }
            else if right.register_index() == Some(dst) { left } else { return None };
        let value = ctx.constant(usize::from(constant.constant_index()?))?.immediate()?;
        let kind = crate::staged::compare::nullish_of(value)?;
        let missing = match comparison {
            Comparison::Equality { strict: false, negated: false } => Type::NULLISH,
            Comparison::Equality { strict: true, negated: false }
            | Comparison::ValueEquality { negated: false } => Type::language(kind),
            _ => return None,
        };
        let join = branch.jump_target() as usize;
        let mut child = None;
        let mut installed = None;
        for (pc, &ins) in code.get(..join)?.iter().enumerate().skip(2) {
            let row = rows.get(pc)?.as_ref()?;
            if ins.returns_from_frame() || ins.writes_current_this() || clobbers_receiver(stage, ins) { return None }
            // A builder and a literal both produce a private child. Require
            // the actual result register to reach the install, even when a
            // second invocation could return a record from the same site.
            if child.is_some_and(|(_, reg)| ins.written_registers().any(|r| r == reg)) { return None }
            match (ins.op(), row.effect) {
                (Op::LoadConst | Op::LoadCapture, _) if quiet::local(ins, row) => {}
                (Op::MakeObjectLiteral, None | Some(Effect::EmptyRecord(_)))
                | (Op::Call, Some(Effect::Direct(_))) if child.is_none() => {
                    if ins.op() == Op::Call && !quiet.admits(pc, ins, row) { return None }
                    let dst = ins.defined_register()?;
                    let result = *rows.get(pc + 1)?.as_ref()?.slots.get(dst.index())?;
                    let at = views::single(stage, result)?;
                    stage.plain_indexed_literal(at)?;
                    child = Some((at, dst));
                }
                (Op::SetField | Op::SetThisFieldStrict, _) if installed.is_none() => {
                    let write = Update::store(stage, ins, row, None, None)?;
                    let (key, value) = write.fields.single()?;
                    let (at, dst) = child?;
                    if write.site != site || key != atom || ins.register_a() != dst
                        || views::single(stage, value)? != at { return None }
                    installed = Some(write);
                }
                _ => return None,
            }
        }
        Some((Self::Initialize { write: installed?, base, missing }, join))
    }

    #[cold]
    pub(super) fn conditional(stage: &Abstract, program: &ResidualProgram, body: &Solved,
        code: &[WideInstruction], quiet: &quiet::Quiet<'_>) -> Option<Self> {
        Update::plain(program, body)?;
        let (transfer, join) = Self::prefix(stage, code, &body.before, quiet)?;
        for (pc, &ins) in code.iter().enumerate().skip(join) {
            let row = body.before[pc].as_ref()?;
            if ins.returns_from_frame() || ins.writes_current_this() || clobbers_receiver(stage, ins) { return None }
            match (ins.op(), row.effect) {
                (Op::LoadConst, None) => {}
                (Op::Return, None) => return Some(transfer),
                _ => return None,
            }
        }
        None
    }

    /// A write to another own field can coexist with the initialization.
    /// Keep the continuation intact, including every increment and return.
    fn independent(&self, stage: &Abstract, quiet: &quiet::Quiet<'_>, code: &[WideInstruction],
        body: &Solved, join: usize, method: super::Atom) -> Option<()> {
        let site = self.update().site;
        let (field, _) = self.update().fields.single()?;
        let mut written = false;
        for (pc, &ins) in code.iter().enumerate().skip(join) {
            let row = body.before[pc].as_ref()?;
            if ins.returns_from_frame() || ins.writes_current_this() || clobbers_receiver(stage, ins) { return None }
            match (ins.op(), row.effect) {
                (Op::GetField, _) => {
                    let (base, atom, _) = InitialRead::receiver(stage, ins, row)?;
                    if views::single(stage, base)? != site || atom == field { return None }
                    Store::own_literal(stage, site, atom)?;
                }
                (Op::Binary, _) if quiet.admits(pc, ins, row) => {}
                (Op::SetField | Op::SetThisFieldStrict, _) => {
                    let (owner, atom, src) = Update::receiver_target(stage, ins, row)?;
                    if owner != site || [field, method].contains(&atom) || !row.slots[src.index()].ty.is_int32() { return None }
                    Store::own_literal(stage, site, atom)?;
                    written = true;
                }
                (Op::LoadConst, None) => {}
                (Op::Return, None) if written => return Some(()),
                _ => return None,
            }
        }
        None
    }

    /// First discharge a covered consumer, if any. Only an unobserved
    /// initialization may disappear. Its temporaries must die at the join.
    pub(super) fn discard(stage: &mut Abstract, program: &ResidualProgram, ctx: super::DecodeContext<'_>,
        solution: &mut super::Solution, index: usize) -> Option<()> {
        let body = solution.solved[index].as_ref()?;
        let source = solution.bodies[body.source as usize].as_ref()?;
        let code = &source.code;
        let (transfer, join) = Self::prefix(stage, code, &body.before, &quiet::Quiet::live(ctx, &solution.proofs))?;
        Update::plain(program, body)?;
        let site = transfer.update().site;
        let (producer, method) = body.entries.first()?.as_ref()?.stored.iter().find_map(|s| match *s {
            super::Stored::CountedReceiver { site: at, producer, method, .. } if at == site => Some((producer, method)),
            _ => None,
        })?;
        let atom = transfer.initialized(stage, solution.fresh[producer as usize].as_ref()?)?;
        if code[..join].iter().flat_map(|ins| ins.written_registers())
            .any(|reg| !source.dead_at(program, body.source, join, reg)) { return None }
        let readers = &mut solution.readers;
        if let Some((caller, load)) = readers.other_read(site, atom, (index, 0)) {
            if caller == index || atom == method { return None }
            transfer.independent(stage, &quiet::Quiet::live(ctx, &solution.proofs), code, body, join, method)?;
            let caller_body = solution.solved[caller].as_mut()?;
            let caller_source = solution.bodies[caller_body.source as usize].as_ref()?;
            let pc = load + 1;
            caller_source.code.get(pc)?;
            let visit = caller_source.covered_visit(stage, ctx, &caller_body.before, pc)?;
            let super::Stored::CountedReceiver { site: parent, producer: make, method: name, .. } = visit.origin else { return None };
            if visit.id as usize != index || (parent, make, name) != (site, producer, method)
                || visit.load != load || !program.function(caller_body.source as usize).handlers.is_empty()
            { return None }
            if stage.bare.is_none() { Store::own_literal(stage, site, method)?; }
            let read = transfer.update().covered_read(stage, program, caller_source, caller_body,
                visit.exit, load, visit.receiver)?;
            if read.end() != pc { return None }
            read.retire(readers, caller_body, caller);
        }
        if !readers.sole_read(site, atom, (index, 0)) { return None }
        let body = solution.solved[index].as_mut()?;
        readers.retire_lookup(stage, site, atom, (index, 0));
        body.before[0].as_mut()?.effect = Some(Effect::Virtual);
        body.before[1].as_mut()?.effect = Some(Effect::Branch(true));
        body.before[2..join].fill_with(|| None);
        Some(())
    }
}
