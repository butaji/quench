//! `util.promisify`: the promisified function, its settle callback and the close and disposal promises.

use super::*;

/// `util.promisify(original)`.
pub(crate) fn promisify(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let original = arg(c, args, 0);
    validate_function(c, original, "original")?;
    let custom_key = inspect::primordial(c, "promisifyCustom")?;
    let custom = c.get_property_rooted(original, custom_key)?;
    if type_of(c, custom) != ValueType::Undefined {
        validate_function(c, custom, "util.promisify.custom")?;
        let descriptor = custom_descriptor(c, custom)?;
        c.define_property_descriptor_rooted(custom, custom_key, descriptor)?;
        return Ok(custom);
    }
    let names_key = inspect::primordial(c, "promisifyArgs")?;
    let names = c.get_property_rooted(original, names_key)?;
    let data = c.array_rooted(&[original, names])?;
    let promisified = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("utilPromisified"),
        "fn",
        data,
    )?;
    let prototype = c.prototype_rooted(original)?;
    c.set_prototype_rooted(promisified, prototype)?;
    let descriptor = custom_descriptor(c, promisified)?;
    c.define_property_descriptor_rooted(promisified, custom_key, descriptor)?;
    let null = c.null();
    for key in c.own_keys_rooted(original)? {
        let descriptor = c.own_property_descriptor_rooted(original, key)?;
        c.set_prototype_rooted(descriptor, null)?;
        c.define_property_descriptor_rooted(promisified, key, descriptor)?;
    }
    Ok(promisified)
}

fn custom_descriptor(c: &mut Context<'_>, value: RootId) -> Result<RootId, RootedError> {
    let descriptor = c.null_object_rooted()?;
    define(c, descriptor, "value", value)?;
    let no = c.boolean(false);
    let yes = c.boolean(true);
    define(c, descriptor, "enumerable", no)?;
    define(c, descriptor, "writable", no)?;
    define(c, descriptor, "configurable", yes)?;
    Ok(descriptor)
}

/// The promisified function: calls the original with a settling callback appended.
pub(crate) fn promisified(
    c: &mut Context<'_>,
    this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let original = get(c, data, "0")?;
    let names = get(c, data, "1")?;
    let promise = c.pending_promise_rooted()?;
    let settle_data = c.array_rooted(&[promise, names])?;
    let settle = c.host_function_with_data(
        crate::host::shared_vm::operation!("utilPromisifySettle"),
        settle_data,
    )?;
    let mut arguments = args.to_vec();
    arguments.push(settle);
    if let Err(error) = c.call_rooted(original, this, &arguments) {
        let Some(exception) = error.exception else {
            return Err(error);
        };
        c.reject_promise_rooted(promise, exception)?;
    }
    Ok(promise)
}

/// The promisified callback `(err, ...values)`.
pub(crate) fn promisify_settle(
    c: &mut Context<'_>,
    _: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let data = c.host_function_data()?;
    let promise = get(c, data, "0")?;
    let names = get(c, data, "1")?;
    let error = arg(c, args, 0);
    if c.truthy_rooted(error)? {
        c.reject_promise_rooted(promise, error)?;
        return Ok(c.undefined());
    }
    let values = args.get(1..).unwrap_or_default();
    let value = if type_of(c, names) != ValueType::Undefined && values.len() > 1 {
        let object = c.object_rooted()?;
        let names = c.array_like_values_rooted(names)?;
        for (index, name) in names.into_iter().enumerate() {
            let value = values.get(index).copied().unwrap_or_else(|| c.undefined());
            c.set_property_rooted(object, name, value, object)?;
        }
        object
    } else {
        arg(c, values, 0)
    };
    c.resolve_promise_rooted(promise, value)?;
    Ok(c.undefined())
}

/// `promisify(target.close).call(target)`: the promise `close`'s callback settles, which
/// a resource's `[Symbol.asyncDispose]()` awaits.
pub(crate) fn close_promise(c: &mut Context<'_>, target: RootId) -> Result<RootId, RootedError> {
    let promise = c.pending_promise_rooted()?;
    let undefined = c.undefined();
    let data = c.array_rooted(&[promise, undefined])?;
    let settle = c.host_function_with_data(
        crate::host::shared_vm::operation!("utilPromisifySettle"),
        data,
    )?;
    let close = get(c, target, "close")?;
    if let Err(error) = c.call_rooted(close, target, &[settle]) {
        let Some(exception) = error.exception else {
            return Err(error);
        };
        c.reject_promise_rooted(promise, exception)?;
    }
    Ok(promise)
}

/// The `[Symbol.asyncDispose]()` of a resource already released: a promise of undefined.
pub(crate) fn disposed_promise(c: &mut Context<'_>) -> Result<RootId, RootedError> {
    let promise = c.pending_promise_rooted()?;
    let undefined = c.undefined();
    c.resolve_promise_rooted(promise, undefined)?;
    Ok(promise)
}
