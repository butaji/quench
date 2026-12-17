//! Node's `internal/streams/*` modules, as the exports those modules have. Each is built once
//! and kept in the builtin cache.

use quench_runtime::{RootId, RootedError};

use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{
    install_members, plain_method, Attrs, DataValue, FunctionName, Key as MemberKey, Member,
};
use crate::modules::js::{memo, Context, Outcome};

use super::{module, utils};

/// An internal module's export object, made once and kept in the builtin cache.
pub(super) fn internal_module(c: &mut Context<'_>, relative: &str) -> Outcome {
    memo(c, &format!("\0stream:{relative}"), |c| {
        build_internal_module(c, relative)
    })
}

fn build_internal_module(c: &mut Context<'_>, relative: &str) -> Outcome {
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

const LEGACY_MEMBERS: [Member; 1] = [plain_method(
    "prependListener",
    marked_operation!("streamPrependListener"),
    FunctionName::Exact("prependListener"),
)];

const STATE_MEMBERS: [Member; 3] = [
    plain_method(
        "getHighWaterMark",
        marked_operation!("streamGetHighWaterMark"),
        FunctionName::Exact("getHighWaterMark"),
    ),
    plain_method(
        "getDefaultHighWaterMark",
        marked_operation!("streamGetDefaultHighWaterMark"),
        FunctionName::Exact("getDefaultHighWaterMark"),
    ),
    plain_method(
        "setDefaultHighWaterMark",
        marked_operation!("streamSetDefaultHighWaterMark"),
        FunctionName::Exact("setDefaultHighWaterMark"),
    ),
];

const DESTROY_MEMBERS: [Member; 5] = [
    plain_method(
        "construct",
        marked_operation!("streamConstructImpl"),
        FunctionName::Exact("construct"),
    ),
    plain_method(
        "destroyer",
        marked_operation!("streamDestroyer"),
        FunctionName::Exact("destroyer"),
    ),
    plain_method(
        "destroy",
        marked_operation!("streamDestroy"),
        FunctionName::Exact("destroy"),
    ),
    plain_method(
        "undestroy",
        marked_operation!("streamUndestroy"),
        FunctionName::Exact("undestroy"),
    ),
    plain_method(
        "errorOrDestroy",
        marked_operation!("streamErrorOrDestroy"),
        FunctionName::Exact("errorOrDestroy"),
    ),
];

const PIPELINE_MEMBERS: [Member; 2] = [
    plain_method(
        "pipelineImpl",
        marked_operation!("streamPipelineImpl"),
        FunctionName::Exact("pipelineImpl"),
    ),
    plain_method(
        "pipeline",
        marked_operation!("streamPipeline"),
        FunctionName::Exact("pipeline"),
    ),
];

const ADD_ABORT_SIGNAL_MEMBERS: [Member; 2] = [
    plain_method(
        "addAbortSignal",
        marked_operation!("streamAddAbortSignal"),
        FunctionName::Exact("addAbortSignal"),
    ),
    plain_method(
        "addAbortSignalNoValidate",
        marked_operation!("streamAddAbortSignalNoValidate"),
        FunctionName::Empty,
    ),
];
