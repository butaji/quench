//! Native code retains these addresses while the lane owner moves between runs.
extern crate quench_layers;

use quench_runtime::vm::engine_types::{HeaderStorage, LANE_STACK_ACTIVATIONS};

fn addresses(storage: &HeaderStorage) -> [*mut usize; 6] {
    [
        storage.body_table[0].as_ptr(),
        storage.invalidation_table[0].as_ptr(),
        storage.native_table[0].as_ptr(),
        storage.plain_depth_limit.as_ptr(),
        storage.frames_below.as_ptr(),
        storage.body_top.as_ptr(),
    ]
}

#[test]
fn lane_binding_and_columns_are_disjoint_and_stay_bound_when_parked() {
    let headers = HeaderStorage::default();
    let bound = addresses(&headers);
    let parked = Box::new(headers);
    assert_eq!(bound, addresses(&parked));
    let n = LANE_STACK_ACTIVATIONS;
    let ends = [
        &parked.body_table[n - 1],
        &parked.invalidation_table[n - 1],
        &parked.native_table[n - 1],
        &parked.plain_depth_limit,
        &parked.frames_below,
        &parked.body_top,
    ];
    let mut offset = 0;
    for (index, end) in ends.into_iter().enumerate() {
        assert_eq!(bound[index], bound[0].wrapping_add(offset));
        offset += if index < 3 { n } else { 1 };
        assert_eq!(end.as_ptr(), bound[0].wrapping_add(offset - 1));
        assert_eq!(end.replace(index + 1), 0);
    }
    assert_eq!(parked.body_table[n - 1].get(), 1);
    assert_eq!(parked.invalidation_table[n - 1].get(), 2);
    assert_eq!(parked.native_table[n - 1].get(), 3);
    assert_eq!(parked.plain_depth_limit.get(), 4);
    assert_eq!(parked.frames_below.get(), 5);
    assert_eq!(parked.body_top.get(), 6);
    assert!(
        parked.body_table[..n - 1]
            .iter()
            .all(|cell| cell.get() == 0)
    );
}

#[test]
fn new_lane_has_no_previous_bindings() {
    let headers = HeaderStorage::default();
    headers.invalidation_table[0].set(7);
    let other = HeaderStorage::default();
    assert_eq!(other.invalidation_table[0].get(), 0);
    drop(headers);
    other.invalidation_table[0].set(9);
    assert_eq!(other.invalidation_table[0].get(), 9);
}
