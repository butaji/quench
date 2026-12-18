use crate::modules::node_errors_shared_vm::ensure;
use crate::modules::node_errors_shared_vm::{ErrorClass, throw_plain_coded};
use quench_runtime::{NativeContext, RootId, RootedError};

pub(crate) fn structured_clone(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let Some(value) = args.first().copied() else {
        return Err(throw_plain_coded(
            context,
            ErrorClass::TypeError,
            crate::modules::codes::MISSING_ARGS,
            "The \"The value argument must be specified\" argument must be specified",
        ));
    };
    reject_file_backed_blob(context, value)?;
    let global = context.global_root()?;
    let value = native_env_snapshot(context, global, value)?;
    let options = args.get(1).copied().filter(|root| {
        context
            .rooted_value(*root)
            .is_some_and(|value| !value.is_undefined())
    });
    let transfers = match options {
        Some(options) => serialize_options_transfer(context, options)?,
        None => Vec::new(),
    };
    if transfers.is_empty() {
        if let Some(clone) = special_clone(context, global, value)? {
            return Ok(clone);
        }
    }
    context
        .structured_clone_with_transfers_rooted(value, &transfers)
        .map_err(|error| as_dom_exception(context, error))
}

/// Clones the values that travel by their own module's operation rather than structured clone.
fn special_clone(
    context: &mut NativeContext<'_>,
    global: RootId,
    value: RootId,
) -> Result<Option<RootId>, RootedError> {
    // A KeyObject or CryptoKey travels by the crypto module's own operation, which an image
    // links with the module that makes keys.
    #[cfg(quench_openssl_provider)]
    if let Some(cloned) = crypto_key_clone(context, value)? {
        return Ok(Some(cloned));
    }
    if let Some(clone) = clone_dom_exception(context, global, value)? {
        return Ok(Some(clone));
    }
    super::blob_shared_vm::clone(context, value)
}

fn reject_file_backed_blob(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<(), RootedError> {
    let is_file_backed_blob = if context.is_object_rooted(value)? {
        let file_blob_marker = context.string_rooted("\0quench:file-backed:clone-unsupported");
        let marker = context.get_property_rooted(value, file_blob_marker)?;
        context.truthy_rooted(marker)?
    } else {
        false
    };
    if !is_file_backed_blob {
        return Ok(());
    }
    Err(throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_STATE,
        "Invalid state: File-backed Blobs are not cloneable",
    ))
}

/// The public process.env surface uses a Proxy to match Node's assignment
/// coercion and deprecation behavior. Node's native environment object is
/// structured-cloneable, so turn that one proxy into an ordinary own-data
/// object before handing it to the VM serializer.
fn native_env_snapshot(
    context: &mut NativeContext<'_>,
    global: RootId,
    value: RootId,
) -> Result<RootId, RootedError> {
    let process_key = context.string_rooted("process");
    let process = context.get_property_rooted(global, process_key)?;
    let env_key = context.string_rooted("env");
    let process_env = context.get_property_rooted(process, env_key)?;
    if !context.strict_equal_rooted(value, process_env)? {
        return Ok(value);
    }
    let clone = context.object_rooted()?;
    for key in context.own_keys_rooted(value)? {
        let item = context.get_property_rooted(value, key)?;
        context.set_property_rooted(clone, key, item, clone)?;
    }
    Ok(clone)
}

#[cfg(quench_openssl_provider)]
fn crypto_key_clone(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<Option<RootId>, RootedError> {
    if !context.is_object_rooted(value)? {
        return Ok(None);
    }
    let keys = const { crate::host::shared_vm::static_operation("cryptoStructuredClone") };
    let Some(cloned) = crate::host::shared_vm::call_linked(context, keys, &[value])? else {
        return Ok(None);
    };
    let defined = !context
        .rooted_value(cloned)
        .is_some_and(|cloned| cloned.is_undefined());
    Ok(defined.then_some(cloned))
}

/// What the Web IDL conversion of `StructuredSerializeOptions` reports, by failure.
const OPTIONS_PREFIX: &str = "Failed to execute 'structuredClone'";
const NOT_DICTIONARY: &str = "Options cannot be converted to a dictionary";
const NOT_SEQUENCE: &str = "transfer in Options can not be converted to sequence.";
/// Node's object converter reports a non-object element without the prefix.
const NOT_OBJECT: &str = "Value is not an object";

fn conversion_error(context: &mut NativeContext<'_>, message: &str) -> RootedError {
    let message = if message == NOT_OBJECT {
        message.to_owned()
    } else {
        format!("{OPTIONS_PREFIX}: {message}")
    };
    throw_plain_coded(
        context,
        ErrorClass::TypeError,
        crate::modules::codes::INVALID_ARG_TYPE,
        &message,
    )
}

/// `webidl.converters.StructuredSerializeOptions(options).transfer`: the transfer list as
/// a `sequence<object>`.
fn serialize_options_transfer(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<Vec<RootId>, RootedError> {
    if context
        .rooted_value(options)
        .is_some_and(|value| value.is_null())
    {
        return Ok(Vec::new());
    }
    ensure(!(!context.is_object_rooted(options)? && !context.is_callable_rooted(options)?),
        || conversion_error(context, NOT_DICTIONARY),
    )?;
    let transfer = context.get_named_property_rooted(options, quench_runtime::static_name!("transfer"))?;
    if context
        .rooted_value(transfer)
        .is_some_and(|value| value.is_undefined())
    {
        return Ok(Vec::new());
    }
    ensure(context.is_object_rooted(transfer)?, || {
        conversion_error(context, NOT_SEQUENCE)
    })?;
    transfer_objects(context, transfer)
}

/// Iterates a transfer sequence, requiring every element to be an object or callable.
fn transfer_objects(
    context: &mut NativeContext<'_>,
    transfer: RootId,
) -> Result<Vec<RootId>, RootedError> {
    let iterator = match context.iterator_rooted(transfer) {
        Ok(iterator) => iterator,
        Err(RootedError {
            exception: Some(_), ..
        }) => return Err(conversion_error(context, NOT_SEQUENCE)),
        Err(error) => return Err(error),
    };
    let mut transfers = Vec::new();
    while let Some(item) = context.iterator_step_rooted(&iterator)? {
        ensure(!(!context.is_object_rooted(item)? && !context.is_callable_rooted(item)?),
            || conversion_error(context, NOT_OBJECT),
        )?;
        transfers.push(item);
    }
    Ok(transfers)
}

fn clone_dom_exception(
    context: &mut NativeContext<'_>,
    global: RootId,
    value: RootId,
) -> Result<Option<RootId>, RootedError> {
    if !context.is_object_rooted(value)? {
        return Ok(None);
    }
    let key = context.string_rooted("DOMException");
    let constructor = context.get_property_rooted(global, key)?;
    if !context.is_callable_rooted(constructor)?
        || !context.instance_of_rooted(value, constructor)?
    {
        return Ok(None);
    }

    let message_key = context.string_rooted("message");
    let message = context.get_property_rooted(value, message_key)?;
    let name_key = context.string_rooted("name");
    let name = context.get_property_rooted(value, name_key)?;
    let clone = context.construct_rooted(constructor, constructor, &[message, name])?;

    // The VM's generic Error clone path does not retain the DOMException
    // subclass or its captured stack. The DOMException constructor preserves
    // name/message/code; copy the original stack so repeated clones are stable.
    let stack_key = context.string_rooted("stack");
    let stack = context.get_property_rooted(value, stack_key)?;
    if context.string_text(stack)?.is_some()
        && !context.set_property_rooted(clone, stack_key, stack, clone)?
    {
        return Err(RootedError::host("cannot preserve DOMException stack"));
    }
    Ok(Some(clone))
}

/// A `DataCloneError` DOMException, as Node's serializer throws.
pub(crate) fn data_clone_exception(context: &mut NativeContext<'_>, message: &str) -> RootedError {
    let built = context.with_startup_intrinsics(|context| {
        let global = context.global_root()?;
        let key = context.string_rooted("DOMException");
        let constructor = context.get_property_rooted(global, key)?;
        let message = context.string_rooted(message);
        let name = context.string_rooted("DataCloneError");
        context.construct_rooted(constructor, constructor, &[message, name])
    });
    match built {
        Ok(error) => context.throw(error),
        Err(error) => error,
    }
}

/// Report the runtime's structured-serialization failures as Node's DOMException.
pub(crate) fn as_dom_exception(context: &mut NativeContext<'_>, error: RootedError) -> RootedError {
    let Some(message) = error.error.data_clone_failure_message().map(str::to_owned) else {
        return error;
    };
    if let Some(exception) = error.exception {
        context.release_root(exception);
    }
    data_clone_exception(context, &message)
}

/// Node's host marker is not a property and does not keep its object alive.
pub(crate) fn mark_as_uncloneable(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(value) = args.first().copied() {
        validate_marker_target(context, value)?;
        context.mark_uncloneable_rooted(value)?;
    }
    Ok(context.undefined())
}

pub(crate) fn mark_as_untransferable(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    if let Some(value) = args.first().copied() {
        validate_marker_target(context, value)?;
        context.mark_untransferable_rooted(value)?;
    }
    Ok(context.undefined())
}

pub(crate) fn is_marked_as_untransferable(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let value = args.first().copied().unwrap_or_else(|| context.undefined());
    let marked = context.is_marked_untransferable_rooted(value)?;
    Ok(context.boolean(marked))
}

fn validate_marker_target(
    context: &mut NativeContext<'_>,
    value: RootId,
) -> Result<(), RootedError> {
    if context.has_builtin_brand_rooted(value, quench_runtime::BuiltinBrand::Proxy)? {
        let error = context.type_error_rooted("Cannot pass private property name to proxy trap")?;
        return Err(context.throw(error));
    }
    Ok(())
}
