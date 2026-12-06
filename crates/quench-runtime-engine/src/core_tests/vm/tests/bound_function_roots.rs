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

#[test]
fn eval_vars_bound_by_nested_rest_elements_collide_with_lexicals() {
    // A direct eval's `var` may not redeclare its caller's lexical binding (ECMA-262
    // EvalDeclarationInstantiation step 3), including a name a nested rest element binds.
    let source = r#"
      const out = [];
      let x = 1;
      try { eval("var [...x] = [2]"); out.push("none"); } catch (e) { out.push(e.name); }
      function g() { let y = 1; try { eval("var {...y} = {}"); out.push("none"); } catch (e) { out.push(e.name); } }
      g();
      function h() { eval("var [a, ...z] = [3, 4]"); return z[0]; }
      out.push(h(), x);
      print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "eval-rest-collisions.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["SyntaxError SyntaxError 4 1"]);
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
    let target = vm.own_property(vm.core.realm.globals, atom).unwrap();
    let roots_before = vm.core.heap.root_count_for_test();
    let outcome = vm.bind_function(&program, target, &[]);
    assert_eq!(vm.core.heap.root_count_for_test(), roots_before, "{phase}");
    match outcome {
        Ok(function) => {
            assert_eq!(phase, "accept");
            assert!(vm.object_data(function).unwrap().proto().is_null());
            let atom = vm.intern_atom("length");
            assert_eq!(vm.own_property(function, atom), Some(Value::number(3.0)));
            let handle = vm.core.heap.weak_handle(function).unwrap();
            vm.collect_now(&program);
            assert!(vm.core.heap.weak_value(handle).is_none());
        }
        Err(error) => {
            assert_ne!(phase, "accept");
            let atom = vm.intern_atom("marker");
            let marker = vm.own_property(vm.core.realm.globals, atom).unwrap();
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
            let target = vm.own_property(vm.core.realm.globals, atom).unwrap();
            let roots_before = vm.core.heap.root_count_for_test();
            let outcome = vm.bind_function(&program, target, &[]);
            assert_eq!(outcome.is_err(), fails, "{metadata:?}");
            assert_eq!(
                vm.core.heap.root_count_for_test(),
                roots_before,
                "{metadata:?}"
            );
            if let Ok(function) = outcome {
                let handle = vm.core.heap.weak_handle(function).unwrap();
                vm.collect_now(&program);
                assert!(vm.core.heap.weak_value(handle).is_none());
            }
        }
    }
}

#[test]
fn bound_calls_and_base_class_constructions_pushed_in_place_keep_their_semantics() {
    // Bound calls and base class constructions run as in-loop frames: bound `this` and
    // argument order, nested binds, sloppy `this` coercion, `new.target`, fields, and a
    // constructor's primitive or object return all stay as a nested call makes them.
    let source = r#"
      'use strict';
      const out = [];
      function show(a, b, c) { return [this === undefined ? 'u' : typeof this === 'object' ? this.tag : String(this), a, b, c].join(':'); }
      const bound = show.bind({ tag: 'T' }, 1);
      const twice = bound.bind({ tag: 'ignored' }, 2);
      const loose = Function('return function(){ return this === globalThis ? "global" : typeof this; }')();
      for (let i = 0; i < 3; i++) {
        out.push(bound(i, 'x'), twice(i), show.bind(undefined)(i), loose.bind(null)(), loose.bind(5)());
      }
      class Base { x = 1; #p = 2; constructor(v) { this.v = v; this.nt = new.target === Base; } get p() { return this.#p; } }
      class Prim { constructor() { this.a = 1; return 7; } }
      class Obj { constructor() { return { other: true }; } }
      for (let i = 0; i < 2; i++) {
        const b = new Base(i);
        out.push([b.x, b.p, b.v, b.nt, Object.getPrototypeOf(b) === Base.prototype].join(','));
        out.push(new Prim().a, JSON.stringify(new Obj()));
        try { Base(1); } catch (e) { out.push(e.constructor.name); }
      }
      print(out.join('|'));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "bound-and-class-in-place.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "T:1:0:x|T:1:2:0|u:0::|global|object|T:1:1:x|T:1:2:1|u:1::|global|object|T:1:2:x|T:1:2:2|u:2::|global|object|1,2,0,true,true|1|{\"other\":true}|TypeError|1,2,1,true,true|1|{\"other\":true}|TypeError"
        ]
    );
}
