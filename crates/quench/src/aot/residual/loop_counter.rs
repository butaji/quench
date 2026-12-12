//! A loop's counter: the register its head compares with a bound, counting up or down by one, and where the fast copy
//! enters past what the head runs before the comparison (`loop_access` summarizes the loop's accesses against it).
use super::kinds::{self, Context, Val};
use super::loop_forms::{self, Body, Form};
use oxc_ast::ast::BinaryOperator;
use quench_runtime::bytecode::{ControlFlowLayout, Traits, ValueStep, WideInstruction};
use quench_runtime::staged::meaning;

/// The counter a loop head tests: its body runs while `register < bound` (`adjust` -1), `register <= bound` (0),
/// `register > bound` (1) or `register >= bound` (0), so the counter's last value in the body is `bound + adjust`; it
/// advances by `step` per iteration, 1 toward a bound above it and -1 toward one below.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Counter {
    pub(super) register: u16,
    pub(super) bound: Bound,
    pub(super) adjust: i64,
    pub(super) step: i64,
    /// What the comparison reads: the counter's head value plus `delta` (`--n >= 0` reads `n - 1`).
    pub(super) delta: i64,
    /// Where the fast copy enters: past the captured loads the head runs first, or the head where it runs the counter's
    /// update before its comparison.
    pub(super) test: usize,
    /// The pc of the comparison that tests the counter.
    pub(super) compare: usize,
    /// Whether the body writes a register the head's loads write before the test: the fast copy's back edges, which enter
    /// past those loads, then rerun them (`loop_copy`), as the captures they read hold over the span (`uncaptured`).
    pub(super) reload: bool,
}

/// The value a counter's bound holds: a register the loop never writes, or a constant.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Bound {
    Register(u16),
    Constant(i64),
}

/// Whether the counter's test reads `register` from a load the head runs before it (`counter`).
pub(super) fn loaded_by_head(
    code: &[WideInstruction],
    (head, test): (usize, usize),
    register: u16,
) -> bool {
    (head..test).any(|pc| code[pc].defined_register() == Some(register))
}

/// The counter of the loop: its test is the head, or follows the captured loads the head runs first (a bound that is a
/// captured variable), or follows the straight-line instructions of the head that update the counter (`--n >= 0`), its
/// register then the one the comparison reads, which `loop_access::summary` resolves to the counter's form. The test falls out of the loop when false, with the
/// counter on the left of an ordering and a bound on the right that holds an int at the test. A captured bound is one value over the loop only where no store writes a
/// capture or a local in the span (`uncaptured`); the head's loads run in order, with no jump into them.
pub(super) fn counter(
    cx: &Context<'_>,
    code: &[WideInstruction],
    states: &super::states::States,
    (head, latch): (usize, usize),
) -> Option<Counter> {
    let (test, compare) = test_and_compare(code, (head, latch))?;
    let instruction = code[compare];
    let (adjust, step) = comparison_adjust(instruction.binary_operator_field())?;
    let register = instruction.operand_b().register_index()?;
    if loaded_by_head(code, (head, test), register) {
        return None;
    }
    let reload = head_loads(cx, code, (head, test, latch))?;
    let state = &*states.get(compare)?;
    state.get(usize::from(register))?.range()?;
    let bound = bound_of(cx, code, state, compare)?;
    Some(Counter {
        register,
        bound,
        adjust,
        step,
        delta: 0,
        test,
        compare,
        reload,
    })
}

/// Where the fast copy enters and where the comparison is (`Counter::test`, `Counter::compare`): a comparison that exits
/// the span when false, reached in order from the head.
fn test_and_compare(
    code: &[WideInstruction],
    (head, latch): (usize, usize),
) -> Option<(usize, usize)> {
    let loads_end = (head..=latch).find(|&pc| !meaning::is_load_capture(code[pc]))?;
    let (test, compare) = match compare_jump(code[loads_end]) {
        true => (loads_end, loads_end),
        false if loads_end == head => (head, updated_compare(code, (head, latch))?),
        false => return None,
    };
    let exit = usize::try_from(code[compare].jump_target()).ok()?;
    (compare < latch && exit > latch && in_order((head, latch), compare, code))
        .then_some((test, compare))
}

/// `counter` resolved against the loop's `body`: the counter is the head register the comparison reads a form of, with
/// its delta there, and it steps as its ordering says. A bound the head loads is one value over the loop (`counter`), so
/// it need not be unchanged in the body; any other is the head's value at the comparison.
pub(super) fn resolve(
    mut counter: Counter,
    body: &Body,
    code: &[WideInstruction],
) -> Option<Counter> {
    let at_compare = body.at(counter.compare)?;
    let Form {
        head: register,
        delta,
    } = loop_forms::form_of(at_compare, counter.register)?;
    (counter.register, counter.delta) = (register, delta);
    if body.stride_of(counter.register) != Some(counter.step) {
        return None;
    }
    if let Bound::Register(bound) = counter.bound {
        let held = Form {
            head: bound,
            delta: 0,
        };
        let unchanged = body.stride_of(bound) == Some(0)
            && loop_forms::form_of(at_compare, bound) == Some(held);
        if !unchanged && !loaded_by_head(code, (body.head, counter.test), bound) {
            return None;
        }
    }
    Some(counter)
}

/// The step of a counter that counts up, toward a bound above it, and of one that counts down.
pub(super) const UP: i64 = 1;
pub(super) const DOWN: i64 = -1;

/// Whether `instruction` is a comparison that jumps on its answer.
fn compare_jump(instruction: WideInstruction) -> bool {
    instruction.op().value_step() == Some(ValueStep::CompareJump)
        && instruction.op().control_flow_layout() == ControlFlowLayout::ConditionalJump
}

/// The comparison that follows the head's straight-line instructions (`counter`): the first instruction of the span that
/// does not fall through, where it is a comparison.
fn updated_compare(code: &[WideInstruction], (head, latch): (usize, usize)) -> Option<usize> {
    let end = (head..=latch)
        .find(|&pc| code[pc].op().control_flow_layout() != ControlFlowLayout::Fallthrough)?;
    compare_jump(code[end]).then_some(end)
}

/// Whether the fast copy reruns the head's captured loads at its back edges (`Counter::reload`); `None` where the loads
/// cannot run once at the guard. A capture they read must hold over the span (`uncaptured`). A body that writes a
/// register they load makes the copy rerun them, at back edges that must be plain jumps (a conditional one could read
/// the register the loads write).
fn head_loads(
    cx: &Context<'_>,
    code: &[WideInstruction],
    (head, test, latch): (usize, usize, usize),
) -> Option<bool> {
    if test == head {
        return Some(false);
    }
    if !uncaptured((head, latch), code) {
        return None;
    }
    let reload = !head_loads_held(cx, code, (head, test, latch));
    (!reload || back_edges_jump(code, (head, latch))).then_some(reload)
}

/// The orderings a counter's test may be, each with what it makes of its bound (the counter's last value less the bound)
/// and the step that moves the counter toward it: `<` holds the counter below the bound, `>` above it.
const ORDERINGS: [(BinaryOperator, i64, i64); 4] = [
    (BinaryOperator::LessThan, -1, UP),
    (BinaryOperator::LessEqualThan, 0, UP),
    (BinaryOperator::GreaterThan, 1, DOWN),
    (BinaryOperator::GreaterEqualThan, 0, DOWN),
];

/// The adjust and step of a test by `operator` (`ORDERINGS`).
fn comparison_adjust(operator: u32) -> Option<(i64, i64)> {
    ORDERINGS
        .iter()
        .find(|(ordering, ..)| *ordering as u32 == operator)
        .map(|&(_, adjust, step)| (adjust, step))
}

/// The bound a test compares the counter with: a constant, or a register that holds an int at the test.
fn bound_of(
    cx: &Context<'_>,
    code: &[WideInstruction],
    state: &[Val],
    test: usize,
) -> Option<Bound> {
    let operand = code[test].operand_c();
    let Some(bound) = operand.register_index() else {
        return Some(Bound::Constant(singleton(
            &kinds::operand(cx, state, operand).ok()?,
        )?));
    };
    state.get(usize::from(bound))?.range()?;
    Some(Bound::Register(bound))
}

/// Whether the head's loads before `test` run in order: no instruction of the span jumps into them past their first.
fn in_order((head, latch): (usize, usize), test: usize, code: &[WideInstruction]) -> bool {
    (head..=latch).all(|pc| {
        loop_forms::successors(pc, code[pc])
            .iter()
            .all(|&next| !(head + 1..=test).contains(&next) || (next == pc + 1 && pc < test))
    })
}

/// Whether the registers the head's loads write before `test` keep their values over the rest of the span: the fast copy's
/// back edge enters past those loads (`loop_copy::Copy::fast_at`), so where the body writes one of them the copy reruns
/// the loads (`Counter::reload`).
fn head_loads_held(
    cx: &Context<'_>,
    code: &[WideInstruction],
    (head, test, latch): (usize, usize, usize),
) -> bool {
    let loads = &code[head..test];
    let loaded: Vec<usize> = loads
        .iter()
        .filter_map(|load| load.defined_register())
        .map(usize::from)
        .collect();
    (test..=latch).all(|pc| {
        loads.iter().any(|load| same_load(*load, code[pc]))
            || super::trails::named_writes(cx.registers, code[pc])
                .iter()
                .all(|written| !loaded.contains(written))
    })
}

/// Whether `other` is the head's captured load `load` again: the same capture into the same register, which writes the
/// value the head loaded, as no store in the span writes a capture (`uncaptured`).
fn same_load(load: WideInstruction, other: WideInstruction) -> bool {
    other.op() == load.op()
        && other.result_register() == load.result_register()
        && other.imm() == load.imm()
}

/// Whether every back edge of the span (an instruction that may continue at the head) is a plain jump, which reads no
/// register.
fn back_edges_jump(code: &[WideInstruction], (head, latch): (usize, usize)) -> bool {
    (head..=latch).all(|pc| {
        !loop_forms::successors(pc, code[pc]).contains(&head)
            || code[pc].op().control_flow_layout() == ControlFlowLayout::Jump
    })
}

/// Whether no instruction of the span stores a capture or a local, so a captured value it reads is the same throughout.
fn uncaptured((head, latch): (usize, usize), code: &[WideInstruction]) -> bool {
    (head..=latch).all(|pc| {
        let traits = code[pc].op().traits();
        !traits.has(Traits::CAPTURE_STORE) && !traits.has(Traits::STORES_LOCAL_SLOT)
    })
}

/// The value of an int that holds one value.
fn singleton(value: &Val) -> Option<i64> {
    let range = value.range()?;
    (range.min == range.max).then_some(range.min)
}
