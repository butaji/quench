//! Embedding API regressions: stack limits.

use super::*;

#[test]
fn regression_parser_exhaustion_is_catchable_across_dynamic_entry_points() {
    std::thread::Builder::new()
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(|| {
            assert_output_in_execution_modes(
                r#"
                    var intrinsicRangeError = RangeError;
                    RangeError = function() { throw 'replaced'; };
                    var parserStressDepth = 20000;
                    var source = '('.repeat(parserStressDepth) + '1' + ')'.repeat(parserStressDepth);
                    for (var mode = 0; mode < 3; mode++) {
                        try {
                            if (mode === 0) eval(source);
                            else if (mode === 1) (0, eval)(source);
                            else Function('return ' + source);
                            print('missing error');
                        } catch (error) {
                            print(error instanceof intrinsicRangeError);
                            print(error.message);
                        }
                        print(eval('1 + 2'));
                    }
                    "#,
                &["true", quench_runtime::stack::STACK_EXHAUSTED_MESSAGE, "3",
                  "true", quench_runtime::stack::STACK_EXHAUSTED_MESSAGE, "3",
                  "true", quench_runtime::stack::STACK_EXHAUSTED_MESSAGE, "3"],
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn regression_regexp_parser_exhaustion_preserves_syntax_error_and_recovers() {
    std::thread::Builder::new()
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(|| {
            assert_output_in_execution_modes(
                r#"
                    var intrinsicSyntaxError = SyntaxError;
                    var intrinsicRangeError = RangeError;
                    SyntaxError = function() { throw 'replaced'; };
                    RangeError = function() { throw 'replaced'; };
                    var regexpStressDepth = 20000;
                    var source = '['.repeat(regexpStressDepth) + 'a' + ']'.repeat(regexpStressDepth);
                    var receiver = /a/;
                    receiver.lastIndex = 7;
                    for (var mode = 0; mode < 4; mode++) {
                        try {
                            if (mode === 0) new RegExp(source, 'v');
                            else if (mode === 1) eval('/' + source + '/v');
                            else if (mode === 2) Function('return /' + source + '/v');
                            else receiver.compile(source, 'v');
                            print('missing error');
                        } catch (error) {
                            print(error instanceof (mode === 1 || mode === 2 ? intrinsicRangeError : intrinsicSyntaxError));
                            print(error.message.endsWith('Maximum call stack size exceeded'));
                        }
                        print(receiver.source);
                        print(receiver.lastIndex);
                        print(/a/.test('a'));
                    }
                    "#,
                &[
                    "true", "true", "a", "7", "true",
                    "true", "true", "a", "7", "true",
                    "true", "true", "a", "7", "true",
                    "true", "true", "a", "7", "true",
                ],
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn regression_dynamic_compiler_exhaustion_is_catchable_and_recovers() {
    std::thread::Builder::new()
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(|| {
            assert_output_in_execution_modes(
                r#"
                    var intrinsicRangeError = RangeError;
                    RangeError = function() { throw 'replaced'; };
                    var source = Array(20000).fill('1').join('+');
                    for (var mode = 0; mode < 3; mode++) {
                        try {
                            if (mode === 0) eval(source);
                            else if (mode === 1) (0, eval)(source);
                            else Function('return ' + source);
                            print('missing error');
                        } catch (error) {
                            print(error instanceof intrinsicRangeError);
                            print(error.message);
                        }
                        print(eval('1 + 2'));
                    }
                    "#,
                &[
                    "true",
                    quench_runtime::stack::STACK_EXHAUSTED_MESSAGE,
                    "3",
                    "true",
                    quench_runtime::stack::STACK_EXHAUSTED_MESSAGE,
                    "3",
                    "true",
                    quench_runtime::stack::STACK_EXHAUSTED_MESSAGE,
                    "3",
                ],
            );
        })
        .unwrap()
        .join()
        .unwrap();
}

#[test]
fn regression_runtime_owners_share_recursion_budget() {
    let program = Engine::specialize("print(42);", "reentry.js").unwrap();
    let mut runtimes = [
        Runtime::new(TestHost::default().with_test262()),
        Runtime::new(TestHost::default().with_test262()),
    ];
    let mut guards = Vec::new();
    while let Ok(guard) = quench_stack::StackGuard::enter() {
        guards.push(guard);
    }
    let errors = runtimes
        .iter_mut()
        .map(|runtime| runtime.execute(&program).unwrap_err())
        .collect::<Vec<_>>();
    drop(guards);
    for (runtime, error) in runtimes.iter_mut().zip(errors) {
        assert!(error.thrown_value().is_some());
        assert_eq!(
            runtime.format_error(&program, &error),
            format!("RangeError: {}", quench_stack::STACK_EXHAUSTED_MESSAGE)
        );
        runtime.execute(&program).unwrap();
    }
}

#[test]
fn regression_recursive_guest_transitions_throw_and_release_stack_budget() {
    std::thread::Builder::new()
        .name("recursion-regression".into())
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(|| {
            assert_output_in_execution_modes(
                r#"
                    function check(operation) {
                      try { operation(); print('returned'); }
                      catch (error) {
                        print(error instanceof RangeError);
                        print(error.message);
                      }
                      print((function () { return 42; })());
                    }
                    check(function () { function f() { f(); } f(); });
                    check(function () {
                      var object = { get value() { return this.value; } };
                      object.value;
                    });
                    check(function () {
                      var object = { set value(value) { this.value = value; } };
                      object.value = 1;
                    });
                    check(function () {
                      function C() { new C(); } new C();
                    });
                    check(function () {
                      var proxy = new Proxy({}, {
                        get: function (target, key, receiver) { return receiver[key]; }
                      });
                      proxy.value;
                    });
                    check(function () {
                      var object = { toString: function () { return String(this); } };
                      String(object);
                    });
                    // JSON.parse is iterative, as V8's: deep nesting is bounded by memory.
                    check(function () {
                      var nesting = 10000;
                      JSON.parse('['.repeat(nesting) + '0' + ']'.repeat(nesting));
                    });
                    "#,
                &[
                    "true",
                    "Maximum call stack size exceeded",
                    "42",
                    "true",
                    "Maximum call stack size exceeded",
                    "42",
                    "true",
                    "Maximum call stack size exceeded",
                    "42",
                    "true",
                    "Maximum call stack size exceeded",
                    "42",
                    "true",
                    "Maximum call stack size exceeded",
                    "42",
                    "true",
                    "Maximum call stack size exceeded",
                    "42",
                    "returned",
                    "42",
                ],
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
