//! The leaf forms one inlining round has built, one slot per defined function, so a lookup by
//! callee index is a load; the count of held forms bounds them against `BUILT_LEAVES`.

use super::*;

pub(super) struct BuiltLeaves {
    forms: Box<[Option<std::rc::Rc<Leaf>>]>,
    held: usize,
}

impl BuiltLeaves {
    /// No form built, for a round over `functions` defined functions.
    #[inline]
    pub(super) fn new(functions: usize) -> Self {
        Self {
            forms: vec![None; functions].into_boxed_slice(),
            held: 0,
        }
    }

    /// The form built for defined `index`, if it is held.
    #[inline]
    pub(super) fn get(&self, index: usize) -> Option<&std::rc::Rc<Leaf>> {
        self.forms[index].as_ref()
    }

    /// The number of forms held.
    #[inline]
    pub(super) fn len(&self) -> usize {
        self.held
    }

    /// Drops every held form.
    #[inline]
    pub(super) fn clear(&mut self) {
        self.forms.fill(None);
        self.held = 0;
    }

    /// Holds `leaf` as the form of defined `index`, replacing one already held.
    #[inline]
    pub(super) fn insert(&mut self, index: usize, leaf: std::rc::Rc<Leaf>) {
        self.held += usize::from(self.forms[index].replace(leaf).is_none());
    }
}
