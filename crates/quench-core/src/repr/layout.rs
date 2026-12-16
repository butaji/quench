//! Layouts: interned facts about a table's shape. A layout is the ordered named slots of a table,
//! each with its slot representation, plus the array part kind. Layouts are immutable; a change
//! moves a table to another layout through a memoized transition. Two layouts with the same
//! content are the same layout, so the id is a fact, and code specialized on it reads no field
//! that the layout does not declare.

use crate::repr::lattice::Repr;
#[cfg(test)]
use std::cell::Cell;
use std::ops::Range;

/// An interned layout. Ids are assigned in creation order, so they are deterministic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct LayoutId(u32);

impl LayoutId {
    #[must_use]
    pub const fn index(self) -> usize {
        self.0 as usize
    }
}

/// The root layout: no slots, empty array part.
pub const EMPTY: LayoutId = LayoutId(0);

/// An interned property name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Key(pub u32);

/// A proven slot: where a key lives in a layout, and the representation the layout declares for
/// it. Layouts are immutable, so a `SlotRef` stays true for as long as its layout is current;
/// leaving the layout (widening) retires the dependents that hold it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SlotRef {
    pub layout: LayoutId,
    pub slot: u32,
    pub repr: Repr,
}

/// The representation of an array part. `Empty` is bottom; differing kinds join to `Boxed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ArrayKind {
    Empty,
    I64,
    F64,
    Bool,
    Boxed,
}

impl ArrayKind {
    /// Least upper bound.
    #[must_use]
    pub fn join(self, other: Self) -> Self {
        match (self, other) {
            (Self::Empty, x) | (x, Self::Empty) => x,
            (a, b) if a == b => a,
            _ => Self::Boxed,
        }
    }
}

/// One outgoing edge of a layout. Edges are few per layout, so a linear scan of them is the memo;
/// a per-layout map would cost more than it saves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Step {
    Add(Key, Repr),
    Widen(usize, Repr),
    Array(ArrayKind),
}

/// The layout registry, structure-of-arrays indexed by `LayoutId`.
pub struct Layouts {
    /// The layout a layout was first derived from (the root is its own parent).
    parent: Vec<LayoutId>,
    /// Each layout's slots as a range of `arena`.
    span: Vec<Range<usize>>,
    /// All layouts' slots, concatenated. Layouts are immutable, so a range never changes.
    arena: Vec<(Key, Repr)>,
    array: Vec<ArrayKind>,
    edges: Vec<Vec<(Step, LayoutId)>>,
    /// Number of `link` calls, the slow path that resolves a key (tests check sites link once).
    #[cfg(test)]
    links: Cell<usize>,
}

impl Default for Layouts {
    fn default() -> Self {
        Self::new()
    }
}

impl Layouts {
    /// A registry holding only `EMPTY`.
    #[must_use]
    pub fn new() -> Self {
        Self {
            parent: vec![EMPTY],
            span: vec![Range { start: 0, end: 0 }],
            arena: Vec::new(),
            array: vec![ArrayKind::Empty],
            edges: vec![Vec::new()],
            #[cfg(test)]
            links: Cell::new(0),
        }
    }

    /// The layout with `key` added at the end, with representation `repr`. The key must be absent.
    pub fn add(&mut self, layout: LayoutId, key: Key, repr: Repr) -> LayoutId {
        debug_assert!(self.slot_of(layout, key).is_none(), "add of a present key");
        self.transition(layout, Step::Add(key, repr))
    }

    /// The layout whose slot `slot` holds `repr` joined with its current representation. The same
    /// layout when the slot already holds a representation at least `repr`.
    pub fn widen_slot(&mut self, layout: LayoutId, slot: usize, repr: Repr) -> LayoutId {
        if repr.le(self.slot_repr(layout, slot)) {
            layout
        } else {
            self.transition(layout, Step::Widen(slot, repr))
        }
    }

    /// The layout whose array part kind is `kind` joined with its current kind.
    pub fn widen_array(&mut self, layout: LayoutId, kind: ArrayKind) -> LayoutId {
        let current = self.array_kind(layout);
        if kind.join(current) == current {
            layout
        } else {
            self.transition(layout, Step::Array(kind))
        }
    }

    /// The slot index of `key` in `layout`: a scan, so it is the link slow path, never a use.
    #[must_use]
    pub fn slot_of(&self, layout: LayoutId, key: Key) -> Option<usize> {
        self.slots(layout).iter().position(|&(k, _)| k == key)
    }

    /// Resolves `key` in `layout` to a proven slot. Call once per site and table layout (the
    /// first use, or after the dependency retired); the result reads in O(1) with no key.
    #[must_use]
    pub fn link(&self, layout: LayoutId, key: Key) -> Option<SlotRef> {
        #[cfg(test)]
        self.links.set(self.links.get() + 1);
        let slot = self.slot_of(layout, key)?;
        Some(SlotRef {
            layout,
            slot: u32::try_from(slot).ok()?,
            repr: self.slot_repr(layout, slot),
        })
    }

    #[cfg(test)]
    pub(crate) fn link_calls(&self) -> usize {
        self.links.get()
    }

    /// The representation of slot `i` of `layout`.
    #[must_use]
    pub fn slot_repr(&self, layout: LayoutId, i: usize) -> Repr {
        self.slots(layout)[i].1
    }

    #[must_use]
    pub fn slot_count(&self, layout: LayoutId) -> usize {
        self.span[layout.index()].len()
    }

    #[must_use]
    pub fn array_kind(&self, layout: LayoutId) -> ArrayKind {
        self.array[layout.index()]
    }

    #[must_use]
    pub fn parent(&self, layout: LayoutId) -> LayoutId {
        self.parent[layout.index()]
    }

    fn slots(&self, layout: LayoutId) -> &[(Key, Repr)] {
        &self.arena[self.span[layout.index()].clone()]
    }

    /// Follows the memoized edge `step` out of `from`, creating the target layout on first use.
    fn transition(&mut self, from: LayoutId, step: Step) -> LayoutId {
        if let Some(&(_, to)) = self.edges[from.index()].iter().find(|(s, _)| *s == step) {
            return to;
        }
        let (slots, array) = self.apply(from, step);
        let to = self.intern(from, &slots, array);
        self.edges[from.index()].push((step, to));
        to
    }

    /// The content `step` produces from `from`.
    fn apply(&self, from: LayoutId, step: Step) -> (Vec<(Key, Repr)>, ArrayKind) {
        let mut slots = self.slots(from).to_vec();
        let mut array = self.array_kind(from);
        match step {
            Step::Add(key, repr) => slots.push((key, repr)),
            Step::Widen(slot, repr) => slots[slot].1 = slots[slot].1.join(repr),
            Step::Array(kind) => array = array.join(kind),
        }
        (slots, array)
    }

    /// Returns the layout with this content, creating it if none exists. The scan runs only when
    /// a layout is created, which is the event that changes the set of layouts.
    fn intern(&mut self, from: LayoutId, slots: &[(Key, Repr)], array: ArrayKind) -> LayoutId {
        let existing = (0..self.parent.len())
            .find(|&i| self.array[i] == array && self.arena[self.span[i].clone()] == *slots);
        if let Some(i) = existing {
            return LayoutId(i as u32);
        }
        let start = self.arena.len();
        self.arena.extend_from_slice(slots);
        self.span.push(start..self.arena.len());
        self.parent.push(from);
        self.array.push(array);
        self.edges.push(Vec::new());
        LayoutId((self.parent.len() - 1) as u32)
    }
}

/// Test property names, shared by every module's tests.
#[cfg(test)]
pub(crate) const A: Key = Key(1);
#[cfg(test)]
pub(crate) const B: Key = Key(2);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_transitions_share_a_layout() {
        let mut l = Layouts::new();
        let x = l.add(EMPTY, A, Repr::I64);
        let y = l.add(EMPTY, A, Repr::I64);
        assert_eq!(x, y);
        assert_ne!(x, EMPTY);
        assert_eq!(l.parent(x), EMPTY);
    }

    #[test]
    fn identical_content_is_one_layout() {
        let mut l = Layouts::new();
        let a = l.add(EMPTY, A, Repr::I64);
        let ab = l.add(a, B, Repr::Ref);
        let b = l.add(EMPTY, B, Repr::Ref);
        let ba = l.add(b, A, Repr::I64);
        assert_ne!(ab, ba);
        let widened = l.widen_array(ab, ArrayKind::I64);
        assert_eq!(l.widen_array(widened, ArrayKind::I64), widened);
        assert_eq!(l.array_kind(widened), ArrayKind::I64);
    }

    #[test]
    fn slots_are_ordered_and_queryable() {
        let mut l = Layouts::new();
        let a = l.add(EMPTY, A, Repr::I64);
        let ab = l.add(a, B, Repr::F64);
        assert_eq!(l.slot_count(ab), 2);
        assert_eq!(l.slot_of(ab, B), Some(1));
        assert_eq!(l.slot_of(ab, Key(9)), None);
        assert_eq!(l.slot_repr(ab, 1), Repr::F64);
    }

    #[test]
    fn widen_slot_is_identity_when_already_wide_enough() {
        let mut l = Layouts::new();
        let a = l.add(EMPTY, A, Repr::I64);
        assert_eq!(l.widen_slot(a, 0, Repr::I32), a);
        let wide = l.widen_slot(a, 0, Repr::I64);
        assert_eq!(wide, a);
        let any = l.widen_slot(a, 0, Repr::F64);
        assert_eq!(l.slot_repr(any, 0), Repr::Any);
    }

    #[test]
    fn array_kinds_join() {
        assert_eq!(ArrayKind::Empty.join(ArrayKind::Bool), ArrayKind::Bool);
        assert_eq!(ArrayKind::I64.join(ArrayKind::F64), ArrayKind::Boxed);
        assert_eq!(ArrayKind::I64.join(ArrayKind::I64), ArrayKind::I64);
    }
}
