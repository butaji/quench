//! The lowering of an instruction no row takes (`steps`): which step makes it (`lowering`), the fast arms
//! its step carries (`fast_arm`), and the decoded row of a step (`decode_step`). Planning the step's chain is
//! `steps`' own.

use super::super::super::{LaneHelper, LaneHelpers};
use super::super::call_plan::{self};
use super::super::callees::chains;
use super::super::decode::{staged_binary, staged_of, staged_unary};
use super::super::*;
use super::Step;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::staged::meaning::{Meaning, means};
use quench_runtime::staged::{Operation, Protocol};

/// The most registers a step the helper makes writes: its result, and the `this` a name call
/// defines beside its callee.
pub(crate) const STEP_WRITES: usize = 2;

/// Whether `instruction` is made in place by `LaneHelper::Step`: no result flag but a numeric operator's local target,
/// which the interpreter's step writes to the frame's local slot (`Vm::step`'s `numeric_local_target`) and defines no
/// register for (`written_registers`).
fn steps_in_place(instruction: WideInstruction) -> bool {
    let flags = instruction.result_flags();
    instruction.op().steps_in_body()
        && (flags == 0
            || instruction.writes_numeric_local()
                && flags == quench_runtime::bytecode::NUMERIC_LOCAL_TARGET)
        && instruction.written_registers().count() <= STEP_WRITES
}

/// The heap row that is the fast arm of a `Unary` that is a `typeof` string or test (the index form is
// HAND-WRITTEN [Operation TypeofIndex]
// Why: matches the TypeofIndex operation by hand to test the name index against its hole, choosing the typeof arm itself.
// Delete by: a typeof query on the staged TypeofIndex row (staged/) decides whether the name fits its hole, not this match.
/// `Operation::TypeofIndex`), where the test's name index fits its hole.
fn typeof_arm(operator: u32) -> Option<Heap> {
    if operator == quench_runtime::vm::coercion::TYPEOF {
        return Some(Heap::TypeofString);
    }
    let (index, negated) = quench_runtime::bytecode::typeof_test(operator)?;
    Some(Heap::TypeofIs {
        index: u8::try_from(index).ok()?,
        negated,
    })
}

/// The heap row that is the fast arm of `instruction`, where its meaning has one that a register's
/// word (`staged::iteration`, `staged::value`) or the backing's own layout words
/// (`elements::append_in_room`) decide.
// HAND-WRITTEN [Operation ForInNext; Operation PropertyKey; Operation Protocol; Operation RequireIteratorResult; Operation RequireObjectCoercible; Operation TypeofIndex; Operation TypeofString; Operation TypeofTest; Operation Unary; dispatches per opcode or row]
// Why: matches many staged operation kinds by hand, deciding which heap arm each one takes for lowering.
// Delete by: a fast arm query on the staged row (its heap shape) answers each arm, so this match over operation kinds goes.
fn fast_arm(instruction: WideInstruction, known: Known) -> Option<Heap> {
    match staged_of(instruction) {
        Some(Operation::PropertyKey { .. }) => Some(Heap::Key),
        // One element (not a spread, not elisions) defined at the literal's length: the case a capacity word decides.
        Some(Operation::Protocol {
            step:
                Protocol::AppendArray {
                    length: 0,
                    spread: false,
                },
            operands: [_, Some(_)],
            ..
        }) => Some(Heap::Append),
        Some(Operation::ForInNext { .. }) => Some(Heap::ForIn),
        Some(Operation::TypeofIndex { .. }) => Some(Heap::TypeofIndex),
        Some(Operation::RequireIteratorResult { .. }) => Some(Heap::Object),
        Some(Operation::RequireObjectCoercible { .. }) => {
            staged_plain_arm(instruction, numeric::row_names::STAGED_COERCIBLE)
        }
        Some(Operation::Unary { .. }) => staged_unary_arm(instruction),
        Some(Operation::TypeofString { .. } | Operation::TypeofTest { .. }) => {
            typeof_arm(instruction.unary_operator())
        }
        _ => meaning_arm(instruction, known).or_else(|| empty_array_arm(instruction)),
    }
}

/// The inline row of a zero-length array (`Allocation::Array` of length 0, `Heap::EmptyArray`), made from the array
/// space's cursor and the captured template: the fast arm of its helper step. A double backing the literal's binding
/// declares (`numbers`) is no other array's until its first Number that is no int32, so the row makes it as any.
fn empty_array_arm(instruction: WideInstruction) -> Option<Heap> {
    let decoded = quench_runtime::staged::Allocation::decode(instruction, &[]);
    matches!(
        decoded,
        Some((
            _,
            quench_runtime::staged::Allocation::Array { length: 0, .. }
        ))
    )
    .then_some(Heap::EmptyArray)
}

/// The fast arm of an instruction the staged operation does not name: a function name's (`names`) or a binary's, which a
// HAND-WRITTEN [Operation Binary]
// Why: names the Binary operation by hand to take a constant right operand, which only the registers answer for the row.
// Delete by: a right operand query on the staged Binary row (staged/numeric.rs) answers the constant case, so this lowering stops naming it.
/// binary with a Number constant operand has no `Operation::Binary` for (it takes registers only), so both ask the staged meaning.
// HAND-WRITTEN [Meaning Binary; Meaning SetFunctionName]
// Why: tests the SetFunctionName and Binary meanings by hand to choose the name or binary heap arm.
// Delete by: a meaning query on the staged row should return the arm, so lowering asks the row instead of these two meaning tests.
fn meaning_arm(instruction: WideInstruction, known: Known) -> Option<Heap> {
    if means(instruction, Meaning::SetFunctionName) {
        names::of(known, instruction).map(names::Name::heap)
    } else if means(instruction, Meaning::Binary) {
        staged_binary_arm(instruction, known)
    } else {
        None
    }
}

/// The word of a staged binary's constant right operand (`x !== null`, `i < 2`), which the row reads from its hole
/// (`Place::Imm`, `Place::Const`). An equality row compares words (`equality_row`), so any immediate constant is
/// its operand as it is (`facts::immediate`); a remainder or relation row reads the hole as a Number, so it takes a
/// Number constant alone: `null`, a Boolean and `undefined` convert (`x <= null` is `x <= 0`), which the
/// instruction's own step makes.
fn constant_right(instruction: WideInstruction, known: Known) -> Option<Value> {
    let constants = &known.program.constants;
    let operand = instruction.operand_c();
    if compares_words(instruction.binary_operator()) {
        let index = (operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant))
            .then_some(operand.payload())?;
        constants
            .get(usize::from(index))
            .and_then(crate::compiled::facts::immediate)
    } else {
        crate::compiled::facts::constant_number(constants, operand).map(Value::number)
    }
}

/// Whether the staged row of binary `operator` compares its operands as words (an equality), not as Numbers.
fn compares_words(operator: u32) -> bool {
    use oxc_ast::ast::BinaryOperator;
    [
        BinaryOperator::Equality,
        BinaryOperator::Inequality,
        BinaryOperator::StrictEquality,
        BinaryOperator::StrictInequality,
    ]
    .iter()
    .any(|candidate| *candidate as u32 == operator)
}

/// The staged fast arm of a `Binary` no numeric row takes (`staged_binary`), over a register left operand and a register
/// or immediate constant right one (`constant_right`): `(state & 4) !== 0` runs the row, not the value step's helper.
fn staged_binary_arm(instruction: WideInstruction, known: Known) -> Option<Heap> {
    let code = staged_binary(instruction.binary_operator())?;
    let right = instruction.operand_c().register_index().is_some()
        || constant_right(instruction, known).is_some();
    (instruction.result_flags() == 0 && instruction.operand_b().register_index().is_some() && right)
        .then_some(Heap::Staged(code))
}

/// The staged fast arm of a `Unary` no unary row takes (`staged_unary`): a `void` that returns from the frame is the
/// general step's (its record returns the value).
fn staged_unary_arm(instruction: WideInstruction) -> Option<Heap> {
    let code = staged_unary(instruction.unary_operator())?;
    (instruction.result_flags() == 0 && !instruction.returns_from_frame())
        .then_some(Heap::Staged(code))
}

/// The staged fast arm `code` of an instruction whose only operand is its register `b` (`RequireObjectCoercible`).
fn staged_plain_arm(instruction: WideInstruction, code: u8) -> Option<Heap> {
    (instruction.result_flags() == 0).then_some(Heap::Staged(code))
}

/// The registers a fast arm reads: its operand in `a`, and for an append the array it writes
/// through, the way a store names its array (`Decoded::base`).
fn fast_operands(instruction: WideInstruction, fast: Heap) -> (Option<Source>, Option<Register>) {
    match fast {
        Heap::Add { .. } => adds::operands(instruction),
        Heap::Name { .. } => (Some(Source::Register(instruction.register_a())), None),
        Heap::Append => (
            instruction.optional_register_b().map(Source::Register),
            Some(instruction.register_a()),
        ),
        Heap::Staged(numeric::row_names::STAGED_VOID) | Heap::EmptyArray => (None, None),
        Heap::Staged(
            numeric::row_names::STAGED_BITWISE_NOT | numeric::row_names::STAGED_COERCIBLE,
        ) => (Some(Source::Register(instruction.register_b())), None),
        Heap::Staged(_) => (
            instruction
                .operand_b()
                .register_index()
                .map(Source::Register),
            None,
        ),
        _ => (Some(Source::Register(instruction.register_b())), None),
    }
}

/// The second register a staged binary's fast arm reads (its right operand), beside `fast_operands`' left.
// HAND-WRITTEN [Meaning Binary; dispatches per opcode or row]
// Why: picks the right operand source by testing the Binary meaning and the constant right operand by hand.
// Delete by: the staged Binary row's operand query (staged/numeric.rs) returns the register or constant source, so this match goes.
fn fast_right(instruction: WideInstruction, fast: Heap, known: Known) -> Option<Source> {
    match fast {
        Heap::Staged(_) if means(instruction, Meaning::Binary) => instruction
            .operand_c()
            .register_index()
            .map(Source::Register)
            .or_else(|| {
                constant_right(instruction, known).map(|value| Source::Constant(value.to_bits()))
            }),
        _ => None,
    }
}

/// Whether a loop region makes `instruction` by its call row (`Step::Call`): a call a body's chain makes
/// (`callees::chains`) that completes no activation, where the helper table has the region call
/// helper's address. Any other call leaves, as the rest of the instructions no row takes.
pub(crate) fn calls_in_place(instruction: WideInstruction, helpers: LaneHelpers) -> bool {
    chains(instruction)
        && instruction.result_flags() == 0
        && call_plan::helper_address(helpers, LaneHelper::RegionCall).is_some()
}

/// The packed words of `instruction` where its step is the helper step and the packed helper runs it directly
/// (`dispatch_fast::family_helpers::covers`), with the helper table holding the packed helper: the helper
/// row then runs the instruction as decoded here, not from its PC.
fn packed_words(
    step: Step,
    instruction: WideInstruction,
    helpers: LaneHelpers,
) -> Option<[u64; 2]> {
    let covered = step == Step::Helper
        && crate::dispatch_fast::family_helpers::covers(instruction)
        && call_plan::helper_address(helpers, LaneHelper::StepPacked).is_some();
    covered.then(|| {
        let (first, imm) = instruction.words();
        [first, u64::from(imm)]
    })
}

/// Whether `instruction` is a global name store or `typeof`, or an access of a script-top-level lexical by
/// declaration index whose binding no row reads, a call-out the VM makes in place (`LaneHelper::VmStep`)
/// that writes at most one register.
fn calls_out(instruction: WideInstruction) -> bool {
    let call = quench_runtime::staged::Operation::<(), ()>::decode(
        instruction,
        quench_runtime::staged::DecodeContext::EMPTY,
    )
    .and_then(|row| row.call_out());
    instruction.result_flags() == 0
        && matches!(
            call,
            Some((
                quench_runtime::staged::CallOut::GlobalWrite { .. }
                    | quench_runtime::staged::CallOut::GlobalTypeof { .. }
                    | quench_runtime::staged::CallOut::GlobalLexicalLoad { .. }
                    | quench_runtime::staged::CallOut::GlobalLexicalStore { .. },
                _
            ))
        )
}

/// Whether `instruction` makes a fixed-shape object by the lane's allocator (`Step::Allocate`): an empty object or an
/// object literal of a site's shape over its registers, which runs no guest code and writes its one destination.
fn allocates_object(instruction: WideInstruction) -> bool {
    instruction.result_flags() == 0
        && matches!(
            quench_runtime::staged::Allocation::decode(instruction, &[]),
            Some((
                _,
                quench_runtime::staged::Allocation::Empty
                    | quench_runtime::staged::Allocation::ObjectPair { .. }
                    | quench_runtime::staged::Allocation::ObjectLiteral { .. }
            ))
        )
}

/// The lowering of `instruction`, where helpers are `helpers` and `known` holds the sites' facts: where
/// the helper table has the step helper's address, a `throw` is the raising step, and the other steps
/// made in place are helper steps (behind their fast arm, where they have one); an add (`adds`) is a
/// fast arm of its own, whose miss is the helper step where the instruction has one and the leave where
/// it has none (`Step::Guard`); a name store or `typeof` is a call-out where the table has the VM step
/// helper's address; a fixed-shape object is the allocation step (`allocates_object`); every other instruction, and
/// every one without the address, leaves (`Step::Leave`), an image body's as a JIT body's.
/// The step of an instruction no fast arm takes and no step helper runs in place: the interpreter's call-out where its VM step
/// is addressed and the instruction calls out, else a leave.
fn out_of_line(instruction: WideInstruction, vm_step: bool) -> Step {
    if vm_step && calls_out(instruction) {
        Step::CallOut
    } else {
        Step::Leave
    }
}

pub(crate) fn lowering(instruction: WideInstruction, known: Known, helpers: LaneHelpers) -> Step {
    let addressed = |helper| call_plan::helper_address(helpers, helper).is_some();
    if addressed(LaneHelper::AllocateStep) && allocates_object(instruction) {
        return Step::Allocate;
    }
    let in_place = addressed(LaneHelper::Step) && steps_in_place(instruction);
    let fast =
        fast_arm(instruction, known).or_else(|| adds::of(known, instruction).map(adds::Add::heap));
    match fast {
        Some(fast @ Heap::Add { .. }) if !in_place => Step::Guard(fast),
        _ if addressed(LaneHelper::Step) && instruction.op().raises() => Step::Throw,
        _ if !in_place => out_of_line(instruction, addressed(LaneHelper::VmStep)),
        Some(fast) => Step::Fast(fast),
        None => Step::Helper,
    }
}

/// Whether `instruction` at `pc` may jump backward, which only a row that polls the interrupt flag
/// may do: a body polls before every row that branches back (`function::preludes`), a region only
/// at its own backedge.
fn branches_back(pc: u32, instruction: WideInstruction) -> bool {
    instruction.op().control_flow_layout().jumps() && instruction.jump_target() <= pc
}

/// The row of an instruction at `pc` that has no numeric or heap row: a `Nop` is the jump to the
/// next instruction, the rest their step. `polls` where a row before it polls the interrupt flag,
/// as a body's do, so a step that jumps backward may be made in place. A helper step names the register it writes, and a fast
/// arm the register it reads; an add row also names its transition and the atom it holds unnamed.
// HAND-WRITTEN [Operation Nop; dispatches per opcode or row]
// Why: matches the Nop operation and dispatches per row kind to pick the lowering step for each instruction.
// Delete by: decode the row with Operation decode and let the staged row pick its own lowering, instead of this match chain.
pub(crate) fn decode_step(
    pc: u32,
    instruction: WideInstruction,
    known: Known,
    (helpers, polls): (LaneHelpers, bool),
) -> Decoded {
    match staged_of(instruction) {
        Some(Operation::Nop) => Decoded::number(Kind::Jump, None, None, None, Some(pc + 1)),
        _ => lowered_row(pc, instruction, known, (helpers, polls)),
    }
}

/// The lowering step of an instruction: a backward branch leaves where the region does not poll.
fn lowering_step(
    pc: u32,
    instruction: WideInstruction,
    known: Known,
    (helpers, polls): (LaneHelpers, bool),
) -> Step {
    if branches_back(pc, instruction) && !polls {
        Step::Leave
    } else {
        lowering(instruction, known, helpers)
    }
}

/// The row of an instruction that is no `Nop`: its lowering step, and the operands, result and words the step
/// takes.
fn lowered_row(
    pc: u32,
    instruction: WideInstruction,
    known: Known,
    (helpers, polls): (LaneHelpers, bool),
) -> Decoded {
    let step = lowering_step(pc, instruction, known, (helpers, polls));
    let helped = step.runs_helper();
    let mut written = instruction.written_registers().filter(|_| helped);
    let target = (helped && instruction.op().control_flow_layout().jumps())
        .then(|| instruction.jump_target());
    let (read, base) = match step {
        Step::Fast(fast) | Step::Guard(fast) => fast_operands(instruction, fast),
        _ => (None, None),
    };
    let right = match step {
        Step::Fast(fast) => fast_right(instruction, fast, known),
        _ => None,
    };
    let add = adds::of(known, instruction)
        .filter(|add| matches!(step, Step::Fast(fast) | Step::Guard(fast) if fast == add.heap()));
    let name = names::of(known, instruction)
        .filter(|name| matches!(step, Step::Fast(fast) | Step::Guard(fast) if fast == name.heap()));
    let result = written.next();
    let packed = packed_words(step, instruction, helpers);
    Decoded {
        target,
        a: read,
        b: right,
        base,
        also: written.next(),
        add,
        name,
        atom: add.map(|_| instruction.atom_index()),
        packed,
        ..Decoded::step(step, result)
    }
}
