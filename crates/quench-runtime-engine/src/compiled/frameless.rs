//! The callee admission cache of native code. An admitted user function's entry (`CallEntry`)
//! is cached by callee value for the collection epoch it was admitted in (`general_frameless_admit`,
//! `admission.rs`): a lane reads an inlined callee's dense capture slots from it
//! (`emit_admitted_captures`), and each closure of an admitted function shares the function's entry.
use super::JsStepDispatch;
#[allow(unused_imports)]
use crate::ext_traits::*;

#[path = "frameless/admission.rs"]
pub(crate) mod admission;
pub(crate) use admission::general_frameless_admit;

const CACHE_ENTRIES: usize = 256;
/// `CallEntry::meta`'s fields above its function: the register count, then the parameter count.
const META_REGISTERS: u32 = u32::BITS;
const META_PARAMS: u32 = META_REGISTERS + u16::BITS;
/// `CallEntry::this`: the receiver as passed (a strict body), or no `this` slot (an arrow's
/// is lexical). Any other value is the global object a sloppy body binds for `undefined`
/// or `null`.
const THIS_RECEIVER: u64 = 0;
const THIS_NONE: u64 = 1;

use quench_runtime::vm::engine_types::FramelessCallEntry as CallEntry;

pub(crate) use quench_runtime::vm::engine_types::CalleeAdmissions;

/// A boxed slice of `len` zeroed elements. The allocation is zeroed by the allocator, which
/// backs a large one with fresh pages it commits by first touch: the cache pays resident
/// memory only for the entries a run reaches, not for all of them at binding.
///
/// # Safety
/// All-zero bytes are a valid `T`.
unsafe fn zeroed_boxed_slice<T>(len: usize) -> Box<[T]> {
    let layout = std::alloc::Layout::array::<T>(len).expect("frameless cache layout");
    // SAFETY: the layout is nonzero-sized, as the cache holds entries.
    let base = unsafe { std::alloc::alloc_zeroed(layout) }.cast::<T>();
    if base.is_null() {
        std::alloc::handle_alloc_error(layout);
    }
    // SAFETY: `len` zeroed elements the box owns, freed by `Box`'s deallocation with the same
    // layout; zeroed bytes are valid per the caller's contract.
    unsafe { Box::from_raw(std::ptr::slice_from_raw_parts_mut(base, len)) }
}

#[quench_macros::ext(CalleeAdmissionsOps1)]
impl CalleeAdmissions {
    fn cache(&self) -> &[CallEntry] {
        self.cache.get_or_init(|| {
            // SAFETY: `CallEntry` is a struct of `u64` words, whose all-zero bytes are its default.
            unsafe { zeroed_boxed_slice(CACHE_ENTRIES) }
        })
    }

    fn cache_mut(&mut self) -> &mut [CallEntry] {
        self.cache();
        self.cache.get_mut().expect("made above")
    }

    /// Binds a general entry's payload to the call cache its native code reads admissions from.
    pub(crate) fn bind(&self, dispatch: &mut JsStepDispatch) {
        dispatch.call_cache = self.cache().as_ptr() as usize;
    }
}
