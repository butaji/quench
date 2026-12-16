//! Compact types of slot contents, joined by every store before it lands (`ValueArena::owner_types`).
use crate::typed_ir::LayoutSet;
use super::Type;
use crate::Value;
use quench_edge::ShapeId;
use quench_rows::Lattice;
pub use quench_edge::SlotClass as SlotType;

impl From<Value> for SlotType {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn from(value: Value) -> Self {
        *quench_edge::class_of(value.to_bits()).fact()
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn unread_class(class: SlotType) -> Self {
        if class != SlotType::Tagged && class.contains(SlotType::DirectObject) {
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

    /// Product order on class and referent. Only demand a proof when the
    /// recorded class constrains the value, and a referent if the class fits.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn admits(
        self,
        class: impl FnOnce() -> SlotType,
        referent: impl FnOnce() -> Referent,
    ) -> bool {
        (self.class == SlotType::Tagged || self.class.contains(class()))
            && (self.referent == Referent::Mixed || self.referent.join(referent()) == self.referent)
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

#[cfg(test)]
mod tests;
