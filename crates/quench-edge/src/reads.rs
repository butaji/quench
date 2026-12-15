//! Facts whose test reads the runtime's state. The edge inverts the dependency: `Reads` is the one set of queries the
//! facts need, each answered in plain data (a bool, a `u32`, a raw word), and the engine implements it over its VM. The
//! prover is here, so the proof is minted by this crate, never by the engine.

use crate::proof::{Fact, Proven, check_with, sealed::Sealed};

/// The queries the read facts make of the runtime. Each answers in plain data; no runtime type crosses the edge.
pub trait Reads {
    fn is_private_name(&self, atom: u32) -> bool;
    fn reads_function_info(&self, atom: u32) -> bool;
    fn length_atom(&self) -> u32;
    fn is_string(&self, value: u64) -> bool;
    fn field_site_hashed(&self, site: u16) -> bool;
    fn tracks_slot_representations(&self) -> bool;
    fn is_record_array(&self, value: u64) -> bool;
    fn cell_own_hint(&self, object: u64, site: u16) -> Option<(u32, u16)>;
    fn holds_ordinary_elements(&self, value: u64) -> bool;
    fn has_cross_entry(&self, callee: u64) -> bool;
    fn admits_across(&self) -> bool;
    fn native_index(&self, callee: u64) -> Option<u32>;
    fn has_length_read(&self, receiver: u64) -> bool;
    fn is_narrow_layout(&self, layout: u32) -> bool;
}

/// Defines a read fact: its marker, its subject, and its prover over `Reads`. Its `holds` is the expression in the body,
/// evaluated against the reads, so the check never leaves this crate.
macro_rules! read_fact {
    ($(#[$meta:meta])* $marker:ident, $subject:ty, |$reads:ident, $s:ident| $holds:expr, $prover:ident) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub struct $marker;
        impl Sealed for $marker {}
        impl Fact for $marker {
            type Subject = $subject;
        }
        pub fn $prover<R: Reads>($reads: &R, $s: $subject) -> Option<Proven<$marker>> {
            let holds = $holds;
            check_with($marker, $s, holds)
        }
    };
}

read_fact!(
    /// The `length` read takes function information: the atom is the `length` atom, which the function record reads.
    LengthInfo, u32,
    |reads, atom| reads.reads_function_info(atom) && atom == reads.length_atom(),
    prove_length_info
);

read_fact!(
    /// A private name's first read, whose base is not the nested one. The subject is `(atom, base is nested)`.
    PrivateFirstRead, (u32, bool),
    |reads, s| reads.is_private_name(s.0) && !s.1,
    prove_private_first_read
);

read_fact!(
    /// A named first read that is neither a local, a private name nor a function-information read. The subject is
    /// `(atom, base is local, base is nested)`.
    OwnFirstRead, (u32, bool, bool),
    |reads, s| !s.1
        && !(reads.is_private_name(s.0) && !s.2)
        && !(reads.reads_function_info(s.0) && s.0 == reads.length_atom()),
    prove_own_first_read
);

read_fact!(
    /// A string receiver: the word is a direct string or a rope the runtime reads as a string.
    StringLength, u64,
    |reads, receiver| reads.is_string(receiver),
    prove_string_length
);

read_fact!(
    /// A site whose entries moved to the hash.
    HashedSite, u16,
    |reads, site| reads.field_site_hashed(site),
    prove_hashed_site
);

read_fact!(
    /// The script's slot representations are tracked, which the plain store row defers to its tracked site.
    TrackedRepresentations, (),
    |reads, _s| reads.tracks_slot_representations(),
    prove_tracked_representations
);

read_fact!(
    /// A layout whose storage form is narrow.
    NarrowLayout, u32,
    |reads, layout| reads.is_narrow_layout(layout),
    prove_narrow_layout
);

read_fact!(
    /// A typed array, DataView, Map or Set receiver's `length`.
    TypedLength, u64,
    |reads, receiver| reads.has_length_read(receiver),
    prove_typed_length
);

read_fact!(
    /// The callee has a cross-program entry in the lane's cross targets.
    CrossEntry, u64,
    |reads, callee| reads.has_cross_entry(callee),
    prove_cross_entry
);

read_fact!(
    /// Cached calls are admitted: the lane is neither refused nor running without script hosts.
    CrossAdmitted, (),
    |reads, _s| reads.admits_across(),
    prove_cross_admitted
);

read_fact!(
    /// The receiver's elements are ordinary: writable, extensible, non-exotic, with no element facts that block a store.
    OrdinaryElements, u64,
    |reads, base| reads.holds_ordinary_elements(base),
    prove_ordinary_elements
);

/// The callee is a native function: the proof names its native by index.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NativeCallee;
impl Sealed for NativeCallee {}
impl Fact for NativeCallee {
    type Subject = u64;
}

/// `NativeCallee`: the callee is native, and the index of its `Native` is returned with the proof.
pub fn prove_native_callee<R: Reads>(reads: &R, callee: u64) -> Option<(u32, Proven<NativeCallee>)> {
    let index = reads.native_index(callee)?;
    let proof = check_with(NativeCallee, callee, true)?;
    Some((index, proof))
}

/// A cell store's receiver is a record array with no tracked representations, and the cell hint is found. The subject
/// is `(object, site)`; `admissible` is the caller's store-side test (stored, not this store, not in a loop).
pub fn prove_cell_store<R: Reads>(
    reads: &R,
    (object, site): (u64, u16),
    admissible: bool,
) -> Option<((u32, u16), Proven<CellStore>)> {
    if !admissible || !reads.is_record_array(object) || reads.tracks_slot_representations() {
        return None;
    }
    let cell = reads.cell_own_hint(object, site)?;
    let proof = check_with(CellStore, (object, site), true)?;
    Some((cell, proof))
}

/// The store to an array's own field, with its layout and slot from the cell hint.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CellStore;
impl Sealed for CellStore {}
impl Fact for CellStore {
    type Subject = (u64, u16);
}
