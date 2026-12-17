//! Summarize fresh record builders before their callers. A direct call
//! inherits silence only from a completed proof at the solved target.
use super::{Abstract, Atom, BitSet, DecodeContext, Effect, ResidualProgram, Solved, tails, views};
use std::num::NonZeroU8;
use crate::bytecode::{Op, WideInstruction};
use crate::staged::abstract_stage::Site;
use crate::staged::abstract_frame::{Access, Snapshot};
use crate::staged::abstract_objects::Position;
use crate::staged::{NumberOperation, Operation, compare::Comparison};

pub(super) struct Quiet<'a> {
    pub(super) context: DecodeContext<'a>,
    builders: Builders<'a>,
}

enum Builders<'a> {
    Live(&'a Proofs),
    Solved(BitSet),
}

impl<'a> Quiet<'a> {
    pub(super) fn new(stage: &Abstract, program: &ResidualProgram, context: DecodeContext<'a>,
        solved: &[Option<Solved>]) -> Self {
        let mut builders = BitSet::new(solved.len());
        for (id, body) in solved.iter().enumerate() {
            if body.as_ref().is_some_and(|b| builder(stage, program, b).is_some()) {
                builders.insert(id);
            }
        }
        Self { context, builders: Builders::Solved(builders) }
    }

    pub(super) fn live(context: DecodeContext<'a>, proofs: &'a Proofs) -> Self {
        Self { context, builders: Builders::Live(proofs) }
    }

    pub(super) fn builds(&self, id: usize) -> bool {
        match &self.builders {
            Builders::Live(proofs) => matches!(proofs.0.get(id), Some(Some(Proof::Builder(_)))),
            Builders::Solved(builders) => builders.contains(id),
        }
    }

    pub(super) fn admits(&self, pc: usize, ins: WideInstruction, row: &Snapshot) -> bool {
        if ins.returns_from_frame() || ins.writes_current_this() { return false }
        match (ins.op(), row.effect) {
            (Op::JumpTrue | Op::JumpFalse, Some(Effect::Branch(_))) | (Op::Jump, None) =>
                ins.jump_target() as usize > pc,
            (Op::JumpBinaryFalse, Some(Effect::Branch(_))) =>
                ins.jump_target() as usize > pc && self.numeric(ins, row).is_some(),
            (Op::Binary, None) => self.numeric(ins, row).is_some(),
            _ => inherit(ins, row, |id| self.builds(id).then_some(())).is_some(),
        }
    }

    fn numeric(&self, ins: WideInstruction, row: &Snapshot) -> Option<()> {
        type Row = Operation<(), ()>;
        let operands = match Row::decode(ins, self.context)? {
            Row::CompareJump { comparison: Comparison::Relation { .. }, left, right, .. } => [left, right],
            Row::Number(NumberOperation::Arithmetic(op)) if op.operation.is_additive() => [op.left, op.right],
            Row::Number(NumberOperation::RelationValue(op)) => [op.left, op.right],
            _ => return None,
        };
        for operand in operands {
            if let Some(r) = operand.register_index() {
                row.slots[r.index()].ty.is_int32().then_some(())?;
            } else {
                self.context.constant(usize::from(operand.constant_index()?))?.immediate()?.as_int()?;
            }
        }
        Some(())
    }
}

/// A literal initialized from registers cannot run a setter or escape
/// through an inherited store. Require its own ordinary allocation.
pub(super) fn literal(stage: &Abstract, body: &Solved, pc: usize, ins: WideInstruction) -> Option<Site> {
    let slot = body.normal_result(pc, ins, ins.defined_register()?)?;
    let site = views::single(stage, slot)?;
    stage.plain_indexed_literal(site)?;
    Some(site)
}

fn builder(stage: &Abstract, program: &ResidualProgram, body: &Solved) -> Option<()> {
    if !tails::transparent(program, body) || body.exits.abrupt.is_some() { return None }
    let (site, at) = origin(stage, body)?;
    let f = program.function(body.source as usize);
    prefix(program, body, at as usize)?;
    let ins = f.instruction_at(at as usize);
    let row = body.before[at as usize].as_ref()?;
    if ins.op() == Op::MakeObjectLiteral && row.effect.is_none() {
        if ins.returns_from_frame() { return Some(()) }
        let next = at as usize + 1;
        let ret = f.instructions().nth(next)?;
        return (ret.op() == Op::Return && ret.register_a() == ins.defined_register()?
            && body.before[next].as_ref()?.effect.is_none()).then_some(())
    }
    if !matches!(row.effect, Some(Effect::EmptyRecord(id)) if id == site) {
        return None;
    }
    stage.plain_indexed_literal(site)?;
    stores(stage, program, body, site, at as usize)
}

/// A site can also denote earlier invocations. Require the very register
/// just defined by this allocation, with no intervening redefinition.
fn stores(stage: &Abstract, program: &ResidualProgram, body: &Solved, site: Site, at: usize) -> Option<()> {
    let f = program.function(body.source as usize);
    let fresh = f.instruction_at(at).defined_register()?;
    for (pc, before) in body.before.iter().enumerate().skip(at + 1) {
        let ins = f.instruction_at(pc);
        let row = before.as_ref()?;
        if ins.returns_from_frame() { return None }
        match (ins.op(), row.effect) {
            (Op::Move, None) if ins.register_a() == fresh && ins.register_b() == fresh => {}
            (Op::SetField | Op::SetFieldStrict, Some(Effect::Field { base, atom, access: Access::Store(_) })) => {
                if ins.register_b() != fresh || views::single(stage, base)? != site
                    || !stage.data_field(site, atom) { return None }
            }
            (Op::Return, None) => return (ins.register_a() == fresh).then_some(()),
            _ => return None,
        }
    }
    None
}

fn prefix(program: &ResidualProgram, body: &Solved, at: usize) -> Option<()> {
    let f = program.function(body.source as usize);
    for pc in 0..at {
        let ins = f.instruction_at(pc);
        if ins.returns_from_frame() || !local(ins, body.before[pc].as_ref()?) { return None }
    }
    Some(())
}

fn origin(stage: &Abstract, body: &Solved) -> Option<(Site, u32)> {
    let site = views::single(stage, body.returned)?;
    if stage.objects.released.contains(site as usize) { return None }
    let Position::Allocation(owner, at) = stage.sites[site as usize].0 else { return None };
    if owner != body.source { return None }
    Some((site, at))
}

pub(super) fn local(ins: WideInstruction, row: &Snapshot) -> bool {
    matches!((ins.op(), row.effect),
        (Op::LoadConst | Op::Move, None)
        | (Op::LoadCapture, Some(Effect::Environment { write: false, .. })))
}

fn inherit<T: Default>(ins: WideInstruction, row: &Snapshot, target: impl FnOnce(usize) -> Option<T>) -> Option<T> {
    match (ins.op(), row.effect) {
        // A folded binary row already carries the interpreter's proof that
        // the operation can be replaced by its constant. Its producers
        // still have to pass the enclosing proof independently.
        (Op::Binary, Some(Effect::Constant(_)))
        | (Op::LoadCapture, Some(Effect::Environment { write: false, .. })) => Some(T::default()),
        (Op::Call, Some(Effect::Direct(id))) => target(id as usize),
        _ => None,
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Proof {
    Scalar(NonZeroU8),
    Builder(Option<(Site, Atom, u16)>),
}

/// A scalar proof is strictly taller than each direct callee's proof. No cycle
/// can sustain one. The return lattice supplies the value independently.
#[derive(Default)]
pub(in crate::staged) struct Proofs(Vec<Option<Proof>>);

/// Recover the unique field and its formal input only after builder()
/// established a private allocation and a silent path to its return.
fn parameter(stage: &Abstract, program: &ResidualProgram, body: &Solved) -> Option<(Site, Atom, u16)> {
    let (site, at) = origin(stage, body)?;
    let f = program.function(body.source as usize);
    if f.rest || f.arguments_slot.is_some() { return None }
    let make = f.instruction_at(at as usize);
    let (key, mut input) = if make.op() == Op::MakeObjectLiteral {
        let mut fields = stage.literal_inputs(site)?;
        let field = fields.next()?;
        if fields.next().is_some() { return None }
        field
    } else {
        let mut stores = body.before[at as usize + 1..].iter().flatten().filter_map(|row| {
            let Effect::Field { atom, access: Access::Store(input), .. } = row.effect? else { return None };
            Some((atom, input))
        });
        let field = stores.next()?;
        if stores.next().is_some() || field.1 == make.defined_register()? { return None }
        field
    };
    for pc in (0..at as usize).rev() {
        let ins = f.instruction_at(pc);
        if ins.written_registers().any(|r| r == input) {
            if ins.op() != Op::Move { return None }
            input = ins.register_b();
        }
    }
    (input.raw() < f.params).then_some((site, key, input.raw()))
}

impl Proofs {
    pub(in crate::staged) fn payload(&self, site: Site, ins: WideInstruction, row: &Snapshot,
        context: DecodeContext<'_>) -> Option<(Atom, crate::bytecode::Register)> {
        use crate::staged::{Arguments, Invocation};
        let (Op::Call, Some(Effect::Direct(id))) = (ins.op(), row.effect) else { return None };
        let Proof::Builder(Some((result, key, index))) = self.0.get(id as usize).copied()?? else { return None };
        let call = Invocation::of(ins, context)?;
        let Arguments::Window { first, count } = call.arguments else { return None };
        (result == site && !call.returns && !call.forwards && index < count).then(|| (key, first.offset(index)))
    }

    fn depth(&self, ins: WideInstruction, row: &Snapshot) -> Option<u8> {
        if ins.writes_current_this() { return None }
        inherit(ins, row, |id| match self.0.get(id)? {
            Some(Proof::Scalar(depth)) => Some(depth.get()),
            _ => None,
        })
    }

    pub(super) fn admits(&self, ins: WideInstruction, row: &Snapshot) -> bool {
        !ins.returns_from_frame() && self.depth(ins, row).is_some()
    }

    // A fresh allocation can preserve a sibling read without being a
    // scalar producer. Retirement still checks the final allocation facts.
    pub(in crate::staged) fn preserves(&self, ins: WideInstruction, row: &Snapshot) -> bool {
        !ins.returns_from_frame() && !ins.writes_current_this()
            && inherit(ins, row, |id| self.0.get(id)?.map(|_| ())).is_some()
    }

    #[cold]
    fn prove(&self, program: &ResidualProgram, body: &Solved) -> Option<NonZeroU8> {
        if body.exits.abrupt.is_some() || !tails::transparent(program, body) { return None }
        super::fresh::exact_int(body.returned)?;
        let f = program.function(body.source as usize);
        let mut deepest = 0;
        for (ins, before) in f.instructions().zip(&body.before) {
            let row = before.as_ref()?;
            if ins.op() == Op::Return && row.effect.is_none() { break }
            if !local(ins, row) {
                deepest = deepest.max(self.depth(ins, row)?);
            }
            if ins.returns_from_frame() { break }
        }
        if usize::from(deepest) >= super::closed::CALL_DEPTH { return None }
        NonZeroU8::new(deepest.checked_add(1)?)
    }
}

impl super::Calls {
    pub(super) fn summarize_quiet(&mut self, stage: &Abstract, set: &super::ProgramSet<'_>, id: usize, body: &Solved) {
        if !stage.closed() || set.programs().count() != 1 { return }
        let program = set.function(body.source).0;
        let proven = self.proofs.prove(program, body).map(Proof::Scalar)
            .or_else(|| builder(stage, program, body).map(|()| Proof::Builder(parameter(stage, program, body))));
        if self.proofs.0.get(id).copied().flatten() == proven { return }
        if self.proofs.0.len() <= id { self.proofs.0.resize(id + 1, None); }
        self.proofs.0[id] = proven;
        self.wake_callers(id);
    }
}
