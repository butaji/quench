use super::*;

#[test]
fn columns_meet_without_overlap_at_the_last_record() {
    let count = 2 * RECORDS_PER_BLOCK;
    let mut storage = Storage::<[u8; 3]>::reserve(count, count).unwrap();
    assert_eq!(storage.capacity(), 2);
    assert!(storage.is_empty());
    let records = storage.records().unwrap();
    let marks = storage.as_ptr();
    assert_eq!(marks.addr() - records.addr().get(), count * 3);
    // SAFETY: count is exactly the reserved number of records.
    let last = unsafe { records.add(count - 1) };
    unsafe { last.as_ptr().write(MaybeUninit::new([1, 2, 3])) };
    storage.push(RecordBlock::new());
    storage.push(RecordBlock::new());
    storage[0].occupied[0] = u64::MAX;
    assert_eq!(storage.as_ptr(), marks);
    assert_eq!(storage[1].occupied[0], 0);
    // SAFETY: the record was initialized above and the reservation is still live.
    assert_eq!(unsafe { last.as_ref().assume_init() }, [1, 2, 3]);
}

#[cfg(target_os = "linux")]
#[test]
fn reservation_faults_in_neither_column() {
    let count = RECORDS_PER_BLOCK * 128;
    let storage = Storage::<u64>::reserve(count, count).unwrap();
    let mapping = storage.mapping.as_ref().unwrap();
    let bytes = mapping.capacity() * size_of::<Unit<u64>>();
    let mut residency = vec![0; bytes.div_ceil(crate::heap::budget::page_bytes())];
    // SAFETY: the complete page-aligned mapping is live and the output
    // has one byte for each page, including any partial last page.
    let result = unsafe {
        libc::mincore(mapping.base().as_ptr().cast(), bytes, residency.as_mut_ptr())
    };
    assert_eq!(result, 0);
    assert!(residency.iter().all(|page| page & 1 == 0));
}

#[test]
fn absent_and_refused_reservations_have_no_metadata() {
    let empty = Storage::<u64>::default();
    assert!(empty.records().is_none());
    assert!(empty.is_empty());
    assert!(Storage::<u64>::reserve(0, 1).is_none());
}
