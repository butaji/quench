//! The lifetime of each allocation (`staged::lifetime`): a record only its activation holds is a region, a record the
//! module body makes once and nothing releases is static, and a record a function returns is on the heap.

mod common;

use common::{named, solve_program};
use quench_runtime::staged::Allocation;
use quench_runtime::staged::lifetime::{Placement, plans};

/// The lifetimes of the records `owner` makes in the solve of `source` from its script: `owner` is the script's body
/// where none is named. Site order.
fn lifetimes_in(source: &str, owner: Option<&str>) -> Vec<(Allocation, Placement)> {
    let (program, stage, solved) = solve_program(source, None);
    let index = owner.map_or(0, |name| named(&program, name)) as u32;
    plans(&stage, &solved)
        .into_iter()
        .enumerate()
        .filter(|(_, plan)| plan.owner() == Some(index))
        .map(|(site, plan)| (stage.allocation(site as u32), plan.placement()))
        .collect()
}

#[test]
fn a_record_read_only_inside_one_function_is_a_region() {
    let source = "function run() { const o = { x: 3 }; return o.x; } run();";
    let sites = lifetimes_in(source, Some("run"));
    assert!(
        matches!(
            sites.as_slice(),
            [(Allocation::ObjectLiteral { .. }, Placement::ActivationFrame)]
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
            [(Allocation::ObjectLiteral { .. }, Placement::Collector)]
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
                (Allocation::Closure { .. }, Placement::Collector),
                (Allocation::ObjectLiteral { .. }, Placement::StaticData),
            ]
        ),
        "{sites:?}"
    );
}

#[test]
fn placement_bytes_keep_the_existing_order_and_reject_unknown_codes() {
    use quench_runtime::staged::lifetime::PlacementColumns;
    let mut bytes = [1, 0, 0, 0, 3, 0, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 1, 2, 0, 0, 0, 2];
    let columns = PlacementColumns::decode(&bytes).unwrap();
    assert_eq!(columns.at(0, 0), Placement::Collector);
    assert_eq!(columns.at(0, 1), Placement::StaticData);
    assert_eq!(columns.at(0, 2), Placement::ActivationFrame);
    assert_eq!(columns.encode(), bytes);
    *bytes.last_mut().unwrap() = u8::MAX;
    assert!(PlacementColumns::decode(&bytes).is_none());
}

/// Count activation-owned sites with the same open solve the interpreter uses.
fn open_regions(source: &str) -> usize {
    use quench_runtime::staged::{Constant, DecodeContext, int32_facts::Demand, region_facts::RegionFacts};

    let program = quench_runtime::Engine::specialize(source, "placement.js").unwrap();
    let at = named(&program, "run");
    let function = program.function(at);
    let constants = |i| Constant::from_pool(&program, i);
    let context = DecodeContext {
        constant_at: Some(&constants),
        ..DecodeContext::of(&program)
    };
    let code: Vec<_> = function.instructions().collect();
    let (_, columns) = RegionFacts::solve_open(
        (function, at as u32), context, &code, true, Demand::Operands,
    );
    (0..code.len())
        .filter(|&pc| columns.at(at as u32, pc as u32) == Placement::ActivationFrame)
        .count()
}

#[test]
fn open_calls_release_every_argument_but_keep_unrelated_records_local() {
    assert_eq!(open_regions("function run(f) { return f({a:1}, {b:2}); }"), 0);
    assert_eq!(open_regions("function run(f) { const a = {x:1}; f(a); return 0; }"), 0);
    assert_eq!(open_regions("function run(f) { const a = {x:1}; f(); return a.x; }"), 1);
}

#[test]
fn sparse_placement_groups_round_trip_and_reject_incomplete_records() {
    use quench_runtime::staged::lifetime::PlacementColumns;

    let mut bytes = 5u32.to_le_bytes().to_vec();
    for owner in 0..5 {
        if owner == 1 || owner == 3 {
            bytes.extend_from_slice(&1u32.to_le_bytes());
            bytes.extend_from_slice(&7u32.to_le_bytes());
            bytes.push(if owner == 1 { 1 } else { 2 });
        } else {
            bytes.extend_from_slice(&0u32.to_le_bytes());
        }
    }
    let columns = PlacementColumns::decode(&bytes).unwrap();
    assert_eq!(columns.encode(), bytes);
    assert_eq!(columns.at(1, 7), Placement::StaticData);
    assert_eq!(columns.at(2, 7), Placement::Collector);
    assert_eq!(columns.at(3, 7), Placement::ActivationFrame);
    assert_eq!(columns.at(3, 8), Placement::Collector);
    assert!(columns.clone().into_sites(1).eq([(7, Placement::StaticData)]));
    assert!(columns.clone().into_sites(2).next().is_none());
    assert!(columns.into_sites(3).eq([(7, Placement::ActivationFrame)]));
    for end in 0..bytes.len() {
        assert!(PlacementColumns::decode(&bytes[..end]).is_none());
    }
    bytes.push(0);
    assert!(PlacementColumns::decode(&bytes).is_none());
}

#[test]
fn open_resumable_functions_keep_local_objects_on_the_collector() {
    assert_eq!(open_regions("function run(f) { const a = {x:1}; f(); return a.x; }"), 1);
    assert_eq!(open_regions("function* run(f) { const a = {x:1}; f(); return a.x; }"), 0);
    assert_eq!(open_regions("async function run(f) { const a = {x:1}; f(); return a.x; }"), 0);
}

#[test]
fn thrown_records_outlive_their_activation() {
    for source in [
        "function run() { throw {x:1}; }",
        "function run(n) { const x = {x:1}; if (n+1) throw x; return 0; }",
        "function run() { try { throw {x:1}; } catch (caught) { return caught; } }",
        "function run(f) { const x = {x:1}; f(); throw x; }",
    ] {
        assert_eq!(open_regions(source), 0, "{source}");
    }
}

#[test]
fn an_abrupt_exit_only_excludes_records_it_reaches() {
    let source = "function run(n) { const a = {x:1}; if (n) throw {y:2}; return a.x; }";
    assert_eq!(open_regions(source), 1);
    let sites = lifetimes_in("function run() { throw {x:1}; } run();", Some("run"));
    assert!(matches!(sites.as_slice(), [(_, Placement::Collector)]), "{sites:?}");
}
