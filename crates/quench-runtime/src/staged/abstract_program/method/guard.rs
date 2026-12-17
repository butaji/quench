use super::{DecodeContext, Effect, Op, Snapshot, WideInstruction};
use crate::compile::aot_facts::Blocks;

/// A decided branch is removable only when evaluating it cannot invoke
/// a conversion or an equality hook.
#[derive(Clone, Copy)]
enum Transfer {
    Jump,
    Absence,
    Equality([super::Register; 2]),
    Integers([Option<super::Register>; 2]),
}

impl Transfer {
    fn decode(context: DecodeContext<'_>, ins: WideInstruction) -> Option<Self> {
        use crate::staged::{Comparison, Operation};
        if ins.op() == Op::Jump { return Some(Self::Jump) }
        if ins.op() != Op::JumpBinaryFalse { return None }
        let Operation::CompareJump { comparison, left, right, .. } = Operation::<(), ()>::decode(ins, context)? else { return None };
        match comparison {
            Comparison::Relation { .. } => {
                let integer = |operand: crate::bytecode::Operand| {
                    if let Some(reg) = operand.register_index() { return Some(Some(reg)) }
                    context.constant(usize::from(operand.constant_index()?))?.immediate()?.as_int()?;
                    Some(None)
                };
                Some(Self::Integers([integer(left)?, integer(right)?]))
            }
            Comparison::Equality { .. } | Comparison::ValueEquality { .. } => {
                let Some(index) = left.constant_index().or_else(|| right.constant_index()) else {
                    return Some(Self::Equality([left.register_index()?, right.register_index()?]))
                };
                let value = context.constant(usize::from(index))?.immediate()?;
                (value.is_null() || value.is_undefined()).then_some(Self::Absence)
            }
            _ => None,
        }
    }

    fn decision(self, row: &Snapshot) -> Option<bool> {
        let silent = match self {
            Self::Jump => return row.effect.is_none().then_some(true),
            Self::Equality([a, b]) => row.slots[a.index()].ty.is_subtype(super::super::Type::NULLISH)
                || row.slots[b.index()].ty.is_subtype(super::super::Type::NULLISH),
            Self::Absence => true,
            Self::Integers(inputs) => inputs.into_iter().flatten().all(|r| row.slots[r.index()].ty.is_int32()),
        };
        let Effect::Branch(taken) = row.effect? else { return None };
        silent.then_some(taken)
    }
}

/// A backedge may bring a later receiver state into its loop. After the
/// last such edge, a prefix is usable only if the selected path bypasses
/// every backedge. A live backward transfer is still rejected by the reader.
#[derive(Clone, Copy)]
pub(in crate::staged) struct EntryPath { stop: usize, resume: usize }

impl EntryPath {
    /// A decided, silent entry transfer preserves both the receiver
    /// and its arguments. Share the selected start with the exit proof.
    pub(in crate::staged) fn start(stage: &super::Abstract, context: DecodeContext<'_>, rows: &[Option<Snapshot>],
        code: impl Iterator<Item = WideInstruction>) -> Option<usize> {
        let mut start = 0;
        // A chain of own reads into temporary registers is transparent
        // through each decided transfer. Keep the argument live.
        let mut end = 0;
        for (pc, ins) in selected(context, rows, code) {
            if pc != end { start = pc }
            if ins.op() != Op::GetField || ins.register_a().index() <= usize::from(stage.bare.is_some()) {
                break
            }
            match rows.get(pc).and_then(Option::as_ref).and_then(|row| row.effect) {
                Some(Effect::Constant(_)) => {}
                Some(Effect::Field { base, atom, access: super::Access::Read(..) })
                    if super::views::single(stage, base)
                        .and_then(|site| super::Store::own_literal(stage, site, atom)).is_some() => {}
                _ => break,
            }
            end = pc + 1;
        }
        Some(start)
    }

    #[cold]
    pub(in crate::staged) fn prepare(blocks: &Blocks, code: &[WideInstruction], context: DecodeContext<'_>, handlers: bool) -> Self {
        let end = blocks.ranges.first().map_or(0, |entry| entry.end);
        if handlers || end == 0 || Transfer::decode(context, code[end - 1]).is_none() {
            return Self { stop: end, resume: code.len() }
        }
        let mut path = Self { stop: code.len(), resume: 0 };
        for (from, targets) in blocks.targets.iter().enumerate() {
            for &to in targets {
                if to <= from {
                    path.stop = path.stop.min(blocks.ranges[to].start);
                    path.resume = blocks.ranges[from].end;
                }
            }
        }
        path
    }

    pub(in crate::staged) fn at<'a>(self, pc: usize, code: &'a [WideInstruction], context: DecodeContext<'a>) -> Option<Prefix<'a>> {
        (pc < self.stop || pc >= self.resume).then(|| Prefix { code: &code[..=pc], context })
    }
}

#[derive(Clone, Copy)]
pub(in crate::staged) struct Prefix<'a> {
    pub(super) code: &'a [WideInstruction],
    pub(super) context: DecodeContext<'a>,
}

impl Prefix<'_> {
    pub(super) fn prior<'a>(&'a self, rows: &'a [Option<Snapshot>]) -> impl Iterator<Item = (usize, WideInstruction)> + 'a {
        let end = self.code.len() - 1;
        selected(self.context, &rows[..end], self.code[..end].iter().copied())
    }
}

pub(super) fn successor(context: DecodeContext<'_>, ins: WideInstruction, row: &Snapshot, pc: usize) -> Option<usize> {
    let taken = Transfer::decode(context, ins)?.decision(row)?;
    Some(if taken { ins.jump_target() as usize } else { pc + 1 })
}

/// Both packed function bodies and already widened prefixes seek directly
/// to the next proven row. No decoding or cache hints for a skipped arm.
pub(super) fn selected<'a>(context: DecodeContext<'a>, rows: &'a [Option<Snapshot>],
    code: impl Iterator<Item = WideInstruction> + 'a) -> impl Iterator<Item = (usize, WideInstruction)> + 'a {
    let mut code = code.enumerate();
    let mut skip = 0;
    std::iter::from_fn(move || loop {
        let (pc, ins) = code.nth(std::mem::take(&mut skip))?;
        if let Some(target) = rows[pc].as_ref().and_then(|row| successor(context, ins, row, pc)) {
            if (pc + 1..=rows.len()).contains(&target) {
                skip = target - (pc + 1);
                if skip != 0 && let Some(next) = rows.get(target) { crate::prefetch::read(next) }
                continue
            }
        }
        return Some((pc, ins))
    })
}

/// A nested data access, independent of whether the frontend fused it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ChildPath {
    pub(super) parent: super::Atom,
    pub(super) key: super::Atom,
}

impl ChildPath {
    pub(super) fn read(
        program: &super::ResidualProgram, reads: &[WideInstruction], owner: super::FieldBase,
    ) -> Option<Self> {
        use super::FieldLookup;
        if reads.iter().any(|r| r.op() != Op::GetField) { return None }
        match reads {
            [nested] => {
                let FieldLookup::Site(i) = nested.field_lookup()? else { return None };
                let path = program.field_sites.get(i)?;
                if path.base != owner || path.sink.is_some() { return None }
                Some(Self { parent: path.first.0, key: path.second?.0 })
            }
            [outer, inner] => {
                let FieldLookup::Atom { base, atom: parent, .. } = outer.field_lookup()? else { return None };
                if base != owner { return None }
                let FieldLookup::Atom { base, atom: key, .. } = inner.field_lookup()? else { return None };
                (base.register_index()? == outer.register_a()).then_some(Self { parent, key })
            }
            _ => None,
        }
    }

    /// Both successors reach the increment. The intervening arm may
    /// replace only the sibling with a fresh record of the same key.
    /// Leave the arithmetic and its overflow proof to the ordinary rows.
    pub(super) fn replacement(
        self, stage: &mut super::Abstract, stored: &[super::Stored], source: u32,
        program: &super::ResidualProgram, context: DecodeContext<'_>,
        arm: &[WideInstruction], owner: super::FieldBase,
    ) -> Option<()> {
        use crate::staged::{NumberOperation, Operation};
        let [inputs @ .., arithmetic, make, write] = arm else { return None };
        match (owner, write.op()) {
            (super::FieldBase::THIS, Op::SetThisFieldStrict) => {}
            (_, Op::SetField) if owner.register_index()? == write.register_b() => {}
            _ => return None,
        }
        if write.atom_index() != self.parent || write.register_a() != make.register_a() {
            return None
        }
        let (inputs, argument) = match make.op() {
            Op::MakeObjectLiteral => (inputs, self.literal_input(program, *make)?),
            Op::Call => {
                let (load, reads) = inputs.split_first()?;
                let Operation::LoadCapture { destination, depth, slot, .. } =
                    Operation::<(), ()>::decode(*load, context)? else { return None };
                let call = super::Invocation::of(*make, context)?;
                let super::Arguments::Window { first, count: 1 } = call.arguments else { return None };
                if call.callee != crate::staged::Callee::Register(destination)
                    || call.returns || call.forwards || call.result != write.register_a()
                    || reads.iter().chain([arithmetic]).any(|i| i.written_registers().any(|r| r == destination))
                { return None }
                let capture = stage.initialized_capture(source, depth, slot, stored)?;
                let id = super::super::closure(stage, capture)?;
                self.constructor(program, id)?;
                (reads, first)
            }
            _ => return None,
        };
        if Self::read(program, inputs, owner)? != self { return None }
        let Operation::Number(NumberOperation::Arithmetic(op)) =
            Operation::<(), ()>::decode(*arithmetic, context)? else { return None };
        if op.destination != argument { return None }
        let value = inputs.last()?.register_a();
        let constant = if op.left.register_index() == Some(value) { op.right }
            else if op.right.register_index() == Some(value) { op.left }
            else { return None };
        context.constant(usize::from(constant.constant_index()?))?.immediate()?.as_int()?;
        Some(())
    }

    fn literal_input(self, program: &super::ResidualProgram, make: WideInstruction) -> Option<super::Register> {
        if make.op() != Op::MakeObjectLiteral { return None }
        let keys = &program.object_sites.get(make.object_site_index())?.atoms;
        let window = make.register_window();
        (keys.as_slice() == [self.key] && window.count == 1).then_some(window.base)
    }

    /// A transparent constructor just forwards its parameter into the
    /// literal. No guest operation can observe or mutate the receiver.
    fn constructor(self, program: &super::ResidualProgram, id: u32) -> Option<()> {
        let f = program.function(id as usize);
        if f.params != 1 || f.rest || f.arguments_slot.is_some() || !f.handlers.is_empty()
            || f.kind.is_async() || f.kind.is_generator() { return None }
        let mut code = f.instructions();
        let mut input = crate::bytecode::unfold::parameter_homes(f).into_iter().next()?.1;
        let mut make = code.next()?;
        if make.op() == Op::Move && make.register_b() == input {
            input = make.register_a();
            make = code.next()?;
        }
        if self.literal_input(program, make)? != input { return None }
        let ret = code.next()?;
        (ret.op() == Op::Return && ret.register_a() == make.register_a() && code.next().is_none()).then_some(())
    }
}
