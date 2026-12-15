//! The disposable an abort listener registration returns, and its `[Symbol.dispose]` method.

use crate::host::shared_vm::marked_operation;
use crate::modules::event_target_shared_vm::{
    Attrs, FunctionName, Key, Member, Method, MethodData, install_members,
};
use crate::modules::js::{Context, arg};
use quench_runtime::{RootId, RootedError};

/// `(dispose, key) => ({ __proto__: null, [key]() { dispose(); } })`: the disposable an
/// abort listener registration returns.
pub(crate) fn disposable_factory(
    context: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let (dispose, key) = (arg(context, args, 0), arg(context, args, 1));
    let disposable = context.null_object_rooted()?;
    let method = Member::Method(
        Method::keyed(
            Key::Rooted(key),
            marked_operation!("disposableDispose"),
            MethodData::Capture(0),
        )
        .with_function_name(FunctionName::Exact("[Symbol.dispose]")),
    );
    install_members(
        context,
        disposable,
        &[method],
        Attrs::ENUMERABLE,
        &[dispose],
    )?;
    Ok(disposable)
}

/// The disposable's method: calls its `dispose`.
pub(crate) fn disposable_dispose(
    context: &mut Context<'_>,
    _: RootId,
    _: &[RootId],
) -> Result<RootId, RootedError> {
    let dispose = context.host_function_data()?;
    let undefined = context.undefined();
    context.call_rooted(dispose, undefined, &[])?;
    Ok(context.undefined())
}
