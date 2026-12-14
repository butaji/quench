//! Indexed assignment under inherited property descriptors.
use super::*;
use quench_runtime::test_host::TestHost;

#[test]
fn indexed_write_still_calls_an_inherited_numeric_setter() {
    let source = r#"
        var observed = -1;
        Object.defineProperty(Array.prototype, "5", {
            configurable: true,
            set: function(value) { observed = value; }
        });
        var array = [];
        array[5] = 17;
        if (observed !== 17 || Object.prototype.hasOwnProperty.call(array, "5")) {
            throw new Error("inherited numeric setter was skipped");
        }
    "#;
    let program = quench_runtime::Engine::specialize(source, "array-index-setter.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
}

#[test]
fn indexed_write_keeps_default_inherited_data_semantics_without_atoms() {
    let source = r#"
        var prototype = [41];
        var array = [];
        Object.setPrototypeOf(array, prototype);
        array[0] = 9;
        if (array[0] !== 9 || prototype[0] !== 41 || !array.hasOwnProperty(0)) {
            throw new Error("indexed write did not create an own element");
        }
    "#;
    let program = quench_runtime::Engine::specialize(source, "array-index-prototype-data.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    assert!(vm.lookup_array_index_atom(0).is_none());
    vm.execute(&program).unwrap();
}
