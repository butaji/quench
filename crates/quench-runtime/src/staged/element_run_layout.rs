// The element run header's layout, as native code reads it: ONE source for the layout. The runtime's
// `RunHeader` (`heap::element_arena`) is const-checked against `RunHeaderWords` and these offsets, and
// the stencil crate mounts this file (`stencils/layout.rs`), so both builds read the same numbers. Only
// `u32` fields in a `#[repr(C)]` struct, so the offsets are the same in both builds.
#![allow(dead_code)]

use core::mem::{offset_of, size_of};

/// A run's header, at the run's first word: five `u32` fields in three words (`align(8)`), then the
/// run's values. The runtime's `RunHeader` must match it in size, alignment and every offset below.
#[repr(C, align(8))]
#[derive(Clone, Copy, Debug)]
pub(crate) struct RunHeaderWords {
    /// Owners of this run; zero where no owner counts it.
    pub(crate) owners: u32,
    /// The values the run holds, with the `NARROW_LEN`, `DOUBLE_LEN` and origin flags.
    pub(crate) len: u32,
    /// The values the run has room for after its header, with the allocator's flags.
    pub(crate) capacity: u32,
    /// How many values below `len` are not int32s (`OTHERS_UNKNOWN` when uncounted).
    pub(crate) others: u32,
    /// The words of front room before the header; the allocation starts that many words before the id.
    pub(crate) front: u32,
}

/// The bytes a run's header takes, ahead of its values.
pub(crate) const ELEMENT_RUN_HEADER_BYTES: usize = size_of::<RunHeaderWords>();
/// The bytes one run id stride takes: a run's id is its first word's index in the arena.
pub(crate) const ELEMENT_RUN_STRIDE: u64 = size_of::<u64>() as u64;

/// Byte offsets of the header's fields from the run's first word.
pub(crate) const ELEMENT_RUN_OWNERS_OFFSET: usize = offset_of!(RunHeaderWords, owners);
pub(crate) const ELEMENT_RUN_LEN_OFFSET: usize = offset_of!(RunHeaderWords, len);
pub(crate) const ELEMENT_RUN_CAPACITY_OFFSET: usize = offset_of!(RunHeaderWords, capacity);
pub(crate) const ELEMENT_RUN_OTHERS_OFFSET: usize = offset_of!(RunHeaderWords, others);
pub(crate) const ELEMENT_RUN_FRONT_OFFSET: usize = offset_of!(RunHeaderWords, front);
