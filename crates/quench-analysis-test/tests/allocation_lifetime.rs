//! The lifetime of each allocation (`staged::lifetime`): a record only its activation holds is a region, a record the
//! activation reads only through its fields is a register, a record the module body makes once and nothing releases
//! is static, and a record a function returns is on the heap.

mod common;

use common::{named, solve_program};
use quench_runtime::staged::Allocation;
use quench_runtime::staged::abstract_stage::{Abstract, Site};
use quench_runtime::staged::lifetime::{Lifetime, Placement, PlacementProof, SiteLifetimes, plans};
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
) -> (Vec<PlacementProof>, Abstract, u32) {
    let (program, stage, solved) = solve_program(source, None);
    let index = owner.map_or(0, |name| named(&program, name)) as u32;
    let set = ProgramSet::single(&program, DecodeContext::of(&program));
    (plans(Some(&set), &stage, &solved, placed), stage, index)
}

/// The lifetimes of the records `owner` makes in the solve of `source` from its script, with each record's kind. Site
/// order.
fn lifetimes_in(source: &str, owner: Option<&str>) -> Vec<(Allocation, Lifetime)> {
    let (plans, stage, index) = plans_of(source, owner, &placed);
    plans
        .into_iter()
        .enumerate()
        .filter(|(_, plan)| plan.owner() == Some(index))
        .map(|(site, plan)| (stage.allocation(site as u32), plan.lifetime()))
        .collect()
}

/// The lifetimes of the records `owner` makes in the solve of `source` from its script, under the field placement
/// `placed`. Site order.
fn lifetimes_placed(source: &str, owner: Option<&str>, placed: &dyn Fn(Site, u32) -> bool) -> Vec<Lifetime> {
    let (plans, _, index) = plans_of(source, owner, placed);
    plans
        .into_iter()
        .filter(|plan| plan.owner() == Some(index))
        .map(|plan| plan.lifetime())
        .collect()
}

/// The site table of the solve of `source`, and the (function, pc) of each record `owner` makes, in site order.
fn table_of(source: &str, owner: Option<&str>) -> (SiteLifetimes, Vec<(u32, u32)>) {
    let (plans, _, index) = plans_of(source, owner, &placed);
    let keys = plans
        .iter()
        .filter(|plan| plan.owner() == Some(index))
        .filter_map(|plan| Some((plan.owner()?, plan.pc()?)))
        .collect();
    (SiteLifetimes::new(&plans), keys)
}

/// A record that only its fields touch: two reads and a write of `p.x`, then a read.
const FIELDS_ONLY: &str = "function run() { var p = {x: 1, y: 2}; p.x = p.x + p.y; return p.x; } run();";

/// The same record, passed to a call.
const PASSED_ON: &str =
    "function g(q) { return 0; } function run() { var p = {x: 1, y: 2}; p.x = p.x + p.y; g(p); return p.x; } run();";

#[test]
fn a_record_touched_only_through_its_fields_is_a_register() {
    assert_eq!(lifetimes_placed(FIELDS_ONLY, Some("run"), &placed), [Lifetime::Register]);
}

#[test]
fn a_record_read_only_through_its_fields_is_a_register_of_its_kind() {
    let source = "function run() { const o = { x: 3 }; return o.x; } run();";
    let sites = lifetimes_in(source, Some("run"));
    assert!(
        matches!(
            sites.as_slice(),
            [(Allocation::ObjectLiteral { .. }, Lifetime::Register)]
        ),
        "{sites:?}"
    );
}

#[test]
fn a_record_passed_to_a_call_is_a_region_not_a_register() {
    assert_eq!(lifetimes_placed(PASSED_ON, Some("run"), &placed), [Lifetime::Region]);
}

#[test]
fn a_record_whose_field_has_no_place_is_a_region_not_a_register() {
    assert_eq!(lifetimes_placed(FIELDS_ONLY, Some("run"), &|_, _| false), [Lifetime::Region]);
}

#[test]
fn a_record_with_a_string_field_used_in_one_function_is_a_region() {
    let source = r#"function run() { const o = { s: "abc", x: 3 }; return o.s; } run();"#;
    assert_eq!(lifetimes_placed(source, Some("run"), &placed), [Lifetime::Region]);
}

#[test]
fn a_record_with_a_record_field_used_in_one_function_has_a_region() {
    let source = "function run() { const o = { p: { x: 1 } }; return o.p.x; } run();";
    assert!(lifetimes_placed(source, Some("run"), &placed).contains(&Lifetime::Region));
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

/// A record held in a field of another local record: the inner one is contained by the outer one.
const CONTAINED: &str = "function f() { var a = {x: 1}; var b = {p: a}; return b.p.x; } f();";

/// The same two records, the outer one returned: it outlives the activation, so does the inner one it holds.
const RETURNED_WITH_FIELD: &str = "function g() { var a = {x: 1}; return {p: a}; } g();";

#[test]
fn a_record_held_in_a_field_of_a_local_record_is_a_region() {
    let lifetimes = lifetimes_placed(CONTAINED, Some("f"), &placed);
    assert_eq!(lifetimes.len(), 2);
    assert!(lifetimes.iter().all(|lifetime| matches!(lifetime, Lifetime::Region | Lifetime::Register)));
}

#[test]
fn a_record_held_in_a_field_of_a_returned_record_is_on_the_heap() {
    assert_eq!(lifetimes_placed(RETURNED_WITH_FIELD, Some("g"), &placed), [Lifetime::Heap, Lifetime::Heap]);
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
fn the_site_table_finds_a_register_record_at_its_instruction() {
    let (table, keys) = table_of(FIELDS_ONLY, Some("run"));
    assert_eq!(keys.len(), 1);
    let (owner, pc) = keys[0];
    assert_eq!(table.lookup(owner, pc), Some(Lifetime::Register));
}

#[test]
fn the_site_table_finds_a_region_record_passed_to_a_call() {
    let (table, keys) = table_of(PASSED_ON, Some("run"));
    assert_eq!(keys.len(), 1);
    let (owner, pc) = keys[0];
    assert_eq!(table.lookup(owner, pc), Some(Lifetime::Region));
}

#[test]
fn the_site_table_finds_a_module_body_record_as_static() {
    let source = "var o = { x: 3 }; function run() { return 1; } run();";
    let (table, keys) = table_of(source, None);
    assert_eq!(keys.len(), 1);
    let (owner, pc) = keys[0];
    assert_eq!(table.lookup(owner, pc), Some(Lifetime::Static));
}

#[test]
fn the_site_table_finds_a_returned_record_on_the_heap() {
    let source = "function make() { return { x: 3 }; } function run() { return make().x; } run();";
    let (table, keys) = table_of(source, Some("make"));
    assert_eq!(keys.len(), 1);
    let (owner, pc) = keys[0];
    assert_eq!(table.lookup(owner, pc), Some(Lifetime::Heap));
}

#[test]
fn the_site_table_has_no_lifetime_where_no_record_is_made() {
    let (table, keys) = table_of(FIELDS_ONLY, Some("run"));
    let (owner, _) = keys[0];
    assert_eq!(table.lookup(owner, u32::MAX), None);
}

#[test]
fn each_lifetime_takes_one_placement() {
    assert_eq!(Lifetime::Static.placement(), Placement::StaticData);
    assert_eq!(Lifetime::Region.placement(), Placement::ActivationFrame);
    assert_eq!(Lifetime::Register.placement(), Placement::Register);
    assert_eq!(Lifetime::Heap.placement(), Placement::Collector);
}
