//! The lifetime of each allocation (`staged::lifetime`): a record only its activation holds is a region, a record the
//! activation reads only through its fields is a register, a record the module body makes once and nothing releases
//! is static, and a record a function returns is on the heap. Each is asserted by its `Placed` variant:
//! `Region`, `Heap`, `Static` and `Register`; a site with no proof (`PlacementColumns::at` = `None`) is the collector's.

mod common;
use quench_runtime::bytecode::Atom;

use common::{named, solve_program};
use quench_runtime::staged::Allocation;
use quench_runtime::staged::abstract_stage::{Abstract, Site};
use quench_runtime::staged::lifetime::{FieldPlacement, Placed, PlacementColumns, Plans, plans};
use quench_runtime::staged::program_set::ProgramSet;
use quench_runtime::staged::DecodeContext;

/// Every field has a place, as the storage gives it when the program compiles.
fn placed(_: Site, _: Atom) -> bool {
    true
}

/// The plans of the solve of `source` from its script, the solve's stage, and the index of `owner`: the script's body
/// where none is named.
fn plans_of(
    source: &str,
    owner: Option<&str>,
    placed: FieldPlacement<'_>,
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
fn placements_in(source: &str, owner: Option<&str>) -> Vec<(Allocation, Placed)> {
    let (plans, stage, index) = plans_of(source, owner, &placed);
    plans
        .iter()
        .enumerate()
        .filter(|(_, plan)| owner_of(plan) == Some(index))
        .map(|(site, plan)| (stage.allocation(site as u32), plan.mint()))
        .collect()
}

/// The placements of the records `owner` makes in the solve of `source` from its script, under the field placement
/// `placed`. Site order.
fn placements_placed(source: &str, owner: Option<&str>, placed: FieldPlacement<'_>) -> Vec<Placed> {
    let (plans, _, index) = plans_of(source, owner, placed);
    plans
        .iter()
        .filter(|plan| owner_of(plan) == Some(index))
        .map(Placed::mint)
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
    assert!(matches!(placements_placed(FIELDS_ONLY, Some("run"), &placed).as_slice(), [Placed::Register(_)]));
}

#[test]
fn a_record_read_only_through_its_fields_is_a_register_of_its_kind() {
    let source = "function run() { const o = { x: 3 }; return o.x; } run();";
    let sites = placements_in(source, Some("run"));
    assert!(
        matches!(
            sites.as_slice(),
            [(Allocation::ObjectLiteral { .. }, Placed::Register(_))]
        ),
        "{sites:?}"
    );
}

#[test]
fn a_record_passed_to_a_call_is_a_region_not_a_register() {
    assert!(matches!(placements_placed(PASSED_ON, Some("run"), &placed).as_slice(), [Placed::Region(_)]));
}

#[test]
fn a_record_whose_field_has_no_place_is_a_region_not_a_register() {
    assert!(matches!(placements_placed(FIELDS_ONLY, Some("run"), &|_, _| false).as_slice(), [Placed::Region(_)]));
}

#[test]
fn a_record_with_a_string_field_used_in_one_function_is_a_region() {
    let source = r#"function run() { const o = { s: "abc", x: 3 }; return o.s; } run();"#;
    assert!(matches!(placements_placed(source, Some("run"), &placed).as_slice(), [Placed::Region(_)]));
}

#[test]
fn a_record_with_a_record_field_used_in_one_function_has_a_region() {
    // Keep both allocations visible after literal templating and scalar replacement.
    let source = "function run(n) { const o = { p: { x: n } }; o.y = 2; return o.p.x; } run(1);";
    let plans = placements_placed(source, Some("run"), &placed);
    assert!(matches!(plans.as_slice(), [Placed::Region(_), Placed::Region(_)]), "{plans:?}");
}

#[test]
fn a_record_a_function_returns_is_on_the_heap() {
    let source = "function make() { return { x: 3 }; } function run() { return make().x; } run();";
    let sites = placements_in(source, Some("make"));
    assert!(
        matches!(
            sites.as_slice(),
            [(Allocation::ObjectLiteral { .. }, Placed::Heap(_))]
        ),
        "{sites:?}"
    );
}

/// A record held in a field of another local record: the inner one is contained by the outer one.
const CONTAINED: &str = "function f() { var a = {x: 1}; var b = {}; b.p = a; return b.p.x; } f();";

/// The same two records, the outer one returned: it outlives the activation, so does the inner one it holds.
const RETURNED_WITH_FIELD: &str = "function g() { var a = {x: 1}; return {p: a}; } g();";

#[test]
fn a_record_held_in_a_field_of_a_local_record_is_a_region() {
    let placements = placements_placed(CONTAINED, Some("f"), &placed);
    assert_eq!(placements.len(), 2);
    assert!(placements.iter().all(|plan| matches!(plan, Placed::Region(_) | Placed::Register(_))));
}

#[test]
fn a_record_held_in_a_field_of_a_returned_record_is_on_the_heap() {
    assert!(matches!(
        placements_placed(RETURNED_WITH_FIELD, Some("g"), &placed).as_slice(),
        [Placed::Heap(_), Placed::Heap(_)]
    ));
}

#[test]
fn a_module_body_record_nothing_releases_is_static() {
    let source = "var o = { x: 3 }; function run() { return 1; } run();";
    let sites = placements_in(source, None);
    assert!(
        matches!(
            sites.as_slice(),
            [
                (Allocation::Closure { .. }, Placed::Heap(_)),
                (Allocation::ObjectLiteral { .. }, Placed::Static(_)),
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
    assert!(matches!(columns.at(owner, pc), Some(Placed::Register(_))));
}

#[test]
fn the_placement_columns_find_a_region_record_passed_to_a_call() {
    let (columns, keys) = table_of(PASSED_ON, Some("run"));
    assert_eq!(keys.len(), 1);
    let (owner, pc) = keys[0];
    assert!(matches!(columns.at(owner, pc), Some(Placed::Region(_))));
}

#[test]
fn the_placement_columns_find_a_module_body_record_as_static() {
    let source = "var o = { x: 3 }; function run() { return 1; } run();";
    let (columns, keys) = table_of(source, None);
    let [closure, record] = keys.as_slice() else { panic!("expected closure and record: {keys:?}") };
    assert!(columns.at(closure.0, closure.1).is_none());
    assert!(matches!(columns.at(record.0, record.1), Some(Placed::Static(_))));
}

#[test]
fn the_placement_columns_leave_a_returned_record_on_the_collector() {
    let source = "function make() { return { x: 3 }; } function run() { return make().x; } run();";
    let (columns, keys) = table_of(source, Some("make"));
    assert_eq!(keys.len(), 1);
    let (owner, pc) = keys[0];
    assert!(columns.at(owner, pc).is_none());
}

#[test]
fn the_placement_columns_have_no_placement_where_no_record_is_made() {
    let (columns, keys) = table_of(FIELDS_ONLY, Some("run"));
    let (owner, _) = keys[0];
    assert!(columns.at(owner, u32::MAX).is_none());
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
        .filter(|&pc| matches!(columns.at(at as u32, pc as u32), Some(Placed::Region(_))))
        .count()
}

#[test]
fn open_calls_release_every_argument_but_keep_unrelated_records_local() {
    assert_eq!(open_regions("function run(f) { return f({a:1}, {b:2}); }"), 0);
    assert_eq!(open_regions("function run(f) { const a = {x:1}; f(a); return 0; }"), 0);
    assert_eq!(open_regions("function run(f) { const a = {x:1}; f(); return a.x; }"), 1);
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
}

#[test]
fn an_opaque_call_releases_pre_write_aliases_on_both_edges() {
    let source = r#"
        function run(call, flag) {
            const local = {value: 7};
            let passed = {x: 1};
            try {
                if (flag) passed = call(passed, passed);
                else passed = call(0, passed);
            } catch (error) {
                return local.value;
            }
            return local.value;
        }
    "#;
    assert_eq!(open_regions(source), 1);
    assert_eq!(open_regions(&source.replace("call(0, passed)", "call(local, passed)")), 0);
}

#[test]
fn saturated_heap_effects_still_release_fresh_arguments() {
    let source = r#"
        function run(call) {
            call({first: 1});
            const next = {value: 2};
            call(next);
            return next.value;
        }
    "#;
    assert_eq!(open_regions(source), 0);
    assert_eq!(open_regions(&source.replace("call(next)", "call()")), 1);
}

#[test]
fn sealed_literal_writes_require_an_address_during_construction() {
    use quench_runtime::staged::storage_facts::StorageFacts;

    let (program, stage, solved) = solve_program(FIELDS_ONLY, None);
    let set = ProgramSet::single(&program, DecodeContext::of(&program));
    let layout = StorageFacts::of(&set, &stage, &solved).unwrap();
    let owner = named(&program, "run") as u32;
    let sealed = plans(Some(&set), &stage, &solved, &layout);
    let records: Vec<_> = sealed.iter().filter(|p| owner_of(p) == Some(owner)).collect();
    assert!(matches!(records.as_slice(), [Placed::Region(_)]), "{records:?}");
}

#[test]
fn live_literal_fields_reach_readers_across_calls_without_later_stores() {
    use quench_runtime::staged::storage_facts::StorageFacts;

    for literal in ["{x:n}", "{x:n,y:2}", "{x:n,y:2,z:3}"] {
        let source = format!(
            "function get(p) {{ return p.x; }} function run(n) {{ var p={literal}; return get(p); }} run(10);"
        );
        let (program, stage, solved) = solve_program(&source, None);
        let set = ProgramSet::single(&program, DecodeContext::of(&program));
        let layout = StorageFacts::of(&set, &stage, &solved).unwrap();
        let fields = layout.sites().iter().map(|site| site.fields().len()).sum::<usize>();
        assert_eq!(fields, 1, "{literal}");
    }
}
