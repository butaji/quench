//! The constructors `fs` defines (`Stats`, `Dirent`, `Dir`, `FileHandle`, ...) and the
//! intrinsics their instances use, built once per VM.

use crate::modules::host_members::define_data;
use crate::modules::event_target_shared_vm::{
    Attr, AttrUpdate, Attrs, DescriptorSlots, Key, Member, install_members,
};
use crate::modules::js::{Context, Outcome, get, node_state, put};
use crate::modules::stream_shared_vm::inherit;
use quench_runtime::{RootId, RootedError};

/// A root `fs` keeps for the VM's lifetime.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Root {
    StatsBase,
    Stats,
    DeprecatedStats,
    BigIntStats,
    StatFs,
    Dirent,
    Dir,
    FileHandle,
    /// The `Date` constructor stat times are made with.
    Date,
    /// `Symbol('type')`, a `Dirent`'s type.
    DirentType,
    /// `Symbol('kFd')`, a `FileHandle`'s descriptor.
    HandleFd,
    /// `Symbol('kClosePromise')`, a closing `FileHandle`'s close.
    HandleClosing,
    /// The private state of a `Dir`.
    DirState,
}

impl Root {
    const COUNT: usize = 13;
}

#[derive(Clone, Copy)]
pub(crate) struct Roots {
    values: [RootId; Root::COUNT],
    prototypes: [RootId; Root::COUNT],
}

quench_runtime::snap_struct!(Roots { values, prototypes });

#[derive(Default)]
pub(crate) struct State {
    roots: Option<Roots>,
    /// The deprecation codes `fs` has warned about: each warns once per process.
    pub(crate) deprecations: Vec<String>,
    /// Whether `mkdtemp` has warned about a template ending in `X`, which it does once.
    pub(crate) template_warned: bool,
}

crate::host::startup_snapshot::snap_state!(State {
    roots,
    deprecations,
    template_warned
});

fn roots(c: &mut Context<'_>) -> Result<Roots, RootedError> {
    if let Some(roots) = node_state(c).borrow().modules.fs_classes.roots {
        return Ok(roots);
    }
    build(c)
}

/// The root `class` names.
pub(crate) fn root(c: &mut Context<'_>, class: Root) -> Outcome {
    Ok(roots(c)?.values[class as usize])
}

/// `class.prototype`.
pub(crate) fn prototype(c: &mut Context<'_>, class: Root) -> Outcome {
    Ok(roots(c)?.prototypes[class as usize])
}

/// A new object whose prototype is `class.prototype`, as `new class()` allocates it.
pub(crate) fn instance(c: &mut Context<'_>, class: Root) -> Outcome {
    let prototype = roots(c)?.prototypes[class as usize];
    let object = c.object_rooted()?;
    c.set_prototype_rooted(object, prototype)?;
    Ok(object)
}

/// A constructor whose prototype inherits `parent`'s, and which inherits `parent` itself.
fn constructor(
    c: &mut Context<'_>,
    op: crate::host::shared_vm::MarkedOperation,
    name: &str,
    parent: Option<RootId>,
) -> Result<(RootId, RootId), RootedError> {
    let constructor = c.host_constructor_named(op.id(), name)?;
    let prototype = match parent {
        Some(parent) => inherit(c, constructor, parent)?,
        None => get(c, constructor, "prototype")?,
    };
    Ok((constructor, prototype))
}

/// A method as a class body defines it: writable, configurable, not enumerable.
pub(crate) fn method(
    c: &mut Context<'_>,
    target: RootId,
    key: RootId,
    op: crate::host::shared_vm::MarkedOperation,
    name: &str,
    data: Option<RootId>,
) -> Result<RootId, RootedError> {
    let function = match data {
        Some(data) => c.host_function_named_with_data(op.id(), name, data)?,
        None => c.host_function_named(op.id(), name)?,
    };
    define_data(c, target, &[(Key::Rooted(key), function)], Attrs::HIDDEN)?;
    Ok(function)
}

/// An enumerable, configurable accessor `{ get, set }`; a missing setter is `undefined`.
pub(crate) fn accessor(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    getter: RootId,
    setter: Option<RootId>,
) -> Result<(), RootedError> {
    define_accessor(c, target, name, getter, setter, Attrs::of(&[Attr::Enumerable, Attr::Configurable]))
}

/// A non-enumerable, configurable accessor `{ get, set }`; a missing setter is `undefined`.
pub(crate) fn hidden_accessor(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    getter: RootId,
    setter: Option<RootId>,
) -> Result<(), RootedError> {
    define_accessor(c, target, name, getter, setter, Attrs::CONFIGURABLE)
}

/// An accessor `{ get, set }` with `attrs`; a missing setter is `undefined`.
fn define_accessor(
    c: &mut Context<'_>,
    target: RootId,
    name: &str,
    getter: RootId,
    setter: Option<RootId>,
    attrs: Attrs,
) -> Result<(), RootedError> {
    let setter = match setter {
        Some(setter) => setter,
        None => c.undefined(),
    };
    let key = c.string_rooted(name);
    install_members(
        c,
        target,
        &[Member::AccessorValues {
            key: Key::Rooted(key),
            get: Some(0),
            set: Some(1),
        }],
        attrs,
        &[getter, setter],
    )
}

/// `Symbol[name]` where the engine has it, else `Symbol.for(fallback)`.
pub(crate) fn well_known_symbol(c: &mut Context<'_>, name: &str, fallback: &str) -> Outcome {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let known = get(c, symbol, name)?;
    if c.is_symbol_rooted(known)? {
        return Ok(known);
    }
    let key = c.string_rooted(fallback);
    crate::modules::js::call_method(c, symbol, "for", &[key])
}

fn stats_classes(
    c: &mut Context<'_>,
    values: &mut [Option<(RootId, RootId)>; Root::COUNT],
) -> Result<(), RootedError> {
    let (base, base_prototype) = constructor(
        c,
        crate::host::shared_vm::marked_operation!("fsStatsBase"),
        "StatsBase",
        None,
    )?;
    type_predicates(c, base_prototype)?;
    let stats = stat_class(
        c,
        base,
        crate::host::shared_vm::marked_operation!("fsStatsConstruct"),
        "Stats",
        false,
    )?;
    let bigint = stat_class(
        c,
        base,
        crate::host::shared_vm::marked_operation!("fsBigIntStatsConstruct"),
        "BigIntStats",
        true,
    )?;
    let deprecated = deprecated_stats(c, stats)?;
    values[Root::StatsBase as usize] = Some((base, base_prototype));
    values[Root::Stats as usize] = Some(stats);
    values[Root::BigIntStats as usize] = Some(bigint);
    values[Root::DeprecatedStats as usize] = Some((deprecated, stats.1));
    values[Root::StatFs as usize] = Some(constructor(
        c,
        crate::host::shared_vm::marked_operation!("fsStatFsConstruct"),
        "StatFs",
        None,
    )?);
    Ok(())
}

/// The `isFile`-style predicates of `StatsBase.prototype`, one per file type.
fn type_predicates(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    for (name, mode, _) in super::stats::TYPE_PREDICATES {
        let data = c.number(f64::from(mode));
        let function = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("fsStatsIsType"),
            "",
            data,
        )?;
        put(c, prototype, name, function)?;
    }
    Ok(())
}

/// A `Stats` class over `base`: its time accessors and its mode check.
fn stat_class(
    c: &mut Context<'_>,
    base: RootId,
    op: crate::host::shared_vm::MarkedOperation,
    name: &str,
    bigint: bool,
) -> Result<(RootId, RootId), RootedError> {
    let (class, prototype) = constructor(c, op, name, Some(base))?;
    for (index, field) in super::stats::TIME_FIELDS.into_iter().enumerate() {
        let data = c.number(index as f64);
        let getter = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("fsStatsTimeGet"),
            "get",
            data,
        )?;
        let setter = c.host_function_named_with_data(
            crate::host::shared_vm::operation!("fsStatsTimeSet"),
            "set",
            data,
        )?;
        accessor(c, prototype, field, getter, Some(setter))?;
    }
    let data = c.boolean(bigint);
    let check = c.host_function_named_with_data(
        crate::host::shared_vm::operation!("fsStatsCheckMode"),
        "",
        data,
    )?;
    put(c, prototype, "_checkModeProperty", check)?;
    Ok((class, prototype))
}

/// The deprecated `fs.Stats`: a constructor whose prototype is `Stats`'s and that inherits
/// from `Stats`.
fn deprecated_stats(c: &mut Context<'_>, stats: (RootId, RootId)) -> Result<RootId, RootedError> {
    let deprecated = c.host_constructor_named(
        crate::host::shared_vm::operation!("fsStatsDeprecated"),
        "deprecated",
    )?;
    let key = c.string_rooted("prototype");
    let prototype = Member::Descriptor {
        key: Key::Rooted(key),
        fields: DescriptorSlots::value(0, AttrUpdate::NONE),
    };
    install_members(c, deprecated, &[prototype], Attrs::of(&[]), &[stats.1])?;
    c.set_prototype_rooted(deprecated, stats.0)?;
    Ok(deprecated)
}

fn build(c: &mut Context<'_>) -> Result<Roots, RootedError> {
    let mut values: [Option<(RootId, RootId)>; Root::COUNT] = [None; Root::COUNT];
    stats_classes(c, &mut values)?;
    let global = c.global_root()?;
    let date = get(c, global, "Date")?;
    let date_prototype = get(c, date, "prototype")?;
    values[Root::Date as usize] = Some((date, date_prototype));
    let undefined = c.undefined();
    for (class, description) in [
        (Root::DirentType, "type"),
        (Root::HandleFd, "kFd"),
        (Root::HandleClosing, "kClosePromise"),
    ] {
        values[class as usize] = Some((c.symbol_rooted(Some(description)), undefined));
    }
    values[Root::DirState as usize] = Some((c.private_symbol_rooted(Some("#state")), undefined));
    values[Root::Dirent as usize] = Some(super::dir::dirent_class(c)?);
    values[Root::Dir as usize] = Some(super::dir::dir_class(c)?);
    let emitter = get(c, global, "__nodeEventEmitter")?;
    let (handle, handle_prototype) = constructor(
        c,
        crate::host::shared_vm::marked_operation!("fsFileHandleConstruct"),
        "FileHandle",
        Some(emitter),
    )?;
    values[Root::FileHandle as usize] = Some((handle, handle_prototype));
    let mut roots = Roots {
        values: [undefined; Root::COUNT],
        prototypes: [undefined; Root::COUNT],
    };
    for (index, entry) in values.into_iter().enumerate() {
        let (value, prototype) = entry.ok_or_else(|| RootedError::host("fs class left unbuilt"))?;
        roots.values[index] = c.retain(value)?;
        roots.prototypes[index] = c.retain(prototype)?;
    }
    node_state(c).borrow_mut().modules.fs_classes.roots = Some(roots);
    super::file_handle::define_prototype(c, handle_prototype)?;
    Ok(roots)
}
