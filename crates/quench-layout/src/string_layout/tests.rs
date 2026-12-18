
use super::*;

const TEST_PARTS_SLOT: u32 = 42;

#[test]
fn parts_record_encodes_and_reads_slab_slot() {
    let record = StringRecordHead::parts(TEST_PARTS_SLOT);
    assert!(record.is_parts());
    assert_eq!(record.held_slot(), Some(TEST_PARTS_SLOT));
    assert!(!record.is_flat());
    assert!(!record.is_rope());
    assert_eq!(record.rope_halves(), None);
    assert_eq!(record.text().run, NO_RUN);
    assert_eq!(record.payload_bytes(), 0);
}

#[test]
fn view_names_owner_and_owns_no_units() {
    const VIEW_OWNER: u32 = 7;
    const VIEW_RUN: u32 = 9;
    const VIEW_LEN: u32 = 100;
    let text = StringText::view(KIND_ASCII, VIEW_LEN, VIEW_RUN, VIEW_OWNER);
    assert_eq!(text.kind, KIND_ASCII);
    assert_eq!(text.len, VIEW_LEN);
    assert_eq!(text.run, VIEW_RUN);
    assert_eq!(text.left, VIEW_OWNER);
    assert_eq!(text.right, NO_RUN);
    let record = StringRecordHead::flat(text, true);
    assert!(record.is_flat());
    assert_eq!(record.view_owner(), Some(VIEW_OWNER));
    assert_eq!(record.payload_bytes(), 0);
}

#[test]
fn owning_flat_record_has_no_view_owner() {
    let record = StringRecordHead::flat(StringText::flat(KIND_ASCII, 5, 3), true);
    assert_eq!(record.view_owner(), None);
    assert_eq!(record.payload_bytes(), 5);
    let rope = StringRecordHead::rope(5, 1, 2, true);
    assert_eq!(rope.view_owner(), None);
}

#[test]
fn pieces_record_encodes_length_and_slab_slot() {
    const PIECES_LEN: u32 = 9000;
    const TEST_PIECES_SLOT: u32 = 5;
    let record = StringRecordHead::pieces(PIECES_LEN, TEST_PIECES_SLOT, true);
    assert!(record.is_pieces());
    assert!(!record.is_parts());
    assert_eq!(record.held_slot(), Some(TEST_PIECES_SLOT));
    assert_eq!(record.len(), PIECES_LEN as usize);
    assert!(record.ascii());
    assert!(!record.is_flat());
    assert!(!record.is_rope());
    assert_eq!(record.view_owner(), None);
    assert_eq!(record.payload_bytes(), 0);
}
