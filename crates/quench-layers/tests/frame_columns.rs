//! Native code retains these addresses while the lane owner moves between runs.
extern crate quench_layers;

use quench_runtime::vm::engine_types::{
    Activation, HeaderStorage, LaneStack, LANE_STACK_ACTIVATIONS, LANE_STACK_VALUES,
};
use std::mem::size_of;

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

#[test]
fn independent_lane_views() {
    let (values, activations, headers) = {
        let mut lane = LaneStack::default();
        let old_values = lane.values.span();
        let old_activation = lane.activation_records.get_mut().top_ptr() as usize;
        assert!(lane.values.reserve(LANE_STACK_VALUES + 1));
        assert!(lane.activation_records.get_mut().reserve(LANE_STACK_ACTIVATIONS + 1));
        let values = lane.values;
        let activations = lane.activation_records.into_inner();
        let headers = lane.headers;
        let value_span = values.span();
        let activation_ptr = activations.top_ptr() as usize;
        assert_ne!(value_span, old_values);
        assert_ne!(activation_ptr, old_activation);
        assert!(value_span.end <= activation_ptr || activation_ptr < value_span.start);
        (values, activations, headers)
    };
    assert!(values.capacity() >= LANE_STACK_VALUES + 1);
    assert!(activations.capacity() >= LANE_STACK_ACTIVATIONS + 1);
    let retained = headers.body_table[0].as_ptr();
    drop(values);
    drop(activations);
    assert_eq!(retained, headers.body_table[0].as_ptr());
    assert_eq!(headers.body_table[0].replace(17), 0);
    assert_eq!(headers.body_table[0].get(), 17);
}

#[test]
fn initially_shared_components_are_adjacent_and_headers_follow() {
    let mut lane = LaneStack::default();
    let value_span = lane.values.span();
    let activation = lane.activation_records.get_mut().top_ptr() as usize;
    assert_eq!(
        value_span.start + LANE_STACK_VALUES * size_of::<quench_runtime::Value>(),
        activation,
    );
    assert_eq!(
        activation + size_of::<Activation>() * LANE_STACK_ACTIVATIONS,
        lane.headers.body_table[0].as_ptr() as usize,
    );
}

#[test]
fn components_outlive_header_owner() {
    let mut lane = LaneStack::default();
    let values = &mut lane.values;
    let activations = lane.activation_records.get_mut();
    drop(lane.headers);
    let initial = values.span();
    assert!(!values.reserve(1));
    assert!(activations.reserve(LANE_STACK_ACTIVATIONS + 1));
    values.clear();
    assert_eq!(values.len(), quench_runtime::vm::lane_values::CONTEXT);
    assert!(values.iter().all(|value| value.is_undefined()));
    assert!(values.reserve(LANE_STACK_VALUES + 1));
    assert_ne!(values.span(), initial);
    assert!(values.iter().all(|value| value.is_undefined()));
}
