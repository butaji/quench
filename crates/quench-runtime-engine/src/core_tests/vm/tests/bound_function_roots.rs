//! VM regressions: bound function roots.

use super::*;

#[test]
fn default_osr_integer_bound_admission_preserves_fractional_and_effectful_comparisons() {
    let source = r#"
        function pipe(){
            const limit=globalThis.limit;
            function step(x){for(let k=0;k<1;k=(k+1)|0)x=(x+1)|0;return x;}
            let sum=0;
            for(let i=0;i<limit;i=(i+1)|0)sum=step(sum);
            return sum;
        }
        let comparisons=0;
        for(const limit of [-1,0,1,0.5,1.5,2000.5,NaN,'2000.5',2000n,
            {valueOf(){comparisons++;return 2000.5;}}]){
            globalThis.limit=limit;
            print(pipe());
        }
        print(comparisons);
    "#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert_eq!(
        run.outcome.printed,
        [
            "0", "0", "1", "1", "2", "2001", "0", "2001", "2000", "2001", "2002"
        ]
    );
}

/// Binds a proxy target and reads the metadata it exposes, in the order the bind observes it.
const BOUND_PROXY_METADATA_SCRIPT: &str = r#"
        var events = [], prototype = {};
        var target = new Proxy(function(a, b, c) { return this.value + a; }, {
            getPrototypeOf() { events.push('prototype'); return prototype; },
            getOwnPropertyDescriptor(target, key) {
                events.push('own:' + key);
                return {value: 3, configurable: true};
            },
            get(target, key) {
                events.push('get:' + key);
                return key === 'length' ? 3.9 : 'example';
            }
        });
        var bound = Function.prototype.bind.call(target, {value: 40}, 2);
        print(events.join(','));
        print(Object.getPrototypeOf(bound) === prototype);
        print(bound.length);
        print(bound.name);
        print(bound());
        print(Object.getOwnPropertyDescriptor(bound, 'length').writable);
        print(Object.getOwnPropertyDescriptor(bound, 'length').enumerable);
        print(Object.getOwnPropertyDescriptor(bound, 'length').configurable);
        var absent = new Proxy(function() {}, {
            getOwnPropertyDescriptor() { return undefined; },
            get(target, key) {
                if (key === 'length') throw new Error('length must not be read');
                return 1337;
            }
        });
        bound = Function.prototype.bind.call(absent);
        print(bound.length);
        print(bound.name);
        var plain = function() {};
        Object.setPrototypeOf(plain, null);
        bound = Function.prototype.bind.call(plain);
        print(Object.getPrototypeOf(bound) === null);
    "#;

#[test]
fn bound_function_observes_proxy_metadata_order_and_prototype() {
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(BOUND_PROXY_METADATA_SCRIPT, "bound-proxy-metadata.js").unwrap();
        if let Err(error) = vm.execute(&program) {
            panic!("{}", vm.format_error(&program, &error));
        }
        assert_eq!(
            output.borrow().as_slice(),
            [
                "prototype,own:length,get:length,get:name",
                "true",
                "2",
                "bound example",
                "42",
                "false",
                "false",
                "true",
                "0",
                "bound ",
                "true",
            ]
        );
    }
}

/// The script whose proxy traps throw the marker at the trap named by `phase`, or accept.
fn bound_proxy_roots_script(phase: &str) -> String {
    format!(
        r#"
                var marker = {{}};
                var target = new Proxy(function() {{}}, {{
                    getPrototypeOf() {{
                        $262.gc(); if ('{phase}' === 'prototype') throw marker;
                        return null;
                    }},
                    getOwnPropertyDescriptor() {{
                        $262.gc(); if ('{phase}' === 'descriptor') throw marker;
                        return {{value: 3, configurable: true}};
                    }},
                    get(target, key) {{
                        $262.gc(); if ('{phase}' === key) throw marker;
                        return key === 'length' ? 3 : 'rooted';
                    }}
                }});
            "#
    )
}

/// Binds the proxy target in one phase and checks that binding releases every root it took.
fn check_bound_proxy_roots_phase(specialized: bool, phase: &str) {
    let mut vm = Vm::new(TestHost::default().with_test262());
    let source = bound_proxy_roots_script(phase);
    let program = if specialized {
        Engine::specialize(&source, "bound-proxy-roots.js")
    } else {
        Engine::specialize_unspecialized(&source, "bound-proxy-roots.js")
    }
    .unwrap();
    vm.execute(&program).unwrap();
    let atom = vm.intern_atom("target");
    let target = vm.own_property(vm.realm.globals, atom).unwrap();
    let roots_before = vm.heap.root_count_for_test();
    let outcome = vm.bind_function(&program, target, &[]);
    assert_eq!(vm.heap.root_count_for_test(), roots_before, "{phase}");
    match outcome {
        Ok(function) => {
            assert_eq!(phase, "accept");
            assert!(vm.object_data(function).unwrap().proto().is_null());
            let atom = vm.intern_atom("length");
            assert_eq!(vm.own_property(function, atom), Some(Value::number(3.0)));
            let handle = vm.heap.weak_handle(function).unwrap();
            vm.collect_now(&program);
            assert!(vm.heap.weak_value(handle).is_none());
        }
        Err(error) => {
            assert_ne!(phase, "accept");
            let atom = vm.intern_atom("marker");
            let marker = vm.own_property(vm.realm.globals, atom).unwrap();
            assert_eq!(error.thrown_value(), Some(marker), "{phase}");
        }
    }
}

#[test]
fn bound_function_proxy_metadata_roots_survive_gc_and_abrupt_completion() {
    for specialized in [true, false] {
        for phase in ["accept", "prototype", "descriptor", "length", "name"] {
            check_bound_proxy_roots_phase(specialized, phase);
        }
    }
}

/// The script defining the bound target, with the metadata (or trap) that makes binding fail.
fn bound_metadata_source(metadata: Option<&str>) -> String {
    match metadata {
        None => "function target() {}".to_owned(),
        Some(trap @ ("getPrototypeOf" | "getOwnPropertyDescriptor")) => format!(
            "var target = new Proxy(function() {{}}, {{ \
             {trap}() {{throw new Error('{trap}')}} }});"
        ),
        Some(property) => format!(
            "function target() {{}} Object.defineProperty(target, '{property}', \
             {{get() {{throw new Error('{property}')}}}});"
        ),
    }
}

#[test]
fn bound_function_metadata_roots_release_on_normal_and_abrupt_completion() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for (metadata, fails) in [
            (None, false),
            (Some("length"), true),
            (Some("name"), true),
            (Some("getPrototypeOf"), true),
            (Some("getOwnPropertyDescriptor"), true),
        ] {
            let mut vm = Vm::new(TestHost::default());
            let source = bound_metadata_source(metadata);
            let program = compile(&source, "bound-metadata-roots.js").unwrap();
            vm.execute(&program).unwrap();
            let atom = vm.intern_atom("target");
            let target = vm.own_property(vm.realm.globals, atom).unwrap();
            let roots_before = vm.heap.root_count_for_test();
            let outcome = vm.bind_function(&program, target, &[]);
            assert_eq!(outcome.is_err(), fails, "{metadata:?}");
            assert_eq!(vm.heap.root_count_for_test(), roots_before, "{metadata:?}");
            if let Ok(function) = outcome {
                let handle = vm.heap.weak_handle(function).unwrap();
                vm.collect_now(&program);
                assert!(vm.heap.weak_value(handle).is_none());
            }
        }
    }
}

