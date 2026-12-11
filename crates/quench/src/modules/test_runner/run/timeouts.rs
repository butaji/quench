//! A test's timeout: a timer per body that cancels the body if it is still running when the
//! timer fires.
use super::super::report;
use super::driver::drive;
use super::*;

/// Node's `stopTest`: a body still running after the test's `timeout` is cancelled.
pub(super) fn start_timeout(c: &mut Context<'_>, id: NodeId) -> Result<(), RootedError> {
    let Some(timeout) = with_state(c, |state| state.tree[id].timeout) else {
        return Ok(());
    };
    let data = c.number(id as f64);
    let expire = function(
        c,
        crate::host::shared_vm::operation!("nodeTestTimeout"),
        "",
        data,
    )?;
    let global = c.global_root()?;
    let set_timeout = get(c, global, "setTimeout")?;
    let delay = c.number(timeout);
    let timer = c.call_rooted(set_timeout, global, &[expire, delay])?;
    let timer = c.retain(timer)?;
    with_state(c, |state| state.tree[id].timer = Some(timer));
    Ok(())
}

pub(super) fn clear_timeout(c: &mut Context<'_>, id: NodeId) -> Result<(), RootedError> {
    let Some(timer) = with_state(c, |state| state.tree[id].timer.take()) else {
        return Ok(());
    };
    let global = c.global_root()?;
    let clear = get(c, global, "clearTimeout")?;
    c.call_rooted(clear, global, &[timer])?;
    c.release_root(timer);
    Ok(())
}

pub(crate) fn timed_out(
    c: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let id = c
        .rooted_value(data)
        .and_then(|value| value.as_number())
        .unwrap_or_default() as NodeId;
    let (step, timeout, timer) = with_state(c, |state| {
        let node = &mut state.tree[id];
        (
            node.step,
            node.timeout.unwrap_or_default(),
            node.timer.take(),
        )
    });
    if let Some(timer) = timer {
        c.release_root(timer);
    }
    if step.is_finished() || step != Step::Body {
        return Ok(c.undefined());
    }
    let failed = with_state(c, |state| state.tree[id].failure.is_some());
    if !failed {
        let message = format!("test timed out after {}ms", report::number(timeout));
        fail(c, id, FailureType::TestTimeout, Cause::Message(message))?;
    }
    with_state(c, |state| {
        let node = &mut state.tree[id];
        node.awaiting += 1;
        node.step = next(node.kind, Step::Body);
    });
    drive(c, id)?;
    Ok(c.undefined())
}
