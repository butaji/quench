//! Tests the prototype chain a method read follows, and the methods a construction stores on it.

use super::common::solved_from_script;

#[test]
fn a_prototype_method_stored_before_the_read_is_its_own_function() {
    use quench_runtime::{ValueType, typed_ir::Type};
    let source = "function C() { this.v = 1; } C.prototype.get = function () { return this.v; }; \
                  function run() { var c = new C(); return c.get; } run();";
    let returned = solved_from_script(source, "run").returned;
    assert!(returned.ty.is_subtype(Type::language(ValueType::Function)), "run returns {returned:?}");
}

#[test]
fn a_prototype_method_call_returns_its_number() {
    let source = "function C() { this.v = 1; } C.prototype.get = function () { return this.v; }; \
                  function run() { var c = new C(); return c.get(); } run();";
    let returned = solved_from_script(source, "run").returned;
    assert!(returned.ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER), "run returns {returned:?}");
}

#[test]
fn a_proto_store_redirects_the_chain_a_method_read_follows() {
    use quench_runtime::{ValueType, typed_ir::Type};
    let source = "function C() { } C.prototype.get = function () { return 1; }; \
                  function run() { var c = new C(); c.__proto__ = {}; return c.get; } run();";
    let returned = solved_from_script(source, "run").returned;
    assert!(!returned.ty.is_subtype(Type::language(ValueType::Function)), "run returns {returned:?}");
}

#[test]
fn a_prototype_replaced_after_its_method_store_keeps_the_missing_case() {
    use quench_runtime::{ValueType, typed_ir::Type};
    let source = "function C() { } C.prototype.get = function () { return 1; }; \
                  C.prototype = {}; function run() { return new C().get; } run();";
    let returned = solved_from_script(source, "run").returned;
    assert!(!returned.ty.is_subtype(Type::language(ValueType::Function)), "run returns {returned:?}");
}
