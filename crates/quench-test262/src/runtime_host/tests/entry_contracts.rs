//! Entry contracts: destructuring and `this` semantics of the harnessed entry, the static
//! negatives that must match their phase, native qualification, and timer ordering.

use super::super::errors::compile_failure;
use super::super::*;
use super::ALL_MODES;
use quench_layers::engine::NativeJsProgramOps1 as _;

#[test]
fn strict_destructuring_checks_missing_bindings_after_getters_and_defaults() {
    let source = r#"
            const effects = [];
            (function() {
                'use strict';
                try {
                    0, { missingAssignment } = { get missingAssignment() { effects.push('get'); return 1; } };
                    throw Error('missing ReferenceError');
                } catch (error) { if (!(error instanceof ReferenceError)) throw error; }
                try {
                    ({ missingAssignment = (effects.push('default'), 2) } = {});
                    throw Error('missing ReferenceError');
                } catch (error) { if (!(error instanceof ReferenceError)) throw error; }
                try {
                    ({ missingAssignment } = { get missingAssignment() { effects.push('abrupt'); throw new RangeError('rhs'); } });
                    throw Error('missing getter error');
                } catch (error) { if (!(error instanceof RangeError)) throw error; }
            })();
            if (effects.join(',') !== 'get,default,abrupt') throw Error(effects.join(','));
        "#;
    for mode in ALL_MODES {
        Test262RuntimeHost::new(mode)
            .execute(source, "strict-destructuring.js")
            .unwrap();
    }
}

#[test]
fn native_regions_keep_exact_loop_and_exception_continuations() {
    let program = Engine::specialize_unspecialized(
        r#"
            function calculate(n = 8) {
                let sum = 0;
                for (let i = 0; i < n; i++) {
                    try { if (i === 3) throw i; sum += i; }
                    catch (error) { sum += 2 * error; }
                    finally { sum += 1; }
                }
                return sum;
            }
            if (calculate() !== 39) throw Error('wrong region continuation');
        "#,
        "region-continuations.js",
    )
    .unwrap();
    let target = quench_runtime::vm::native_code::NativeTarget::default();
    let module = quench_layers::engine::lower_native_js_module(&program, "regions", &target).unwrap();
    quench_layers::engine::emit_native_module("regions", module.functions, module.data, &target, None).unwrap();
    let native = quench_runtime::NativeJsProgram::compile_eager(program).unwrap();
    let mut runtime = Runtime::new(Test262RuntimeHost::new(ExecutionMode::NativeOnly));
    runtime.set_execution_mode(ExecutionMode::NativeOnly);
    runtime.execute_native(&native).unwrap();
    assert_eq!(runtime.native_execution_rejections(), 0);
}

#[test]
fn strict_call_assignment_is_a_syntax_error_not_a_backend_rejection() {
    let errors =
        Engine::specialize("'use strict'; f() = 1;", "strict-call-assignment.js").unwrap_err();
    assert!(
        compile_failure(&errors, CompilationSite::Entry).starts_with("quench runtime SyntaxError:")
    );
}

#[test]
fn compiler_negatives_require_matching_type_phase_and_compilation_site() {
    let mut host = Test262RuntimeHost::new(ExecutionMode::NativeOnly);
    let error = host
        .prepare_native_programs_typed(
            &[],
            "'use strict'; arguments=7;",
            "negative.js",
            SourceKind::Script,
        )
        .err()
        .expect("strict assignment compiled");
    let mut metadata = crate::TestMetadata {
        negative_phase: Some("parse".into()),
        negative_type: Some("SyntaxError".into()),
        ..Default::default()
    };
    assert!(error.expected_syntax_negative(&metadata));
    metadata.negative_phase = Some("runtime".into());
    assert!(!error.expected_syntax_negative(&metadata));
    metadata.negative_phase = Some("parse".into());
    metadata.negative_type = Some("TypeError".into());
    assert!(!error.expected_syntax_negative(&metadata));
    metadata.negative_type = Some("SyntaxError".into());
    let harness = host
        .prepare_native_programs_typed(
            &["let invalid = ;"],
            "'use strict'; arguments=7;",
            "negative.js",
            SourceKind::Script,
        )
        .err()
        .expect("invalid harness compiled");
    assert!(!harness.expected_syntax_negative(&metadata));
    assert!(
        !NativePreparationError::Other("SyntaxError: fabricated backend text".into())
            .expected_syntax_negative(&metadata)
    );
}

#[test]
fn strict_test_does_not_make_harness_functions_strict() {
    for mode in ALL_MODES {
        let mut host = Test262RuntimeHost::new(mode);
        host.execute_harnessed_script(
            &["const harnessNumber = 7; function harnessThis() { return this; }"],
            "if (harnessNumber !== 7) throw Error('missing lexical'); if (harnessThis() !== globalThis) throw Error('strict harness'); if ((function() { return this; })() !== undefined) throw Error('sloppy test');",
            true,
            "strict-entry.js",
        )
        .unwrap();
    }
}

#[test]
fn native_qualification_rejects_caught_missing_source_compilation() {
    let mut host = Test262RuntimeHost::new(ExecutionMode::NativeOnly);
    let result = host.execute("try { eval('1'); } catch (error) {} ", "caught-eval.js");
    assert!(
        result
            .unwrap_err()
            .starts_with("quench AOT capability rejection:")
    );
    assert_eq!(host.native_compilation.rejections, 1);
}

#[test]
fn async_timer_is_a_macrotask_and_then_reactions_stay_microtasks() {
    let mut host = Test262RuntimeHost {
        async_test: true,
        ..Default::default()
    };
    host.execute(
        r#"
              const order = [];
              const canceled = setTimeout(() => { throw new Error('canceled timer ran'); }, 0);
              clearTimeout(canceled);
              setTimeout(() => {
                order.push('timer');
                Promise.resolve().then(() => {
                  order.push('timer-reaction');
                  if (order.join(',') !== 'initial-reaction,timer,timer-reaction') {
                    throw new Error(order.join(','));
                  }
                  $DONE();
                });
              }, 0);
              Promise.resolve().then(() => order.push('initial-reaction'));
            "#,
        "test262-timer-order.js",
    )
    .unwrap();
}
