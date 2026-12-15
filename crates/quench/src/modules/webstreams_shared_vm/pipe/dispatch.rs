//! `pipe`'s host members, routed by the reaction each one serves: the step loop, the write
//! waits, the shutdown, the watchers and the promise aggregates.

use super::*;
use crate::modules::host_members::{captured, current};

pub(crate) fn member(c: &mut Context<'_>, _: RootId, args: &[RootId]) -> Outcome {
    let member: Member = current(c)?;
    let value = arg(c, args, 0);
    match member {
        Member::StepReady | Member::StepFailed | Member::Stepped | Member::RunFailed => {
            step_member(c, member, value)?
        }
        Member::WaitWritten | Member::WaitSettled | Member::WaitFailed => {
            wait_member(c, member, value)?
        }
        Member::ShutdownWritten
        | Member::ShutdownFailed
        | Member::ActionDone
        | Member::ActionFailed => shutdown_member(c, member, value)?,
        Member::SourceErrored
        | Member::DestErrored
        | Member::SourceClosed
        | Member::Nop
        | Member::Abort => watch_member(c, member, value)?,
        Member::AllFulfilled | Member::AllRejected => all_member(c, member, value)?,
    }
    Ok(c.undefined())
}

/// Rejects the promise captured second, with `reason`.
fn fail_captured(c: &mut Context<'_>, reason: RootId) -> Done {
    let [_, promise] = captured(c)?;
    fail(c, promise, reason)
}

fn step_member(c: &mut Context<'_>, member: Member, value: RootId) -> Done {
    match member {
        Member::StepReady => {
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
        Member::StepFailed | Member::RunFailed => fail_captured(c, value),
        Member::Stepped => {
            let [pipe, run] = captured(c)?;
            if c.truthy_rooted(value)? {
                settle_undefined(c, run)
            } else {
                run_step(c, pipe, run)
            }
        }
        Member::WaitWritten
        | Member::WaitSettled
        | Member::WaitFailed
        | Member::ShutdownWritten
        | Member::ShutdownFailed
        | Member::ActionDone
        | Member::ActionFailed
        | Member::SourceErrored
        | Member::DestErrored
        | Member::SourceClosed
        | Member::Nop
        | Member::Abort
        | Member::AllFulfilled
        | Member::AllRejected => unreachable!("routed to the step members"),
    }
}

fn wait_member(c: &mut Context<'_>, member: Member, value: RootId) -> Done {
    match member {
        Member::WaitWritten => {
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
        Member::WaitSettled => {
            let [_, promise] = captured(c)?;
            settle_undefined(c, promise)
        }
        Member::WaitFailed => fail_captured(c, value),
        Member::StepReady
        | Member::StepFailed
        | Member::Stepped
        | Member::RunFailed
        | Member::ShutdownWritten
        | Member::ShutdownFailed
        | Member::ActionDone
        | Member::ActionFailed
        | Member::SourceErrored
        | Member::DestErrored
        | Member::SourceClosed
        | Member::Nop
        | Member::Abort
        | Member::AllFulfilled
        | Member::AllRejected => unreachable!("routed to the wait members"),
    }
}

fn shutdown_member(c: &mut Context<'_>, member: Member, value: RootId) -> Done {
    match member {
        Member::ShutdownWritten => {
            let [pipe, action, action_error, rejected, original] = captured(c)?;
            if is_undefined(c, action) {
                let rejected = c.truthy_rooted(rejected)?;
                finalize(c, pipe, rejected, original)
            } else {
                complete(c, pipe, action, action_error, rejected, original)
            }
        }
        Member::ShutdownFailed | Member::ActionFailed => {
            let [pipe] = captured(c)?;
            finalize(c, pipe, true, value)
        }
        Member::ActionDone => {
            let [pipe, rejected, original] = captured(c)?;
            let rejected = c.truthy_rooted(rejected)?;
            finalize(c, pipe, rejected, original)
        }
        Member::StepReady
        | Member::StepFailed
        | Member::Stepped
        | Member::RunFailed
        | Member::WaitWritten
        | Member::WaitSettled
        | Member::WaitFailed
        | Member::SourceErrored
        | Member::DestErrored
        | Member::SourceClosed
        | Member::Nop
        | Member::Abort
        | Member::AllFulfilled
        | Member::AllRejected => unreachable!("routed to the shutdown members"),
    }
}

fn watch_member(c: &mut Context<'_>, member: Member, value: RootId) -> Done {
    match member {
        Member::SourceErrored | Member::DestErrored => {
            let [pipe] = captured(c)?;
            errored_action(c, pipe, member, value)
        }
        Member::SourceClosed => {
            let [pipe] = captured(c)?;
            source_closed(c, pipe)
        }
        Member::Nop => Ok(()),
        Member::Abort => {
            let [pipe] = captured(c)?;
            abort_algorithm(c, pipe)
        }
        Member::StepReady
        | Member::StepFailed
        | Member::Stepped
        | Member::RunFailed
        | Member::WaitWritten
        | Member::WaitSettled
        | Member::WaitFailed
        | Member::ShutdownWritten
        | Member::ShutdownFailed
        | Member::ActionDone
        | Member::ActionFailed
        | Member::AllFulfilled
        | Member::AllRejected => unreachable!("routed to the watchers"),
    }
}

fn all_member(c: &mut Context<'_>, member: Member, value: RootId) -> Done {
    match member {
        Member::AllFulfilled => {
            let [aggregate] = captured(c)?;
            let remaining = num(c, aggregate, REMAINING)? - 1.0;
            put_num(c, aggregate, REMAINING, remaining)?;
            if remaining == 0.0 {
                let promise = get(c, aggregate, PROMISE)?;
                settle_undefined(c, promise)?;
            }
            Ok(())
        }
        Member::AllRejected => {
            let [aggregate] = captured(c)?;
            let promise = get(c, aggregate, PROMISE)?;
            fail(c, promise, value)
        }
        Member::StepReady
        | Member::StepFailed
        | Member::Stepped
        | Member::RunFailed
        | Member::WaitWritten
        | Member::WaitSettled
        | Member::WaitFailed
        | Member::ShutdownWritten
        | Member::ShutdownFailed
        | Member::ActionDone
        | Member::ActionFailed
        | Member::SourceErrored
        | Member::DestErrored
        | Member::SourceClosed
        | Member::Nop
        | Member::Abort => unreachable!("routed to the aggregates"),
    }
}
