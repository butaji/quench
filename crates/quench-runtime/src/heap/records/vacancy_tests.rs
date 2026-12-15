use super::{OCCUPANCY_WORD_BITS, RECORDS_PER_BLOCK, RecordSpace};

const TEST_CAPACITY: usize = 2 * RECORDS_PER_BLOCK;
const EXHAUSTED_VALUE: u64 = u64::MAX;

#[test]
fn fresh_claims_cross_blocks_and_return_the_input_on_exhaustion() {
    let mut records: RecordSpace<u64, TEST_CAPACITY> = RecordSpace::default();
    for expected in 0..TEST_CAPACITY {
        let value = expected as u64;
        let id = records.try_insert(value).unwrap();
        assert_eq!(id as usize, expected);
        // SAFETY: insertion returned this initialized live ID.
        assert_eq!(unsafe { *records.get_live(id) }, value);
    }
    assert_eq!(records.live_count(), TEST_CAPACITY);
    assert_eq!(records.try_insert(EXHAUSTED_VALUE), Err(EXHAUSTED_VALUE));
}

#[test]
fn sparse_snapshot_rejects_invalid_ids_and_reuses_only_vacancies() {
    use crate::heap::image_pages::ImagePages;
    type Records = RecordSpace<u64, TEST_CAPACITY>;
    let restored = [0, OCCUPANCY_WORD_BITS - 1, RECORDS_PER_BLOCK];
    let last = restored[restored.len() - 1];
    let mut source = Records::default();
    let mut live = vec![0; (last + 1).div_ceil(OCCUPANCY_WORD_BITS)];
    for id in 0..=last {
        source.try_insert(id as u64).unwrap();
        if restored.contains(&id) {
            live[id / OCCUPANCY_WORD_BITS] |= 1 << (id % OCCUPANCY_WORD_BITS);
        }
    }
    let high = (last + 1) as u32;
    let pages = || ImagePages::copied(source.image_bytes());
    let mut invalid = live.clone();
    *invalid.last_mut().unwrap() |= 1 << ((last + 1) % OCCUPANCY_WORD_BITS);
    assert!(Records::default().restore_image(pages(), high, &invalid).is_none());
    let mut records = Records::default();
    records.restore_image(pages(), high, &live).unwrap();
    let vacancies = (0..=last).rev().filter(|id| !restored.contains(id));
    for expected in vacancies.chain(last + 1..TEST_CAPACITY) {
        let id = records.try_insert(expected as u64).unwrap();
        assert_eq!(id as usize, expected);
    }
    assert_eq!(records.live_count(), TEST_CAPACITY);
    for id in 0..TEST_CAPACITY {
        // SAFETY: the increasing snapshot and subsequent insertions filled every ID once.
        assert_eq!(unsafe { *records.get_live(id as u32) }, id as u64);
    }
    assert_eq!(records.try_insert(EXHAUSTED_VALUE), Err(EXHAUSTED_VALUE));
}

#[test]
fn reservation_owns_the_only_record_base_and_capacity() {
    let mut space = RecordSpace::<u64, TEST_CAPACITY>::default();
    assert_eq!(space.capacity(), 0);
    assert!(space.base_ptr().is_none());
    assert!(space.image_bytes().is_empty());
    assert!(space.claim_uninit_quick().is_none());

    let id = space.try_insert(42).unwrap();
    let base = space.base_ptr().unwrap();
    assert_eq!(space.capacity(), TEST_CAPACITY);
    assert_eq!(space.record_ptr(id).cast_const(), base);
    assert!(space.ensure_reserved());
    assert_eq!(space.base_ptr(), Some(base));
    assert_eq!(space.image_bytes(), &42u64.to_ne_bytes());
}

#[test]
fn failed_reservation_does_not_reopen_on_insert() {
    let mut space = RecordSpace::<u64, TEST_CAPACITY>::default();
    space.reservation_failed = true;
    assert_eq!(space.try_insert(7), Err(7));
    assert!(space.base_ptr().is_none());
    assert_eq!(space.capacity(), 0);
    assert!(space.image_bytes().is_empty());
}
