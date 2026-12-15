//! The lifetime of each allocation (`staged::lifetime`): a record only its activation holds is a region, a record the
//! activation reads only through its fields is a register, a record the module body makes once and nothing releases
//! is static, and a record a function returns is on the heap. Each is asserted by its derived `Placement` tag:
//! `Region` is `ActivationFrame`, `Heap` is `Collector`, `Static` is `StaticData`, `Register` is `Register`.

mod common;

use common::{named, solve_program};
use quench_runtime::staged::Allocation;
use quench_runtime::staged::abstract_stage::{Abstract, Site};
use quench_runtime::staged::lifetime::{Placed, Placement, PlacementColumns, Plans, plans};
use quench_runtime::staged::program_set::ProgramSet;
use quench_runtime::staged::DecodeContext;

/// Every field has a place, as the storage gives it when the program compiles.
fn placed(_: Site, _: u32) -> bool {
    true
}

/// The plans of the solve of `source` from its script, the solve's stage, and the index of `owner`: the script's body
/// where none is named.
fn plans_of(
    source: &str,
    owner: Option<&str>,
    placed: &dyn Fn(Site, u32) -> bool,
) -> (Plans, Abstract, u32) {
    let (program, stage, solved) = solve_program(source, None);
    let index = owner.map_or(0, |name| named(&program, name)) as u32;
    let set = ProgramSet::single(&program, DecodeContext::of(&program));
    (plans(Some(&set), &stage, &solved, placed), stage, index)
}

/// The function that makes the record `plan` proves, where an instruction makes it.
fn owner_of(plan: &Placed) -> Option<u32> {
    plan.origin().map(|(owner, _)| owner)
}

/// The placements of the records `owner` makes in the solve of `source` from its script, with each record's kind. Site
/// order.
fn placements_in(source: &str, owner: Option<&str>) -> Vec<(Allocation, Placement)> {
    let (plans, stage, index) = plans_of(source, owner, &placed);
    plans
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, plan)| owner_of(plan) == Some(index))
        .map(|(site, plan)| (stage.allocation(site as u32), plan.placement()))
        .collect()
}

/// The placements of the records `owner` makes in the solve of `source` from its script, under the field placement
/// `placed`. Site order.
fn placements_placed(source: &str, owner: Option<&str>, placed: &dyn Fn(Site, u32) -> bool) -> Vec<Placement> {
    let (plans, _, index) = plans_of(source, owner, placed);
    plans
        .iter()
        .copied()
        .filter(|plan| owner_of(plan) == Some(index))
        .map(|plan| plan.placement())
        .collect()
}

/// The placement columns of the solve of `source`, and the (function, pc) of each record `owner` makes, in site order.
fn table_of(source: &str, owner: Option<&str>) -> (PlacementColumns, Vec<(u32, u32)>) {
    let (plans, stage, index) = plans_of(source, owner, &placed);
    let keys = plans
        .iter()
        .filter(|plan| owner_of(plan) == Some(index))
        .filter_map(|plan| plan.origin())
        .collect();
    (PlacementColumns::from_plans(&stage, &plans), keys)
}

/// A record that only its fields touch: two reads and a write of `p.x`, then a read.
const FIELDS_ONLY: &str = "function run() { var p = {x: 1, y: 2}; p.x = p.x + p.y; return p.x; } run();";

/// The same record, passed to a call.
const PASSED_ON: &str =
    "function g(q) { return 0; } function run() { var p = {x: 1, y: 2}; p.x = p.x + p.y; g(p); return p.x; } run();";

#[test]
fn a_record_touched_only_through_its_fields_is_a_register() {
    assert_eq!(placements_placed(FIELDS_ONLY, Some("run"), &placed), [Placement::Register]);
}

#[test]
fn a_record_read_only_through_its_fields_is_a_register_of_its_kind() {
    let source = "function run() { const o = { x: 3 }; return o.x; } run();";
    let sites = placements_in(source, Some("run"));
    assert!(
        matches!(
            sites.as_slice(),
            [(Allocation::ObjectLiteral { .. }, Placement::Register)]
        ),
        "{sites:?}"
    );
}

#[test]
fn a_record_passed_to_a_call_is_a_region_not_a_register() {
    assert_eq!(placements_placed(PASSED_ON, Some("run"), &placed), [Placement::ActivationFrame]);
}

#[test]
fn a_record_whose_field_has_no_place_is_a_region_not_a_register() {
    assert_eq!(placements_placed(FIELDS_ONLY, Some("run"), &|_, _| false), [Placement::ActivationFrame]);
}

#[test]
fn a_record_with_a_string_field_used_in_one_function_is_a_region() {
    let source = r#"function run() { const o = { s: "abc", x: 3 }; return o.s; } run();"#;
    assert_eq!(placements_placed(source, Some("run"), &placed), [Placement::ActivationFrame]);
}

#[test]
fn a_record_with_a_record_field_used_in_one_function_has_a_region() {
    let source = "function run() { const o = { p: { x: 1 } }; return o.p.x; } run();";
    assert!(placements_placed(source, Some("run"), &placed).contains(&Placement::ActivationFrame));
}

#[test]
fn a_record_a_function_returns_is_on_the_heap() {
    let source = "function make() { return { x: 3 }; } function run() { return make().x; } run();";
    let sites = placements_in(source, Some("make"));
    assert!(
        matches!(
            sites.as_slice(),
            [(Allocation::ObjectLiteral { .. }, Placement::Collector)]
        ),
        "{sites:?}"
    );
}

/// A record held in a field of another local record: the inner one is contained by the outer one.
const CONTAINED: &str = "function f() { var a = {x: 1}; var b = {p: a}; return b.p.x; } f();";

/// The same two records, the outer one returned: it outlives the activation, so does the inner one it holds.
const RETURNED_WITH_FIELD: &str = "function g() { var a = {x: 1}; return {p: a}; } g();";

#[test]
fn a_record_held_in_a_field_of_a_local_record_is_a_region() {
    let placements = placements_placed(CONTAINED, Some("f"), &placed);
    assert_eq!(placements.len(), 2);
    assert!(placements.iter().all(|tag| matches!(tag, Placement::ActivationFrame | Placement::Register)));
}

#[test]
fn a_record_held_in_a_field_of_a_returned_record_is_on_the_heap() {
    assert_eq!(
        placements_placed(RETURNED_WITH_FIELD, Some("g"), &placed),
        [Placement::Collector, Placement::Collector]
    );
}

#[test]
fn a_module_body_record_nothing_releases_is_static() {
    let source = "var o = { x: 3 }; function run() { return 1; } run();";
    let sites = placements_in(source, None);
    assert!(
        matches!(
            sites.as_slice(),
            [
                (Allocation::Closure { .. }, Placement::Collector),
                (Allocation::ObjectLiteral { .. }, Placement::StaticData),
            ]
        ),
        "{sites:?}"
    );
}

#[test]
fn the_placement_columns_find_a_register_record_at_its_instruction() {
    let (columns, keys) = table_of(FIELDS_ONLY, Some("run"));
    assert_eq!(keys.len(), 1);
    let (owner, pc) = keys[0];
    assert_eq!(columns.at(owner, pc), Placement::Register);
}

#[test]
fn the_placement_columns_find_a_region_record_passed_to_a_call() {
    let (columns, keys) = table_of(PASSED_ON, Some("run"));
    assert_eq!(keys.len(), 1);
    let (owner, pc) = keys[0];
    assert_eq!(columns.at(owner, pc), Placement::ActivationFrame);
}

#[test]
fn the_placement_columns_find_a_module_body_record_as_static() {
    let source = "var o = { x: 3 }; function run() { return 1; } run();";
    let (columns, keys) = table_of(source, None);
    assert_eq!(keys.len(), 1);
    let (owner, pc) = keys[0];
    assert_eq!(columns.at(owner, pc), Placement::StaticData);
}

#[test]
fn the_placement_columns_leave_a_returned_record_on_the_collector() {
    let source = "function make() { return { x: 3 }; } function run() { return make().x; } run();";
    let (columns, keys) = table_of(source, Some("make"));
    assert_eq!(keys.len(), 1);
    let (owner, pc) = keys[0];
    assert_eq!(columns.at(owner, pc), Placement::Collector);
}

#[test]
fn the_placement_columns_have_no_placement_where_no_record_is_made() {
    let (columns, keys) = table_of(FIELDS_ONLY, Some("run"));
    let (owner, _) = keys[0];
    assert_eq!(columns.at(owner, u32::MAX), Placement::Collector);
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
