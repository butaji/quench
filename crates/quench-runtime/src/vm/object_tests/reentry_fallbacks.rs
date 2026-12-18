//! Object model tests: reentry fallbacks.

use super::*;

#[test]
fn field_cache_fallback_preserves_accessor_reentry() {
    let source = r#"
      var count = 0;
      var receiver = {
        get value() { count += 1; return count; }
      };
      function readValue(value) { return value.value; }
      print(readValue(receiver));
      print(readValue(receiver));
      print(count);
    "#;
    assert_output_in_both_modes(
        source,
        "field-cache-accessor-reentry.js",
        released,
        &["1", "2", "2"],
        |vm, program| {
            assert_field_reads_generic(
                vm,
                program,
                "value",
                "accessor lookup must use the generic re-entrant path",
            );
        },
    );
}

#[test]
fn field_cache_fallback_preserves_proxy_get_trap_reentry() {
    let source = r#"
      var reads = 0;
      var target = { value: 9 };
      var proxy = new Proxy(target, {
        get: function(target, key, receiver) {
          if (key === "value") { reads += 1; return reads; }
          return Reflect.get(target, key, receiver);
        }
      });
      function readValue(value) { return value.value; }
      print(readValue(proxy));
      print(readValue(proxy));
      print(reads);
    "#;
    assert_output_in_both_modes(
        source,
        "field-cache-proxy-get.js",
        released,
        &["1", "2", "2"],
        |vm, program| {
            assert_field_reads_generic(
                vm,
                program,
                "value",
                "Proxy reads must retain the generic trap path",
            );
        },
    );
}

#[test]
fn inherited_field_cache_preserves_proxy_prototype_traps() {
    let source = r#"
      var reads = 0;
      var prototype = new Proxy({}, {
        get: function(target, key, receiver) {
          if (key === "value") { reads += 1; return reads; }
          return Reflect.get(target, key, receiver);
        }
      });
      var receiver = Object.create(prototype);
      function readValue(value) { return value.value; }
      print(readValue(receiver));
      print(readValue(receiver));
      print(reads);
    "#;
    assert_output_in_both_modes(
        source,
        "inherited-proxy-field-cache.js",
        released,
        &["1", "2", "2"],
        |vm, program| {
            assert_field_reads_generic(
                vm,
                program,
                "value",
                "Proxy prototype reads must retain the generic trap path",
            );
        },
    );
}

const PROXY_METHOD_READ_SOURCE: &str = r#"
      var reads = 0;
      var target = { method: function() { return this === proxy; } };
      var proxy = new Proxy(target, {
        get: function(target, key, receiver) {
          if (key === "method") reads += 1;
          return Reflect.get(target, key, receiver);
        }
      });
      function callMethod(value) { return value?.method?.(); }
      print(callMethod(proxy));
      print(reads);
      print(callMethod(proxy));
      print(reads);
"#;

/// The specialized-VM checks of `method_cache_fallback_preserves_proxy_get_trap_and_receiver`.
fn assert_proxy_method_reads_stay_generic(vm: &mut Vm) {
    let method = crate::vm::static_atoms::static_atom!("method");
    assert!(
        method_cache_entries(vm).into_iter().all(|entry| entry.atom != method),
        "Proxy method reads must retain the generic trap path"
    );
    assert!(
        vm.method
            .megamorphic
            .borrow()
            .iter()
            .all(|cache| cache.entries[..usize::from(cache.len)]
                .iter()
                .all(|entry| entry.atom != method)),
        "Proxy method reads must not enter a megamorphic cache"
    );
}

#[test]
fn method_cache_fallback_preserves_proxy_get_trap_and_receiver() {
    assert_output_in_both_modes(
        PROXY_METHOD_READ_SOURCE,
        "method-cache-proxy-get.js",
        method_call_program,
        &["true", "1", "true", "2"],
        |vm, _| assert_proxy_method_reads_stay_generic(vm),
    );
}

const ACCESSOR_METHOD_LOOKUP_SOURCE: &str = r#"
      var reads = 0;
      var receiver = {
        get method() {
          reads += 1;
          return function() { return this === receiver; };
        }
      };
      function callMethod(value) { return value?.method?.(); }
      print(callMethod(receiver));
      print(reads);
      print(callMethod(receiver));
      print(reads);
"#;

#[test]
fn optional_method_lookup_reenters_accessor_once_and_preserves_receiver() {
    assert_output_in_both_modes(
        ACCESSOR_METHOD_LOOKUP_SOURCE,
        "optional-method-accessor.js",
        method_call_program,
        &["true", "1", "true", "2"],
        |vm, program| {
            assert_field_reads_generic(
                vm,
                program,
                "method",
                "optional accessor lookup must retain the generic getter path",
            );
            let method = crate::vm::static_atoms::static_atom!("method");
            assert!(
                method_cache_entries(vm).into_iter().all(|entry| entry.atom != method),
                "optional accessor lookup must not enter the method cache"
            );
        },
    );
}
