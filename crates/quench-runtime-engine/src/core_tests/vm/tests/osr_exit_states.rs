//! VM regressions: osr exit states.

use super::*;
use crate::core_tests::vm::tests::function_named;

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

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_returns_inside_a_loop_resume_the_lane_at_the_return() {
    // A loop that returns from inside its body runs natively and leaves at the `Return`,
    // which the lane runs with the state written back; leaving so never retires the loop.
    let program = Engine::specialize(
        SHARED_OSR_RETURNS_INSIDE_A_LOOP_RESUME_THE_LANE_AT_THE_RETURN_SOURCE,
        "osr-loop-return.js",
    )
    .unwrap();
    let interpreted = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(interpreted.borrow().as_slice(), ["-4498"]);
    let function_id = function_named(&program, "cmp");
    for policy in quench_runtime::MemoryPolicy::ALL {
        assert_cmp_loop_runs_natively(&program, function_id, policy);
    }
}

#[cfg(not(quench_profiled))]
/// Runs `cmp` compiled under `policy`, asserting its output and that its loop runs natively
/// without leaving, wherever the policy compiles loops at all.
fn assert_cmp_loop_runs_natively(
    program: &quench_runtime::ResidualProgram,
    function_id: usize,
    policy: quench_runtime::MemoryPolicy,
) {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
    compiled.set_memory_policy(policy);
    compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    compiled.program_state.programs.enable_js_jit_diagnostics();
    compiled.execute(program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["-4498"], "{policy:?}");
    if !crate::compiled::loop_tier_compiles(policy) {
        return;
    }
    let osr = main_osr(&compiled, function_id);
    // The lane path runs the loop natively once per call and completes at the Return;
    // the old lowering re-entered at each loop continuation.
    assert!(osr.native_region_runs > 0, "{policy:?}: {osr:?}");
    assert_eq!(osr.exits, 0, "{policy:?}: {osr:?}");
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
    quench_runtime::vm::tier_policy::force_admission();
    // Five distinct loops call a polymorphic callback. Each reaches the OSR threshold, but
    // no callback identity is stable enough to build an inlined native region. The callbacks
    // force collection repeatedly and throw one unique object at the final call.
    let source = SHARED_OSR_REPORTS_PINO_LIKE_DEFERRED_CALLS_PER_SITE_WITH_GC_AND_THROW_SOURCE;
    let program = Engine::specialize(source, "osr-deferred-callback-gc-throw.js").unwrap();
    let function_id = function_named(&program, "run");

    let mut compiled = assert_throughput_matches_interpreter(&program, &["40 5050 true"]);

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
        assert_deferred_callback_site(site, &program, function_id);
    }
    compiled.program_state.programs.record_js_jit_lane_entry(
        quench_runtime::vm::program_store::ProgramId::MAIN,
        function_id as u32,
    );
}

#[cfg(not(quench_profiled))]
/// Runs `program` interpreted, then compiled under the throughput policy with the test262
/// host, asserts both print the same output as `expected`, and returns the compiled VM.
fn assert_throughput_matches_interpreter(
    program: &quench_runtime::ResidualProgram,
    expected: &[&str],
) -> Vm {
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()).with_test262())
        .execute(program)
        .unwrap();
    assert_eq!(interpreted_output.borrow().as_slice(), expected);

    let compiled_output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()).with_test262());
    compiled.set_memory_policy(quench_runtime::MemoryPolicy::Throughput);
    compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    compiled.program_state.programs.enable_js_jit_diagnostics();
    compiled.execute(program).unwrap();
    assert_eq!(
        compiled_output.borrow().as_slice(),
        interpreted_output.borrow().as_slice()
    );
    compiled
}

#[cfg(not(quench_profiled))]
/// Checks one source loop of the deferred-callback program: its callback is a single call
/// boundary that runs as a step in place, so the loop runs natively and never leaves.
fn assert_deferred_callback_site(
    site: &quench_runtime::vm::engine_types::OsrSiteDiagnostics,
    program: &quench_runtime::ResidualProgram,
    function_id: usize,
) {
    assert!(
        site.admitted && site.deferred_call,
        "dynamic callback should defer region compilation: {site:?}"
    );
    assert!(
        site.tier_threshold_reached
            && site.lane_backedge_count
                >= u64::from(
                    quench_runtime::vm::tier_policy::TierRows::PROCESS
                        .table()
                        .loops
                        .warmup_taken
                )
    );
    assert_eq!(site.analysis_rejection, None);
    let call_pcs = loop_call_pcs(site, program, function_id);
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

#[cfg(not(quench_profiled))]
/// The PCs of the `Call` instructions inside the loop of `site` in `function_id`'s bytecode.
fn loop_call_pcs(
    site: &quench_runtime::vm::engine_types::OsrSiteDiagnostics,
    program: &quench_runtime::ResidualProgram,
    function_id: usize,
) -> Vec<u32> {
    let body = program.function_get(function_id).unwrap();
    body.code
        .iter()
        .enumerate()
        .filter_map(|(pc, packed)| {
            (site.header_pc as usize <= pc
                && pc <= site.backedge_pc as usize
                && body.widened(*packed).op() == quench_runtime::bytecode::Op::Call)
                .then_some(pc as u32)
        })
        .collect()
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
    let function_id = function_named(&program, "run");

    let compiled = assert_throughput_matches_interpreter(&program, &["541320 1 true"]);

    let osr = main_osr(&compiled, function_id);
    assert_eq!(
        osr.sites.len(),
        1,
        "one loop must have one OSR site: {osr:?}"
    );
    if quench_runtime::trace::Channel::JsJit.on() {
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
    for policy in quench_runtime::MemoryPolicy::ALL {
        let compiled_output = Rc::new(RefCell::new(Vec::new()));
        let mut compiled = Vm::new(TestHost::writing_to(compiled_output.clone()));
        compiled.set_memory_policy(policy);
        compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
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
fn effectful_calls_program() -> quench_runtime::ResidualProgram {
    Engine::compile(quench_runtime::ExecutionRequest::script(
        EFFECTFUL_CALLS_SOURCE,
        "osr-effectful-call-boundary.js",
    ))
    .unwrap()
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_exits_at_effectful_calls_with_live_state_written_back() {
    quench_runtime::vm::tier_policy::force_admission();
    let program = effectful_calls_program();
    let function_id = function_named(&program, "run");
    let call_pc = ordinary_call_pc(&program, function_id);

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
    compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    compiled.program_state.programs.enable_js_jit_diagnostics();
    compiled.execute(&program).unwrap();
    assert_eq!(
        compiled_output.borrow().as_slice(),
        interpreted_output.borrow().as_slice()
    );

    let diagnostics = main_osr(&compiled, function_id);
    assert_callback_loop_ran_natively(&diagnostics, call_pc);
}

#[cfg(not(quench_profiled))]
/// The PC of the first ordinary `Call` in `function_id`'s bytecode.
fn ordinary_call_pc(program: &quench_runtime::ResidualProgram, function_id: usize) -> u32 {
    program
        .function_get(function_id)
        .expect("hot callback loop bytecode")
        .instructions()
        .enumerate()
        .find_map(|(pc, instruction)| {
            (instruction.op() == quench_runtime::bytecode::Op::Call).then_some(pc as u32)
        })
        .expect("loop contains an ordinary callback call")
}

#[cfg(not(quench_profiled))]
/// Checks that the callback loop admitted a native prefix that ran, and reports its call
/// boundary at `call_pc`.
fn assert_callback_loop_ran_natively(
    diagnostics: &quench_runtime::vm::engine_types::OsrDiagnostics,
    call_pc: u32,
) {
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
