//! Shape transitions and attribute sets, and the triggers that describe a shape's change.

use super::*;
use quench_rows::SlotIndex;

/// A layout edit. Slot-bearing edits name a physical property slot, including across deletions.
#[quench_macros::test_visible]
#[derive(Clone, Copy)]
pub(in crate::vm) enum ShapeTransition {
    Root,
    FunctionName {
        name: Atom,
    },
    FunctionNameReconfigured,
    FunctionLengthReconfigured,
    Constructed {
        constructor: Value,
        new_target_is_base: bool,
    },
    Add {
        key: property_key::PropertyKey,
        slot: SlotIndex,
        attributes: AddAttributes,
    },
    Delete {
        key: property_key::PropertyKey,
        slot: SlotIndex,
    },
    Vacant,
    Descriptor {
        slot: SlotIndex,
        attributes: ShapeAttributes,
    },
    Dictionary {
        trigger: DictionaryTrigger,
    },
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::vm) enum ShapeTransitionKey {
    FunctionName(Atom),
    FunctionNameReconfigured,
    FunctionLengthReconfigured,
    Constructed(Value, bool),
    /// An added slot-backed property. A symbol key names a symbol a live shape keeps alive
    /// (`append_shape_roots`); compaction rebuilds the index from live shapes only, so no
    /// entry outlives the symbol it names.
    Add(property_key::PropertyKey, AddAttributes),
    /// A descriptor whose shape names no accessor function (`ShapeAttributes::table_accessors`
    /// is false).
    Descriptor {
        slot: SlotIndex,
        attributes: ShapeAttributes,
    },
    /// A deleted property named by an atom. A deleted symbol key is in no live shape's
    /// attributes, which root the symbols an index entry names (`Add`), so its deletion is
    /// not indexed.
    Delete(property_key::PropertyKey),
}

/// A property's attributes as a shape records them. An accessor keeps its functions in the
/// property's slot, its getter alone (`SLOT_GETTER`) or its getter and setter as one pair
/// cell (`SLOT_ACCESSOR_PAIR`), so its shape names no function and every object defining the
/// same keys shares it. A lone setter is rare among shapes and lives in
/// `Vm::shape_accessors`, which `accessors` indexes, so every shape stays small.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::vm) struct ShapeAttributes {
    pub(in crate::vm) writable: bool,
    pub(in crate::vm) enumerable: bool,
    pub(in crate::vm) configurable: bool,
    pub(in crate::vm) accessor: bool,
    pub(in crate::vm) accessors: u32,
}

/// The attributes a data property is created with. Its `Add` transition records them, so a
/// property created non-enumerable (as builtin methods are) costs no second, `Descriptor`
/// shape.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct DataAttributes {
    pub writable: bool,
    pub enumerable: bool,
    pub configurable: bool,
}

/// What an add can share across objects. A function is held by the new slot,
/// never by the transition. Table-backed accessors require a descriptor.
/// The low three bits of data adds retain the snapshot and hash encoding.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(in crate::vm) struct AddAttributes(u8);

impl AddAttributes {
    const WRITABLE_OR_PAIR: u8 = 1;
    const ENUMERABLE: u8 = 2;
    const CONFIGURABLE: u8 = 4;
    const ACCESSOR: u8 = 8;

    fn flags(enumerable: bool, configurable: bool) -> u8 {
        (u8::from(enumerable) * Self::ENUMERABLE) | (u8::from(configurable) * Self::CONFIGURABLE)
    }

    pub(in crate::vm) fn data(data: DataAttributes) -> Self {
        Self(u8::from(data.writable) | Self::flags(data.enumerable, data.configurable))
    }

    pub(in crate::vm) fn of(attributes: ShapeAttributes) -> Option<Self> {
        if let Some(data) = attributes.data() {
            return Some(Self::data(data));
        }
        if !attributes.accessor
            || attributes.writable
            || !(attributes.slot_getter() || attributes.slot_accessor_pair())
        {
            return None;
        }
        Some(Self(
            Self::ACCESSOR
                | u8::from(attributes.slot_accessor_pair())
                | Self::flags(attributes.enumerable, attributes.configurable),
        ))
    }

    pub(in crate::vm) const fn shape(self) -> ShapeAttributes {
        let accessor = self.0 & Self::ACCESSOR != 0;
        let bit = self.0 & Self::WRITABLE_OR_PAIR != 0;
        ShapeAttributes {
            writable: !accessor && bit,
            enumerable: self.0 & Self::ENUMERABLE != 0,
            configurable: self.0 & Self::CONFIGURABLE != 0,
            accessor,
            accessors: match (accessor, bit) {
                (false, _) => NO_SHAPE_ACCESSORS,
                (true, false) => SLOT_GETTER,
                (true, true) => SLOT_ACCESSOR_PAIR,
            },
        }
    }

    pub(in crate::vm) fn bits(self) -> u8 {
        self.0
    }

    const MASK: u8 = Self::ACCESSOR | Self::CONFIGURABLE | Self::ENUMERABLE | Self::WRITABLE_OR_PAIR;

    pub(in crate::vm) const fn from_bits(bits: u8) -> Self {
        Self(bits & Self::MASK)
    }

    /// Specialize the descriptor projection over every encoding once. Both
    /// snapshot decoding and construction use this same four-bit domain.
    pub(in crate::vm) fn facts(self) -> ShapeFacts {
        const COUNT: usize = AddAttributes::MASK as usize + 1;
        const TABLE: [ShapeFacts; COUNT] = {
            let mut facts = [ShapeFacts(0); COUNT];
            let mut i = 0;
            while i < COUNT {
                facts[i] = ShapeFacts::of_attributes(AddAttributes::from_bits(i as u8).shape());
                i += 1;
            }
            facts
        };
        TABLE[self.bits() as usize]
    }
}

impl Hash for DataAttributes {
    fn hash<H: Hasher>(&self, state: &mut H) {
        AddAttributes::data(*self).hash(state);
    }
}

impl DataAttributes {
    /// `attributes` when they describe a data property.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn of(attributes: PropertyAttributes) -> Option<Self> {
        (!attributes.accessor).then_some(Self {
            writable: attributes.writable,
            enumerable: attributes.enumerable,
            configurable: attributes.configurable,
        })
    }
}

pub(in crate::vm) const DEFAULT_DATA_ATTRIBUTES: DataAttributes = DataAttributes {
    writable: true,
    enumerable: true,
    configurable: true,
};

/// The attributes of a function's own `length` and `name`.
pub(in crate::vm) const FUNCTION_INFO_ATTRIBUTES: DataAttributes = DataAttributes {
    writable: false,
    enumerable: false,
    configurable: true,
};

/// `ShapeAttributes::accessors` of attributes with neither getter nor setter.
pub(in crate::vm) const NO_SHAPE_ACCESSORS: u32 = u32::MAX;

/// `ShapeAttributes::accessors` of an accessor with a getter and no setter: the getter is the
/// property's slot value. Re-exports (`__createBinding`, `__export`, Babel's interop getters)
/// define these by the thousand, each with its own getter.
pub(in crate::vm) const SLOT_GETTER: u32 = u32::MAX - 1;

/// `ShapeAttributes::accessors` of an accessor with both a getter and a setter: the slot
/// holds a `Cell::AccessorPair` of them. An object literal's `get x() {}` and `set x(v) {}` make a pair of their own on every object (Zod's
/// parse results); in the shape's accessor table each would give its object a shape of its
/// own, which no field cache could keep.
pub(in crate::vm) const SLOT_ACCESSOR_PAIR: u32 = u32::MAX - 2;

/// A shape-held accessor property's getter and setter.
pub(in crate::vm) type ShapeAccessors = (Option<Value>, Option<Value>);

impl ShapeAttributes {
    /// `attributes` for a shape, appending its accessor functions to `accessors`.
    /// A `SLOT_GETTER` or `SLOT_ACCESSOR_PAIR` record leaves storing the getter, or the pair
    /// cell, in the slot to the caller (`Vm::slot_accessor_value`).
    pub(in crate::vm) fn record(
        attributes: PropertyAttributes,
        accessors: &mut Vec<ShapeAccessors>,
    ) -> Self {
        let index = match (attributes.getter, attributes.setter) {
            (None, None) => NO_SHAPE_ACCESSORS,
            (Some(_), None) if attributes.accessor => SLOT_GETTER,
            (Some(_), Some(_)) if attributes.accessor => SLOT_ACCESSOR_PAIR,
            (getter, setter) => {
                accessors.push((getter, setter));
                u32::try_from(accessors.len() - 1).expect("shape accessor table exhausted")
            }
        };
        Self {
            writable: attributes.writable,
            enumerable: attributes.enumerable,
            configurable: attributes.configurable,
            accessor: attributes.accessor,
            accessors: index,
        }
    }

    /// These attributes as a data property's, which its add transition can carry.
    pub(in crate::vm) fn data(self) -> Option<DataAttributes> {
        (!self.accessor && self.accessors == NO_SHAPE_ACCESSORS).then_some(DataAttributes {
            writable: self.writable,
            enumerable: self.enumerable,
            configurable: self.configurable,
        })
    }

    /// These attributes, their table accessors recorded anew from `old` into `accessors`.
    pub(in crate::vm) fn rehomed(
        self,
        old: &[ShapeAccessors],
        accessors: &mut Vec<ShapeAccessors>,
    ) -> Self {
        if !self.table_accessors() {
            return self;
        }
        accessors.push(self.functions(old, || (None, None)));
        Self {
            accessors: u32::try_from(accessors.len() - 1).expect("shape accessor table exhausted"),
            ..self
        }
    }

    /// Whether the property's slot holds its getter.
    pub(in crate::vm) const fn slot_getter(self) -> bool {
        self.accessors == SLOT_GETTER
    }

    /// Whether the property's slot holds the pair cell of its getter and setter.
    pub(in crate::vm) const fn slot_accessor_pair(self) -> bool {
        self.accessors == SLOT_ACCESSOR_PAIR
    }

    /// Whether the property's slot holds its accessor functions rather than a value: a getter
    /// (`SLOT_GETTER`) or a pair cell (`SLOT_ACCESSOR_PAIR`).
    pub(in crate::vm) fn slot_accessors(self) -> bool {
        self.slot_getter() || self.slot_accessor_pair()
    }

    /// Whether `Vm::shape_accessors` holds this property's functions.
    pub(in crate::vm) const fn table_accessors(self) -> bool {
        !matches!(
            self.accessors,
            NO_SHAPE_ACCESSORS | SLOT_GETTER | SLOT_ACCESSOR_PAIR
        )
    }

    /// The accessor functions; `slot` gives those the property's slot holds
    /// (`slot_accessors`, `Vm::slot_held_accessors`).
    pub(in crate::vm) fn functions(
        self,
        accessors: &[ShapeAccessors],
        slot: impl FnOnce() -> ShapeAccessors,
    ) -> ShapeAccessors {
        if self.slot_accessors() {
            return slot();
        }
        accessors
            .get(self.accessors as usize)
            .copied()
            .unwrap_or((None, None))
    }

    pub(in crate::vm) fn attributes(
        self,
        accessors: &[ShapeAccessors],
        slot: impl FnOnce() -> ShapeAccessors,
    ) -> PropertyAttributes {
        let (getter, setter) = self.functions(accessors, slot);
        PropertyAttributes {
            writable: self.writable,
            enumerable: self.enumerable,
            configurable: self.configurable,
            accessor: self.accessor,
            getter,
            setter,
        }
    }
}

impl ShapeTransition {
    #[inline]
    pub(in crate::vm) fn cache_key(self) -> Option<ShapeTransitionKey> {
        match self {
            Self::FunctionName { name } => Some(ShapeTransitionKey::FunctionName(name)),
            Self::FunctionNameReconfigured => Some(ShapeTransitionKey::FunctionNameReconfigured),
            Self::FunctionLengthReconfigured => {
                Some(ShapeTransitionKey::FunctionLengthReconfigured)
            }
            Self::Constructed {
                constructor,
                new_target_is_base,
            } => Some(ShapeTransitionKey::Constructed(
                constructor,
                new_target_is_base,
            )),
            Self::Add {
                key, attributes, ..
            } => Some(ShapeTransitionKey::Add(key, attributes)),
            // The transition table outlives individual properties. Never put
            // accessor values in a key, where they would become strong roots.
            Self::Descriptor { slot, attributes } if !attributes.table_accessors() => {
                Some(ShapeTransitionKey::Descriptor { slot, attributes })
            }
            Self::Delete { key, .. } if key.gc_value().is_none() => {
                Some(ShapeTransitionKey::Delete(key))
            }
            Self::Root
            | Self::Delete { .. }
            | Self::Vacant
            | Self::Descriptor { .. }
            | Self::Dictionary { .. } => None,
        }
    }
}

/// Constructor layouts `instanceof` remembers (`Vm::instanceof_constructor_layouts`), and the
/// parent constructors proved to inherit the native `@@hasInstance`
/// (`Vm::instanceof_inheriting_holders`): a power of two that holds the constructors a
/// program's `instanceof` sites test (`Uint8Array`, `Buffer`, `Array`, `Map`,
/// `ReadableStream`, `Headers`, `Error`, a framework's classes) without evicting one another.
pub(crate) const INSTANCEOF_CONSTRUCTOR_LAYOUTS: usize = 16;

#[quench_macros::test_visible]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DictionaryTrigger {
    PropertyCount,
    DeletionPattern,
    PrototypeUse,
    /// A module namespace starts in dictionary mode, so no ordinary object shares its shape
    /// and a field cache hit, which only records non-dictionary shapes, proves an ordinary
    /// receiver.
    ModuleNamespace,
}

impl DictionaryTrigger {}
