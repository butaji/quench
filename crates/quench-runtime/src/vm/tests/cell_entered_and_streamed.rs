//! VM regressions: cell entered and streamed.

use super::*;

#[test]
#[cfg(not(quench_profiled))]
fn js_jit_compiles_straight_line_plain_local_temporaries() {
    let program = Engine::compile(crate::ExecutionRequest::script(
        r#"
          function scaled(value) {
            let temporary = value + 1;
            return temporary * 2;
          }
          for (let index = 0; index < 40; index++) {
            if (scaled(index) !== (index + 1) * 2) throw Error('local temporary result');
          }
          if (!Number.isNaN(scaled('x'))) throw Error('local temporary fallback');
          let coercions = 0;
          const boxed = { valueOf() { coercions++; return 5; } };
          if (scaled(boxed) !== 12 || coercions !== 1) throw Error('effectful fallback');
        "#,
        "js-jit-plain-local.js",
    ))
    .unwrap();
    let scaled = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .or_else(|| function.header().inferred_name)
                .is_some_and(|atom| &program.atoms[atom as usize] == "scaled")
        })
        .unwrap() as u32;
    assert!(
        super::super::js_compiled::compile(&program, scaled).is_some(),
        "the generic numeric lowering should accept a straight-line plain local"
    );

    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(crate::ExecutionMode::Compiled);
    vm.execute(&program).unwrap();
    assert!(matches!(
        vm.programs
            .js_tier(super::super::program_store::ProgramId::MAIN, scaled),
        Some(super::super::program_store::JsTierState::Compiled(_))
    ));
}

const PREPARED_NATIVE_CALLBACKS_SOURCE: &str = r#"// A native's loop of callback calls (array iteration, sort comparators, collection forEach)
// runs its callee as Node does: receivers, arguments, legacy reflection, re-entrancy, throws,
// collections, mutation of the array and of the callee's binding, non-lane callees.
var gc = typeof $262 !== "undefined" ? $262.gc : typeof globalThis.gc === "function" ? globalThis.gc : function () {};
var out = [];
function run() {
  // this, arguments and legacy f.arguments for sloppy, strict and arrow callbacks
  var a = [1, 2, 3];
  function sloppy(x) { out.push(typeof this, this === globalThis, arguments.length, sloppy.arguments[2] === a); }
  a.forEach(sloppy);
  function strict(x) { "use strict"; out.push(this === undefined, arguments.length); }
  a.forEach(strict);
  var receiver = { k: 9 };
  a.forEach(function (x) { out.push(this.k + x); }, receiver);
  a.forEach(function () { "use strict"; out.push(typeof this); }, 5);
  a.forEach(function () { out.push(typeof this); }, 5);
  a.forEach((x, i, arr) => out.push(x * 10 + i, arr === a));
  // re-entrancy: a callback that runs forEach again with the same and another callee
  var depth = 0;
  function nest(x) { if (depth < 2) { depth++; [x, x + 1].forEach(nest); depth--; } out.push("n" + depth + x); }
  [1, 2].forEach(nest);
  // a throw propagates and later calls do not run
  try { a.forEach(function (x) { out.push("t" + x); if (x === 2) throw new Error("stop" + x); }); }
  catch (e) { out.push(e.message); }
  // the array mutates under the loop: pushes are not visited, removals are skipped
  var m = [1, 2, 3, 4];
  m.forEach(function (x, i) { out.push("m" + x); if (i === 0) { m.push(99); m.pop(); m.pop(); } });
  var holes = [1, , 3]; holes.forEach(function (x, i) { out.push("h" + i); if (i === 0) holes[1] = 7; });
  // the callee's binding is redefined: the loop keeps the function it was given
  var g = function (x) { out.push("g" + x); g = function () { out.push("never"); }; };
  a.forEach(g);
  // collections in callbacks: values the native keeps after the call stay alive
  var objs = []; for (var i = 0; i < 50; i++) objs.push({ v: i });
  var kept = objs.filter(function (o, i) { o = null; objs[i] = null; if (i % 7 === 0) gc(); var junk = []; for (var j = 0; j < 100; j++) junk.push({ j: j }); return i % 5 === 0; });
  out.push(kept.map(function (o) { return o.v; }).join("."));
  out.push([5, 6, 7].map(function (x) { gc(); return { y: x }; }).map((o) => o.y).join("."));
  out.push([1, 2, 3].some((x) => x > 1), [1, 2, 3].every((x) => x > 1), [1, 2, 3].find((x) => x > 1), [1, 2, 3].findIndex((x) => x > 5), [1, 2, 3].findLast((x) => x < 3), [1, 2, 3].findLastIndex((x) => x < 3));
  // sort comparators: the same exactness
  var s = [5, 1, 4, 2, 3];
  out.push(s.slice().sort(function (x, y) { gc(); return x - y; }).join(""));
  try { s.slice().sort(function (x, y) { if (x === 4 || y === 4) throw new Error("cmp"); return x - y; }); } catch (e) { out.push(e.message); }
  out.push(s.slice().sort(function (x, y) { "use strict"; return this === undefined ? y - x : 0; }).join(""));
  out.push(s.slice().sort((x, y) => arguments.length + x - y).join(""));
  // a class constructor is not callable, a bound function and a proxy are
  try { a.forEach(class K {}); } catch (e) { out.push(e.constructor.name); }
  a.forEach(function (x) { out.push(this.k * x); }.bind({ k: 2 }));
  a.forEach(new Proxy(function (x) { out.push("p" + x); }, {}));
  // a generator and an async callback
  a.forEach(function* (x) { out.push("never"); });
  a.forEach(async function (x) { out.push("a" + x); await null; out.push("late" + x); });
  // deep recursion through a callback reaches a RangeError, which unwinds
  function down(n) { [n].forEach(function (k) { down(k + 1); }); }
  try { down(0); } catch (e) { out.push(e.constructor.name); }
  // a callback that redefines Array.prototype.forEach while it runs
  var original = Array.prototype.forEach;
  [1, 2].forEach(function (x) { Array.prototype.forEach = function () { out.push("replaced"); }; out.push("o" + x); });
  [1].forEach(function () {});
  Array.prototype.forEach = original;
  // reducers and collection walks
  out.push([1, 2, 3, 4].reduce(function (acc, x, i, arr) { return acc + x * i + arr.length + arguments.length; }, 0));
  out.push([1, 2, 3].reduceRight((acc, x) => acc + "" + x, "r"));
  var map = new Map([[1, "a"], [2, "b"]]);
  map.forEach(function (v, k, m) { out.push(k + v + (m === map) + (this === receiver)); if (k === 1) { map.delete(2); map.set(3, "c"); } }, receiver);
  var set = new Set([1, 2]);
  set.forEach(function (v, w) { out.push(v === w, typeof this); if (v === 1) set.add(5); gc(); });
  // many elements, so the loop's later calls run as its first did
  var sum = 0; var big = []; for (var i = 0; i < 3000; i++) big.push(i);
  big.forEach(function (x) { sum += x; if (x % 1000 === 0) gc(); });
  out.push(sum);
}
run();
run();
var result = out.join(",");
"#;

#[test]
fn prepared_native_callbacks_keep_call_semantics() {
    // A native's loop of callback calls (`Vm::with_prepared_callback`) proves the callee once:
    // receivers, `arguments`, legacy reflection, re-entrancy, throws, collections, mutation
    // of the array and of the callee's binding, and non-lane callees behave as Node's.
    let source = PREPARED_NATIVE_CALLBACKS_SOURCE;
    // A callback recursing through `forEach` reaches the guest stack limit, which the worker
    // stack the native stack guard budgets for holds.
    let run = move || {
        check_prepared_native_callbacks(source);
    };
    crate::test_host::on_worker_stack(run);
}

/// Runs `source` as a script, interpreted and specialized, and checks its result.
fn check_prepared_native_callbacks(source: &str) {
    for specialized in [false, true] {
        let mut vm = Vm::new(TestHost::default().with_test262());
        let program = if specialized {
            Engine::specialize(source, "prepared-callbacks.js")
        } else {
            Engine::compile(crate::ExecutionRequest {
                source,
                name: "prepared-callbacks.js",
                kind: crate::SourceKind::Script,
            })
        }
        .unwrap();
        vm.execute(&program).unwrap();
        let name = vm.intern_atom("result");
        let value = vm.own_property(vm.realm.globals, name).unwrap();
        assert_eq!(
            vm.to_string(&program, value).unwrap(),
            "object,true,3,true,object,true,3,true,object,true,3,true,true,3,true,3,true,3,10,11,12,number,number,number,object,object,object,10,true,21,true,32,true,n21,n22,n11,n22,n23,n12,n01,n22,n23,n12,n23,n24,n13,n02,t1,t2,stop2,m1,m2,m3,h0,h1,h2,g1,g2,g3,0.5.10.15.20.25.30.35.40.45,5.6.7,true,false,2,-1,2,1,12345,cmp,54321,12345,TypeError,2,4,6,p1,p2,p3,a1,a2,a3,RangeError,o1,o2,replaced,52,r321,1atruetrue,3ctruetrue,true,object,true,object,true,object,4498500,object,true,3,true,object,true,3,true,object,true,3,true,true,3,true,3,true,3,10,11,12,number,number,number,object,object,object,10,true,21,true,32,true,n21,n22,n11,n22,n23,n12,n01,n22,n23,n12,n23,n24,n13,n02,t1,t2,stop2,m1,m2,m3,h0,h1,h2,g1,g2,g3,0.5.10.15.20.25.30.35.40.45,5.6.7,true,false,2,-1,2,1,12345,cmp,54321,12345,TypeError,2,4,6,p1,p2,p3,a1,a2,a3,RangeError,o1,o2,replaced,52,r321,1atruetrue,3ctruetrue,true,object,true,object,true,object,4498500"
        );
    }
}

/// A hot callee's body is entered over and over, and a run binds the dispatch payload once:
/// entries of one lane run find its program, residual and interrupt standing, so the runs bound
/// are a small fraction of the entries.
#[test]
fn interpreter_calls_cross_into_bodies_with_one_payload_per_lane_run() {
    let source = r#"(function () {
      function step(a, b) { let s = 0; for (let i = 0; i < 4; i++) { s = (s + a * i + b) | 0; } return s; }
      let total = 0;
      for (let round = 0; round < 20000; round++) { total = (total + step(round & 7, round & 3)) & 1048575; }
      globalThis.answer = total;
    })();"#;
    let events = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED).events;
    // The caller's loop is compiled too and enters the callee's body by its entry, a nested
    // lane entry (`Vm::run_nested_lane_method`), so the callee's cell is not crossed here.
    let (entries, binds) = (events.count(Event::Entered), events.count(Event::RunBound));
    assert!(
        entries > 1000,
        "the hot callee runs as a body, entered {entries} times"
    );
    assert!(
        binds * 200 < entries,
        "{binds} payload binds for {entries} entries"
    );
}

/// Callees whose cell holds the stub (no body yet, a declined or a retired one) run in the
/// lane and agree with the interpreter, as do those that change from a body to the stub when
/// their shapes change under a caller that keeps calling.
#[test]
fn interpreter_calls_of_stub_callees_match_the_interpreter() {
    let source = r#"(function () {
      function cold(a) { return a + 1; }
      function hot(a) { let s = 0; for (let i = 0; i < 3; i++) { s = (s + a.x + i) | 0; } return s; }
      function thrower(a) { if (a.x === 7777) throw new Error("t"); return a.x; }
      const shapes = [{ x: 1 }, { y: 0, x: 2 }, { z: 0, y: 0, x: 3 }, { x: 4, w: 1 }];
      let total = 0, caught = 0;
      for (let round = 0; round < 6000; round++) {
        const o = shapes[(round >> 6) & 3];
        total = (total + hot(o) + cold(round & 15)) & 1048575;
        if (round % 1000 === 999) { o.x = 7777; try { thrower(o); } catch (e) { caught++; } o.x = round & 7; }
        else total = (total + thrower(o)) & 1048575;
      }
      globalThis.answer = total * 8 + caught;
    })();"#;
    assert_cell_crossings_match(source);
}

/// A body entered through its cell that leaves at its first instruction (its receiver's shape
/// or type no longer the one it proved) resumes in the activation the call would have pushed:
/// the interpreter runs the whole callee, including the throw of a `null` argument.
#[test]
fn cell_entered_bodies_leaving_at_their_first_instruction_match_the_interpreter() {
    assert_cell_crossings_match(
        r#"(function () {
      function first(o) { return o.x * 2 + 1; }
      const shapes = [{ x: 1 }, { y: 0, x: 2 }, { x: 3, z: 0 }, "text", { get x() { return 5; } }, null];
      let total = 0, caught = 0;
      for (let round = 0; round < 8000; round++) {
        const o = shapes[round < 6000 ? 0 : (round - 6000) % shapes.length];
        try { total = (total + first(o)) | 0; } catch (e) { caught++; }
      }
      globalThis.answer = total * 16 + caught;
    })();"#,
    );
}

/// A body that leaves in the middle (a loop whose later element is no number) resumes at the
/// record it names, in the registers the body wrote, with the loop's partial sum.
#[test]
fn cell_entered_bodies_leaving_in_the_middle_match_the_interpreter() {
    assert_cell_crossings_match(
        r#"(function () {
      function sum(a) { let s = 0; for (let i = 0; i < a.length; i++) { s = (s + a[i]) | 0; } return s; }
      const ints = [1, 2, 3, 4, 5, 6, 7, 8], mixed = [1, 2, 3, "4", 5, undefined, 7, 8.5];
      let total = 0;
      for (let round = 0; round < 6000; round++) {
        total = (total + sum(round < 5000 || round % 3 ? ints : mixed)) & 1048575;
      }
      globalThis.answer = total;
    })();"#,
    );
}

/// A body that leaves inside a call it inlined resumes in the callee's activation made on top
/// of the activation of the call the interpreter made into the body.
#[test]
fn cell_entered_bodies_leaving_inside_an_inlined_call_match_the_interpreter() {
    assert_cell_crossings_match(
        r#"(function () {
      function inner(o) { return o.v + 1; }
      function outer(o) { return inner(o) + inner(o) * 2; }
      const plain = { v: 3 }, other = { w: 0, v: 4 }, odd = { v: "5" };
      let total = 0;
      for (let round = 0; round < 8000; round++) {
        total = (total + outer(round < 6000 ? plain : round % 2 ? other : odd)) | 0;
      }
      globalThis.answer = total;
    })();"#,
    );
}

/// A body whose helper call needs an activation under it (a call it does not inline) takes the
/// activation the crossing deferred first, and the callee returns into it.
#[test]
fn cell_entered_bodies_calling_through_helpers_match_the_interpreter() {
    assert_cell_crossings_match(
        r#"(function () {
      const callees = [(a) => a + 1, (a) => a * 2, function (a) { return this === undefined ? a : a - 1; }];
      function dispatch(k, a) { let s = a; for (let i = 0; i < 3; i++) { s = (callees[(k + i) % 3](s)) | 0; } return s; }
      let total = 0;
      for (let round = 0; round < 6000; round++) { total = (total + dispatch(round % 7, round & 15)) & 1048575; }
      globalThis.answer = total;
    })();"#,
    );
}

/// A function body of straight-line statements past the streaming size compiles a run of
/// statements at a time (`compile::statement_stream`) and runs as the whole body would: calls,
/// member writes, positions in errors.
#[test]
fn streamed_root_function_runs_a_run_at_a_time_then_whole_when_called_again() {
    // `big`'s first call compiles and runs its body a run of statements at a time; its second
    // compiles it whole. Both read the script's lexical `k` and the caller's `this`-free scope.
    let mut source =
        String::from("let k = 3; var acc = 0; function add(x) { acc += x; }\nfunction big(p) {\n");
    for _ in 0..24_000 {
        source.push_str("add(p + k);\n");
    }
    source.push_str("}\nbig(1); var first = acc; big(2); print(first + ' ' + acc + ' ' + big.length + ' ' + big.name);\n");
    let program = Engine::specialize(&source, "streamed-runs.js").unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["96000 216000 1 big".to_string()]
    );
}

#[test]
fn straight_line_body_past_the_stream_size_runs_as_written() {
    let mut source = String::from(
        "var acc = []; var o = { a: 0, b: { c: 0 } }; function emit(x, y) { acc.push(x + (y === undefined ? 0 : y)); }\nfunction big(p) {\n",
    );
    let mut expected_sum = 0i64;
    let mut count = 0;
    for i in 0..24_000i64 {
        match i % 4 {
            0 => {
                source.push_str(&format!("emit({i}, p);\n"));
                expected_sum += i + 7;
                count += 1;
            }
            1 => source.push_str(&format!("o.a = o.a + {i} % 13;\n")),
            2 => source.push_str("o.b.c++;\n"),
            _ => {
                source.push_str(&format!("emit(Math.max({i}, 1), void 0);\n"));
                expected_sum += i;
                count += 1;
            }
        }
    }
    source.push_str("p.missing.deep;\n}\ntry { big(7); } catch (error) { print(error.name); }\nvar sum = 0; for (var v of acc) sum += v; print(acc.length + ' ' + sum + ' ' + o.b.c);\n");
    let program = Engine::specialize(&source, "straight-line.js").unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "TypeError".to_string(),
            format!("{count} {expected_sum} 6000")
        ]
    );
}
