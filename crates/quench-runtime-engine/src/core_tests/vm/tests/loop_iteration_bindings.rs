//! VM regressions: loop iteration bindings.

use super::*;

/// The program source of `loop_calls_to_numeric_closures_run_initialization_once`.
const LOOP_CALLS_TO_NUMERIC_CLOSURES_RUN_INITIALIZATION_ONCE_SOURCE: &str = r#"
        globalThis.effects=0;
        function pipe(){
            globalThis.effects++;
            function step(x){x=x|0;for(let k=0;k<1;k=(k+1)|0)x=(x^(x<<3))|0;return x;}
            const rounds=4000;let value=7;
            for(let i=0;i<rounds;i=(i+1)|0)value=step(value);
            globalThis.effects++;
            return value;
        }
        let result;
        for(let pass=0;pass<96;pass++)result=pipe(4000);
        globalThis.answer=result;
    "#;

#[test]
fn loop_calls_to_numeric_closures_run_initialization_once() {
    let source = LOOP_CALLS_TO_NUMERIC_CLOSURES_RUN_INITIALIZATION_ONCE_SOURCE;
    let program = Engine::specialize(source, "default-osr-calls.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        answers.push(run_in_mode_for_globals(&program, mode));
    }
    assert_eq!(answers[0], answers[1]);
    assert_eq!(
        answers[1].1,
        Value::integer(192),
        "initialization and post-loop effect each run once per call"
    );
}

/// A loop that calls a function writing the field its condition reads must see the write:
/// the region's entry value of the field does not stand past a call it continues after.
#[test]
fn loop_condition_reads_the_field_a_called_function_writes() {
    let source = r#"function advance(state) { state.count = (state.count - 1) | 0; }
        function run(state) { while (state.count > 0) advance(state); }
        const s = {count: 4000}; run(s); print(String(s.count));"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert_eq!(run.outcome.printed, ["0"]);
}

#[test]
fn typed_field_call_materializes_after_effects_once() {
    let source = r#"(function() {
        function advance(state, replacement) {
            state.count = (state.count - 1) | 0;
            if (state.count === 1500) state.control = replacement;
            state.control = (state.control >> 1) ^ ((state.control & 1) ? 0xD008 : 0);
        }
        function run(state, replacement) {
            while (state.count > 0) advance(state, replacement);
        }
        run({count: 4000, control: 7}, 7);
        const state = {count: 4000, control: 7};
        let calls = 0;
        const marker = {};
        try { run(state, {valueOf() { calls++; throw marker; }}); }
        catch (error) { if (error !== marker) throw error; }
        if (state.count !== 1500 || calls !== 1) throw 'replayed callee effects';
        print(state.count + ':' + calls);
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert_eq!(run.outcome.printed, ["1500:1"]);
}

#[test]
fn fresh_execution_does_not_reuse_a_capture_walk_from_the_previous_heap() {
    let program = Engine::specialize("", "capture-heap-lifetime.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.initialize(&program).unwrap();
    let (old_env, _) = vm.core.heap.alloc_environment(
        Value::NULL,
        1,
        vec![Value::number(42.0)].into(),
        quench_runtime::heap::EnvironmentScopeRef::of_program(0),
    );
    vm.walked_capture_slots(old_env, false, 0).unwrap();
    let epoch = vm.core.heap.collection_epoch();
    // Keep an old value view alive outside the discarded heap: an erroneous
    // cache hit returns 42 deterministically instead of dereferencing freed data.
    let old_slots = Box::new(quench_runtime::heap::EnvironmentSlots::from(vec![
        Value::number(42.0),
    ]));
    point_capture_walk_at(&mut vm, old_env, &old_slots);

    vm.initialize(&program).unwrap();
    let (new_env, _) = vm.core.heap.alloc_environment(
        Value::NULL,
        1,
        vec![Value::number(99.0)].into(),
        quench_runtime::heap::EnvironmentScopeRef::of_program(0),
    );
    assert_eq!(new_env, old_env, "the new heap reuses the locator");
    assert_eq!(
        vm.core.heap.collection_epoch(),
        epoch,
        "the collection counter also restarts"
    );
    let (slots, root) = vm.walked_capture_slots(new_env, false, 0).unwrap();
    assert!(root.is_none());
    // SAFETY: the returned view belongs to either the live environment or the
    // retained old_slots test value, and neither is mutated during this read.
    assert_eq!(unsafe { &*slots }.dense_plain(0), Some(Value::number(99.0)));
}

/// A closure made in a `for (let ...)` initializer keeps the initializer's binding: the first
/// iteration's copy, which runs once, separates it from the bindings the test and body write
/// (test262 language/statements/for/scope-body-lex-open.js), in a Script's root and in a function.
#[test]
fn a_for_let_initializer_closure_keeps_the_initializer_binding() {
    let body = r#"
      var probeBefore, probeTest, probeIncr, probeBody; var run = true;
      for (let x = 'outside', _ = probeBefore = function() { return x; };
           run && (x = 'inside', probeTest = function() { return x; });
           probeIncr = function() { return x; })
        probeBody = function() { return x; }, run = false;
      const got = [probeBefore(), probeTest(), probeBody(), probeIncr()].join();
      if (got !== 'outside,inside,inside,inside') throw new Error(got);
    "#;
    for source in [body.to_owned(), format!("(function () {{ {body} }})();")] {
        for specialized in [false, true] {
            let mut vm = Vm::new(TestHost::default());
            let program = if specialized {
                Engine::specialize(&source, "for-let-initializer.js")
            } else {
                Engine::compile(quench_runtime::ExecutionRequest {
                    source: &source,
                    name: "for-let-initializer.js",
                    kind: quench_runtime::SourceKind::Script,
                })
            }
            .unwrap();
            vm.execute(&program).unwrap();
        }
    }
}

#[test]
fn whole_read_per_iteration_copies_keep_their_owners_slots() {
    // Bindings enough that each iteration's copy of the script's root environment is sparse
    // (`SPARSE_CLONE_MIN_SLOTS`); the root holds projections, so its copies are traced whole,
    // and `eval` makes a closure read its chain whole.
    const BINDINGS: usize = quench_runtime::heap::SPARSE_CLONE_MIN_SLOTS + 8;
    let bindings = (0..BINDINGS)
        .map(|index| format!("let a{index}={{v:{index}}};"))
        .collect::<String>();
    let source = format!(
        r#"
      {bindings}
      const fs=[];
      for (let i=0;i<4;i++) {{ const own={{i}}; fs.push(() => a5.v + a60.v + own.i + i, () => eval('a5.v + a60.v + own.i + i')); }}
      $262.gc(); $262.gc();
      const got=JSON.stringify(fs.map(f=>f()));
      if (got!=='[65,65,67,67,69,69,71,71]') throw new Error(got);
    "#
    );
    for specialized in [false, true] {
        let mut vm = Vm::new(TestHost::default().with_test262());
        let program = if specialized {
            Engine::specialize(&source, "sparse-whole-read.js")
        } else {
            Engine::compile(quench_runtime::ExecutionRequest {
                source: &source,
                name: "sparse-whole-read.js",
                kind: quench_runtime::SourceKind::Script,
            })
        }
        .unwrap();
        vm.execute(&program).unwrap();
    }
}

#[test]
fn per_iteration_copies_of_a_wide_environment_keep_loop_and_shared_bindings_apart() {
    // A function past SPARSE_CLONE_MIN_SLOTS bindings copies its environment sparsely for each
    // iteration: loop bindings per iteration, every other binding shared (Node's output).
    let source = "function wide(){ var v0=0,v1=1,v2=2,v3=3,v4=4,v5=5,v6=6,v7=7,v8=8,v9=9,v10=10,v11=11,v12=12,v13=13,v14=14,v15=15,v16=16,v17=17,v18=18,v19=19,v20=20,v21=21,v22=22,v23=23,v24=24,v25=25,v26=26,v27=27,v28=28,v29=29,v30=30,v31=31,v32=32,v33=33,v34=34,v35=35,v36=36,v37=37,v38=38,v39=39,v40=40,v41=41,v42=42,v43=43,v44=44,v45=45,v46=46,v47=47,v48=48,v49=49,v50=50,v51=51,v52=52,v53=53,v54=54,v55=55,v56=56,v57=57,v58=58,v59=59,v60=60,v61=61,v62=62,v63=63,v64=64,v65=65,v66=66,v67=67,v68=68,v69=69; const fs=[];\n\
         for (let i=0;i<3;i++){ let j=i*10; for (let k=0;k<2;k++){ const m=k+j; fs.push(()=>[i,j,k,m,v0,v69].join('.')); if(k==1) v0++; } fs.push(()=>i+':'+j); j++; }\n\
         for (const x of ['a','b']) { let y=x+x; fs.push(()=>x+y+v5); } v69=-1; return fs.map(f=>f()).join(' '); }\n\
         var result = wide();";
    assert_eq!(
        global_text(source, "result"),
        "0.1.0.0.3.-1 0.1.1.1.3.-1 0:1 1.11.0.10.3.-1 1.11.1.11.3.-1 1:11 2.21.0.20.3.-1 2.21.1.21.3.-1 2:21 aaa5 bbb5"
    );
}

#[test]
fn loop_body_bindings_live_in_the_iteration_copy() {
    // A loop body block's bindings join the loop's per-iteration copy (no copy of their own):
    // closures still see one binding per iteration, even when the head binding is not captured,
    // through inner loops, `continue outer`, and before initialization (Node's output).
    let source = "function f(){ const fs=[];\n\
         for (let i=0;i<2;i++){ let w; fs.push(()=>w); w=i+100; }\n\
         for (let i=0;i<2;i++){ let w=i; let j=0; while(j<2){ let u=j*10+i; fs.push(()=>u+':'+w); j++; } }\n\
         outer: for (let i=0;i<2;i++){ let a=i; for (let j=0;j<3;j++){ let b=j; fs.push(()=>a+'.'+b); if(j==1) continue outer; } }\n\
         for (let i=0;i<3;i++){ fs.push(()=>{ try { return w } catch(e) { return 'tdz' } }); let w=i; if(i==1) break; }\n\
         for (const k of ['a','b']){ let w; fs.push(()=>k+w); w=k+k; }\n\
         return fs.map(f=>f()).join(' '); }\n\
         var result = f();";
    assert_eq!(
        global_text(source, "result"),
        "100 101 0:0 10:0 1:1 11:1 0.0 0.1 1.0 1.1 0 1 aaa bbb"
    );
}

#[test]
fn closures_that_die_with_their_iteration_share_the_loop_environment() {
    // A call-only closure declared in a loop's body that makes no closure needs no copy of the
    // environment per iteration (`IterationClosureFinder`); every other closure keeps its own.
    let source = r#"
      "use strict";
      const out = [];
      function t(name, v) { out.push(name + "=" + JSON.stringify(v)); }
      { const fs = []; for (let i = 0; i < 3; i++) { fs.push(() => i); } t("esc", fs.map(f => f())); }
      { let g; for (let i = 0; i < 3; i++) { g = () => i; } t("outer", g()); }
      { const fs = []; for (let i = 0; i < 3; i++) { const mk = () => () => i; fs.push(mk()); } t("nested", fs.map(f => f())); }
      { let s = 0; for (let i = 0; i < 5; i++) { const f = () => i * 2; s += f(); } t("local", s); }
      { let s = ""; for (const x of ["a", "b"]) { const f = () => x + x; s += f(); } t("forof", s); }
      { const fs = []; for (const x of [1, 2, 3]) { fs.push(() => x); } t("forofesc", fs.map(f => f())); }
      { const fs = []; for (let i = 0, h = () => i; i < 3; i++) { fs.push(h()); } t("head", fs); }
      const o = { v: 7, m() { let s = 0; for (let i = 0; i < 3; i++) { const f = () => this.v + i; s += f(); } return s; } };
      t("this", o.m());
      { const r = []; for (let i = 0; i < 6; i++) { const f = () => i; i++; r.push(f()); } t("mut", r); }
      function* gen() { for (let i = 0; i < 3; i++) { const f = () => i; yield f(); } }
      t("gen", [...gen()]);
      { const fs = []; for (let i = 0; i < 3; i++) { const f = () => i; fs.push(() => f()); } t("via", fs.map(g => g())); }
      { let s = 0; for (let i = 1; i < 4; i++) { const f = (n) => n <= 0 ? 0 : i + f(n - 1); s += f(2); } t("rec", s); }
      const got = out.join(" ");
      const want = 'esc=[0,1,2] outer=2 nested=[0,1,2] local=20 forof="aabb" forofesc=[1,2,3] head=[0,0,0] this=24 mut=[1,3,5] gen=[0,1,2] via=[0,1,2] rec=12';
      if (got !== want) throw new Error(got);
    "#;
    let program = Engine::specialize(source, "iteration-closures.js").unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.set_execution_mode(mode);
        vm.execute(&program)
            .unwrap_or_else(|error| panic!("{mode:?}: {error:?}"));
    }
}

#[test]
fn rotated_loop_updates_keep_their_tests_exits_and_values() {
    // A loop's update, back edge and integer test run as one record (`lane_inc_dec_loop`):
    // every relation and direction, a bound the body changes, `continue` and `break`,
    // counters other than integers (a double, a string bound, a BigInt), an int32 overflow
    // and loops that never enter keep the values and exits of the separate records.
    // Expected values are Node's (v22).
    let source = r#"
var out = [];
function up(n) { var s = 0; for (var i = 0; i < n; i++) s = (s + i) | 0; return s + ":" + i; }
function upLe(n) { var s = 0; for (var i = 0; i <= n; i++) s += i; return s + ":" + i; }
function down(n) { var s = 0; for (var i = n; i > 0; i--) s += i; return s + ":" + i; }
function downGe(n) { var s = 0; for (var i = n; i >= 0; i--) s += i; return s + ":" + i; }
function ne(n) { var c = 0; for (var i = 0; i != n; i++) c++; return c; }
function moving(n) { var c = 0; for (var i = 0; i < n; i++) { if (i % 3 == 0) n--; c++; } return c + ":" + n; }
function cont(n) { var s = 0; for (var i = 0; i < n; i++) { if (i & 1) continue; if (i > 50) break; s += i; } return s + ":" + i; }
function floats(n) { var s = 0; for (var i = 0.5; i < n; i++) s += i; return s + ":" + i; }
function mixed(n) { var s = 0; for (var i = 0; i < n; i++) s += i; return s + ":" + i; }
function nested(n) { var s = 0; for (var i = 0; i < n; i++) for (var j = 0; j < i; j++) s = (s + j * i) | 0; return s; }
function big(n) { var s = 0n; for (var i = 0n; i < n; i++) s += i; return s + ":" + i; }
function overflow() { var c = 0; for (var i = 2147483640; i < 2147483650; i++) c++; return c + ":" + i; }
for (var k = 0; k < 300; k++) { up(100); down(100); nested(20); cont(100); moving(60); }
out.push(up(1000), upLe(10), down(10), downGe(10), ne(17), moving(60), cont(100), floats(5), mixed(5.5), mixed("4"), nested(30), big(10n), overflow(), up(0), down(-1));
print(out.join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "rotated-loop-updates.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "499500:1000 55:11 55:0 55:-1 17 45:45 650:52 12.5:5.5 15:6 6:4 90335 45:10 10:2147483650 0:0 0:-1"
        ]
    );
}

#[test]
fn loop_clones_reset_bindings_of_scopes_out_of_reach() {
    let program = Engine::specialize(
        "function f() { var g; for (let i = 0; i < 2; i++) { for (let k = 0; k < 2; k++) { g = () => k; } g = () => i; } return g; }",
        "loop-clone-reset.js",
    )
    .unwrap();
    program.compile_released();
    let resets: Vec<Vec<u16>> = program
        .functions
        .iter()
        .flat_map(|function| {
            function
                .environment_clones
                .iter()
                .map(|plan| function.environment_clones.resets(plan).iter().collect())
        })
        .collect();
    // The outer loop's next iteration does not share the inner loop's `k`
    // with the clone that last owned it: it resets the slot.
    assert!(resets.iter().any(|reset| !reset.is_empty()));
}

#[test]
fn loop_iterations_release_their_environments_and_eval_programs() {
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize(
        "var kept = []; function run(n) { for (let i = 0; i < n; i++) { let m; eval('m = (() => { const x = ' + i + '; return () => x; })()'); for (let k = 0; k < 2; k++) {} kept.push(m()); } }",
        "loop-eval-reclaim.js",
    )
    .unwrap();
    vm.execute(&program).unwrap();
    let programs_before = vm.program_state.programs.live_count();
    let name = vm.intern_atom("run");
    let run = vm.own_property(vm.core.realm.globals, name).unwrap();
    vm.call_value(&program, run, Value::UNDEFINED, &[Value::number(4.0)])
        .unwrap();
    assert!(vm.program_state.programs.live_count() > programs_before);
    // A program survives the first reclamation pass after its insertion.
    vm.collect_now(&program);
    vm.collect_now(&program);
    assert_eq!(vm.program_state.programs.live_count(), programs_before);
    let name = vm.intern_atom("kept");
    let kept = vm.own_property(vm.core.realm.globals, name).unwrap();
    let joined = vm.to_string(&program, kept).unwrap();
    assert_eq!(&*joined, "0,1,2,3");
}

/// Points the capture walk cached for `old_env` at `old_slots`, a view the discarded heap owned.
fn point_capture_walk_at(
    vm: &mut Vm,
    old_env: Value,
    old_slots: &quench_runtime::heap::EnvironmentSlots,
) {
    vm.field_state
        .capture_walks
        .iter_mut()
        .find(|walk| walk.cache.env == old_env)
        .unwrap()
        .cache
        .slots = std::ptr::from_ref(old_slots);
}

/// Runs `program` in `mode` and returns the `answer` and `effects` globals it left.
fn run_in_mode_for_globals(
    program: &quench_runtime::ResidualProgram,
    mode: quench_runtime::ExecutionMode,
) -> (Value, Value) {
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(mode);
    #[cfg(not(quench_profiled))]
    vm.program_state.programs.enable_js_jit_diagnostics();
    vm.execute(program).unwrap();
    let global = vm.core.realm.globals;
    let answer = vm.intern_atom("answer");
    let effects = vm.intern_atom("effects");
    (
        vm.own_property(global, answer).unwrap(),
        vm.own_property(global, effects).unwrap(),
    )
}
