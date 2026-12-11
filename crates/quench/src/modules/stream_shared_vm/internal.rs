//! Node's `internal/streams/*` modules, as the exports those modules have. Each is built once
//! and kept in the builtin cache.

use quench_runtime::{RootId, RootedError};

use crate::host::shared_vm::{MarkedOperation, marked_operation};
use crate::modules::js::{Context, Outcome, node_state};

use super::{module, utils};

/// A member of an internal module: its key, the operation behind it, and the function name.
type Member = (&'static str, MarkedOperation, &'static str);

/// An internal module's export object, made once and kept in the builtin cache.
pub(super) fn internal_module(c: &mut Context<'_>, relative: &str) -> Outcome {
    let key = format!("\0stream:{relative}");
    let shared = node_state(c);
    if let Some(module) = shared.borrow().apis.builtin_cache.get(&key).copied() {
        return Ok(module);
    }
    let stream = module(c)?;
    let module = c.object_rooted()?;
    let members: &[Member] = match relative {
        "internal/streams/legacy" => &legacy_members(),
        "internal/streams/state" => &state_members(),
        "internal/streams/destroy" => &destroy_members(),
        "internal/streams/pipeline" => &pipeline_members(),
        "internal/streams/add-abort-signal" => &add_abort_signal_members(),
        _ => &[],
    };
    for &(name, operation, function_name) in members {
        let function = c.host_function_named(operation.id(), function_name)?;
        let key = c.string_rooted(name);
        c.define_data_property_rooted(module, key, function, true, true, true)?;
    }
    define_extras(c, relative, module, stream)?;
    let retained = c.retain(module)?;
    shared.borrow_mut().apis.builtin_cache.insert(key, retained);
    Ok(module)
}

/// What `internal/streams/legacy` and `internal/streams/utils` export beyond their members.
fn define_extras(
    c: &mut Context<'_>,
    relative: &str,
    module: RootId,
    stream: RootId,
) -> Result<(), RootedError> {
    if relative == "internal/streams/legacy" {
        let key = c.string_rooted("Stream");
        c.define_data_property_rooted(module, key, stream, true, true, true)?;
    }
    if relative == "internal/streams/utils" {
        utils::define_utils_exports(c, module)?;
    }
    Ok(())
}

fn legacy_members() -> [Member; 1] {
    [(
        "prependListener",
        marked_operation!("streamPrependListener"),
        "prependListener",
    )]
}

fn state_members() -> [Member; 3] {
    [
        (
            "getHighWaterMark",
            marked_operation!("streamGetHighWaterMark"),
            "getHighWaterMark",
        ),
        (
            "getDefaultHighWaterMark",
            marked_operation!("streamGetDefaultHighWaterMark"),
            "getDefaultHighWaterMark",
        ),
        (
            "setDefaultHighWaterMark",
            marked_operation!("streamSetDefaultHighWaterMark"),
            "setDefaultHighWaterMark",
        ),
    ]
}

fn destroy_members() -> [Member; 5] {
    [
        (
            "construct",
            marked_operation!("streamConstructImpl"),
            "construct",
        ),
        (
            "destroyer",
            marked_operation!("streamDestroyer"),
            "destroyer",
        ),
        ("destroy", marked_operation!("streamDestroy"), "destroy"),
        (
            "undestroy",
            marked_operation!("streamUndestroy"),
            "undestroy",
        ),
        (
            "errorOrDestroy",
            marked_operation!("streamErrorOrDestroy"),
            "errorOrDestroy",
        ),
    ]
}

fn pipeline_members() -> [Member; 2] {
    [
        (
            "pipelineImpl",
            marked_operation!("streamPipelineImpl"),
            "pipelineImpl",
        ),
        ("pipeline", marked_operation!("streamPipeline"), "pipeline"),
    ]
}

fn add_abort_signal_members() -> [Member; 2] {
    [
        (
            "addAbortSignal",
            marked_operation!("streamAddAbortSignal"),
            "addAbortSignal",
        ),
        (
            "addAbortSignalNoValidate",
            marked_operation!("streamAddAbortSignalNoValidate"),
            "",
        ),
    ]
}
