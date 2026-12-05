//! Child process execution backed by the host operating system.

pub(super) const CHILD_RESULT_OWNER: &str = "set child_process result ";

use crate::host::NodeHost;
use crate::{
    modules::js::{is_nullish, node_state, set_checked, set_checked_string},
    modules::node_errors_shared_vm::{Plain, throw_plain_coded},
};
use quench_runtime::{NativeContext, RootId, RootedError};
#[cfg(not(unix))]
use std::io::Read;
use std::time::Duration;
use std::{
    process::Command,
    sync::{atomic::AtomicU64, mpsc},
};

static NEXT_CHILD_PROCESS_ID: AtomicU64 = AtomicU64::new(1);

#[path = "child_process_shared_vm/cancel.rs"]
mod cancel;
#[path = "child_process_shared_vm/construct.rs"]
mod construct;
#[path = "child_process_shared_vm/cwd.rs"]
mod cwd;
#[path = "child_process_shared_vm/exit_status.rs"]
mod exit_status;
#[path = "child_process_shared_vm/failure.rs"]
mod failure;
#[path = "child_process_shared_vm/handles.rs"]
mod handles;
#[path = "child_process_shared_vm/hooks.rs"]
mod hooks;
#[path = "child_process_shared_vm/input.rs"]
mod input;
#[path = "child_process_shared_vm/polling.rs"]
mod polling;
#[path = "child_process_shared_vm/prototype.rs"]
mod prototype;
#[path = "child_process_shared_vm/register.rs"]
mod register;
#[path = "child_process_shared_vm/stdio.rs"]
mod stdio;
#[path = "child_process_shared_vm/sync_result.rs"]
mod sync_result;
#[path = "child_process_shared_vm/sync_spawn.rs"]
mod sync_spawn;

mod spawn;
use spawn::spawn_child_with_stdio;

pub(crate) use cancel::Cancellation;
pub(crate) use construct::construct_child;
pub(crate) use cwd::validate_cwd;
pub(crate) use exit_status::{prepare_exit, signal_name};
pub(crate) use failure::{
    spawn_failed, spawn_failed_closed, spawn_failed_flush, spawn_failed_run, spawn_succeeded,
    spawn_succeeded_run,
};
pub(crate) use handles::{dispose_child, handle_has_ref, reference_child, reference_handle};
pub(crate) use input::{destroy_input, end_child, end_extra_child, write_child, write_extra_child};
pub(crate) use polling::{has_pending, poll, poll_interval};
pub(crate) use prototype::{prototype_spawn, shell_args_warning};
pub(crate) use register::register_child;
pub(crate) use stdio::{
    flush_stdio, queue_stdio_flush, request_extra_read, request_read, stream_closed,
};
pub(crate) use sync_spawn::spawn_sync;
#[cfg(unix)]
pub(crate) use sync_spawn::sync_kill_signal;

use cwd::{child_cwd, property_cwd};
#[cfg(unix)]
use exit_status::send_exit;
use exit_status::unreaped_exit_status;
use handles::install_process_handle;
#[cfg(not(unix))]
use stdio::spawn_reader;
use sync_spawn::set_command_arg0;

pub(crate) fn module(context: &mut NativeContext<'_>) -> Result<RootId, RootedError> {
    super::child_process_class_shared_vm::module(context)
}

fn spawn_error_code(code: Option<i32>) -> String {
    code.map_or_else(
        || "UNKNOWN".to_owned(),
        |code| super::util_system_error_shared_vm::system_error_name(-f64::from(code)),
    )
}

pub(crate) fn string_array(
    context: &mut NativeContext<'_>,
    array: RootId,
) -> Result<Vec<String>, RootedError> {
    let length = property(context, array, "length")?;
    let length = context
        .rooted_value(length)
        .and_then(|value| value.as_number())
        .unwrap_or_default()
        .max(0.0) as usize;
    (0..length)
        .map(|index| {
            let key = context.string_rooted(&index.to_string());
            let value = context.get_property_rooted(array, key)?;
            super::child_process_options_shared_vm::null_check(
                context,
                value,
                &format!("args[{index}]"),
            )?;
            context.to_string(value)
        })
        .collect()
}

fn property_string(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
) -> Result<Option<String>, RootedError> {
    let value = property(context, object, name)?;
    if is_nullish(context, value) {
        Ok(None)
    } else {
        context.string_text(value)
    }
}

fn property(
    context: &mut NativeContext<'_>,
    object: RootId,
    name: &str,
) -> Result<RootId, RootedError> {
    let key = context.string_rooted(name);
    context.get_property_rooted(object, key)
}

/// The numeric value of the argument at `index`, when it is present and a number.
fn number_arg(context: &NativeContext<'_>, args: &[RootId], index: usize) -> Option<f64> {
    args.get(index)
        .and_then(|root| context.rooted_value(*root))
        .and_then(quench_runtime::Value::as_number)
}

fn is_null_root(context: &NativeContext<'_>, root: RootId) -> bool {
    context
        .rooted_value(root)
        .is_some_and(|value| value.is_null())
}

fn is_undefined_root(context: &NativeContext<'_>, root: RootId) -> bool {
    context
        .rooted_value(root)
        .is_some_and(|value| value.is_undefined())
}

/// The extra input stream of a child at `index`.
#[cfg(unix)]
fn extra_input(
    process: &mut crate::host::node_host::SharedChildProcess,
    index: usize,
) -> Option<&mut crate::modules::child_process_input_shared_vm::Input> {
    process
        .extra_inputs
        .iter_mut()
        .find(|(pipe_index, _)| *pipe_index == index)
        .map(|(_, input)| input)
}

/// The extra output pipe of a child at `index`.
#[cfg(unix)]
fn extra_output(
    process: &mut crate::host::node_host::SharedChildProcess,
    index: usize,
) -> Option<&mut crate::modules::child_process_output_shared_vm::Output> {
    process
        .extra_outputs
        .iter_mut()
        .find(|(pipe_index, _)| *pipe_index == index)
        .map(|(_, output)| output)
}
