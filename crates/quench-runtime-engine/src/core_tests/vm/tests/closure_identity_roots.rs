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
                    .is_some_and(|atom| &program.atoms[atom as usize] == "plainName")
        })
        .unwrap() as u32;
    let mut vm = Vm::new(TestHost::default());
    vm.initialize(&program).unwrap();
    vm.core.heap.retain_allocations_for_test();

    let first = vm.closure(&program, closure_id, Value::NULL).unwrap();
    let first_shape = vm.object_data(first).unwrap().shape();
    let shapes_after_first = vm.shape_state.shapes.len();
    let mut roots = vec![vm.core.heap.root(first)];

    for _ in 1..CLOSURES {
        let closure = vm.closure(&program, closure_id, Value::NULL).unwrap();
        assert_eq!(vm.object_data(closure).unwrap().shape(), first_shape);
        roots.push(vm.core.heap.root(closure));
    }

    assert_eq!(vm.shape_state.shapes.len(), shapes_after_first);
    assert_eq!(roots.len(), CLOSURES);
}

#[test]
fn closure_names_keep_their_shapes_across_collections() {
    // Closures of one site take their named shape from a memo, which collections that
    // renumber shapes clear; names, descriptors and a later rename stay exact.
    let source = r#"
      const out = [];
      function make(i) {
        const named = () => i;
        const other = function inner() {};
        const method = { meth() {} }.meth;
        const anon = [() => 0][0];
        return [named, other, method, anon];
      }
      function churn() { let keep = null; for (let i = 0; i < 300000; i++) keep = { i, next: keep && i % 7 ? null : keep }; return keep; }
      for (let round = 0; round < 3; round++) {
        const fns = make(round);
        out.push(fns.map((f) => f.name).join("/"), Object.getOwnPropertyNames(fns[0]).join(), JSON.stringify(Object.getOwnPropertyDescriptor(fns[1], "name")));
        churn();
        const again = make(round + 10);
        out.push(again.map((f) => f.name).join("/"), again[0] !== fns[0]);
        Object.defineProperty(again[0], "name", { value: "renamed" });
        out.push(again[0].name, make(0)[0].name);
      }
      print(out.join("|"));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "closure-names.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "named/inner/meth/|length,name|{\"value\":\"inner\",\"writable\":false,\"enumerable\":false,\"configurable\":true}|named/inner/meth/|true|renamed|named|named/inner/meth/|length,name|{\"value\":\"inner\",\"writable\":false,\"enumerable\":false,\"configurable\":true}|named/inner/meth/|true|renamed|named|named/inner/meth/|length,name|{\"value\":\"inner\",\"writable\":false,\"enumerable\":false,\"configurable\":true}|named/inner/meth/|true|renamed|named"
        ]
    );
}

/// The `source` text of `call_only_closures_make_their_prototype_when_caller_reaches_them`.
const CALL_ONLY_CLOSURES_MAKE_THEIR_PROTOTYPE_WHEN_CALLER_REACHES_THEM_SOURCE: &str = r#"
      var seen = [];
      function probe() {
        var f = probe.caller;
        var d = Object.getOwnPropertyDescriptor(f, 'prototype');
        var names = Object.getOwnPropertyNames(f).filter(function (n) { return n !== 'arguments' && n !== 'caller'; });
        seen.push([names.join(','), typeof d.value, d.writable, d.enumerable, d.configurable,
          f.prototype.constructor === f, Object.getOwnPropertyNames(f.prototype).join(','),
          Object.getPrototypeOf(f.prototype) === Object.prototype].join('|'));
        var o = new f(true);
        seen.push(o instanceof f);
        return 1;
      }
      function callOnly(n) {
        var loop;
        var total = 0;
        loop = function (stop) { if (stop) return 0; total += n; return probe(); };
        (loop(false)), (total += 1);
        return total;
      }
      function escapes() {
        var g;
        g = function () { return 1; };
        var k;
        k = function () { return arguments.callee === k; };
        var e;
        e = function () { return 4; };
        e();
        return [typeof g.prototype, k(), eval('typeof e.prototype')].join('|');
      }
      function returned() { var r; r = function () { return 3; }; return r; }
      print(JSON.stringify([callOnly(5), escapes(), typeof returned().prototype, seen]));
    "#;

/// A call-only closure makes no `prototype` until a callee's legacy `caller` reaches it, and
/// then has the one its creation would have made (Node v22 oracle). Closures whose value
/// escapes, is named by `arguments` or by a direct `eval` keep theirs from creation.
#[test]
fn call_only_closures_make_their_prototype_when_caller_reaches_them() {
    let source = CALL_ONLY_CLOSURES_MAKE_THEIR_PROTOTYPE_WHEN_CALLER_REACHES_THEM_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "call-only-prototype.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"[6,"object|true|object","object",["length,name,prototype|object|true|false|false|true|constructor|true",true]]"#
        ]
    );
}
