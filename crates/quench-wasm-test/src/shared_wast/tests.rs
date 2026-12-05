//! Lifecycle and result-protocol tests of the shared Wasm store.

#[test]
fn gc_result_protocol_uses_live_kind_and_recurses_through_either() {
    let report = crate::run_wast(
        "gc-result-protocol.wast",
        r#"
(module
  (type $s (struct))
  (type $a (array i32))
  (func (export "a") (result anyref) i32.const 0 array.new_default $a)
  (func (export "s") (result anyref) struct.new $s)
  (func (export "n") (result anyref) ref.null any)
  (func (export "i") (result anyref) i32.const 1 ref.i31))
(assert_return (invoke "s") (ref.struct))
(assert_return (invoke "s") (ref.eq))
(assert_return (invoke "s") (ref.any))
(assert_return (invoke "s") (either (ref.i31) (ref.struct)))
(assert_return (invoke "s") (ref.array))
(assert_return (invoke "s") (ref.i31))
(assert_return (invoke "s") (ref.null any))
(assert_return (invoke "n") (ref.struct))
(assert_return (invoke "i") (ref.struct))
(assert_return (invoke "a") (ref.struct))
(assert_return (invoke "a") (ref.i31))
(assert_return (invoke "a") (ref.array))
(assert_return (invoke "a") (either (ref.struct) (ref.array)))
"#,
    );
    assert_eq!(report.results.len(), 14);
    for (result, expected) in report.results.iter().zip([
        true, true, true, true, true, false, false, false, false, false, false, false, true, true,
    ]) {
        assert_eq!(result.passed, expected, "{result:?}");
    }
}

#[test]
fn failed_module_replacement_is_not_a_fallback_to_previous_instance() {
    let report = crate::run_wast(
        "lifecycle-control.wast",
        r#"
(module (func (export "f") (result i32) i32.const 17))
(module $failed (import "missing" "f" (func)) (func (export "f") (result i32) i32.const 17))
(assert_return (invoke "f") (i32.const 17))
(register "failed-alias" $failed)
(assert_return (invoke $failed "f") (i32.const 17))
"#,
    );
    assert_eq!(report.results.len(), 5);
    assert!(report.results[0].passed);
    assert!(
        report.results[1]
            .got
            .contains("unknown import module: missing")
    );
    for result in &report.results[1..] {
        assert!(
            !result.passed,
            "failed replacement reused a previous instance: {result:?}"
        );
    }
}
