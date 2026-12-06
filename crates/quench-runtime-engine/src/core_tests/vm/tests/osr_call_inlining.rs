//! VM regressions: osr call inlining.

use super::*;

mod sources;
use crate::core_tests::vm::tests::function_named;
use sources::*;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_captured_and_parameter_callees_preserve_gc_throw_and_coercion_once() {
    quench_runtime::vm::tier_policy::force_admission();
    for scoped in [false, true] {
        check_captured_callees(scoped);
    }
}

#[cfg(not(quench_profiled))]
/// The captured-callee program: `run` makes `call` ten times per round, optionally in a scope.
fn captured_callees_source(call: &str, scoped: bool) -> String {
    let source = format!(
        r#"
            let calls = 0, coercions = 0, caught = 0, seconds = 0;
            const marker = {{ identity: 'original' }};
            const operand = {{ valueOf() {{ coercions++; return 7; }} }};
            let f = function first() {{ return step(); }};
            function step() {{
                calls++;
                if (calls % 64 === 0) $262.gc();
                if (calls === 1500) {{ f = second; $262.gc(); }}
                if (calls === 1999) throw marker;
                return +operand;
            }}
            function second() {{ seconds++; return step(); }}
            function run(g) {{ for (let i = 0; i < 10; i += 1) {call}; }}
            for (let n = 0; n < 200; n++) {{
                try {{ run(f); }} catch (error) {{
                    if (error !== marker) throw Error('throw identity');
                    caught++;
                }}
            }}
            const last = f();
            print(calls + ' ' + coercions + ' ' + caught + ' ' + last + ' ' + seconds);
        "#
    );
    if scoped {
        format!("(function scope() {{ {source} }})();")
    } else {
        source
    }
}

/// Checks captured and parameter callees once, for one scope mode.
#[cfg(not(quench_profiled))]
fn check_captured_callees(scoped: bool) {
    for captured in [false, true] {
        let call = if captured { "f()" } else { "g()" };
        let source = captured_callees_source(call, scoped);
        let program = Engine::specialize(&source, "osr-captured-call-entry.js").unwrap();
        let function = function_named(&program, "run");
        let interpreted = Rc::new(RefCell::new(Vec::new()));
        Vm::new(TestHost::writing_to(interpreted.clone()).with_test262())
            .execute(&program)
            .unwrap();
        assert_eq!(interpreted.borrow().as_slice(), ["2000 1999 1 7 500"]);
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
        vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        vm.program_state.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), interpreted.borrow().as_slice());
        let diagnostics = main_osr(&vm, function);
        assert!(
            diagnostics.compile_successes > 0
                && diagnostics.native_region_runs > 0
                && diagnostics
                    .sites
                    .iter()
                    .any(|site| !site.call_boundary_pcs.is_empty()),
            "scoped={scoped} captured={captured}: exact-PC call boundary must run natively: {diagnostics:?}"
        );
        assert_eq!(
            diagnostics.entry_guard_misses, 0,
            "scoped={scoped} captured={captured}: a boxed callee must not be guarded as a Number: {diagnostics:?}"
        );
    }
}

#[cfg(not(quench_profiled))]
/// The expected output of the plain captured callee program.
const CAPTURED_CALLEE_IDENTITY_OUTPUT: [&str; 9] = [
    "160000",
    "21474836470",
    "30",
    "10",
    "180",
    "33",
    "true",
    "1",
    "220",
];

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_inlines_plain_captured_callee_with_identity_guard() {
    for strict in [false, true] {
        let source = SHARED_OSR_INLINES_PLAIN_CAPTURED_CALLEE_WITH_IDENTITY_GUARD_SOURCE;
        let source = source.replace("'use strict';", if strict { "'use strict';" } else { "" });
        let program = Engine::specialize(&source, "captured-inline-identity.js").unwrap();
        let function = function_named(&program, "callShape");
        let expected = Rc::new(RefCell::new(Vec::new()));
        Vm::new(TestHost::writing_to(expected.clone()).with_test262())
            .execute(&program)
            .unwrap();
        assert_eq!(
            expected.borrow().as_slice(),
            CAPTURED_CALLEE_IDENTITY_OUTPUT
        );
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
        vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        vm.program_state.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        assert_eq!(*output.borrow(), *expected.borrow());
        let diagnostics = main_osr(&vm, function);
        assert!(
            diagnostics.native_region_runs > diagnostics.exits + 20,
            "captured callee must execute completed native bodies, not call-boundary exits: {diagnostics:?}"
        );
    }
}

#[cfg(not(quench_profiled))]
/// The call-result program: `run` reads the result of `call`, `rounds` rounds of calls to `make`.
fn call_result_source(call: &str, rounds: usize) -> String {
    format!(
        r#"
            let calls = 0, coercions = 0, caught = 0, checksum = 0;
            const marker = {{ identity: 'original' }};
            function make() {{
                calls++;
                if (calls % 64 === 0) $262.gc();
                if (calls === 1999) throw marker;
                const number = calls;
                return {{ valueOf() {{ coercions++; if (coercions % 64 === 0) $262.gc(); return number; }} }};
            }}
            function run(g) {{
                let total = 0;
                for (let i = 0; i < 10; i++) {{
                    total += 3;
                    {call}
                    total += +value;
                }}
                return total;
            }}
            for (let n = 0; n < {rounds}; n++) {{
                try {{ checksum += run(make); }} catch (error) {{
                    if (error !== marker) throw Error('throw identity');
                    caught++;
                }}
            }}
            print(calls + ' ' + coercions + ' ' + caught + ' ' + checksum);
        "#
    )
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_call_result_is_not_an_incoming_number() {
    quench_runtime::vm::tier_policy::force_admission();
    for bypass in [false, true] {
        let call = if bypass {
            "let value = 1; if (i < 5) value = g();"
        } else {
            "const value = g();"
        };
        let rounds = if bypass { 400 } else { 200 };
        let source = call_result_source(call, rounds);
        let program = Engine::specialize(&source, "osr-call-result-entry.js").unwrap();
        let function = function_named(&program, "run");
        let interpreted = Rc::new(RefCell::new(Vec::new()));
        Vm::new(TestHost::writing_to(interpreted.clone()).with_test262())
            .execute(&program)
            .unwrap();
        assert!(interpreted.borrow()[0].starts_with("1999 1998 1 "));
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
        vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        vm.program_state.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), interpreted.borrow().as_slice());
        let diagnostics = main_osr(&vm, function);
        // The call is a step the region makes in place, so its result enters the region's
        // registers without a leave.
        assert!(
            diagnostics.compile_successes > 0
                && diagnostics.native_region_runs > 0
                && diagnostics.exits == 0,
            "bypass={bypass}: {diagnostics:?}"
        );
        assert_eq!(
            diagnostics.entry_guard_misses, 0,
            "bypass={bypass}: {diagnostics:?}"
        );
    }
}

/// Runs `program` compiled under `policy` with JS JIT diagnostics on, returning the VM and its output.
#[cfg(not(quench_profiled))]
fn compiled_run_under_policy(
    program: &quench_runtime::ResidualProgram,
    policy: quench_runtime::MemoryPolicy,
) -> (Vm, Rc<RefCell<Vec<String>>>) {
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
    compiled.set_memory_policy(policy);
    compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    compiled.program_state.programs.enable_js_jit_diagnostics();
    compiled.execute(program).unwrap();
    (compiled, output)
}

/// Requires that the loop of `function_id` keeps native code under `policy` exactly when the
/// policy compiles loops, and returns its diagnostics.
#[cfg(not(quench_profiled))]
fn assert_inlining_loop_native_code(
    vm: &Vm,
    function_id: usize,
    policy: quench_runtime::MemoryPolicy,
) -> quench_runtime::vm::engine_types::OsrDiagnostics {
    let osr = main_osr(vm, function_id);
    let compiles = crate::compiled::loop_tier_compiles(policy);
    assert_eq!(
        osr.currently_compiled_sites,
        usize::from(compiles),
        "inlining loop native code under {policy:?}"
    );
    assert_eq!(
        osr.native_region_runs > 0,
        compiles,
        "inlining loop native runs under {policy:?}"
    );
    osr
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_inlines_method_calls_in_a_loop() {
    quench_runtime::vm::tier_policy::force_admission();
    // Each iteration calls `x.am` twice: the region runs am3 in place, its object
    // parameter bound to the caller register it was moved from.
    let source = SHARED_OSR_INLINES_METHOD_CALLS_IN_A_LOOP_SOURCE;
    let program = Engine::specialize(source, "osr-inline-calls.js").unwrap();
    let function_id = function_named(&program, "sq");
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    for policy in quench_runtime::MemoryPolicy::ALL {
        let (compiled, output) = compiled_run_under_policy(&program, policy);
        assert_eq!(
            output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
        assert_inlining_loop_native_code(&compiled, function_id, policy);
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_inlined_callee_leaves_through_its_activation() {
    quench_runtime::vm::tier_policy::force_admission();
    // An element the inlined callee reads leaves the subset partway through its loop: native
    // code leaves at the callee's instruction, whose activation the interpreter finishes.
    let source = SHARED_OSR_INLINED_CALLEE_LEAVES_THROUGH_ITS_ACTIVATION_SOURCE;
    let program = Engine::specialize(source, "osr-inline-exits.js").unwrap();
    let function_id = function_named(&program, "drive");
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    for policy in quench_runtime::MemoryPolicy::ALL {
        let (compiled, output) = compiled_run_under_policy(&program, policy);
        assert_eq!(
            output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
        let osr = assert_inlining_loop_native_code(&compiled, function_id, policy);
        if osr.native_region_runs > 0 {
            assert!(
                osr.exits > 0,
                "no exit left an inlined callee under {policy:?}"
            );
        }
    }
}

/// Requires that the `reduce` caller runs native code and that `am3` runs out of line rarely
/// under `policy`.
#[cfg(not(quench_profiled))]
fn assert_receiver_callee_runs_in_place(
    vm: &Vm,
    am3: usize,
    reduce: usize,
    policy: quench_runtime::MemoryPolicy,
) {
    let (callee, caller) = (main_osr(vm, am3), main_osr(vm, reduce));
    assert!(
        caller.native_region_runs > 0,
        "no native caller run under {policy:?}: {caller:?}"
    );
    // Out of line, am3's loop would run once per call, 2000 reductions of 30 calls; the
    // caller enters native code at its first backward jump, so a reduction's first
    // call still runs out of line.
    let calls = 2000 * 30;
    assert!(
        callee.native_region_runs * 40 < calls,
        "am3 ran out of line under {policy:?}: {callee:?} against {caller:?}"
    );
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_inlines_calls_on_a_receiver_a_field_read_gives() {
    quench_runtime::vm::tier_policy::force_admission();
    // `reduce` calls `this.m.am(…)` and reads `this.m.t`, a nested field: its loop runs am3
    // in place, the receiver the value of `this.m` at entry.
    // Wrapped in a function, as a CommonJS module is, so `DM` and `DV` are captures.
    let source = SHARED_OSR_INLINES_CALLS_ON_A_RECEIVER_A_FIELD_READ_GIVES_SOURCE;
    let program = Engine::specialize(source, "osr-inline-field-receiver.js").unwrap();
    let (am3, reduce) = (
        function_named(&program, "am3"),
        function_named(&program, "reduce"),
    );
    let interpreted_output = Rc::new(RefCell::new(Vec::new()));
    Vm::new(TestHost::writing_to(interpreted_output.clone()))
        .execute(&program)
        .unwrap();
    assert_eq!(interpreted_output.borrow().as_slice(), ["-1925714172"]);
    for policy in quench_runtime::MemoryPolicy::ALL {
        let (compiled, output) = compiled_run_under_policy(&program, policy);
        assert_eq!(
            output.borrow().as_slice(),
            interpreted_output.borrow().as_slice(),
            "{policy:?}"
        );
        if !crate::compiled::loop_tier_compiles(policy) {
            continue;
        }
        assert_receiver_callee_runs_in_place(&compiled, am3, reduce, policy);
    }
}
