//! The heap of a residual program (`kinds`): objects of classes whose layouts the analysis
//! solves with the program. A class is its constructor's function; its fields are those the
//! constructor and later stores write, in the order of their first store, each a word of the
//! kind joined over every store to it. A function that hands no object to its caller owns the
//! objects it allocates, which die when it returns (`mark_regions`).
#[path = "heap/constructions.rs"]
mod constructions;
#[path = "heap/elements.rs"]
mod elements;
#[path = "heap/environments.rs"]
mod environments;
#[path = "heap/facts.rs"]
mod facts;
#[path = "heap/fields.rs"]
mod fields;
#[path = "heap/keys.rs"]
mod keys;
#[path = "heap/narrowing.rs"]
mod narrowing;
#[path = "heap/this_homes.rs"]
mod this_homes;

/// The bytes of an object field: a word, whatever its kind (the sealed record rows' own).
pub(super) use quench_runtime::staged::sealed::FIELD_BYTES;

/// The bytes past address 0 that no mapping holds (the first page): a read of a null object's
/// field there faults, so a maybe-null object's field read needs no test.
pub(super) const NULL_FAULT_BYTES: usize = 4096;

/// The word of a grown array's record that holds its length, an int32.
pub(super) const GROWN_LENGTH: usize = 0;
/// The word that holds the address of its values.
pub(super) const GROWN_VALUES: usize = 1;
/// The word that holds its values' capacity.
pub(super) const GROWN_CAPACITY: usize = 2;
/// The words of its record: its length, its values' address, their capacity.
pub(super) const GROWN_WORDS: usize = 3;
/// The values a grown array's record holds past its words from its construction, its first capacity: a growing
/// array's values move out only past them (`arena::quench_array_push`), as the C analogue's first block holds four.
pub(super) const INLINE_VALUES: usize = 4;

pub(super) use constructions::{construct, define_literal, failure, object_literal, ERRORS};
pub(super) use elements::{define_constants, define_element, literal_length, store_element};
pub(super) use environments::{capture, capture_home, captures, scopes, store_capture};
pub(super) use facts::{share_prototypes, Facts};
pub(super) use fields::{load_field, store_field, written_object};
pub(super) use keys::InternedKeys;
pub(super) use narrowing::{narrowed, observe_identity, pointer_comparison};
pub(super) use this_homes::{
    called_out, entry_fields, field_lookup_if_role, forwarded, publish, this_atom, this_fields,
    this_home,
};
