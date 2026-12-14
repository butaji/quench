use super::*;

#[test]
fn every_class_round_trips_and_covers_its_entire_interval() {
    let mut previous = 0;
    for bucket in 1..=RunClass::bucket(MAX_CLASS) {
        let extent = RunClass::extent(bucket);
        for len in [previous + 1, extent] {
            let class = RunClass::of(len as u32);
            assert_eq!(class.bucket, bucket);
            assert_eq!(class.extent as usize, extent);
        }
        previous = extent;
    }
    assert_eq!(previous, MAX_CLASS);
    assert_eq!(RunClass::of(0).extent, 1);
}

#[test]
fn released_large_runs_reuse_their_extent_without_touching_live_neighbors() {
    let mut arena = SideArena::<u64>::new().unwrap();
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
    let arena = SideArena::<u8>::new().unwrap();
    let len = EXACT_LIMIT as u32 + 1;
    let run = arena.alloc(len).unwrap();
    arena.release(run, len);
    let (bytes, free) = arena.image();
    let mut restored = SideArena::<u8>::new().unwrap();
    let truncated = ImagePages::copied(&bytes[..bytes.len() - 1]);
    assert!(restored.map_image(truncated, free.clone()).is_none());
    restored
        .map_image(ImagePages::copied(bytes), free.clone())
        .unwrap();
    assert_eq!(restored.alloc(RunClass::of(len).extent), Some(run));
}
