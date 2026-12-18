//! The hot accessors of the heap rows: a row's fast path on words, with `None` for every other
//! operand, which the row's own body answers (with its fault). Each one is a constant-size read
//! under the arena's invariant (see `arena`).

use super::arena::Kind;
use super::Heap;
use crate::repr::word::Boxed;
use crate::rows::{SITE_INDEX, site_slots};

impl Heap {
    /// `item` on a tuple word and an in-range index: the hot path of the heap rows. `None` for any
    /// other operands, which the row's own body answers (with its fault).
    #[inline(always)]
    pub fn item_hot(&self, list: Boxed, i: Boxed) -> Option<Boxed> {
        let k = usize::try_from(i.int_value()?).ok()?;
        self.span(list.tuple_index()?).get(k).copied()
    }

    /// `load` on a cell word and an in-range index (see `item_hot`).
    #[inline(always)]
    pub fn load_hot(&self, cell: Boxed, i: Boxed) -> Option<Boxed> {
        let k = usize::try_from(i.int_value()?).ok()?;
        self.arena.block(cell.cell_index()?, Kind::Cell)?.get(k).copied()
    }

    /// `list?` on a word: nil, or a tuple whose head is not a function symbol (`Heap::fn_data`).
    /// Every word is decided here, so the row has no generic body to fall back to for it.
    #[inline(always)]
    pub fn is_list_hot(&self, v: Boxed) -> bool {
        if v == Boxed::NIL {
            return true;
        }
        let Some(i) = v.tuple_index() else { return false };
        !self.span(i).first().and_then(|h| h.sym_index()).is_some_and(|s| self.fn_heads.contains(&s))
    }

    /// `cell-len` on a cell word: the block's length, as an integer (see `item_hot`).
    #[inline(always)]
    pub fn cell_len_hot(&self, cell: Boxed) -> Option<Boxed> {
        let n = self.arena.block(cell.cell_index()?, Kind::Cell)?.len();
        Boxed::int_word(i64::try_from(n).ok()?)
    }

    /// `site-get` on a header cell, a cache cell, an entry index and a layout word (see
    /// `rows::site_get`): the hot path. `None` when an operand is not of its kind (the row's body).
    #[inline(always)]
    pub fn site_get_hot(&self, header: Boxed, cache: Boxed, entry: Boxed, layout: Boxed) -> Option<Boxed> {
        let (guard, storage) = site_slots(usize::try_from(layout.int_value()?).ok()?);
        let k = usize::try_from(entry.int_value()?).ok()?;
        let head = self.arena.block(header.cell_index()?, Kind::Cell)?;
        let entries = self.arena.block(cache.cell_index()?, Kind::Cell)?;
        if head.get(guard)? != entries.get(k)? {
            return Some(Boxed::NIL);
        }
        let cells = self.arena.block(head.get(storage)?.cell_index()?, Kind::Cell)?;
        let i = usize::try_from(entries.get(k + SITE_INDEX)?.int_value()?).ok()?;
        cells.get(i).copied().or(Some(Boxed::NIL))
    }

    /// `store!` on a cell word and an in-range index (see `item_hot`).
    #[inline(always)]
    pub fn store_hot(&mut self, cell: Boxed, i: Boxed, v: Boxed) -> Option<()> {
        let k = usize::try_from(i.int_value()?).ok()?;
        *self.arena.block_mut(cell.cell_index()?, Kind::Cell)?.get_mut(k)? = v;
        Some(())
    }
}
