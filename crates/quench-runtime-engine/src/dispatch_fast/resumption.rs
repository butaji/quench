//! Lane resumption: the resumed-state enum, and the accumulator positions a handler resumes with.

use super::*;

/// One handoff to the interpreter. A body or region first recovers its
/// activation, then consumes this executor with the recovered outcome.
/// Only the caller's return protocol varies, selected statically at the edge.
#[must_use]
pub(super) struct Executor {
    cx: *mut LaneContext,
    origin: Ip,
}

impl Executor {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn at(cx: *mut LaneContext, origin: Ip) -> Self {
        Self { cx, origin }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn resume(
        self,
        outcome: LaneBodyLeft,
        complete: impl FnOnce(*mut LaneContext, Ip, Value) -> Resumed,
    ) -> Resumed {
        let Self { cx, origin } = self;
        match outcome {
            LaneBodyLeft::Terminated => Resumed::Exit(exit(cx, LaneExit::At(origin as usize))),
            LaneBodyLeft::Resume(_, next, _) if body_calls::left_lane(next) => Resumed::Exit(next),
            LaneBodyLeft::Resume(registers, next, carried) => Resumed::At(registers, next, carried),
            LaneBodyLeft::Raised(record) => Resumed::Exit(raised_exit_in_lane(cx, record)),
            LaneBodyLeft::Completed(record, value) => complete(cx, record, value),
        }
    }
}

/// Where the lane continues once an activation completes (`complete_activation_in_lane`): after
/// the call in its caller, with these registers and view, or out of the lane at a frame's
/// call record that returns the completion (`frame_return`).
pub(super) enum Resumed {
    At(Registers, Ip, Carried),
    /// The handler's result as it is: an `exit`, or a record the lane dispatches next from its
    /// context's state (a handler a raise entered, `unwound_in_place`).
    Exit(Ip),
}

impl Resumed {
    /// The resumption an activation's result makes: its registers and first record continue with
    /// `view`, or its exit leaves the lane there.
    pub(super) fn of_activation(activated: Result<(Registers, Ip), Ip>, view: Carried) -> Self {
        match activated {
            Ok((registers, next)) => Resumed::At(registers, next, view),
            Err(next) => Resumed::Exit(next),
        }
    }

    /// The record the lane loop continues at for this resumption, which it dispatches with
    /// the context's registers and view, as a build without sibling calls continues every
    /// record (`next!`): for a helper whose own result is the lane loop's.
    pub(super) fn into_loop(self) -> Ip {
        match self {
            Resumed::At(_, next, _) | Resumed::Exit(next) => next,
        }
    }
}

pub(super) use quench_runtime::vm::engine_types::ACC_NONE;

/// `LaneView::accumulator_registers` of a record that reads no accumulator.
pub(crate) const NO_ACCUMULATOR: u16 = u16::MAX;

/// The first register of the immediate's register pair: a select's
/// condition.
pub(super) const ACC_PAIR: u8 = 4;

/// Accumulator positions a record may read: none, A, B, C and the pair.
pub(crate) const ACC_POSITIONS: usize = 5;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recovered_frames_keep_their_own_continuation() {
        let mut value = Value::integer(7);
        let registers = Registers(&mut value);
        let cx = std::ptr::null_mut();
        let view = Carried::script(std::ptr::from_mut(&mut value).cast());
        let next = std::ptr::dangling::<LaneInstruction>();
        let resume = |ip| {
            Executor::at(cx, std::ptr::null())
                .resume(LaneBodyLeft::Resume(registers, ip, view), |_, _, _| {
                    panic!("resuming a frame cannot complete it")
                })
        };
        let Resumed::At(r, pc, carried) = resume(next) else {
            panic!("lost continuation")
        };
        assert_eq!(pc, next);
        assert_eq!(r.0, registers.0);
        assert_eq!(carried.memory.bytes, view.memory.bytes);
        let tag = std::ptr::without_provenance(EXIT_TAG);
        assert!(matches!(resume(tag), Resumed::Exit(ip) if ip == tag));
    }

    #[test]
    fn completion_uses_the_return_record_once() {
        let origin = std::ptr::null();
        let record = std::ptr::dangling::<LaneInstruction>();
        let value = Value::integer(42);
        let resumed = Executor::at(std::ptr::null_mut(), origin).resume(
            LaneBodyLeft::Completed(record, value),
            |_, pc, result| {
                assert_eq!(pc, record);
                assert_eq!(result, value);
                Resumed::Exit(pc)
            },
        );
        assert!(matches!(resumed, Resumed::Exit(pc) if pc == record));
    }
}
