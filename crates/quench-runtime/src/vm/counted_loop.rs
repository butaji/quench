//! The general path of the counted numeric `for` rows (`CountedLoopPrep`, `CountedLoopStep`; `staged::counted_loop`):
//! Lua 5.4's `forprep` and `OP_FORLOOP` over the window's Values, run where the staged frame declines a row. An
//! integer loop is exact for any `i64` bound and step and counts its iterations in an unsigned `u64`, as Lua does.
//! The window holds the staged row's layout: counter, limit, step, remaining count and mode, where an integer loop's
//! limit is its clamped integer bound and its remaining count is the unsigned count's bits.

use std::num::NonZeroI64;
use crate::staged::LoopWindow;
use super::*;
use crate::bytecode::{Register, ResidualProgram};
use crate::staged::counted_loop::{MODE_ASC, MODE_DESC, MODE_REM, MODE_SKIP};
use crate::staged::host_rows::{I64_BOUND_F64, I64_MIN_F64, ParsedNumber};

/// The iterations after the first of an integer loop from `init` to `bound` by `step` (nonzero, and `init` within
/// the loop's direction): Lua's unsigned count, exact for any `i64`.
fn integer_count(init: i64, bound: i64, step: NonZeroI64) -> u64 {
    let span = init.abs_diff(bound);
    let stride = step.unsigned_abs();
    if stride.get() == 1 { span } else { span / stride }
}

/// The count an integer loop's window holds: an exact integer, or a binary64 integer (a count past the `i32` range
/// is boxed as one by the staged row).
fn count_of(vm: &Vm, value: Value) -> u64 {
    match vm.as_exact_int64(value) {
        Some(exact) => exact as u64,
        None => value.as_number().map_or(0, |number| number as u64),
    }
}

/// The numbers a counted loop runs over: `i64` for an exact integer loop, `f64` for a float loop. `prepare_loop`
/// writes the window of either through this trait, so the two loops share one body.
trait LoopNumber: Copy + PartialOrd {
    type Stride: Copy + Into<Self>;

    /// Zero, which the sign of a loop's step is read against.
    const ZERO: Self;

    /// The window word of this number: an exact integer, or a binary64 float.
    fn word(self, vm: &mut Vm) -> Value;

    /// The mode of a loop from `init` to `bound` by `step`: `MODE_REM` for an integer loop, and for a float loop
    /// `MODE_REM` where an operand is NaN, else the loop's direction.
    fn mode(init: Self, bound: Self, step: Self) -> f64;

    /// The count the window holds for a loop from `init` to `bound` by `step`: the iterations after the first of
    /// an integer loop, and 0 for a float loop.
    fn remaining(init: Self, bound: Self, step: Self::Stride) -> i64;
}

impl LoopNumber for i64 {
    type Stride = NonZeroI64;
    const ZERO: Self = 0;

    fn word(self, vm: &mut Vm) -> Value {
        vm.exact_int64(self)
    }

    fn mode(_: Self, _: Self, _: Self) -> f64 {
        MODE_REM
    }

    fn remaining(init: Self, bound: Self, step: Self::Stride) -> i64 {
        integer_count(init, bound, step) as i64
    }
}

impl LoopNumber for f64 {
    type Stride = f64;
    const ZERO: Self = 0.0;

    fn word(self, _vm: &mut Vm) -> Value {
        Value::from_float_bits64(self.to_bits())
    }

    fn mode(init: Self, bound: Self, step: Self) -> f64 {
        if init.is_nan() || bound.is_nan() || step.is_nan() {
            MODE_REM
        } else if step > 0.0 {
            MODE_ASC
        } else {
            MODE_DESC
        }
    }

    fn remaining(_: Self, _: Self, _: Self) -> i64 {
        0
    }
}

impl Vm {
    /// The loop operand `value` as a Number, or the error Lua raises for it (`'for' <what> must be a number`).
    fn loop_number(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        what: &str,
    ) -> Result<ParsedNumber, JsError> {
        if let Some(exact) = self.as_exact_int64(value) {
            return Ok(ParsedNumber::Int(exact));
        }
        match self.primitive_to_number(value) {
            Some(number) => Ok(ParsedNumber::Float(number)),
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

    /// `forprep`'s integer loop: a zero step is an error, then the limit is clamped to the loop's bound (`for_limit`),
    /// and the window is prepared by `prepare_loop`.
    fn prepare_integer(
        &mut self,
        p: &ResidualProgram,
        f: usize,
        window: LoopWindow,
        init: i64,
        limit: Value,
        step: i64,
    ) -> Result<bool, JsError> {
        let step = NonZeroI64::new(step)
            .ok_or_else(|| self.expected_error(p, Expected::ForStepIsZero))?;
        let Some(bound) = self.for_limit(p, limit, step)? else {
            return Ok(true);
        };
        Ok(self.prepare_loop(f, window, init, bound, step))
    }

    /// The window of a loop from `init` to `bound` by `step` (nonzero, checked by the caller): the counter, limit,
    /// step, remaining count and mode, as `forprep` leaves them. Returns whether the loop runs no iteration, where
    /// the row's edge is the skip, and then writes nothing.
    fn prepare_loop<N: LoopNumber>(
        &mut self,
        f: usize,
        window: LoopWindow,
        init: N,
        bound: N,
        stride: N::Stride,
    ) -> bool {
        let step = stride.into();
        let skip = if step > N::ZERO {
            init > bound
        } else {
            init < bound
        };
        if skip {
            return true;
        }
        let counter = init.word(self);
        self.write(f, window.counter(), counter);
        let limit = bound.word(self);
        self.write(f, window.limit(), limit);
        let step_word = step.word(self);
        self.write(f, window.step(), step_word);
        let remaining = self.exact_int64(N::remaining(init, bound, stride));
        self.write(f, window.remaining(), remaining);
        let mode = Value::number(N::mode(init, bound, step));
        self.write(f, window.mode(), mode);
        false
    }

    /// `forlimit`: the integer bound of an integer loop with `limit` and `step`, the limit rounded toward the loop's
    /// direction and clamped to the `i64` range. `None` where the loop runs no iteration whatever its counter.
    fn for_limit(
        &mut self,
        p: &ResidualProgram,
        limit: Value,
        step: NonZeroI64,
    ) -> Result<Option<i64>, JsError> {
        let number = match self.loop_number(p, limit, "limit")? {
            ParsedNumber::Int(bound) => return Ok(Some(bound)),
            ParsedNumber::Float(float) => float,
        };
        let rounded = if step.is_negative() { number.ceil() } else { number.floor() };
        if (I64_MIN_F64..I64_BOUND_F64).contains(&rounded) {
            return Ok(Some(rounded as i64));
        }
        // Past the integers (or NaN): `0 < limit` is Lua's test for a limit too large, which only an ascending loop
        // clamps to the maximum, and a descending loop skips.
        let too_large = 0.0 < number;
        Ok(match (too_large, step.is_negative()) {
            (true, false) => Some(i64::MAX),
            (false, true) => Some(i64::MIN),
            _ => None,
        })
    }

    /// `forprep`'s float loop: the operands convert in Lua's order (limit, step, initial value), then a zero step is
    /// an error, and the window is prepared by `prepare_loop` (a NaN operand runs the body once).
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
        Ok(self.prepare_loop(f, window, init, limit, step))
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
