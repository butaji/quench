//! Tests the elements of array literals and realm arrays, including holes.

use super::common;
use super::common::solved_from_script;

#[test]
fn an_element_below_a_dense_literal_length_is_present() {
    let returned = solved_from_script("function f(x, y) { var a = [x, y, x]; return a[1]; } f(2, 3);", "f").returned;
    assert!(returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER), "f returns {returned:?}");
}

#[test]
fn a_store_past_the_elements_may_leave_a_hole() {
    let returned = solved_from_script("function g(x, y) { var a = [x, y, x]; a[7] = 4; return a[1]; } g(2, 3);", "g").returned;
    assert!(!returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER), "g returns {returned:?}");
}

#[test]
fn a_realm_array_of_a_length_holds_holes_of_that_length() {
    use quench_runtime::staged::abstract_frame::Slot;
    use quench_runtime::typed_ir::{IntRange, Type};
    let source = "function run() { var a = new Array(3); a[0] = 1; \
                  console.log(a[0] + a[1]); return a; } run();";
    let (mut stage, solved) = common::solve_with_stage(source, None, "run");
    let &[site] = stage.sites(solved.returned.value) else { panic!("one array site") };
    assert_eq!(stage.dense_at(site), Some(3));
    let read = stage.element_at(solved.returned, Slot::of_ints(IntRange { min: 1, max: 1 }));
    assert!(Type::UNDEFINED.is_subtype(read.ty), "a hole reads undefined: {read:?}");
    assert!(Type::NUMBER.is_subtype(read.ty), "a stored element reads a Number: {read:?}");
}
