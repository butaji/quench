//! The class half of the DOM classes: members installed on prototypes, the `Event`,
//! `CustomEvent` and `EventTarget` constructors (`install`), and the custom inspection they share.
use super::event::EventView;
use super::*;
use crate::host::shared_vm::MarkedOperation;

/// The argument position of a custom inspection's `inspect` function.
const INSPECT_FN_ARG: usize = 2;

/// The attributes of a defined property: whether it is writable, enumerable and configurable.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(in crate::modules) struct Attrs(u8);

/// One attribute of an `Attrs` set.
#[derive(Clone, Copy)]
pub(in crate::modules) enum Attr {
    Writable,
    Enumerable,
    Configurable,
}

impl Attrs {
    /// Writable and configurable, not enumerable: a class method.
    pub(in crate::modules) const HIDDEN: Self = Self::of(&[Attr::Writable, Attr::Configurable]);
    /// Writable, enumerable and configurable: a method Node assigns to its prototype.
    pub(in crate::modules) const ENUMERABLE: Self =
        Self::of(&[Attr::Writable, Attr::Enumerable, Attr::Configurable]);

    /// The set holding `attrs`.
    pub(in crate::modules) const fn of(attrs: &[Attr]) -> Self {
        let mut bits = 0;
        let mut index = 0;
        while index < attrs.len() {
            let bit: u8 = 1 << (attrs[index] as u8);
            bits |= bit;
            index += 1;
        }
        Self(bits)
    }

    /// Whether `attr` is in the set.
    pub(in crate::modules) const fn has(self, attr: Attr) -> bool {
        self.0 & (1 << (attr as u8)) != 0
    }
}

/// The function data of a method member.
#[derive(Clone, Copy)]
pub(in crate::modules) enum MethodData {
    /// No data: the function is a plain host function.
    Plain,
    /// The member index the operation dispatches on.
    Index(f64),
    /// A string the operation reads from its data.
    Text(&'static str),
}

/// A class member the installer defines on a prototype or constructor.
pub(in crate::modules) enum Member {
    /// A method: name, operation, function data.
    Method(&'static str, MarkedOperation, MethodData),
    /// An accessor: name, getter operation, optional setter operation, data index.
    Accessor(&'static str, MarkedOperation, Option<MarkedOperation>, f64),
}

/// Defines `members` on `holder` with `attrs` for each method and accessor, as Node's classes
/// define them (`Attrs` gives writability, enumerability and configurability).
pub(in crate::modules) fn install_members(
    c: &mut Context<'_>,
    holder: RootId,
    members: &[Member],
    attrs: Attrs,
) -> Result<(), RootedError> {
    for member in members {
        match *member {
            Member::Method(name, op, data) => install_method(c, holder, name, op, data, attrs)?,
            Member::Accessor(name, getter, setter, index) => {
                install_accessor(c, holder, name, getter, setter, index, attrs)?
            }
        }
    }
    Ok(())
}

/// A method member: a function named `name` with `data`, defined with `attrs`.
fn install_method(
    c: &mut Context<'_>,
    holder: RootId,
    name: &str,
    op: MarkedOperation,
    data: MethodData,
    attrs: Attrs,
) -> Result<(), RootedError> {
    let function = match data {
        MethodData::Plain => c.host_function_named(op.id(), name)?,
        MethodData::Index(index) => {
            let data = c.number(index);
            c.host_function_named_with_data(op.id(), name, data)?
        }
        MethodData::Text(text) => {
            let data = c.string_rooted(text);
            c.host_function_named_with_data(op.id(), name, data)?
        }
    };
    let key = c.string_rooted(name);
    c.define_data_property_rooted(
        holder,
        key,
        function,
        attrs.has(Attr::Writable),
        attrs.has(Attr::Enumerable),
        attrs.has(Attr::Configurable),
    )?;
    Ok(())
}

/// An accessor member: `get name` and, when given, `set name`, both with data `index`.
fn install_accessor(
    c: &mut Context<'_>,
    holder: RootId,
    name: &str,
    getter: MarkedOperation,
    setter: Option<MarkedOperation>,
    index: f64,
    attrs: Attrs,
) -> Result<(), RootedError> {
    let data = c.number(index);
    let get_fn = c.host_function_named_with_data(getter.id(), &format!("get {name}"), data)?;
    let set_fn = match setter {
        Some(setter) => {
            c.host_function_named_with_data(setter.id(), &format!("set {name}"), data)?
        }
        None => c.undefined(),
    };
    let key = c.string_rooted(name);
    c.define_property_fields_rooted(
        holder,
        key,
        DescriptorFields {
            get: Some(get_fn),
            set: Some(set_fn),
            enumerable: Some(attrs.has(Attr::Enumerable)),
            configurable: Some(attrs.has(Attr::Configurable)),
            ..Default::default()
        },
    )?;
    Ok(())
}

/// `Symbol.toStringTag` and `util.inspect.custom` on a class prototype, whose constructor's
/// `prototype` then becomes read-only, as a class declaration's is.
pub(in crate::modules) fn install_tag_and_inspect(
    c: &mut Context<'_>,
    prototype: RootId,
    tag: &str,
    inspect_operation: Option<MarkedOperation>,
) -> Result<(), RootedError> {
    let constructor = get(c, prototype, "constructor")?;
    c.define_named_data_property_rooted(constructor, "prototype", prototype, false, false, false)?;
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    if let Some(operation) = inspect_operation {
        let registry = get(c, symbol, "for")?;
        let description = c.string_rooted("nodejs.util.inspect.custom");
        let key = c.call_rooted(registry, symbol, &[description])?;
        let function = c.host_function_named(operation.id(), "[nodejs.util.inspect.custom]")?;
        c.define_data_property_rooted(prototype, key, function, true, false, true)?;
    }
    let key = get(c, symbol, "toStringTag")?;
    let value = c.string_rooted(tag);
    c.define_data_property_rooted(prototype, key, value, false, false, true)?;
    Ok(())
}

/// How a class's custom inspection writes an instance below the depth limit.
pub(in crate::modules) enum Shallow {
    /// Its constructor's name.
    Name,
    /// Itself, which `inspect` then writes as `[Name]`.
    Receiver,
}

/// Node's custom inspection of a DOM class instance: `${constructor.name} ${inspect(body)}`
/// one level deeper, or `shallow` past the depth limit. `args` are `(depth, options, inspect)`.
pub(in crate::modules) fn custom_inspect(
    c: &mut Context<'_>,
    receiver: RootId,
    body: RootId,
    args: &[RootId],
    shallow: Shallow,
) -> Result<RootId, RootedError> {
    let name = inspected_name(c, receiver)?;
    let depth = arg(c, args, 0);
    if past_depth(c, depth) {
        return Ok(match shallow {
            Shallow::Name => c.string_rooted(&name),
            Shallow::Receiver => receiver,
        });
    }
    let options = arg(c, args, 1);
    let copy = inspect_options(c, options)?;
    let inspect = arg(c, args, INSPECT_FN_ARG);
    let inspect = if c.is_callable_rooted(inspect)? {
        inspect
    } else {
        crate::modules::util_shared_vm::internal_inspect(c)?
    };
    let undefined = c.undefined();
    let text = c.call_rooted(inspect, undefined, &[body, copy])?;
    let text = c.to_string(text)?;
    Ok(c.string_rooted(&format!("{name} {text}")))
}

/// The receiver's constructor `name`, the prefix of its custom inspection.
fn inspected_name(c: &mut Context<'_>, receiver: RootId) -> Result<String, RootedError> {
    let constructor = get(c, receiver, "constructor")?;
    let name = if is_object_like(c, constructor)? {
        get(c, constructor, "name")?
    } else {
        c.undefined()
    };
    c.to_string(name)
}

/// Whether `depth` is below zero: the inspection has reached its depth limit.
fn past_depth(c: &mut Context<'_>, depth: RootId) -> bool {
    c.rooted_value(depth)
        .and_then(|value| value.as_number())
        .is_some_and(|depth| depth < 0.0)
}

/// The options copy an inspection passes on, with its `depth` one level shallower.
fn inspect_options(c: &mut Context<'_>, options: RootId) -> Result<RootId, RootedError> {
    let copy = c.object_rooted()?;
    if is_object_like(c, options)? {
        for (key, value) in c
            .plain_enumerable_entries_rooted(options)
            .unwrap_or_default()
        {
            put(c, copy, &key, value)?;
        }
        let depth = get(c, options, "depth")?;
        let next = match c.rooted_value(depth).and_then(|value| value.as_number()) {
            Some(depth) if depth.fract() == 0.0 => c.number(depth - 1.0),
            _ => depth,
        };
        put(c, copy, "depth", next)?;
    }
    Ok(copy)
}

/// Builds the classes and defines `Event`, `CustomEvent` and `EventTarget` on `api`.
pub(crate) fn install(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    let (event, prototype, length) = install_event(c, data)?;
    install_custom_event(c, data, event, prototype, length)?;
    install_event_target(c, data)
}

/// `Event` with its constants, members, `isTrusted` and tag. Returns the constructor, its
/// prototype and the `length` value the other classes share.
fn install_event(
    c: &mut Context<'_>,
    data: RootId,
) -> Result<(RootId, RootId, RootId), RootedError> {
    let event = c.host_constructor_named(
        crate::host::shared_vm::operation!("eventConstructor"),
        "Event",
    )?;
    let length = c.number(1.0);
    c.define_named_data_property_rooted(event, "length", length, false, false, true)?;
    for (name, phase) in PHASES {
        let value = c.number(phase);
        c.define_named_data_property_rooted(event, name, value, false, true, false)?;
    }
    let prototype = get(c, event, "prototype")?;
    install_members(c, prototype, &EVENT_MEMBERS, Attrs::ENUMERABLE)?;
    install_is_trusted(c, prototype)?;
    install_tag_and_inspect(
        c,
        prototype,
        "Event",
        Some(crate::host::shared_vm::marked_operation!("eventInspect")),
    )?;
    put(c, data, "eventCtor", event)?;
    Ok((event, prototype, length))
}

/// `Event.prototype.isTrusted`: a read-only accessor.
fn install_is_trusted(c: &mut Context<'_>, prototype: RootId) -> Result<(), RootedError> {
    let trusted = c.host_function_named(
        crate::host::shared_vm::operation!("eventIsTrusted"),
        "isTrusted",
    )?;
    let key = c.string_rooted("isTrusted");
    let undefined = c.undefined();
    c.define_property_fields_rooted(
        prototype,
        key,
        DescriptorFields {
            get: Some(trusted),
            set: Some(undefined),
            enumerable: Some(true),
            configurable: Some(false),
            ..Default::default()
        },
    )?;
    Ok(())
}

/// `CustomEvent`, inheriting from `Event` and carrying `detail`.
fn install_custom_event(
    c: &mut Context<'_>,
    data: RootId,
    event: RootId,
    prototype: RootId,
    length: RootId,
) -> Result<(), RootedError> {
    let custom = c.host_constructor_named(
        crate::host::shared_vm::operation!("customEventConstructor"),
        "CustomEvent",
    )?;
    c.define_named_data_property_rooted(custom, "length", length, false, false, true)?;
    c.set_prototype_rooted(custom, event)?;
    let custom_prototype = get(c, custom, "prototype")?;
    c.set_prototype_rooted(custom_prototype, prototype)?;
    install_members(
        c,
        custom_prototype,
        &[Member::Accessor(
            "detail",
            crate::host::shared_vm::marked_operation!("customEventDetail"),
            None,
            0.0,
        )],
        Attrs::ENUMERABLE,
    )?;
    install_tag_and_inspect(c, custom_prototype, "CustomEvent", None)?;
    put(c, data, "customEventCtor", custom)
}

/// `EventTarget` with its three methods, its tag and inspection, and the brand its
/// `isEventTarget` reads.
fn install_event_target(c: &mut Context<'_>, data: RootId) -> Result<(), RootedError> {
    let target = c.host_constructor_named(
        crate::host::shared_vm::operation!("eventTargetConstructor"),
        "EventTarget",
    )?;
    let target_prototype = get(c, target, "prototype")?;
    install_members(c, target_prototype, &TARGET_MEMBERS, Attrs::ENUMERABLE)?;
    install_tag_and_inspect(
        c,
        target_prototype,
        "EventTarget",
        Some(crate::host::shared_vm::marked_operation!(
            "eventTargetInspect"
        )),
    )?;
    let brand = get(c, data, "brandKey")?;
    let yes = c.boolean(true);
    c.define_data_property_rooted(target, brand, yes, true, true, true)?;
    put(c, data, "eventTargetCtor", target)
}

/// `Event.prototype`'s members in Node's order; accessor data indexes `EventView`.
const EVENT_MEMBERS: [Member; 17] = [
    Member::Method(
        "initEvent",
        crate::host::shared_vm::marked_operation!("eventInitEvent"),
        MethodData::Index(MethodData::Index(0.0)),
    ),
    Member::Method(
        "stopImmediatePropagation",
        crate::host::shared_vm::marked_operation!("eventStopImmediatePropagation"),
        MethodData::Index(MethodData::Index(0.0)),
    ),
    Member::Method(
        "preventDefault",
        crate::host::shared_vm::marked_operation!("eventPreventDefault"),
        MethodData::Index(MethodData::Index(0.0)),
    ),
    Member::Accessor(
        "target",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Target as u8 as f64,
    ),
    Member::Accessor(
        "currentTarget",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::CurrentTarget as u8 as f64,
    ),
    Member::Accessor(
        "srcElement",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Target as u8 as f64,
    ),
    Member::Accessor(
        "type",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Type as u8 as f64,
    ),
    Member::Accessor(
        "cancelable",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Cancelable as u8 as f64,
    ),
    Member::Accessor(
        "defaultPrevented",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::DefaultPrevented as u8 as f64,
    ),
    Member::Accessor(
        "timeStamp",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::TimeStamp as u8 as f64,
    ),
    Member::Method(
        "composedPath",
        crate::host::shared_vm::marked_operation!("eventComposedPath"),
        MethodData::Index(MethodData::Index(0.0)),
    ),
    Member::Accessor(
        "returnValue",
        crate::host::shared_vm::marked_operation!("eventGet"),
        Some(crate::host::shared_vm::marked_operation!(
            "eventSetReturnValue"
        )),
        EventView::ReturnValue as u8 as f64,
    ),
    Member::Accessor(
        "bubbles",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Bubbles as u8 as f64,
    ),
    Member::Accessor(
        "composed",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Composed as u8 as f64,
    ),
    Member::Accessor(
        "eventPhase",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::EventPhase as u8 as f64,
    ),
    Member::Accessor(
        "cancelBubble",
        crate::host::shared_vm::marked_operation!("eventGet"),
        Some(crate::host::shared_vm::marked_operation!(
            "eventSetCancelBubble"
        )),
        EventView::CancelBubble as u8 as f64,
    ),
    Member::Method(
        "stopPropagation",
        crate::host::shared_vm::marked_operation!("eventStopPropagation"),
        MethodData::Index(MethodData::Index(0.0)),
    ),
];

/// `EventTarget.prototype`'s methods in Node's order.
const TARGET_MEMBERS: [Member; 3] = [
    Member::Method(
        "addEventListener",
        crate::host::shared_vm::marked_operation!("eventTargetAddEventListener"),
        MethodData::Index(MethodData::Index(0.0)),
    ),
    Member::Method(
        "removeEventListener",
        crate::host::shared_vm::marked_operation!("eventTargetRemoveEventListener"),
        MethodData::Index(MethodData::Index(0.0)),
    ),
    Member::Method(
        "dispatchEvent",
        crate::host::shared_vm::marked_operation!("eventTargetDispatchEvent"),
        MethodData::Index(MethodData::Index(0.0)),
    ),
];
