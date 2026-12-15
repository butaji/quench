//! Object model tests: prototype chains.

use super::*;

#[test]
fn custom_prototype_fallback_tracks_changes_and_rejects_cycles() {
    let source = r#"
      var first = { value: 1 };
      var second = { value: 2 };
      var receiver = Object.create(first);
      function readValue(value) { return value.value; }
      print(readValue(receiver));
      print(readValue(receiver));
      Object.setPrototypeOf(receiver, second);
      print(readValue(receiver));
      try { Object.setPrototypeOf(receiver, receiver); print("cycle-accepted"); }
      catch (error) { print("cycle-rejected"); }
      print(Object.getPrototypeOf(receiver) === second);
    "#;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "field-cache-prototype.js").unwrap();
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            ["1", "1", "2", "cycle-rejected", "true"],
            "{mode}"
        );
    }
}

#[test]
fn inherited_field_cache_reads_live_object_prototype_data() {
    let source = r#"
      Object.prototype.cacheValue = 1;
      function readValue(value) { return value.cacheValue; }
      var receiver = {};
      print(readValue(receiver));
      print(readValue(receiver));
      Object.prototype.cacheValue = 2;
      print(readValue(receiver));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "inherited-field-cache-live.js").unwrap();
    program.compile_released();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["1", "1", "2"]);
    let value = vm.intern_atom("cacheValue");
    assert!(
        field_cache_entries(&vm, &program, value)
            .iter()
            .any(|entry| entry.holder != NO_FIELD_HOLDER),
        "ordinary receivers should cache an immediate-prototype data property"
    );
}

/// The `source` text of `direct_object_field_cache_probes_nonordinary_prototype_holder`.
const DIRECT_OBJECT_FIELD_CACHE_PROBES_NONORDINARY_PROTOTYPE_HOLDER_SOURCE: &str = r#"
      function holder() {}
      holder.inherited = 41;
      var receiver = Object.create(holder);
      function readValue(value) { return value.inherited; }
      print(readValue(receiver));
      print(readValue(receiver));
      print(readValue(receiver));
    "#;

#[test]
fn direct_object_field_cache_probes_nonordinary_prototype_holder() {
    let source = DIRECT_OBJECT_FIELD_CACHE_PROBES_NONORDINARY_PROTOTYPE_HOLDER_SOURCE;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "direct-object-holder-cache.js").unwrap();
        program.compile_released();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["41", "41", "41"], "{mode}");

        if vm.specialized {
            let receiver_atom = vm.intern_atom("receiver");
            let holder_atom = vm.intern_atom("holder");
            let receiver = vm.own_property(vm.realm.globals, receiver_atom).unwrap();
            let holder = vm.own_property(vm.realm.globals, holder_atom).unwrap();
            assert!(vm.heap.object_record(receiver).is_some());
            assert!(vm.heap.object_record(holder).is_none());

            let inherited = vm.intern_atom("inherited");
            assert!(
                field_cache_entries(&vm, &program, inherited)
                    .iter()
                    .any(|entry| entry.holder != NO_FIELD_HOLDER)
            );
        }
    }
}

/// The `source` text of `direct_object_field_cache_probes_megamorphic_prototype_holders`.
const DIRECT_OBJECT_FIELD_CACHE_PROBES_MEGAMORPHIC_PROTOTYPE_HOLDERS_SOURCE: &str = r#"
      function firstHolder() {}
      firstHolder.inherited = 41;
      firstHolder.first = 1;
      function secondHolder() {}
      secondHolder.inherited = 42;
      secondHolder.second = 1;
      function thirdHolder() {}
      thirdHolder.inherited = 43;
      thirdHolder.third = 1;
      var first = Object.create(firstHolder);
      var second = Object.create(secondHolder);
      var third = Object.create(thirdHolder);
      function readValue(value) { return value.inherited; }
      print(readValue(first));
      print(readValue(second));
      print(readValue(third));
      print(readValue(second));
      print(readValue(third));
    "#;

#[test]
fn direct_object_field_cache_probes_megamorphic_prototype_holders() {
    let source = DIRECT_OBJECT_FIELD_CACHE_PROBES_MEGAMORPHIC_PROTOTYPE_HOLDERS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "direct-object-megamorphic-holder-cache.js").unwrap();
    program.compile_released();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["41", "42", "43", "42", "43"]);

    let first_atom = vm.intern_atom("first");
    let second_atom = vm.intern_atom("second");
    let third_atom = vm.intern_atom("third");
    for atom in [first_atom, second_atom, third_atom] {
        let value = vm.own_property(vm.realm.globals, atom).unwrap();
        assert!(vm.heap.object_record(value).is_some());
    }
    let inherited = vm.intern_atom("inherited");
    let mut holder_shapes = field_cache_entries(&vm, &program, inherited)
        .into_iter()
        .filter_map(|entry| (entry.holder != NO_FIELD_HOLDER).then_some(entry.holder))
        .collect::<Vec<_>>();
    holder_shapes.sort_unstable();
    holder_shapes.dedup();
    assert!(holder_shapes.len() >= 3, "{holder_shapes:?}");

}

#[test]
fn custom_prototype_fallback_reads_live_data_and_keeps_accessor_fallback() {
    let source = r#"
      var getterCalls = 0;
      var prototype = { value: 1 };
      var receiver = Object.create(prototype);
      function readValue(value) { return value.value; }
      print(readValue(receiver));
      print(readValue(receiver));
      prototype.value = 2;
      print(readValue(receiver));
      Object.defineProperty(prototype, "value", {
        get: function() { getterCalls += 1; return this === receiver ? getterCalls + 2 : -1; },
        configurable: true
      });
      print(readValue(receiver));
      print(readValue(receiver));
      print(getterCalls);
      var nextPrototype = { value: 8 };
      Object.setPrototypeOf(receiver, nextPrototype);
      print(readValue(receiver));
      receiver.value = 9;
      print(readValue(receiver));
    "#;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "inherited-field-cache.js").unwrap();
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            ["1", "1", "2", "3", "4", "2", "8", "9"],
            "{mode}"
        );
    }
}

/// The `source` text of `inherited_builtin_fields_cache_array_and_object_prototypes`.
const INHERITED_BUILTIN_FIELDS_CACHE_ARRAY_AND_OBJECT_PROTOTYPES_SOURCE: &str = r#"
      var array = [];
      var object = { own: 1 };
      function readPush(value) { return value.push; }
      function readHasOwn(value) { return value.hasOwnProperty; }
      var initialPush = Array.prototype.push;
      var initialHasOwn = Object.prototype.hasOwnProperty;
      print(readPush(array) === initialPush);
      print(readPush(array) === initialPush);
      print(readHasOwn(object) === initialHasOwn);
      print(readHasOwn(object) === initialHasOwn);
      Array.prototype.push = function(value) { this[0] = value; return 1; };
      Object.prototype.hasOwnProperty = function(key) { return this.own === key; };
      var replacementPush = Array.prototype.push;
      var replacementHasOwn = Object.prototype.hasOwnProperty;
      print(readPush(array) === replacementPush);
      print(readHasOwn(object) === replacementHasOwn);
      print(array.push(7));
      print(array[0]);
      print(object.hasOwnProperty(1));
    "#;

#[test]
fn inherited_builtin_fields_cache_array_and_object_prototypes() {
    let source = INHERITED_BUILTIN_FIELDS_CACHE_ARRAY_AND_OBJECT_PROTOTYPES_SOURCE;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "inherited-builtin-fields.js").unwrap();
        program.compile_released();
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            [
                "true", "true", "true", "true", "true", "true", "1", "7", "true"
            ],
            "{mode}"
        );
        if vm.specialized {
            for atom in [vm.intern_atom("push"), vm.intern_atom("hasOwnProperty")] {
                assert!(
                    field_cache_entries(&vm, &program, atom)
                        .iter()
                        .any(|entry| entry.holder != NO_FIELD_HOLDER),
                    "inherited builtin reads should cache their immediate prototype"
                );
            }
        }
    }
}

#[test]
fn assign_rechecks_the_chain_after_a_warm_copy() {
    let source = r#"
      var src = { assignKey: 7 }, seen = 0;
      function copy() { return Object.assign({}, src); }
      for (var i = 0; i < 64; ++i) copy();
      print(copy().assignKey);
      Object.defineProperty(Object.prototype, "assignKey", {
        configurable: true, set: function (x) { seen += x; }
      });
      var intercepted = copy();
      print(seen);
      print(intercepted.hasOwnProperty("assignKey"));
      delete Object.prototype.assignKey;
      src.assignKey = "again";
      print(copy().assignKey);
    "#;
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "assign-retire.js").unwrap();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["7", "7", "false", "again"]);
    }
}

#[test]
fn assign_shape_adoption_yields_to_prototype_setters_read_only_keys_and_proto() {
    // `Object.assign` copies with [[Set]]: the target adopts a source's shape only when no
    // prototype of the target has a source key as an accessor or a read-only data property.
    let cases = adoption_cases();
    for (setup, source_expr, expected) in cases {
        let program_source = format!("{setup}\nvar src = {source_expr}; var target = {{}};");
        let program = Engine::specialize(&program_source, "assign-shape-set.js").unwrap();
        let mut vm = Vm::new(TestHost::default());
        vm.execute(&program).unwrap();
        let globals = vm.realm.globals;
        let src_name = vm.intern_atom("src");
        let target_name = vm.intern_atom("target");
        let src = vm.own_property(globals, src_name).unwrap();
        let target = vm.own_property(globals, target_name).unwrap();
        assert_eq!(
            vm.adopt_source_shape_for_set(target, src),
            expected,
            "{source_expr} after {setup:?}"
        );
        if expected {
            let src_shape = vm.object_data(src).unwrap().shape();
            assert_eq!(vm.object_data(target).unwrap().shape(), src_shape);
        } else {
            assert!(
                vm.own_named_keys(target).is_empty(),
                "a refused adoption has no effect"
            );
        }
    }
}

fn adoption_cases() -> impl IntoIterator<Item = (&'static str, &'static str, bool)> {
    [
        ("", "{ a: 1, b: 2 }", true),
        (
            "Object.defineProperty(Object.prototype, 'a', { set(v) {}, configurable: true });",
            "{ a: 1, b: 2 }",
            false,
        ),
        (
            "Object.defineProperty(Object.prototype, 'b', { value: 0, writable: false, configurable: true });",
            "{ a: 1, b: 2 }",
            false,
        ),
        (
            "",
            "Object.defineProperty({}, '__proto__', { value: 1, writable: true, enumerable: true, configurable: true })",
            false,
        ),
    ]
}
