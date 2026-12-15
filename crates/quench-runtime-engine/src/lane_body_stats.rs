//! A lane view's lane-body counters, kept under `QUENCH_TRACE=js-jit`.

use crate::ext_traits::*;
use quench_runtime::vm::tier_events::Event;

pub(crate) use quench_runtime::vm::engine_types::LaneBodyStats;

#[quench_macros::ext(LaneBodyStatsOps1)]
impl LaneBodyStats {
    pub(crate) fn compiled(&self, function: u32, frames: &[crate::compiled::InlinedCall]) {
        self.function.set(function);
        self.compiles.set(self.compiles.get() + 1);
        self.frames.set(frames.len() as u32);
        self.compiled_at.borrow_mut().push(
            quench_runtime::clock::system_now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |elapsed| elapsed.as_millis() as u64),
        );
        *self.shape.borrow_mut() = frames
            .iter()
            .enumerate()
            .map(|(index, frame)| {
                let parent = frame
                    .parent
                    .map_or_else(|| String::from("root"), |parent| parent.to_string());
                format!(
                    "{index}:f{}<-{parent}@{}{}",
                    frame.target.function,
                    frame.call,
                    if frame.alternative.is_some() { "+" } else { "" }
                )
            })
            .collect::<Vec<_>>()
            .join(" ");
    }

    /// The runs that ended the activation (a return or an exception) and the runs that left it
    /// to the lane, which a test reads to see that no exception made a frame. A leave into a
    /// warming callee is the callee's warm-up, not the body's leave.
    #[cfg(test)]
    pub(crate) fn ended_runs(&self) -> (u32, u32) {
        let left: u32 = [Event::LeftAt, Event::LeftInlined, Event::LeftInCallee]
            .map(|end| self.ends[end.end_index()].get())
            .iter()
            .sum();
        (
            self.ends[Event::Completed.end_index()].get(),
            left - self.warming_leaves.get(),
        )
    }

    /// `frames`, the body's inlined calls, name the function a leave inside one was in.
    pub(crate) fn ended(
        &self,
        exit: crate::compiled::LaneExit,
        exits: &crate::compiled::ExitTable,
        frames: &[crate::compiled::InlinedCall],
        line: u64,
    ) {
        let index = Event::ended(exit).end_index();
        self.ends[index].set(self.ends[index].get() + 1);
        let Some(at) = self.leave_at(exit, exits, frames, line) else {
            return;
        };
        let mut leaves = self.leaves.borrow_mut();
        match leaves.iter_mut().find(|(leave, _)| *leave == at) {
            Some((_, count)) => *count += 1,
            None => leaves.push((at, 1)),
        }
    }

    /// The leave's entry in `leaves`, or `None` for a leave with no place to name: the compile that
    /// left there (the first being `c1`), the lowering line of a guard that made it
    /// (`JsStepDispatch::exit_line`), and the function and PC it left in.
    fn leave_at(
        &self,
        exit: crate::compiled::LaneExit,
        exits: &crate::compiled::ExitTable,
        frames: &[crate::compiled::InlinedCall],
        line: u64,
    ) -> Option<String> {
        let compile = self.compiles.get();
        let compile = if line == 0 {
            format!("c{compile}")
        } else {
            format!("c{compile} L{line}")
        };
        Some(match exit {
            crate::compiled::LaneExit::At(pc) => format!(
                "{compile} {pc}{}#{}@{pc}",
                exits.describe(exit),
                self.function.get()
            ),
            crate::compiled::LaneExit::Entry => format!("{compile} entry#{}", self.function.get()),
            crate::compiled::LaneExit::Inlined { frame, pc } => match frames.get(frame) {
                Some(call) => format!(
                    "{compile} {frame}:{pc}{}#{}@{pc}",
                    exits.describe(exit),
                    call.target.function
                ),
                None => format!("{compile} {frame}:{pc}"),
            },
            crate::compiled::LaneExit::Terminated
            | crate::compiled::LaneExit::Callee
            | crate::compiled::LaneExit::Returned { .. }
            | crate::compiled::LaneExit::Threw { .. }
            | crate::compiled::LaneExit::Retired { .. }
            | crate::compiled::LaneExit::Stub => return None,
        })
    }
}

/// Why a lane body's call or construction helper answered `LANE_CALL_MISSED`, which leaves the
/// body at the call: one variant per refusal site in `body_call_helper`, `body_construct_helper` and
/// `body_native_call_in_lane`, named `site:reason` (`MISS_NAMES`).
pub(crate) use quench_runtime::vm::engine_types::{MISS_NAMES, Miss};

/// Counts a miss for `reason` in the VM's tier events and answers the helper's miss.
#[cold]
#[unsafe(export_name = "quench_lane_miss")]
pub(crate) fn miss(vm: &quench_runtime::vm::Vm, reason: Miss) -> u64 {
    vm.programs.tier_events().record_miss(reason);
    decline(MISS_NAMES[reason as usize]);
    crate::compiled::LANE_CALL_MISSED
}
const _: [fn(&quench_runtime::vm::Vm, Miss) -> u64; 2] = [miss, crate::compiled::lane_interface::miss];

thread_local! { static DECLINE: std::cell::Cell<&'static str> = const { std::cell::Cell::new("") }; }

/// Names why the decision in progress declines a body, which the view's declined body (`LaneBodyHistory::declined`)
/// keeps for the diagnostics report (`QUENCH_LANE_STATE`).
pub(crate) fn decline(reason: &'static str) {
    DECLINE.with(|cell| {
        if cell.get().is_empty() {
            cell.set(reason)
        }
    });
}

/// The last `decline` reason, cleared.
pub(crate) fn take_decline() -> &'static str {
    DECLINE.with(|cell| cell.replace(""))
}

