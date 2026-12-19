//! The VM adapter for Lua numeric `for` rows. Numeric rules are shared with
//! the staged and closed paths in `staged::counted_loop`.

use super::*;
use crate::bytecode::{Register, ResidualProgram};
use crate::staged::LoopWindow;
use crate::staged::counted_loop::{
    ExactLoopPrep, ExactLoopState, MODE_REM, MODE_SKIP, advance_exact_loop, prepare_exact_loop,
};
use crate::staged::host_rows::ParsedNumber;

fn count_of(vm: &Vm, value: Value) -> u64 {
    match vm.as_exact_int64(value) {
        Some(exact) => exact as u64,
        None => value.as_number().map_or(0, |number| number as u64),
    }
}

impl Vm {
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

    fn write_loop_number(&mut self, frame: usize, register: Register, number: ParsedNumber) {
        let value = match number {
            ParsedNumber::Int(value) => self.exact_int64(value),
            ParsedNumber::Float(value) => Value::from_float_bits64(value.to_bits()),
        };
        self.write(frame, register, value);
    }

    /// Prepare the five-register loop window; conversions and errors retain Lua's order.
    pub(crate) fn counted_loop_prepare(
        &mut self,
        program: &ResidualProgram,
        frame: usize,
        window: LoopWindow,
    ) -> Result<bool, JsError> {
        let init_value = self.read(frame, window.counter());
        let limit_value = self.read(frame, window.limit());
        let step_value = self.read(frame, window.step());
        let init_int = self.as_exact_int64(init_value);
        let step_int = self.as_exact_int64(step_value);
        let (init, limit, step) = if let (Some(init), Some(step)) = (init_int, step_int) {
            if step == 0 {
                return Err(self.expected_error(program, Expected::ForStepIsZero));
            }
            (
                ParsedNumber::Int(init),
                self.loop_number(program, limit_value, "limit")?,
                ParsedNumber::Int(step),
            )
        } else {
            let limit = self.loop_number(program, limit_value, "limit")?;
            let step = self.loop_number(program, step_value, "step")?;
            let init = self.loop_number(program, init_value, "initial value")?;
            (init, limit, step)
        };
        let state = match prepare_exact_loop(init, limit, step) {
            Ok(ExactLoopPrep::Skip) => return Ok(true),
            Ok(ExactLoopPrep::Run(state)) => state,
            Err(_) => return Err(self.expected_error(program, Expected::ForStepIsZero)),
        };
        self.write_loop_number(frame, window.counter(), state.counter);
        self.write_loop_number(frame, window.limit(), state.limit);
        self.write_loop_number(frame, window.step(), state.step);
        let remaining = self.exact_int64(state.remaining as i64);
        self.write(frame, window.remaining(), remaining);
        self.write(frame, window.mode(), Value::number(state.mode));
        Ok(false)
    }

    /// Advance the loop using the same pure transition as staged/closed execution.
    pub(crate) fn counted_loop_advance(
        &mut self,
        frame: usize,
        visible: Register,
        window: LoopWindow,
    ) -> bool {
        let (mode, counter, limit, step, remaining) = self.loop_values(frame, window);
        let (mut state, integer_loop) =
            exact_loop_state(self, mode, counter, limit, step, remaining);
        let continues = advance_exact_loop(&mut state);
        self.write_loop_number(frame, window.counter(), state.counter);
        self.write_loop_number(frame, visible, state.counter);
        if integer_loop {
            let remaining = self.exact_int64(state.remaining as i64);
            self.write(frame, window.remaining(), remaining);
        }
        continues
    }

    fn loop_values(&self, frame: usize, window: LoopWindow) -> (f64, Value, Value, Value, u64) {
        let mode = self
            .read(frame, window.mode())
            .as_number()
            .unwrap_or(MODE_SKIP);
        let counter = self.read(frame, window.counter());
        let limit = self.read(frame, window.limit());
        let step = self.read(frame, window.step());
        let remaining = count_of(self, self.read(frame, window.remaining()));
        (mode, counter, limit, step, remaining)
    }
}

fn exact_loop_state(
    vm: &Vm,
    mode: f64,
    counter: Value,
    limit: Value,
    step: Value,
    remaining: u64,
) -> (ExactLoopState, bool) {
    let integer_values = exact_integer_values(vm, mode, counter, step);
    let integer_loop = integer_values.is_some();
    let counter = loop_counter(counter, integer_values);
    let limit = loop_limit(vm, limit, integer_loop);
    let step = loop_step(step, integer_values);
    (
        ExactLoopState {
            counter,
            limit,
            step,
            remaining,
            mode,
        },
        integer_loop,
    )
}

fn exact_integer_values(vm: &Vm, mode: f64, counter: Value, step: Value) -> Option<(i64, i64)> {
    (mode == MODE_REM)
        .then(|| vm.as_exact_int64(counter).zip(vm.as_exact_int64(step)))
        .flatten()
}

fn loop_counter(value: Value, integers: Option<(i64, i64)>) -> ParsedNumber {
    integers.map_or_else(
        || ParsedNumber::Float(value.as_number().unwrap_or(f64::NAN)),
        |(counter, _)| ParsedNumber::Int(counter),
    )
}

fn loop_limit(vm: &Vm, value: Value, integer_loop: bool) -> ParsedNumber {
    if integer_loop {
        vm.as_exact_int64(value).map_or_else(
            || ParsedNumber::Float(value.as_number().unwrap_or(f64::NAN)),
            ParsedNumber::Int,
        )
    } else {
        ParsedNumber::Float(value.as_number().unwrap_or(f64::NAN))
    }
}

fn loop_step(value: Value, integers: Option<(i64, i64)>) -> ParsedNumber {
    integers.map_or_else(
        || ParsedNumber::Float(value.as_number().unwrap_or(f64::NAN)),
        |(_, step)| ParsedNumber::Int(step),
    )
}
