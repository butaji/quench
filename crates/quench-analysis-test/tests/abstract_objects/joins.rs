//! Tests the field records a join of stores, loops or constructors keeps.

use super::common;
use super::common::{returns_number, solved_from_script};
use super::assert_method_target;

#[test]
fn a_conditional_field_store_is_not_definite_at_the_join() {
    use quench_runtime::staged::abstract_frame::{Access, Effect};
    use quench_runtime::staged::closed_numbers::NumberHeld;
    let source = "function read(flag) { var table = {}; if (flag) table.answer = 7;
                  return table.answer; }";
    let solved = common::solved(source, "read");
    assert!(!solved.returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER));
    assert!(solved.before.iter().flatten().any(|row| matches!(
        row.effect,
        Some(Effect::Field { access: Access::Read(_, Some(NumberHeld::Optional)), .. })
    )));
}

#[test]
fn one_allocation_site_in_a_loop_can_make_distinct_records() {
    let source = "function read(n) { var first;
                  for (var i = 0; i < n; ++i) { var t = {}; if (!i) first = t; }
                  t.answer = 7; return first.answer; }";
    let returned = common::solved(source, "read").returned;
    assert!(!returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER));
}

#[test]
fn two_different_stores_can_initialize_the_same_field_on_every_path() {
    let source = "function read(flag) { var table = {}; var key = 'answer';
                  if (flag) table.answer = 7; else table[key] = 7;
                  return table.answer; }";
    common::returns(source, "read", 7);
}

#[test]
fn a_missing_key_among_several_reads_keeps_the_missing_case() {
    let source = "var table = {}; table.answer = 7;
                  function read(k) { return table[k]; } read('answer'); read('missing');";
    let returned = solved_from_script(source, "read").returned;
    let nil = quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Undefined);
    assert!(nil.is_subtype(returned.ty));
    assert!(!returned.ty.is_subtype(nil));
}

#[test]
fn a_method_stored_on_an_empty_record_is_a_definite_callee() {
    let source = "var table = {}; table.answer = function answer() { return 7; };
                  function read() { return table.answer(); } read();";
    let solved = solved_from_script(source, "read");
    assert_method_target(source, &solved);
    returns_number(solved, "read", 7);
}

#[test]
fn a_static_key_and_a_named_read_share_a_record_and_cell() {
    use quench_runtime::staged::abstract_frame::{Access, Effect};
    let solved = common::solved(
        "function read(){ var o = {}, k = 'value'; o[k] = 7; return o.value + o[k]; }",
        "read",
    );
    let fields: Vec<_> = solved.before.iter().flatten().filter_map(|row| match row.effect {
        Some(Effect::Field { base, atom, access }) => Some((base, atom, access)),
        _ => None,
    }).collect();
    let [(base, key, Access::Store(_)), (a, i, Access::Read(..)), (b, j, Access::Read(..))] =
        fields.as_slice() else { panic!("missing field effects: {fields:?}") };
    assert_eq!((base, key), (a, i));
    assert_eq!((base, key), (b, j));
}

#[test]
fn a_join_of_distinct_keys_cannot_select_one_field_plan() {
    use quench_runtime::staged::abstract_frame::Effect;
    let solved = solved_from_script(
        "function pick(o,k){o[k]=3;return o[k];} var t={};pick(t,'a');pick(t,'b');",
        "pick",
    );
    assert!(solved.before.iter().flatten().all(|row| !matches!(row.effect, Some(Effect::Field { .. }))));
}

#[test]
fn a_field_a_constructor_stores_on_every_path_is_its_own() {
    let source = "function C(x) { if (x > 0) this.v = x; else this.v = 7; this.w = 1; }\n\
                  function run(k) { var c = new C(k); return c.v; } run(3); run(-3);";
    let returned = solved_from_script(source, "run").returned;
    assert!(returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER), "run returns {returned:?}");
}
