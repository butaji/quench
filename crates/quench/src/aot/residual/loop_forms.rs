//! The affine forms of a loop body's registers (`loop_access` reads them). A register's value at a point of an iteration is
//! the value of register `head` at the head of that iteration, plus `delta`: a `++` or `--` shifts it, a copy carries it,
//! and any other write forgets it, as does a call (it may write the locals a closure captures). A head's registers are
//! their own heads. A register that every back edge leaves as its own head plus `stride` advances by that `stride` per
//! iteration, so its head value after `n` iterations is its entry value plus `stride * n`.
use super::kinds::Context;
use super::trails;
use quench_runtime::bytecode::{
    ControlFlowLayout, WideInstruction, for_each_instruction_successor,
};

/// A register's value at a point: register `head`'s value at the head of the iteration, plus `delta`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Form {
    pub(super) head: u16,
    pub(super) delta: i64,
}

impl Form {
    fn shifted(self, step: i32) -> Self {
        Self {
            delta: self.delta + i64::from(step),
            ..self
        }
    }
}

/// The form of each register at one point (`None` where it has none).
pub(super) type Forms = Vec<Option<Form>>;

/// The form of `register` in `forms`.
pub(super) fn form_of(forms: &Forms, register: u16) -> Option<Form> {
    forms.get(usize::from(register)).copied().flatten()
}

/// A loop's body: the forms before each instruction of its span `head..=latch` (`at`), and each register's stride.
pub(super) struct Body {
    pub(super) head: usize,
    points: Vec<Option<Forms>>,
    stride: Vec<Option<i64>>,
}

impl Body {
    /// The forms before the instruction at `pc`, if control reaches it.
    pub(super) fn at(&self, pc: usize) -> Option<&Forms> {
        self.points.get(pc.checked_sub(self.head)?)?.as_ref()
    }

    /// The advance of `register` per iteration, if every back edge leaves it so.
    pub(super) fn stride_of(&self, register: u16) -> Option<i64> {
        self.stride.get(usize::from(register)).copied().flatten()
    }
}

/// The body of the loop `head..=latch` of `code`, over `width` registers.
pub(super) fn body(
    cx: &Context<'_>,
    code: &[WideInstruction],
    (head, latch): (usize, usize),
    width: usize,
) -> Body {
    let mut points: Vec<Option<Forms>> = vec![None; latch - head + 1];
    points[0] = Some(
        (0..width)
            .map(|register| {
                u16::try_from(register)
                    .ok()
                    .map(|head| Form { head, delta: 0 })
            })
            .collect(),
    );
    converge(cx, code, (head, latch), &mut points);
    let stride = strides(cx, code, (head, latch), &points);
    Body {
        head,
        points,
        stride,
    }
}

/// The pcs `instruction` at `pc` may continue at.
pub(super) fn successors(pc: usize, instruction: WideInstruction) -> Vec<usize> {
    let mut next = Vec::new();
    for_each_instruction_successor(pc, instruction, |to| next.push(to));
    next
}

/// Propagates the forms through the span from its head, joining where paths meet, until no point changes. A back edge to
/// the head and an exit leave the span: `strides` reads the back edges.
fn converge(
    cx: &Context<'_>,
    code: &[WideInstruction],
    (head, latch): (usize, usize),
    points: &mut [Option<Forms>],
) {
    let mut changed = true;
    while changed {
        changed = false;
        for pc in head..=latch {
            let Some(before) = points[pc - head].clone() else {
                continue;
            };
            let after = transfer(cx, pc, code[pc], &before);
            for next in successors(pc, code[pc]) {
                if (head + 1..=latch).contains(&next) {
                    changed |= merge(&mut points[next - head], &after);
                }
            }
        }
    }
}

/// Joins `incoming` into `slot`: a register keeps its form where both paths give the same one. Reports whether `slot`
/// changed.
fn merge(slot: &mut Option<Forms>, incoming: &Forms) -> bool {
    let Some(old) = slot else {
        *slot = Some(incoming.clone());
        return true;
    };
    let joined: Forms = old
        .iter()
        .zip(incoming)
        .map(|(a, b)| (a == b).then_some(*a).flatten())
        .collect();
    let changed = joined != *old;
    *old = joined;
    changed
}

/// Each register's advance per iteration: the delta every back edge (a point that continues at the head) leaves it with,
/// when it is its own head there. `None` where the back edges disagree or no back edge reaches.
fn strides(
    cx: &Context<'_>,
    code: &[WideInstruction],
    (head, latch): (usize, usize),
    points: &[Option<Forms>],
) -> Vec<Option<i64>> {
    let width = points.first().and_then(Option::as_ref).map_or(0, Vec::len);
    let mut found: Vec<Option<Option<i64>>> = vec![None; width];
    for pc in head..=latch {
        let Some(before) = points[pc - head].as_ref() else {
            continue;
        };
        if !successors(pc, code[pc]).contains(&head) {
            continue;
        }
        let after = transfer(cx, pc, code[pc], before);
        for (register, form) in after.iter().enumerate() {
            let own =
                form.and_then(|form| (usize::from(form.head) == register).then_some(form.delta));
            found[register] = Some(match found[register] {
                Some(previous) if previous != own => None,
                _ => own,
            });
        }
    }
    found.into_iter().map(|stride| stride.flatten()).collect()
}

/// The forms after `instruction` at `pc`, given the forms `before` it.
pub(super) fn transfer(
    cx: &Context<'_>,
    pc: usize,
    instruction: WideInstruction,
    before: &Forms,
) -> Forms {
    if instruction.op().control_flow_layout() == ControlFlowLayout::Call {
        return vec![None; before.len()];
    }
    let mut after = before.clone();
    for register in trails::named_writes(cx.registers, instruction) {
        if let Some(slot) = after.get_mut(register) {
            *slot = None;
        }
        if let Some(step) = trails::self_step(cx, pc, instruction, register) {
            if let Some(slot) = after.get_mut(register) {
                *slot = before
                    .get(register)
                    .copied()
                    .flatten()
                    .map(|form| form.shifted(step));
            }
        }
    }
    if let Some((dst, src, step)) = trails::increment(instruction) {
        set(&mut after, dst, before, src, Some(step));
    } else if let Some((dst, src)) = trails::copy(cx.registers, instruction) {
        set(&mut after, dst, before, src, None);
    }
    after
}

/// Gives register `dst` the form of `src` in `before`, shifted by `step` when there is one.
fn set(after: &mut Forms, dst: u16, before: &Forms, src: u16, step: Option<i32>) {
    let form = form_of(before, src).map(|form| step.map_or(form, |step| form.shifted(step)));
    if let Some(slot) = after.get_mut(usize::from(dst)) {
        *slot = form;
    }
}
