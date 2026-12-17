use super::*;

#[test]
fn every_class_round_trips_and_covers_its_entire_interval() {
    let mut previous = 0;
    for bucket in 1..=RunClass::bucket(MAX_CLASS) {
        let extent = RunClass::extent(bucket);
        for len in [previous + 1, extent] {
            let class = RunClass::of(len as u32);
            assert_eq!(class.bucket, Some(bucket));
            assert_eq!(class.extent as usize, extent);
        }
        previous = extent;
    }
    assert_eq!(previous, MAX_CLASS);
    assert_eq!(RunClass::of(0).extent, 1);
}

#[test]
fn released_large_runs_reuse_their_extent_without_touching_live_neighbors() {
    let mut arena = SideArena::<u64>::default();
    let len = EXACT_LIMIT as u32 + 1;
    let run = arena.alloc(len).unwrap();
    let next = arena.alloc(1).unwrap();
    arena.run_mut(next, 1)[0] = u64::MAX;
    let top = arena.top.get();
    let extent = RunClass::of(len).extent;
    arena.release(run, len);
    for size in len..=extent {
        let reuse = arena.alloc(size).unwrap();
        assert_eq!(reuse, run);
        arena.run_mut(reuse, size).fill(0);
        arena.release(reuse, size);
    }
    assert_eq!(arena.top.get(), top);
    assert_eq!(arena.run(next, 1), &[u64::MAX]);
}

#[test]
fn snapshot_free_lists_cover_the_reserved_extent() {
    let arena = SideArena::<u8>::default();
    let len = EXACT_LIMIT as u32 + 1;
    let run = arena.alloc(len).unwrap();
    arena.release(run, len);
    let (bytes, free) = arena.image();
    let mut restored = SideArena::<u8>::default();
    let truncated = ImagePages::copied(&bytes[..bytes.len() - 1]);
    assert!(restored.map_image(truncated, free.clone()).is_none());
    restored
        .map_image(ImagePages::copied(bytes), free.clone())
        .unwrap();
    assert_eq!(restored.alloc(RunClass::of(len).extent), Some(run));
}

#[test]
fn empty_readers_do_not_reserve_and_address_publication_is_stable() {
    let arena = SideArena::<u64>::default();
    assert_eq!(arena.reader().run_raw(NO_PART, 0), &[]);
    assert!(arena.live_base().is_null());
    let address = arena.base_ptr();
    assert!(arena.live_base().is_null());
    let id = arena.alloc(2).unwrap();
    arena.write_fresh(id, &[17, 42]);
    assert_eq!(arena.reader().run(id, 2), &[17, 42]);
    assert_eq!(arena.base_ptr(), address);
    assert_eq!(arena.live_base(), address);
    assert_eq!(arena.run(id, 2).as_ptr(), address.wrapping_add(1));
}

#[test]
fn empty_arena_image_round_trips_the_reserved_sentinel() {
    let arena = SideArena::<u16>::default();
    let (bytes, free) = arena.image();
    assert_eq!(bytes, &[0, 0]);
    let mut restored = SideArena::<u16>::default();
    restored
        .map_image(ImagePages::copied(bytes), free.clone())
        .unwrap();
    assert_eq!(restored.alloc(1).unwrap().index, 1);
}

#[test]
fn restore_activates_the_previously_published_range_without_an_allocation() {
    let source = SideArena::<u16>::default();
    let id = source.alloc(3).unwrap();
    source.write_fresh(id, &[1, 0x100, 0xffff]);
    let (bytes, free) = source.image();
    let mut target = SideArena::<u16>::default();
    let published = target.base_ptr();
    assert!(target.live_base().is_null());
    target
        .map_image(ImagePages::copied(bytes), free.clone())
        .unwrap();
    assert_eq!(target.live_base(), published);
    assert_eq!(target.reader().run(id, 3), &[1, 0x100, 0xffff]);
}

#[test]
fn return_free_pages_coalesces_lowers_top_and_handles_non_power_of_two_elements() {
    #[derive(Clone, Copy)]
    #[repr(C)]
    struct Packed40([u8; 40]);
    // SAFETY: plain byte array without addresses or drop glue.
    unsafe impl Relocatable for Packed40 {}

    let mut arena = SideArena::<Packed40>::default();
    let keep = arena.alloc(1).unwrap();
    arena.run_mut(keep, 1)[0] = Packed40([0xAB; 40]);
    let mut freed = Vec::new();
    for _ in 0..400 {
        let id = arena.alloc(1).unwrap();
        arena.run_mut(id, 1)[0] = Packed40([0xCD; 40]);
        freed.push(id);
    }
    for id in freed {
        arena.release(id, 1);
    }
    arena.return_free_pages(1);
    assert_eq!(arena.top.get(), 2);
    assert_eq!(arena.run(keep, 1)[0].0, [0xAB; 40]);
}

#[test]
fn return_free_pages_keeps_floor_and_decommits_interior_runs_snapshot_safe() {
    let mut arena = SideArena::<u64>::default();
    let sentinel = arena.alloc(2).unwrap();
    let interior_a = arena.alloc(700).unwrap();
    let interior_b = arena.alloc(700).unwrap();
    let tail_keep = arena.alloc(1).unwrap();
    arena.run_mut(tail_keep, 1)[0] = 99;
    let tail_drop = arena.alloc(200).unwrap();
    arena.release(interior_a, 700);
    arena.release(interior_b, 700);
    arena.release(tail_drop, 200);
    arena.return_free_pages(1 + 2);
    assert_eq!(arena.top.get(), tail_keep.raw() + 1);
    assert_eq!(arena.run(tail_keep, 1), &[99]);
    let reused = arena.alloc(1024).unwrap();
    assert!(reused.raw() >= interior_a.raw() && reused.raw() < tail_keep.raw());
    let (bytes, free) = arena.image();
    let mut restored = SideArena::<u64>::default();
    restored
        .map_image(ImagePages::copied(bytes), free.clone())
        .unwrap();
    assert_eq!(restored.run(sentinel, 2).len(), 2);
}

#[test]
fn coalesced_small_runs_reuse_interior_without_raising_top() {
    let mut arena = SideArena::<u64>::default();
    let mut ids = Vec::with_capacity(10_000);
    for i in 0..10_000u64 {
        let id = arena.alloc(1).unwrap();
        arena.run_mut(id, 1)[0] = i;
        ids.push(id);
    }
    let tail = arena.alloc(1).unwrap();
    arena.run_mut(tail, 1)[0] = 777;
    let top_before = arena.top.get();
    for id in ids {
        arena.release(id, 1);
    }
    arena.return_free_pages(1);
    assert_eq!(arena.top.get(), top_before);
    for i in 0..10_000u64 {
        let id = arena.alloc(1).unwrap();
        arena.run_mut(id, 1)[0] = i + 1;
        assert!(id.raw() < tail.raw());
    }
    assert_eq!(arena.top.get(), top_before);
    assert_eq!(arena.run(tail, 1), &[777]);
}

#[test]
fn return_free_pages_decommits_large_interior_run_above_warm_budget() {
    let mut arena = SideArena::<u64>::default();
    let sentinel = arena.alloc(2).unwrap();
    let large_interior = arena.alloc(128 * 1024).unwrap();
    let tail_keep = arena.alloc(1).unwrap();
    arena.run_mut(tail_keep, 1)[0] = 42;
    arena.release(large_interior, 128 * 1024);
    arena.return_free_pages(1 + 2);
    assert_eq!(arena.top.get(), tail_keep.raw() + 1);
    assert_eq!(arena.run(tail_keep, 1), &[42]);
    let reused = arena.alloc(64 * 1024).unwrap();
    assert!(reused.raw() >= large_interior.raw() && reused.raw() < tail_keep.raw());
    let (bytes, free) = arena.image();
    let mut restored = SideArena::<u64>::default();
    restored
        .map_image(ImagePages::copied(bytes), free.clone())
        .unwrap();
    assert_eq!(restored.run(sentinel, 2).len(), 2);
    assert_eq!(restored.run(tail_keep, 1), &[42]);
}

#[test]
fn decommitted_large_runs_stay_marked_and_small_coalesced_runs_return_to_buckets() {
    let mut arena = SideArena::<u64>::default();
    let _sentinel = arena.alloc(2).unwrap();
    let large_a = arena.alloc(128 * 1024).unwrap();
    let sep = arena.alloc(1).unwrap();
    arena.run_mut(sep, 1)[0] = 7;
    let small_a = arena.alloc(700).unwrap();
    let small_b = arena.alloc(700).unwrap();
    let tail = arena.alloc(1).unwrap();
    arena.run_mut(tail, 1)[0] = 9;
    arena.release(large_a, 128 * 1024);
    arena.release(small_a, 700);
    arena.release(small_b, 700);
    arena.return_free_pages(1 + 2);
    assert!(
        arena
            .free_large
            .borrow()
            .iter()
            .any(|run| run.start == large_a.raw() && run.decommitted)
    );
    assert!(
        arena
            .free_large
            .borrow()
            .iter()
            .all(|run| run.start < sep.raw())
    );
    // Second trim still preserves `decommitted` without re-moving small buckets into `free_large`.
    arena.return_free_pages(1 + 2);
    assert!(
        arena
            .free_large
            .borrow()
            .iter()
            .all(|run| run.decommitted && run.start < sep.raw())
    );
}

#[test]
fn alloc_from_large_carves_in_place_keeping_warm_order() {
    let mut arena = SideArena::<u64>::default();
    let _sentinel = arena.alloc(2).unwrap();
    let cold = arena.alloc(64 * 1024).unwrap();
    let _sep = arena.alloc(1).unwrap();
    let warm = arena.alloc(8 * 1024).unwrap();
    let _tail = arena.alloc(1).unwrap();
    arena.release(cold, 64 * 1024);
    arena.release(warm, 8 * 1024);
    arena.return_free_pages(1 + 2);
    assert!(arena.has_large.get());
    assert_eq!(arena.alloc(4 * 1024).unwrap().raw(), warm.raw());
    let cold_take = arena.alloc(16 * 1024).unwrap();
    assert_eq!(cold_take.raw(), cold.raw());
    assert_eq!(arena.alloc(4 * 1024).unwrap().raw(), warm.raw() + 4 * 1024);
    assert_eq!(arena.alloc(32 * 1024).unwrap().raw(), cold.raw() + 16 * 1024);
    assert_eq!(arena.alloc(16 * 1024).unwrap().raw(), cold.raw() + 48 * 1024);
    assert!(!arena.has_large.get());
    assert!(arena.free_large.borrow().is_empty());
}
