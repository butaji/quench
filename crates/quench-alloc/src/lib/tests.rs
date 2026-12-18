use super::*;

/// The allocator under test, serving small requests.
fn enabled() -> QuenchAlloc {
    QuenchAlloc::enable();
    QuenchAlloc::new()
}

#[test]
fn a_dump_serves_every_request_and_never_frees() {
    // Runs before anything enables the small-object allocator in this test binary only if
    // first; otherwise the dump refuses, which this asserts too.
    let allocator = QuenchAlloc::new();
    if !begin_dump() {
        assert!(ENABLED.load(Ordering::Relaxed));
        return;
    }
    let layout = Layout::from_size_align(5000, 64).unwrap();
    let block = unsafe { allocator.alloc(layout) };
    assert!(owns_dump(block) && (block as usize).is_multiple_of(64));
    let grown = unsafe { allocator.realloc(block, layout, 9000) };
    assert!(owns_dump(grown) && grown != block);
    let (base, used) = end_dump();
    assert!(base == dump::DUMP_BASE && used >= 14000);
    // After the dump, its blocks are dropped on free and copied out on realloc.
    unsafe { allocator.dealloc(grown, Layout::from_size_align(9000, 64).unwrap()) };
    let moved = unsafe { allocator.realloc(block, layout, 6000) };
    assert!(!owns_dump(moved));
    unsafe { allocator.dealloc(moved, Layout::from_size_align(6000, 64).unwrap()) };
}

#[test]
fn classes_cover_every_small_size_exactly_once() {
    let mut previous = 0;
    for size in 1..=MAX_SMALL_BYTES {
        let class = granule_class_of(size).unwrap();
        assert!(CLASS_SIZES[class] >= size);
        assert!(class == 0 || CLASS_SIZES[class - 1] < size);
        assert!(class >= previous);
        previous = class;
    }
    assert_eq!(granule_class_of(MAX_SMALL_BYTES + 1), None);
    assert!(CLASS_SIZES.iter().all(|size| size % GRANULE_BYTES == 0));
}

#[test]
fn blocks_are_reused_and_empty_pages_change_class() {
    let allocator = enabled();
    let small = Layout::from_size_align(24, 8).unwrap();
    let blocks: Vec<*mut u8> = (0..1000)
        .map(|index| unsafe {
            let block = allocator.alloc(small);
            assert!(!block.is_null());
            assert_eq!(block as usize % GRANULE_BYTES, 0);
            block.write_bytes(index as u8, small.size());
            block
        })
        .collect();
    for (index, block) in blocks.iter().enumerate() {
        assert!(unsafe { std::slice::from_raw_parts(*block, small.size()) }
            .iter()
            .all(|byte| *byte == index as u8));
    }
    for block in &blocks {
        unsafe { allocator.dealloc(*block, small) };
    }
    let state = unsafe { &*thread_heap() };
    let reserved_before = state.chunk_next;
    // Every page but the current one went back to the empty pool, so another class
    // takes them without reserving more.
    let large = Layout::from_size_align(1000, 16).unwrap();
    let pages_freed = blocks.len() / ((PAGE_BYTES - PAGE_HEADER_BYTES) / 32) - 1;
    let reused: Vec<*mut u8> = (0..pages_freed * ((PAGE_BYTES - PAGE_HEADER_BYTES) / 1024))
        .map(|_| unsafe { allocator.alloc(large) })
        .collect();
    let state = unsafe { &*thread_heap() };
    assert_eq!(state.chunk_next, reserved_before);
    for block in reused {
        unsafe { allocator.dealloc(block, large) };
    }
}

#[test]
fn released_empty_pages_return_zeroed_before_fresh_ones() {
    let allocator = enabled();
    let layout = Layout::from_size_align(512, 16).unwrap();
    let per_page = (PAGE_BYTES - PAGE_HEADER_BYTES) / 512;
    let blocks: Vec<*mut u8> = (0..per_page * 8)
        .map(|_| unsafe {
            let block = allocator.alloc(layout);
            block.write_bytes(0xa5, layout.size());
            block
        })
        .collect();
    for block in &blocks {
        unsafe { allocator.dealloc(*block, layout) };
    }
    let (empty_before, _) = release_intervals_return_pages();
    let state = unsafe { &*thread_heap() };
    // The returned pages serve the next pages a class takes, zeroed, and the chunk's
    // untouched remainder stays untouched.
    let reserved_before = state.chunk_next;
    let other = Layout::from_size_align(256, 16).unwrap();
    let reused: Vec<*mut u8> = (0..empty_before * ((PAGE_BYTES - PAGE_HEADER_BYTES) / 256))
        .map(|_| unsafe { allocator.alloc(other) })
        .collect();
    let state = unsafe { &*thread_heap() };
    assert_eq!(state.chunk_next, reserved_before);
    // Every block of a returned page reads as zero.
    let zeroed = zeroed_blocks(&reused, other);
    assert!(zeroed >= (empty_before - 1) * ((PAGE_BYTES - PAGE_HEADER_BYTES) / 256));
    assert_eq!(state.taken, empty_before);
    for block in &reused {
        unsafe { allocator.dealloc(*block, other) };
    }
}

#[test]
fn release_all_empty_pages_purges_immediately() {
    let allocator = enabled();
    let layout = Layout::from_size_align(512, 16).unwrap();
    let per_page = (PAGE_BYTES - PAGE_HEADER_BYTES) / 512;
    let blocks: Vec<*mut u8> = (0..per_page * 6)
        .map(|_| unsafe { allocator.alloc(layout) })
        .collect();
    for block in blocks {
        unsafe { allocator.dealloc(block, layout) };
    }
    let state = unsafe { &*thread_heap() };
    let empty_before = empty_pages(state);
    assert!(empty_before > 1);
    let returned_before = state.decommitted_len;
    // Call `release_empty_pages` once so `released_at` is fresh, then ensure `release_all_empty_pages`
    // bypasses both `PURGE_DELAY` and watermark retention to return every empty page at once.
    release_empty_pages();
    release_all_empty_pages();
    let state = unsafe { &*thread_heap() };
    assert_eq!(empty_pages(state), 0);
    assert!(state.decommitted_len >= returned_before + empty_before);
}

/// The number of empty pages on the chain of `state`.
fn empty_pages(state: &Heap) -> usize {
    let mut count = 0;
    let mut page = state.empty;
    while !page.is_null() {
        count += 1;
        page = unsafe { (*page).next };
    }
    count
}

/// Releases the empty pages across intervals until two pass with none taken, and returns the count
/// of empty pages before and the decommitted count before the releases.
fn release_intervals_return_pages() -> (usize, usize) {
    let state = unsafe { &*thread_heap() };
    let (empty_before, returned_before) = (empty_pages(state), state.decommitted_len);
    assert!(empty_before > 1);
    // The interval that took these pages, and the one after it, keep them for the next.
    let release = |at: Instant| unsafe { (*thread_heap()).release_empty(at) };
    let start = Instant::now();
    release(start);
    release(start + PURGE_DELAY);
    let state = unsafe { &*thread_heap() };
    assert_eq!(empty_pages(state), empty_before);
    // A release within the purge delay keeps them and closes no interval.
    release(start + PURGE_DELAY + PURGE_DELAY / 2);
    let state = unsafe { &*thread_heap() };
    assert_eq!(empty_pages(state), empty_before);
    // Two intervals that took none return them all.
    release(start + PURGE_DELAY * 2);
    let state = unsafe { &*thread_heap() };
    assert_eq!(empty_pages(state), 0);
    assert_eq!(state.decommitted_len, returned_before + empty_before);
    (empty_before, returned_before)
}

/// The number of `reused` blocks that read as zero, each of `other`'s layout.
fn zeroed_blocks(reused: &[*mut u8], other: Layout) -> usize {
    reused
        .iter()
        .filter(|block| {
            unsafe { std::slice::from_raw_parts(**block, other.size()) }
                .iter()
                .all(|byte| *byte == 0)
        })
        .count()
}

#[test]
fn blocks_freed_on_other_threads_return_to_their_owner() {
    let allocator = enabled();
    let layout = Layout::from_size_align(64, 8).unwrap();
    let blocks: Vec<usize> = (0..2000)
        .map(|_| unsafe { allocator.alloc(layout) } as usize)
        .collect();
    // Served by this thread's heap, not the system allocator: otherwise their frees could
    // not come back to it.
    assert!(blocks.iter().all(|block| owns(*block as *const u8)));
    let reserved = unsafe { (*thread_heap()).chunk_next };
    std::thread::scope(|scope| {
        for part in blocks.chunks(500) {
            scope.spawn(move || {
                for block in part {
                    unsafe { QuenchAlloc::new().dealloc(*block as *mut u8, layout) };
                }
            });
        }
    });
    // Every block came back through the remote lists, so the owner reuses them without
    // reserving more.
    let again: Vec<*mut u8> = (0..2000)
        .map(|_| unsafe { allocator.alloc(layout) })
        .collect();
    assert_eq!(unsafe { (*thread_heap()).chunk_next }, reserved);
    for block in again {
        unsafe { allocator.dealloc(block, layout) };
    }
}

#[test]
fn exited_threads_hand_their_heap_on() {
    QuenchAlloc::enable();
    let layout = Layout::from_size_align(32, 8).unwrap();
    let kept = std::thread::spawn(move || unsafe { QuenchAlloc::new().alloc(layout) } as usize)
        .join()
        .unwrap();
    // The block outlives its thread; freeing it here goes to the abandoned heap.
    unsafe { QuenchAlloc::new().dealloc(kept as *mut u8, layout) };
    let reused = std::thread::spawn(move || unsafe {
        let block = QuenchAlloc::new().alloc(layout);
        QuenchAlloc::new().dealloc(block, layout);
        block as usize
    })
    .join()
    .unwrap();
    assert_ne!(reused, 0);
}

#[test]
fn realloc_moves_between_classes_and_the_system_allocator() {
    let allocator = enabled();
    let layout = Layout::from_size_align(40, 8).unwrap();
    unsafe {
        let block = allocator.alloc(layout);
        block.write_bytes(7, 40);
        let same = allocator.realloc(block, layout, 48);
        assert_eq!(same, block);
        let grown = allocator.realloc(same, Layout::from_size_align(48, 8).unwrap(), 4000);
        assert!(std::slice::from_raw_parts(grown, 40)
            .iter()
            .all(|byte| *byte == 7));
        let shrunk = allocator.realloc(grown, Layout::from_size_align(4000, 8).unwrap(), 100);
        assert!(std::slice::from_raw_parts(shrunk, 40)
            .iter()
            .all(|byte| *byte == 7));
        allocator.dealloc(shrunk, Layout::from_size_align(100, 8).unwrap());
    }
}

#[test]
fn zeroed_blocks_are_zero_in_either_allocator() {
    let allocator = enabled();
    for size in [24, 4000] {
        let layout = Layout::from_size_align(size, 8).unwrap();
        unsafe {
            let block = allocator.alloc(layout);
            block.write_bytes(9, size);
            allocator.dealloc(block, layout);
            let zeroed = allocator.alloc_zeroed(layout);
            assert!(std::slice::from_raw_parts(zeroed, size)
                .iter()
                .all(|byte| *byte == 0));
            allocator.dealloc(zeroed, layout);
        }
    }
}

#[test]
fn frees_go_to_the_allocator_that_holds_the_block() {
    let layout = Layout::from_size_align(48, 8).unwrap();
    unsafe {
        // A system block, as a request made before `enable` gets.
        let system = System.alloc(layout);
        assert!(!owns(system));
        let allocator = enabled();
        let here = allocator.alloc(layout);
        assert!(owns(here));
        // Grown in place of the system block: it moves here, keeping its bytes.
        system.write_bytes(5, 48);
        let moved = allocator.realloc(system, layout, 64);
        assert!(owns(moved));
        assert!(std::slice::from_raw_parts(moved, 48)
            .iter()
            .all(|byte| *byte == 5));
        allocator.dealloc(moved, Layout::from_size_align(64, 8).unwrap());
        allocator.dealloc(here, layout);
    }
}

fn page_list_used(mut page: *mut Page) -> usize {
    let mut used = 0;
    while !page.is_null() {
        // SAFETY: `page` is an initialized page in this heap's list.
        used += unsafe { (*page).used as usize };
        page = unsafe { (*page).next };
    }
    used
}

fn heap_used_blocks(heap: &Heap) -> usize {
    let current: usize = heap
        .current
        .iter()
        .filter(|page| !page.is_null())
        .map(|page| unsafe { (**page).used as usize })
        .sum();
    let partial: usize = heap.partial.iter().map(|&head| page_list_used(head)).sum();
    current + partial + page_list_used(heap.empty)
}

#[test]
fn concurrent_remote_frees_do_not_race_with_release_and_reuse() {
    const STRESS_CLASS: usize = 4;
    const ROUNDS: usize = 32;
    const BATCH_BLOCKS: usize = 256;
    let mut owner = Box::new(Heap::empty());
    let (tx, rx) = std::sync::mpsc::channel::<Vec<usize>>();
    let worker = std::thread::spawn(move || {
        while let Ok(batch) = rx.recv() {
            for addr in batch {
                let block = addr as *mut u8;
                unsafe { free_remote(page_of(block), block) };
            }
        }
    });
    let mut now = Instant::now();
    for _ in 0..ROUNDS {
        let batch: Vec<usize> = (0..BATCH_BLOCKS)
            .map(|_| unsafe { owner.allocate(STRESS_CLASS) } as usize)
            .collect();
        assert!(batch.iter().all(|&addr| addr != 0));
        tx.send(batch).unwrap();
        now += PURGE_DELAY;
        unsafe { owner.release_empty(now) };
    }
    drop(tx);
    worker.join().unwrap();
    unsafe { owner.collect_remote() };
    assert_eq!(heap_used_blocks(&owner), 0);
}

#[test]
fn release_grows_decommitted_stack_past_initial_capacity() {
    let layout = Layout::from_size_align(MAX_SMALL_BYTES, 16).unwrap();
    let class = granule_class_of(layout.size()).unwrap();
    let per_page = (PAGE_BYTES - PAGE_HEADER_BYTES) / CLASS_SIZES[class];
    let target_pages = INITIAL_DECOMMITTED_CAPACITY + 64;
    let mut owner = Box::new(Heap::empty());
    let blocks: Vec<*mut u8> = (0..(target_pages + 2) * per_page)
        .map(|_| unsafe { owner.allocate(class) })
        .collect();
    for block in blocks {
        unsafe { owner.free(page_of(block), block) };
    }
    let start = Instant::now();
    unsafe {
        owner.release_empty(start);
        owner.release_empty(start + PURGE_DELAY);
        owner.release_empty(start + PURGE_DELAY * 2);
    }
    assert_eq!(empty_pages(&owner), 0);
    assert!(owner.decommitted_len > INITIAL_DECOMMITTED_CAPACITY);
    assert!(owner.decommitted_cap >= owner.decommitted_len);

    let reused: Vec<*mut u8> = (0..target_pages * per_page)
        .map(|_| unsafe { owner.allocate(class) })
        .collect();
    assert!(reused.iter().all(|block| !block.is_null()));
    for block in reused {
        unsafe { owner.free(page_of(block), block) };
    }
}

#[test]
fn general_blocks_resize_in_place_within_their_class() {
    let allocator = enabled();
    let layout = Layout::from_size_align(5000, 8).unwrap();
    unsafe {
        let block = allocator.alloc(layout);
        assert!(large::GENERAL.owns(block));
        block.write_bytes(3, 5000);
        assert_eq!(
            allocator.realloc(block, layout, 6000),
            block,
            "the 8 KiB class holds both"
        );
        let grown_layout = Layout::from_size_align(6000, 8).unwrap();
        let grown = allocator.realloc(block, grown_layout, 9000);
        assert_ne!(grown, block, "16 KiB is another class");
        assert!(std::slice::from_raw_parts(grown, 5000)
            .iter()
            .all(|byte| *byte == 3));
        allocator.dealloc(grown, Layout::from_size_align(9000, 8).unwrap());
    }
}

#[test]
fn blocks_above_the_arena_classes_are_direct_mappings() {
    let allocator = enabled();
    let size = (32 << 20) + 1;
    let layout = Layout::from_size_align(size, 16).unwrap();
    unsafe {
        let block = allocator.alloc(layout);
        assert!(!block.is_null());
        assert!(!large::GENERAL.owns(block) && !scratch::SCRATCH.owns(block));
        block.write(1);
        block.add(size - 1).write(2);
        assert_eq!((block.read(), block.add(size - 1).read()), (1, 2));
        allocator.dealloc(block, layout);
    }
}

#[test]
fn alloc_zeroed_over_a_reused_general_block_reads_zero() {
    let allocator = enabled();
    let layout = Layout::from_size_align(100 << 10, 16).unwrap();
    unsafe {
        let block = allocator.alloc(layout);
        block.write_bytes(0x77, layout.size());
        allocator.dealloc(block, layout);
        let zeroed = allocator.alloc_zeroed(layout);
        assert!(std::slice::from_raw_parts(zeroed, layout.size())
            .iter()
            .all(|byte| *byte == 0));
        allocator.dealloc(zeroed, layout);
    }
}

#[test]
fn threads_allocate_and_free_general_blocks_concurrently() {
    QuenchAlloc::enable();
    std::thread::scope(|scope| {
        for thread in 0..4usize {
            scope.spawn(move || {
                let allocator = QuenchAlloc::new();
                let mut held: Vec<(*mut u8, Layout, u8)> = Vec::new();
                for round in 0..200usize {
                    let size = 1025 + (round * 7919 + thread * 104_729) % (4 << 20);
                    let layout = Layout::from_size_align(size, 16).unwrap();
                    let pattern = (round as u8) ^ (thread as u8);
                    let block = unsafe { allocator.alloc(layout) };
                    assert!(!block.is_null());
                    unsafe { block.write_bytes(pattern, size) };
                    held.push((block, layout, pattern));
                    if held.len() > 8 {
                        let (block, layout, pattern) = held.swap_remove(round % held.len());
                        unsafe { check_and_free(&allocator, block, layout, pattern) };
                    }
                }
                for (block, layout, pattern) in held {
                    unsafe { check_and_free(&allocator, block, layout, pattern) };
                }
            });
        }
    });
}

/// Checks that `block` still holds `pattern` throughout, then frees it.
unsafe fn check_and_free(allocator: &QuenchAlloc, block: *mut u8, layout: Layout, pattern: u8) {
    unsafe {
        assert!(std::slice::from_raw_parts(block, layout.size())
            .iter()
            .all(|b| *b == pattern));
        allocator.dealloc(block, layout);
    }
}
