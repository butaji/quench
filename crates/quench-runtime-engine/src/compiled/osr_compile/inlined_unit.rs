//! The inlined unit of an inlining loop region: its frames (`unit_frames`), the call markers its inlined bodies
//! begin with (`insert_markers`, `marker_sites`), its jump targets and static field reads in unit PCs
//! (`localized_jumps`, `inlined_entry_fields`), and the unit they make up (`inlining_unit`).

#[allow(unused_imports)]
use crate::ext_traits::*;
