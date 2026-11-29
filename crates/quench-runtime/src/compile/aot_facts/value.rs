//! The facts the closed-world analyses carry: what a register holds, and which binding a write
//! reaches.

use crate::typed_ir::{Representation, Type};

/// A binding: a global name (by atom), or a slot of the environment or frame of `owner`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Key {
    Global(u32),
    Slot { owner: u32, slot: u16 },
    /// The named property `atom` of any object: every store of that name, wherever it lands.
    Member(u32),
    /// A method `atom` stored on class `class`'s static object (`instance: false`) or its prototype.
    MemberOn { class: u32, instance: bool, atom: u32 },
    /// The value function `0` returns: every return it makes (`types`).
    Return(u32),
    /// The elements of the arrays field `0` holds: every indexed store through a read of that field (`types`).
    Element(u32),
    /// The elements of the array an allocation at `pc` of `0` makes (`types`).
    Array { function: u32, pc: u32 },
    /// The elements of the array local `slot` of `owner` holds (`types`).
    SlotElement { owner: u32, slot: u16 },
    /// The elements of the array global `atom` holds (`types`).
    GlobalElement(u32),
}

/// Where a register's value was read from, which the census follows to the closure it names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Origin {
    /// The value the binding held when the register was loaded from it.
    Binding(Key),
    /// The value of a named property `atom` read off some object (a method read before its call).
    Member(u32),
    /// A property-key constant, by the atom its text interns to.
    Atom(u32),
    /// The `prototype` property of a function (`PrototypeBase`): the object its methods are stored
    /// on. Off a closure (`PrototypeBase::Closure`) it is the prototype of that class.
    Prototype(PrototypeBase),
    /// An instance of class `function` (`new`).
    Instance(u32),
    /// A method `atom` read on class `function`'s static object (`instance: false`) or prototype;
    /// `guess` where the class is the type solve's (`Class::One { proven: false }`), not a `new`'s.
    MemberOn { class: u32, instance: bool, atom: u32, guess: bool },
    /// An array allocated at `pc` of `function`: its element stores join by that site (`Key::Array`).
    Array { function: u32, pc: u32 },
}

/// The class an object value was constructed by (`new`): a flat lattice joined with the value's type.
/// `Never` holds no object yet (no value, or only `null`/`undefined`); `One` holds instances of one
/// class, `proven` where every one is a `new`'s own result, else the type solve's guess (a field,
/// return or element the instances were stored in); `Many` may hold anything else.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Never,
    One { class: u32, proven: bool },
    /// A closed set of classes, as a bit per function id (a program's function count is small):
    /// the receiver of a dispatch whose every arm is known. `proven` as `One`.
    Set { classes: u64, proven: bool },
    Many,
}

impl Class {
    /// The class both describe.
    pub(super) fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Never, other) | (other, Self::Never) => other,
            (Self::One { class, proven }, Self::One { class: other, proven: also }) if class == other => Self::One { class, proven: proven && also },
            // Two constructions are a closed set, not anything: the receiver of a dispatch keeps the
            // exact classes it may hold, so every class's own method stays reachable.
            (Self::One { class, proven }, Self::One { class: other, proven: also }) =>
                Self::Set { classes: (1 << class) | (1 << other), proven: proven && also },
            (Self::One { class, proven }, Self::Set { classes, proven: also }) | (Self::Set { classes, proven: also }, Self::One { class, proven }) =>
                Self::Set { classes: classes | (1 << class), proven: proven && also },
            (Self::Set { classes, proven }, Self::Set { classes: other, proven: also }) =>
                Self::Set { classes: classes | other, proven: proven && also },
            _ => Self::Many,
        }
    }

    /// The class of a value of type `ty` the analysis knows no construction of: none for a nullish value
    /// (or none yet), any otherwise.
    pub(super) fn of_type(ty: Type) -> Self {
        if ty.is_subtype(Type::NULLISH) { Self::Never } else { Self::Many }
    }

    /// The classes of a closed set, as a bit per function id; `None` for no set.
    pub const fn set(self) -> Option<u64> {
        match self { Self::Set { classes, .. } => Some(classes), _ => None }
    }

    /// The class as read back from where the solve stored it: a guess.
    pub(super) fn guessed(self) -> Self {
        match self {
            Self::One { class, .. } => Self::One { class, proven: false },
            Self::Set { classes, .. } => Self::Set { classes, proven: false },
            other => other,
        }
    }
}

/// What a `prototype` read was read off: a closure, or a binding the census resolves to one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum PrototypeBase {
    Closure(u32),
    Binding(Key),
}

/// The fixed array a value is: the type its element stores write and the length its allocation
/// proved (`None` for one that grows). A field holding only arrays carries one (`types::Types`),
/// so a read of an element takes its element type and no `any`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FixedArray {
    pub element: Type,
    pub length: Option<u32>,
    /// The classes its element stores write (`Class`), joined beside the element type.
    pub class: Class,
}

impl FixedArray {
    /// An array its allocation proved `length` elements of, none stored yet.
    pub(super) fn of(length: Option<u32>) -> Self {
        Self { element: Type::NEVER, length, class: Class::Never }
    }

    /// The array both describe: the join of their elements and classes, a length only where both fix it.
    pub(super) fn join(self, other: Self) -> Self {
        Self { element: self.element.join(other.element), length: self.length.filter(|length| Some(*length) == other.length),
            class: self.class.join(other.class) }
    }
}

/// The array a parameter takes: unknown until a call passes one, then the join of every call's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct ArrayJoin {
    known: bool,
    array: Option<FixedArray>,
}

impl ArrayJoin {
    pub(super) fn bottom() -> Self {
        Self { known: false, array: None }
    }

    /// The join of this parameter's array with an argument's: a known non-array makes it none.
    pub(super) fn join(self, incoming: Option<FixedArray>) -> Self {
        if !self.known { return Self { known: true, array: incoming }; }
        Self { known: true, array: match (self.array, incoming) { (Some(left), Some(right)) => Some(left.join(right)), _ => None } }
    }

    /// The array the parameter takes, once a call has passed one.
    pub(super) fn array(self) -> Option<FixedArray> {
        self.array
    }
}

/// What a register is known to hold at a point: its type in the one fact lattice
/// (`typed_ir::Type`: a closure's body, int32, Number, any value) and, when it was read from a
/// binding or a named property, where from.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Fact {
    pub(super) ty: Type,
    pub(super) origin: Option<Origin>,
    /// The class of the objects it may hold (`Class`), joined with `ty`.
    pub(super) class: Class,
    /// The fixed array it is, joined with the class: `None` where it may hold a non-array.
    pub(super) array: Option<FixedArray>,
    /// The constant it holds where every path holds the same Number: a length, an array's extent.
    pub(super) constant: Option<f64>,
}

impl Fact {
    /// Any value, from nowhere the census follows.
    pub(super) const UNKNOWN: Self = Self { ty: Type::ANY, origin: None, class: Class::Many, array: None, constant: None };

    /// A value of type `ty`.
    pub(super) fn of(ty: Type) -> Self {
        Self { ty, origin: None, class: Class::of_type(ty), array: None, constant: None }
    }

    /// A value of type `ty` holding objects of class `class` (`Class`).
    pub(super) fn of_class(ty: Type, class: Class) -> Self {
        Self { class, ..Self::of(ty) }
    }

    /// Any value, read from `origin`.
    pub(super) const fn from(origin: Origin) -> Self {
        Self { ty: Type::ANY, origin: Some(origin), class: Class::Many, array: None, constant: None }
    }

    /// The fixed array allocated at `pc` of `function`, whose allocation fixed `length` (or grows).
    pub(super) fn array(function: u32, pc: u32, length: Option<u32>) -> Self {
        Self { origin: Some(Origin::Array { function, pc }), array: Some(FixedArray::of(length)), ..Self::of(Type::DIRECT_OBJECT_FAMILY) }
    }

    /// The binding its element stores join: the array's site, or the field that holds it.
    pub(super) fn element_key(self) -> Option<Key> {
        match self.origin? {
            Origin::Array { function, pc } => Some(Key::Array { function, pc }),
            Origin::Binding(Key::Slot { owner, slot }) => Some(Key::SlotElement { owner, slot }),
            Origin::Binding(Key::Global(atom)) => Some(Key::GlobalElement(atom)),
            Origin::Member(atom) | Origin::MemberOn { atom, .. } => Some(Key::Element(atom)),
            _ => None,
        }
    }

    /// The host value of operation `op` (a builtin call's result).
    pub(super) fn host(op: super::host::HostOp) -> Self {
        Self::of(op.result())
    }

    /// This fact, the array `array`.
    pub(super) fn with_array(self, array: Option<FixedArray>) -> Self {
        Self { array, ..self }
    }

    /// The closure of function `function`.
    pub(super) fn closure(function: u32) -> Self {
        Self::of(Type::function_body(function))
    }

    /// The property-key constant `atom`.
    pub(super) const fn atom(atom: u32) -> Self {
        Self::from(Origin::Atom(atom))
    }

    /// An instance of class `class` (`new`): a direct object.
    pub(super) const fn instance(class: u32) -> Self {
        Self { ty: Type::DIRECT_OBJECT_FAMILY, origin: Some(Origin::Instance(class)), class: Class::One { class, proven: true }, array: None, constant: None }
    }

    /// The value of field `atom` read off some object, of type `ty` holding objects of `class`
    /// (`types::Types::field`, `types::Types::class`).
    pub(super) fn member(atom: u32, ty: Type, class: Class) -> Self {
        Self { ty, origin: Some(Origin::Member(atom)), class, array: None, constant: None }
    }

    /// The method `atom` read on class `class`'s static object (`instance: false`) or prototype,
    /// a guess where the class is the solve's (`Origin::MemberOn::guess`).
    pub(super) const fn member_on(class: u32, instance: bool, atom: u32, guess: bool) -> Self {
        Self { ty: Type::ANY, origin: Some(Origin::MemberOn { class, instance, atom, guess }), class: Class::Many, array: None, constant: None }
    }

    /// The class object `self` is: a closure's constructor (`instance: false`), or a prototype or
    /// instance of one (`instance: true`); with whether the class is the type solve's guess.
    pub(super) fn class_site(self) -> Option<(u32, bool, bool)> {
        if let Some(class) = self.ty.body_index() {
            return Some((class, false, false));
        }
        match self.origin {
            Some(Origin::Prototype(PrototypeBase::Closure(class)) | Origin::Instance(class)) => Some((class, true, false)),
            _ => match self.class {
                Class::One { class, proven } => Some((class, true, !proven)),
                _ => None,
            },
        }
    }

    /// The atom `self` is the property-key constant of, if it is one.
    pub(super) fn atom_key(self) -> Option<u32> {
        match self.origin? {
            Origin::Atom(atom) => Some(atom),
            _ => None,
        }
    }

    pub(super) fn is_number(self) -> bool {
        self.ty != Type::NEVER && self.ty.is_subtype(Type::NUMBER)
    }

    /// The fact both describe: the join of their types, from the origin both share.
    pub(super) fn join(self, other: Self) -> Self {
        Self { ty: self.ty.join(other.ty), origin: if self.origin == other.origin { self.origin } else { None }, class: self.class.join(other.class),
            array: match (self.array, other.array) { (Some(array), Some(other)) => Some(array.join(other)), _ => None },
            constant: if self.constant == other.constant { self.constant } else { None } }
    }

    /// The fact of the Number `value`: an int32 unless it is not one, or is `-0`.
    pub(super) fn number(value: f64) -> Self {
        Self { constant: Some(value), ..Self::of(if crate::value::exact_int32(value).is_some() { Type::INT32 } else { Type::NUMBER }) }
    }

    /// The representation a register holding this fact at every point has.
    pub(super) fn representation(self) -> Option<Representation> {
        [Representation::Int32, Representation::Float64].into_iter().find(|representation| representation.accepts(self.ty))
    }
}
