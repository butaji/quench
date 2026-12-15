//! The lifetime of each allocation (`staged::lifetime`): a record only its activation holds is a region, a record the
//! module body makes once and nothing releases is static, and a record a function returns is on the heap.

mod common;

use common::{named, solve_program};
use quench_runtime::staged::Allocation;
use quench_runtime::staged::lifetime::{Lifetime, Placement, plans};

/// The lifetimes of the records `owner` makes in the solve of `source` from its script: `owner` is the script's body
/// where none is named. Site order.
fn lifetimes_in(source: &str, owner: Option<&str>) -> Vec<(Allocation, Lifetime)> {
    let (program, stage, solved) = solve_program(source, None);
    let index = owner.map_or(0, |name| named(&program, name)) as u32;
    plans(&stage, &solved)
        .into_iter()
        .filter(|plan| plan.owner(&stage) == Some(index))
        .map(|plan| (stage.allocation(plan.site()), plan.lifetime()))
        .collect()
}

#[test]
fn a_record_read_only_inside_one_function_is_a_region() {
    let source = "function run() { const o = { x: 3 }; return o.x; } run();";
    let sites = lifetimes_in(source, Some("run"));
    assert!(
        matches!(
            sites.as_slice(),
            [(Allocation::ObjectLiteral { .. }, Lifetime::Region)]
        ),
        "{sites:?}"
    );
}

#[test]
fn a_record_a_function_returns_is_on_the_heap() {
    let source = "function make() { return { x: 3 }; } function run() { return make().x; } run();";
    let sites = lifetimes_in(source, Some("make"));
    assert!(
        matches!(
            sites.as_slice(),
            [(Allocation::ObjectLiteral { .. }, Lifetime::Heap)]
        ),
        "{sites:?}"
    );
}

#[test]
fn a_module_body_record_nothing_releases_is_static() {
    let source = "var o = { x: 3 }; function run() { return 1; } run();";
    let sites = lifetimes_in(source, None);
    assert!(
        matches!(
            sites.as_slice(),
            [
                (Allocation::Closure { .. }, Lifetime::Heap),
                (Allocation::ObjectLiteral { .. }, Lifetime::Static),
            ]
        ),
        "{sites:?}"
    );
}

#[test]
fn each_lifetime_takes_one_placement() {
    assert_eq!(Lifetime::Static.placement(), Placement::StaticData);
    assert_eq!(Lifetime::Region.placement(), Placement::ActivationFrame);
    assert_eq!(Lifetime::Heap.placement(), Placement::Collector);
}

#[test]
fn placement_codes_are_the_lane_indices_and_keep_the_image_format() {
    use quench_runtime::staged::lifetime::PlacementColumns;
    let expected = [Placement::Collector, Placement::StaticData, Placement::ActivationFrame];
    assert_eq!(Placement::ALL, expected);
    let mut bytes = Vec::from([1, 0, 0, 0, 3, 0, 0, 0]);
    for (pc, placement) in expected.into_iter().enumerate() {
        assert_eq!(placement as usize, pc);
        bytes.extend_from_slice(&(pc as u32).to_le_bytes());
        bytes.push(pc as u8);
    }
    let columns = PlacementColumns::decode(&bytes).unwrap();
    assert_eq!(columns.encode(), bytes);
    for (pc, placement) in expected.into_iter().enumerate() {
        assert_eq!(columns.at(0, pc as u32), placement);
    }
    *bytes.last_mut().unwrap() = 3;
    assert!(PlacementColumns::decode(&bytes).is_none());
}
