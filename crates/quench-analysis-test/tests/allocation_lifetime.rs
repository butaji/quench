//! The lifetime of each allocation (`staged::lifetime`): a record only its activation holds is a region, a record the
//! module body makes once and nothing releases is static, and a record a function returns is on the heap.

mod common;

use common::{named, solve_program};
use quench_runtime::staged::lifetime::{Lifetime, Placement, plans};

/// The lifetimes of the records `owner` makes in the solve of `source` from its script: `owner` is the script's body
/// where none is named. Site order.
fn lifetimes_in(source: &str, owner: Option<&str>) -> Vec<Lifetime> {
    let (program, stage, solved) = solve_program(source, None);
    let index = owner.map_or(0, |name| named(&program, name)) as u32;
    plans(&stage, &solved)
        .into_iter()
        .filter(|plan| plan.owner() == Some(index))
        .map(|plan| plan.lifetime())
        .collect()
}

#[test]
fn a_record_read_only_inside_one_function_is_a_region() {
    let source = "function run() { const o = { x: 3 }; return o.x; } run();";
    assert_eq!(lifetimes_in(source, Some("run")), [Lifetime::Region]);
}

#[test]
fn a_record_a_function_returns_is_on_the_heap() {
    let source = "function make() { return { x: 3 }; } function run() { return make().x; } run();";
    assert_eq!(lifetimes_in(source, Some("make")), [Lifetime::Heap]);
}

#[test]
fn a_module_body_record_nothing_releases_is_static() {
    let source = "var o = { x: 3 }; function run() { return 1; } run();";
    assert_eq!(lifetimes_in(source, None), [Lifetime::Static]);
}

#[test]
fn each_lifetime_takes_one_placement() {
    assert_eq!(Lifetime::Static.placement(), Placement::StaticData);
    assert_eq!(Lifetime::Region.placement(), Placement::ActivationFrame);
    assert_eq!(Lifetime::Heap.placement(), Placement::Collector);
}
