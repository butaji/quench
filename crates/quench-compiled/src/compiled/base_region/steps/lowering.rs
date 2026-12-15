//! The lowering of an instruction no row takes (`steps`): which step makes it (`lowering`), the fast arms
//! its step carries (`fast_arm`), and the decoded row of a step (`decode_step`). Planning the step's chain is
//! `steps`' own.

use super::super::super::{LaneHelper, LaneHelpers};
use super::super::call_plan::{self};
use super::super::callees::chains;
use super::super::decode::{staged_binary, staged_unary};
use super::super::*;
use super::Step;
use quench_runtime::staged::row_facts::{Reads, RowFacts};

/// The most registers a step the helper makes writes: its result, and the `this` a name call
/// defines beside its callee.
pub const STEP_WRITES: usize = 2;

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

/// An instruction decoded once for its lowering: its staged operation (`crate::compiled::decoded`, which every arm reads)
/// and its allocation (`Allocation::decode`, since `Operation::decode` declines the literal rows that allocate).
struct Denoted {
    operation: Option<quench_runtime::staged::Operation<(), ()>>,
    allocation: Option<quench_runtime::staged::Allocation>,
}

impl Denoted {
    /// The operation and the allocation `instruction` decodes to.
    fn of(instruction: WideInstruction) -> Self {
        Self {
            operation: crate::compiled::decoded(instruction),
            allocation: quench_runtime::staged::Allocation::decode(instruction, &[])
                .map(|(_, allocation)| allocation),
        }
    }
}

/// The heap row that is the fast arm of a decoded `typeof` string or test (`FastArm::TypeofWord`), where the
/// test's name index fits its hole. The index form is the staged `TypeofIndex` row.
fn typeof_arm<W, P>(operation: Option<&quench_runtime::staged::Operation<W, P>>) -> Option<Heap> {
    use quench_runtime::staged::Operation;
    match operation? {
        Operation::TypeofString { .. } => Some(Heap::TypeofString),
        Operation::TypeofTest { index, negated, .. } => Some(Heap::TypeofIs {
            index: u8::try_from(*index).ok()?,
            negated: *negated,
        }),
        _ => None,
    }
}

/// The staged row of a binary `instruction` that reads a register left operand (`B`) and a right operand `right_of`
/// resolves (`C`): its operator's code, and the two sources the row reads. `None` where the meaning is no binary row
/// (`RowFacts::binary_meaning`), the result is written to a flagged target, or the operator has no staged row.
pub fn staged_binary_row(
    instruction: WideInstruction,
    right_of: impl Fn(quench_runtime::bytecode::Operand) -> Option<Source>,
) -> Option<(u8, Source, Source)> {
    if !quench_runtime::staged::row_facts::RowFacts::of(instruction).binary_meaning
        || instruction.result_flags() != 0
    {
        return None;
    }
    let code = staged_binary(instruction.binary_operator())?;
    let left = instruction.operand_b().register_index()?;
    let right = right_of(instruction.operand_c())?;
    Some((code, Source::Register(left), right))
}

/// The right operand of a staged binary row as the lowering reads it: a register, or the constant `known` holds
/// for it (`constant_right`).
fn lowered_right(instruction: WideInstruction, known: Known) -> Option<Source> {
    instruction
        .operand_c()
        .register_index()
        .map(Source::Register)
        .or_else(|| {
            constant_right(instruction, known).map(|value| Source::Constant(value.to_bits()))
        })
}

/// The heap row that is the fast arm of `instruction`, where its meaning has one that a register's
/// word (`staged::iteration`, `staged::value`) or the backing's own layout words
/// (`elements::append_in_room`) decide.
fn fast_arm(instruction: WideInstruction, denoted: &Denoted, known: Known) -> Option<Heap> {
    use quench_runtime::staged::meaning_facts::{FastArm, fast_arm_kind};
    let operation = denoted.operation.as_ref();
    match fast_arm_kind(operation) {
        Some(FastArm::Key) => Some(Heap::Key),
        Some(FastArm::Append) => Some(Heap::Append),
        Some(FastArm::ForIn) => Some(Heap::ForIn),
        Some(FastArm::TypeofIndex) => Some(Heap::TypeofIndex),
        Some(FastArm::Object) => Some(Heap::Object),
        Some(FastArm::Coercible) => {
            staged_plain_arm(instruction, numeric::row_names::STAGED_COERCIBLE)
        }
        Some(FastArm::Unary) => staged_unary_arm(instruction),
        Some(FastArm::TypeofWord) => typeof_arm(operation),
        None => meaning_arm(instruction, denoted, known).or_else(|| empty_array_arm(denoted)),
    }
}

/// The inline row of a zero-length array (`Allocation::Array` of length 0, `Heap::EmptyArray`), made from the array
/// space's cursor and the captured template: the fast arm of its helper step. A double backing the literal's binding
/// declares (`numbers`) is no other array's until its first Number that is no int32, so the row makes it as any.
fn empty_array_arm(denoted: &Denoted) -> Option<Heap> {
    matches!(
        denoted.allocation,
        Some(quench_runtime::staged::Allocation::Array {
            length: 0,
            one_based: false,
            ..
        })
    )
    .then_some(Heap::EmptyArray)
}

/// The fast arm of an instruction the staged operation does not name: a function name's (`names`) or a binary's, which a
/// binary with a Number constant operand has no staged binary for (it takes registers only), so both ask the staged meaning.
fn meaning_arm(instruction: WideInstruction, denoted: &Denoted, known: Known) -> Option<Heap> {
    use quench_runtime::staged::meaning_facts::denotes_set_function_name;
    if denotes_set_function_name(instruction) {
        names::of(known, instruction, denoted.operation.as_ref()).map(names::Name::heap)
    } else {
        staged_binary_arm(instruction, known)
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
    if RowFacts::of(instruction).compares_words {
        let index = operand.constant_index()?;
        constants
            .get(usize::from(index))
            .and_then(crate::compiled::facts::immediate)
    } else {
        crate::compiled::facts::constant_number(constants, operand).map(Value::number)
    }
}

/// The staged fast arm of a `Binary` no numeric row takes (`staged_binary`), over a register left operand and a register
/// or immediate constant right one (`constant_right`): `(state & 4) !== 0` runs the row, not the value step's helper.
fn staged_binary_arm(instruction: WideInstruction, known: Known) -> Option<Heap> {
    staged_binary_row(instruction, |_| lowered_right(instruction, known))
        .map(|(code, _, _)| Heap::Staged(code))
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
        Heap::EmptyArray => (None, None),
        Heap::Staged(_) => (staged_read(instruction), None),
        _ => (Some(Source::Register(instruction.register_b())), None),
    }
}

/// The register a staged row reads, as its row facts name it (`Reads`): none, its `b` register, or a binary's left
/// operand where the operand is a register.
fn staged_read(instruction: WideInstruction) -> Option<Source> {
    match RowFacts::of(instruction).reads {
        Reads::None => None,
        Reads::B => Some(Source::Register(instruction.register_b())),
        Reads::Left => instruction.operand_b().register_index().map(Source::Register),
    }
}

/// The second register a staged binary's fast arm reads (its right operand), beside `fast_operands`' left.
fn fast_right(instruction: WideInstruction, fast: Heap, known: Known) -> Option<Source> {
    match fast {
        Heap::Staged(_)
            if quench_runtime::staged::row_facts::RowFacts::of(instruction).binary_meaning =>
        {
            lowered_right(instruction, known)
        }
        _ => None,
    }
}

/// Whether a loop region makes `instruction` by its call row (`Step::Call`): a call a body's chain makes
/// (`callees::chains`) that completes no activation, where the helper table has the region call
/// helper's address. Any other call leaves, as the rest of the instructions no row takes.
pub fn calls_in_place(instruction: WideInstruction, helpers: LaneHelpers) -> bool {
    chains(instruction)
        && instruction.result_flags() == 0
        && call_plan::helper_address(helpers, LaneHelper::RegionCall).is_some()
}

/// The packed words of `instruction` where its step is the helper step and the packed helper runs it directly
/// (`compiled::lane_words::family_covers`), with the helper table holding the packed helper: the helper
/// row then runs the instruction as decoded here, not from its PC.
fn packed_words(
    step: Step,
    instruction: WideInstruction,
    helpers: LaneHelpers,
) -> Option<[u64; 2]> {
    let covered = step == Step::Helper
        && crate::compiled::lane_words::family_covers(instruction)
        && call_plan::helper_address(helpers, LaneHelper::StepPacked).is_some();
    covered.then(|| {
        let (first, imm) = instruction.words();
        [first, u64::from(imm)]
    })
}

/// Whether `instruction` is a global name store or `typeof`, or an access of a script-top-level lexical by
/// declaration index whose binding no row reads, a call-out the VM makes in place (`LaneHelper::VmStep`)
/// that writes at most one register.
fn calls_out(instruction: WideInstruction, denoted: &Denoted) -> bool {
    instruction.result_flags() == 0
        && denoted
            .operation
            .as_ref()
            .is_some_and(|row| row.host_global_name().is_some())
}

/// Whether `instruction` makes a fixed-shape object by the lane's allocator (`Step::Allocate`): an empty object or an
/// object literal of a site's shape over its registers, which runs no guest code and writes its one destination.
fn allocates_object(instruction: WideInstruction, denoted: &Denoted) -> bool {
    instruction.result_flags() == 0
        && matches!(
            denoted.allocation,
            Some(
                quench_runtime::staged::Allocation::Empty
                    | quench_runtime::staged::Allocation::ObjectPair { .. }
                    | quench_runtime::staged::Allocation::ObjectLiteral { .. }
            )
        )
}

/// The step of an instruction no fast arm takes and no step helper runs in place: the interpreter's call-out where its VM step
/// is addressed and the instruction calls out, else a leave.
fn out_of_line(instruction: WideInstruction, denoted: &Denoted, vm_step: bool) -> Step {
    if vm_step && calls_out(instruction, denoted) {
        Step::CallOut
    } else {
        Step::Leave
    }
}

/// The lowering of `instruction`, where helpers are `helpers` and `known` holds the sites' facts: where
/// the helper table has the step helper's address, a `throw` is the raising step, and the other steps
/// made in place are helper steps (behind their fast arm, where they have one); an add (`adds`) is a
/// fast arm of its own, whose miss is the helper step where the instruction has one and the leave where
/// it has none (`Step::Guard`); a name store or `typeof` is a call-out where the table has the VM step
/// helper's address; a fixed-shape object is the allocation step (`allocates_object`); every other instruction, and
/// every one without the address, leaves (`Step::Leave`), an image body's as a JIT body's.
pub fn lowering(instruction: WideInstruction, known: Known, helpers: LaneHelpers) -> Step {
    lowering_of(instruction, &Denoted::of(instruction), known, helpers)
}

/// `lowering` of `instruction` decoded as `denoted`, which every arm reads instead of decoding again.
fn lowering_of(
    instruction: WideInstruction,
    denoted: &Denoted,
    known: Known,
    helpers: LaneHelpers,
) -> Step {
    let addressed = |helper| call_plan::helper_address(helpers, helper).is_some();
    if addressed(LaneHelper::AllocateStep) && allocates_object(instruction, denoted) {
        return Step::Allocate;
    }
    let in_place = addressed(LaneHelper::Step) && steps_in_place(instruction);
    let fast = fast_arm(instruction, denoted, known).or_else(|| {
        adds::of(known, instruction, denoted.operation.as_ref()).map(adds::Add::heap)
    });
    match fast {
        Some(fast @ Heap::Add { .. }) if !in_place => Step::Guard(fast),
        _ if addressed(LaneHelper::Step) && instruction.op().raises() => Step::Throw,
        _ if !in_place => out_of_line(instruction, denoted, addressed(LaneHelper::VmStep)),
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
pub fn decode_step(
    pc: u32,
    instruction: WideInstruction,
    known: Known,
    (helpers, polls): (LaneHelpers, bool),
) -> Decoded {
    let denoted = Denoted::of(instruction);
    if quench_runtime::staged::meaning_facts::is_nop_operation(denoted.operation.as_ref()) {
        Decoded::number(Kind::Jump, None, None, None, Some(pc + 1))
    } else {
        lowered_row(pc, instruction, &denoted, known, (helpers, polls))
    }
}

/// The lowering step of an instruction: a backward branch leaves where the region does not poll.
fn lowering_step(
    pc: u32,
    instruction: WideInstruction,
    denoted: &Denoted,
    known: Known,
    (helpers, polls): (LaneHelpers, bool),
) -> Step {
    if branches_back(pc, instruction) && !polls {
        Step::Leave
    } else {
        lowering_of(instruction, denoted, known, helpers)
    }
}

/// Whether `step` is the fast arm `heap` of an add or name: a fast row or a guard over that heap row.
fn own_arm(step: Step, heap: Heap) -> bool {
    matches!(step, Step::Fast(fast) | Step::Guard(fast) if fast == heap)
}

/// The row of an instruction that is no `Nop`: its lowering step, and the operands, result and words the step
/// takes.
fn lowered_row(
    pc: u32,
    instruction: WideInstruction,
    denoted: &Denoted,
    known: Known,
    (helpers, polls): (LaneHelpers, bool),
) -> Decoded {
    let step = lowering_step(pc, instruction, denoted, known, (helpers, polls));
    let helped = step.runs_helper();
    let mut written = instruction.written_registers().filter(|_| helped);
    let target = (helped && instruction.op().control_flow_layout().jumps())
        .then(|| instruction.jump_target());
    let (read, base) = match step {
        Step::Fast(fast) | Step::Guard(fast) => fast_operands(instruction, fast),
        Step::Helper
        | Step::CallOut
        | Step::Allocate
        | Step::Leave
        | Step::Return
        | Step::Call(_)
        | Step::Throw
        | Step::Catch
        | Step::Switch => (None, None),
    };
    let right = match step {
        Step::Fast(fast) => fast_right(instruction, fast, known),
        Step::Helper
        | Step::CallOut
        | Step::Allocate
        | Step::Guard(_)
        | Step::Leave
        | Step::Return
        | Step::Call(_)
        | Step::Throw
        | Step::Catch
        | Step::Switch => None,
    };
    let operation = denoted.operation.as_ref();
    let add = adds::of(known, instruction, operation).filter(|add| own_arm(step, add.heap()));
    let name = names::of(known, instruction, operation).filter(|name| own_arm(step, name.heap()));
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
