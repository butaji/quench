//! VM regressions: intrinsic constructors.

use super::*;

/// Guest code that mutates `Math` after startup intrinsics are sealed.
const DEFERRED_MATH_SOURCE: &str = r#"
        function mutate() {
            Math.abs = () => 99;
            globalThis.Math = { abs: () => 123 };
        }
        function read() { return Math.abs(-7); }
    "#;

#[test]
fn deferred_math_joins_startup_intrinsics_before_guest_mutation() {
    let program = Engine::specialize(DEFERRED_MATH_SOURCE, "deferred-math-intrinsics.js").unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        vm.seal_startup_intrinsics();
        let mutate = vm.lookup_atom("mutate").unwrap();
        let mutate = vm.own_property(vm.core.realm.globals, mutate).unwrap();
        let read = vm.lookup_atom("read").unwrap();
        let read = vm.own_property(vm.core.realm.globals, read).unwrap();
        vm.call_value(&program, mutate, Value::UNDEFINED, &[])
            .unwrap();
        vm.enter_startup_intrinsics(&program).unwrap();
        assert_eq!(
            vm.call_value(&program, read, Value::UNDEFINED, &[])
                .unwrap(),
            Value::integer(7)
        );
        vm.leave_startup_intrinsics(&program).unwrap();
        assert_eq!(
            vm.call_value(&program, read, Value::UNDEFINED, &[])
                .unwrap(),
            Value::integer(123)
        );
    }
}

#[test]
fn deferred_builtin_namespaces_preserve_reflection_replacements_and_identity() {
    let program = Engine::specialize(r#"
        function check(ok, message) { if (!ok) throw new Error(message); }
        const keys = Object.getOwnPropertyNames(globalThis);
        const mathIndex = keys.indexOf('Math');
        check(keys.indexOf('JSON') < keys.indexOf('Reflect') && keys.indexOf('Reflect') < mathIndex, 'namespace order');
        const replacement = { own: true };
        globalThis.JSON = replacement;
        delete globalThis.Reflect;
        Object.defineProperty(Object.prototype, 'abs', { configurable: true, get() { throw new Error('prototype getter'); } });
        const descriptor = Object.getOwnPropertyDescriptor(globalThis, 'Math');
        check(descriptor.writable && !descriptor.enumerable && descriptor.configurable, 'global data attributes');
        check(descriptor.value === Math && Math === globalThis.Math, 'stable identity');
        check(Object.getPrototypeOf(Math) === Object.prototype, 'namespace prototype');
        check(Object.getPrototypeOf(Math.abs) === Function.prototype, 'function prototype');
        check(Math.abs(-7) === 7 && Math.sin(0) === 0, 'canonical operations');
        const abs = Object.getOwnPropertyDescriptor(Math, 'abs');
        check(abs.writable && !abs.enumerable && abs.configurable && abs.value.name === 'abs' && abs.value.length === 1, 'method descriptor');
        check(Math[Symbol.toStringTag] === 'Math', 'toStringTag');
        check(globalThis.JSON === replacement && !('Reflect' in globalThis), 'other replacements survive');
        check(Object.getOwnPropertyNames(globalThis).indexOf('Math') === mathIndex - 1, 'position after delete');
        delete Object.prototype.abs;
        check(Object.freeze(Math) === Math && Object.isFrozen(Math), 'integrity');
    "#, "namespace-observation.js").unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
    }
}

#[test]
fn aggregate_error_intrinsics_and_reason_roots_follow_the_active_realm() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for foreign in [false, true] {
            let mut vm = Vm::new(TestHost::default().with_test262());
            let program = compile(
                "var foreign = $262.createRealm().global;",
                "aggregate-intrinsics-roots.js",
            )
            .unwrap();
            vm.execute(&program).unwrap();
            if foreign {
                let atom = vm.intern_atom("foreign");
                let global = vm.own_property(vm.core.realm.globals, atom).unwrap();
                vm.switch_realm_global(global);
            }
            assert_aggregate_error_roots(&mut vm, &program);
        }
    }
}

fn assert_aggregate_error_roots(vm: &mut Vm, program: &quench_runtime::ResidualProgram) {
    let global = vm.core.realm.globals;
    let error_prototype =
        vm.core.realm.intrinsics.builtin_prototypes[&(global, Native::AggregateError)];
    let array_prototype = vm.array_prototype_for_realm(global);
    let promise_prototype = vm.core.realm.intrinsics.builtin_prototypes[&(global, Native::Promise)];
    for name in ["AggregateError", "Array", "Promise"] {
        let atom = vm.intern_atom(name);
        vm.set_property(global, atom, Value::NULL).unwrap();
    }
    vm.collect_now(program);
    assert!(vm.core.heap.is_live(promise_prototype));
    let roots = vm.core.heap.root_count_for_test();
    let reason = vm.object();
    let reason_weak = vm.core.heap.weak_handle(reason).unwrap();
    let error = vm.aggregate_error(program, vec![reason]).unwrap();
    let errors = assert_aggregate_error_shape(vm, error, error_prototype, array_prototype);
    let error_weak = vm.core.heap.weak_handle(error).unwrap();
    let errors_weak = vm.core.heap.weak_handle(errors).unwrap();
    let root = vm.core.heap.root(error);
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(reason_weak).is_some());
    assert!(vm.core.heap.weak_value(errors_weak).is_some());
    vm.core.heap.release_root(root);
    vm.collect_now(program);
    assert!(vm.core.heap.weak_value(reason_weak).is_none());
    assert!(vm.core.heap.weak_value(errors_weak).is_none());
    assert!(vm.core.heap.weak_value(error_weak).is_none());
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
}

fn assert_aggregate_error_shape(
    vm: &mut Vm,
    error: Value,
    error_prototype: Value,
    array_prototype: Value,
) -> Value {
    assert!(vm.error_is_error(error));
    assert_eq!(vm.object_data(error).unwrap().proto(), error_prototype);
    let errors_atom = vm.intern_atom("errors");
    let errors = vm.own_property(error, errors_atom).unwrap();
    assert_eq!(vm.object_data(errors).unwrap().proto(), array_prototype);
    errors
}

#[test]
fn promise_constructor_intrinsics_survive_guest_binding_and_prototype_mutation() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let mut vm = Vm::new(TestHost::default().with_test262());
        let program = compile(
            "var foreign = $262.createRealm().global; var invalid = () => {};",
            "promise-intrinsic-roots.js",
        )
        .unwrap();
        vm.execute(&program).unwrap();
        assert_promise_constructor_survives(&mut vm, &program);
    }
}

fn assert_promise_constructor_survives(vm: &mut Vm, program: &quench_runtime::ResidualProgram) {
    let invalid_atom = vm.intern_atom("invalid");
    let invalid = vm
        .own_property(vm.core.realm.globals, invalid_atom)
        .unwrap();
    let foreign_atom = vm.intern_atom("foreign");
    let foreign = vm
        .own_property(vm.core.realm.globals, foreign_atom)
        .unwrap();
    vm.switch_realm_global(foreign);
    let constructor = vm.core.realm.intrinsics.promise_constructors[&foreign];
    let weak = vm.core.heap.weak_handle(constructor).unwrap();
    let prototype = vm.core.realm.intrinsics.builtin_prototypes[&(foreign, Native::Promise)];
    let promise_atom = vm.intern_atom("Promise");
    vm.set_property(foreign, promise_atom, Value::NULL).unwrap();
    let constructor_atom = vm.intern_atom("constructor");
    vm.set_property(prototype, constructor_atom, Value::NULL)
        .unwrap();
    vm.collect_now(program);
    assert_eq!(vm.core.heap.weak_value(weak), Some(constructor));
    let source = vm.promise_object().unwrap();
    vm.set_property(source, constructor_atom, Value::UNDEFINED)
        .unwrap();
    let roots = vm.core.heap.root_count_for_test();
    let result = vm
        .promise_then(program, source, Value::UNDEFINED, Value::UNDEFINED)
        .unwrap();
    assert_eq!(vm.object_data(result).unwrap().proto(), prototype);
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    let value = vm.object();
    assert!(
        vm.promise_resolve_for_constructor(program, invalid, value)
            .is_err()
    );
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
}

#[test]
fn lane_name_loads_resolve_undefined_intrinsics_and_call_receivers() {
    // By-name loads of the global `undefined`, of globals a call reads (whose receiver is
    // `undefined`: a strict function's `this`, globalThis for a sloppy one), of intrinsic
    // names (`{ __proto__: v }`, `super`) and of intrinsic natives, run from their first
    // resolution to their bound reads (`load_name_resolve_miss`, `name_row`). The
    // expected values are Node's.
    let source = r#"
      function hot(f) { var s = 0; for (var i = 0; i < 3000; i++) s = (s + f(i)) | 0; return s; }
      function strictThis() { "use strict"; return this === undefined ? 1 : 0; }
      function sloppyThis() { return this === globalThis ? 1 : 0; }
      var out = [];
      out.push(hot(function () { return undefined === void 0 ? 1 : 0; }));
      out.push(hot(function () { return strictThis(); }));
      out.push(hot(function () { return sloppyThis(); }));
      out.push(hot(function (i) { return Math.max(i, 5) & 7; }));
      out.push(hot(function (i) { return { __proto__: Array.prototype, v: i } instanceof Array ? 1 : 0; }));
      class A { m() { return 1; } }
      class B extends A { m() { return super.m() + 1; } }
      var b = new B();
      out.push(hot(function () { return b.m(); }));
      out.push(hot(function () { return typeof parseInt === "function" ? 1 : 0; }));
      out.push(hot(function () { return Number.isInteger(parseInt("12", 10)) ? 2 : 0; }));
      print(out.join(" "));
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert_eq!(
        run.outcome.printed,
        ["3000 3000 3000 10515 3000 6000 3000 6000"]
    );
}

#[test]
fn lane_intrinsic_native_reads_keep_each_name_its_own_native() {
    // Hot reads of several intrinsic names (`{ __proto__: v }`, `super.x = v`) interleave: each
    // atom reads the native its own first run recorded (`Vm::intrinsic_natives`, by atom).
    let source = r#"
      function hot(f) { var s = 0; for (var i = 0; i < 3000; i++) s = (s + f(i)) | 0; return s; }
      class A { set x(v) { this.y = v; } }
      class B extends A { m(v) { super.x = v; return this.y; } }
      var b = new B();
      var p = { tag: 1 };
      print([hot(function (i) { return { __proto__: p, v: i }.tag; }),
             hot(function (i) { return b.m(i & 3); }),
             hot(function (i) { return { __proto__: null, v: i }.v & 1; })].join(" "));
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert_eq!(run.outcome.printed, ["3000 4500 1500"]);
}
