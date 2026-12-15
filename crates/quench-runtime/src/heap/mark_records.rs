//! The serial mark's visit of the rarer record kinds, and the mark-bit helpers.

use super::*;

/// The bookkeeping that ends the serial visit of a value newly marked: its ephemerons are
/// told (`EphemeronWork::newly_marked`), with `$cell` its legacy cell when it has one. Only
/// the mark fields are borrowed (`mark_bits!`), so `$cell` may borrow from `slots`.
macro_rules! ephemeron_tail {
    ($heap:expr, $ctx:ident, $value:expr, $cell:expr) => {{
        let mark_bits = mark_bits!($heap);
        $ctx.ephemerons.newly_marked(
            $value,
            $cell,
            |target| mark_bits.is_marked(target),
            $ctx.work,
        );
    }};
}

impl Heap {
    /// Marks a legacy heap cell (`mark_rare_value`), the last kind a value can be.  // AUDIT(TOD-2541 #67) open work order (do it, then delete this comment; never delete it unfixed): Remove mark_legacy_cell: ordinary objects have one representation, record space, so this legacy cell arm is deleted.
    pub(super) fn mark_legacy_cell<R>(
        &mut self,
        value: Value,
        index: u32,
        ctx: &mut MarkCtx<'_, '_, R>,
    ) where
        R: FnMut(GcTraceKind, Value, u32, bool, &mut Vec<Value>),
    {
        let index = index as usize;
        let Some(slot) = self.slots.get_mut(index) else {
            return;
        };
        if slot.cell.is_none() {
            return;
        }
        if !Self::mark_serial(&self.marks, index) {
            return;
        }
        let cell = slot.cell.as_ref().unwrap();
        Self::children(
            value,
            cell,
            &self.properties,
            &self.extras_arena,
            &self.element_arena,
            &self.promise_rare,
            ctx.work,
            ctx.object_roots,
            ctx.trace_kind,
            &mut ctx.last_proto,
        );
        ephemeron_tail!(self, ctx, value, Some(cell));
    }

    /// Traces the parts of a small string.
    #[inline(never)]
    pub(super) fn mark_small_string(&mut self, local: RecordId, work: &mut Vec<Value>) {
        if self.small_strings.mark(local) {
            small_strings::trace_small(&self.small_strings, &mut self.string_records, local, work);
        }
    }

    /// Tells the weak map values waiting on a newly marked `value` (`EphemeronWork::newly_marked`).
    #[inline(never)]
    pub(super) fn notify_ephemerons_marked(
        &self,
        value: Value,
        cell: Option<&Cell>,
        ephemerons: &mut weak::EphemeronWork,
        work: &mut Vec<Value>,
    ) {
        let mark_bits = mark_bits!(self);
        ephemerons.newly_marked(value, cell, |target| mark_bits.is_marked(target), work);
    }

    #[inline(always)]
    pub(super) fn marked(marks: &[AtomicU64], index: usize) -> bool {
        let (word, mask) = slot_bit(index);
        marks[word].load(Ordering::Relaxed) & mask != 0
    }
    #[inline(always)]
    pub(super) fn mark_serial(marks: &[AtomicU64], index: usize) -> bool {
        let (word, mask) = slot_bit(index);
        mark_word_if_new(&marks[word], mask)
    }
    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn marked_words(marks: &[u64], index: usize) -> bool {
        let (word, mask) = slot_bit(index);
        marks[word] & mask != 0
    }
    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn snapshot_marks(marks: &[AtomicU64]) -> Vec<u64> {
        marks
            .iter()
            .map(|word| word.load(Ordering::Relaxed))
            .collect()
    }
    #[inline]
    pub(super) fn clear_marks(marks: &[AtomicU64]) {
        for word in marks {
            word.store(0, Ordering::Relaxed);
        }
    }
    #[cfg(debug_assertions)]
    #[inline]
    pub(super) fn restore_marks(marks: &[AtomicU64], words: &[u64]) {
        debug_assert_eq!(marks.len(), words.len());
        for (mark, value) in marks.iter().zip(words) {
            mark.store(*value, Ordering::Relaxed);
        }
    }
}
