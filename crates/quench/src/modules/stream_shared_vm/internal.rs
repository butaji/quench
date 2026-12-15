//! Node's `internal/streams/*` modules, as the exports those modules have. Each is built once
//! and kept in the builtin cache.

use quench_runtime::{RootId, RootedError};

use crate::host::shared_vm::{marked_operation, MarkedOperation};
use crate::modules::event_target_shared_vm::{
    install_members, Attrs, DataValue, FunctionName, Key as MemberKey, Member, Method, MethodData,
};
use crate::modules::js::{node_state, Context, Outcome};

use super::{module, utils};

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
        "internal/streams/legacy" => &LEGACY_MEMBERS,
        "internal/streams/state" => &STATE_MEMBERS,
        "internal/streams/destroy" => &DESTROY_MEMBERS,
        "internal/streams/pipeline" => &PIPELINE_MEMBERS,
        "internal/streams/add-abort-signal" => &ADD_ABORT_SIGNAL_MEMBERS,
        _ => &[],
    };
    install_members(c, module, members, Attrs::ENUMERABLE, &[])?;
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
        let members = [Member::Data(
            MemberKey::Name("Stream"),
            DataValue::Capture(0),
        )];
        install_members(c, module, &members, Attrs::ENUMERABLE, &[stream])?;
    }
    if relative == "internal/streams/utils" {
        utils::define_utils_exports(c, module)?;
    }
    Ok(())
}

/// An export function named `function_name`, reached under `name`.
const fn export(name: &'static str, op: MarkedOperation, function_name: FunctionName) -> Member {
    Member::Method(
        Method::keyed(MemberKey::Name(name), op, MethodData::Plain)
            .with_function_name(function_name),
    )
}

const LEGACY_MEMBERS: [Member; 1] = [export(
    "prependListener",
    marked_operation!("streamPrependListener"),
    FunctionName::Exact("prependListener"),
)];

const STATE_MEMBERS: [Member; 3] = [
    export(
        "getHighWaterMark",
        marked_operation!("streamGetHighWaterMark"),
        FunctionName::Exact("getHighWaterMark"),
    ),
    export(
        "getDefaultHighWaterMark",
        marked_operation!("streamGetDefaultHighWaterMark"),
        FunctionName::Exact("getDefaultHighWaterMark"),
    ),
    export(
        "setDefaultHighWaterMark",
        marked_operation!("streamSetDefaultHighWaterMark"),
        FunctionName::Exact("setDefaultHighWaterMark"),
    ),
];

const DESTROY_MEMBERS: [Member; 5] = [
    export(
        "construct",
        marked_operation!("streamConstructImpl"),
        FunctionName::Exact("construct"),
    ),
    export(
        "destroyer",
        marked_operation!("streamDestroyer"),
        FunctionName::Exact("destroyer"),
    ),
    export(
        "destroy",
        marked_operation!("streamDestroy"),
        FunctionName::Exact("destroy"),
    ),
    export(
        "undestroy",
        marked_operation!("streamUndestroy"),
        FunctionName::Exact("undestroy"),
    ),
    export(
        "errorOrDestroy",
        marked_operation!("streamErrorOrDestroy"),
        FunctionName::Exact("errorOrDestroy"),
    ),
];

const PIPELINE_MEMBERS: [Member; 2] = [
    export(
        "pipelineImpl",
        marked_operation!("streamPipelineImpl"),
        FunctionName::Exact("pipelineImpl"),
    ),
    export(
        "pipeline",
        marked_operation!("streamPipeline"),
        FunctionName::Exact("pipeline"),
    ),
];

const ADD_ABORT_SIGNAL_MEMBERS: [Member; 2] = [
    export(
        "addAbortSignal",
        marked_operation!("streamAddAbortSignal"),
        FunctionName::Exact("addAbortSignal"),
    ),
    export(
        "addAbortSignalNoValidate",
        marked_operation!("streamAddAbortSignalNoValidate"),
        FunctionName::Empty,
    ),
];
