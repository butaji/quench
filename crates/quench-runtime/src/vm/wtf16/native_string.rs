//! The flat string forms native code reads in place: a string record's discriminant, and where
//! each form keeps its units and their count. `FlatUnits` is `repr(u8)`, so a variant is a
//! `repr(C)` struct that starts with the tag, and the mirrors below name its fields' offsets
//! by the compiler's own layout. A record whose text is shared (`Repr::Shared`: Latin-1 and
//! UTF-16 text, ropes) is read through its handle to the `FlatUnits` its allocation holds once
//! made. Any other form (a slice, a wide or Latin-1 prefix, parts, an unflattened rope) is none
//! of the tags a row reads, and the row leaves at its miss.
use super::{FlatUnits, JsString, JsStringInner, Repr, ShortAscii};
use crate::staged::string_form::{SharedFormHead, ShortFormHead};
use std::cell::OnceCell;
use std::mem::{MaybeUninit, offset_of, transmute};
use std::ptr::NonNull;
use std::rc::Rc;

/// The offsets and sizes are the shared head's (`staged/string_form.rs`), which the stencils take too.
pub(crate) use crate::staged::string_form::{APPEND_UNITS_OFFSET, PREFIX_LENGTH_OFFSET};
// Widened as its source is: under the feature only.
#[cfg_attr(feature = "test-support", quench_macros::test_visible)]
pub(crate) use crate::staged::string_form::{
    INNER_FLAT_OFFSET, RECORD_SIZE, SHARED_LENGTH_OFFSET, SHARED_POINTER_OFFSET,
    SHARED_REPR_INNER_OFFSET, SHORT_LENGTH_OFFSET, SHORT_UNITS_OFFSET, shared_units_offset,
};
pub use quench_bjit::shared_words::string_tag::{
    TAG_ASCII, TAG_ASCII_PREFIX, TAG_LATIN1, TAG_OFFSET, TAG_SHARED_REPR, TAG_SHORT, TAG_WIDE,
};

/// The runtime's short form: the head with its inline `ShortAscii`.
type ShortForm = ShortFormHead<ShortAscii>;
/// The runtime's shared form: the head with its `Rc` handle.
type SharedForm<T> = SharedFormHead<Rc<T>>;

const _: () = assert!(size_of::<JsString>() == RECORD_SIZE);
const _: () = assert!(
    offset_of!(ShortForm, text) + offset_of!(ShortAscii, length) == SHORT_LENGTH_OFFSET as usize
);
const _: () = assert!(
    offset_of!(ShortForm, text) + offset_of!(ShortAscii, bytes) == SHORT_UNITS_OFFSET as usize
);
const _: () = assert!(offset_of!(SharedForm<str>, storage) == SHARED_POINTER_OFFSET as usize);
const _: () = assert!(offset_of!(SharedForm<[u8]>, storage) == SHARED_POINTER_OFFSET as usize);
const _: () = assert!(offset_of!(SharedForm<[u16]>, storage) == SHARED_POINTER_OFFSET as usize);

/// The bytes of a record-sized value, read only at its tag byte.
type RecordBytes = [MaybeUninit<u8>; RECORD_SIZE];
/// The tag byte rustc gives `Repr::Shared`: a record holding a dangling handle, only read as bytes.
const SHARED_REPR_TAG: u8 = {
    // SAFETY: a thin `Rc` is one non-null pointer, never followed or dropped here; the tag byte of
    // a `Repr` is initialized.
    unsafe {
        let handle = transmute::<NonNull<usize>, Rc<JsStringInner>>(NonNull::dangling());
        transmute::<Repr, RecordBytes>(Repr::Shared(handle))[TAG_OFFSET as usize].assume_init()
    }
};
/// The tag byte of an unset `OnceCell<FlatUnits>`, a shared record's units before they are made.
const UNSET_FLAT_TAG: u8 = {
    // SAFETY: the cell is as large as a record (asserted below), and its tag byte is initialized.
    unsafe {
        transmute::<OnceCell<FlatUnits>, RecordBytes>(OnceCell::new())[TAG_OFFSET as usize]
            .assume_init()
    }
};
const _: () = assert!(SHARED_REPR_TAG == TAG_SHARED_REPR);
const _: () = assert!(UNSET_FLAT_TAG == TAG_SHARED_REPR);
const _: () = assert!(offset_of!(Repr, Shared.0) == SHARED_REPR_INNER_OFFSET as usize);
// The cell is its `FlatUnits`'s bytes once set: as large, so its one field starts it and `Some`
// takes the niche, with the payload in place.
const _: () = assert!(size_of::<OnceCell<FlatUnits>>() == RECORD_SIZE);
const _: () =
    assert!(shared_units_offset() + offset_of!(JsStringInner, flat) as u64 == INNER_FLAT_OFFSET);
/// The runtime's prefix form: the head with its buffer's `Rc`.
type PrefixForm =
    crate::staged::string_form::PrefixFormHead<Rc<super::append_buffer::AppendBuffer<u8>>>;
const _: () = assert!(
    offset_of!(PrefixForm, buffer) == crate::staged::string_form::PREFIX_BUFFER_OFFSET as usize
);
const _: () = assert!(
    offset_of!(PrefixForm, length) == crate::staged::string_form::PREFIX_LENGTH_OFFSET as usize
);

#[cfg(test)]
#[test]
fn shared_units_offset_matches_rc() {
    let ascii: Rc<str> = Rc::from("probe");
    let wide: Rc<[u16]> = Rc::from([u16::from(b'a'), u16::from(b'b')]);
    let distance = |data: *const u8, handle: *const u8| {
        // SAFETY: a handle starts with the pointer to its allocation, which `SharedForm` places.
        let allocation = unsafe { (handle as *const usize).read() };
        (data as usize - allocation) as u64
    };
    assert_eq!(
        distance(
            Rc::as_ptr(&ascii) as *const u8,
            &ascii as *const Rc<str> as *const u8
        ),
        shared_units_offset()
    );
    assert_eq!(
        distance(
            Rc::as_ptr(&wide) as *const u8,
            &wide as *const Rc<[u16]> as *const u8
        ),
        shared_units_offset()
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The units of `string` as the offsets above read them: its form (the record, or the flat
    /// units behind a shared record's handle), then its tag, width and text.
    fn through_layout(string: &JsString) -> Option<(bool, Vec<u16>)> {
        let record = string as *const JsString as *const u8;
        // SAFETY: the offsets address `string`'s own bytes and the allocations its form shares.
        unsafe {
            let handle = (record.offset(SHARED_REPR_INNER_OFFSET as isize) as *const usize).read();
            let record = match record.offset(TAG_OFFSET as isize).read() {
                TAG_SHARED_REPR => (handle as *const u8).add(INNER_FLAT_OFFSET as usize),
                _ => record,
            };
            let tag = record.offset(TAG_OFFSET as isize).read();
            let word = |offset: i32| (record.offset(offset as isize) as *const usize).read();
            let (units, length, wide) = match tag {
                TAG_SHORT => (
                    record.add(SHORT_UNITS_OFFSET as usize),
                    record.offset(SHORT_LENGTH_OFFSET as isize).read() as usize,
                    false,
                ),
                TAG_ASCII | TAG_LATIN1 | TAG_WIDE => (
                    (word(SHARED_POINTER_OFFSET) as *const u8).add(shared_units_offset() as usize),
                    word(SHARED_LENGTH_OFFSET),
                    tag == TAG_WIDE,
                ),
                _ => return None,
            };
            Some((
                wide,
                (0..length)
                    .map(|at| {
                        if wide {
                            (units as *const u16).add(at).read()
                        } else {
                            u16::from(units.add(at).read())
                        }
                    })
                    .collect(),
            ))
        }
    }

    #[test]
    fn the_offsets_read_each_flat_form_of_a_string_record() {
        let long = "x".repeat(crate::vm::wtf16::SHORT_ASCII_CAPACITY + 9);
        let wide = JsString::from_units(&[0x61, 0x20ac, 0xd800]);
        for text in ["", "a", "short text", long.as_str()] {
            let string = JsString::from_str(text);
            let expected: Vec<u16> = text.bytes().map(u16::from).collect();
            assert_eq!(through_layout(&string), Some((false, expected)), "{text:?}");
        }
        // Latin-1 and UTF-16 units live behind `Repr::Shared`, read through its handle.
        assert_eq!(
            through_layout(&wide),
            Some((true, vec![0x61, 0x20ac, 0xd800]))
        );
        let latin1 = JsString::from_str("a\u{a7}\u{ff}");
        assert_eq!(
            through_layout(&latin1),
            Some((false, vec![0x61, 0xa7, 0xff]))
        );
    }

    #[test]
    fn a_rope_reads_through_its_handle_once_flat() {
        let leaf = vec![0xa7; crate::vm::wtf16::ROPE_LEAF_MAX_UNITS + 1];
        let half = JsString::from_units(&leaf);
        let rope = half.concat(&half).expect("within the string length limit");
        assert_eq!(
            through_layout(&rope),
            None,
            "an unset cell is no form a row reads"
        );
        rope.flat();
        assert_eq!(
            through_layout(&rope),
            Some((false, [leaf.clone(), leaf].concat()))
        );
    }

    #[test]
    fn a_slice_is_none_of_the_forms_a_row_reads() {
        let long = JsString::from_str(&"y".repeat(crate::vm::wtf16::SHORT_ASCII_CAPACITY * 3));
        assert_eq!(through_layout(&long.substring(1..40)), None);
    }
}
