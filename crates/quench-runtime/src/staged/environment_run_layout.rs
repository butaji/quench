// The environment run's layout, as native code reads it: ONE source for the layout. The runtime's
// `EnvironmentRunHeader` (`heap::environment_arena`) is const-checked against these offsets, and the
// stencil crate mounts this file (`stencils/layout.rs`), so both builds read the same numbers. Only
// `u32`/`u64` fields in a `#[repr(C)]` struct, so the offsets are the same in both builds.
#![allow(dead_code)]

use core::mem::{offset_of, size_of};

/// A run's header, at the run's first word: its slot words, its flags, its collection link, then the
/// run's slots. The runtime's `EnvironmentRunHeader` must match it in size, alignment and every offset.
#[repr(C, align(8))]
#[derive(Clone, Copy, Debug)]
pub(crate) struct EnvironmentRunHeaderWords {
    /// The slot words the run's body holds: its dense slots, or a sparse run's listing (its owner
    /// and listed pairs) included.
    pub(crate) len: u32,
    /// `ENVIRONMENT_RUN_SPARSE` on a sparse run, zero otherwise.
    pub(crate) flags: u32,
    /// The collection epoch the link was made in, plus one; zero for no link.
    pub(crate) epoch: u64,
    /// The parent environment's record id, as the link recorded it.
    pub(crate) parent: u32,
    /// The parent environment's run, which a capture walk hops to in the same collection.
    pub(crate) parent_run: u32,
}

/// The bytes a run's header takes, ahead of its slots.
pub(crate) const ENVIRONMENT_RUN_HEADER_BYTES: usize = size_of::<EnvironmentRunHeaderWords>();
/// The bytes one run id stride takes: a run's id is its first word's index in the arena.
pub(crate) const ENVIRONMENT_RUN_STRIDE: u64 = size_of::<u64>() as u64;

/// Byte offsets of the header's fields from the run's first word.
pub(crate) const ENVIRONMENT_RUN_LEN_OFFSET: usize = offset_of!(EnvironmentRunHeaderWords, len);
pub(crate) const ENVIRONMENT_RUN_FLAGS_OFFSET: usize = offset_of!(EnvironmentRunHeaderWords, flags);
pub(crate) const ENVIRONMENT_RUN_EPOCH_OFFSET: usize = offset_of!(EnvironmentRunHeaderWords, epoch);
pub(crate) const ENVIRONMENT_RUN_PARENT_OFFSET: usize = offset_of!(EnvironmentRunHeaderWords, parent);
pub(crate) const ENVIRONMENT_RUN_PARENT_RUN_OFFSET: usize =
    offset_of!(EnvironmentRunHeaderWords, parent_run);

/// The flags bit of a sparse run: its body lists the slots it does not share with its owner.
pub(crate) const ENVIRONMENT_RUN_SPARSE: u32 = 1;

/// The low bit of a storage word that names an arena run: the run's id above it. A storage laid out
/// in place names its header's address instead, which is word-aligned, so its low bit is clear.
pub(crate) const ENVIRONMENT_RUN_TAG: u64 = 1;
