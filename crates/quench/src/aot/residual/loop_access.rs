//! Each loop's array accesses as a guard can prove them: an access's key is `base + delta`, where `base` advances by `stride`
//! (0 or 1) per iteration, so the key of iteration `n` is `base_entry + stride * n + delta`. The loop's counter, which its
//! head tests against a bound while it holds, bounds `n`. The emitter tests `Guard`s once at the loop's entry, and the
//! accesses they cover need no per-access check. A call may grow any array, and a store whose key is no such form may grow
//! its own, so either makes the loop have no summary.
use super::kinds::{self, Context, Val};
use super::loop_forms::{self, Body, Form, Forms};
use oxc_ast::ast::BinaryOperator;
use quench_runtime::bytecode::{
    ControlFlowLayout, Function, Register, Traits, ValueStep, WideInstruction,
};
use quench_runtime::staged::meaning;

/// The summary of each loop, by its head pc (`None` elsewhere, and where a loop has none).
pub(super) type Table = Vec<Option<Summary>>;

/// A loop's counter and its element accesses, and the forms of its registers before each pc of the span (`forms`, from
/// the head: `forms[pc - head]`).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Summary {
    pub(super) latch: usize,
    pub(super) counter: Counter,
    pub(super) accesses: Vec<Access>,
    pub(super) forms: Vec<Option<Forms>>,
}

/// The counter a loop head tests: its body runs while `register < bound` (`adjust` -1) or `register <= bound` (`adjust` 0),
/// so the counter's last value in the body is `bound + adjust`, and the counter advances by one per iteration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Counter {
    pub(super) register: u16,
    pub(super) bound: Bound,
    pub(super) adjust: i64,
    /// The pc of the comparison that tests the counter: the head itself, or past the captured loads the head runs first.
    pub(super) test: usize,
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

/// An element access of the body at `pc`: `array[base + delta]`, with `base` advancing by `stride` per iteration.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Access {
    pub(super) pc: usize,
    pub(super) array: u16,
    pub(super) base: u16,
    pub(super) stride: i64,
    pub(super) delta: i64,
    pub(super) store: bool,
}

/// What a guard proves for one array and key base: every key `base + delta` with `delta` in `low..=high` is in bounds
/// of the array, over the whole run (`base` read at the loop's entry, the counter's last value in the body).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Guard {
    pub(super) array: u16,
    pub(super) base: u16,
    pub(super) stride: i64,
    pub(super) low: i64,
    pub(super) high: i64,
}

impl Summary {
    /// The summary as the `aot-loops` channel prints it: the counter, each access, and each guard.
    fn trace(&self) -> String {
        let counter = self.counter;
        let bound = match counter.bound {
            Bound::Register(register) => format!("r{register}"),
            Bound::Constant(value) => value.to_string(),
        };
        let accesses: Vec<String> = self
            .accesses
            .iter()
            .map(|access| {
                let kind = if access.store { "store" } else { "load" };
                format!(
                    "{kind}@{} r{}[r{}{:+} stride {}]",
                    access.pc, access.array, access.base, access.delta, access.stride
                )
            })
            .collect();
        let guards: Vec<String> = self
            .guards()
            .iter()
            .map(|guard| {
                format!(
                    "r{}[r{} in {:+}..={:+}, stride {}]",
                    guard.array, guard.base, guard.low, guard.high, guard.stride
                )
            })
            .collect();
        format!(
            "counter r{} while < {bound}{:+}; accesses {}; guards {}",
            counter.register,
            counter.adjust,
            accesses.join(", "),
            guards.join(", ")
        )
    }

    /// The guards of the accesses: one per array and key base, over the deltas those accesses use.
    pub(super) fn guards(&self) -> Vec<Guard> {
        guards_of(&self.accesses)
    }
}

/// The guards of `accesses`: one per array and key base, over the deltas those accesses use.
pub(super) fn guards_of(accesses: &[Access]) -> Vec<Guard> {
    let mut guards: Vec<Guard> = Vec::new();
    for access in accesses {
        let found = guards
            .iter_mut()
            .find(|guard| (guard.array, guard.base) == (access.array, access.base));
        match found {
            Some(guard) => {
                guard.low = guard.low.min(access.delta);
                guard.high = guard.high.max(access.delta);
            }
            None => guards.push(Guard {
                array: access.array,
                base: access.base,
                stride: access.stride,
                low: access.delta,
                high: access.delta,
            }),
        }
    }
    guards
}

/// The summary of every loop of the function `cx` is in: `code` its instructions, `states` its kinds before each.
pub(super) fn summarize(
    cx: &Context<'_>,
    function: &Function,
    code: &[WideInstruction],
    states: &[Option<Vec<Val>>],
) -> Table {
    let mut table: Table = vec![None; code.len()];
    for (head, latch) in loops(code) {
        table[head] = summary(cx, function, code, states, (head, latch));
        if quench_runtime::trace::Channel::AotLoops.on() {
            let summary = table[head]
                .as_ref()
                .map_or_else(|| "none".into(), Summary::trace);
            eprintln!(
                "QUENCH_TRACE aot-loops: function {} loop {head}..={latch}: {summary}",
                cx.function
            );
        }
    }
    table
}

/// Each loop of `code` as `(head, latch)`: a head is a back edge's target, and its latch the last pc that jumps back to it.
pub(super) fn loops(code: &[WideInstruction]) -> Vec<(usize, usize)> {
    let mut latch: Vec<Option<usize>> = vec![None; code.len()];
    for (pc, instruction) in code.iter().enumerate() {
        for next in loop_forms::successors(pc, *instruction) {
            if next <= pc {
                latch[next] = Some(latch[next].map_or(pc, |last| last.max(pc)));
            }
        }
    }
    latch
        .iter()
        .enumerate()
        .filter_map(|(head, last)| last.map(|last| (head, last)))
        .collect()
}

/// The loops of `code` (`loops`) that hold no other loop. In head order, a loop holds another exactly where the next
/// loop's head lies inside it.
pub(super) fn innermost_loops(code: &[WideInstruction]) -> Vec<(usize, usize)> {
    let all = loops(code);
    let next_heads = all.iter().skip(1).map(|&(head, _)| Some(head)).chain([None]);
    all.iter()
        .zip(next_heads)
        .filter(|&(&(_, latch), next)| next.is_none_or(|head| head > latch))
        .map(|(&span, _)| span)
        .collect()
}

/// The summary of the loop `head..=latch`, if it has one.
fn summary(
    cx: &Context<'_>,
    function: &Function,
    code: &[WideInstruction],
    states: &[Option<Vec<Val>>],
    (head, latch): (usize, usize),
) -> Option<Summary> {
    if !enters_at_head(function, code, (head, latch)) || calls((head, latch), code) {
        return None;
    }
    let counter = counter(cx, code, states, (head, latch))?;
    let width = states.get(head)?.as_ref()?.len();
    let body = loop_forms::body(cx, code, (head, latch), width);
    if body.stride_of(counter.register) != Some(1) {
        return None;
    }
    // A bound the head loads is one value over the loop (`counter`), so it need not be unchanged in the body.
    if let Bound::Register(bound) = counter.bound {
        if !loaded_by_head(code, (head, counter.test), bound) && body.stride_of(bound) != Some(0) {
            return None;
        }
    }
    let accesses = accesses(code, states, &body, latch)?;
    let forms = (head..=latch).map(|pc| body.at(pc).cloned()).collect();
    Some(Summary {
        latch,
        counter,
        accesses,
        forms,
    })
}

/// Whether the span calls: a call may run any code, which may shrink an array a guard counts on.
fn calls((head, latch): (usize, usize), code: &[WideInstruction]) -> bool {
    (head..=latch).any(|pc| code[pc].op().control_flow_layout() == ControlFlowLayout::Call)
}

/// Whether the counter's test reads `register` from a load the head runs before it (`counter`).
fn loaded_by_head(code: &[WideInstruction], (head, test): (usize, usize), register: u16) -> bool {
    (head..test).any(|pc| code[pc].defined_register() == Some(register))
}

/// Whether the span `head..=latch` is entered only at its head: no instruction outside it jumps into it past the head,
/// no instruction in it jumps before the head, and no handler resumes in it or at the head.
fn enters_at_head(
    function: &Function,
    code: &[WideInstruction],
    (head, latch): (usize, usize),
) -> bool {
    let span = head..=latch;
    let jumps_in = code.iter().enumerate().any(|(pc, instruction)| {
        let successors = loop_forms::successors(pc, *instruction);
        if span.contains(&pc) {
            successors.iter().any(|next| *next < head)
        } else {
            successors
                .iter()
                .any(|next| (head + 1..=latch).contains(next))
        }
    });
    let handled = function
        .handlers
        .iter()
        .any(|handler| span.contains(&(handler.target as usize)));
    !jumps_in && !handled
}

/// The counter of the loop: its test is the head, or follows the captured loads the head runs first (a bound that is a
/// captured variable). The test falls out of the loop when false, with the counter on the left of `<` or `<=` and a bound
/// on the right that holds an int at the test. A captured bound is one value over the loop only where no store writes a
/// capture or a local in the span (`uncaptured`); the head's loads run in order, with no jump into them.
fn counter(
    cx: &Context<'_>,
    code: &[WideInstruction],
    states: &[Option<Vec<Val>>],
    (head, latch): (usize, usize),
) -> Option<Counter> {
    let test = (head..=latch).find(|&pc| !meaning::is_load_capture(code[pc]))?;
    let instruction = code[test];
    if instruction.op().value_step() != Some(ValueStep::CompareJump)
        || instruction.op().control_flow_layout() != ControlFlowLayout::ConditionalJump
    {
        return None;
    }
    let exit = usize::try_from(instruction.jump_target()).ok()?;
    if !(test < latch && exit > latch) {
        return None;
    }
    let adjust = comparison_adjust(instruction.binary_operator_field())?;
    let register = instruction.operand_b().register_index()?;
    if loaded_by_head(code, (head, test), register) || !in_order((head, latch), test, code) {
        return None;
    }
    let reload = head_loads(cx, code, (head, test, latch))?;
    let state = states.get(test)?.as_deref()?;
    state.get(usize::from(register))?.range()?;
    let bound = bound_of(cx, code, state, test)?;
    Some(Counter {
        register,
        bound,
        adjust,
        test,
        reload,
    })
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

/// What a comparison's operator makes of its bound: `<` holds the counter below it (-1), `<=` at most it (0).
fn comparison_adjust(operator: u32) -> Option<i64> {
    if operator == BinaryOperator::LessThan as u32 {
        Some(-1)
    } else if operator == BinaryOperator::LessEqualThan as u32 {
        Some(0)
    } else {
        None
    }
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
            || super::trails::named_writes(cx, code[pc])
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

/// The accesses of the body whose keys are forms: every element access of the span that is reached. A store whose key or
/// array is not such a form makes the loop have no summary; a read that is not one is left to its own check.
fn accesses(
    code: &[WideInstruction],
    states: &[Option<Vec<Val>>],
    body: &Body,
    latch: usize,
) -> Option<Vec<Access>> {
    let mut found = Vec::new();
    for pc in body.head..=latch {
        let instruction = code[pc];
        if body.at(pc).is_none() || !instruction.op().traits().has(Traits::ELEMENT_ACCESS) {
            continue;
        }
        let store = instruction.op().stores_element();
        match access(states, body, pc, instruction) {
            Some(access) => found.push(Access { store, ..access }),
            None if store => return None,
            None => {}
        }
    }
    Some(found)
}

fn index_registers(instruction: WideInstruction) -> Option<(Register, Register)> {
    if instruction.op().stores_element() {
        Some((instruction.register_b(), instruction.register_c()))
    } else if meaning::is_get_index(instruction) {
        Some((
            instruction.operand_b().register_index()?,
            instruction.operand_c().register_index()?,
        ))
    } else {
        None
    }
}

/// The access of `instruction` at `pc` to an array the body holds unchanged, at an int key that is a form of a head
/// advancing by 0 or 1 per iteration.
fn access(
    states: &[Option<Vec<Val>>],
    body: &Body,
    pc: usize,
    instruction: WideInstruction,
) -> Option<Access> {
    let forms = body.at(pc)?;
    let state = states.get(pc)?.as_deref()?;
    let (array, key) = index_registers(instruction)?;
    if !matches!(
        state.get(usize::from(array)),
        Some(Val::Array(..) | Val::Arrays(_))
    ) {
        return None;
    }
    state.get(usize::from(key))?.range()?;
    let unchanged = Form {
        head: array,
        delta: 0,
    };
    if loop_forms::form_of(forms, array) != Some(unchanged) || body.stride_of(array) != Some(0) {
        return None;
    }
    let Form { head: base, delta } = loop_forms::form_of(forms, key)?;
    let head_state = states.get(body.head)?.as_deref()?;
    head_state.get(usize::from(base))?.range()?;
    let stride = body.stride_of(base)?;
    matches!(stride, 0 | 1).then_some(Access {
        pc,
        array,
        base,
        stride,
        delta,
        store: false,
    })
}
