//! The `--permission` gate on net listens: process.permission.has('net') or an audit flag.
use super::*;
use crate::modules::event_target_shared_vm::{install_members, Attrs, DataValue, Key, Member};

/// Throws `ERR_ACCESS_DENIED` unless the permission model allows a net listen.
pub(super) fn check_net_permission(
    context: &mut Context<'_>,
    resource: Option<&str>,
) -> Result<(), RootedError> {
    if !permission_model_enabled(context) {
        return Ok(());
    }
    let Some((process, permission)) = permission_host(context)? else {
        return Ok(());
    };
    if net_access_granted(context, process, permission)? {
        return Ok(());
    }
    throw_permission_denied(context, resource)
}

fn permission_model_enabled(context: &mut Context<'_>) -> bool {
    let shared = node_state(context);
    let state = shared.borrow();
    let cli = &state.config.cli;
    cli.enabled("--permission") || cli.enabled("--permission-audit")
}

/// The `process` and `process.permission` objects, when the permission model exposes them.
fn permission_host(context: &mut Context<'_>) -> Result<Option<(RootId, RootId)>, RootedError> {
    let global = context.global_root()?;
    let process = get(context, global, "process")?;
    let permission = get(context, process, "permission")?;
    if !context.is_object_rooted(permission)? {
        return Ok(None);
    }
    Ok(Some((process, permission)))
}

/// `process.permission.has('net')`, or `--permission-audit` among the process arguments.
fn net_access_granted(
    context: &mut Context<'_>,
    process: RootId,
    permission: RootId,
) -> Result<bool, RootedError> {
    let has = get(context, permission, "has")?;
    let scope = context.string_rooted("net");
    let allowed = context.call_rooted(has, permission, &[scope])?;
    let allowed = context.truthy_rooted(allowed)?;
    let audited = audit_flag_present(context, process)?;
    Ok(allowed || audited)
}

fn audit_flag_present(context: &mut Context<'_>, process: RootId) -> Result<bool, RootedError> {
    let exec_argv = get(context, process, "execArgv")?;
    let audit_flag = context.string_rooted("--permission-audit");
    if !context.is_object_rooted(exec_argv)? {
        return Ok(false);
    }
    let includes = get(context, exec_argv, "includes")?;
    let audit = context.call_rooted(includes, exec_argv, &[audit_flag])?;
    context.truthy_rooted(audit)
}

fn throw_permission_denied(
    context: &mut Context<'_>,
    resource: Option<&str>,
) -> Result<(), RootedError> {
    let error = context.error_rooted(
        "Access to this API has been restricted. Use --allow-net to manage permissions.",
    )?;
    crate::modules::node_errors_shared_vm::decorate_error(
        context,
        error,
        crate::modules::codes::ACCESS_DENIED,
    )?;
    let key = context.string_rooted("permission");
    let value = context.string_rooted("Net");
    install_members(
        context,
        error,
        &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
        Attrs::ENUMERABLE,
        &[value],
    )?;
    if let Some(resource) = resource {
        let key = context.string_rooted("resource");
        let value = context.string_rooted(resource);
        install_members(
            context,
            error,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Err(context.throw(error))
}
