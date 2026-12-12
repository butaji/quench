//! The Node host's JS-binding vocabulary: the one spelling of the reads, writes, definitions,
//! argument reads, predicates and host closures every binding module composes. A module
//! imports these words; it never re-states them.

use quench_runtime::{HostFunctionId, RootId, RootedError, ValueType};

pub(crate) use quench_runtime::NativeContext as Context;

use crate::host::{NodeHost, SharedNodeState};
use std::{cell::RefCell, rc::Rc};

/// A binding step that yields a value.
pub(crate) type Outcome = Result<RootId, RootedError>;
/// A binding step run for its effect.
pub(crate) type Done = Result<(), RootedError>;

/// A context running inside the Node host: a binding's or a collection hook's.
pub(crate) trait InNodeHost {
    fn node_host(&mut self) -> &mut NodeHost;
}

impl InNodeHost for Context<'_> {
    #[inline]
    fn node_host(&mut self) -> &mut NodeHost {
        self.host_as::<NodeHost>()
    }
}

impl InNodeHost for quench_runtime::CollectionContext<'_> {
    #[inline]
    fn node_host(&mut self) -> &mut NodeHost {
        self.host_as::<NodeHost>()
    }
}

/// The Node host a binding runs in.
#[inline]
pub(crate) fn node_host(c: &mut impl InNodeHost) -> &mut NodeHost {
    c.node_host()
}

/// The Node host's shared state: the loop, handles and process facts every binding reads.
#[inline]
pub(crate) fn node_state(c: &mut impl InNodeHost) -> Rc<RefCell<SharedNodeState>> {
    c.node_host().shared_state()
}

/// The third, fourth and fifth positional arguments of a call.
pub(crate) const THIRD_ARGUMENT: usize = 2;
pub(crate) const FOURTH_ARGUMENT: usize = 3;
pub(crate) const FIFTH_ARGUMENT: usize = 4;
pub(crate) const SIXTH_ARGUMENT: usize = 5;
pub(crate) const SEVENTH_ARGUMENT: usize = 6;
pub(crate) const EIGHTH_ARGUMENT: usize = 7;
pub(crate) const NINTH_ARGUMENT: usize = 8;
pub(crate) const TENTH_ARGUMENT: usize = 9;
/// `write(chunk, encoding, callback)`: where every Node writable takes its callback.
pub(crate) const WRITE_CALLBACK_ARG: usize = 2;

/// Argument `index` of a call, `undefined` where absent.
#[inline]
pub(crate) fn arg(c: &mut Context<'_>, args: &[RootId], index: usize) -> RootId {
    match args.get(index) {
        Some(value) => *value,
        None => c.undefined(),
    }
}

/// `object[name]`.
#[inline]
pub(crate) fn get(c: &mut Context<'_>, object: RootId, name: &str) -> Outcome {
    c.get_named_property_rooted(object, name)
}

/// `object[name] = value` in strict code (ES `[[Put]]` with throw): a refused write throws.
#[inline]
pub(crate) fn put(c: &mut Context<'_>, object: RootId, name: &str, value: RootId) -> Done {
    c.assign_named_property_rooted(object, name, value)
}

/// `value` as an `f64` when it is a JS number, `None` otherwise.
#[inline]
pub(crate) fn number_option(c: &Context<'_>, value: RootId) -> Option<f64> {
    c.rooted_value(value).and_then(|value| value.as_number())
}

/// `object[name] = value`, failing with a host error naming `owner_label` if rejected.
pub(crate) fn set_checked(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: RootId,
    owner_label: &str,
) -> Done {
    let key = c.string_rooted(name);
    if c.set_property_rooted(object, key, value, object)? {
        Ok(())
    } else {
        Err(RootedError::host(format!("cannot {owner_label}{name}")))
    }
}

/// `object[name] = value` (as a JS string), failing with `owner_label` if rejected.
pub(crate) fn set_checked_string(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: &str,
    owner_label: &str,
) -> Done {
    let value = c.string_rooted(value);
    set_checked(c, object, name, value, owner_label)
}

/// `object[name] = value` in sloppy code: a refused write is ignored.
#[inline]
pub(crate) fn set(c: &mut Context<'_>, object: RootId, name: &str, value: RootId) -> Done {
    c.set_named_property_rooted(object, name, value).map(drop)
}

/// `CreateDataProperty(object, name, value)`: writable, enumerable and configurable.
#[inline]
pub(crate) fn define(c: &mut Context<'_>, object: RootId, name: &str, value: RootId) -> Done {
    c.define_named_data_property_rooted(object, name, value, true, true, true)
        .map(drop)
}

/// A method as a class body defines it: writable, non-enumerable and configurable.
#[inline]
pub(crate) fn define_method(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    value: RootId,
) -> Done {
    c.define_named_data_property_rooted(object, name, value, true, false, true)
        .map(drop)
}

/// `target.emit(event, ...args)`, through the target's own `emit`.
pub(crate) fn emit(c: &mut Context<'_>, target: RootId, event: &str, args: &[RootId]) -> Done {
    let event = c.string_rooted(event);
    let mut arguments = Vec::with_capacity(args.len() + 1);
    arguments.push(event);
    arguments.extend_from_slice(args);
    call_method(c, target, "emit", &arguments).map(drop)
}

/// `holder[Symbol.toStringTag] = tag`, configurable only, as Node's classes define it. The key is
/// the realm's own `Symbol.toStringTag` (startup data first, as a primordial).
pub(crate) fn define_to_string_tag(c: &mut Context<'_>, holder: RootId, tag: &str) -> Done {
    let global = c.global_root()?;
    let symbol = match c.startup_data_property_rooted(global, "Symbol") {
        Some(symbol) => symbol,
        None => get(c, global, "Symbol")?,
    };
    let key = match c.startup_data_property_rooted(symbol, "toStringTag") {
        Some(key) => key,
        None => get(c, symbol, "toStringTag")?,
    };
    let tag = c.string_rooted(tag);
    c.define_data_property_rooted(holder, key, tag, false, false, true)?;
    Ok(())
}

/// The index of the entry whose weak identity resolves to `target` (`===`): how a binding finds
/// a handle's native entry. `identities` is read out of the shared state first, so no borrow is
/// held across the engine calls.
#[inline]
/// The id paired with the first of `entries` whose weak root still resolves to `target`.
pub(crate) fn weak_id<T: Copy>(
    c: &mut Context<'_>,
    entries: Vec<(quench_runtime::HostWeakRoot, T)>,
    target: RootId,
) -> Result<Option<T>, RootedError> {
    let (identities, ids): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
    Ok(weak_position(c, identities, target)?.map(|index| ids[index]))
}

pub(crate) fn weak_position(
    c: &mut Context<'_>,
    identities: Vec<quench_runtime::HostWeakRoot>,
    target: RootId,
) -> Result<Option<usize>, RootedError> {
    for (index, identity) in identities.into_iter().enumerate() {
        if let Some(value) = c.resolve_host_weak_root(identity) {
            if c.strict_equal_rooted(value, target)? {
                return Ok(Some(index));
            }
        }
    }
    Ok(None)
}

/// Removes the entries whose weak identity `is_live` reports dead and returns them, last first,
/// so each one's weak root is released in the order the table held them.
pub(crate) fn remove_dead<T>(entries: &mut Vec<T>, is_live: impl Fn(&T) -> bool) -> Vec<T> {
    let dead = entries
        .iter()
        .enumerate()
        .filter_map(|(index, entry)| (!is_live(entry)).then_some(index))
        .collect::<Vec<_>>();
    dead.into_iter().rev().map(|index| entries.remove(index)).collect()
}

/// A module's hidden per-object slot: the key its own symbol table resolves it to.
pub(crate) trait SlotKey: Copy {
    fn key(self, c: &mut Context<'_>) -> Outcome;
}

/// `object[slot]`.
#[inline]
pub(crate) fn get_slot<S: SlotKey>(c: &mut Context<'_>, object: RootId, which: S) -> Outcome {
    let key = which.key(c)?;
    c.get_property_rooted(object, key)
}

/// `object[slot] = value`.
#[inline]
pub(crate) fn put_slot<S: SlotKey>(
    c: &mut Context<'_>,
    object: RootId,
    which: S,
    value: RootId,
) -> Done {
    let key = which.key(c)?;
    c.set_property_rooted(object, key, value, object).map(drop)
}

/// `object[name](...args)`.
pub(crate) fn call_method(
    c: &mut Context<'_>,
    object: RootId,
    name: &str,
    args: &[RootId],
) -> Outcome {
    let method = get(c, object, name)?;
    c.call_rooted(method, object, args)
}

/// A class constructor's call without `new`: `TypeError: Class constructor {name} cannot be
/// invoked without 'new'`, as V8 throws for a `class` called as a function.
pub(crate) fn require_new(c: &mut Context<'_>, name: &str) -> Done {
    if c.new_target_rooted().is_some() {
        return Ok(());
    }
    let error = c.type_error_rooted(&format!(
        "Class constructor {name} cannot be invoked without 'new'"
    ))?;
    Err(c.throw(error))
}

/// A captured-class constructor called without `new` on a receiver that is not its instance:
/// the class, for the caller to construct (`if (!(this instanceof C)) return new C(...)`).
pub(crate) fn needs_new(c: &mut Context<'_>, this: RootId) -> Result<Option<RootId>, RootedError> {
    if c.new_target_rooted().is_some() {
        return Ok(None);
    }
    let [class] = captures(c)?;
    if c.is_object_rooted(this)? && c.instance_of_rooted(this, class)? {
        return Ok(None);
    }
    Ok(Some(class))
}

/// A thrown `TypeError` of `message`, or the error building it raised.
pub(crate) fn type_error(c: &mut Context<'_>, message: &str) -> RootedError {
    match c.type_error_rooted(message) {
        Ok(error) => c.throw(error),
        Err(error) => error,
    }
}

pub(crate) fn is_undefined(c: &Context<'_>, value: RootId) -> bool {
    c.rooted_value(value)
        .is_some_and(|value| value.is_undefined())
}

pub(crate) fn is_null(c: &Context<'_>, value: RootId) -> bool {
    c.rooted_value(value).is_some_and(|value| value.is_null())
}

/// `value === undefined || value === null`.
pub(crate) fn is_nullish(c: &Context<'_>, value: RootId) -> bool {
    c.rooted_value(value)
        .is_some_and(|value| value.is_null() || value.is_undefined())
}

pub(crate) fn is_string(c: &Context<'_>, value: RootId) -> bool {
    matches!(c.value_type_rooted(value), Some(ValueType::String))
}

/// A host closure: `operation` called with `captures` as its environment, an array the
/// closure may also update (`set_capture`).
pub(crate) fn closure(
    c: &mut Context<'_>,
    operation: HostFunctionId,
    name: &str,
    captures: &[RootId],
) -> Outcome {
    let environment = c.array_rooted(captures)?;
    c.host_function_named_with_data(operation, name, environment)
}

/// The running closure's first `N` captures, `undefined` where absent.
pub(crate) fn captures<const N: usize>(c: &mut Context<'_>) -> Result<[RootId; N], RootedError> {
    let environment = c.host_function_data()?;
    let values = c.array_like_values_rooted(environment)?;
    let missing = c.undefined();
    Ok(std::array::from_fn(|index| {
        values.get(index).copied().unwrap_or(missing)
    }))
}

/// Replaces the running closure's capture `index`.
pub(crate) fn set_capture(c: &mut Context<'_>, index: usize, value: RootId) -> Done {
    let environment = c.host_function_data()?;
    put(c, environment, &index.to_string(), value)
}

/// Each `(name, operation)` as a method a class body defines (`define_method`).
pub(crate) fn methods<O: Copy + Into<HostFunctionId>>(
    c: &mut Context<'_>,
    target: RootId,
    table: &[(&str, O)],
) -> Done {
    for &(name, operation) in table {
        let function = c.host_function_named(operation.into(), name)?;
        define_method(c, target, name, function)?;
    }
    Ok(())
}

/// Each `(name, operation)` as an enumerable data property (`define`), as a binding object
/// or module namespace exposes its functions.
pub(crate) fn functions<O: Copy + Into<HostFunctionId>>(
    c: &mut Context<'_>,
    target: RootId,
    table: &[(&str, O)],
) -> Done {
    for &(name, operation) in table {
        let function = c.host_function_named(operation.into(), name)?;
        define(c, target, name, function)?;
    }
    Ok(())
}
