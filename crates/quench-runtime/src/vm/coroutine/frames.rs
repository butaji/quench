//! Coroutine frame capture, teardown, and pending-call restoration helpers.

use super::*;
use crate::vm::activation::FrameRecord;
use crate::vm::dispatch_frame::{CallRecord, PendingGeneralCall, SavedProgram};

impl Vm {
    pub(super) fn take_saved_coroutine(
        &mut self,
        co: Value,
    ) -> Result<(Vec<Box<FrameRecord>>, Vec<SavedCoroutineCall>, Option<Register>, bool), JsError>
    {
        let state = self
            .heap
            .coroutine_mut(co)
            .ok_or_else(|| JsError("expected coroutine".into()))?;
        Ok((
            std::mem::take(&mut state.saved_frames),
            std::mem::take(&mut state.saved_pending),
            state.yield_destination.take(),
            std::mem::take(&mut state.yield_returns),
        ))
    }

    pub(super) fn rebuild_pending_calls(
        &mut self,
        p: &ResidualProgram,
        base_frame: usize,
        saved_pending: Vec<SavedCoroutineCall>,
    ) -> Result<Vec<PendingGeneralCall>, JsError> {
        let mut restored = Vec::with_capacity(saved_pending.len());
        for saved in saved_pending {
            let Ok(call_guard) = crate::stack::GuestCallGuard::enter() else {
                drop(restored);
                self.drain_coroutine_frames(base_frame);
                return Err(self.guest_exhaustion_error(p.kind));
            };
            let caller = base_frame + saved.caller_offset;
            restored.push(PendingGeneralCall {
                callee: self.live_frame(caller + 1),
                record: CallRecord {
                    caller,
                    caller_cursor: None,
                    call_pc: saved.call_pc,
                    destination: saved.destination,
                    completion: CallCompletion::Value,
                    returns: saved.returns,
                    call_guard: Some(call_guard),
                    caller_program: saved.caller_program.map(|id| SavedProgram {
                        id,
                        retained: self.programs.get(id),
                    }),
                },
            });
        }
        Ok(restored)
    }

    pub(super) fn capture_suspended_frames(&mut self, co: Value, base_frame: usize) -> Vec<Value> {
        let capture = self
            .call.coroutines
            .pending_yield
            .take()
            .expect("yield capture present on CoroutineYield");
        let mut saved_frames = Vec::with_capacity(self.frames.len().saturating_sub(base_frame));
        while self.frames.len() > base_frame {
            let mut frame = self.frames.pop().expect("frame above base_frame");
            frame.with_objects = self.with_stack.split_off(frame.with_base);
            saved_frames.push(FrameRecord::capture(frame));
        }
        saved_frames.reverse();
        if let Some(state) = self.heap.coroutine_mut(co) {
            state.status = CoroutineStatus::Suspended;
            state.started = true;
            state.saved_frames = saved_frames;
            state.saved_pending = capture.saved_pending;
            state.yield_destination = capture.yield_destination;
            state.yield_returns = capture.yield_returns;
        }
        self.reset_extra_returns_if_set();
        capture.values
    }

    pub(super) fn drain_coroutine_frames(&mut self, base_frame: usize) {
        while self.frames.len() > base_frame {
            let frame = self.frames.pop().expect("frame above base_frame");
            self.leave_region(frame.region_base);
            self.finish_frame_scopes(&frame);
            self.pool_frame(frame);
        }
    }
}

pub(super) fn drain_pending_calls(
    pending_calls: &mut Vec<PendingGeneralCall>,
    base_frame: usize,
) -> Vec<SavedCoroutineCall> {
    pending_calls
        .drain(..)
        .map(|popped| {
            let (callee, mut pending) = popped.split();
            // The callee's frame is saved with the coroutine, which leaves the stack.
            callee.retire();
            drop(pending.call_guard.take());
            SavedCoroutineCall {
                caller_offset: pending.caller - base_frame,
                call_pc: pending.call_pc,
                destination: pending.destination,
                returns: pending.returns,
                caller_program: pending.caller_program.map(|saved| saved.id),
            }
        })
        .collect()
}
