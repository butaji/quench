use super::activation::{
    AsyncGeneratorOperation, AsyncGeneratorRequest, Completion, Continuation, GeneratorRecord,
    JobResume,
};
use super::promise::{PromiseState, ThenCapability};
use super::promise_async::StopOwner;
use super::*;
use crate::heap::AwaitKind;

#[cfg(test)]
mod arguments_tests;
#[cfg(test)]
mod async_await_tests;
mod async_delegation;
mod async_request_queue;
mod async_return;
#[cfg(test)]
mod eval_tests;
#[cfg(test)]
mod hidden_name_tests;
#[cfg(test)]
mod iteration_environment_tests;
#[cfg(test)]
mod job_shape_tests;
mod job_windows;
#[cfg(test)]
mod native_step_tests;
mod resumption_steps;
mod return_completion;
#[cfg(test)]
mod root_tests;
#[cfg(test)]
mod window_raise_tests;
mod window_steps;
#[cfg(test)]
mod with_scope_tests;
mod yield_star_delegation;

/// How a generator's resumption stopped (`Vm::resume_generator_step`).
pub(super) enum GeneratorStep {
    /// At a `yield` of the value.
    Yielded(Value),
    /// At a `yield*` passing its delegate's own result object on.
    Delegated(Value),
    /// Its body completed with the value, or it had completed before.
    Done(Value),
}

/// A generator step whose activation the lane made a frame (`Vm::push_generator_window_frame`):
/// whether the step's result is the object an iteration step reuses
/// (`Vm::reused_iterator_result`) rather than a fresh one. The generator is the receiver of
/// the step's native activation, which keeps it alive while its frame runs.
pub struct GeneratorResume {
    reuses_result: bool,
}

/// The reaction natives a `yield*` delegation hands the awaited result's `then`.
const ASYNC_GENERATOR_DELEGATE_REACTIONS: [Native; 2] = [
    Native::AsyncGeneratorDelegateFulfilled,
    Native::AsyncGeneratorDelegateRejected,
];

impl GeneratorResume {
    /// The resume of a step whose result is the reused iteration object or a fresh one.
    pub fn new(reuses_result: bool) -> Self {
        Self { reuses_result }
    }
}

/// How the frame a generator's activation became stopped running: a `yield` of a value, which
/// suspends the frame back into its generator at its resume register (or a `yield*` passing its
/// delegate's result on), or a return.
pub enum MaterializedStop {
    Yielded {
        destination: crate::bytecode::Register,
        delegated_result: Option<Value>,
    },
    /// An async generator's frame awaiting in place (`Completion::AsyncRequest`).
    Awaited {
        destination: crate::bytecode::Register,
    },
    Returned,
}

#[cfg(test)]
mod call_completion_tests {
    use super::*;

    #[test]
    fn generator_completion_moves_resume_state_once() {
        for reuses_result in [false, true] {
            let mut completion = CallCompletion::Generator(GeneratorResume { reuses_result });
            assert!(completion.take_promise().is_none());
            assert!(completion.is_generator());
            let resume = completion.take_generator().expect("generator completion");
            assert_eq!(resume.reuses_result, reuses_result);
            assert!(completion.take_generator().is_none());
            assert!(matches!(completion, CallCompletion::Value));
        }
    }
}
