//! The semantic type lattice: a `Type` is a set of language types, refined by an integer range,
//! a direct-object shape, or a function identity or body. Pure order and data, with no heap or VM
//! behind it: the runtime's `typed_ir` re-exports it, and the b-jit stencils mount `types.rs`
//! so both tiers fold the same facts.
use super::{IntRange, ValueType};
use crate::id::ShapeId;
use crate::lattice::Lattice;

/// One authority for a semantic type. Refined cases determine their language
/// bits; storing those bits alongside the payload would duplicate the fact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TypeKind {
    Language(u16),
    Int(IntRange),
    DirectObjectFamily,
    NullableDirectObjectFamily(u16),
    DirectObjectShape { shape: ShapeId, nullish: u16 },
    /// The raw word of the function identity the runtime admitted (`Value`'s bits).
    FunctionIdentity(u64),
    FunctionBody(u32),
}

/// Every language type: the set `Type::ANY` holds, and the declared set of a type with no
/// closed set of language types.
pub const ANY_LANGUAGES: u16 = u16::MAX;

/// A set of language types as a bit map: bit `kind as u16` names `kind`. The one owner of the
/// bit map that `Type::language`, `Type::languages` and declared TypeScript types share.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
#[repr(transparent)]
pub struct Languages(pub u16);

impl Languages {
    pub const EMPTY: Self = Self(0);

    /// The set holding only `kind`.
    #[inline]
    pub const fn of(kind: ValueType) -> Self {
        Self(1 << kind as u16)
    }

    #[inline]
    pub const fn bits(self) -> u16 {
        self.0
    }

    #[inline]
    pub const fn from_bits(bits: u16) -> Self {
        Self(bits)
    }

    #[inline(always)]
    pub const fn contains(self, kind: ValueType) -> bool {
        self.0 & Self::of(kind).0 != 0
    }

    #[inline]
    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl core::ops::BitOr for Languages {
    type Output = Self;

    fn bitor(self, other: Self) -> Self {
        self.union(other)
    }
}

/// A set of language types is a lattice by bit order: `join` is the union, `meet` the intersection.
impl Lattice for Languages {
    const TOP: Self = Self(ANY_LANGUAGES);
    const BOTTOM: Self = Self::EMPTY;

    fn join(self, other: Self) -> Self {
        self.union(other)
    }

    fn meet(self, other: Self) -> Self {
        Self(self.0 & other.0)
    }
}

/// The language bit of `kind` in a language set: `Languages::of(kind).bits()`.
#[inline(always)]
pub const fn language_bit(kind: ValueType) -> u16 {
    Languages::of(kind).bits()
}

/// A set of language types, with an optional semantic refinement.
/// Reserved bits in ANY also cover internal markers: a TDZ/hole is not Number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Type(pub(super) TypeKind);

impl Type {
    /// The semantic kind this type is, the one authority for its cases.
    pub const fn kind(self) -> TypeKind {
        self.0
    }

    pub const NEVER: Self = Self(TypeKind::Language(0));
    pub const ANY: Self = Self(TypeKind::Language(ANY_LANGUAGES));
    pub const NULLISH: Self = Self(TypeKind::Language(
        Languages::of(ValueType::Null)
            .union(Languages::of(ValueType::Undefined))
            .bits(),
    ));
    /// The types whose values name no heap record (a Number, a Boolean, `null`, `undefined`):
    /// the tag layout's non-reference words, which a store writes with no barrier.
    pub const IMMEDIATE: Self = Self(TypeKind::Language(
        Languages::of(ValueType::Number)
            .union(Languages::of(ValueType::Boolean))
            .union(Languages::of(ValueType::Null))
            .union(Languages::of(ValueType::Undefined))
            .bits(),
    ));
    pub const UNDEFINED: Self = Self::language(ValueType::Undefined);
    pub const NUMBER: Self = Self::language(ValueType::Number);
    /// The integers of the whole int32 span, the widest range an int32-represented value holds.
    pub const INT32: Self = Self(TypeKind::Int(IntRange::FULL));
    /// The canonical direct-object tag only: no object-table range, base,
    /// shape or storage permission follows from this refinement.
    pub const DIRECT_OBJECT_FAMILY: Self = Self(TypeKind::DirectObjectFamily);
    /// A direct object or `null`: what a field every store of which writes an object or `null` holds
    /// (`compile::aot_facts::types`), `DIRECT_OBJECT_FAMILY.join(Null)` as a constant a stencil names.
    pub const NULLABLE_DIRECT_OBJECT: Self = Self(TypeKind::NullableDirectObjectFamily(
        language_bit(ValueType::Null),
    ));

    /// The values of this type whose language type is among `bits`: what a test that excluded the
    /// other language types (a `!= null` that went the other way) leaves of it.
    pub fn retain_languages(self, bits: u16) -> Self {
        let object = bits & language_bit(ValueType::Object) != 0;
        let kept = |nullish: u16| nullish & bits;
        let number = bits & language_bit(ValueType::Number) != 0;
        let function = bits & language_bit(ValueType::Function) != 0;
        match self.0 {
            TypeKind::Language(kinds) => Self(TypeKind::Language(kinds & bits)),
            TypeKind::Int(_) => if number { self } else { Self::NEVER },
            TypeKind::DirectObjectFamily => if object { self } else { Self::NEVER },
            TypeKind::NullableDirectObjectFamily(nullish) | TypeKind::DirectObjectShape { nullish, .. }
                if !object => Self::languages(kept(nullish)),
            TypeKind::NullableDirectObjectFamily(nullish) => match kept(nullish) {
                0 => Self::DIRECT_OBJECT_FAMILY,
                nullish => Self(TypeKind::NullableDirectObjectFamily(nullish)),
            },
            TypeKind::DirectObjectShape { shape, nullish } => {
                Self(TypeKind::DirectObjectShape { shape, nullish: kept(nullish) })
            }
            TypeKind::FunctionIdentity(_) | TypeKind::FunctionBody(_) => {
                if function { self } else { Self::NEVER }
            }
        }
    }

    /// The language types this one's language types leave out, where it is a set of them.
    #[inline(always)]
    pub const fn complement_languages(self) -> Self {
        match self.0 {
            TypeKind::Language(kinds) => Self(TypeKind::Language(!kinds)),
            TypeKind::Int(_)
            | TypeKind::DirectObjectFamily
            | TypeKind::NullableDirectObjectFamily(_)
            | TypeKind::DirectObjectShape { .. }
            | TypeKind::FunctionIdentity(_)
            | TypeKind::FunctionBody(_) => Self::ANY,
        }
    }

    /// The bits of this type where it is a set of language types.
    #[inline(always)]
    pub const fn language_bits(self) -> Option<u16> {
        match self.0 {
            TypeKind::Language(kinds) => Some(kinds),
            TypeKind::Int(_)
            | TypeKind::DirectObjectFamily
            | TypeKind::NullableDirectObjectFamily(_)
            | TypeKind::DirectObjectShape { .. }
            | TypeKind::FunctionIdentity(_)
            | TypeKind::FunctionBody(_) => None,
        }
    }

    #[inline(always)]
    pub const fn language(kind: ValueType) -> Self {
        Self(TypeKind::Language(language_bit(kind)))
    }

    /// The set of language types `bits` names (`language` bits, joined): a declared type
    /// (`Function::declared_parameters`).
    #[inline]
    pub const fn languages(bits: u16) -> Self {
        Self(TypeKind::Language(bits))
    }

    // Inlined so a stage's constant fact (`Type::ANY` in the interpreter's own store,
    // `staged::store::own_store`) folds its gate tests away instead of calling here per store.
    #[inline(always)]
    pub(super) const fn kinds(self) -> u16 {
        match self.0 {
            TypeKind::Language(kinds) => kinds,
            TypeKind::Int(_) => language_bit(ValueType::Number),
            TypeKind::DirectObjectFamily => language_bit(ValueType::Object),
            TypeKind::DirectObjectShape { nullish, .. } => {
                language_bit(ValueType::Object) | nullish
            }
            TypeKind::NullableDirectObjectFamily(nullish) => {
                language_bit(ValueType::Object) | nullish
            }
            TypeKind::FunctionIdentity(_) | TypeKind::FunctionBody(_) => {
                language_bit(ValueType::Function)
            }
        }
    }

    /// A direct native object record whose family, range and exact shape were
    /// proved on every incoming edge.
    /// This fact lasts only within a layout-preserving, no-safepoint region;
    /// feedback alone and canonical tagged bits cannot establish it.
    #[inline]
    pub const fn direct_object(shape: ShapeId) -> Self {
        Self(TypeKind::DirectObjectShape { shape, nullish: 0 })
    }

    #[inline(always)]
    pub const fn is_direct_object_family(self) -> bool {
        matches!(
            self.0,
            TypeKind::DirectObjectFamily | TypeKind::DirectObjectShape { nullish: 0, .. }
        )
    }

    /// Nullish alternatives of a refined direct-object union. This never
    /// implies record range, heap ownership, shape or physical storage.
    pub(crate) fn direct_family_nullish(self) -> Option<u16> {
        match self.0 {
            TypeKind::DirectObjectFamily => Some(0),
            TypeKind::DirectObjectShape { nullish, .. } => Some(nullish),
            TypeKind::NullableDirectObjectFamily(nullish) => Some(nullish),
            TypeKind::Language(_)
            | TypeKind::Int(_)
            | TypeKind::FunctionIdentity(_)
            | TypeKind::FunctionBody(_) => None,
        }
    }

    pub fn object_shape(self) -> Option<ShapeId> {
        match self.0 {
            TypeKind::DirectObjectShape { shape, nullish: 0 } => Some(shape),
            TypeKind::Language(_)
            | TypeKind::Int(_)
            | TypeKind::DirectObjectShape { .. }
            | TypeKind::DirectObjectFamily
            | TypeKind::NullableDirectObjectFamily(_)
            | TypeKind::FunctionIdentity(_)
            | TypeKind::FunctionBody(_) => None,
        }
    }

    /// The object alternative, usable only after an edge proves this value is a
    /// direct object. A nullable shape alone never authorizes a record access.
    pub fn direct_object_part(self) -> Option<Self> {
        match self.0 {
            TypeKind::DirectObjectShape { shape, .. } => Some(Self::direct_object(shape)),
            TypeKind::DirectObjectFamily | TypeKind::NullableDirectObjectFamily(_) => {
                Some(Self::DIRECT_OBJECT_FAMILY)
            }
            TypeKind::Language(_)
            | TypeKind::Int(_)
            | TypeKind::FunctionIdentity(_)
            | TypeKind::FunctionBody(_) => None,
        }
    }

    /// Retire a region-local shape proof while retaining its language alternatives.
    pub fn without_object_shape(self) -> Self {
        match self.0 {
            TypeKind::DirectObjectShape { nullish: 0, .. } => Self::DIRECT_OBJECT_FAMILY,
            TypeKind::DirectObjectShape { nullish, .. } => {
                Self(TypeKind::NullableDirectObjectFamily(nullish))
            }
            TypeKind::Language(_)
            | TypeKind::Int(_)
            | TypeKind::DirectObjectFamily
            | TypeKind::NullableDirectObjectFamily(_)
            | TypeKind::FunctionIdentity(_)
            | TypeKind::FunctionBody(_) => self,
        }
    }

    /// A closure admitted against this region's program, function index and realm.
    /// Unlike identity, this admits distinct environments of the same body. It is
    /// local to the active program/realm and cannot cross a safepoint or reentry.
    /// The identity of the function whose raw word is `word`. The caller has checked that the word names a function.
    #[inline]
    pub const fn function_identity(word: u64) -> Self {
        Self(TypeKind::FunctionIdentity(word))
    }

    #[inline]
    pub const fn function_body(function: u32) -> Self {
        Self(TypeKind::FunctionBody(function))
    }

    pub fn body_index(self) -> Option<u32> {
        match self.0 {
            TypeKind::FunctionBody(function) => Some(function),
            TypeKind::Language(_)
            | TypeKind::Int(_)
            | TypeKind::DirectObjectFamily
            | TypeKind::NullableDirectObjectFamily(_)
            | TypeKind::DirectObjectShape { .. }
            | TypeKind::FunctionIdentity(_) => None,
        }
    }

    /// The join of two direct object shapes, or `None` when neither operand is one that joins.
    fn shaped_join(self, other: Self) -> Option<Self> {
        let shaped = match (self.0, other.0) {
            (
                TypeKind::DirectObjectShape {
                    shape,
                    nullish: left,
                },
                TypeKind::DirectObjectShape {
                    shape: right,
                    nullish,
                },
            ) if shape == right => Some((shape, left | nullish)),
            (TypeKind::DirectObjectShape { shape, nullish }, _)
                if other.is_subtype(Self::NULLISH) =>
            {
                Some((shape, nullish | other.kinds()))
            }
            (_, TypeKind::DirectObjectShape { shape, nullish })
                if self.is_subtype(Self::NULLISH) =>
            {
                Some((shape, nullish | self.kinds()))
            }
            _ => None,
        };
        shaped.map(|(shape, nullish)| Self(TypeKind::DirectObjectShape { shape, nullish }))
    }

    /// The join of two nullable direct object families, or `None` when neither operand is one.
    fn nullable_family_join(self, other: Self) -> Option<Self> {
        let nullish = |ty: Self| {
            ty.direct_family_nullish()
                .or_else(|| ty.is_subtype(Self::NULLISH).then(|| ty.kinds()))
        };
        if (self.direct_family_nullish().is_some() || other.direct_family_nullish().is_some())
            && let (Some(left), Some(right)) = (nullish(self), nullish(other))
        {
            let kinds = left | right;
            return Some(if kinds == 0 {
                Self::DIRECT_OBJECT_FAMILY
            } else {
                Self(TypeKind::NullableDirectObjectFamily(kinds))
            });
        }
        None
    }

    /// Whether this is `ANY`, by pattern rather than the derived `==`, so a frame's constant
    /// fact folds even where the comparison is not inlined.
    #[inline(always)]
    pub(crate) const fn is_any(self) -> bool {
        matches!(self.0, TypeKind::Language(u16::MAX))
    }

    /// `self == other`, written out by variant and inlined: a stencil row's constant facts fold through
    /// `is_subtype` here, where the derived `eq` stays an out-of-line call (a relocation no hole names).
    #[inline(always)]
    fn same(self, other: Self) -> bool {
        match (self.0, other.0) {
            (TypeKind::Language(left), TypeKind::Language(right)) => left == right,
            (TypeKind::Int(left), TypeKind::Int(right)) => left == right,
            (TypeKind::DirectObjectFamily, TypeKind::DirectObjectFamily) => true,
            (
                TypeKind::NullableDirectObjectFamily(left),
                TypeKind::NullableDirectObjectFamily(right),
            ) => left == right,
            (
                TypeKind::DirectObjectShape { shape, nullish },
                TypeKind::DirectObjectShape {
                    shape: other_shape,
                    nullish: other_nullish,
                },
            ) => shape == other_shape && nullish == other_nullish,
            (TypeKind::FunctionIdentity(left), TypeKind::FunctionIdentity(right)) => left == right,
            (TypeKind::FunctionBody(left), TypeKind::FunctionBody(right)) => left == right,
            _ => false,
        }
    }

    #[inline(always)]
    pub fn is_subtype(self, expected: Self) -> bool {
        // Nothing but `ANY` holds every value: the common unproved fact answers with no compare.
        if self.is_any() {
            return expected.is_any();
        }
        self.same(Self::NEVER)
            || self.same(expected)
            || matches!((self.0, expected.0), (TypeKind::Int(known), TypeKind::Int(allowed)) if allowed.contains(known))
            || matches!(expected.0, TypeKind::DirectObjectShape { shape, nullish }
                if matches!(self.0, TypeKind::DirectObjectShape { shape: actual, nullish: alternatives }
                    if actual == shape && alternatives & !nullish == 0)
                    || matches!(self.0, TypeKind::Language(kinds) if kinds & !nullish == 0))
            || (expected.same(Self::DIRECT_OBJECT_FAMILY) && self.is_direct_object_family())
            || matches!(expected.0, TypeKind::NullableDirectObjectFamily(nullish)
                if self.direct_family_nullish().is_some_and(|actual| actual & !nullish == 0)
                    || matches!(self.0, TypeKind::Language(kinds) if kinds & !nullish == 0))
            || matches!(expected.0, TypeKind::Language(kinds) if self.kinds() & !kinds == 0)
    }
}

/// The semantic type lattice: `ANY` is the top and `NEVER` the bottom. Two language sets meet by intersection, a refined
/// type meets a language set by what the set keeps (`retain_languages`), and two refined types by their intersection.
impl Lattice for Type {
    const TOP: Self = Self::ANY;
    const BOTTOM: Self = Self::NEVER;

    fn join(self, other: Self) -> Self {
        if let Some(joined) = self.trivial_join(other) {
            return joined;
        }
        if let Some(shaped) = self.shaped_join(other) {
            return shaped;
        }
        if let Some(nullable) = self.nullable_family_join(other) {
            return nullable;
        }
        Self(TypeKind::Language(self.kinds() | other.kinds()))
    }

    fn meet(self, other: Self) -> Self {
        match (self.0, other.0) {
            (TypeKind::Language(left), TypeKind::Language(right)) => Self(TypeKind::Language(left & right)),
            _ if self.is_subtype(other) => self,
            _ if other.is_subtype(self) => other,
            (TypeKind::Language(kinds), _) => other.retain_languages(kinds),
            (_, TypeKind::Language(kinds)) => self.retain_languages(kinds),
            // Different shapes share only their nullish alternatives. Otherwise keep
            // the more precise object identity and intersect the language masks.
            (TypeKind::DirectObjectShape { shape: a, nullish: left },
             TypeKind::DirectObjectShape { shape: b, nullish: right }) if a != b => {
                Self::languages(left & right)
            }
            (_, TypeKind::DirectObjectShape { .. }) => other.retain_languages(self.kinds()),
            (TypeKind::DirectObjectShape { .. } | TypeKind::NullableDirectObjectFamily(_), _) => {
                self.retain_languages(other.kinds())
            }
            (TypeKind::Int(left), TypeKind::Int(right)) => {
                left.intersect(right).map_or(Self::NEVER, |range| Self(TypeKind::Int(range)))
            }
            _ => Self::NEVER,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filtering_optional_objects_distributes_over_absence() {
        let null = Type::language(ValueType::Null);
        let boolean = Type::language(ValueType::Boolean);
        let object = Type::language(ValueType::Object);
        for record in [Type::DIRECT_OBJECT_FAMILY, Type::direct_object(ShapeId::from_raw(7))] {
            for absent in [Type::NEVER, null, Type::UNDEFINED, Type::NULLISH] {
                let optional = record.join(absent);
                for filter in [null, Type::UNDEFINED, Type::NULLISH, boolean, object, boolean.join(Type::NULLISH), object.join(null)] {
                    let expected = record.meet(filter).join(absent.meet(filter));
                    assert_eq!(optional.retain_languages(filter.kinds()), expected, "{optional:?} under {filter:?}");
                    assert_eq!(optional.meet(filter), expected);
                    assert_eq!(filter.meet(optional), expected);
                }
            }
        }
    }

    #[test]
    fn optional_shapes_intersect_identity_and_absence_independently() {
        let a = Type::direct_object(ShapeId::from_raw(7));
        let b = Type::direct_object(ShapeId::from_raw(8));
        let null = Type::language(ValueType::Null);
        assert_eq!(a.join(null).meet(b.join(null)), null);
        assert_eq!(a.join(null).meet(a.join(Type::UNDEFINED)), a);
        assert_eq!(a.join(null).meet(Type::DIRECT_OBJECT_FAMILY), a);
        assert_eq!(a.join(null).meet(b.join(Type::UNDEFINED)), Type::NEVER);
    }
}
