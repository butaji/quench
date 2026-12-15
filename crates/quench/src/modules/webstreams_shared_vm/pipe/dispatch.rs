//! `pipe`'s host members, routed by the reaction each one serves: the step loop, the write
//! waits, the shutdown, the watchers and the promise aggregates.

use super::*;
use crate::modules::host_members::{captured, current};

pub(crate) fn member(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let value = arg(c, args, 0);
    match current::<Member>(c)?.route() {
        PipeRoute::Step(member) => step_member(c, member, value)?,
        PipeRoute::Wait(member) => wait_member(c, member, value)?,
        PipeRoute::Shutdown(member) => shutdown_member(c, member, value)?,
        PipeRoute::Watch(member) => watch_member(c, member, value)?,
        PipeRoute::All(member) => all_member(c, member, value)?,
    }
    Ok(c.undefined())
}

/// Rejects the promise captured second, with `reason`.
fn fail_captured(c: &mut Context<'_>, reason: RootId) -> Done {
    let [_, promise] = captured(c)?;
    fail(c, promise, reason)
}

fn step_member(c: &mut Context<'_>, member: StepMember, value: RootId) -> Done {
    match member {
        StepMember::StepReady => {
            let [pipe, promise] = captured(c)?;
            let read = deferred(c)?;
            let reader = get(c, pipe, READER)?;
            let writer = get(c, pipe, WRITER)?;
            let request = new_request(
                c,
                ReadSteps::Pipe,
                &[
                    PROMISE,
                    request::WRITER,
                    request::PIPE,
                    crate::modules::keys::KIND,
                ],
                &[read, writer, pipe],
            )?;
            readable::default_reader_read(c, reader, request)?;
            c.resolve_promise_rooted(promise, read)
        }
        StepMember::StepFailed | StepMember::RunFailed => fail_captured(c, value),
        StepMember::Stepped => {
            let [pipe, run] = captured(c)?;
            if c.truthy_rooted(value)? {
                settle_undefined(c, run)
            } else {
                run_step(c, pipe, run)
            }
        }
    }
}

fn wait_member(c: &mut Context<'_>, member: WaitMember, value: RootId) -> Done {
    match member {
        WaitMember::WaitWritten => {
            let [pipe, promise, write] = captured(c)?;
            let current = get(c, pipe, CURRENT_WRITE)?;
            if same(c, write, current)? {
                settle_undefined(c, promise)
            } else {
                let again = wait_for_current_write(c, pipe)?;
                upon(
                    c,
                    again,
                    Some(Member::WaitSettled),
                    Some(Member::WaitFailed),
                    &[pipe, promise],
                )
                .map(drop)
            }
        }
        WaitMember::WaitSettled => {
            let [_, promise] = captured(c)?;
            settle_undefined(c, promise)
        }
        WaitMember::WaitFailed => fail_captured(c, value),
    }
}

fn shutdown_member(c: &mut Context<'_>, member: ShutdownMember, value: RootId) -> Done {
    match member {
        ShutdownMember::ShutdownWritten => {
            let [pipe, action, action_error, rejected, original] = captured(c)?;
            if is_undefined(c, action) {
                let rejected = c.truthy_rooted(rejected)?;
                finalize(c, pipe, rejected, original)
            } else {
                complete(c, pipe, action, action_error, rejected, original)
            }
        }
        ShutdownMember::ShutdownFailed | ShutdownMember::ActionFailed => {
            let [pipe] = captured(c)?;
            finalize(c, pipe, true, value)
        }
        ShutdownMember::ActionDone => {
            let [pipe, rejected, original] = captured(c)?;
            let rejected = c.truthy_rooted(rejected)?;
            finalize(c, pipe, rejected, original)
        }
    }
}

fn watch_member(c: &mut Context<'_>, member: WatchMember, value: RootId) -> Done {
    match member {
        WatchMember::SourceErrored | WatchMember::DestErrored => {
            let [pipe] = captured(c)?;
            errored_action(c, pipe, Member::from(member), value)
        }
        WatchMember::SourceClosed => {
            let [pipe] = captured(c)?;
            source_closed(c, pipe)
        }
        WatchMember::Nop => Ok(()),
        WatchMember::Abort => {
            let [pipe] = captured(c)?;
            abort_algorithm(c, pipe)
        }
    }
}

fn all_member(c: &mut Context<'_>, member: AllMember, value: RootId) -> Done {
    match member {
        AllMember::AllFulfilled => {
            let [aggregate] = captured(c)?;
            let remaining = num(c, aggregate, REMAINING)? - 1.0;
            put_num(c, aggregate, REMAINING, remaining)?;
            if remaining == 0.0 {
                let promise = get(c, aggregate, PROMISE)?;
                settle_undefined(c, promise)?;
            }
            Ok(())
        }
        AllMember::AllRejected => {
            let [aggregate] = captured(c)?;
            let promise = get(c, aggregate, PROMISE)?;
            fail(c, promise, value)
        }
    }
}
