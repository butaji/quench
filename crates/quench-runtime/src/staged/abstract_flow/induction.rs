//! A straight-line loop with a unit counter c and constant steps s has
//! x = x₀ + s * iterations. Keep entry intervals separate from the widened
//! header and use the staged test to bound iterations on each outgoing edge.
mod counted;
use super::rows::decoded;
use super::{AbstractFrame, Blocks, Constants, DecodeContext, Operation, WideInstruction};
use crate::bytecode::Register;
use crate::staged::NumberOperation;
use crate::typed_ir::{IntRange, Reals, Type};
use crate::vm::operations::CheckedInt32Stage;

const HEADER_INPUTS: usize = 2;
const TEST_EDGES: usize = 2;
const FIRST_BODY: usize = 2; // entry, test, body
/// The move that writes an update's result back to its register, the row after the update.
const WRITE_BACK: usize = 1;

#[derive(Clone, Default)]
pub(super) struct Induction {
    sums: Vec<counted::Sum>,
    groups: Vec<(usize, Group)>,
    changed: Option<usize>,
}

#[derive(Clone)]
struct Group {
    counter: Update,
    cursors: Vec<Update>,
}

#[derive(Clone, Copy)]
struct Update {
    register: Register,
    step: i32,
    start: Option<IntRange>,
}

impl Induction {
    pub fn discover(
        blocks: &Blocks,
        code: &[WideInstruction],
        context: DecodeContext<'_>,
        constants: &Constants,
        registers: usize,
    ) -> Self {
        let mut result = Self::default();
        for (body, targets) in blocks.successors().enumerate().skip(FIRST_BODY) {
            if let Some(sum) = counted::Sum::discover(blocks, code, context, body)
                .or_else(|| counted::Sum::compared(blocks, code, context, body)) {
                result.sums.push(sum);
            }
            let head = body - 1;
            if targets != &[head] || blocks.targets(head - 1) != [head] {
                continue;
            }
            let test = &code[blocks.ranges[head].clone()];
            if test.len() != 1 || test[0].written_registers().next().is_some() {
                continue;
            }
            if let Some(group) = updates(
                test[0],
                &code[blocks.ranges[head - 1].clone()],
                &code[blocks.ranges[body].clone()],
                context,
                constants,
                registers,
            ) {
                result.groups.push((head, group));
            }
        }
        // Reject side entrances, including exceptional transfers, and
        // require the body to have exactly one edge back to the test.
        if !result.groups.is_empty() {
            result.check_edges(blocks);
        }
        result
    }

    #[cold]
    fn check_edges(&mut self, blocks: &Blocks) {
        let mut incoming = vec![0usize; blocks.ranges.len()];
        for &target in blocks.successors().flatten() {
            incoming[target] += 1;
        }
        self.groups.retain(|&(head, _)| {
            incoming[head] == HEADER_INPUTS
                && incoming[head + 1] == 1
                && blocks.targets(head).contains(&(head + 1))
                && blocks.targets(head).len() == TEST_EDGES
                && blocks.targets(head + 1).len() == 1
                && blocks.targets(head - 1).len() == 1
                && (head - 1..=head + 1).all(|block| blocks.catch_index(block).is_none())
        });
    }

    /// A larger initial interval must revisit the test even where the
    /// ordinary non-relational join already widened to the entire domain.
    pub fn changed(&self, target: usize) -> bool {
        self.changed == Some(target)
    }

    pub fn send(&mut self, from: usize, edges: &[usize], sent: &mut [AbstractFrame]) {
        self.changed = None;
        self.enter_counted(from, sent);
        if self.groups.is_empty() || edges.is_empty() {
            return;
        }
        let index = match self.groups.binary_search_by_key(&from, |p| p.0) {
            Ok(index) => return self.groups[index].1.refine(from + 1, edges, sent),
            Err(index) => index,
        };
        if let Some((head, group)) = self.groups.get_mut(index)
            && *head == from + 1
            && group.observe(&sent[0])
        {
            self.changed = Some(*head);
        }
    }
}

/// A register can supply an invariant stride or be updated by the loop,
/// never both. The test itself has no writes (`discover`).
#[derive(Clone, Copy)]
enum Definition {
    Unknown,
    Invariant(i32),
    Single,
    Multiple,
}

/// What each register is defined as across the entry and the body. Solve-time only: built once per loop.
#[cold]
fn definitions(
    entry: &[WideInstruction],
    body: &[WideInstruction],
    context: DecodeContext<'_>,
    registers: usize,
) -> Option<Vec<Definition>> {
    use crate::staged::meaning_facts::loaded_constant_index;
    let mut facts = vec![Definition::Unknown; registers];
    for &row in entry {
        for register in row.written_registers() {
            *facts.get_mut(register.index())? = Definition::Unknown;
        }
        if let Some(index) = loaded_constant_index(row)
            && let Some(value) = context.constant(index).and_then(|c| c.immediate())
            && let Some(integer) = value.as_int()
        {
            *facts.get_mut(row.result_register().index())? = Definition::Invariant(integer);
        }
    }
    for register in body.iter().flat_map(|row| row.written_registers()) {
        let fact = facts.get_mut(register.index())?;
        *fact = match *fact {
            Definition::Unknown | Definition::Invariant(_) => Definition::Single,
            Definition::Single | Definition::Multiple => Definition::Multiple,
        };
    }
    Some(facts)
}

/// Select a unit update the loop test reads. Only registers with a single
/// definition in the whole body may participate in the relation.
#[cold]
fn updates(
    test: WideInstruction,
    entry: &[WideInstruction],
    code: &[WideInstruction],
    context: DecodeContext<'_>,
    constants: &Constants,
    registers: usize,
) -> Option<Group> {
    let facts = definitions(entry, code, context, registers)?;
    let integer = |operand: crate::bytecode::Operand| {
        constants.integer(operand).or_else(|| {
            match facts.get(operand.register_index()?.index())? {
                Definition::Invariant(value) => Some(*value),
                Definition::Unknown | Definition::Single | Definition::Multiple => None,
            }
        })
    };
    let reads = crate::bytecode::unfold::read_registers(test).ok()?;
    let (counter, cursors) = classify(code, context, (facts.as_slice(), &integer), &reads);
    let counter = counter?;
    (!cursors.is_empty()).then_some(Group { counter, cursors })
}

/// Splits the unit-or-invariant updates of `code` whose register has one definition into the counter the
/// loop test reads (its first unit step) and the cursors every other update is.
#[cold]
fn classify(
    code: &[WideInstruction],
    context: DecodeContext<'_>,
    (facts, integer): (
        &[Definition],
        &impl Fn(crate::bytecode::Operand) -> Option<i32>,
    ),
    reads: &[Register],
) -> (Option<Update>, Vec<Update>) {
    let mut cursors = Vec::new();
    let mut counter = None;
    for pc in 0..code.len() {
        let Some(update) = update(&code[pc..], context, integer) else {
            continue;
        };
        let reg = update.register.index();
        if !matches!(facts.get(reg), Some(Definition::Single)) {
            continue;
        }
        if counter.is_none() && update.step.unsigned_abs() == 1 && reads.contains(&update.register)
        {
            counter = Some(update);
        } else {
            cursors.push(update);
        }
    }
    (counter, cursors)
}

/// The arithmetic row may write back through an adjacent move. Require its
/// exact result as the source of that move, with no intervening instructions.
fn update(
    code: &[WideInstruction],
    context: DecodeContext<'_>,
    integer: &impl Fn(crate::bytecode::Operand) -> Option<i32>,
) -> Option<Update> {
    let Operation::Number(row) = decoded((code[0], &code[1..]), context, false, None)? else {
        return None;
    };
    let (register, result, step) = match row {
        NumberOperation::IncDec(op) => (
            op.source,
            op.destination,
            crate::staged::numeric::increment_delta(op.decrement),
        ),
        NumberOperation::Arithmetic(op) if op.operation.is_additive() => {
            let value = integer(op.right)?;
            let step = op.operation.apply(&mut CheckedInt32Stage, 0, value)?;
            (op.left.register_index()?, op.destination, step)
        }
        _ => return None,
    };
    if result != register && !adjacent_move_writes(code, context, register, result)? {
        return None;
    }
    Some(Update {
        register,
        step,
        start: None,
    })
}

/// Whether the move after the arithmetic row copies its `result` back into `register`.
fn adjacent_move_writes(
    code: &[WideInstruction],
    context: DecodeContext<'_>,
    register: Register,
    result: Register,
) -> Option<bool> {
    let move_row = decoded(
        (*code.get(WRITE_BACK)?, &code[WRITE_BACK + 1..]),
        context,
        false,
        None,
    );
    Some(
        move_row
            .and_then(|op| op.as_move())
            .is_some_and(|fields| fields.source == result && fields.destination == register),
    )
}

impl Update {
    fn observe(&mut self, entry: &AbstractFrame) -> Option<bool> {
        let range = entry
            .slot(self.register)
            .integer_range()
            .filter(IntRange::fits_int32)?;
        let start = self.start.map_or(range, |old| old.join(range));
        Some(self.start.replace(start) != Some(start))
    }

    /// Every iteration must preserve exact integer arithmetic, including
    /// the last update before the exit.
    fn reached(self, range: IntRange) -> Option<IntRange> {
        let next = range.checked_add(IntRange::singleton(self.step))?;
        let reached = self.start?.join(next);
        (range.fits_int32() && reached.fits_int32()).then_some(reached)
    }

    fn at(self, iterations: IntRange) -> Option<IntRange> {
        self.start?
            .checked_add(iterations.multiply(IntRange::singleton(self.step))?)
    }

    fn iterations(self, range: IntRange) -> Option<IntRange> {
        // A unit step is its own reciprocal.
        range
            .subtract(self.start?)?
            .multiply(IntRange::singleton(self.step))?
            .intersect(IntRange {
                min: 0,
                max: i64::MAX,
            })
    }
}

impl Group {
    fn observe(&mut self, entry: &AbstractFrame) -> bool {
        if self.cursors.is_empty() {
            return false;
        }
        let Some(mut changed) = self.counter.observe(entry) else {
            self.cursors.clear();
            return true;
        };
        self.cursors.retain_mut(|cursor| {
            let grew = cursor.observe(entry);
            changed |= grew.unwrap_or(true);
            grew.is_some()
        });
        changed
    }

    fn refine(&self, body: usize, edges: &[usize], sent: &mut [AbstractFrame]) {
        if self.cursors.is_empty() {
            return;
        }
        let (index, exit) = match edges {
            [only] if *only == body => (0, None),
            [first, _] if *first == body => (0, Some(1)),
            [_, last] if *last == body => (1, Some(0)),
            _ => return,
        };
        let counter = self.counter;
        let Some(range) = sent[index].slot(counter.register).integer_range() else {
            return;
        };
        let Some(reached) = counter.reached(range) else {
            return;
        };
        let Some(iterations) = counter.iterations(range) else {
            return;
        };
        let end = exit.and_then(|i| {
            narrow(&mut sent[i], counter.register, reached);
            counter.iterations(sent[i].slot(counter.register).integer_range()?)
        });
        for cursor in &self.cursors {
            let Some(values) = cursor.at(iterations) else {
                continue;
            };
            let Some(last) = cursor.reached(values) else {
                continue;
            };
            narrow(&mut sent[index], cursor.register, values);
            if let Some(i) = exit {
                let bound = end
                    .and_then(|n| cursor.at(n))
                    .and_then(|x| x.intersect(last));
                narrow(&mut sent[i], cursor.register, bound.unwrap_or(last));
            }
        }
    }
}

fn narrow(frame: &mut AbstractFrame, register: Register, range: IntRange) {
    let slot = frame.slot(register);
    if let Some(ints) = slot.ty.int_range() {
        if let Some(bound) = ints.intersect(range) {
            frame.narrow(register, Type::int(bound));
        }
    } else if slot.ty == Type::NUMBER {
        let bound = slot
            .integer_range()
            .and_then(|old| old.intersect(range))
            .unwrap_or(range);
        frame.bound(register, Reals::of_ints(bound));
    }
}
