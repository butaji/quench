//! A small relational domain for straight-line loops. Two exact unit updates
//! in the same direction preserve the difference of their operands. Keep the
//! entry intervals separately so widening either word cannot erase that fact.
use super::{AbstractFrame, Blocks, DecodeContext, Operation, WideInstruction, decoded};
use crate::bytecode::{ControlEdge, Register};
use crate::staged::NumberOperation;
use crate::typed_ir::{IntRange, Reals, Type};

const HEADER_INPUTS: usize = 2;
const TEST_EDGES: usize = 2;
const FIRST_BODY: usize = 2; // entry, test, body

#[derive(Clone, Default)]
pub(super) struct Induction {
    pairs: Vec<(usize, Pair)>,
    changed: Option<usize>,
}

#[derive(Clone)]
struct Pair {
    registers: [Register; 2],
    step: IntRange,
    start: Option<[IntRange; 2]>,
}

impl Induction {
    pub fn discover(blocks: &Blocks, code: &[WideInstruction], context: DecodeContext<'_>) -> Self {
        let mut result = Self::default();
        for (body, targets) in blocks.targets.iter().enumerate().skip(FIRST_BODY) {
            let head = body - 1;
            if targets != &[head] || blocks.targets[head - 1] != [head] {
                continue;
            }
            let test = &code[blocks.ranges[head].clone()];
            if test.len() != 1 || test[0].written_registers().next().is_some() {
                continue;
            }
            if let Some(pair) = updates(&code[blocks.ranges[body].clone()], context) {
                result.pairs.push((head, pair));
            }
        }
        // Reject side entrances, including exceptional transfers, and
        // require the body to have exactly one edge back to the test.
        if !result.pairs.is_empty() {
            result.check_edges(blocks);
        }
        result
    }

    #[cold]
    fn check_edges(&mut self, blocks: &Blocks) {
        let mut incoming = vec![0usize; blocks.ranges.len()];
        for &target in blocks.targets.iter().flatten() {
            incoming[target] += 1;
        }
        self.pairs.retain(|&(head, _)| {
            incoming[head] == HEADER_INPUTS
                && incoming[head + 1] == 1
                && blocks.targets[head].contains(&(head + 1))
                && blocks.kinds[head] == [ControlEdge::Normal; TEST_EDGES]
                && blocks.kinds[head + 1] == [ControlEdge::Normal]
                && blocks.kinds[head - 1] == [ControlEdge::Normal]
        });
    }

    /// A larger initial interval must revisit the test even where the
    /// ordinary non-relational join already widened to the entire domain.
    pub fn changed(&self, target: usize) -> bool {
        self.changed == Some(target)
    }

    pub fn send(&mut self, from: usize, edges: &[usize], sent: &mut [AbstractFrame]) {
        self.changed = None;
        if self.pairs.is_empty() || edges.is_empty() {
            return;
        }
        let index = match self.pairs.binary_search_by_key(&from, |p| p.0) {
            Ok(index) => return self.pairs[index].1.refine(from + 1, edges, sent),
            Err(index) => index,
        };
        if let Some((head, pair)) = self.pairs.get_mut(index) {
            if *head != from + 1 {
                return;
            }
            let initial = pair.registers.map(|reg| {
                sent[0]
                    .slot(reg)
                    .integer_range()
                    .filter(IntRange::fits_int32)
            });
            let [Some(a), Some(b)] = initial else {
                self.pairs.remove(index);
                self.changed = Some(from + 1);
                return;
            };
            let start = pair.start.map_or([a, b], |[x, y]| [x.join(a), y.join(b)]);
            if pair.start != Some(start) {
                pair.start = Some(start);
                self.changed = Some(from + 1);
            }
        }
    }
}

fn updates(code: &[WideInstruction], context: DecodeContext<'_>) -> Option<Pair> {
    let mut updates = code.iter().filter_map(|&instruction| {
        let Operation::Number(NumberOperation::IncDec(op)) =
            decoded((instruction, &[]), context, false)?
        else {
            return None;
        };
        (op.source == op.destination).then_some((op.source, op.decrement))
    });
    let (a, down) = updates.next()?;
    let (b, other) = updates.next()?;
    if down != other || a == b || updates.next().is_some() {
        return None;
    }
    let registers = [a, b];
    let writes = code.iter().flat_map(|i| i.written_registers());
    (writes.filter(|r| registers.contains(r)).count() == registers.len()).then_some(Pair {
        registers,
        step: IntRange::singleton(crate::staged::numeric::increment_delta(down)),
        start: None,
    })
}

impl Pair {
    fn refine(&self, body: usize, edges: &[usize], sent: &mut [AbstractFrame]) {
        let Some(start) = self.start else { return };
        let (index, exit) = match edges {
            [only] if *only == body => (0, None),
            [first, _] if *first == body => (0, Some(1)),
            [_, last] if *last == body => (1, Some(0)),
            _ => return,
        };
        let ranges = self
            .registers
            .map(|reg| sent[index].slot(reg).integer_range());
        for (i, j) in [(0, 1), (1, 0)] {
            let Some(counter) = ranges[j] else { continue };
            let Some(delta) = start[i].subtract(start[j]) else {
                continue;
            };
            let Some(cursor) = counter.checked_add(delta) else {
                continue;
            };
            // The difference is invariant only through exact updates.
            if !self.exact(counter) || !self.exact(cursor) {
                continue;
            }
            narrow(&mut sent[index], self.registers[i], cursor);
            if let Some(exit) = exit {
                let frame = &mut sent[exit];
                // The exit follows entry or a completed iteration. Apply
                // the test's exit constraint before translating the offset.
                let reached = start[j].join(counter.checked_add(self.step).unwrap());
                narrow(frame, self.registers[j], reached);
                let last = start[i].join(cursor.checked_add(self.step).unwrap());
                let bound = frame
                    .slot(self.registers[j])
                    .integer_range()
                    .and_then(|end| end.checked_add(delta))
                    .and_then(|end| end.intersect(last));
                narrow(frame, self.registers[i], bound.unwrap_or(last));
            }
        }
    }

    fn exact(&self, range: IntRange) -> bool {
        range.fits_int32()
            && range
                .checked_add(self.step)
                .is_some_and(|next| next.fits_int32())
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
