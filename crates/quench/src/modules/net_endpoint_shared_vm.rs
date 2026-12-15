//! Net endpoint overloads select TCP ports or local paths before OS effects.
use crate::modules::event_target_shared_vm::{Attrs, DataValue, Key, Member, install_members};
use crate::modules::js::{FOURTH_ARGUMENT, THIRD_ARGUMENT, get};
use crate::modules::node_errors_shared_vm::{Plain, throw_plain_coded};
use quench_runtime::{NativeContext, RootId, RootedError};

pub(crate) fn normalize(
    context: &mut NativeContext<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let undefined = context.undefined();
    let first = args.first().copied().unwrap_or(undefined);
    let second = args.get(1).copied().unwrap_or(undefined);
    let third = args.get(THIRD_ARGUMENT).copied().unwrap_or(undefined);
    let operation = if args
        .get(FOURTH_ARGUMENT)
        .copied()
        .and_then(|root| context.rooted_value(root))
        .and_then(|value| value.as_bool())
        == Some(true)
    {
        Operation::Connect
    } else {
        Operation::Listen
    };
    let mut selection = choose_endpoint(context, [first, second, third], operation)?;
    resolve_selection(context, first, operation, &mut selection)?;
    plan_object(context, &selection)
}

fn choose_endpoint(
    context: &mut NativeContext<'_>,
    [first, second, third]: [RootId; 3],
    operation: Operation,
) -> Result<Selection, RootedError> {
    if operation.connects() && is_undefined(context, first) {
        return Err(super::net_options_shared_vm::missing_endpoint(context)?);
    }
    let undefined = context.undefined();
    let mut selection = Selection {
        address: first,
        host: second,
        callback: third,
        options: undefined,
        explicit_path: false,
        explicit_port: false,
    };
    if context.is_callable_rooted(second)? {
        selection.callback = second;
        selection.host = undefined;
    }
    if context.is_object_rooted(first)? {
        select_from_options(context, first, operation, &mut selection)?;
    }
    Ok(selection)
}

fn resolve_selection(
    context: &mut NativeContext<'_>,
    first: RootId,
    operation: Operation,
    selection: &mut Selection,
) -> Result<(), RootedError> {
    let original_address = selection.address;
    let empty_port = resolve_numeric_address(context, selection)?;
    if operation.connects() && context.string_text(selection.address)?.is_none() {
        selection.host = super::net_options_shared_vm::validate_host(context, selection.host)?;
    }
    if empty_port {
        return Err(port_error(context, original_address, operation)?);
    }
    if context.string_text(selection.address)?.is_none() {
        check_port_address(context, selection, first, operation, original_address)?;
    }
    if operation.connects() && context.string_text(selection.address)?.is_none() {
        super::net_options_shared_vm::validate_lookup(context, selection.options, selection.host)?;
    }
    Ok(())
}

/// Whether an endpoint is dialled (`connect`) or bound (`listen`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    Listen,
    Connect,
}

impl Operation {
    fn connects(self) -> bool {
        matches!(self, Self::Connect)
    }
}

/// The endpoint choice that `normalize` threads through its phases.
struct Selection {
    address: RootId,
    host: RootId,
    callback: RootId,
    options: RootId,
    explicit_path: bool,
    explicit_port: bool,
}

fn is_undefined(context: &NativeContext<'_>, root: RootId) -> bool {
    context
        .rooted_value(root)
        .is_some_and(|value| value.is_undefined())
}

fn is_nullish(context: &NativeContext<'_>, root: RootId) -> bool {
    context
        .rooted_value(root)
        .is_some_and(|value| value.is_undefined() || value.is_null())
}

fn select_from_options(
    context: &mut NativeContext<'_>,
    options: RootId,
    operation: Operation,
    selection: &mut Selection,
) -> Result<(), RootedError> {
    selection.options = options;
    selection.host = get(context, options, "host")?;
    if operation.connects() && is_undefined(context, selection.host) {
        selection.host = get(context, options, "hostname")?;
    }
    let port = get(context, options, "port")?;
    let path = get(context, options, "path")?;
    if operation.connects() && is_undefined(context, port) && is_nullish(context, path) {
        return Err(super::net_options_shared_vm::missing_endpoint(context)?);
    }
    let port_key = context.string_rooted("port");
    let has_port = context.has_property_rooted(options, port_key)?;
    if port_is_direct(context, port, has_port, operation)? {
        selection.address = port;
        selection.explicit_port = true;
    } else if context.truthy_rooted(path)? {
        select_path(context, options, path, operation, selection)?;
    } else if !operation.connects() && !has_port {
        return Err(invalid_options(context, options)?);
    } else {
        selection.address = port;
        selection.explicit_port = true;
    }
    Ok(())
}

/// A port given as a scalar (or an explicit undefined/null port key) is the endpoint when listening.
fn port_is_direct(
    context: &mut NativeContext<'_>,
    port: RootId,
    has_port: bool,
    operation: Operation,
) -> Result<bool, RootedError> {
    let port_present = context
        .rooted_value(port)
        .is_some_and(|value| !value.is_undefined());
    let port_is_scalar = context.string_text(port)?.is_some()
        || context
            .rooted_value(port)
            .is_some_and(|value| value.as_number().is_some() || value.is_null());
    Ok(!operation.connects() && (port_is_scalar || has_port && !port_present))
}

fn select_path(
    context: &mut NativeContext<'_>,
    options: RootId,
    path: RootId,
    operation: Operation,
    selection: &mut Selection,
) -> Result<(), RootedError> {
    if context.string_text(path)?.is_none() {
        if !operation.connects() {
            return Err(invalid_options(context, options)?);
        }
        return Err(super::util_shared_vm::argument_type_error(
            context,
            path,
            "options.path",
            "string",
        )?);
    }
    selection.address = path;
    selection.explicit_path = true;
    if !operation.connects() {
        let zero = context.number(0.0);
        let numeric = context.subtract_rooted(path, zero)?;
        if context
            .rooted_value(numeric)
            .and_then(|value| value.as_number())
            .is_some_and(|number| number >= 0.0)
        {
            return Err(invalid_options(context, options)?);
        }
    }
    Ok(())
}

/// Number(string) >= 0 is Node's numeric-string/pipe-name distinction. Returns
/// whether the numeric port came from an empty string.
fn resolve_numeric_address(
    context: &mut NativeContext<'_>,
    selection: &mut Selection,
) -> Result<bool, RootedError> {
    if selection.explicit_path {
        return Ok(false);
    }
    let Some(text) = context.string_text(selection.address)? else {
        return Ok(false);
    };
    let zero = context.number(0.0);
    let numeric = context.subtract_rooted(selection.address, zero)?;
    let value = context
        .rooted_value(numeric)
        .and_then(|value| value.as_number())
        .unwrap_or(f64::NAN);
    if selection.explicit_port || value >= 0.0 {
        selection.address = numeric;
        return Ok(text.trim().is_empty());
    }
    Ok(false)
}

fn check_port_address(
    context: &mut NativeContext<'_>,
    selection: &mut Selection,
    first: RootId,
    operation: Operation,
    original_address: RootId,
) -> Result<(), RootedError> {
    let value = context
        .rooted_value(selection.address)
        .and_then(|value| value.as_number());
    match value {
        Some(value) => {
            if !value.is_finite()
                || value.fract() != 0.0
                || !(0.0..=f64::from(u16::MAX)).contains(&value)
            {
                return Err(port_error(context, original_address, operation)?);
            }
        }
        // An explicitly supplied non-null path can select TCP port zero.
        None if operation.connects() && is_undefined(context, selection.address) => {
            selection.address = context.number(0.0);
        }
        None if !operation.connects() && is_nullish(context, selection.address) => {
            selection.address = context.number(0.0);
        }
        None if !operation.connects() => return Err(invalid_options(context, first)?),
        None => {
            return Err(super::util_shared_vm::argument_type_error_with_expected(
                context,
                selection.address,
                "options.port",
                "one of type number or string",
            )?);
        }
    }
    Ok(())
}

fn plan_object(
    context: &mut NativeContext<'_>,
    selection: &Selection,
) -> Result<RootId, RootedError> {
    let plan = context.null_object_rooted()?;
    for (name, value) in [
        ("address", selection.address),
        ("host", selection.host),
        ("callback", selection.callback),
        ("options", selection.options),
    ] {
        let key = context.string_rooted(name);
        install_members(
            context,
            plan,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[value],
        )?;
    }
    Ok(plan)
}
fn port_error(
    context: &mut NativeContext<'_>,
    value: RootId,
    operation: Operation,
) -> Result<RootedError, RootedError> {
    let detail = super::util_shared_vm::argument_type_description(context, value)?;
    let name = if operation.connects() { "Port" } else { "options.port" };
    let limit = u32::from(u16::MAX) + 1;
    Ok(throw_plain_coded(
        context,
        Plain::RangeError,
        crate::modules::codes::SOCKET_BAD_PORT,
        &format!("{name} should be >= 0 and < {limit}. Received {detail}."),
    ))
}
fn invalid_options(
    context: &mut NativeContext<'_>,
    options: RootId,
) -> Result<RootedError, RootedError> {
    let mut missing = false;
    if context.is_object_rooted(options)? {
        let port = context.string_rooted("port");
        let path = context.string_rooted("path");
        missing = !context.has_property_rooted(options, port)?
            && !context.has_property_rooted(options, path)?;
    }
    let options = if context
        .rooted_value(options)
        .is_some_and(|value| value.as_bool().is_some())
    {
        let normalized = context.object_rooted()?;
        let key = context.string_rooted("port");
        install_members(
            context,
            normalized,
            &[Member::Data(Key::Rooted(key), DataValue::Capture(0))],
            Attrs::ENUMERABLE,
            &[options],
        )?;
        normalized
    } else {
        options
    };
    let inspect = super::util_shared_vm::internal_inspect(context)?;
    let undefined = context.undefined();
    let detail = context.call_rooted(inspect, undefined, &[options])?;
    let detail = context.to_string(detail)?;
    let condition = if missing {
        "must have the property \"port\" or \"path\""
    } else {
        "is invalid"
    };
    Ok(throw_plain_coded(
        context,
        Plain::TypeError,
        crate::modules::codes::INVALID_ARG_VALUE,
        &format!("The argument 'options' {condition}. Received {detail}"),
    ))
}
