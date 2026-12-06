//! VM regressions: iterator close roots.

use super::*;

#[test]
fn for_of_iterator_cleanup_survives_body_temporaries() {
    // Closing the outer generator while its loop body is suspended in `yield*` closes the
    // loop's iterator; the body's temporaries must not have reused the iterator's register.
    let program = Engine::specialize(
        "function inner(x) { return { *[Symbol.iterator]() { yield x; } }; }\n\
         var closed = 0;\n\
         var source = { [Symbol.iterator]() { var i = 0; return { next() { return { value: ++i, done: i > 3 }; }, return() { closed++; return {}; } }; } };\n\
         function flat(s) { return { *[Symbol.iterator]() { for (let d of source) { if (s) { yield d; } else { yield* inner(d); } } } }; }\n\
         function* take(data) { for (let d of data) { yield d; return; } }\n\
         var taken = [...take(flat(false))].join() + ':' + closed;",
        "for-of-cleanup.js",
    )
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let name = vm.intern_atom("taken");
    let taken = vm.own_property(vm.realm.globals, name).unwrap();
    assert_eq!(&*vm.to_string(&program, taken).unwrap(), "1:1");
}

#[test]
fn collection_iterators_follow_deletes_compaction_and_clear() {
    // Deletes leave holes and compaction renumbers registered iterators; a `forEach` walk
    // defers compaction and still visits entries added after a `clear`. Node agrees.
    let source = "var out = [];\n\
         var m = new Map(); for (var i = 0; i < 100; i++) m.set(i, i);\n\
         var it = m.keys(); for (var i = 0; i < 10; i++) it.next();\n\
         for (var i = 0; i < 90; i++) m.delete(i);\n\
         out.push(it.next().value, m.size, m.get(95), m.has(5));\n\
         var walked = []; var w = new Map(); for (var i = 0; i < 50; i++) w.set(i, i);\n\
         w.forEach(function (v, k) { walked.push(k);\n\
           if (k === 0) { for (var j = 1; j < 45; j++) w.delete(j); w.set('late', 1); }\n\
           if (k === 'late') { w.clear(); w.set('after', 2); } });\n\
         out.push(walked.join(' '), w.size);\n\
         var s = new Set([0, -0, NaN, NaN, 'k', 'k']); out.push(s.size, s.has(-0), s.has(NaN));\n\
         var result = out.join();";
    assert_eq!(
        global_text(source, "result"),
        "90,10,95,false,0 45 46 47 48 49 late after,1,3,true,true"
    );
}

#[test]
fn iterator_step_roots_receiver_through_result_accessors() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for cached in [false, true] {
            for wrapped in [false, true] {
                for phase in ["value", "done", "done-throw", "value-throw", "invalid"] {
                    let mut vm = Vm::new(TestHost::default().with_test262());
                    let source = format!(
                        r#"
                    function step() {{if ('{phase}'==='invalid') return 42; return {{
                            get done() {{$262.gc(); if ('{phase}'==='done-throw') throw {{kind:'done-throw'}}; return '{phase}'==='done';}},
                            get value() {{$262.gc(); if ('{phase}'==='value-throw') throw {{kind:'value-throw'}}; return {{tag:42}};}}
                        }};}}
                    function operand() {{var iterator={{next() {{$262.gc();return step();}}}};return {wrapped}?Iterator.from(iterator):iterator;}}
                "#
                    );
                    let program = compile(&source, "iterator-step-roots.js").unwrap();
                    vm.execute(&program).unwrap();
                    let atom = vm.intern_atom("operand");
                    let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                    let iterator = vm
                        .call_value(&program, factory, Value::UNDEFINED, &[])
                        .unwrap();
                    let handle = vm.heap.weak_handle(iterator).unwrap();
                    let roots = vm.heap.root_count_for_test();
                    let calls = vm.active_call_roots.len();
                    let result = if cached {
                        let iterator_root = vm.heap.root(iterator);
                        let atom = vm.intern_atom("next");
                        let method = vm.get_property(&program, iterator, atom).unwrap();
                        let method_root = vm.heap.root(method);
                        let result =
                            vm.rooted_iterator_step_value(&program, iterator_root, method_root);
                        vm.heap.release_root(method_root);
                        vm.heap.release_root(iterator_root);
                        result
                    } else {
                        vm.iterator_step_value(&program, iterator)
                    };
                    assert_eq!(vm.heap.root_count_for_test(), roots);
                    assert_eq!(vm.active_call_roots.len(), calls);
                    assert_eq!(
                        vm.heap.weak_value(handle),
                        Some(iterator),
                        "cached={cached} {phase}"
                    );
                    let value_handle = match result {
                        Ok(Some(value)) => {
                            assert_eq!(phase, "value");
                            let atom = vm.intern_atom("tag");
                            assert_eq!(
                                vm.own_property(value, atom).unwrap().as_number(),
                                Some(42.0)
                            );
                            Some(vm.heap.weak_handle(value).unwrap())
                        }
                        Ok(None) => {
                            assert_eq!(phase, "done");
                            None
                        }
                        Err(error) => {
                            if phase == "invalid" {
                                assert!(error.to_string().contains("not an object"));
                            } else {
                                assert!(phase.ends_with("throw"));
                                let atom = vm.intern_atom("kind");
                                let kind = vm
                                    .own_property(error.thrown_value().unwrap(), atom)
                                    .unwrap();
                                assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
                            }
                            None
                        }
                    };
                    vm.collect_now(&program);
                    for handle in std::iter::once(handle).chain(value_handle) {
                        assert!(vm.heap.weak_value(handle).is_none());
                    }
                }
            }
        }
    }
}

#[test]
fn iterator_close_retains_forwarded_wrappers_and_restores_scopes() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for wrapper in ["raw", "protocol", "async-from-sync"] {
            for phase in [
                "success",
                "getter",
                "call",
                "primitive",
                "method",
                "absent",
                "null",
            ] {
                let mut vm = Vm::new(TestHost::default().with_test262());
                let source = format!(
                    r#"
                    var log=[];function readLog() {{return log.join(',');}}
                    function close() {{log.push('call:'+this.tag);$262.gc();if ('{phase}'==='call') throw {{kind:'call'}};
                        return '{phase}'==='primitive'?42:{{tag:this.tag}};
                    }}
                    function source() {{return {{tag:42,next() {{return {{done:true}};}},get return() {{
                        log.push('get:'+this.tag);$262.gc();if ('{phase}'==='getter') throw {{kind:'getter'}};
                        return '{phase}'==='absent'?undefined:'{phase}'==='null'?null:'{phase}'==='method'?42:close;
                    }}}};}}
                "#
                );
                let program = compile(&source, "iterator-close-ownership.js").unwrap();
                vm.execute(&program).unwrap();
                let atom = vm.intern_atom("source");
                let factory = vm.own_property(vm.realm.globals, atom).unwrap();
                let source = vm
                    .call_value(&program, factory, Value::UNDEFINED, &[])
                    .unwrap();
                let iterator = match wrapper {
                    "raw" => source,
                    "protocol" => vm.iterator_from(&program, &[source]).unwrap(),
                    _ => vm
                        .heap
                        .alloc_iterator(quench_runtime::heap::IteratorRecord {
                            object: Vm::empty_object(vm.async_from_sync_iterator_proto),
                            source,
                            kind: super::super::IteratorKind::AsyncFromSync,
                            index: 0,
                            done: false,
                            ext: quench_runtime::heap::IteratorExt::default(),
                        }),
                };
                let handles = [source, iterator].map(|v| vm.heap.weak_handle(v).unwrap());
                let roots = vm.heap.root_count_for_test();
                let calls = vm.active_call_roots.len();
                let result = vm.iterator_close(&program, iterator);

                assert_eq!(
                    result.is_ok(),
                    matches!(phase, "success" | "absent" | "null")
                );
                assert_eq!(vm.heap.root_count_for_test(), roots);
                assert_eq!(vm.active_call_roots.len(), calls);
                for (handle, value) in handles.iter().zip([source, iterator]) {
                    assert_eq!(
                        vm.heap.weak_value(*handle),
                        Some(value),
                        "{wrapper} {phase}"
                    );
                }
                let log = vm.with_call_roots(
                    result
                        .iter()
                        .copied()
                        .chain(result.as_ref().err().and_then(|error| error.thrown_value())),
                    |vm| {
                        let atom = vm.intern_atom("readLog");
                        let reader = vm.own_property(vm.realm.globals, atom).unwrap();
                        let log = vm
                            .call_value(&program, reader, Value::UNDEFINED, &[])
                            .unwrap();
                        vm.to_string(&program, log).unwrap()
                    },
                );
                assert_eq!(
                    log,
                    if matches!(phase, "success" | "call" | "primitive") {
                        "get:42,call:42"
                    } else {
                        "get:42"
                    },
                    "{wrapper} {phase}"
                );
                let result_handle = match result {
                    Ok(result) if phase == "success" => {
                        let atom = vm.intern_atom("tag");
                        assert_eq!(
                            vm.own_property(result, atom).unwrap().as_number(),
                            Some(42.0)
                        );
                        Some(vm.heap.weak_handle(result).unwrap())
                    }
                    Ok(result) => {
                        assert!(result.is_undefined());
                        None
                    }
                    Err(error) if matches!(phase, "getter" | "call") => {
                        let atom = vm.intern_atom("kind");
                        let kind = vm
                            .own_property(error.thrown_value().unwrap(), atom)
                            .unwrap();
                        assert_eq!(vm.to_string(&program, kind).unwrap(), phase);
                        None
                    }
                    Err(error) => {
                        assert!(error.to_string().contains(if phase == "method" {
                            "not callable"
                        } else {
                            "not an object"
                        }));
                        None
                    }
                };
                vm.collect_now(&program);
                for handle in handles.into_iter().chain(result_handle) {
                    assert!(vm.heap.weak_value(handle).is_none());
                }
            }
        }
    }
}

/// The program source of `lane_in_place_steps_keep_iterator_closing_and_throws`.
const LANE_IN_PLACE_STEPS_KEEP_ITERATOR_CLOSING_AND_THROWS_SOURCE: &str = r#"
      const out = [];
      function userIter(n, log, opts = {}) {
        return { [Symbol.iterator]() { let i = 0; return { next() { if (opts.badResult && i === 1) return 5; if (opts.throwAt === i) throw new Error("next" + i); return { value: i, done: i++ >= n }; }, return() { log.push("ret"); return {}; } }; } };
      }
      function run(k) {
        const log = [];
        for (const v of [1, 2, 3]) { if (v === 2) break; log.push(v); }
        for (const v of userIter(3, log)) { if (v === 1) break; log.push("u" + v); }
        try { for (const v of userIter(3, log)) { if (v === 1) throw new Error("x"); } } catch (e) { log.push(e.message); }
        try { for (const v of userIter(3, log, { throwAt: 1 })) log.push("t" + v); } catch (e) { log.push(e.message); }
        try { for (const v of userIter(3, log, { badResult: true })) log.push("b" + v); } catch (e) { log.push(e.constructor.name); }
        const f = () => { for (const v of userIter(5, log)) { if (v === 2) return v; } };
        log.push(f());
        const [a, b, ...rest] = userIter(4, log); log.push(a, b, rest.join("+"));
        const [x] = userIter(4, log); log.push(x);
        log.push([...new Set([3, 1, 3])].join(), [..."héllo"].length, Array.from(new Map([[1, 2]])).join());
        function* gen() { try { yield 1; yield 2; } finally { log.push("fin"); } }
        for (const g of gen()) { log.push("g" + g); break; }
        try { for (const z of 5) {} } catch (e) { log.push(e.constructor.name); }
        class C { #p = k; static sum(list) { let s = 0; for (const c of list) s += #p in c ? c.#p : 0; return s; } }
        log.push(C.sum([new C(), {}, new C()]));
        out.push(log.join(","));
      }
      for (let k = 0; k < 3; k++) run(k);
      print(out.join("|"));
    "#;

#[test]
fn lane_in_place_steps_keep_iterator_closing_and_throws() {
    // Iterator steps run in place in a frame's lane run: break, return and throw close
    // iterators, next() throws and non-object results raise, destructuring and spread stay exact.
    let source = LANE_IN_PLACE_STEPS_KEEP_ITERATOR_CLOSING_AND_THROWS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-iterators.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "1,u0,ret,ret,x,t0,next1,b0,TypeError,ret,2,0,1,2+3,ret,0,3,1,5,1,2,g1,fin,TypeError,0|1,u0,ret,ret,x,t0,next1,b0,TypeError,ret,2,0,1,2+3,ret,0,3,1,5,1,2,g1,fin,TypeError,2|1,u0,ret,ret,x,t0,next1,b0,TypeError,ret,2,0,1,2+3,ret,0,3,1,5,1,2,g1,fin,TypeError,4"
        ]
    );
}

/// A program whose step exit runs the move its jump absorbs: the padded `exitCall` body.
fn lane_step_exit_source() -> String {
    let padding = (0..3000)
        .map(|index| format!("total = total + {index};\n"))
        .collect::<String>();
    let source = format!(
        r#"(function () {{
      function exitCall(source) {{
        var total = 0;
        {padding}
        var hasOwn = Object.prototype.hasOwnProperty;
        function makePredicate(name, known) {{ return typeof known; }}
        var copy = {{}};
        for (var key in source) {{
          if (hasOwn.call(source, key)) copy[key] = source[key];
        }}
        return makePredicate("x", copy);
      }}
      const source = {{}};
      for (let i = 0; i < 5000; i++) source["k" + i] = i;
      let result;
      for (let i = 0; i < 3; i++) result = exitCall(source);
      globalThis.answer = result;
    }})();"#
    );
    source
}

#[test]
fn lane_iterator_step_exits_run_the_move_their_jump_absorbs() {
    // Node oracle: "object". The body is long enough that the step's `done` test compiles as
    // a `JumpFalse` over the loop's exit `Jump`, which the lane fuses with the argument move at
    // its target (`JumpFusions::THROUGH`). A finished step must run that move, not jump past it.
    let source = lane_step_exit_source();
    let program = Engine::specialize(&source, "lane-step-exit.js").unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.set_execution_mode(mode);
        if let Err(error) = vm.execute(&program) {
            panic!("{mode:?}: {error:?}");
        }
        let atom = vm.intern_atom("answer");
        let answer = vm.own_property(vm.realm.globals, atom).unwrap();
        assert_eq!(
            vm.to_string(&program, answer).unwrap(),
            "object",
            "{mode:?}"
        );
    }
}
