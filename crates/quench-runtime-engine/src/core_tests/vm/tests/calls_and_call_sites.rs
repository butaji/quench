//! VM regressions: calls and call sites.

use super::*;

#[test]
fn call_sites_test_each_target_their_link_names() {
    // One call site links the target cache entry of a plain callee, which dies; after the
    // collection, functions that need another entry (a kept `arguments`, values past their
    // parameters) can take its handle, and so its entry. Each call still makes the tests its
    // own target needs. Expected values are Node's (v26). It guards the plain call's tests;
    // the trunk crash it follows (JetStream typescript-lib) it does not reproduce itself.
    let source = r#"
      function site(f, v) { return f(v, 2); }
      function plain(i) { return function (x, y) { return x + y + i; }; }
      var out = 0;
      for (var round = 0; round < 40; round++) {
        var f = plain(round);
        for (var k = 0; k < 60; k++) out += site(f, k) - k - 2 - round;
        f = null;
        $262.gc();
        for (var j = 0; j < 30; j++) {
          var keeps = function () { return arguments.length * 100 + arguments[1]; };
          var fewer = function (x) { return x; };
          out += site(keeps, j) - 202;
          out += site(fewer, j) - j;
        }
      }
      print(String(out));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
    let program = Engine::specialize(source, "call-link-reuse.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["0"]);
}

#[test]
fn super_inside_with_reads_the_home_object() {
    // A `with` object cannot shadow the compiler's binding of a method's home object.
    let source = "var o = { m() { with ({ x: 9 }) { return super.x + x + (() => super.x)(); } } };\n\
                  Object.setPrototypeOf(o, { x: 3 });\n\
                  var result = o.m();";
    let program = Engine::specialize(source, "super-inside-with.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let name = vm.intern_atom("result");
    let result = vm.own_property(vm.realm.globals, name).unwrap();
    assert_eq!(result.as_number(), Some(15.0));
}

#[test]
fn lane_forwarded_calls_run_callees_of_other_programs_in_their_program() {
    // `f.call(...)` and a bound call of a callee compiled as another program, made from a
    // lane function often enough that its cross-program target is cached: the callee reads
    // its own program's names, constants and field sites (`globalThis`, a defined property,
    // string keys), not the caller's.
    let source = r#"
      const loose = Function('return function(){ return this === globalThis ? "global" : typeof this; }')();
      const definer = Function('o', 'k', 'Object.defineProperty(o, k, { value: k.length, enumerable: true }); o[k + "x"] = "v"; return Object.keys(o).join("+");');
      function run(i) {
        const bound = loose.bind(null);
        return [bound(), loose.call(null), loose.call(i), definer.call(null, {}, 'key' + i)].join(",");
      }
      const out = [];
      for (let i = 0; i < 24; i++) out.push(run(i % 2));
      print(out.join("|"));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-cross-program-forwarded.js").unwrap())
        .unwrap();
    let expected = (0..24)
        .map(|i| format!("global,global,object,key{0}+key{0}x", i % 2))
        .collect::<Vec<_>>()
        .join("|");
    assert_eq!(output.borrow().as_slice(), [expected]);
}

/// The `source` text of `set_function_name_runs_the_staged_naming_row_from_the_site_it_recorded`.
const SET_FUNCTION_NAME_RUNS_THE_STAGED_NAMING_ROW_FROM_THE_SITE_IT_RECORDED_SOURCE: &str = r#"
     (function () {
      let out = [];
      for (let i = 0; i < 40; i++) {
        let f = function () {};
        let c = i % 8 === 0 ? class { static name() { return 1; } } : class {};
        out.push(f.name, typeof c.name);
      }
      let g = (() => 1);
      globalThis.answer = out.join() + '|' + g.name + '|' + Object.getOwnPropertyDescriptor(g, 'name').writable;
     })();
    "#;

#[test]
fn set_function_name_runs_the_staged_naming_row_from_the_site_it_recorded() {
    // The first closure a site names records the edge (its shape before and after, the name
    // slot); the later ones run `staged::naming`'s row, and a function that no longer holds the
    // empty name (a class with a static `name`) takes the general path and keeps its own.
    let source = SET_FUNCTION_NAME_RUNS_THE_STAGED_NAMING_ROW_FROM_THE_SITE_IT_RECORDED_SOURCE;
    let answers = run_in_both_modes(source, "function-name-row.js", |vm| {
        let global = vm.realm.globals;
        let atom = vm.intern_atom("answer");
        vm.own_property(global, atom)
            .and_then(|value| vm.heap.string(value).map(|text| text.to_string()))
    });
    assert!(
        answers[0]
            .as_deref()
            .is_some_and(|text| text.starts_with("f,function,f,string,f,string"))
    );
    assert!(
        answers[0]
            .as_deref()
            .is_some_and(|text| text.ends_with("|g|false"))
    );
    assert_eq!(answers[0], answers[1]);
}

#[test]
fn non_callable_call_sites_derive_from_source_at_the_first_error() {
    let source = "const o = { a: { b: 1 } };\n\
        function call() { try { o.a.b(); } catch (error) { print(error.message); } }\n\
        call(); call();\n\
        try { new o.a(); } catch (error) { print(error.message); }";
    let program = Engine::specialize(source, "call-sites.js").unwrap();
    assert!(
        program.source.as_ref().unwrap().call_sites.get().is_none(),
        "compilation parses no call sites"
    );
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&program).unwrap();
    assert_eq!(
        *output.borrow(),
        [
            "o.a.b is not a function",
            "o.a.b is not a function",
            "o.a is not a constructor",
        ]
    );
}
