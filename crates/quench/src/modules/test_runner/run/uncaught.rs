//! Process-level events no test body owns: an uncaught error fails the running test, and the
//! event loop draining cancels what is still pending (Node's process handlers).
use super::driver::drive;
use super::teardown::cancel;
use super::*;

/// Node's `createProcessEventHandler`: an uncaught error fails the running test, or,
/// with none running, becomes a root diagnostic that fails the run.
pub(crate) fn process_error(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let event = super::super::data_text(c)?;
    let error = args.first().copied().unwrap_or_else(|| c.undefined());
    let running = with_state(c, |state| {
        let mut current = ROOT;
        while let Some(child) = state.tree[current].running_child {
            current = child;
        }
        (current != ROOT && !state.tree[current].step.is_finished()).then_some(current)
    });
    match running {
        Some(id) => {
            let kind = if event == "uncaughtException" {
                FailureType::UncaughtException
            } else {
                FailureType::UnhandledRejection
            };
            fail(c, id, kind, Cause::Thrown(error))?;
        }
        None => {
            let text = c.to_string(error)?;
            let message = format!(
                "Error: A resource generated asynchronous activity after the test ended. This activity created the error \"{text}\" which triggered an {event} event, caught by the test runner."
            );
            with_state(c, |state| {
                state.tree[ROOT].diagnostics.push(message.clone())
            });
            fail(c, ROOT, FailureType::TestCode, Cause::Message(message))?;
        }
    }
    Ok(c.undefined())
}

/// Node's `exitHandler`: when the loop drains, cancel what is still pending and end the run.
pub(crate) fn before_exit(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (step, children) = with_state(c, |state| {
        (state.tree[ROOT].step, state.tree[ROOT].children.clone())
    });
    if matches!(
        step,
        Step::After(_) | Step::Finishing | Step::Finished { .. }
    ) {
        return Ok(c.undefined());
    }
    with_state(c, |state| state.draining = true);
    for child in children {
        cancel(c, child, CANCELLED_AT_EXIT)?;
    }
    drive(c, ROOT)?;
    Ok(c.undefined())
}
