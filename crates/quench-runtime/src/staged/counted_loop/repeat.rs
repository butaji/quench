//! Specialize a counted body after one successful scalar traversal.
//! The last iteration stays scalar, including any widening of its post-counter.
use super::super::{Arenas, Concrete, Operation, elements};
use super::super::{NumberOperation, register_frame::Row};
use super::{
    CountedLoop, LoopPhase, LoopWindow, MODE_REM, NumericFrame, Register, advance_effects,
};
use crate::Value;
use crate::bytecode::Operand;
use crate::vm::operations::NumberArithmetic;
use std::num::NonZeroU32;

/// The counter and its visible copy are in sync at the taken edge.
/// The body registers are disjoint from the counted window.
struct UnitRun {
    window: LoopWindow,
    visible: Register,
    first: u32,
    count: NonZeroU32,
    remaining: u32,
}

impl UnitRun {
    #[inline]
    fn admit(
        window: LoopWindow,
        visible: Register,
        body: &[Register],
        fuel: u32,
        mut read: impl FnMut(Register) -> Value,
    ) -> Option<Self> {
        let slots = window.counter()..=window.mode();
        if slots.contains(&visible) || body.iter().any(|r| slots.contains(r) || *r == visible) {
            return None;
        }
        if read(window.mode()).as_int()? != MODE_REM as i32 || read(window.step()).as_int()? != 1 {
            return None;
        }
        let first = u32::try_from(read(window.counter()).as_int()?).ok()?;
        let remaining = u32::try_from(read(window.remaining()).as_int()?).ok()?;
        let count = remaining.min(fuel).min(i32::MAX as u32 - first);
        Some(Self {
            window,
            visible,
            first,
            count: NonZeroU32::new(count)?,
            remaining,
        })
    }

    #[inline]
    fn advance<F: NumericFrame<Concrete<Arenas>>>(
        self,
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        spent: u32,
    ) -> Option<u32> {
        debug_assert!(spent <= self.count.get());
        let words = [self.first + spent, self.remaining - spent]
            .map(|n| frame.int_result(stage, u64::from(n)));
        advance_effects(self.window, self.visible, words, frame.int_fact()).commit(stage, frame);
        Some(spent)
    }
}

impl Operation<u64, ()> {
    /// The literal must reach the indexed write and the latch must supply its key.
    #[inline]
    fn fill_body(
        self,
        body: [Self; 2],
    ) -> Option<(LoopWindow, Register, Register, Register, Value)> {
        let Self::CountedLoop(CountedLoop {
            phase: LoopPhase::Step { register },
            window,
            ..
        }) = self
        else {
            return None;
        };
        let [
            Self::LoadConst {
                destination,
                constant,
            },
            Self::ElementWrite {
                value, base, key, ..
            },
        ] = body
        else {
            return None;
        };
        if base == value
            || key != register
            || destination != value
            || constant.string_index.is_some()
        {
            return None;
        }
        Some((window, register, base, value, constant.value))
    }

    /// After a successful load, store and taken latch, repeat only whole
    /// traversals that cannot exit. The literal remains in its destination.
    /// Returns the exact number of additional taken edges to debit.
    #[inline]
    pub fn repeat_store<F: NumericFrame<Concrete<Arenas>>>(
        self,
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        body: [Self; 2],
        fuel: u32,
    ) -> Option<u32> {
        let (window, register, base, value, literal) = self.fill_body(body)?;
        let element = elements::immediate(literal)?;
        frame.tagged_number_fact()?;
        let run = UnitRun::admit(window, register, &[base, value], fuel, |r| {
            Value::from_bits(frame.tagged(stage, r))
        })?;
        let range = elements::FillRange::new(run.first, run.count.get(), NonZeroU32::MIN)?;
        let done = range.store(stage, frame, base, element)?;
        run.advance(stage, frame, done.count())
    }

    /// The only write in the body is an addition to its own left operand.
    pub fn additive_recurrence(self) -> Option<(Register, Operand)> {
        let Self::Number(NumberOperation::Arithmetic(row)) = self else {
            return None;
        };
        row.right.constant_index()?;
        (row.operation == NumberArithmetic::Add && row.left.register_index()? == row.destination)
            .then_some((row.destination, row.right))
    }

    /// Integer addition by a constant is monotone. Exact endpoints prove all
    /// intermediate sums are representable, including for negative increments.
    #[inline]
    pub fn repeat_add<F: NumericFrame<Concrete<Arenas>>>(
        self,
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        body: Self,
        constant: impl FnOnce(Operand) -> Option<i32>,
        fuel: u32,
    ) -> Option<u32> {
        let Self::CountedLoop(CountedLoop {
            phase: LoopPhase::Step { register },
            window,
            ..
        }) = self
        else {
            return None;
        };
        let (sum, operand) = body.additive_recurrence()?;
        let delta = constant(operand)?;
        frame.tagged_number_fact()?;
        let mut read = |r| Value::from_bits(frame.tagged(stage, r));
        let start = read(sum).as_int()?;
        let run = UnitRun::admit(window, register, &[sum], fuel, read)?;
        let spent = run.count.get();
        let end = i64::from(start) + i64::from(delta) * i64::from(spent);
        let result = frame.int_result(stage, u64::from(i32::try_from(end).ok()? as u32));
        Row::write(sum, result, frame.int_fact()).commit(stage, frame);
        run.advance(stage, frame, spent)
    }
}
