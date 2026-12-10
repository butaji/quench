//! Each loop's array accesses as a guard can prove them: an access's key is `base + delta`, where `base` advances by `stride`
//! (-1, 0 or 1) per iteration, so the key of iteration `n` is `base_entry + stride * n + delta`. The loop's counter, which
//! its head tests against a bound while it holds, counting up or down by one, bounds `n`. The emitter tests `Guard`s once at the loop's entry, and the
//! accesses they cover need no per-access check. A call may grow any array, and a store whose key is no such form may grow
//! its own, so either makes the loop have no summary.
use super::kinds::{Context, Val};
use super::loop_counter::{self, Bound, Counter, DOWN, UP};
use super::loop_forms::{self, Body, Form, Forms};
use quench_runtime::bytecode::{ControlFlowLayout, Function, Register, Traits, WideInstruction};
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
            "counter r{}{:+} step {:+} to {bound}{:+}; accesses {}; guards {}",
            counter.register,
            counter.delta,
            counter.step,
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
    states: &super::states::States,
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

/// The pcs of `code` inside a loop (`loops`): those that may run more than once per entry.
pub(super) fn in_loops(code: &[WideInstruction]) -> quench_runtime::bitset::BitSet {
    let mut inside = quench_runtime::bitset::BitSet::new(code.len());
    for (head, latch) in loops(code) {
        (head..=latch).for_each(|pc| {
            inside.insert(pc);
        });
    }
    inside
}

/// The loops of `code` (`loops`) that hold no other loop. In head order, a loop holds another exactly where the next
/// loop's head lies inside it.
pub(super) fn innermost_loops(code: &[WideInstruction]) -> Vec<(usize, usize)> {
    let all = loops(code);
    let next_heads = all
        .iter()
        .skip(1)
        .map(|&(head, _)| Some(head))
        .chain([None]);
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
    states: &super::states::States,
    (head, latch): (usize, usize),
) -> Option<Summary> {
    if !enters_at_head(function, code, (head, latch)) || calls((head, latch), code) {
        return None;
    }
    let counter = loop_counter::counter(cx, code, states, (head, latch))?;
    let width = states.reached(head).then(|| states.width())?;
    let body = loop_forms::body(cx, code, (head, latch), width);
    let counter = loop_counter::resolve(counter, &body, code)?;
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

/// Whether the span `head..=latch` is entered only at its head: no instruction outside it jumps into it past the head,
/// no instruction in it jumps before the head, and no handler resumes in it or at the head.
pub(super) fn enters_at_head(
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

/// The accesses of the body whose keys are forms: every element access of the span that is reached. A store whose key or
/// array is not such a form makes the loop have no summary; a read that is not one is left to its own check.
fn accesses(
    code: &[WideInstruction],
    states: &super::states::States,
    body: &Body,
    latch: usize,
) -> Option<Vec<Access>> {
    let mut found = Vec::new();
    for (pc, &instruction) in code.iter().enumerate().take(latch + 1).skip(body.head) {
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
/// advancing by -1, 0 or 1 per iteration.
fn access(
    states: &super::states::States,
    body: &Body,
    pc: usize,
    instruction: WideInstruction,
) -> Option<Access> {
    let forms = body.at(pc)?;
    let state = &*states.get(pc)?;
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
    let head_state = &*states.get(body.head)?;
    head_state.get(usize::from(base))?.range()?;
    let stride = body.stride_of(base)?;
    (DOWN..=UP).contains(&stride).then_some(Access {
        pc,
        array,
        base,
        stride,
        delta,
        store: false,
    })
}
