//! Watched prototypes: the layout changes a prototype's inheritors must hear of, and its watch subject.

use super::*;

impl Object {
    /// A change to what this object offers its inheritors, if it has any, made before it takes
    /// effect: the watches and code on its values retire (`prototype_values::note_layout_change`),
    /// and so do the proofs and the code whose chain holds it, through its subject (`ChainCell`,
    /// `Dependencies::hold_layouts`). A prototype with no subject (a restored heap's, or a copy's)
    /// is named by no cell, so the global epoch advances for the proofs still keyed by it, and
    /// all code holding a prototype's value retires.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::heap) fn note_prototype_layout_change(&self, extras: &ExtrasArena) {
        if self.was_used_as_prototype(extras) {
            self.note_watched_layout_change(extras);
        }
    }

    #[inline(never)]
    fn note_watched_layout_change(&self, extras: &ExtrasArena) {
        prototype_values::note_layout_change(self.exact_shape());
        if self.watched_subject(extras).is_some() {
            self.retire_watch(extras);
        } else {
            advance_prototype_layout_epoch();
        }
    }

    /// Retires the proofs that read this prototype's elements (`Heap::note_prototype_elements`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn note_prototype_elements_change(&self, extras: &impl ExtrasRead) {
        if self.was_used_as_prototype(extras) {
            self.retire_watch(extras);
        }
    }

    pub(in crate::heap::cell) fn retire_watch(&self, extras: &impl ExtrasRead) {
        if let Some(rare) = self.rare(extras) {
            rare.watch.retire();
        }
    }

    /// This prototype's subject in its heap's dependency table (`Heap::mark_prototype`).
    pub(crate) fn watch_as(&mut self, extras: &mut ExtrasArena, elements: &mut ElementArena, watch: super::super::dependencies::Watch) {
        self.rare_mut(extras, elements).watch = watch;
    }

    #[quench_macros::test_visible]
    /// This watched prototype's subject, if a heap's dependency table gave it one.
    pub(crate) fn watched_subject(&self, extras: &ExtrasArena) -> Option<u32> {
        self.rare(extras).and_then(|rare| rare.watch.subject())
    }

    /// Whether this object is an array's, which keeps named properties in the arena.
    pub(crate) fn is_array(&self) -> bool {
        self.meta() & OBJECT_ARRAY != 0
    }

}
