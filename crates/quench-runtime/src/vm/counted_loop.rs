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
        let mode = self
            .read(frame, window.mode())
            .as_number()
            .unwrap_or(MODE_SKIP);
        let counter = self.read(frame, window.counter());
        let limit = self.read(frame, window.limit());
        let step = self.read(frame, window.step());
        let counter_int = self.as_exact_int64(counter);
        let limit_int = self.as_exact_int64(limit);
        let step_int = self.as_exact_int64(step);
        let integer_values = if mode == MODE_REM {
            counter_int.zip(step_int)
        } else {
            None
        };
        let integer_loop = integer_values.is_some();
        let counter = integer_values.map_or_else(
            || ParsedNumber::Float(counter.as_number().unwrap_or(f64::NAN)),
            |(counter, _)| ParsedNumber::Int(counter),
        );
        let limit = if integer_loop {
            limit_int.map_or_else(
                || ParsedNumber::Float(limit.as_number().unwrap_or(f64::NAN)),
                ParsedNumber::Int,
            )
        } else {
            ParsedNumber::Float(limit.as_number().unwrap_or(f64::NAN))
        };
        let step = integer_values.map_or_else(
            || ParsedNumber::Float(step.as_number().unwrap_or(f64::NAN)),
            |(_, step)| ParsedNumber::Int(step),
        );
        let mut state = ExactLoopState {
            counter,
            limit,
            step,
            remaining: count_of(self, self.read(frame, window.remaining())),
            mode,
        };
        let continues = advance_exact_loop(&mut state);
        self.write_loop_number(frame, window.counter(), state.counter);
        self.write_loop_number(frame, visible, state.counter);
        if integer_loop {
            let remaining = self.exact_int64(state.remaining as i64);
            self.write(frame, window.remaining(), remaining);
        }
        continues
    }
}
