//! Coverage of a fresh one-based sequence. The proof consumes decoded rows,
//! and the ordinary store still supplies the element type and every write.
use super::{AbstractFrame, DecodeContext, WideInstruction};
use crate::bytecode::{LOOP_WINDOW_LEN, Register};
use crate::staged::{Allocation, Operation, counted_loop::LoopPhase};

type Decoded = Operation<(), ()>;

struct Fill {
    array: Register,
    window: [Register; LOOP_WINDOW_LEN as usize],
    visible: Register,
}

/// Uniform initialization is stronger than coverage. Only the final
/// store decides the contents, and its source must be defined each trip.
pub(in crate::staged) struct Uniform {
    pub length: u32,
    pub end: usize,
    pub initial: bool,
}

pub(in crate::staged) fn uniform(
    code: &[WideInstruction],
    pc: usize,
    context: DecodeContext<'_>,
) -> Option<Uniform> {
    let (length, head, end) = covered(code, pc, context)?;
    let [.., load, store, _] = code.get(head..end)? else {
        return None;
    };
    let Decoded::ElementWrite { value, .. } = Decoded::decode(*store, context)? else {
        return None;
    };
    let Decoded::LoadConst {
        destination,
        constant,
    } = Decoded::decode(*load, context)?
    else {
        return None;
    };
    let initial = constant.value.as_bool()?;
    (destination == value).then_some(Uniform {
        length,
        end,
        initial,
    })
}

pub(super) fn counted(
    code: &[WideInstruction],
    pc: usize,
    context: DecodeContext<'_>,
) -> Option<u32> {
    Some(covered(code, pc, context)?.0)
}

fn covered(
    code: &[WideInstruction],
    pc: usize,
    context: DecodeContext<'_>,
) -> Option<(u32, usize, usize)> {
    let (
        array,
        Allocation::Array {
            one_based: true,
            length,
            ..
        },
    ) = Allocation::decode(code[pc], &[])?
    else {
        return None;
    };
    let last = i32::try_from(length).ok()?;
    if !(1..i32::MAX).contains(&last) {
        return None;
    }
    let rows = &code[pc + 1..];
    let mut loads = rows.iter().copied().map(|i| Decoded::decode(i, context));
    let [first, limit, stride] = [loads.next()??, loads.next()??, loads.next()??];
    let Decoded::CountedLoop(edge) = loads.next()?? else {
        return None;
    };
    if !matches!(edge.phase, LoopPhase::Prep { .. }) {
        return None;
    }
    let (window, target) = (edge.window.counter(), edge.target);
    let fill = Fill::prepare(array, window, loads.next()??)?;
    fill.bounds([first, limit, stride], last)?;
    let head = code.len() - loads.len();
    let body = code.get(head..target as usize)?;
    fill.covers(body, head, context)
        .then_some((length, head, target as usize))
}

impl Fill {
    fn prepare(array: Register, base: Register, copy: Decoded) -> Option<Self> {
        let Decoded::Move {
            destination: visible,
            source,
        } = copy
        else {
            return None;
        };
        let window = crate::staged::counted_loop::LoopWindow::new(base)?.registers();
        if source != base
            || visible == array
            || window.contains(&array)
            || window.contains(&visible)
        {
            return None;
        }
        Some(Self {
            array,
            window,
            visible,
        })
    }

    fn bounds(&self, operands: [Decoded; 3], last: i32) -> Option<()> {
        for ((row, expected), register) in operands.into_iter().zip([1, last, 1]).zip(self.window) {
            let Decoded::LoadConst {
                destination,
                constant,
            } = row
            else {
                return None;
            };
            if destination != register || constant.value.as_int()? != expected {
                return None;
            }
        }
        Some(())
    }

    fn covers(&self, body: &[WideInstruction], head: usize, context: DecodeContext<'_>) -> bool {
        let Some((step, stores)) = body.split_last() else {
            return false;
        };
        let Some(Decoded::CountedLoop(edge)) = Decoded::decode(*step, context) else {
            return false;
        };
        let LoopPhase::Step { register } = edge.phase else {
            return false;
        };
        if edge.target as usize != head
            || register != self.visible
            || edge.window.counter() != self.window[0]
        {
            return false;
        }
        let mut written = false;
        for op in stores {
            match Decoded::decode(*op, context) {
                Some(Decoded::LoadConst { destination, .. }) if self.scratch(destination) => {}
                Some(Decoded::ElementWrite {
                    base, key, value, ..
                }) if base == self.array && key == self.visible && value != self.array => {
                    written = true
                }
                _ => return false,
            }
        }
        written
    }

    fn scratch(&self, register: Register) -> bool {
        register != self.visible && register != self.array && !self.window.contains(&register)
    }
}

impl super::Flow<'_> {
    /// An array literal its block's definitions fill below its length holds every element below it
    /// (`Abstract::made_dense`): its records are made with them, before code may read one.
    pub(super) fn literal_filled(&mut self, frame: &AbstractFrame, pc: usize, end: usize) {
        let make = self.code[pc];
        if make.op() != crate::bytecode::Op::MakeArray {
            return;
        }
        let definitions = &self.code[pc + 1..end];
        let length = if make.array_length() <= definitions.len() {
            crate::staged::allocation::literal_defined(make, definitions)
        } else {
            None
        };
        let length = length.or_else(|| counted(self.code, pc, self.context));
        if let Some(length) = length {
            self.stage
                .get_mut()
                .made_dense(frame.slot(make.result_register()), length);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bytecode::Op;
    use crate::{Value, staged::Constant};

    #[test]
    fn unknown_loop_limits_cannot_mutate_captures() {
        use super::super::{Abstract, AbstractFrame, Slot, step};
        let mut stage = Abstract::default();
        let mut frame = AbstractFrame::new(6, Slot::ANY);
        frame.slots.fill(Slot::ANY);
        for instruction in [
            WideInstruction::new(Op::CountedLoopPrep, 0, 0, 0, 3),
            WideInstruction::new(Op::CountedLoopStep, 5, 0, 0, 1),
        ] {
            step(&mut stage, &mut frame, &[instruction], DecodeContext::EMPTY);
            assert!(!stage.bindings_escaped());
            assert!(!stage.escaped());
        }
    }

    #[test]
    fn only_a_total_unobserved_fill_covers_the_array() {
        use WideInstruction as I;
        let constants = [1, 7, 2].map(|n| Constant::untyped(Value::integer(n)));
        let context = DecodeContext {
            constants: &constants,
            ..DecodeContext::EMPTY
        };
        let code = [
            I::new(Op::MakeArray, 0, 0, 1, 7),
            I::new(Op::LoadConst, 1, 0, 0, 0),
            I::new(Op::LoadConst, 2, 0, 0, 1),
            I::new(Op::LoadConst, 3, 0, 0, 0),
            I::new(Op::CountedLoopPrep, 1, 0, 1, 9),
            I::new(Op::Move, 6, 1, 0, 0),
            I::new(Op::LoadConst, 7, 0, 0, 0),
            I::new(Op::SetIndex, 7, 0, 6, 0),
            I::new(Op::CountedLoopStep, 6, 1, 0, 6),
        ];
        assert_eq!(counted(&code, 0, context), Some(7));
        for (pc, replacement) in [
            (1, I::new(Op::LoadConst, 1, 0, 0, 2)),
            (2, I::new(Op::LoadConst, 2, 0, 0, 2)),
            (3, I::new(Op::LoadConst, 3, 0, 0, 2)),
            (6, I::new(Op::LoadConst, 6, 0, 0, 0)),
            (6, I::new(Op::GetIndex, 7, 0, 6, 0)),
            (7, I::new(Op::SetIndex, 7, 0, 7, 0)),
            (8, I::new(Op::CountedLoopStep, 6, 1, 0, 7)),
        ] {
            let mut partial = code;
            partial[pc] = replacement;
            assert_eq!(counted(&partial, 0, context), None);
        }
    }
}
