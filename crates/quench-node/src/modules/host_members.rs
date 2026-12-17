//! Host function families: one registered operation per family, dispatching on the member
//! index its function data leads with; the data's other entries are a closure's captures.

use crate::modules::event_target_shared_vm::{
    install_members, Accessor, AccessorName, Attrs, DataValue, Key, Member, Method, MethodData,
};
use crate::modules::js::{get, Context, Outcome};
use quench_runtime::{HostFunctionId, RootId, RootedError};

/// A family of host functions sharing one operation, which dispatches on the member index
/// its function data leads with; the data's other entries are the function's captures.
pub(crate) trait Members: Copy + 'static {
    const OPERATION: crate::host::shared_vm::MarkedOperation;
    const ALL: &'static [Self];
    fn index(self) -> usize;
}

/// Declare a `Members` family: the enum, its operation name and its members in order.
///
/// The grouped form also declares a sub-enum per group with a `From` conversion back to the
/// family member, and a route enum (named by the third argument) with one variant per group;
/// `Member::route` classifies each member into it. A group written `Group(use EnumPath)` projects
/// its members into an existing enum without declaring a sub-enum or `From` conversion.
macro_rules! members {
    (@def $name:ident; (use $($sub:ident)::+) [$($(#[$meta:meta])* $member:ident),* $(,)?]) => {};
    (@def $name:ident; ($sub:ident) [$($(#[$meta:meta])* $member:ident),* $(,)?]) => {
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub(crate) enum $sub { $($(#[$meta])* $member),* }
        impl From<$sub> for $name {
            fn from(member: $sub) -> Self {
                match member { $($sub::$member => Self::$member,)* }
            }
        }
    };
    (@ty (use $($sub:ident)::+)) => { $($sub)::+ };
    (@ty ($sub:ident)) => { $sub };
    (@val (use $($sub:ident)::+), $member:ident) => { $($sub)::+::$member };
    (@val ($sub:ident), $member:ident) => { $sub::$member };
    ($name:ident, $operation:literal, [$($(#[$meta:meta])* $member:ident),* $(,)?]) => {
        #[derive(Clone, Copy, PartialEq, Eq)]
        pub(crate) enum $name { $($(#[$meta])* $member),* }
        impl $crate::modules::host_members::Members for $name {
            const OPERATION: $crate::host::shared_vm::MarkedOperation = $crate::host::shared_vm::marked_operation!($operation);
            const ALL: &'static [Self] = &[$(Self::$member),*];
            fn index(self) -> usize { self as usize }
        }
    };
    ($name:ident, $operation:literal, $route:ident, {
        $($group:ident $sub:tt [$($(#[$meta:meta])* $member:ident),* $(,)?]),* $(,)?
    }) => {
        $crate::modules::host_members::members!($name, $operation, [$($($(#[$meta])* $member),*),*]);
        $(
            $crate::modules::host_members::members!(@def $name; $sub [$($(#[$meta])* $member),*]);
        )*
        pub(crate) enum $route { $($group($crate::modules::host_members::members!(@ty $sub))),* }
        impl $name {
            /// The group this member belongs to, as that group's member.
            pub(crate) fn route(self) -> $route {
                match self {
                    $($(Self::$member => $route::$group($crate::modules::host_members::members!(@val $sub, $member)),)*)*
                }
            }
        }
    };
}
pub(crate) use members;

/// Member `member`'s function named `name`, closing over `captures`.
pub(crate) fn function<M: Members>(
    c: &mut Context<'_>,
    member: M,
    name: &str,
    captures: &[RootId],
) -> Outcome {
    let data = data_array(c, member.index(), captures)?;
    c.host_function_named_with_data(M::OPERATION.id(), name, data)
}

/// Member `member` as a constructor named `name`, with a fresh `prototype`.
pub(crate) fn constructor<M: Members>(c: &mut Context<'_>, member: M, name: &str) -> Outcome {
    let data = data_array(c, member.index(), &[])?;
    c.host_constructor_named_with_data(M::OPERATION.id(), name, data)
}

/// The function data of a family member: an array of its member `index`, then `captures`.
pub(crate) fn data_array(
    c: &mut Context<'_>,
    index: usize,
    captures: &[RootId],
) -> Result<RootId, RootedError> {
    let mut values = Vec::with_capacity(captures.len() + 1);
    values.push(c.number(index as f64));
    values.extend_from_slice(captures);
    c.array_rooted(&values)
}

/// The member the running function is.
pub(crate) fn current<M: Members>(c: &mut Context<'_>) -> Result<M, RootedError> {
    let data = c.host_function_data()?;
    let index = get(c, data, "0")?;
    let index = c
        .rooted_value(index)
        .and_then(|value| value.as_number())
        .unwrap_or(-1.0);
    M::ALL
        .get(index as usize)
        .copied()
        .ok_or_else(|| RootedError::host("http member index out of range"))
}

/// The running function's captures.
pub(crate) fn captured<const N: usize>(c: &mut Context<'_>) -> Result<[RootId; N], RootedError> {
    let data = c.host_function_data()?;
    let values = c.array_like_values_rooted(data)?;
    let missing = c.undefined();
    Ok(std::array::from_fn(|index| {
        values.get(index + 1).copied().unwrap_or(missing)
    }))
}

/// A call's first `N` arguments, `undefined` where absent, and the arguments after them.
pub(crate) fn leading<'a, const N: usize>(
    c: &mut Context<'_>,
    args: &'a [RootId],
) -> ([RootId; N], &'a [RootId]) {
    let missing = c.undefined();
    let named = std::array::from_fn(|index| args.get(index).copied().unwrap_or(missing));
    (named, args.get(N..).unwrap_or_default())
}

/// Methods as Node assigns them to a prototype: enumerable, writable and configurable. Each
/// function dispatches on its member's index, with no captures.
pub(crate) fn methods<M: Members>(
    c: &mut Context<'_>,
    target: RootId,
    members: &[(&str, M)],
) -> Result<(), RootedError> {
    let mut table = Vec::with_capacity(members.len());
    for &(name, member) in members {
        let key = Key::Rooted(c.string_rooted(name));
        let method = Method::keyed(key, M::OPERATION, MethodData::Members(member.index()));
        table.push(Member::Method(method));
    }
    install_members(c, target, &table, Attrs::ENUMERABLE, &[])
}

/// Accessors as `ObjectDefineProperty(prototype, name, { get, set })` installs them: configurable
/// and not enumerable, each side's function dispatching on its member's index.
pub(crate) fn accessors<M: Members>(
    c: &mut Context<'_>,
    target: RootId,
    members: &[(&str, M, Option<M>)],
) -> Result<(), RootedError> {
    let mut table = Vec::with_capacity(members.len());
    for &(name, getter, setter) in members {
        let key = Key::Rooted(c.string_rooted(name));
        table.push(Member::Accessor(Accessor {
            key,
            getter: M::OPERATION,
            setter: setter.map(|_| M::OPERATION),
            getter_data: MethodData::Members(getter.index()),
            setter_data: setter.map_or(MethodData::Plain, |setter| {
                MethodData::Members(setter.index())
            }),
            naming: AccessorName::Keyed,
        }));
    }
    install_members(c, target, &table, Attrs::CONFIGURABLE, &[])
}

/// The host function `name` running `operation`, with `data` as its captures when given, defined
/// on `target` under `key` with `attrs`; returns the function.
pub(crate) fn method(
    c: &mut Context<'_>,
    target: RootId,
    key: RootId,
    name: &str,
    operation: impl Into<HostFunctionId>,
    data: Option<RootId>,
    attrs: Attrs,
) -> Result<RootId, RootedError> {
    let operation = operation.into();
    let function = match data {
        Some(data) => c.host_function_named_with_data(operation, name, data)?,
        None => c.host_function_named(operation, name)?,
    };
    define_data(c, target, &[(Key::Rooted(key), function)], attrs)?;
    Ok(function)
}

/// Defines each `(key, value)` entry on `holder` as a data member with `attrs`, in order. This is
/// the one entry for data properties: a single property is a one-entry slice, and a string-named
/// one is `define_value`.
pub(super) fn define_data(
    c: &mut Context<'_>,
    holder: RootId,
    entries: &[(Key, RootId)],
    attrs: Attrs,
) -> Result<(), RootedError> {
    let members: Vec<Member> = entries
        .iter()
        .enumerate()
        .map(|(slot, &(key, _))| Member::Data(key, DataValue::Capture(slot)))
        .collect();
    let values: Vec<RootId> = entries.iter().map(|&(_, value)| value).collect();
    install_members(c, holder, &members, attrs, &values)
}

/// Defines `value` as the own data member `name` of `holder` with `attrs`.
pub(super) fn define_value(
    c: &mut Context<'_>,
    holder: RootId,
    name: &str,
    value: RootId,
    attrs: Attrs,
) -> Result<(), RootedError> {
    let key = c.string_rooted(name);
    define_data(c, holder, &[(Key::Rooted(key), value)], attrs)
}

/// Defines `binding.constants`: an enumerable object holding each `(name, number)` row, in order.
pub(crate) fn define_constants<N: Copy + Into<f64>>(
    c: &mut Context<'_>,
    binding: RootId,
    rows: &[(&str, N)],
) -> Result<(), RootedError> {
    let constants = c.object_rooted()?;
    define_table(c, constants, rows, Attrs::ENUMERABLE)?;
    define_data(
        c,
        binding,
        &[(Key::Name("constants"), constants)],
        Attrs::ENUMERABLE,
    )
}

/// Creates the host constructor `name` running `operation`, chains its prototype to the one `parent`
/// returns, and defines it enumerable on `binding` under `name`.
pub(crate) fn wrap_class(
    c: &mut Context<'_>,
    binding: RootId,
    name: &'static str,
    operation: HostFunctionId,
    parent: fn(&mut Context<'_>) -> Result<RootId, RootedError>,
) -> Result<(), RootedError> {
    let class = c.host_constructor_named(operation, name)?;
    let prototype = get(c, class, "prototype")?;
    let parent = parent(c)?;
    c.set_prototype_rooted(prototype, parent)?;
    define_data(c, binding, &[(Key::Name(name), class)], Attrs::ENUMERABLE)
}

/// Defines each `(name, number)` row on `holder` as a number data member with `attrs`, in order.
pub(super) fn define_table<N: Copy + Into<f64>>(
    c: &mut Context<'_>,
    holder: RootId,
    rows: &[(&str, N)],
    attrs: Attrs,
) -> Result<(), RootedError> {
    for &(name, value) in rows {
        let value = c.number(value.into());
        define_value(c, holder, name, value, attrs)?;
    }
    Ok(())
}
