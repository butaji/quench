//! VM regressions: shape dictionary.

use super::*;

const DICTIONARY_SOURCE: &str = r#"
      var prototype = {
        answer: 42,
        getAnswer: function() { return this.answer; }
      };
      var inherited = {};
      var inheritor = Object.create(inherited);
      Object.setPrototypeOf(inherited, prototype);
      print(inherited.answer);
      print(inherited.getAnswer());
      var deleted = { answer: 5, other: 6 };
      delete deleted.answer;
      delete deleted.other;
      deleted.answer = 7;
      print(deleted.answer);
    "#;

#[test]
fn dictionary_shapes_fall_back_after_deletion_and_prototype_use() {
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(DICTIONARY_SOURCE, "dictionary-shapes.js").unwrap();
        vm.execute(&program).unwrap();

        assert_dictionary_shapes_uncached(&mut vm, mode);
        assert_dictionary_triggers(&mut vm, mode);
        vm.collect_now(&program);
        assert_dictionary_survives_collection(&mut vm, mode);
        assert_eq!(output.borrow().as_slice(), ["42", "42", "7"], "{mode}");
        #[cfg(feature = "profile-aggregate")]
        for trigger in [
            super::super::DictionaryTrigger::DeletionPattern,
            super::super::DictionaryTrigger::PrototypeUse,
        ] {
            assert!(vm.core.profile.dictionary_transitions[trigger.index()] > 0);
        }
    }
}

/// Dictionary-mode globals must not be entered into any monomorphic or megamorphic cache.
fn assert_dictionary_shapes_uncached(vm: &mut Vm, mode: &str) {
    let global = vm.core.realm.globals;
    for name in ["inherited", "deleted"] {
        let atom = vm.intern_atom(name);
        let object = vm
            .own_property(global, atom)
            .expect("global binding exists");
        let shape = vm.object_data(object).expect("object value").shape();
        assert!(
            vm.field_state
                .field_caches
                .iter()
                .all(|cache| cache.receiver != shape),
            "{mode}: dictionary shape entered a monomorphic field cache for {name}"
        );
        assert!(
            vm.field_state
                .megamorphic_fields
                .iter()
                .all(|cache| cache.get(shape, NO_FIELD_HOLDER).is_none()),
            "{mode}: dictionary shape entered a megamorphic field cache for {name}"
        );
        assert!(
            vm.field_state
                .method_caches
                .iter()
                .flatten()
                .all(|cache| cache.shape != shape),
            "{mode}: dictionary shape entered a monomorphic method cache for {name}"
        );
        assert!(
            vm.field_state.megamorphic_methods.iter().all(|cache| {
                cache.entries[..usize::from(cache.len)]
                    .iter()
                    .all(|entry| entry.shape != shape)
            }),
            "{mode}: dictionary shape entered a megamorphic method cache for {name}"
        );
    }
}

/// Each global went dictionary mode for the trigger that made it so.
fn assert_dictionary_triggers(vm: &mut Vm, mode: &str) {
    let global = vm.core.realm.globals;
    for (name, trigger) in [
        ("inherited", super::super::DictionaryTrigger::PrototypeUse),
        ("deleted", super::super::DictionaryTrigger::DeletionPattern),
    ] {
        let atom = vm.intern_atom(name);
        let object = vm
            .own_property(global, atom)
            .expect("global binding exists");
        let shape = vm.object_data(object).expect("object value").shape();
        assert!(vm.shape_is_dictionary(shape), "{mode}: {name}");
        assert_eq!(
            vm.shape_state.shapes[shape as usize].dictionary_trigger(),
            Some(trigger),
            "{mode}: {name} trigger"
        );
    }
}

/// Dictionary shapes and their properties stay valid across a collection.
fn assert_dictionary_survives_collection(vm: &mut Vm, mode: &str) {
    let global = vm.core.realm.globals;
    let atom = vm.intern_atom("inherited");
    let inherited = vm.own_property(global, atom).unwrap();
    let shape = vm.object_data(inherited).unwrap().shape();
    assert!(
        vm.shape_is_dictionary(shape),
        "{mode}: dictionary mode survives GC"
    );
    let atom = vm.intern_atom("deleted");
    let deleted = vm
        .own_property(global, atom)
        .expect("global binding exists");
    let atom = vm.intern_atom("answer");
    assert_eq!(
        vm.own_property(deleted, atom).and_then(Value::as_number),
        Some(7.0),
        "{mode}: dictionary-backed property survives GC"
    );
}

#[test]
fn deleting_the_last_added_property_returns_to_the_earlier_shape() {
    let source = r#"
      var base = { a: 1 };
      var stack = { a: 1 };
      for (var id = 1; id <= 64; id++) { stack[id] = id; stack["k" + id] = id; delete stack["k" + id]; delete stack[id]; }
      print([Object.keys(stack), stack.a, "k1" in stack].join(" "));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "deletion-rollback.js").unwrap();
    let shapes_before = vm.shape_state.shapes.len();
    vm.execute(&program).unwrap();
    let global = vm.core.realm.globals;
    let shape_of = |vm: &mut Vm, name: &str| {
        let atom = vm.intern_atom(name);
        let object = vm
            .own_property(global, atom)
            .expect("global binding exists");
        vm.object_data(object).expect("object value").shape()
    };
    // Each key is deleted while it is the last one added: the object is back on the shape
    // it started with, and no deletion forked a shape of its own.
    assert_eq!(shape_of(&mut vm, "stack"), shape_of(&mut vm, "base"));
    let deletions = vm.shape_state.shapes[shapes_before..]
        .iter()
        .filter(|shape| {
            matches!(
                shape.transition,
                super::super::ShapeTransition::Delete { .. }
            )
        })
        .count();
    assert_eq!(deletions, 0);
    assert_eq!(output.borrow().as_slice(), ["a 1 false"]);
}

#[test]
fn dictionary_shape_starts_when_property_slots_exceed_cache_encoding() {
    let mut vm = Vm::new(TestHost::default());
    vm.shape_state.shapes[0].storage_len = super::super::object::FIELD_CACHE_SLOT_CAPACITY as u32;
    let atom = vm.intern_atom("overflow");
    let key = super::super::property_key::PropertyKey::string(atom);
    let shape = vm.transition_property_shape(0, key);
    assert!(vm.shape_is_dictionary(shape));
    assert_eq!(
        vm.shape_state.shapes[shape as usize].dictionary_trigger(),
        Some(super::super::DictionaryTrigger::PropertyCount)
    );
    assert_eq!(
        vm.property_shape_slot(shape, key),
        Some(super::super::object::FIELD_CACHE_SLOT_CAPACITY)
    );
    assert_eq!(
        vm.shape_state.shapes[shape as usize].storage_len(),
        super::super::object::FIELD_CACHE_SLOT_CAPACITY + 1
    );
    #[cfg(feature = "profile-aggregate")]
    assert_eq!(
        vm.core.profile.dictionary_transitions
            [super::super::DictionaryTrigger::PropertyCount.index()],
        1
    );
}
