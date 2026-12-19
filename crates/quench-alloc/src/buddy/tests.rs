use super::*;
use std::ffi::c_void;

fn layout(size: usize) -> Layout {
    Layout::from_size_align(size, 16).unwrap()
}

/// Each test owns its arena, so the state it reads is its own.
fn arena() -> BuddyArena {
    BuddyArena::new(1 << 30)
}

/// Whether each page of `[start, start + bytes)` is resident.
fn resident(start: *const u8, bytes: usize) -> Vec<bool> {
    let mut pages = vec![0u8; bytes / PAGE_BYTES];
    // SAFETY: the range is mapped and page-aligned; `pages` holds one byte per page.
    let status = unsafe { libc::mincore(start as *mut c_void, bytes, pages.as_mut_ptr()) };
    assert_eq!(status, 0);
    pages.iter().map(|&flags| flags & 1 != 0).collect()
}

#[test]
fn classes_round_up_to_powers_of_two() {
    assert_eq!(class_of(MAX_SMALL_BYTES + 1), Some(0));
    assert_eq!(class_of(1 << MIN_SHIFT), Some(0));
    assert_eq!(class_of((1 << MIN_SHIFT) + 1), Some(1));
    assert_eq!(class_of(1 << MAX_SHIFT), Some(CLASSES - 1));
    assert_eq!(class_of((1 << MAX_SHIFT) + 1), None);
}

#[test]
fn the_alignment_sets_the_class_when_it_is_larger() {
    assert_eq!(class_of(request_bytes(100, 8192)), class_of(8192));
}

#[test]
fn a_freed_block_serves_the_next_request_of_its_class() {
    let arena = arena();
    let first = arena.alloc(layout(3000));
    assert!(arena.owns(first) && !first.is_null());
    arena.free(first, layout(3000));
    assert_eq!(
        arena.alloc(layout(4096)),
        first,
        "3000 and 4096 share a class"
    );
    arena.free(first, layout(4096));
    arena.release();
}

#[test]
fn blocks_are_aligned_and_do_not_overlap() {
    let arena = arena();
    let sizes = [2000usize, 5000, 70_000, 2000];
    let blocks: Vec<_> = sizes
        .iter()
        .map(|&size| arena.alloc(layout(size)))
        .collect();
    for (&block, &size) in blocks.iter().zip(&sizes) {
        assert_eq!(block as usize % 16, 0);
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
    assert!(spans
        .windows(2)
        .all(|pair| pair[0].0 + pair[0].1 <= pair[1].0));
    for (&block, &size) in blocks.iter().zip(&sizes) {
        arena.free(block, layout(size));
    }
    arena.release();
}

#[test]
fn release_with_nothing_live_resets_and_zeroes_the_span() {
    let arena = arena();
    let block = arena.alloc(layout(8192));
    // SAFETY: the block holds 8192 bytes.
    unsafe { block.write_bytes(0xCD, 8192) };
    arena.free(block, layout(8192));
    arena.release();
    assert_eq!(arena.state.lock().unwrap().used, 0);
    let again = arena.alloc(layout(8192));
    assert_eq!(again, block, "the reset arena hands out its start again");
    // SAFETY: as above.
    assert!(unsafe { std::slice::from_raw_parts(again, 8192) }
        .iter()
        .all(|&byte| byte == 0));
    arena.free(again, layout(8192));
    arena.release();
}

#[test]
fn a_live_block_survives_a_release_and_free_blocks_stay_usable() {
    let arena = arena();
    let size = PAGE_BYTES;
    let (live, spare) = (arena.alloc(layout(size)), arena.alloc(layout(size)));
    // SAFETY: both hold `size` bytes.
    unsafe { live.write_bytes(0x5A, size) };
    unsafe { spare.write_bytes(0x5A, size) };
    arena.free(spare, layout(size));
    arena.release();
    // SAFETY: `live` was not freed.
    assert!(unsafe { std::slice::from_raw_parts(live, size) }
        .iter()
        .all(|&byte| byte == 0x5A));
    assert_eq!(
        arena.alloc(layout(size)),
        spare,
        "the released block is still free"
    );
    arena.free(spare, layout(size));
    arena.free(live, layout(size));
    arena.release();
}

#[test]
fn a_live_block_releases_the_tail_its_request_leaves_dirty() {
    let arena = arena();
    let (large, small) = (1usize << 16, 33_000usize);
    let dirty = arena.alloc(layout(large));
    // SAFETY: the block holds `large` bytes.
    unsafe { dirty.write_bytes(0xEE, large) };
    arena.free(dirty, layout(large));
    let block = arena.alloc(layout(small));
    assert_eq!(block, dirty, "the freed block serves the smaller request");
    // SAFETY: the block holds `small` bytes.
    unsafe { block.write_bytes(0x5A, small) };
    let tail = block as usize + small.next_multiple_of(PAGE_BYTES);
    let tail_bytes = large - small.next_multiple_of(PAGE_BYTES);
    assert!(resident(tail as *const u8, tail_bytes).iter().all(|&r| r));
    arena.release();
    assert!(!resident(tail as *const u8, tail_bytes).iter().any(|&r| r));
    // SAFETY: `block` was not freed.
    assert!(unsafe { std::slice::from_raw_parts(block, small) }
        .iter()
        .all(|&byte| byte == 0x5A));
    arena.free(block, layout(small));
    arena.release();
}

#[test]
fn freed_buddies_join_and_serve_a_larger_request() {
    let arena = arena();
    let small = 1usize << MIN_SHIFT;
    let (first, second) = (arena.alloc(layout(small)), arena.alloc(layout(small)));
    arena.free(first, layout(small));
    arena.free(second, layout(small));
    let joined = arena.alloc(layout(2 * small));
    assert_eq!(
        joined,
        first.min(second),
        "two free buddies make one block of the next class"
    );
    arena.free(joined, layout(2 * small));
    arena.release();
}

#[test]
fn a_growing_vector_reuses_its_earlier_blocks() {
    let arena = arena();
    let mut size = 1usize << MIN_SHIFT;
    let mut block = arena.alloc(layout(size));
    while size < 1 << MAX_SHIFT {
        let grown = arena.alloc(layout(2 * size));
        arena.free(block, layout(size));
        (block, size) = (grown, 2 * size);
    }
    let used = arena.state.lock().unwrap().used;
    assert!(
        used <= 4 << MAX_SHIFT,
        "the span stays near twice the largest block: {used}"
    );
    arena.free(block, layout(size));
    arena.release();
}

#[test]
fn a_freed_block_of_a_megabyte_or_more_returns_its_pages_at_once() {
    let arena = arena();
    let size = 2usize << 20;
    let block = arena.alloc(layout(size));
    // SAFETY: the block holds `size` bytes.
    unsafe { block.write_bytes(0x3C, size) };
    assert!(resident(block, size).iter().all(|&r| r));
    arena.free(block, layout(size));
    assert!(!resident(block, size).iter().any(|&r| r));
}

#[test]
fn realloc_in_place_keeps_a_block_within_its_class() {
    let arena = arena();
    let block = arena.alloc(layout(5000));
    assert!(arena.realloc_in_place(block, layout(5000), 6000));
    assert!(
        !arena.realloc_in_place(block, layout(6000), 9000),
        "16 KiB is another class"
    );
    arena.free(block, layout(6000));
    arena.release();
}

#[test]
fn release_returns_the_pages_freed_since_the_last_release() {
    let arena = arena();
    let size = 64 << 10;
    let (kept, freed) = (arena.alloc(layout(size)), arena.alloc(layout(size)));
    // SAFETY: both blocks hold `size` bytes.
    unsafe { kept.write_bytes(0x11, size) };
    unsafe { freed.write_bytes(0x22, size) };
    arena.free(freed, layout(size));
    arena.release();
    assert!(resident(kept, size).iter().all(|&r| r));
    assert!(!resident(freed, size).iter().any(|&r| r));
    arena.free(kept, layout(size));
    arena.release();
}

#[test]
fn a_block_taken_back_after_its_free_keeps_its_pages() {
    let arena = arena();
    let size = 64 << 10;
    let block = arena.alloc(layout(size));
    arena.free(block, layout(size));
    let again = arena.alloc(layout(size));
    assert_eq!(again, block);
    // SAFETY: the block holds `size` bytes.
    unsafe { again.write_bytes(0x33, size) };
    arena.release();
    assert!(resident(block, size).iter().all(|&r| r));
    arena.free(again, layout(size));
    arena.release();
}

#[test]
fn the_halves_of_a_split_block_release_their_pages() {
    let arena = arena();
    let (big, small) = (256usize << 10, 64usize << 10);
    let block = arena.alloc(layout(big));
    // SAFETY: the block holds `big` bytes.
    unsafe { block.write_bytes(0x44, big) };
    arena.free(block, layout(big));
    let taken = arena.alloc(layout(small));
    assert_eq!(taken, block, "the freed block is split to serve the request");
    // SAFETY: the block holds `small` bytes.
    unsafe { taken.write_bytes(0x55, small) };
    arena.release();
    assert!(resident(block, small).iter().all(|&r| r));
    assert!(!resident(unsafe { block.add(small) }, big - small)
        .iter()
        .any(|&r| r));
    arena.free(taken, layout(small));
    arena.release();
}

#[test]
fn many_alloc_free_release_cycles_stay_cheap() {
    let arena = arena();
    let keeper = arena.alloc(layout(3000));
    let start = std::time::Instant::now();
    for _ in 0..10_000 {
        let block = arena.alloc(layout(70_000));
        arena.free(block, layout(70_000));
        arena.release();
    }
    assert!(start.elapsed() < std::time::Duration::from_secs(10));
    arena.free(keeper, layout(3000));
    arena.release();
}

#[test]
fn another_thread_may_free_a_block() {
    let arena = arena();
    let block = arena.alloc(layout(10_000)) as usize;
    std::thread::scope(|scope| {
        scope.spawn(|| arena.free(block as *mut u8, layout(10_000)));
    });
    assert_eq!(arena.state.lock().unwrap().live, 0);
    arena.release();
}

#[test]
fn requests_above_custom_max_shift_return_null() {
    let arena = BuddyArena::with_limits(1 << 24, 18, 64 * 1024);
    let max_ok = arena.alloc(layout(1 << 18));
    assert!(!max_ok.is_null());
    assert!(arena.alloc(layout((1 << 18) + 1)).is_null());
    arena.free(max_ok, layout(1 << 18));
    arena.release();
}

#[test]
fn buddies_do_not_merge_past_custom_max_class() {
    let arena = BuddyArena::with_limits(1 << 24, 18, 64 * 1024);
    let size = 1usize << 18;
    let first = arena.alloc(layout(size));
    let second = arena.alloc(layout(size));
    arena.free(first, layout(size));
    arena.free(second, layout(size));
    let state = arena.state.lock().unwrap();
    let map = Map {
        base: arena.mapped_base().unwrap(),
        reserved: arena.reserved,
    };
    let max_class = arena.max_class;
    assert!(state.is_free(map, max_class, first as usize - map.base));
    assert!(state.is_free(map, max_class, second as usize - map.base));
    drop(state);
    arena.release();
}

#[test]
fn free_respects_custom_return_on_free_bytes() {
    let threshold = 64 * 1024;
    let arena = BuddyArena::with_limits(1 << 24, 18, threshold);
    let block = arena.alloc(layout(threshold));
    // SAFETY: the block holds `threshold` bytes.
    unsafe { block.write_bytes(0x7A, threshold) };
    assert!(resident(block, threshold).iter().all(|&r| r));
    arena.free(block, layout(threshold));
    assert!(!resident(block, threshold).iter().any(|&r| r));
}
