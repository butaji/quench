use super::*;

fn layout(size: usize) -> Layout {
    Layout::from_size_align(size, 16).unwrap()
}

/// The arena is process-wide; tests that read its state take this lock.
static SERIAL: Mutex<()> = Mutex::new(());

fn serial() -> std::sync::MutexGuard<'static, ()> {
    SERIAL.lock().unwrap_or_else(PoisonError::into_inner)
}

#[test]
fn classes_round_up_to_powers_of_two() {
    assert_eq!(pow2_class_of(MAX_SMALL_BYTES + 1), 0);
    assert_eq!(pow2_class_of(1 << MIN_SHIFT), 0);
    assert_eq!(pow2_class_of((1 << MIN_SHIFT) + 1), 1);
    assert_eq!(pow2_class_of(1 << MAX_SHIFT), CLASSES - 1);
}

#[test]
fn only_adopting_threads_and_large_sizes_apply() {
    let _guard = serial();
    assert!(
        !applies(layout(MAX_SMALL_BYTES + 1)),
        "this test thread has not adopted"
    );
    adopt();
    assert!(applies(layout(MAX_SMALL_BYTES + 1)));
    assert!(!applies(layout(MAX_SMALL_BYTES)));
    assert!(!applies(layout((1 << MAX_SHIFT) + 1)));
    assert!(!applies(
        Layout::from_size_align(4096, MAX_ALIGN * 2).unwrap()
    ));
    let _ = ADOPTED.try_with(|adopted| adopted.set(false));
}

#[test]
fn a_freed_block_serves_the_next_request_of_its_class() {
    let _guard = serial();
    adopt();
    let first = alloc(layout(3000));
    assert!(owns(first) && !first.is_null());
    free(first, layout(3000));
    assert_eq!(alloc(layout(4096)), first, "3000 and 4096 share a class");
    free(first, layout(4096));
    release_phase();
}

#[test]
fn blocks_are_aligned_and_do_not_overlap() {
    let _guard = serial();
    adopt();
    let sizes = [2000usize, 5000, 70_000, 2000];
    let blocks: Vec<_> = sizes.iter().map(|&size| alloc(layout(size))).collect();
    for (&block, &size) in blocks.iter().zip(&sizes) {
        assert_eq!(block as usize % MAX_ALIGN, 0);
        if size > PAGE_BYTES {
            assert_eq!(
                block as usize % PAGE_BYTES,
                0,
                "release returns whole pages only"
            );
        }
        // SAFETY: the block holds `size` bytes.
        unsafe { block.write_bytes(0xAB, size) };
    }
    let mut spans: Vec<_> = blocks
        .iter()
        .zip(&sizes)
        .map(|(&b, &s)| (b as usize, s))
        .collect();
    spans.sort_unstable();
    assert!(
        spans
            .windows(2)
            .all(|pair| pair[0].0 + pair[0].1 <= pair[1].0)
    );
    for (&block, &size) in blocks.iter().zip(&sizes) {
        free(block, layout(size));
    }
    release_phase();
}

#[test]
fn release_with_nothing_live_resets_and_zeroes_the_span() {
    let _guard = serial();
    adopt();
    let block = alloc(layout(8192));
    // SAFETY: the block holds 8192 bytes.
    unsafe { block.write_bytes(0xCD, 8192) };
    free(block, layout(8192));
    release_phase();
    assert_eq!(lock().used, 0);
    let again = alloc(layout(8192));
    assert_eq!(again, block, "the reset arena hands out its start again");
    // SAFETY: as above.
    assert!(
        unsafe { std::slice::from_raw_parts(again, 8192) }
            .iter()
            .all(|&byte| byte == 0)
    );
    free(again, layout(8192));
    release_phase();
}

#[test]
fn a_live_block_survives_a_release_and_free_blocks_stay_usable() {
    let _guard = serial();
    adopt();
    let size = PAGE_BYTES;
    let (live, spare) = (alloc(layout(size)), alloc(layout(size)));
    // SAFETY: both hold `size` bytes.
    unsafe { live.write_bytes(0x5A, size) };
    unsafe { spare.write_bytes(0x5A, size) };
    free(spare, layout(size));
    release_phase();
    // SAFETY: `live` was not freed.
    assert!(
        unsafe { std::slice::from_raw_parts(live, size) }
            .iter()
            .all(|&byte| byte == 0x5A)
    );
    assert_eq!(
        alloc(layout(size)),
        spare,
        "the released block is still in its list"
    );
    free(spare, layout(size));
    free(live, layout(size));
    release_phase();
}

/// Whether each page of `[start, start + bytes)` is resident.
fn resident(start: *const u8, bytes: usize) -> Vec<bool> {
    let mut pages = vec![0u8; bytes / PAGE_BYTES];
    // SAFETY: the range is mapped and page-aligned; `pages` holds one byte per page.
    let status = unsafe { libc::mincore(start as *mut libc::c_void, bytes, pages.as_mut_ptr()) };
    assert_eq!(status, 0);
    pages.iter().map(|&flags| flags & 1 != 0).collect()
}

#[test]
fn a_live_block_releases_the_tail_its_request_leaves_dirty() {
    let _guard = serial();
    adopt();
    let (large, small) = (1usize << 16, 33_000usize);
    let dirty = alloc(layout(large));
    // SAFETY: the block holds `large` bytes.
    unsafe { dirty.write_bytes(0xEE, large) };
    free(dirty, layout(large));
    let block = alloc(layout(small));
    assert_eq!(block, dirty, "the freed block serves the smaller request");
    // SAFETY: the block holds `small` bytes.
    unsafe { block.write_bytes(0x5A, small) };
    let tail = block as usize + small.next_multiple_of(PAGE_BYTES);
    let tail_bytes = large - small.next_multiple_of(PAGE_BYTES);
    assert!(resident(tail as *const u8, tail_bytes).iter().all(|&r| r));
    release_phase();
    assert!(!resident(tail as *const u8, tail_bytes).iter().any(|&r| r));
    // SAFETY: `block` was not freed.
    assert!(unsafe { std::slice::from_raw_parts(block, small) }
        .iter()
        .all(|&byte| byte == 0x5A));
    free(block, layout(small));
    release_phase();
}

#[test]
fn freed_buddies_join_and_serve_a_larger_request() {
    let _guard = serial();
    adopt();
    let small = 1usize << MIN_SHIFT;
    let (first, second) = (alloc(layout(small)), alloc(layout(small)));
    free(first, layout(small));
    free(second, layout(small));
    let joined = alloc(layout(2 * small));
    assert_eq!(
        joined,
        first.min(second),
        "two free buddies make one block of the next class"
    );
    free(joined, layout(2 * small));
    release_phase();
}

#[test]
fn a_growing_vector_reuses_its_earlier_blocks() {
    let _guard = serial();
    adopt();
    let mut size = 2 * MAX_SMALL_BYTES;
    let mut block = alloc(layout(size));
    while size < 1 << MAX_SHIFT {
        let grown = alloc(layout(2 * size));
        free(block, layout(size));
        (block, size) = (grown, 2 * size);
    }
    assert!(
        lock().used <= 4 << MAX_SHIFT,
        "the span stays near twice the largest block: {}",
        lock().used
    );
    free(block, layout(size));
    release_phase();
}

#[test]
fn another_thread_may_free_a_block() {
    let _guard = serial();
    adopt();
    let block = alloc(layout(10_000)) as usize;
    std::thread::spawn(move || free(block as *mut u8, layout(10_000)))
        .join()
        .unwrap();
    assert_eq!(lock().live, 0);
    release_phase();
}
