//! The general path of the counted numeric `for` rows (`CountedLoopPrep`, `CountedLoopStep`; `staged::counted_loop`):
//! Lua 5.4's `forprep` and `OP_FORLOOP` over the window's Values, run where the staged frame declines a row. An
//! integer loop is exact for any `i64` bound and step and counts its iterations in an unsigned `u64`, as Lua does.
//! The window holds the staged row's layout: counter, limit, step, remaining count and mode, where an integer loop's
//! limit is its clamped integer bound and its remaining count is the unsigned count's bits.

use crate::staged::LoopWindow;
use super::*;
use crate::bytecode::{Register, ResidualProgram};
use crate::staged::counted_loop::{MODE_ASC, MODE_DESC, MODE_REM, MODE_SKIP};

/// `2^63`: the binary64 just past every `i64`.
const TWO_POW_63: f64 = 9_223_372_036_854_775_808.0;

/// A loop operand as Lua's `forprep` reads it: an exact integer, or a binary64 Number (a string converts).
#[derive(Clone, Copy)]
enum LoopNumber {
    Int(i64),
    Float(f64),
}

impl LoopNumber {
    fn float(self) -> f64 {
        match self {
            Self::Int(integer) => integer as f64,
            Self::Float(float) => float,
        }
    }
}

/// The iterations after the first of an integer loop from `init` to `bound` by `step` (nonzero, and `init` within
/// the loop's direction): Lua's unsigned count, exact for any `i64`.
fn integer_count(init: i64, bound: i64, step: i64) -> u64 {
    if step > 0 {
        let span = (bound as u64).wrapping_sub(init as u64);
        if step == 1 { span } else { span / step as u64 }
    } else {
        // `-(step + 1)` avoids negating `i64::MIN`; the `+ 1` restores the divisor.
        let divisor = (-(step + 1)) as u64 + 1;
        (init as u64).wrapping_sub(bound as u64) / divisor
    }
}

/// The count an integer loop's window holds: an exact integer, or a binary64 integer (a count past the `i32` range
/// is boxed as one by the staged row).
fn count_of(vm: &Vm, value: Value) -> u64 {
    match vm.as_exact_int64(value) {
        Some(exact) => exact as u64,
        None => value.as_number().map_or(0, |number| number as u64),
    }
}

impl Vm {
    /// The loop operand `value` as a Number, or the error Lua raises for it (`'for' <what> must be a number`).
    fn loop_number(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        what: &str,
    ) -> Result<LoopNumber, JsError> {
        if let Some(exact) = self.as_exact_int64(value) {
            return Ok(LoopNumber::Int(exact));
        }
        match self.primitive_to_number(value) {
            Some(number) => Ok(LoopNumber::Float(number)),
            None => Err(self.type_error(p, format!("'for' {what} must be a number"))),
        }
    }

    /// `CountedLoopPrep` on frame `f`: prepares the window at `window` as `forprep` does. Returns whether the loop
    /// runs no iteration, where the row's edge is the skip.
    pub(crate) fn counted_loop_prepare(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        window: LoopWindow,
    ) -> Result<bool, JsError> {
        let init = self.read(f, window.counter());
        let limit = self.read(f, window.limit());
        let step = self.read(f, window.step());
        match (self.as_exact_int64(init), self.as_exact_int64(step)) {
            (Some(init), Some(step)) => self.prepare_integer(p, f, window, init, limit, step),
            _ => self.prepare_float(p, f, window, init, limit, step),
        }
    }

    /// `forprep`'s integer loop: the window's integer counter, bound, step and count, and the `MODE_REM` mode.
    fn prepare_integer(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        window: LoopWindow,
        init: i64,
        limit: Value,
        step: i64,
    ) -> Result<bool, JsError> {
        if step == 0 {
            return Err(self.expected_error(p, Expected::ForStepIsZero));
        }
        let Some(bound) = self.for_limit(p, limit, step)? else {
            return Ok(true);
        };
        let skip = if step > 0 { init > bound } else { init < bound };
        if skip {
            return Ok(true);
        }
        let count = integer_count(init, bound, step) as i64;
        for (register, word) in [
            (window.counter(), init),
            (window.limit(), bound),
            (window.step(), step),
            (window.remaining(), count),
        ] {
            let value = self.exact_int64(word);
            self.write(f, register, value);
        }
        let mode = Value::number(MODE_REM);
        self.write(f, window.mode(), mode);
        Ok(false)
    }

    /// `forlimit`: the integer bound of an integer loop with `limit` and `step`, the limit rounded toward the loop's
    /// direction and clamped to the `i64` range. `None` where the loop runs no iteration whatever its counter.
    fn for_limit(
        &mut self,
        p: &ResidualProgram,
        limit: Value,
        step: i64,
    ) -> Result<Option<i64>, JsError> {
        let number = match self.loop_number(p, limit, "limit")? {
            LoopNumber::Int(bound) => return Ok(Some(bound)),
            LoopNumber::Float(float) => float,
        };
        let rounded = if step < 0 { number.ceil() } else { number.floor() };
        if (-TWO_POW_63..TWO_POW_63).contains(&rounded) {
            return Ok(Some(rounded as i64));
        }
        // Past the integers (or NaN): `0 < limit` is Lua's test for a limit too large, which only an ascending loop
        // clamps to the maximum, and a descending loop skips.
        let too_large = 0.0 < number;
        Ok(match (too_large, step < 0) {
            (true, false) => Some(i64::MAX),
            (false, true) => Some(i64::MIN),
            _ => None,
        })
    }

    /// `forprep`'s float loop: the window's binary64 counter, limit and step, and the mode of the loop's direction
    /// (`MODE_REM` where an operand is NaN, which runs the body once).
    fn prepare_float(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        window: LoopWindow,
        init: Value,
        limit: Value,
        step: Value,
    ) -> Result<bool, JsError> {
        let limit = self.loop_number(p, limit, "limit")?.float();
        let step = self.loop_number(p, step, "step")?.float();
        let init = self.loop_number(p, init, "initial value")?.float();
        if step == 0.0 {
            return Err(self.expected_error(p, Expected::ForStepIsZero));
        }
        let skip = if step > 0.0 { limit < init } else { init < limit };
        if skip {
            return Ok(true);
        }
        let mode = if init.is_nan() || limit.is_nan() || step.is_nan() {
            MODE_REM
        } else if step > 0.0 {
            MODE_ASC
        } else {
            MODE_DESC
        };
        self.write_float(f, window, [init, limit, step]);
        let remaining = self.exact_int64(0);
        self.write(f, window.remaining(), remaining);
        let mode = Value::number(mode);
        self.write(f, window.mode(), mode);
        Ok(false)
    }

    /// Writes binary64 `words` to the window's counter, limit and step, each as a float (`from_float_bits64`).
    fn write_float(&mut self, f: usize, window: LoopWindow, words: [f64; 3]) {
        let inputs = [window.counter(), window.limit(), window.step()];
        for (register, word) in inputs.into_iter().zip(words) {
            let value = Value::from_float_bits64(word.to_bits());
            self.write(f, register, value);
        }
    }

    /// `CountedLoopStep` on frame `f`: advances the window at `window` by one iteration (`OP_FORLOOP`), defines the
    /// visible register `visible` with the new counter, and returns whether the loop continues to its head.
    pub(crate) fn counted_loop_advance(&mut self, f: usize, visible: Register, window: LoopWindow) -> bool {
        let mode = self.read(f, window.mode()).as_number().unwrap_or(MODE_SKIP);
        let counter = self.read(f, window.counter());
        let step = self.read(f, window.step());
        if mode == MODE_REM
            && let (Some(counter), Some(step)) =
                (self.as_exact_int64(counter), self.as_exact_int64(step))
        {
            return self.advance_integer(f, visible, window, counter, step);
        }
        self.advance_float(f, visible, window, mode)
    }

    /// The integer step: the counter moves by the step (wrapping, as Lua's integer arithmetic does), the count drops
    /// by one, and the loop continues while the count was nonzero.
    fn advance_integer(
        &mut self,
        f: usize,
        visible: Register,
        window: LoopWindow,
        counter: i64,
        step: i64,
    ) -> bool {
        let remaining = count_of(self, self.read(f, window.remaining()));
        let next = counter.wrapping_add(step);
        let left = remaining.saturating_sub(1);
        let next_value = self.exact_int64(next);
        self.write(f, window.counter(), next_value);
        self.write(f, visible, next_value);
        let left_value = self.exact_int64(left as i64);
        self.write(f, window.remaining(), left_value);
        remaining > 0
    }

    /// The float step: the counter moves by the step; the loop continues while the counter is within the limit in
    /// the loop's direction. A `MODE_REM` loop (a NaN operand) runs its one iteration and stops.
    fn advance_float(&mut self, f: usize, visible: Register, window: LoopWindow, mode: f64) -> bool {
        let counter = self.read(f, window.counter()).as_number().unwrap_or(f64::NAN);
        let limit = self.read(f, window.limit()).as_number().unwrap_or(f64::NAN);
        let step = self.read(f, window.step()).as_number().unwrap_or(f64::NAN);
        let next = counter + step;
        let value = Value::from_float_bits64(next.to_bits());
        self.write(f, window.counter(), value);
        self.write(f, visible, value);
        if mode == MODE_REM {
            return false;
        }
        if mode == MODE_ASC {
            next <= limit
        } else {
            limit <= next
        }
    }
}
