//! The data model of the DOM classes' members: attributes, descriptor slots, keys, methods,
//! accessors, data values and the member forms a class installs.

use super::*;
use crate::host::shared_vm::MarkedOperation;

/// The attributes of a defined property: whether it is writable, enumerable and configurable.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Attrs(u8);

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

/// Which attributes a descriptor sets: `present` names the ones it sets and `values` their
/// state. An attribute outside `present` keeps its current state.
#[derive(Clone, Copy)]
pub(in crate::modules) struct AttrUpdate {
    pub(in crate::modules) present: Attrs,
    pub(in crate::modules) values: Attrs,
}

impl AttrUpdate {
    /// Sets no attribute.
    pub(in crate::modules) const NONE: Self = Self {
        present: Attrs::of(&[]),
        values: Attrs::of(&[]),
    };

    /// Sets the attributes in `only` to their state in `values`.
    pub(in crate::modules) const fn only(only: Attrs, values: Attrs) -> Self {
        Self {
            present: only,
            values,
        }
    }

    /// The state `attr` is set to, or `None` when this update leaves it.
    pub(super) fn field(self, attr: Attr) -> Option<bool> {
        self.present.has(attr).then(|| self.values.has(attr))
    }
}

/// The fields of a `Descriptor` member: a value and accessor functions, each read from a
/// capture slot, and the attributes it sets. A field left `None` is not set.
#[derive(Clone, Copy)]
pub(in crate::modules) struct DescriptorSlots {
    pub(in crate::modules) value: Option<usize>,
    pub(in crate::modules) get: Option<usize>,
    pub(in crate::modules) set: Option<usize>,
    pub(in crate::modules) attrs: AttrUpdate,
}

impl DescriptorSlots {
    /// Attributes only: no value, getter or setter.
    pub(in crate::modules) const fn attributes(attrs: AttrUpdate) -> Self {
        Self {
            value: None,
            get: None,
            set: None,
            attrs,
        }
    }

    /// The value at capture `slot`, with the attributes of `attrs`.
    pub(in crate::modules) const fn value(slot: usize, attrs: AttrUpdate) -> Self {
        Self {
            value: Some(slot),
            get: None,
            set: None,
            attrs,
        }
    }

    /// The descriptor these slots describe, with each slot read from `captures`.
    pub(super) fn to_fields(self, captures: &[RootId]) -> Result<DescriptorFields, RootedError> {
        Ok(DescriptorFields {
            value: optional_capture(captures, self.value)?,
            get: optional_capture(captures, self.get)?,
            set: optional_capture(captures, self.set)?,
            writable: self.attrs.field(Attr::Writable),
            enumerable: self.attrs.field(Attr::Enumerable),
            configurable: self.attrs.field(Attr::Configurable),
        })
    }
}

/// The capture at `slot`, or `None` when no slot is given.
pub(super) fn optional_capture(
    captures: &[RootId],
    slot: Option<usize>,
) -> Result<Option<RootId>, RootedError> {
    slot.map(|slot| capture(captures, slot)).transpose()
}

/// The capture at `slot`.
pub(super) fn capture(captures: &[RootId], slot: usize) -> Result<RootId, RootedError> {
    captures
        .get(slot)
        .copied()
        .ok_or_else(|| RootedError::host("missing captured value"))
}

/// A well-known symbol a member is keyed by.
#[derive(Clone, Copy)]
pub(crate) enum WellKnown {
    Iterator,
    ToStringTag,
    HasInstance,
    /// `Symbol.for("nodejs.util.inspect.custom")`, Node's custom inspection key.
    InspectCustom,
}

impl WellKnown {
    /// The `Symbol` property this symbol is read from, or `None` for the registry symbol.
    pub(super) const fn property(self) -> Option<&'static str> {
        match self {
            Self::Iterator => Some("iterator"),
            Self::ToStringTag => Some("toStringTag"),
            Self::HasInstance => Some("hasInstance"),
            Self::InspectCustom => None,
        }
    }

    /// The name a method keyed by this symbol gets.
    pub(super) fn function_name(self) -> &'static str {
        match self {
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
pub(crate) enum Key {
    Name(&'static str),
    Symbol(WellKnown),
    /// A rooted key, such as one of another object's own keys. Its function name is its text.
    Rooted(RootId),
}

impl Key {
    /// The name a function defined under this key carries.
    pub(super) fn function_name(self, c: &mut Context<'_>) -> Result<String, RootedError> {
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
    pub(super) key: Key,
    pub(super) name: FunctionName,
    pub(super) op: MarkedOperation,
    pub(super) data: MethodData,
    pub(super) length: Option<u8>,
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
    /// An accessor whose getter and setter are functions already built, read from the
    /// `captures`. A missing side is `undefined`.
    AccessorValues {
        key: Key,
        get: Option<usize>,
        set: Option<usize>,
    },
    /// A property defined from a descriptor, its fields read from the `captures`.
    Descriptor { key: Key, fields: DescriptorSlots },
}

/// A plain method under `key` that runs `op`, its function named by `function`.
pub(in crate::modules) const fn plain_method_keyed(
    key: Key,
    op: MarkedOperation,
    function: FunctionName,
) -> Member {
    Member::Method(Method::keyed(key, op, MethodData::Plain).with_function_name(function))
}

/// A plain method named `name` that runs `op`, its function named by `function`.
pub(in crate::modules) const fn plain_method(
    name: &'static str,
    op: MarkedOperation,
    function: FunctionName,
) -> Member {
    plain_method_keyed(Key::Name(name), op, function)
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

