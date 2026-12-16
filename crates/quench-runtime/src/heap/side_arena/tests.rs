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
