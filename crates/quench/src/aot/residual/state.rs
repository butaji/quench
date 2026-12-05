//! A function's register values at one instruction, held in chunks the instructions that agree on them share: an
//! instruction changes a few registers, so its successor keeps every other chunk of its own.

use super::kinds::Val;
use std::rc::Rc;

/// The registers one chunk holds: a write copies this many values, a state keeps one pointer per this many.
const CHUNK: usize = 32;

/// The register values before one instruction, in chunks of `CHUNK` (the last may be shorter).
#[derive(Clone, Debug)]
pub(super) struct State(Vec<Rc<[Val]>>);

impl State {
    /// `values` as a state, sharing each chunk of `base` it agrees with.
    pub(super) fn sharing(values: &[Val], base: Option<&State>) -> Self {
        let kept = |index: usize, chunk: &[Val]| {
            base.and_then(|base| base.0.get(index))
                .filter(|shared| shared[..] == chunk[..])
                .cloned()
        };
        Self(
            values
                .chunks(CHUNK)
                .enumerate()
                .map(|(index, chunk)| kept(index, chunk).unwrap_or_else(|| Rc::from(chunk)))
                .collect(),
        )
    }

    /// The value of register (or slot) `slot`.
    pub(super) fn get(&self, slot: usize) -> Option<&Val> {
        self.0.get(slot / CHUNK)?.get(slot % CHUNK)
    }

    /// How many slots it holds.
    pub(super) fn len(&self) -> usize {
        self.0
            .last()
            .map_or(0, |last| (self.0.len() - 1) * CHUNK + last.len())
    }

    /// The slots as one contiguous list, for what reads a state whole.
    pub(super) fn to_vec(&self) -> Vec<Val> {
        let mut values = Vec::with_capacity(self.len());
        for chunk in &self.0 {
            values.extend_from_slice(chunk);
        }
        values
    }

    /// Joins `incoming` into each slot by `combine`, copying only the chunks that change: whether any did.
    pub(super) fn join(&mut self, incoming: &[Val], combine: fn(&Val, &Val) -> Val) -> bool {
        let mut changed = false;
        for (kept, arriving) in self.0.iter_mut().zip(incoming.chunks(CHUNK)) {
            changed |= join_chunk(kept, arriving, combine);
        }
        changed
    }
}

/// Joins `arriving` into the chunk `kept`, which is copied on its first change unless no other point shares it.
fn join_chunk(kept: &mut Rc<[Val]>, arriving: &[Val], combine: fn(&Val, &Val) -> Val) -> bool {
    let mut changed = false;
    for (slot, incoming) in arriving.iter().enumerate() {
        let old = &kept[slot];
        // Both joins are idempotent: a register that arrives as it is kept stays.
        if old == incoming {
            continue;
        }
        let value = combine(old, incoming);
        if value != *old {
            Rc::make_mut(kept)[slot] = value;
            changed = true;
        }
    }
    changed
}

impl PartialEq for State {
    fn eq(&self, other: &Self) -> bool {
        self.0.len() == other.0.len()
            && self
                .0
                .iter()
                .zip(&other.0)
                .all(|(left, right)| Rc::ptr_eq(left, right) || left == right)
    }
}

/// A state's values in slot order.
pub(super) type Slots<'a> = std::iter::FlatMap<
    std::slice::Iter<'a, Rc<[Val]>>,
    std::slice::Iter<'a, Val>,
    fn(&'a Rc<[Val]>) -> std::slice::Iter<'a, Val>,
>;

impl<'a> IntoIterator for &'a State {
    type Item = &'a Val;
    type IntoIter = Slots<'a>;

    fn into_iter(self) -> Slots<'a> {
        let slots: fn(&'a Rc<[Val]>) -> std::slice::Iter<'a, Val> = |chunk| chunk.iter();
        self.0.iter().flat_map(slots)
    }
}
