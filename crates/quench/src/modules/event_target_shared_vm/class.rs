//! The class half of the DOM classes: members installed on prototypes, the `Event`,
//! `CustomEvent` and `EventTarget` constructors (`install`), and the custom inspection they share.
use super::event::EventView;
use super::*;
use crate::host::shared_vm::MarkedOperation;
use crate::modules::host_members;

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
    /// Configurable only: a constructor's `length`.
    pub(in crate::modules) const CONFIGURABLE: Self = Self::of(&[Attr::Configurable]);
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

/// A well-known symbol a member is keyed by.
#[derive(Clone, Copy)]
pub(in crate::modules) enum WellKnown {
    Dispose,
    Iterator,
    ToStringTag,
    HasInstance,
    /// `Symbol.for("nodejs.util.inspect.custom")`, Node's custom inspection key.
    InspectCustom,
}

impl WellKnown {
    /// The `Symbol` property this symbol is read from, or `None` for the registry symbol.
    const fn property(self) -> Option<&'static str> {
        match self {
            Self::Dispose => Some("dispose"),
            Self::Iterator => Some("iterator"),
            Self::ToStringTag => Some("toStringTag"),
            Self::HasInstance => Some("hasInstance"),
            Self::InspectCustom => None,
        }
    }

    /// The name a method keyed by this symbol gets.
    fn function_name(self) -> &'static str {
        match self {
            Self::Dispose => "[Symbol.dispose]",
            Self::Iterator => "[Symbol.iterator]",
            Self::ToStringTag => "[Symbol.toStringTag]",
            Self::HasInstance => "[Symbol.hasInstance]",
            Self::InspectCustom => "[nodejs.util.inspect.custom]",
        }
    }
}

/// The key of a member: a string name, a well-known symbol, or a property key the installer
/// holds as a value.
#[derive(Clone, Copy)]
pub(in crate::modules) enum Key {
    Name(&'static str),
    Symbol(WellKnown),
    /// A rooted key, such as one of another object's own keys. Its function name is its text.
    Rooted(RootId),
}

impl Key {
    /// The name a function defined under this key carries.
    fn function_name(self, c: &mut Context<'_>) -> Result<String, RootedError> {
        match self {
            Self::Name(name) => Ok(name.to_owned()),
            Self::Symbol(symbol) => Ok(symbol.function_name().to_owned()),
            Self::Rooted(key) => c
                .string_text(key)?
                .ok_or_else(|| RootedError::host("a method key is not a string")),
        }
    }
}

/// The name a method's function carries.
#[derive(Clone, Copy)]
pub(in crate::modules) enum FunctionName {
    /// The name of the member's key.
    Key,
    /// The empty name.
    Empty,
    /// This name, whatever the key is.
    Exact(&'static str),
    /// The string at this position of the `captures` the installer is given.
    Runtime(usize),
}

/// The names an accessor's getter and setter carry.
#[derive(Clone, Copy)]
pub(in crate::modules) enum AccessorName {
    /// `get key` and `set key`, as class accessors are named.
    Keyed,
    /// `get` and `set`, with no key.
    Bare,
    /// This name for both the getter and the setter.
    Exact(&'static str),
    /// Each side's own name.
    Split {
        get: &'static str,
        set: &'static str,
    },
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
    /// The value at this position of the `captures` the installer is given.
    Capture(usize),
    /// The member index the host dispatches on, leading an array of function data whose other
    /// entries are the installer's `captures`.
    Members(usize),
}

/// A method member: its key, function name, operation, function data and, when given, the
/// `length` its function reports in place of the operation's own.
#[derive(Clone, Copy)]
pub(in crate::modules) struct Method {
    key: Key,
    name: FunctionName,
    op: MarkedOperation,
    data: MethodData,
    length: Option<u8>,
}

impl Method {
    /// A method under `key` that runs `op` with `data`.
    pub(in crate::modules) const fn keyed(key: Key, op: MarkedOperation, data: MethodData) -> Self {
        Self {
            key,
            name: FunctionName::Key,
            op,
            data,
            length: None,
        }
    }

    /// A method named after `name` that runs `op` with `data`.
    pub(in crate::modules) const fn named(
        name: &'static str,
        op: MarkedOperation,
        data: MethodData,
    ) -> Self {
        Self::keyed(Key::Name(name), op, data)
    }

    /// The same method with `length` as its function's `length`.
    pub(in crate::modules) const fn with_length(self, length: u8) -> Self {
        Self {
            length: Some(length),
            ..self
        }
    }

    /// The same method with its function named by `name`.
    pub(in crate::modules) const fn with_function_name(self, name: FunctionName) -> Self {
        Self { name, ..self }
    }
}

/// An accessor member: its key, getter and optional setter operations, each with its own function data.
#[derive(Clone, Copy)]
pub(in crate::modules) struct Accessor {
    pub(in crate::modules) key: Key,
    pub(in crate::modules) getter: MarkedOperation,
    pub(in crate::modules) setter: Option<MarkedOperation>,
    /// The data the getter's function carries.
    pub(in crate::modules) getter_data: MethodData,
    /// The data the setter's function carries; unused when there is no setter.
    pub(in crate::modules) setter_data: MethodData,
    pub(in crate::modules) naming: AccessorName,
}

/// The value of a data member, computed when the installer runs.
#[derive(Clone, Copy)]
pub(in crate::modules) enum DataValue {
    /// A number constant.
    Number(f64),
    /// A string constant.
    Text(&'static str),
    /// A boolean constant.
    Boolean(bool),
    /// A value the installer builds.
    Computed(fn(&mut Context<'_>) -> Result<RootId, RootedError>),
    /// The value at this position of the `captures` the installer is given.
    Capture(usize),
}

/// A class member the installer defines on a prototype or constructor.
#[derive(Clone, Copy)]
pub(in crate::modules) enum Member {
    /// A method, defined under its key.
    Method(Method),
    /// An accessor pair, or a getter alone.
    Accessor(Accessor),
    /// The function of the member at position `of` in the same table, under `key` with its own
    /// attributes.
    Alias(Key, usize, Attrs),
    /// A data property with a value computed at install time.
    Data(Key, DataValue),
    /// The own property at `key` of the object at position `from` of the `captures`, copied
    /// with its whole descriptor.
    Copy { from: usize, key: Key },
}

impl Member {
    /// A method member named `name`, with `data`.
    pub(in crate::modules) const fn method(
        name: &'static str,
        op: MarkedOperation,
        data: MethodData,
    ) -> Self {
        Self::Method(Method::named(name, op, data))
    }

    /// An accessor member named `name`.
    pub(in crate::modules) const fn accessor(
        name: &'static str,
        getter: MarkedOperation,
        setter: Option<MarkedOperation>,
        index: f64,
    ) -> Self {
        Self::Accessor(Accessor {
            key: Key::Name(name),
            getter,
            setter,
            getter_data: MethodData::Index(index),
            setter_data: MethodData::Index(index),
            naming: AccessorName::Keyed,
        })
    }
}

/// Defines `members` on `holder` with `attrs` for each member, as Node's classes define them
/// (`Attrs` gives writability, enumerability and configurability). `captures` are the values
/// the members' `Capture`, `Members`, `Runtime` and `Copy` slots refer to.
pub(in crate::modules) fn install_members(
    c: &mut Context<'_>,
    holder: RootId,
    members: &[Member],
    attrs: Attrs,
    captures: &[RootId],
) -> Result<(), RootedError> {
    let mut functions: Vec<Option<RootId>> = Vec::with_capacity(members.len());
    for member in members {
        let function = match *member {
            Member::Method(method) => Some(install_method(c, holder, method, attrs, captures)?),
            Member::Accessor(accessor) => {
                install_accessor(c, holder, accessor, attrs, captures)?;
                None
            }
            Member::Alias(key, of, alias_attrs) => {
                let function = functions
                    .get(of)
                    .copied()
                    .flatten()
                    .ok_or_else(|| RootedError::host("alias target is not a method"))?;
                define_member(c, holder, key, function, alias_attrs)?;
                None
            }
            Member::Copy { from, key } => {
                let source = *captures
                    .get(from)
                    .ok_or_else(|| RootedError::host("missing captured copy source"))?;
                let key = key_value(c, key)?;
                let fields = c
                    .own_property_fields_rooted(source, key)?
                    .ok_or_else(|| RootedError::host("a copied member is not an own property"))?;
                check_defined(c.define_property_fields_rooted(holder, key, fields)?)?;
                None
            }
            Member::Data(key, value) => {
                let value = match value {
                    DataValue::Number(number) => c.number(number),
                    DataValue::Text(text) => c.string_rooted(text),
                    DataValue::Boolean(boolean) => c.boolean(boolean),
                    DataValue::Computed(build) => build(c)?,
                    DataValue::Capture(slot) => *captures
                        .get(slot)
                        .ok_or_else(|| RootedError::host("missing captured data value"))?,
                };
                define_member(c, holder, key, value, attrs)?;
                None
            }
        };
        functions.push(function);
    }
    Ok(())
}

/// Defines `value` under `key` on `holder` with the data attributes of `attrs`.
fn define_member(
    c: &mut Context<'_>,
    holder: RootId,
    key: Key,
    value: RootId,
    attrs: Attrs,
) -> Result<(), RootedError> {
    let key = key_value(c, key)?;
    let defined = c.define_data_property_rooted(
        holder,
        key,
        value,
        attrs.has(Attr::Writable),
        attrs.has(Attr::Enumerable),
        attrs.has(Attr::Configurable),
    )?;
    check_defined(defined)
}

/// `Ok` when the define succeeded; a refused define is a host error, as the hand installs report.
fn check_defined(defined: bool) -> Result<(), RootedError> {
    if defined {
        Ok(())
    } else {
        Err(RootedError::host("cannot install a class member"))
    }
}

/// The property key a `Key` denotes.
fn key_value(c: &mut Context<'_>, key: Key) -> Result<RootId, RootedError> {
    match key {
        Key::Name(name) => Ok(c.string_rooted(name)),
        Key::Symbol(symbol) => well_known(c, symbol),
        Key::Rooted(key) => Ok(key),
    }
}

/// The realm's well-known symbol, or `Symbol.for` of Node's inspection name.
fn well_known(c: &mut Context<'_>, symbol: WellKnown) -> Result<RootId, RootedError> {
    let global = c.global_root()?;
    let constructor = get(c, global, "Symbol")?;
    match symbol.property() {
        Some(property) => get(c, constructor, property),
        None => {
            let registry = get(c, constructor, "for")?;
            let description = c.string_rooted("nodejs.util.inspect.custom");
            c.call_rooted(registry, constructor, &[description])
        }
    }
}

/// A method member: a function named by its `name`, with its `data` and `length`, defined
/// with `attrs`. Returns the function.
fn install_method(
    c: &mut Context<'_>,
    holder: RootId,
    method: Method,
    attrs: Attrs,
    captures: &[RootId],
) -> Result<RootId, RootedError> {
    let name = match method.name {
        FunctionName::Key => method.key.function_name(c)?,
        FunctionName::Empty => String::new(),
        FunctionName::Exact(name) => name.to_owned(),
        FunctionName::Runtime(slot) => {
            let value = *captures
                .get(slot)
                .ok_or_else(|| RootedError::host("missing captured function name"))?;
            c.string_text(value)?
                .ok_or_else(|| RootedError::host("a function name is not a string"))?
        }
    };
    let function = function_with_data(c, method.op, &name, method.data, captures)?;
    if let Some(length) = method.length {
        let key = c.string_rooted("length");
        let length = c.number(f64::from(length));
        check_defined(c.define_data_property_rooted(function, key, length, false, false, true)?)?;
    }
    define_member(c, holder, method.key, function, attrs)?;
    Ok(function)
}

/// A host function named `name` that runs `op` with `data`.
fn function_with_data(
    c: &mut Context<'_>,
    op: MarkedOperation,
    name: &str,
    data: MethodData,
    captures: &[RootId],
) -> Result<RootId, RootedError> {
    let op = op.id();
    match data {
        MethodData::Plain => c.host_function_named(op, name),
        MethodData::Index(index) => {
            let data = c.number(index);
            c.host_function_named_with_data(op, name, data)
        }
        MethodData::Text(text) => {
            let data = c.string_rooted(text);
            c.host_function_named_with_data(op, name, data)
        }
        MethodData::Capture(slot) => {
            let data = *captures
                .get(slot)
                .ok_or_else(|| RootedError::host("missing captured method data"))?;
            c.host_function_named_with_data(op, name, data)
        }
        MethodData::Members(index) => {
            let data = host_members::data_array(c, index, captures)?;
            c.host_function_named_with_data(op, name, data)
        }
    }
}

/// An accessor member: `get name` and, when given, `set name`, both with the accessor's data.
fn install_accessor(
    c: &mut Context<'_>,
    holder: RootId,
    accessor: Accessor,
    attrs: Attrs,
    captures: &[RootId],
) -> Result<(), RootedError> {
    let (get_name, set_name) = match accessor.naming {
        AccessorName::Keyed => {
            let name = accessor.key.function_name(c)?;
            (format!("get {name}"), format!("set {name}"))
        }
        AccessorName::Bare => ("get".to_owned(), "set".to_owned()),
        AccessorName::Exact(name) => (name.to_owned(), name.to_owned()),
        AccessorName::Split { get, set } => (get.to_owned(), set.to_owned()),
    };
    let get_fn = function_with_data(
        c,
        accessor.getter,
        &get_name,
        accessor.getter_data,
        captures,
    )?;
    let set_fn = match accessor.setter {
        Some(setter) => function_with_data(c, setter, &set_name, accessor.setter_data, captures)?,
        None => c.undefined(),
    };
    let key = key_value(c, accessor.key)?;
    let defined = c.define_property_fields_rooted(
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
    check_defined(defined)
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
        let inspect = Member::Method(
            Method::keyed(Key::Rooted(key), operation, MethodData::Plain)
                .with_function_name(FunctionName::Exact("[nodejs.util.inspect.custom]")),
        );
        install_members(c, prototype, &[inspect], Attrs::HIDDEN, &[])?;
    }
    let key = get(c, symbol, "toStringTag")?;
    let value = c.string_rooted(tag);
    let to_string_tag = Member::Data(Key::Rooted(key), DataValue::Capture(0));
    install_members(
        c,
        prototype,
        &[to_string_tag],
        Attrs::CONFIGURABLE,
        &[value],
    )?;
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
    install_members(c, prototype, &EVENT_MEMBERS, Attrs::ENUMERABLE, &[])?;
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
        &[Member::accessor(
            "detail",
            crate::host::shared_vm::marked_operation!("customEventDetail"),
            None,
            0.0,
        )],
        Attrs::ENUMERABLE,
        &[],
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
    install_members(c, target_prototype, &TARGET_MEMBERS, Attrs::ENUMERABLE, &[])?;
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
    let brand_member = Member::Data(Key::Rooted(brand), DataValue::Capture(0));
    install_members(c, target, &[brand_member], Attrs::ENUMERABLE, &[yes])?;
    put(c, data, "eventTargetCtor", target)
}

/// `Event.prototype`'s members in Node's order; accessor data indexes `EventView`.
const EVENT_MEMBERS: [Member; 17] = [
    Member::method(
        "initEvent",
        crate::host::shared_vm::marked_operation!("eventInitEvent"),
        MethodData::Index(0.0),
    ),
    Member::method(
        "stopImmediatePropagation",
        crate::host::shared_vm::marked_operation!("eventStopImmediatePropagation"),
        MethodData::Index(0.0),
    ),
    Member::method(
        "preventDefault",
        crate::host::shared_vm::marked_operation!("eventPreventDefault"),
        MethodData::Index(0.0),
    ),
    Member::accessor(
        "target",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Target as u8 as f64,
    ),
    Member::accessor(
        "currentTarget",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::CurrentTarget as u8 as f64,
    ),
    Member::accessor(
        "srcElement",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Target as u8 as f64,
    ),
    Member::accessor(
        "type",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Type as u8 as f64,
    ),
    Member::accessor(
        "cancelable",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Cancelable as u8 as f64,
    ),
    Member::accessor(
        "defaultPrevented",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::DefaultPrevented as u8 as f64,
    ),
    Member::accessor(
        "timeStamp",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::TimeStamp as u8 as f64,
    ),
    Member::method(
        "composedPath",
        crate::host::shared_vm::marked_operation!("eventComposedPath"),
        MethodData::Index(0.0),
    ),
    Member::accessor(
        "returnValue",
        crate::host::shared_vm::marked_operation!("eventGet"),
        Some(crate::host::shared_vm::marked_operation!(
            "eventSetReturnValue"
        )),
        EventView::ReturnValue as u8 as f64,
    ),
    Member::accessor(
        "bubbles",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Bubbles as u8 as f64,
    ),
    Member::accessor(
        "composed",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::Composed as u8 as f64,
    ),
    Member::accessor(
        "eventPhase",
        crate::host::shared_vm::marked_operation!("eventGet"),
        None,
        EventView::EventPhase as u8 as f64,
    ),
    Member::accessor(
        "cancelBubble",
        crate::host::shared_vm::marked_operation!("eventGet"),
        Some(crate::host::shared_vm::marked_operation!(
            "eventSetCancelBubble"
        )),
        EventView::CancelBubble as u8 as f64,
    ),
    Member::method(
        "stopPropagation",
        crate::host::shared_vm::marked_operation!("eventStopPropagation"),
        MethodData::Index(0.0),
    ),
];

/// `EventTarget.prototype`'s methods in Node's order.
const TARGET_MEMBERS: [Member; 3] = [
    Member::method(
        "addEventListener",
        crate::host::shared_vm::marked_operation!("eventTargetAddEventListener"),
        MethodData::Index(0.0),
    ),
    Member::method(
        "removeEventListener",
        crate::host::shared_vm::marked_operation!("eventTargetRemoveEventListener"),
        MethodData::Index(0.0),
    ),
    Member::method(
        "dispatchEvent",
        crate::host::shared_vm::marked_operation!("eventTargetDispatchEvent"),
        MethodData::Index(0.0),
    ),
];
