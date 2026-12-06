//! VM regressions: array reduction roots.

use super::*;

#[test]
fn sort_snapshot_roots_release_after_guest_failures_and_writeback() {
    let cases = [
        (
            "var source = [3, 1, 2]; var comparator = (left, right) => left - right;",
            false,
            false,
        ),
        (
            "var source = null; var comparator = (left, right) => left - right;",
            true,
            true,
        ),
        (
            "var source = [3, 1, 2]; var comparator = undefined; \
          Object.defineProperty(source, '1', {get() {throw new Error('getter')}});",
            true,
            true,
        ),
        (
            "var source = [3, 1, 2]; var comparator = () => {throw new Error('compare')};",
            true,
            true,
        ),
        (
            "var source = [3, 1, 2]; var comparator = () => \
          ({valueOf() {throw new Error('coercion')}});",
            true,
            true,
        ),
        (
            "var source = [{toString() {throw new Error('string')}}, {}]; var comparator = undefined;",
            true,
            true,
        ),
        (
            "var source = [3, 1, 2]; var comparator = undefined; \
          Object.defineProperty(source, '0', {get() {return 3}, set() {throw new Error('setter')}});",
            true,
            false,
        ),
        (
            "var source = [3, , 1]; var comparator = undefined; \
          Object.defineProperty(source, '2', {configurable: false});",
            true,
            false,
        ),
    ];
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (source, sort_fails, copy_fails) in cases {
            for (native, fails) in [
                (Native::ArraySort, sort_fails),
                (Native::ArrayToSorted, copy_fails),
            ] {
                let mut vm = Vm::new(TestHost::default());
                let program = compile(source, "sort-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let source_atom = vm.intern_atom("source");
                let source = vm.own_property(vm.realm.globals, source_atom).unwrap();
                let comparator_atom = vm.intern_atom("comparator");
                let comparator = vm.own_property(vm.realm.globals, comparator_atom).unwrap();
                let roots_before = vm.heap.root_count_for_test();
                let outcome = vm.array_modern_native(&program, native, source, &[comparator]);
                assert_eq!(outcome.is_err(), fails);
                assert_eq!(vm.heap.root_count_for_test(), roots_before);
                if native == Native::ArrayToSorted
                    && let Ok(result) = outcome
                {
                    let handle = vm.heap.weak_handle(result).unwrap();
                    vm.collect_now(&program);
                    assert!(vm.heap.weak_value(handle).is_none());
                }
            }
        }
    }
}

#[test]
fn array_copy_roots_release_after_success_getters_and_coercion_errors() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (source, getters_fail, coercion_fails) in [
            ("var source = [1, 2, 3]; var index = 1;", false, false),
            (
                "var source = [1, 2, 3]; var index = 1; \
              for (var key of [0, 1, 2]) Object.defineProperty(source, key, \
              {get() {throw new Error('getter')}});",
                true,
                false,
            ),
            (
                "var source = [1, 2, 3]; var index = {valueOf() {throw new Error('coercion')}};",
                false,
                true,
            ),
        ] {
            for native in [
                Native::ArrayWith,
                Native::ArrayToReversed,
                Native::ArrayToSpliced,
            ] {
                let mut vm = Vm::new(TestHost::default());
                let program = compile(source, "copy-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let source_atom = vm.intern_atom("source");
                let source = vm.own_property(vm.realm.globals, source_atom).unwrap();
                let index_atom = vm.intern_atom("index");
                let index = vm.own_property(vm.realm.globals, index_atom).unwrap();
                let roots_before = vm.heap.root_count_for_test();
                let outcome =
                    vm.array_copy_native(&program, native, source, &[index, Value::number(1.0)]);
                assert_eq!(
                    outcome.is_err(),
                    getters_fail || (coercion_fails && native != Native::ArrayToReversed)
                );
                assert_eq!(vm.heap.root_count_for_test(), roots_before);
                if let Ok(result) = outcome {
                    let handle = vm.heap.weak_handle(result).unwrap();
                    vm.collect_now(&program);
                    assert!(vm.heap.weak_value(handle).is_none());
                }
            }
        }
    }
}

#[test]
fn reduction_roots_release_on_success_and_abrupt_completion() {
    let cases = reduction_cases();
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for native in [Native::ArrayReduce, Native::ArrayReduceRight] {
            for (source, fails_without_initial, fails_with_initial) in cases {
                for (initial, fails) in [(false, fails_without_initial), (true, fails_with_initial)]
                {
                    let mut vm = Vm::new(TestHost::default());
                    let program = compile(source, "reduce-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let source_atom = vm.intern_atom("source");
                    let source = vm.own_property(vm.realm.globals, source_atom).unwrap();
                    let callback_atom = vm.intern_atom("callback");
                    let callback = vm.own_property(vm.realm.globals, callback_atom).unwrap();
                    let mut args = vec![callback];
                    if initial {
                        args.push(Value::UNDEFINED);
                    }
                    let roots_before = vm.heap.root_count_for_test();
                    let outcome = vm.array_callback_native(&program, native, source, &args);
                    assert_eq!(outcome.is_err(), fails);
                    assert_eq!(vm.heap.root_count_for_test(), roots_before);
                    if let Ok(result) = outcome
                        && let Some(handle) = vm.heap.weak_handle(result)
                    {
                        vm.collect_now(&program);
                        assert!(vm.heap.weak_value(handle).is_none());
                    }
                }
            }
        }
    }
}

/// Source, and whether the reduction fails without and with an initial value.
fn reduction_cases() -> [(&'static str, bool, bool); 5] {
    [
        (
            "var source = [1, 2]; var callback = (accumulator, value) => ({sum: 42});",
            false,
            false,
        ),
        (
            "var source = [1, 2]; var callback = () => {throw new Error('callback')};",
            true,
            true,
        ),
        (
            "var source = [1, 2]; var callback = () => ({sum: 42}); \
          for (var index of [0, 1]) Object.defineProperty(source, index, \
          {get() {throw new Error('getter')}});",
            true,
            true,
        ),
        (
            "var source = new Proxy([1, 2], {has() {throw new Error('has')}}); \
          var callback = () => ({sum: 42});",
            true,
            true,
        ),
        (
            "var source = []; var callback = () => ({sum: 42});",
            true,
            false,
        ),
    ]
}

#[test]
fn flattening_roots_release_after_success_and_abrupt_completion() {
    let cases = [
        (
            "var source = [1]; var mapper = value => [value];",
            false,
            false,
        ),
        (
            "var source = [1]; var mapper = value => [value]; \
          Object.defineProperty(source, '0', {get() {throw new Error('source')}});",
            true,
            true,
        ),
        (
            "var nested = [1]; Object.defineProperty(nested, '0', \
          {get() {throw new Error('nested')}}); var source = [nested]; var mapper = value => value;",
            true,
            true,
        ),
        (
            "var source = [1]; var mapper = value => [value]; \
          source.constructor = {[Symbol.species]: function() { \
          return new Proxy({}, {defineProperty() {return false}})}};",
            true,
            true,
        ),
        (
            "var source = [1]; var mapper = value => {throw new Error('mapper')};",
            false,
            true,
        ),
    ];
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (source, flat_fails, flat_map_fails) in cases {
            for (native, fails) in [
                (Native::ArrayFlat, flat_fails),
                (Native::ArrayFlatMap, flat_map_fails),
            ] {
                let mut vm = Vm::new(TestHost::default());
                let program = compile(source, "flatten-roots.js").unwrap();
                vm.execute(&program).unwrap();
                let source_atom = vm.intern_atom("source");
                let source = vm.own_property(vm.realm.globals, source_atom).unwrap();
                let mapper_atom = vm.intern_atom("mapper");
                let mapper = vm.own_property(vm.realm.globals, mapper_atom).unwrap();
                let args = if native == Native::ArrayFlatMap {
                    vec![mapper]
                } else {
                    vec![]
                };
                let roots_before = vm.heap.root_count_for_test();
                let outcome = vm.array_flatten_native(&program, native, source, &args);
                assert_eq!(outcome.is_err(), fails);
                assert_eq!(vm.heap.root_count_for_test(), roots_before);
                if let Ok(result) = outcome {
                    let handle = vm.heap.weak_handle(result).unwrap();
                    vm.collect_now(&program);
                    assert!(vm.heap.weak_value(handle).is_none());
                }
            }
        }
    }
}

#[test]
fn flattening_uses_rooted_frames_instead_of_native_recursion() {
    const NESTING_DEPTH: usize = 4096;
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize("", "deep-flatten.js").unwrap();
    vm.initialize(&program).unwrap();
    let mut nested = Value::number(42.0);
    for _ in 0..NESTING_DEPTH {
        nested = vm.new_array(vec![nested]);
    }
    let roots_before = vm.heap.root_count_for_test();
    let result = vm
        .array_flatten_native(
            &program,
            Native::ArrayFlat,
            nested,
            &[Value::number(f64::INFINITY)],
        )
        .unwrap();
    assert_eq!(vm.array_value_at(result, 0), Value::number(42.0));
    assert_eq!(vm.heap.root_count_for_test(), roots_before);
}
