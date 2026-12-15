//! The guest's handle to a child: its `_handle` methods and `hasRef`, which reference or
//! unreference the child's process record, and the disposal of the child.
use crate::modules::node_errors_shared_vm::illegal_invocation;
use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{Attrs, Key};
use super::*;
use crate::host::node_host::{ChildHandlePhase, SharedChildProcess};
use crate::modules::handle_state::{has_ref, set_ref};
use crate::host::shared_vm::operation;

/// Node's generic disposable observes public killed/kill hooks and returns
/// undefined, retaining the original thrown value from either hook.
pub(crate) fn dispose_child(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let child = args.first().copied().unwrap_or(undefined);
    let killed = property(context, child, "killed")?;
    if !context.truthy_rooted(killed)? {
        let kill = property(context, child, "kill")?;
        context.call_rooted(kill, child, &[])?;
    }
    Ok(undefined)
}

/// Defines the handle's `ref` and `unref` methods, each named for its own reference state.
fn install_reference_methods(
    context: &mut NativeContext<'_>,
    handle: RootId,
    id_root: RootId,
) -> Result<(), RootedError> {
    for (name, reference) in [("ref", true), ("unref", false)] {
        let reference = context.boolean(reference);
        let data = context.array_rooted(&[id_root, handle, reference])?;
        let method = context.host_function_with_data(
            operation!("childProcessHandleReference"),
            data,
        )?;
        let key = context.string_rooted("name");
        let name_root = context.string_rooted(name);
        define_data(context, method, &[(Key::Rooted(key), name_root)], Attrs::CONFIGURABLE)?;
        set_checked(context, handle, name, method, CHILD_RESULT_OWNER)?;
    }
    Ok(())
}

pub(super) fn install_process_handle(
    context: &mut NativeContext<'_>,
    id: u64,
    child: RootId,
) -> Result<(), RootedError> {
    let handle = context.object_rooted()?;
    let id_root = context.number(id as f64);
    install_reference_methods(context, handle, id_root)?;
    let data = context.array_rooted(&[id_root, handle])?;
    let has_ref = context.host_function_with_data(
        operation!("childProcessHandleHasRef"),
        data,
    )?;
    let key = context.string_rooted("name");
    let name = context.string_rooted("hasRef");
    define_data(context, has_ref, &[(Key::Rooted(key), name)], Attrs::CONFIGURABLE)?;
    set_checked(context, handle, "hasRef", has_ref, CHILD_RESULT_OWNER)?;
    let pid = property(context, child, "pid")?;
    set_checked(context, handle, "pid", pid, CHILD_RESULT_OWNER)?;
    set_checked(context, child, "_handle", handle, CHILD_RESULT_OWNER)
}

pub(crate) fn reference_child(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let child = args.first().copied().unwrap_or(undefined);
    let handle = property(context, child, "_handle")?;
    if context.truthy_rooted(handle)? {
        // Node's guard and public method call perform two observable gets.
        let handle = property(context, child, "_handle")?;
        let reference = args.get(1).copied().unwrap_or(undefined);
        let name = if context.truthy_rooted(reference)? {
            "ref"
        } else {
            "unref"
        };
        let method = property(context, handle, name)?;
        context.call_rooted(method, handle, &[])?;
    }
    Ok(undefined)
}

/// Whether the child's handle has settled, so its reference no longer follows the process.
fn is_closed(process: &SharedChildProcess) -> bool {
    matches!(process.handle_phase, ChildHandlePhase::Closed(_))
}

fn handle_owner(
    context: &mut NativeContext<'_>,
    receiver: RootId,
) -> Result<(u64, RootId), RootedError> {
    let data = context.host_function_data()?;
    let handle = property(context, data, "1")?;
    if !context.strict_equal_rooted(receiver, handle)? {
                return Err(illegal_invocation(context));
    }
    let id = property(context, data, "0")?;
    let id = context
        .rooted_value(id)
        .and_then(|value| value.as_number())
        .ok_or_else(|| RootedError::host("child handle owner missing"))? as u64;
    Ok((id, data))
}

pub(crate) fn reference_handle(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (id, data) = handle_owner(context, receiver)?;
    let reference = property(context, data, "2")?;
    let reference = context.truthy_rooted(reference)?;
    set_ref(context, reference, |s| {
        s.child_processes
            .get_mut(&id)
            .filter(|process| !is_closed(process))
            .map(|process| &mut process.referenced)
    });
    Ok(context.undefined())
}

pub(crate) fn handle_has_ref(
    context: &mut NativeContext<'_>,
    receiver: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let (id, _) = handle_owner(context, receiver)?;
    let reference = has_ref(context, |s| {
        s.child_processes
            .get(&id)
            .filter(|process| !is_closed(process))
            .map(|process| &process.referenced)
    });
    Ok(match reference {
        Some(reference) => context.boolean(reference),
        None => context.undefined(),
    })
}
