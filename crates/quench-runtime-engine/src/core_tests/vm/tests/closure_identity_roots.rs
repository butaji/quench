//! VM regressions: closure identity roots.

use super::*;

#[test]
fn repeated_normal_closures_reuse_function_descriptor_shapes() {
    const CLOSURES: usize = 32;

    let program = Engine::specialize(
        "function outer() { return function plainName(x) { return x; }; }",
        "closure-shape-transition.js",
    )
    .unwrap();
    program.compile_released();
    let closure_id = program
        .functions
        .iter()
        .position(|function| {
            function.parent.is_some()
                && function
                    .name
                    .is_some_and(|atom| &program.atoms[atom.index()] == "plainName")
        })
        .unwrap() as u32;
    let mut vm = Vm::new(TestHost::default());
    vm.initialize(&program).unwrap();
    vm.heap.retain_allocations_for_test();

    let first = vm.closure(&program, closure_id, Value::NULL).unwrap();
    let first_shape = vm.object_data(first).unwrap().shape();
    let shapes_after_first = vm.shapes.len();
    let mut roots = vec![vm.heap.root(first)];

    for _ in 1..CLOSURES {
        let closure = vm.closure(&program, closure_id, Value::NULL).unwrap();
        assert_eq!(vm.object_data(closure).unwrap().shape(), first_shape);
        roots.push(vm.heap.root(closure));
    }

    assert_eq!(vm.shapes.len(), shapes_after_first);
    assert_eq!(roots.len(), CLOSURES);
}
