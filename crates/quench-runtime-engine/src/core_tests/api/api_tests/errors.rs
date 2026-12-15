//! Embedding API regressions: errors.

use super::*;

const STACK_ERRORS_PRESERVE_REALM_INTRINSICS_THROUGH_COLLECTION_PROGRAM: &str = r#"
                    print($262.gc.name);
                    print($262.gc.length);
                    var retained = [{ answer: 42 }, /x/];
                    $262.gc();
                    print(retained[0].answer);
                    print(retained[1].test('x'));
                    var intrinsic = RangeError;
                    Object.defineProperty(globalThis, 'RangeError', {
                      get: function () { throw 'guest getter ran'; }, configurable: true
                    });
                    function f() { f(); }
                    try { f(); } catch (error) {
                      print(Object.getPrototypeOf(error) === intrinsic.prototype);
                      var descriptor = Object.getOwnPropertyDescriptor(error, 'message');
                      print(descriptor.value);
                      print(descriptor.writable && !descriptor.enumerable && descriptor.configurable);
                    }
                    var realm = $262.createRealm();
                    var foreignRangeError = realm.global.RangeError;
                    var foreign = realm.evalScript('(function f() { f(); })');
                    realm.evalScript('RangeError = undefined');
                    realm.gc();
                    try { foreign(); } catch (error) {
                      print(Object.getPrototypeOf(error) === foreignRangeError.prototype);
                      print(error.message);
                    }
                    "#;

#[test]
fn regression_stack_errors_preserve_realm_intrinsics_through_collection() {
    std::thread::Builder::new()
        .name("recursion-realm-regression".into())
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(|| {
            assert_output_in_execution_modes(
                STACK_ERRORS_PRESERVE_REALM_INTRINSICS_THROUGH_COLLECTION_PROGRAM,
                &[
                    "gc",
                    "0",
                    "42",
                    "true",
                    "true",
                    "Maximum call stack size exceeded",
                    "true",
                    "true",
                    "Maximum call stack size exceeded",
                ],
            );
        })
        .unwrap()
        .join()
        .unwrap();
}
