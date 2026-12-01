//! VM regressions: osr exit states.

use super::*;

/// The program source of `shared_osr_returns_inside_a_loop_resume_the_lane_at_the_return`.
const SHARED_OSR_RETURNS_INSIDE_A_LOOP_RESUME_THE_LANE_AT_THE_RETURN_SOURCE: &str = r#"
      function cmp(a, b) { var i = a.length; while (--i >= 0) { var r = a[i] - b[i]; if (r != 0) return r; } return 0; }
      var a = [], b = [];
      for (var i = 0; i < 200; i++) { a.push(i * 3 & 255); b.push(i * 3 & 255); }
      var s = 0;
      for (var k = 0; k < 3000; k++) {
        b[k % 200] = (k & 1) ? a[k % 200] + 1 : a[k % 200];
        s = (s + cmp(a, b) * (k % 7)) | 0;
        b[k % 200] = a[k % 200];
      }
      print(s);
    "#;

/// The index of the function named `name` in `program`.
fn function_index_named(program: &crate::bytecode::ResidualProgram, name: &str) -> usize {
    program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap()
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_returns_inside_a_loop_resume_the_lane_at_the_return() {
    // A loop that returns from inside its body runs natively and leaves at the `Return`,
    // which the lane runs with the state written back; leaving so never retires the loop.
    let source = SHARED_OSR_RETURNS_INSIDE_A_LOOP_RESUME_THE_LANE_AT_THE_RETURN_SOURCE;
    let program = Engine::specialize(source, "osr-loop-return.js").unwrap();
    let interpreted = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(interpreted.borrow().as_slice(), ["-4498"]);
    let function_id = function_index_named(&program, "cmp");
    for policy in crate::MemoryPolicy::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.programs.enable_js_jit_diagnostics();
        compiled.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["-4498"], "{policy:?}");
        if !super::super::compiled::loop_tier_compiles(policy) {
            continue;
        }
        let views = compiled
            .programs
            .views_in_lane(super::super::program_store::ProgramId::MAIN)
            .expect("main program lane views");
        let osr = views
            .get(function_id)
            .and_then(super::super::program_store::derived_lane_view)
            .expect("hot cmp lane view")
            .osr_diagnostics();
        // The lane path runs the loop natively once per call and completes at the Return;
        // the old lowering re-entered at each loop continuation.
        assert!(osr.native_region_runs > 0, "{policy:?}: {osr:?}");
        assert_eq!(osr.exits, 0, "{policy:?}: {osr:?}");
    }
}

/// The program source of `shared_osr_reports_pino_like_deferred_calls_per_site_with_gc_and_throw`.
const SHARED_OSR_REPORTS_PINO_LIKE_DEFERRED_CALLS_PER_SITE_WITH_GC_AND_THROW_SOURCE: &str = r#"
      const marker = {};
      let calls = 0;
      function effectA(value) {
        calls++;
        if (calls % 64 === 0) $262.gc();
        if (calls === 5050) throw marker;
        return value + 1;
      }
      function effectB(value) {
        calls++;
        if (calls % 64 === 0) $262.gc();
        if (calls === 5050) throw marker;
        return value + 1;
      }
      function run(effect) {
        let caught = false;
        let total = 0;
        try {
          let a = 0; while (a < 10) a = effect(a); total += a;
          let b = 0; while (b < 10) b = effect(b); total += b;
          let c = 0; while (c < 10) c = effect(c); total += c;
          let d = 0; while (d < 10) d = effect(d); total += d;
          let e = 0; while (e < 10) e = effect(e); total += e;
        } catch (error) {
          caught = error === marker;
        }
        return total + " " + calls + " " + caught;
      }
      let result = "";
      for (let repeat = 0; repeat < 101; repeat++) result = run(repeat & 1 ? effectA : effectB);
      print(result);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_reports_pino_like_deferred_calls_per_site_with_gc_and_throw() {
    crate::vm::tier_policy::force_admission();
    // Five distinct loops call a polymorphic callback. Each reaches the OSR threshold, but
    // no callback identity is stable enough to build an inlined native region. The callbacks
    // force collection repeatedly and throw one unique object at the final call.
    let source = SHARED_OSR_REPORTS_PINO_LIKE_DEFERRED_CALLS_PER_SITE_WITH_GC_AND_THROW_SOURCE;
    let program = Engine::specialize(source, "osr-deferred-callback-gc-throw.js").unwrap();
    let function_id = function_index_named(&program, "run");

    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()).with_test262())
        .execute(&program)
        .unwrap();

    let compiled_output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()).with_test262());
    compiled.set_memory_policy(crate::MemoryPolicy::Throughput);
    compiled.set_execution_mode(crate::ExecutionMode::Compiled);
    compiled.programs.enable_js_jit_diagnostics();
    compiled.execute(&program).unwrap();
    assert_eq!(
        compiled_output.borrow().as_slice(),
        interpreted_output.borrow().as_slice()
    );
    assert_eq!(compiled_output.borrow().as_slice(), ["40 5050 true"]);

    let osr = main_osr(&compiled, function_id);
    assert_eq!(
        osr.sites.len(),
        5,
        "all five source loops need distinct OSR PCs: {osr:?}"
    );
    assert_eq!(
        osr.admitted_sites, 5,
        "all five call-prefix regions are admitted: {osr:?}"
    );
    for site in &osr.sites {
        assert!(
            site.admitted && site.deferred_call,
            "dynamic callback should defer region compilation: {site:?}"
        );
        assert!(
            site.tier_threshold_reached
                && site.lane_backedge_count
                    >= u64::from(
                        crate::vm::tier_policy::TierRows::PROCESS
                            .table()
                            .loops
                            .warmup_taken
                    )
        );
        assert_eq!(site.analysis_rejection, None);
        let body = program.function_get(function_id).unwrap();
        let call_pcs = body
            .code
            .iter()
            .enumerate()
            .filter_map(|(pc, packed)| {
                (site.header_pc as usize <= pc
                    && pc <= site.backedge_pc as usize
                    && body.widened(*packed).op() == crate::bytecode::Op::Call)
                    .then_some(pc as u32)
            })
            .collect::<Vec<_>>();
        assert_eq!(
            call_pcs, site.call_boundary_pcs,
            "call boundary attribution: {site:?}"
        );
        assert_eq!(
            call_pcs.len(),
            1,
            "one deferred callback per loop: {site:?}"
        );
        assert!(
            site.compile_attempts > 0 && site.native_region_runs > 0 && site.exits == 0,
            "the loop runs natively and its callback is a step in place, not a leave: {site:?}"
        );
    }
    compiled.programs.record_js_jit_lane_entry(
        super::super::program_store::ProgramId::MAIN,
        function_id as u32,
    );
}

/// The program source of `shared_osr_exact_effect_exit_preserves_prefix_across_gc_and_throw`.
const SHARED_OSR_EXACT_EFFECT_EXIT_PRESERVES_PREFIX_ACROSS_GC_AND_THROW_SOURCE: &str = r#"
      const marker = {};
      let calls = 0;
      function effect(value) {
        calls++;
        $262.gc();
        if (value === 1040) throw marker;
        return value;
      }
      function run() {
        let total = 0;
        let caught = false;
        try {
          for (let index = 0; index < 1100; index++) {
            total += index;
            if (index === 1040) effect(index);
          }
        } catch (error) {
          caught = error === marker;
        }
        return total + " " + calls + " " + caught;
      }
      print(run());
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_exact_effect_exit_preserves_prefix_across_gc_and_throw() {
    // The hot loop has a long numeric prefix and one call site whose callee collects and
    // throws a unique object. An exact-PC exit must preserve the numeric prefix, run the
    // ordinary call once, and deliver that same thrown object to the surrounding catch.
    let source = SHARED_OSR_EXACT_EFFECT_EXIT_PRESERVES_PREFIX_ACROSS_GC_AND_THROW_SOURCE;
    let program = Engine::specialize(source, "osr-exact-effect-exit-gc-throw.js").unwrap();
    let function_id = function_index_named(&program, "run");

    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()).with_test262())
        .execute(&program)
        .unwrap();
    assert_eq!(interpreted_output.borrow().as_slice(), ["541320 1 true"]);

    let compiled_output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()).with_test262());
    compiled.set_memory_policy(crate::MemoryPolicy::Throughput);
    compiled.set_execution_mode(crate::ExecutionMode::Compiled);
    compiled.programs.enable_js_jit_diagnostics();
    compiled.execute(&program).unwrap();
    assert_eq!(
        compiled_output.borrow().as_slice(),
        interpreted_output.borrow().as_slice()
    );

    let views = compiled
        .programs
        .views_in_lane(super::super::program_store::ProgramId::MAIN)
        .unwrap();
    let view = views
        .get(function_id)
        .and_then(super::super::program_store::derived_lane_view)
        .expect("effectful loop lane view");
    let osr = view.osr_diagnostics();
    assert_eq!(
        osr.sites.len(),
        1,
        "one loop must have one OSR site: {osr:?}"
    );
    if crate::trace::Channel::JsJit.on() {
        assert!(
            osr.native_region_runs > 0 && osr.exits > 0,
            "the forced effect boundary must run and exit native code: {osr:?}"
        );
    }
}

/// The program source of `shared_osr_counts_loops_whose_bodies_branch_forward`.
const SHARED_OSR_COUNTS_LOOPS_WHOSE_BODIES_BRANCH_FORWARD_SOURCE: &str = r#"
function smear(d, d0, u, n, w, k) {
  var pos = 0, odd = 0;
  for (var i = 1; i <= n; i++) {
    var x = i - 0.37 * u[++pos];
    if (x < 0.5) x = 0.5; else if (x > w) x = w;
    var i0 = x | 0;
    if (u[pos] > 3) { odd++; d[pos] = d0[i0] * 0.5; } else d[pos] = d0[i0 + 1] - x;
    if (k > 0) continue;
    odd += 2;
  }
  return odd;
}
var n = 500, d = [], d0 = [], u = [];
for (var i = 0; i < n + 3; i++) { d.push(0); d0.push(i * 0.25); u.push((i * 7919) % 11 - 2.5); }
var t = 0;
for (var c = 0; c < 400; c++) t += smear(d, d0, u, n, n - 0.5, c % 3);
var s = 0;
for (var i = 0; i < d.length; i++) s += d[i];
print(t + " " + s.toFixed(6));
"#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_counts_loops_whose_bodies_branch_forward() {
    // The loop's body clamps a double and branches on an element, and `continue` skips its
    // tail on some iterations: `pos` and `i` still step by one on every path, so the proof
    // covers the indexed accesses through them, while `odd`, which the paths step apart,
    // stays guarded.
    let source = SHARED_OSR_COUNTS_LOOPS_WHOSE_BODIES_BRANCH_FORWARD_SOURCE;
    let program = Engine::specialize(source, "osr-branching-counted-loop.js").unwrap();
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    for policy in crate::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(crate::ExecutionMode::Compiled);
        compiled.execute(&program).unwrap();
        assert_eq!(
            compiled_output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
    }
}

const EFFECTFUL_CALLS_SOURCE: &str = r#"
          let calls = 0;
          let didThrow = false;
          const sentinel = {};
          function callback(index) {
            calls++;
            const allocated = { index, padding: [index, index + 1, index + 2] };
            if (index === 13 && !didThrow) {
              didThrow = true;
              throw sentinel;
            }
            return allocated.index;
          }
          function run(callback, scale) {
            let index = 0;
            let total = 0;
            while (index < 100) {
              total += index * scale;
              callback(index);
              index++;
            }
            return total;
          }
          let caught = 0;
          let total = 0;
          for (let invocation = 0; invocation < 50; invocation++) {
            try {
              total += run(callback, 1);
            } catch (error) {
              if (error === sentinel) caught++;
              else throw error;
            }
          }
          print(caught);
          print(calls);
          print(total);
        "#;

#[cfg(not(quench_profiled))]
fn effectful_calls_program() -> crate::ResidualProgram {
    Engine::compile(crate::ExecutionRequest::script(
        EFFECTFUL_CALLS_SOURCE,
        "osr-effectful-call-boundary.js",
    ))
    .unwrap();
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_exits_at_effectful_calls_with_live_state_written_back() {
    crate::vm::tier_policy::force_admission();
    let program = effectful_calls_program();
    let function_id = program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|name| &program.atoms[name as usize] == "run")
        })
        .expect("hot callback loop function");
    let call_pc = program
        .function_get(function_id)
        .expect("hot callback loop bytecode")
        .instructions()
        .enumerate()
        .find_map(|(pc, instruction)| {
            (instruction.op() == crate::bytecode::Op::Call).then_some(pc as u32)
        })
        .expect("loop contains an ordinary callback call");

    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(
        interpreted_output.borrow().as_slice(),
        ["1", "4914", "242550"]
    );

    let compiled_output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
    compiled.set_execution_mode(crate::ExecutionMode::Compiled);
    compiled.programs.enable_js_jit_diagnostics();
    compiled.execute(&program).unwrap();
    assert_eq!(
        compiled_output.borrow().as_slice(),
        interpreted_output.borrow().as_slice()
    );

    let diagnostics = main_osr(&compiled, function_id);
    assert!(
        diagnostics.compile_successes > 0,
        "call boundary did not admit a native prefix: {diagnostics:?}"
    );
    assert!(
        diagnostics.native_region_runs > 0,
        "native prefix never ran: {diagnostics:?}"
    );
    assert!(
        diagnostics.sites.iter().any(|site| {
            site.backedge_pc > site.header_pc
                && site.native_region_runs > 0
                && site.call_boundary_pcs.contains(&call_pc)
        }),
        "OSR diagnostics should report the native loop's call boundary at its exact PC: {diagnostics:?}"
    );
}
