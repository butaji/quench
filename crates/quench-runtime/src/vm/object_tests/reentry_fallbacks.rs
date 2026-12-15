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
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "field-cache-accessor-reentry.js").unwrap();
        program.compile_released();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["1", "2", "2"], "{mode}");

        if vm.specialized {
            let value = vm.intern_atom("value");
            assert!(
                field_cache_entries(&vm, &program, value)
                    .iter()
                    .all(|entry| entry.receiver == NO_FIELD_RECEIVER),
                "accessor lookup must use the generic re-entrant path"
            );
        }
    }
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
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "field-cache-proxy-get.js").unwrap();
        program.compile_released();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["1", "2", "2"], "{mode}");

        if vm.specialized {
            let value = vm.intern_atom("value");
            assert!(
                field_cache_entries(&vm, &program, value)
                    .iter()
                    .all(|entry| entry.receiver == NO_FIELD_RECEIVER),
                "Proxy reads must retain the generic trap path"
            );
        }
    }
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
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "inherited-proxy-field-cache.js").unwrap();
        program.compile_released();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["1", "2", "2"], "{mode}");
        if vm.specialized {
            let value = vm.intern_atom("value");
            assert!(
                field_cache_entries(&vm, &program, value)
                    .iter()
                    .all(|entry| entry.receiver == NO_FIELD_RECEIVER),
                "Proxy prototype reads must retain the generic trap path"
            );
        }
    }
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
    let method = vm.intern_atom("method");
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
    let source = PROXY_METHOD_READ_SOURCE;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = method_cache_program(compile(source, "method-cache-proxy-get.js").unwrap());
        program.compile_released();
        assert!(
            !program.method_sites.is_empty(),
            "test must exercise CallMethod"
        );
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            ["true", "1", "true", "2"],
            "{mode}"
        );

        if vm.specialized {
            assert_proxy_method_reads_stay_generic(&mut vm);
        }
    }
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
    let source = ACCESSOR_METHOD_LOOKUP_SOURCE;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = method_cache_program(compile(source, "optional-method-accessor.js").unwrap());
        program.compile_released();
        assert!(
            !program.method_sites.is_empty(),
            "test must exercise CallMethod"
        );
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            ["true", "1", "true", "2"],
            "{mode}"
        );

        if vm.specialized {
            let method = vm.intern_atom("method");
            assert!(
                field_cache_entries(&vm, &program, method)
                    .iter()
                    .all(|entry| entry.receiver == NO_FIELD_RECEIVER),
                "optional accessor lookup must retain the generic getter path"
            );
            assert!(
                method_cache_entries(&vm).into_iter().all(|entry| entry.atom != method),
                "optional accessor lookup must not enter the method cache"
            );
        }
    }
}
