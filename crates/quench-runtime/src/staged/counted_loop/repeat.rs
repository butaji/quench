//! Specialize a repeated literal write after one successful scalar traversal.
//! The last iteration stays scalar, including any widening of its post-counter.
use super::{CountedLoop, LoopPhase, LoopWindow, MODE_REM, NumericFrame, Register, advance_effects};
use super::super::{Arenas, Concrete, Operation, elements};
use crate::Value;

/// The counter and its visible copy are in sync at the taken edge.
/// No write in the body can change the base or the counted window.
struct UnitRun {
    window: LoopWindow,
    visible: Register,
    base: Register,
    range: elements::FillRange,
    remaining: u32,
}

impl UnitRun {
    #[inline]
    fn admit(
        window: LoopWindow,
        visible: Register,
        base: Register,
        literal: Register,
        fuel: u32,
        mut read: impl FnMut(Register) -> Value,
    ) -> Option<Self> {
        let slots = window.counter()..=window.mode();
        if slots.contains(&base) || slots.contains(&literal) || slots.contains(&visible)
            || base == visible || literal == visible || base == literal
        {
            return None;
        }
        if read(window.mode()).as_int()? != MODE_REM as i32
            || read(window.step()).as_int()? != 1
        {
            return None;
        }
        let first = u32::try_from(read(window.counter()).as_int()?).ok()?;
        let remaining = u32::try_from(read(window.remaining()).as_int()?).ok()?;
        let count = remaining.min(fuel).min(i32::MAX as u32 - first);
        let range = elements::FillRange::new(first, count, std::num::NonZeroU32::MIN)?;
        Some(Self { window, visible, base, range, remaining })
    }

    #[inline]
    fn store<F: NumericFrame<Concrete<Arenas>>>(
        self,
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        element: elements::Immediate,
    ) -> Option<u32> {
        let done = self.range.store(stage, frame, self.base, element)?;
        let words = [done.last() + 1, self.remaining - done.count()]
            .map(|n| frame.int_result(stage, u64::from(n)));
        advance_effects(self.window, self.visible, words, frame.int_fact()).commit(stage, frame);
        Some(done.count())
    }
}

impl Operation<u64, ()> {
    /// The literal must reach the indexed write and the latch must supply its key.
    #[inline]
    fn fill_body(self, body: [Self; 2]) -> Option<(LoopWindow, Register, Register, Register, Value)> {
        let Self::CountedLoop(CountedLoop { phase: LoopPhase::Step { register }, window, .. }) = self else {
            return None;
        };
        let [Self::LoadConst { destination, constant }, Self::ElementWrite { value, base, key, .. }] =
            body else { return None };
        if key != register || destination != value || constant.string_index.is_some() {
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
        let run = UnitRun::admit(window, register, base, value, fuel, |r| {
            Value::from_bits(frame.tagged(stage, r))
        })?;
        run.store(stage, frame, element)
    }
}
