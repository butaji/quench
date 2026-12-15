//! Compact types of slot contents, joined by every store before it lands (`ValueArena::owner_types`).
use super::{LayoutSet, Type, TypeKind};
use crate::{Value, ValueType};
use quench_edge::{SlotClass, class_of, slot_class};
use quench_edge::ShapeId;
use quench_rows::Lattice;

/// The runtime's slot types are the edge's slot classes, number for number.
const _: () = {
    assert!(SlotType::ALL.len() == 13);
    assert!(SlotType::None as u8 == slot_class::NONE);
    assert!(SlotType::Int32 as u8 == slot_class::INT32);
    assert!(SlotType::Number as u8 == slot_class::NUMBER);
    assert!(SlotType::Null as u8 == slot_class::NULL);
    assert!(SlotType::Undefined as u8 == slot_class::UNDEFINED);
    assert!(SlotType::Nullish as u8 == slot_class::NULLISH);
    assert!(SlotType::DirectObject as u8 == slot_class::DIRECT_OBJECT);
    assert!(SlotType::DirectObjectOrNull as u8 == slot_class::DIRECT_OBJECT_OR_NULL);
    assert!(SlotType::DirectObjectOrUndefined as u8 == slot_class::DIRECT_OBJECT_OR_UNDEFINED);
    assert!(SlotType::DirectObjectOrNullish as u8 == slot_class::DIRECT_OBJECT_OR_NULLISH);
    assert!(SlotType::String as u8 == slot_class::STRING);
    assert!(SlotType::Boolean as u8 == slot_class::BOOLEAN);
    assert!(SlotType::Tagged as u8 == slot_class::TAGGED);
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SlotType {
    None,
    Int32,
    Number,
    Null,
    Undefined,
    Nullish,
    DirectObject,
    DirectObjectOrNull,
    DirectObjectOrUndefined,
    DirectObjectOrNullish,
    String,
    Boolean,
    Tagged,
}

impl SlotType {
    pub const ALL: &'static [Self] = &[
        Self::None,
        Self::Int32,
        Self::Number,
        Self::Null,
        Self::Undefined,
        Self::Nullish,
        Self::DirectObject,
        Self::DirectObjectOrNull,
        Self::DirectObjectOrUndefined,
        Self::DirectObjectOrNullish,
        Self::String,
        Self::Boolean,
        Self::Tagged,
    ];

    /// `from_type(Type::immediate(value))`, read straight off the value's exact class: writes call it.
    #[inline(always)]
    pub fn of(value: Value) -> Self {
        Self::from_class(*class_of(value.to_bits()).fact())
    }

    /// The slot type of an edge class (`SlotType::ALL` is in discriminant order).
    #[inline(always)]
    pub(crate) fn from_class(class: SlotClass) -> Self {
        Self::ALL[usize::from(class.0)]
    }

    /// The edge class this slot type is.
    #[inline(always)]
    pub(crate) fn edge_class(self) -> SlotClass {
        SlotClass(self as u8)
    }

    pub fn from_type(ty: Type) -> Self {
        let ty = ty.without_object_shape().machine();
        match ty.kind() {
            TypeKind::Int(_) => Self::Int32,
            TypeKind::DirectObjectFamily => Self::DirectObject,
            TypeKind::NullableDirectObjectFamily(bits) => Self::nullable_direct_object(bits),
            _ => Self::from_scalar_type(ty),
        }
    }

    fn from_scalar_type(ty: Type) -> Self {
        match ty {
            _ if ty == Type::NEVER => Self::None,
            _ if ty == Type::NUMBER => Self::Number,
            _ if ty == Type::language(ValueType::Null) => Self::Null,
            _ if ty == Type::language(ValueType::Undefined) => Self::Undefined,
            _ if ty == Type::NULLISH => Self::Nullish,
            _ if ty == Type::language(ValueType::String) => Self::String,
            _ if ty == Type::language(ValueType::Boolean) => Self::Boolean,
            _ => Self::Tagged,
        }
    }

    pub fn ty(self) -> Type {
        match self {
            Self::None => Type::NEVER,
            Self::Int32 => Type::INT32,
            Self::Number => Type::NUMBER,
            Self::Null => Type::language(ValueType::Null),
            Self::Undefined => Type::language(ValueType::Undefined),
            Self::Nullish => Type::NULLISH,
            _ => self.ty_of_object_or_string(),
        }
    }

    fn ty_of_object_or_string(self) -> Type {
        match self {
            Self::DirectObject => Type::DIRECT_OBJECT_FAMILY,
            Self::DirectObjectOrNull => {
                Type::DIRECT_OBJECT_FAMILY.join(Type::language(ValueType::Null))
            }
            Self::DirectObjectOrUndefined => {
                Type::DIRECT_OBJECT_FAMILY.join(Type::language(ValueType::Undefined))
            }
            Self::DirectObjectOrNullish => Type::DIRECT_OBJECT_FAMILY.join(Type::NULLISH),
            Self::String => Type::language(ValueType::String),
            Self::Boolean => Type::language(ValueType::Boolean),
            Self::Tagged => Type::ANY,
            Self::None
            | Self::Int32
            | Self::Number
            | Self::Null
            | Self::Undefined
            | Self::Nullish => {
                unreachable!("scalar slot types are typed by `ty`")
            }
        }
    }

    /// The direct-object-or-nullish family named by its nullable bits.
    fn nullable_direct_object(bits: u16) -> Self {
        if Some(bits) == Type::language(ValueType::Null).language_bits() {
            Self::DirectObjectOrNull
        } else if Some(bits) == Type::language(ValueType::Undefined).language_bits() {
            Self::DirectObjectOrUndefined
        } else {
            Self::DirectObjectOrNullish
        }
    }

    /// Whether this representation already holds `value`'s class: `join(of(value)) == self`
    /// with no class computed or joined, so a store into a slot that holds its class pays one
    /// test, and only a widening store joins (`ValueArena::note_exact_slot_word`).
    #[inline(always)]
    pub(crate) fn admits(self, value: Value) -> bool {
        match self {
            Self::Tagged => true,
            Self::None => false,
            Self::Int32 => value.as_int().is_some(),
            Self::Number => value.as_number().is_some(),
            Self::String => value.direct_string_index().is_some(),
            Self::Boolean => value.as_bool().is_some(),
            Self::Null
            | Self::Undefined
            | Self::Nullish
            | Self::DirectObject
            | Self::DirectObjectOrNull
            | Self::DirectObjectOrUndefined
            | Self::DirectObjectOrNullish => {
                (CLASSES[self as usize] & non_numbers_class(value)) != 0
            }
        }
    }

    pub(crate) fn label(self) -> &'static str {
        LABELS[self as usize]
    }
}

/// The slot types are the lattice of value classes: `join` is the class union, `meet` the classes both hold. `Tagged`
/// (any other value) is the top, `None` (no value) the bottom.
impl Lattice for SlotType {
    const TOP: Self = Self::Tagged;
    const BOTTOM: Self = Self::None;

    fn join(self, other: Self) -> Self {
        if self == other {
            return self;
        }
        Self::of_classes(CLASSES[self as usize] | CLASSES[other as usize])
    }

    fn meet(self, other: Self) -> Self {
        match (self, other) {
            (Self::Tagged, other) | (other, Self::Tagged) => other,
            _ => Self::of_classes(CLASSES[self as usize] & CLASSES[other as usize]),
        }
    }
}

impl SlotType {
    /// The slot type whose value classes are `classes`: the one that names every class of the set and no other. A set
    /// that mixes with nothing (strings, booleans, other values) names its own type.
    #[inline(always)]
    fn of_classes(classes: u8) -> Self {
        match classes {
            STRING => Self::String,
            BOOLEAN => Self::Boolean,
            _ if classes & (STRING | BOOLEAN | OTHER) != 0 => Self::Tagged,
            _ => match (classes & NUMBERS, classes >> NUMBER_CLASS_BITS) {
                (0, rest @ 0..NON_NUMBER_CLASS_COUNT) => NON_NUMBERS[usize::from(rest)],
                (INT32, 0) => Self::Int32,
                (_, 0) => Self::Number,
                _ => Self::Tagged,
            },
        }
    }
}

/// The referents form a lattice: `Unseen` is the bottom and `Mixed` the top. `join` widens a referent to the layouts both
/// hold, or to their shape past `LayoutSet::CAPACITY`; `meet` keeps the layouts both hold of one shape.
impl Lattice for Referent {
    const TOP: Self = Self::Mixed;
    const BOTTOM: Self = Self::Unseen;

    fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unseen, other) | (other, Self::Unseen) => other,
            (left, right) if left == right => left,
            (
                Self::Layouts { layouts, shape },
                Self::Layouts {
                    layouts: other,
                    shape: other_shape,
                },
            ) if shape == other_shape => {
                Self::with_layouts(layouts.join(other), shape)
            }
            (
                Self::Layouts { shape, .. } | Self::Shape(shape),
                Self::Layouts { shape: other, .. } | Self::Shape(other),
            ) if shape == other => Self::Shape(shape),
            _ => Self::Mixed,
        }
    }

    fn meet(self, other: Self) -> Self {
        match (self, other) {
            (Self::Unseen, _) | (_, Self::Unseen) => Self::Unseen,
            (Self::Mixed, other) | (other, Self::Mixed) => other,
            (left, right) if left == right => left,
            (
                Self::Layouts { layouts, shape },
                Self::Layouts {
                    layouts: other,
                    shape: other_shape,
                },
            ) if shape == other_shape => {
                let layouts = layouts.meet(other);
                if layouts.is_empty() { Self::Unseen } else { Self::Layouts { layouts, shape } }
            }
            (Self::Layouts { layouts, shape }, Self::Shape(other))
            | (Self::Shape(other), Self::Layouts { layouts, shape })
                if shape == other =>
            {
                Self::Layouts { layouts, shape }
            }
            _ => Self::Unseen,
        }
    }
}

/// The exact referent every value a slot holds names, joined beside its `SlotType`: the layouts and
/// shape of a direct object. The shape alone once the layouts of one shape join past `LayoutSet::CAPACITY`.
/// `Mixed` once referents of different shapes join.
///
/// A reader that relies on `Shape(S)` or `Layouts { shape: S, .. }` must also hold a shape-departure
/// dependency on `S` (`record_shape`): an object in the slot changing shape or layout is no store
/// into the slot. A reader that relies on a layout set (`SlotDependency::layout`) holds that dependency
/// too, since a layout change keeps the shape (`Object::note_shape_layout_change`).
#[derive(Clone, Copy, PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub enum Referent {
    /// No store has joined a referent yet.
    Unseen,
    /// Every value is a direct object of one of `layouts`, whose shape is `shape`.
    Layouts { layouts: LayoutSet, shape: ShapeId },
    Shape(ShapeId),
    Mixed,
}

impl Referent {
    /// The referent of `layouts` direct objects of `shape`: the shape alone where the layouts are `Many` (unknown).
    fn with_layouts(layouts: LayoutSet, shape: ShapeId) -> Self {
        match layouts {
            LayoutSet::Many => Self::Shape(shape),
            LayoutSet::Set { .. } => Self::Layouts { layouts, shape },
        }
    }

    /// The referent a store of a value of `class` joins without reading the heap: `Mixed` where the
    /// class holds direct objects, whose shapes the arena cannot read, and `Unseen` otherwise.
    #[inline(always)]
    pub(crate) fn unread_class(class: SlotType) -> Self {
        if CLASSES[class as usize] & DIRECT_OBJECT != 0 {
            Self::Mixed
        } else {
            Self::Unseen
        }
    }
}

/// A slot's recorded type and referent: every value the slot holds is of `class`, and where the
/// class is `DirectObject`, of the one shape the referent names.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SlotObservation {
    class: SlotType,
    referent: Referent,
}

impl SlotObservation {
    pub(crate) fn new(class: SlotType, referent: Referent) -> Self {
        Self { class, referent }
    }

    pub(crate) fn class(self) -> SlotType {
        self.class
    }

    pub(crate) fn referent(self) -> Referent {
        self.referent
    }

    /// The type of the slot's values: `Type::direct_object(S)` where every one is a direct object of
    /// shape `S`, and the class's type otherwise.
    pub fn ty(self) -> Type {
        match self.referent {
            Referent::Layouts { shape, .. } | Referent::Shape(shape)
                if self.class == SlotType::DirectObject =>
            {
                Type::direct_object(shape)
            }
            Referent::Unseen | Referent::Layouts { .. } | Referent::Shape(_) | Referent::Mixed => {
                self.class.ty()
            }
        }
    }

    /// The layouts every value of the slot may have, where every one is a direct object of one of them.
    pub fn layout(self) -> Option<LayoutSet> {
        match self.referent {
            Referent::Layouts { layouts, .. } if self.class == SlotType::DirectObject => Some(layouts),
            Referent::Unseen | Referent::Layouts { .. } | Referent::Shape(_) | Referent::Mixed => None,
        }
    }
}

/// The label of each slot type, by discriminant (declaration order).
const LABELS: [&str; 13] = [
    "no_live_object",
    "int32",
    "number",
    "null",
    "undefined",
    "nullish",
    "direct_object",
    "direct_object_or_null",
    "direct_object_or_undefined",
    "direct_object_or_nullish",
    "string",
    "boolean",
    "tagged",
];

/// Each type's value classes, by discriminant: int32 and other numbers (the low two bits), then
/// null, undefined and direct objects (the bits `NON_NUMBERS` indexes), then the classes that mix
/// with nothing: strings, booleans and any other value.
const INT32: u8 = 1;
const NUMBERS: u8 = 3;
/// The low bits of a class set that hold the number classes; the rest hold the non-numbers.
const NUMBER_CLASS_BITS: u32 = NUMBERS.count_ones();
const NULL: u8 = 4;
const UNDEFINED: u8 = 8;
const DIRECT_OBJECT: u8 = 16;
const STRING: u8 = 32;
const BOOLEAN: u8 = 64;
const OTHER: u8 = 128;
const CLASSES: [u8; 13] = [
    0,
    INT32,
    NUMBERS,
    NULL,
    UNDEFINED,
    NULL | UNDEFINED,
    DIRECT_OBJECT,
    DIRECT_OBJECT | NULL,
    DIRECT_OBJECT | UNDEFINED,
    DIRECT_OBJECT | NULL | UNDEFINED,
    STRING,
    BOOLEAN,
    OTHER,
];
/// The type of a union of null (1), undefined (2) and direct objects (4), indexed by it.
const NON_NUMBERS: [SlotType; 8] = [
    SlotType::None,
    SlotType::Null,
    SlotType::Undefined,
    SlotType::Nullish,
    SlotType::DirectObject,
    SlotType::DirectObjectOrNull,
    SlotType::DirectObjectOrUndefined,
    SlotType::DirectObjectOrNullish,
];
/// The codes `NON_NUMBERS` indexes: every union of null, undefined and direct objects.
const NON_NUMBER_CLASS_COUNT: u8 = NON_NUMBERS.len() as u8;

/// The null, undefined or direct-object class `value` holds, as its `CLASSES` bit; zero for any
/// other value.
#[inline]
fn non_numbers_class(value: Value) -> u8 {
    if value.is_null() {
        NULL
    } else if value.is_undefined() {
        UNDEFINED
    } else if value.direct_object_index().is_some() {
        DIRECT_OBJECT
    } else {
        0
    }
}

const _: () = assert!(std::mem::size_of::<SlotType>() == std::mem::size_of::<u8>());
const _: () = assert!(CLASSES.len() == SlotType::ALL.len());

#[cfg(test)]
mod tests;
