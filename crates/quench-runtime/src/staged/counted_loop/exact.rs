//! Pure Lua numeric-loop mechanics shared by the VM and closed execution.

use super::{MODE_ASC, MODE_DESC, MODE_REM};
use crate::staged::host_rows::{I64_BOUND_F64, I64_MIN_F64, ParsedNumber};
use crate::staged::induction::UnitPrefix;

/// Numeric loop state independent of the VM's register-window representation.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ExactLoopState {
    pub(crate) counter: ParsedNumber,
    pub(crate) limit: ParsedNumber,
    pub(crate) step: ParsedNumber,
    pub(crate) remaining: u64,
    pub(crate) mode: f64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum ExactLoopPrep {
    Skip,
    Run(ExactLoopState),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ExactLoopError {
    ZeroStep,
}

pub(crate) struct CountedAddResult {
    pub(crate) state: ExactLoopState,
    pub(crate) sum: ParsedNumber,
    pub(crate) continues: bool,
}

/// Lua's `forprep` numeric rules, without VM storage or error construction.
pub(crate) fn prepare_exact_loop(
    init: ParsedNumber,
    limit: ParsedNumber,
    step: ParsedNumber,
) -> Result<ExactLoopPrep, ExactLoopError> {
    match (init, step) {
        (ParsedNumber::Int(init), ParsedNumber::Int(step)) => {
            prepare_integer_loop(init, limit, step)
        }
        _ => prepare_float_loop(init, limit, step),
    }
}

fn prepare_integer_loop(
    init: i64,
    limit: ParsedNumber,
    step: i64,
) -> Result<ExactLoopPrep, ExactLoopError> {
    let Some(step_nz) = std::num::NonZeroI64::new(step) else {
        return Err(ExactLoopError::ZeroStep);
    };
    let bound = integer_limit(limit, step);
    let Some(bound) = bound else {
        return Ok(ExactLoopPrep::Skip);
    };
    if (step > 0 && init > bound) || (step < 0 && init < bound) {
        return Ok(ExactLoopPrep::Skip);
    }
    let remaining = init.abs_diff(bound) / step_nz.get().unsigned_abs();
    Ok(ExactLoopPrep::Run(ExactLoopState {
        counter: ParsedNumber::Int(init),
        limit: ParsedNumber::Int(bound),
        step: ParsedNumber::Int(step),
        remaining,
        mode: MODE_REM,
    }))
}

fn integer_limit(limit: ParsedNumber, step: i64) -> Option<i64> {
    let number = match limit {
        ParsedNumber::Int(bound) => return Some(bound),
        ParsedNumber::Float(number) => number,
    };
    let rounded = if step < 0 {
        number.ceil()
    } else {
        number.floor()
    };
    if (I64_MIN_F64..I64_BOUND_F64).contains(&rounded) {
        return Some(rounded as i64);
    }
    match (0.0 < number, step < 0) {
        (true, false) => Some(i64::MAX),
        (false, true) => Some(i64::MIN),
        _ => None,
    }
}

fn prepare_float_loop(
    init: ParsedNumber,
    limit: ParsedNumber,
    step: ParsedNumber,
) -> Result<ExactLoopPrep, ExactLoopError> {
    let (init, limit, step) = (init.float(), limit.float(), step.float());
    if step == 0.0 {
        return Err(ExactLoopError::ZeroStep);
    }
    if (step > 0.0 && init > limit) || (step < 0.0 && init < limit) {
        return Ok(ExactLoopPrep::Skip);
    }
    let mode = float_mode(init, limit, step);
    Ok(ExactLoopPrep::Run(ExactLoopState {
        counter: ParsedNumber::Float(init),
        limit: ParsedNumber::Float(limit),
        step: ParsedNumber::Float(step),
        remaining: 0,
        mode,
    }))
}

fn float_mode(init: f64, limit: f64, step: f64) -> f64 {
    if init.is_nan() || limit.is_nan() || step.is_nan() {
        MODE_REM
    } else if step > 0.0 {
        MODE_ASC
    } else {
        MODE_DESC
    }
}

/// Lua's `OP_FORLOOP` counter update and continuation decision.
pub(crate) fn advance_exact_loop(state: &mut ExactLoopState) -> bool {
    use ParsedNumber::{Float, Int};
    match (state.mode, state.counter, state.step) {
        (MODE_REM, Int(counter), Int(step)) => {
            let previous = state.remaining;
            state.counter = Int(counter.wrapping_add(step));
            state.remaining = previous.saturating_sub(1);
            previous > 0
        }
        (mode, counter, step) => {
            let next = counter.float() + step.float();
            state.counter = Float(next);
            if mode == MODE_REM {
                false
            } else if mode == MODE_ASC {
                next <= state.limit.float()
            } else {
                state.limit.float() <= next
            }
        }
    }
}

/// Reduce a proven `sum += constant` body on an ascending integer loop. The
/// current body has run; this accounts for its step, then consumes remaining
/// visits through the shared `UnitPrefix`.
pub(crate) fn repeat_counted_add(
    state: ExactLoopState,
    sum: ParsedNumber,
    delta: i32,
    fuel: u32,
) -> Option<CountedAddResult> {
    let (ParsedNumber::Int(sum), ParsedNumber::Int(_), ParsedNumber::Int(step)) =
        (sum, state.counter, state.step)
    else {
        return None;
    };
    if state.mode != MODE_REM || step != 1 || i32::try_from(sum).is_err() {
        return None;
    }
    let mut next = state;
    if !advance_exact_loop(&mut next) {
        return None;
    }
    let (ParsedNumber::Int(first), ParsedNumber::Int(_)) = (next.counter, next.limit) else {
        return None;
    };
    let (Ok(first), Ok(start)) = (i32::try_from(first), i32::try_from(sum)) else {
        return None;
    };
    let future = next.remaining.checked_add(1)?;
    let prefix = UnitPrefix::new(first, future.min(u32::MAX as u64) as u32, fuel)?;
    let sum = prefix.sum(start, delta)?;
    let count = u64::from(prefix.count());
    let continues = count <= next.remaining;
    next.counter = ParsedNumber::Int(i64::from(prefix.first() + prefix.count()));
    next.remaining = next.remaining.saturating_sub(count);
    Some(CountedAddResult {
        state: next,
        sum: ParsedNumber::Int(i64::from(sum)),
        continues,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn integer_counter_wraps_after_last_exact_iteration() {
        let ExactLoopPrep::Run(mut state) = prepare_exact_loop(
            ParsedNumber::Int(i64::MAX - 1),
            ParsedNumber::Int(i64::MAX),
            ParsedNumber::Int(1),
        )
        .unwrap() else {
            panic!("loop should run");
        };
        assert!(advance_exact_loop(&mut state));
        assert_eq!(state.counter, ParsedNumber::Int(i64::MAX));
        assert!(!advance_exact_loop(&mut state));
        assert_eq!(state.counter, ParsedNumber::Int(i64::MIN));
    }

    #[test]
    fn zero_integer_and_float_steps_are_errors_before_skip() {
        assert_eq!(
            prepare_exact_loop(
                ParsedNumber::Int(2),
                ParsedNumber::Int(1),
                ParsedNumber::Int(0),
            ),
            Err(ExactLoopError::ZeroStep)
        );
        assert_eq!(
            prepare_exact_loop(
                ParsedNumber::Int(2),
                ParsedNumber::Int(1),
                ParsedNumber::Float(-0.0),
            ),
            Err(ExactLoopError::ZeroStep)
        );
    }

    #[test]
    fn counted_add_uses_shared_unit_prefix_for_loop_body() {
        let ExactLoopPrep::Run(state) = prepare_exact_loop(
            ParsedNumber::Int(2),
            ParsedNumber::Int(5),
            ParsedNumber::Int(1),
        )
        .unwrap() else {
            panic!("loop should run");
        };
        let reduced = repeat_counted_add(state, ParsedNumber::Int(1), 1, 4096).unwrap();
        assert!(!reduced.continues);
        assert_eq!(reduced.sum, ParsedNumber::Int(4));
        assert_eq!(reduced.state.counter, ParsedNumber::Int(6));
        assert_eq!(reduced.state.remaining, 0);
    }

    #[test]
    fn counted_add_resume_and_fuel_boundaries_match_the_loop_window() {
        let ExactLoopPrep::Run(state) = prepare_exact_loop(
            ParsedNumber::Int(2),
            ParsedNumber::Int(10_000),
            ParsedNumber::Int(1),
        )
        .unwrap() else {
            panic!("loop should run");
        };
        for fuel in [4095, 4096, 4097] {
            let reduced = repeat_counted_add(state, ParsedNumber::Int(1), 1, fuel).unwrap();
            assert!(reduced.continues);
            assert_eq!(reduced.sum, ParsedNumber::Int(1 + i64::from(fuel)));
            assert_eq!(
                reduced.state.counter,
                ParsedNumber::Int(3 + i64::from(fuel))
            );
            assert_eq!(reduced.state.remaining, 9997 - u64::from(fuel));
        }
    }

    #[test]
    fn counted_add_prefix_resumes_after_one_batch() {
        let ExactLoopPrep::Run(state) = prepare_exact_loop(
            ParsedNumber::Int(2),
            ParsedNumber::Int(5),
            ParsedNumber::Int(1),
        )
        .unwrap() else {
            panic!("loop should run");
        };
        let first = repeat_counted_add(state, ParsedNumber::Int(1), 1, 1).unwrap();
        assert!(first.continues);
        assert_eq!(first.sum, ParsedNumber::Int(2));
        assert_eq!(first.state.counter, ParsedNumber::Int(4));
        let second = repeat_counted_add(first.state, ParsedNumber::Int(3), 1, 1).unwrap();
        assert!(!second.continues);
        assert_eq!(second.sum, ParsedNumber::Int(4));
        assert_eq!(second.state.counter, ParsedNumber::Int(6));
    }

    #[test]
    fn counted_add_declines_without_mutation_when_sum_leaves_i32() {
        let ExactLoopPrep::Run(state) = prepare_exact_loop(
            ParsedNumber::Int(2),
            ParsedNumber::Int(5),
            ParsedNumber::Int(1),
        )
        .unwrap() else {
            panic!("loop should run");
        };
        assert!(repeat_counted_add(state, ParsedNumber::Int(i32::MAX as i64), 1, 10).is_none());
        assert_eq!(state.counter, ParsedNumber::Int(2));
        assert!(repeat_counted_add(state, ParsedNumber::Int(1_i64 << 53), 1, 10).is_none());
    }
}
