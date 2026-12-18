//! The lane stack's values: one allocation whose top is an address, as every activation's
//! window is, so a return truncates by storing the window's address.

use super::lane_activations::raw_bump_stack::RawBumpStack;
use crate::vm::engine_types::{LanePart, LANE_STACK_VALUES};
use crate::Value;

/// The context words below each window's register 0 (`register_file::FRAME_CONTEXT`): `top`
/// always has them free beneath it, so a window starts at `top` and the next at its end plus
/// these, and a return stores the window's address back as the top.
pub const CONTEXT: usize = super::register_file::FRAME_CONTEXT;
/// A lane's allocation holds at least this many windows' context words, so its first window has
/// room past its context.
const MIN_LANE_CONTEXT_WINDOWS: usize = 2;

/// The low bit of an activation's `WINDOW` word when its window is not the lane stack's: a
/// suspended frame's register file (a generator's, `FrameRecord`), which a return leaves
/// alone. A `Value` is word aligned, so the bit is free in an address.
pub const HEAP_WINDOW: usize = 1;
const _: () = assert!(std::mem::align_of::<Value>() > HEAP_WINDOW);

/// The values of a lane stack's windows, `base..top`, in an allocation of room up to `end`.
/// They hold no drop glue, so truncation and growth only move words.
#[repr(transparent)]
pub struct LaneValues {
    stack: RawBumpStack<Value>,
}

impl Default for LaneValues {
    fn default() -> Self {
        Self::with_capacity(0)
    }
}

impl LaneValues {
    fn initialize_context(base: *mut Value) {
        // SAFETY: callers provide capacity for the first window's context.
        unsafe {
            for word in 0..CONTEXT {
                base.add(word).write(Value::UNDEFINED);
            }
        }
    }

    pub(super) fn with_capacity(capacity: usize) -> Self {
        let mut stack = RawBumpStack::with_capacity(
            capacity.max(MIN_LANE_CONTEXT_WINDOWS * CONTEXT),
            CONTEXT,
            Self::end_of,
        );
        let base = stack.as_mut_ptr();
        Self::initialize_context(base);
        Self { stack }
    }

    pub(in crate::vm) fn from_lane(part: LanePart<Value, LANE_STACK_VALUES>) -> Self {
        // SAFETY: the lane part is aligned and large enough; initialize the context below.
        let mut stack = unsafe {
            RawBumpStack::from_lane(
                part,
                CONTEXT,
                Self::end_of,
            )
        };
        Self::initialize_context(stack.as_mut_ptr());
        Self { stack }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn capacity(&self) -> usize {
        self.stack.capacity()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn top(&self) -> *mut Value {
        self.stack.top_ptr()
    }

    /// The address of the top word, which emitted code bumps through a pointer as the lane does.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn top_word(&self) -> *mut *mut Value {
        self.stack.top_word()
    }

    /// The values that fit above the top.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn room(&self) -> usize {
        self.stack.room()
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn clear(&mut self) {
        // SAFETY: `CONTEXT` slots at `base` are always initialized within backing capacity.
        unsafe { self.stack.set_len(CONTEXT) };
    }

    /// The end `room` measures to: the next window's context words (`CONTEXT`) past the
    /// last window's registers stay within the allocation of `capacity` values at `base`.
    fn end_of(base: *mut Value, capacity: usize) -> *mut Value {
        base.wrapping_add(capacity.saturating_sub(CONTEXT).max(CONTEXT))
    }

    /// The addresses of the allocation, `base..end`: where the windows the stack allocated lie.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn span(&self) -> std::ops::Range<usize> {
        self.stack.span()
    }

    /// Ends the values at a returned activation's `WINDOW` word, unless it marks a window of
    /// another register file (`HEAP_WINDOW`), which frees nothing here.
    ///
    /// # Safety
    /// As `set_top`, for a stack window's word.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn release_window(&mut self, window: usize) {
        if window & HEAP_WINDOW == 0 {
            unsafe { self.stack.set_top(window as *mut Value) };
        }
    }

    /// Ends the values at `top`, an address within the allocation.
    ///
    /// # Safety
    /// `top` lies in `base..=end`, and the values below it are initialized.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn set_top(&mut self, top: *mut Value) {
        unsafe { self.stack.set_top(top) };
    }

    /// # Safety
    /// As `Vec::set_len`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn set_len(&mut self, len: usize) {
        unsafe { self.stack.set_len(len) };
    }

    /// Makes room for `additional` more values; whether the values moved.
    pub fn reserve(&mut self, additional: usize) -> bool {
        self.stack.reserve_with(additional, Self::end_of)
    }
}

crate::delegate_deref!(mut LaneValues => [Value], stack);
