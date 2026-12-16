//! The one fold over the reached rows of a closed program's solve: a catamorphism over the solved IR. A post-solve
//! analysis that reads each reached row is a `Semantics` (`quench_rows::interpret`): `fold_forward` plugs it into the
//! rows in pc order, and `fold_backward` in reverse pc order, interpreting the reversed stream again for as long as the
//! state reports a change. The fold decodes each row's instruction once (`Decoded`, with its call form, successors and
//! the reads it names), and presents the analysis the row's facts (`RowAt`). A semantics never decodes an instruction.

use super::numeric::binary_operation;
use super::{DecodeContext, NumberOperation, Operation, TruthRule};
use crate::bytecode::unfold::visit_reads;
use crate::bytecode::{
    ImmediateRole, Operand, Register, WideInstruction, instruction_successors,
};
use crate::staged::Invocation;
use crate::staged::abstract_flow::Solved;
use crate::staged::abstract_frame::{Access, Effect, Snapshot};
use crate::staged::program_set::ProgramSet;
use quench_rows::effects::{CallSig, EffectSet};
use quench_rows::interpret::{M, Semantics, interpret};
use quench_rows::{Effects, RowRef, Step};
use smallvec::SmallVec;

/// The registers an instruction reads, as the fold decodes them.
pub type Reads = SmallVec<[Register; 2]>;

/// What the fold decodes of one reached row, once per fold. Each `RowAt` carries a copy of it.
#[derive(Clone)]
pub struct Decoded {
    /// The call the instruction makes; `None` where the instruction is no call.
    pub call: Option<Invocation>,
    /// The pcs control passes to from the row, within the body.
    pub next: SmallVec<[usize; 2]>,
    /// The register the instruction defines.
    pub defined: Option<Register>,
    /// The defined register of a returning instruction, which its caller observes whole.
    pub returned: Option<Register>,
    /// The register a coercive truth test (a branch or `!`) reads for its truthiness alone.
    pub tested: Option<Register>,
    /// The registers the instruction reads; `None` where they are unknown, so every register is read whole.
    pub reads: Option<Reads>,
    /// Whether `reads` are truncated to their low 32 bits: a bitwise operator's operands are.
    pub truncates: bool,
    /// The Number operation the instruction is, if it is one.
    pub number: Option<NumberOperation>,
}

impl Decoded {
    /// Decodes the instruction at `pc` of a body of `len` instructions, under `context`.
    pub fn of(pc: usize, instruction: WideInstruction, len: usize, context: DecodeContext<'_>) -> Self {
        let mut next = instruction_successors(pc, instruction);
        next.retain(|target| *target < len);
        let (reads, truncates) = reads(instruction);
        let defined = instruction.defined_register();
        Self {
            call: Invocation::of(instruction, context),
            next,
            defined,
            returned: defined.filter(|_| instruction.split_return().1),
            tested: tested(instruction, context),
            reads,
            truncates,
            number: Operation::number_of(instruction),
        }
    }
}

/// One reached row of a solved body, as the fold presents it to an analysis.
pub struct RowAt<'a> {
    /// The global function whose body the row belongs to (`Solved::source`).
    pub function: u32,
    /// The row's program counter.
    pub pc: usize,
    /// The instruction at `pc`, in fixed-width form (`Function::instructions`).
    pub instruction: WideInstruction,
    /// The facts before the instruction runs.
    pub before: &'a Snapshot,
    /// The effect the solve recorded for the row (`before.effect`).
    pub effect: Option<Effect>,
    /// What the fold decodes of the row (`Decoded`).
    pub decoded: Decoded,
    /// The decode context of the row's function, for the constants its operands name.
    pub context: DecodeContext<'a>,
}

/// A reverse sweep reuses these rows. The context is shared by the entire body.
#[derive(Clone)]
struct Reached<'a> {
    pc: usize,
    before: &'a Snapshot,
    instruction: WideInstruction,
    decoded: Decoded,
}

impl<'a> Reached<'a> {
    fn event(self, function: u32, context: DecodeContext<'a>) -> RowAt<'a> {
        RowAt {
            function,
            pc: self.pc,
            instruction: self.instruction,
            before: self.before,
            effect: self.before.effect,
            decoded: self.decoded,
            context,
        }
    }
}

/// Folds every reached row of every solved body into `acc`, with `semantics`: each body is one `interpret`.
pub fn fold_forward<'a, S: Semantics<Event = RowAt<'a>>>(
    set: &'a ProgramSet<'_>,
    solved: &'a [Option<Solved>],
    semantics: &S,
    acc: S::State,
) -> S::State {
    solved.iter().flatten().fold(acc, |acc, body| fold_body(set, body, semantics, acc))
}

/// Folds the reached rows of one solved body into `acc`, with `semantics`, in pc order. The body runs at its
/// function's row (`function_row`). A row the solve did not reach is skipped.
pub fn fold_body<'a, S: Semantics<Event = RowAt<'a>>>(
    set: &'a ProgramSet<'_>,
    body: &'a Solved,
    semantics: &S,
    acc: S::State,
) -> S::State {
    let context = set.context(body.source);
    let events = decode(set, body, context).map(|row| row.event(body.source, context));
    interpret(&Signed(semantics), function_row(body.source), acc, events).into_parts().0
}

/// Folds the reached rows of one solved body into `acc` in reverse pc order. The stream is interpreted again while
/// `changed` reports that the state moved in the sweep it just ran; `changed` resets that report as it reads it. Each
/// row is decoded once, before the first sweep.
pub fn fold_backward<'a, S: Semantics<Event = RowAt<'a>>>(
    set: &'a ProgramSet<'_>,
    body: &'a Solved,
    semantics: &S,
    state: S::State,
    changed: impl Fn(&mut S::State) -> bool,
) -> S::State {
    let context = set.context(body.source);
    let rows: Vec<_> = decode(set, body, context).collect();
    let row = function_row(body.source);
    let Ok(settled) = quench_rows::spec::converge(state, |state| {
        let reversed = rows.iter().enumerate().rev().map(|(index, row)| {
            // Only a replayed stream knows the next reached snapshot. Request
            // its effect while the current row is being interpreted.
            if index != 0 {
                crate::prefetch::read(&rows[index - 1].before.effect);
            }
            row.clone().event(body.source, context)
        });
        let mut next = interpret(semantics, row, state, reversed).into_parts().0;
        let moved = changed(&mut next);
        Ok::<_, std::convert::Infallible>((next, moved))
    });
    settled
}

/// The bit at which a function index's high half begins: the `RowRef` splits the index in two.
const FUNCTION_HALF_SHIFT: u32 = u32::BITS / 2;

/// The function's row, split over the two halves of a `RowRef`: the function's index.
fn function_row(function: u32) -> RowRef {
    RowRef::new((function >> FUNCTION_HALF_SHIFT) as u16, function as u16)
}

/// Decode on demand. A forward consumer moves each row straight into its
/// event. Only a consumer that revisits rows needs to retain them.
fn decode<'a>(
    set: &'a ProgramSet<'_>,
    body: &'a Solved,
    context: DecodeContext<'a>,
) -> impl Iterator<Item = Reached<'a>> {
    let function = set.record(body.source);
    let len = function.code.len();
    body.before.iter().take(len).enumerate().filter_map(move |(pc, snapshot)| {
        let before = snapshot.as_ref()?;
        let instruction = function.instruction_at(pc);
        let decoded = Decoded::of(pc, instruction, len, context);
        Some(Reached { pc, before, instruction, decoded })
    })
}

/// The effect signature of a row, where the solve records one: a call's, a write's, or an abort's. A row with none
/// runs as `M::pure`.
fn signature(at: &RowAt<'_>) -> Option<Effects> {
    if at.decoded.call.is_some() {
        return Some(CallSig::EFFECTS);
    }
    match at.effect {
        Some(Effect::Abrupt(_)) => Some(Effects::MAY_THROW),
        Some(
            Effect::Field { access: Access::Store(_), .. }
            | Effect::Element { write: Some(_), .. }
            | Effect::Environment { write: true, .. },
        ) => Some(Effects::WRITES_HEAP),
        _ => None,
    }
}

/// The semantics with each row's effect signature first, as one `Atom` step of the trace.
struct Signed<'s, S>(&'s S);

impl<'a, S: Semantics<Event = RowAt<'a>>> Semantics for Signed<'_, S> {
    type State = S::State;
    type Event = RowAt<'a>;

    fn step(&self, row: RowRef, state: S::State, event: RowAt<'a>) -> M<S::State> {
        let effects = signature(&event);
        let next = self.0.step(row, state, event);
        match effects {
            Some(effects) => M::emit(Step::Atom(effects), ()).bind(|()| next),
            None => next,
        }
    }
}

/// The reads of `instruction` and whether they truncate to their low 32 bits. Only a bitwise operation truncates
/// unconditionally. A reader whose registers the renamer cannot name observes the entire frame (`None`).
pub fn reads(instruction: WideInstruction) -> (Option<Reads>, bool) {
    if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
        let mut reads = Reads::new();
        let complete = visit_reads(instruction, &mut |register| reads.push(register));
        return (complete.then_some(reads), false);
    }
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    let operation = binary_operation(instruction.binary_operator(), instruction.result_register(), left, right);
    let mut registers = Reads::new();
    registers.extend([left, right].into_iter().filter_map(Operand::register_index));
    (
        Some(registers),
        matches!(operation, Some(NumberOperation::Bitwise(_))),
    )
}

/// The register a coercive truth test (a branch or `!`) reads for its truthiness alone. A nullish-or-false test also
/// observes nullishness, so it is an ordinary whole read.
fn tested(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Register> {
    match Operation::<(), ()>::decode(instruction, context)? {
        Operation::JumpIf { register, truth: TruthRule::Coercive, .. } => Some(register),
        Operation::LogicalNot { source, truth: TruthRule::Coercive, .. } => Some(source),
        _ => None,
    }
}
