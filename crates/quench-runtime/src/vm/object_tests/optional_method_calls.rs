//! Object model tests: optional method calls.

use super::*;

#[test]
fn optional_method_call_field_cache_observes_callable_replacement() {
    let source = r#"
      var receiver = { method: function() { return 1; } };
      function callMethod(value) { return value.method?.(); }
      print(callMethod(receiver));
      receiver.method = function() { return 2; };
      print(callMethod(receiver));
    "#;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "optional-method-cache-write.js").unwrap();
        program.compile_released();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["1", "2"], "{mode}");

        if vm.specialized {
            let method = vm.intern_atom("method");
            assert!(
                field_cache_entries(&vm, &program, method)
                    .iter()
                    .any(|entry| entry.receiver != NO_FIELD_RECEIVER),
                "optional method lookup should populate its field cache"
            );
        }
    }
}

/// The specialized-VM checks of `optional_method_cache_observes_callable_replacement_without_shape_change`.
fn assert_method_cache_populated(vm: &mut Vm) {
    let method = vm.intern_atom("method");
    assert!(
        method_cache_entries(vm).any(|entry| entry.atom == method && entry.target.is_some()),
        "specialized method site should populate its method cache"
    );
    #[cfg(feature = "profile-aggregate")]
    assert!(
        vm.profile.method_cache_hits > 0,
        "specialized method site should take its method-cache hit path"
    );
}

#[test]
fn optional_method_cache_observes_callable_replacement_without_shape_change() {
    let source = r#"
      var receiver = { value: 1, method: function() { return this.value; } };
      function callMethod(value) { return value?.method?.(); }
      print(callMethod(receiver));
      print(callMethod(receiver));
      receiver.method = function() { return this.value + 1; };
      print(callMethod(receiver));
    "#;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = method_cache_program(
            compile(source, "optional-method-cache-callable-replacement.js").unwrap(),
        );
        program.compile_released();
        assert!(
            !program.method_sites.is_empty(),
            "test must exercise CallMethod"
        );
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["1", "1", "2"], "{mode}");

        if vm.specialized {
            assert_method_cache_populated(&mut vm);
        }
    }
}

#[test]
fn optional_method_cache_invalidates_when_inherited_callable_changes() {
    let source = r#"
      var prototype = { method: function() { return this.value; } };
      var receiver = Object.create(prototype);
      receiver.value = 1;
      function callMethod(value) { return value?.method?.(); }
      print(callMethod(receiver));
      print(callMethod(receiver));
      prototype.method = function() { return this.value + 1; };
      print(callMethod(receiver));
    "#;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = method_cache_program(
            compile(source, "optional-method-cache-inherited-replacement.js").unwrap(),
        );
        program.compile_released();
        assert!(
            !program.method_sites.is_empty(),
            "test must exercise CallMethod"
        );
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["1", "1", "2"], "{mode}");
    }
}

const MEGAMORPHIC_RECEIVER_SOURCE: &str = r#"
      var method = function() { return this.value; };
      var first = { method: method, value: 1 };
      var second = { extra: 0, method: method, value: 2 };
      var third = { value: 3, method: method, extra: 0 };
      var fourth = { extra: 0, value: 4, method: method };
      function callMethod(value) { return value?.method?.(); }
      print(callMethod(first));
      print(callMethod(second));
      print(callMethod(third));
      print(callMethod(fourth));
      print(callMethod(first));
      print(callMethod(second));
      print(callMethod(third));
      print(callMethod(fourth));
      third.method = function() { return this.value + 10; };
      print(callMethod(third));
"#;

/// The specialized-VM checks of `optional_method_cache_executes_megamorphic_receiver_shapes`.
fn assert_megamorphic_refill(vm: &mut Vm) {
    assert!(
        vm.method.megamorphic.is_empty(),
        "mutation should clear the megamorphic method cache"
    );
    let third_atom = vm.intern_atom("third");
    let third = vm.own_property(vm.realm.globals, third_atom).unwrap();
    let third_shape = vm.object_data(third).unwrap().shape();
    let method_atom = vm.intern_atom("method");
    let target = vm
        .call_target(vm.own_property(third, method_atom).unwrap())
        .unwrap();
    assert!(
        vm.method.caches[0]
            .iter()
            .any(|entry| entry.shape == third_shape
                && entry.atom == method_atom
                && entry.target == Some(target)),
        "the replacement should refill the receiver's method cache"
    );
    #[cfg(feature = "profile-aggregate")]
    assert!(
        vm.profile.method_cache_tiers[2] > 0,
        "calls should hit the megamorphic method-cache tier"
    );
}

#[test]
fn optional_method_cache_executes_megamorphic_receiver_shapes() {
    let source = MEGAMORPHIC_RECEIVER_SOURCE;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program =
            method_cache_program(compile(source, "optional-method-cache-megamorphic.js").unwrap());
        assert_eq!(program.method_sites.len(), 1, "test needs one method site");
        program.compile_released();
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            ["1", "2", "3", "4", "1", "2", "3", "4", "13"],
            "{mode}"
        );

        if vm.specialized {
            assert_megamorphic_refill(&mut vm);
        }
    }
}
