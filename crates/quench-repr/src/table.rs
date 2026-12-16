//! Tables: a layout id plus storage. Named slots hold words under the slot representation the
//! layout declares; the array part is stored by kind (structure-of-arrays). Index keys past the
//! array's end live in a flat fallback list. The layout is the only record of representations:
//! a table stores no per-value tag.

use crate::deps::{Dependents, widen_array_and_retire, widen_slot_and_retire};
use crate::layout::{ArrayKind, EMPTY, Key, LayoutId, Layouts};
use crate::repr::Repr;

/// The array part, one variant per storage kind. `Empty` is the kind of a never-written array.
#[derive(Default)]
pub enum ArrayPart {
    #[default]
    Empty,
    I64(Vec<i64>),
    F64(Vec<f64>),
    Bool { bits: Vec<u64>, len: usize },
    Boxed { reprs: Vec<Repr>, words: Vec<u64> },
}

/// A table: its layout, its slot words (indexed as the layout's slots), its array part, and the
/// index keys that sit past the array (`(index, repr, word)`, all greater than the array length).
pub struct Table {
    layout: LayoutId,
    slots: Vec<u64>,
    array: ArrayPart,
    hash: Vec<(u64, Repr, u64)>,
}

impl Default for Table {
    fn default() -> Self {
        Self::new()
    }
}

/// The array kind that stores a value of representation `repr`.
const fn kind_of(repr: Repr) -> ArrayKind {
    match repr {
        Repr::I32 | Repr::I64 => ArrayKind::I64,
        Repr::F64 => ArrayKind::F64,
        Repr::Bool => ArrayKind::Bool,
        Repr::Never | Repr::Nil | Repr::Str | Repr::Ref | Repr::Func | Repr::Any => {
            ArrayKind::Boxed
        }
    }
}

/// Bit `i` of a bitset.
fn bit(bits: &[u64], i: usize) -> u64 {
    (bits[i / u64::BITS as usize] >> (i % u64::BITS as usize)) & 1
}

/// Stores `x` at `i`: overwrites, or appends when `i` is the end.
fn put<T>(v: &mut Vec<T>, i: usize, x: T) {
    if i == v.len() {
        v.push(x);
    } else {
        v[i] = x;
    }
}

/// Sets bit `i` (overwrite or append) and grows `len`.
fn put_bit(bits: &mut Vec<u64>, len: &mut usize, i: usize, on: bool) {
    if i == *len {
        if i.is_multiple_of(u64::BITS as usize) {
            bits.push(0);
        }
        *len += 1;
    }
    let mask: u64 = 1 << (i % u64::BITS as usize);
    let word = &mut bits[i / u64::BITS as usize];
    if on {
        *word |= mask;
    } else {
        *word &= !mask;
    }
}

impl ArrayPart {
    fn len(&self) -> usize {
        match self {
            Self::Empty => 0,
            Self::I64(v) => v.len(),
            Self::F64(v) => v.len(),
            Self::Bool { len, .. } => *len,
            Self::Boxed { reprs, .. } => reprs.len(),
        }
    }

    fn get(&self, i: usize) -> Option<(Repr, u64)> {
        match self {
            Self::Empty => None,
            Self::I64(v) => v.get(i).map(|&x| (Repr::I64, x as u64)),
            Self::F64(v) => v.get(i).map(|x| (Repr::F64, x.to_bits())),
            Self::Bool { bits, len } => (i < *len).then(|| (Repr::Bool, bit(bits, i))),
            Self::Boxed { reprs, words } => reprs.get(i).map(|&r| (r, words[i])),
        }
    }

    /// Writes element `i` (`i <= len`). The caller has widened the kind first (`widen_to`).
    fn write(&mut self, i: usize, repr: Repr, word: u64) {
        match self {
            Self::Empty => unreachable!("the array kind is widened before a write"),
            Self::I64(v) => put(v, i, word as i64),
            Self::F64(v) => put(v, i, f64::from_bits(word)),
            Self::Bool { bits, len } => put_bit(bits, len, i, word != 0),
            Self::Boxed { reprs, words } => {
                put(reprs, i, repr);
                put(words, i, word);
            }
        }
    }

    /// The part of kind `kind`, converting the stored elements. Kinds only widen to `Boxed` from
    /// a different kind, so a conversion is only ever needed into `Boxed`.
    fn widen_to(self, kind: ArrayKind) -> Self {
        match (&self, kind) {
            (Self::Empty, _) => Self::of_kind(kind),
            (_, ArrayKind::Boxed) => self.boxed(),
            _ => self,
        }
    }

    fn of_kind(kind: ArrayKind) -> Self {
        match kind {
            ArrayKind::Empty => Self::Empty,
            ArrayKind::I64 => Self::I64(Vec::new()),
            ArrayKind::F64 => Self::F64(Vec::new()),
            ArrayKind::Bool => Self::Bool { bits: Vec::new(), len: 0 },
            ArrayKind::Boxed => Self::Boxed { reprs: Vec::new(), words: Vec::new() },
        }
    }

    /// Each element tagged with its own representation, so raw values keep their meaning.
    fn boxed(self) -> Self {
        match self {
            Self::I64(v) => Self::Boxed {
                reprs: vec![Repr::I64; v.len()],
                words: v.into_iter().map(|x| x as u64).collect(),
            },
            Self::F64(v) => Self::Boxed {
                reprs: vec![Repr::F64; v.len()],
                words: v.into_iter().map(f64::to_bits).collect(),
            },
            Self::Bool { bits, len } => Self::Boxed {
                reprs: vec![Repr::Bool; len],
                words: (0..len).map(|i| bit(&bits, i)).collect(),
            },
            other => other,
        }
    }
}

impl Table {
    #[must_use]
    pub fn new() -> Self {
        Self { layout: EMPTY, slots: Vec::new(), array: ArrayPart::Empty, hash: Vec::new() }
    }

    #[must_use]
    pub fn layout(&self) -> LayoutId {
        self.layout
    }

    /// The named slot `key`: its representation (from the layout) and its word.
    #[must_use]
    pub fn get(&self, layouts: &Layouts, key: Key) -> Option<(Repr, u64)> {
        let slot = layouts.slot_of(self.layout, key)?;
        Some((layouts.slot_repr(self.layout, slot), self.slots[slot]))
    }

    /// Stores `word` (in representation `repr`) under `key`. An absent key adds a slot; a
    /// representation wider than the slot's widens it, retiring the old layout's dependents.
    pub fn set(
        &mut self,
        layouts: &mut Layouts,
        deps: &mut Dependents,
        key: Key,
        repr: Repr,
        word: u64,
    ) {
        match layouts.slot_of(self.layout, key) {
            None => {
                self.layout = layouts.add(self.layout, key, repr);
                self.slots.push(word);
            }
            Some(slot) => {
                self.layout = widen_slot_and_retire(layouts, deps, self.layout, slot, repr);
                self.slots[slot] = word;
            }
        }
    }

    /// The element at index `i`: from the array part, else the fallback list.
    #[must_use]
    pub fn get_index(&self, i: usize) -> Option<(Repr, u64)> {
        self.array.get(i).or_else(|| self.hash_get(i as u64))
    }

    /// Stores `word` at index `i`. `i` at the end appends (and pulls up any fallback entries that
    /// now continue the array); `i` past the end goes to the fallback list.
    pub fn set_index(
        &mut self,
        layouts: &mut Layouts,
        deps: &mut Dependents,
        i: usize,
        repr: Repr,
        word: u64,
    ) {
        let len = self.array.len();
        if i > len {
            self.hash_put(i as u64, repr, word);
            return;
        }
        self.admit(layouts, deps, repr);
        self.array.write(i, repr, word);
        if i == len {
            self.pull_up(layouts, deps);
        }
    }

    /// Widens the array kind for `repr` (retiring on change) and converts the storage to match.
    fn admit(&mut self, layouts: &mut Layouts, deps: &mut Dependents, repr: Repr) {
        self.layout = widen_array_and_retire(layouts, deps, self.layout, kind_of(repr));
        let kind = layouts.array_kind(self.layout);
        self.array = std::mem::take(&mut self.array).widen_to(kind);
    }

    /// Moves the fallback entries that now sit at the array's end into the array.
    fn pull_up(&mut self, layouts: &mut Layouts, deps: &mut Dependents) {
        while let Some((repr, word)) = self.hash_take(self.array.len() as u64) {
            self.admit(layouts, deps, repr);
            let at = self.array.len();
            self.array.write(at, repr, word);
        }
    }

    fn hash_pos(&self, index: u64) -> Option<usize> {
        self.hash.iter().position(|e| e.0 == index)
    }

    fn hash_get(&self, index: u64) -> Option<(Repr, u64)> {
        self.hash_pos(index).map(|p| (self.hash[p].1, self.hash[p].2))
    }

    fn hash_put(&mut self, index: u64, repr: Repr, word: u64) {
        match self.hash_pos(index) {
            Some(p) => self.hash[p] = (index, repr, word),
            None => self.hash.push((index, repr, word)),
        }
    }

    fn hash_take(&mut self, index: u64) -> Option<(Repr, u64)> {
        let p = self.hash_pos(index)?;
        let (_, repr, word) = self.hash.swap_remove(p);
        Some((repr, word))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::{A, B};

    #[test]
    fn same_add_sequence_shares_layout() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let (mut t, mut u) = (Table::new(), Table::new());
        t.set(&mut layouts, &mut deps, A, Repr::I64, 1);
        t.set(&mut layouts, &mut deps, B, Repr::Ref, 2);
        u.set(&mut layouts, &mut deps, A, Repr::I64, 3);
        u.set(&mut layouts, &mut deps, B, Repr::Ref, 4);
        assert_eq!(t.layout(), u.layout());
        assert_eq!(t.get(&layouts, B), Some((Repr::Ref, 2)));
    }

    #[test]
    fn i32_then_i64_widens_slot_raw() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let mut t = Table::new();
        t.set(&mut layouts, &mut deps, A, Repr::I32, 7);
        t.set(&mut layouts, &mut deps, A, Repr::I64, 9);
        assert_eq!(t.get(&layouts, A), Some((Repr::I64, 9)));
        t.set(&mut layouts, &mut deps, A, Repr::I32, 5);
        assert_eq!(t.get(&layouts, A), Some((Repr::I64, 5)));
    }

    #[test]
    fn i64_then_f64_retires_only_the_left_layout() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let mut t = Table::new();
        let mut other = Table::new();
        t.set(&mut layouts, &mut deps, A, Repr::I64, 1);
        other.set(&mut layouts, &mut deps, B, Repr::I64, 1);
        let (left, right) = (t.layout(), other.layout());
        let (d_left, d_right) = (deps.new_dep(), deps.new_dep());
        deps.subscribe(left, d_left);
        deps.subscribe(right, d_right);
        t.set(&mut layouts, &mut deps, A, Repr::F64, 2.5f64.to_bits());
        assert_eq!(layouts.slot_repr(t.layout(), 0), Repr::Any);
        assert!(!deps.is_live(d_left));
        assert!(deps.is_live(d_right));
    }

    #[test]
    fn array_kind_widening_keeps_values() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let mut t = Table::new();
        t.set_index(&mut layouts, &mut deps, 0, Repr::I64, 10);
        t.set_index(&mut layouts, &mut deps, 1, Repr::I64, 11);
        t.set_index(&mut layouts, &mut deps, 2, Repr::F64, 1.5f64.to_bits());
        t.set_index(&mut layouts, &mut deps, 3, Repr::Bool, 1);
        assert_eq!(t.get_index(0), Some((Repr::I64, 10)));
        assert_eq!(t.get_index(1), Some((Repr::I64, 11)));
        assert_eq!(t.get_index(2), Some((Repr::F64, 1.5f64.to_bits())));
        assert_eq!(t.get_index(3), Some((Repr::Bool, 1)));
        assert_eq!(t.get_index(4), None);
    }

    #[test]
    fn index_past_end_uses_fallback_then_pulls_up() {
        let mut layouts = Layouts::new();
        let mut deps = Dependents::new();
        let mut t = Table::new();
        t.set_index(&mut layouts, &mut deps, 2, Repr::I64, 22);
        assert_eq!(t.get_index(2), Some((Repr::I64, 22)));
        assert_eq!(t.get_index(0), None);
        t.set_index(&mut layouts, &mut deps, 0, Repr::I64, 10);
        t.set_index(&mut layouts, &mut deps, 1, Repr::I64, 11);
        assert_eq!(t.get_index(2), Some((Repr::I64, 22)));
        assert!(t.hash.is_empty());
    }
}
