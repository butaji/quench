//! Tests the initialization a store makes of a named or keyed read, and the release of closures.

use super::common::{returns_number, solved_from_script};

#[test]
fn release_visits_each_reachable_closure_once_across_cycles_and_new_stores() {
    use quench_runtime::staged::Allocation;
    use quench_runtime::staged::abstract_frame::Slot;
    use quench_runtime::staged::abstract_stage::Abstract;
    use quench_runtime::{ValueType, typed_ir::Type};

    let mut stage = Abstract::default();
    let mut closure = |function| Slot {
        value: stage.allocate((0, function), Allocation::Closure { function }),
        ty: Type::language(ValueType::Function),
    };
    let first = closure(0);
    for i in 1..130 {
        closure(i);
    }
    let last = closure(130);
    let later = closure(131);
    stage.named_store(first, quench_runtime::bytecode::Atom::from_raw(0), last);
    stage.named_store(last, quench_runtime::bytecode::Atom::from_raw(0), first);
    stage.release([first]);
    assert_eq!(stage.take_released(), vec![0, 130]);
    stage.release([last]);
    assert!(stage.take_released().is_empty());
    stage.named_store(last, quench_runtime::bytecode::Atom::from_raw(1), later);
    assert_eq!(stage.take_released(), vec![131]);
}

#[test]
fn a_keyed_store_initializes_a_named_read_through_an_alias() {
    let source = "var table = {}, key = 'answer'; table[key] = 7;
                  function read(alias) { return alias.answer; } read(table);";
    returns_number(solved_from_script(source, "read"), "read", 7);
}

#[test]
fn a_named_store_initializes_a_keyed_read_in_the_callee() {
    let source = "var table = {}; table.answer = 7;
                  function read(k) { return table[k]; } read('answer');";
    returns_number(solved_from_script(source, "read"), "read", 7);
}

#[test]
fn a_read_before_initialization_keeps_the_missing_case() {
    let source = "var table = {}; function read() { return table.answer; }
                  read(); table.answer = 7; read();";
    let returned = solved_from_script(source, "read").returned;
    assert!(!returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER));
}

#[test]
fn a_multi_key_store_does_not_initialize_either_key() {
    let source = "var table = {}; function write(k) { table[k] = 7; return table.answer; }
                  write('other'); write('answer');";
    let returned = solved_from_script(source, "write").returned;
    assert!(!returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER));
}
