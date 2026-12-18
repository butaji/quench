//! The lane stack's activations: one allocation whose top is an address, as the values' top
//! is (`LaneValues`), so a push or a pop moves one word and no length becomes a division.

use super::engine_types::{Activation, LanePart, KIND_OFFSET, LANE_STACK_ACTIVATIONS};
#[path = "raw_bump_stack.rs"]
pub(super) mod raw_bump_stack;
use crate::staged::frame::KIND_NATIVE;
use raw_bump_stack::RawBumpStack;

/// The activations of a lane stack, `base..top`, in an allocation of room up to `end`. An
/// activation holds no drop glue, so truncation only moves the top.
#[repr(transparent)]
pub struct LaneActivations {
    stack: RawBumpStack<Activation>,
}

impl Default for LaneActivations {
    fn default() -> Self {
        Self::with_capacity(0)
    }
}

impl LaneActivations {
    pub(in crate::vm) fn from_lane(part: LanePart<Activation, LANE_STACK_ACTIVATIONS>) -> Self {
        // SAFETY: the lane part is aligned and large enough; no slot is read before written.
        let stack = unsafe {
            RawBumpStack::from_lane(
                part,
                0,
                Self::end_of,
            )
        };
        Self { stack }
    }

    fn end_of(base: *mut Activation, capacity: usize) -> *mut Activation {
        base.wrapping_add(capacity)
    }

    #[quench_macros::test_visible]
    pub(super) fn with_capacity(capacity: usize) -> Self {
        Self {
            stack: RawBumpStack::with_capacity(capacity, 0, Self::end_of),
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn len(&self) -> usize {
        self.stack.len()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn capacity(&self) -> usize {
        self.stack.capacity()
    }

    /// The address the next activation is written at.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn top_ptr(&self) -> *mut Activation {
        self.stack.top_ptr()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn is_empty(&self) -> bool {
        self.stack.is_empty()
    }

    /// The address of the top word, which emitted code bumps through a pointer as the lane does.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn top_word(&self) -> *mut *mut Activation {
        self.stack.top_word()
    }

    /// The tag of the kind of `slot`'s activation, read without a reference to the activation:
    /// a native frame has written only its prefix and this tag.
    ///
    /// # Safety
    /// `slot` is below `top`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    unsafe fn tag(slot: *const Activation) -> u8 {
        unsafe { slot.cast::<u8>().add(KIND_OFFSET).read() }
    }

    /// Whether the innermost activation is a native frame the lane has not linked
    /// (`ActivationKind::Native`): the one test a helper makes before it observes the stack.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn top_is_native(&self) -> bool {
        // SAFETY: a non-empty region's slot below `top` holds at least its tag.
        !self.is_empty() && unsafe { Self::tag(self.top_ptr().sub(1)) } == KIND_NATIVE
    }

    /// How many native frames on top are unlinked, which a link walks outermost first.
    pub fn unlinked(&self) -> usize {
        let base = self.stack.as_ptr();
        let top = self.top_ptr();
        let mut slot = top as *const Activation;
        // SAFETY: each slot below `top` holds at least its tag.
        while slot != base && unsafe { Self::tag(slot.sub(1)) } == KIND_NATIVE {
            slot = unsafe { slot.sub(1) };
        }
        RawBumpStack::distance(slot, top)
    }

    /// How many frames on top belong to a running native body, linked or not: those whose
    /// prefix names a callee, which the lane clears when it continues in them.
    #[inline]
    pub fn native_depth(&self) -> usize {
        let base = self.stack.as_ptr();
        let top = self.top_ptr();
        let mut slot = top as *const Activation;
        // SAFETY: each slot below `top` holds at least its prefix.
        while slot != base && !unsafe { (*slot.sub(1)).callee.is_null() } {
            slot = unsafe { slot.sub(1) };
        }
        RawBumpStack::distance(slot, top)
    }

    /// Ends the native body of the frames below depth `above` that still name one, from the
    /// innermost out: the lane continues in them, so the context, not their descriptor, holds
    /// their state from now on.
    pub fn retire_bodies(&mut self, above: usize) {
        for depth in (0..above).rev() {
            let slot = self.slot(depth);
            // SAFETY: each slot below `top` holds at least its prefix.
            let native = unsafe { &mut *slot };
            if native.callee.is_null() || native.body == 0 {
                break;
            }
            native.body = 0;
        }
    }

    /// The slot of the activation `depth` above the base, which holds at least its prefix
    /// below `top`: written whole once linked.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn slot(&mut self, depth: usize) -> *mut Activation {
        self.stack.as_mut_ptr().wrapping_add(depth)
    }

    /// Drops the innermost activation, which holds no drop glue; its slot stays as it is,
    /// unread by the region, until the next push.
    ///
    /// # Safety
    /// The region is not empty.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn discard_top(&mut self) {
        unsafe { self.stack.discard_top() };
    }

    /// # Safety
    /// `len` activations below it are initialized, within the capacity.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn set_len(&mut self, len: usize) {
        unsafe { self.stack.set_len(len) };
    }

    /// # Safety
    /// The activations' room holds one more.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn push_unchecked(&mut self, activation: Activation) {
        unsafe { self.stack.push_unchecked(activation) };
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn pop(&mut self) -> Option<Activation> {
        self.stack.pop()
    }

    pub fn truncate(&mut self, len: usize) {
        self.stack.truncate(len);
    }

    /// Makes room for `additional` more activations; whether they moved.
    pub fn reserve(&mut self, additional: usize) -> bool {
        self.stack.reserve_with(additional, Self::end_of)
    }
}

crate::delegate_deref!(mut LaneActivations => [Activation], stack);
