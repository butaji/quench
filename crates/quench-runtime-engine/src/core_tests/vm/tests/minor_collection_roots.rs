//! VM regressions: minor collection roots.

use super::*;

#[test]
fn minor_collection_roots_external_edges_of_old_owners() {
    use super::super::{
        DEFAULT_PROPERTY_ATTRIBUTES, PropertyAttributes, property_key::PropertyKey,
    };

    let program = Engine::specialize("", "minor-external-roots.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    let owner = vm.object();
    let owner_root = vm.core.heap.root(owner);
    vm.collect_slow(&program, true);

    let getter = vm.core.heap.alloc_string("young getter".into());
    let getter_weak = vm.core.heap.weak_handle(getter).unwrap();
    let key = PropertyKey::string(vm.intern_atom("field"));
    vm.set_property_attributes(
        owner,
        key,
        PropertyAttributes {
            getter: Some(getter),
            ..DEFAULT_PROPERTY_ATTRIBUTES
        },
    );

    vm.collect_slow(&program, false);
    assert_eq!(vm.core.heap.weak_value(getter_weak), Some(getter));

    vm.set_property_attributes(owner, key, DEFAULT_PROPERTY_ATTRIBUTES);
    vm.collect_slow(&program, true);
    assert!(vm.core.heap.weak_value(getter_weak).is_none());
    assert!(vm.core.heap.release_root(owner_root));
}

#[test]
fn minor_collection_keeps_accessor_pairs_added_to_old_owners() {
    use super::super::{PropertyAttributes, property_key::PropertyKey};

    let program = Engine::specialize("", "minor-accessor-add.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    let owner = vm.object();
    let owner_root = vm.core.heap.root(owner);
    vm.collect_slow(&program, true);

    let getter = vm.core.heap.alloc_string("young getter".into());
    let setter = vm.core.heap.alloc_string("young setter".into());
    let weak = [
        vm.core.heap.weak_handle(getter).unwrap(),
        vm.core.heap.weak_handle(setter).unwrap(),
    ];
    let key = PropertyKey::string(vm.intern_atom("binding"));
    vm.create_shape_accessor_property(
        owner,
        key,
        PropertyAttributes {
            writable: false,
            enumerable: true,
            configurable: false,
            accessor: true,
            getter: Some(getter),
            setter: Some(setter),
        },
    )
    .unwrap();

    vm.collect_slow(&program, false);
    assert_eq!(
        weak.map(|handle| vm.core.heap.weak_value(handle)),
        [Some(getter), Some(setter)]
    );
    assert!(vm.core.heap.release_root(owner_root));
}

/// A program's changed roots are traced by as many minor collections as promote what they
/// hold: under `PromotionAge::Second` the first leaves a new constant young and unmarked,
/// and only the second promotes it.
#[test]
fn minor_collections_trace_changed_program_roots_until_promoted() {
    use quench_runtime::heap::PromotionAge;

    let program = Engine::specialize("", "aged-program-constant.js").unwrap();
    for age in PromotionAge::ALL {
        let mut vm = Vm::new(TestHost::default());
        vm.core.heap.set_promotion_age_for_test(age);
        let id = vm.program_state.programs.insert(program.clone()).unwrap();
        vm.collect_slow(&program, true);
        let constant = vm.core.heap.alloc_string("young constant".into());
        let weak = vm.core.heap.weak_handle(constant).unwrap();
        vm.program_state
            .programs
            .set_constants(id, vec![constant], 0);
        for _ in 0..=PromotionAge::OLDEST.minors() {
            vm.collect_slow(&program, false);
            assert_eq!(vm.core.heap.weak_value(weak), Some(constant), "{age:?}");
        }
        assert!(vm.core.heap.is_old(constant), "{age:?}");
    }
}

#[test]
fn rootless_shapes_survive_collection_and_shape_compaction() {
    let program = Engine::specialize("", "shape-compaction.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    let atom = vm.intern_atom("survivor");
    let live_shape = vm.transition_shape(0, atom);
    assert!(
        !vm.shape_state.shapes[live_shape as usize]
            .facts
            .may_have_gc_roots()
    );
    let owner =
        vm.core
            .heap
            .alloc_object_with_properties(Value::NULL, live_shape, &[Value::integer(42)]);
    let root = vm.core.heap.root(owner);
    // Dead transition history must be reclaimed even when the surviving
    // object's shape has no symbol keys or accessor functions to trace.
    let dead_shape_count = vm.shape_state.shapes.len() * 2;
    for index in 0..dead_shape_count {
        let dead_atom = vm.intern_atom(&format!("dead-{index}"));
        vm.transition_shape(0, dead_atom);
    }
    let before = vm.shape_state.shapes.len();
    vm.collect_now(&program);
    assert!(vm.shape_state.shapes.len() < before);
    let object = vm.object_data(owner).unwrap();
    assert_eq!(
        vm.shape_state.shapes[object.shape() as usize].storage_len(),
        1
    );
    assert_eq!(
        vm.core.heap.property_get(vm.object_data(owner).unwrap(), 0),
        Some(Value::integer(42))
    );
    vm.collect_now(&program);
    assert_eq!(
        vm.core.heap.property_get(vm.object_data(owner).unwrap(), 0),
        Some(Value::integer(42))
    );
    assert!(vm.core.heap.release_root(root));
}

#[test]
fn object_method_home_survives_collection_with_precise_register_roots() {
    let source = r#"
      var base = { answer: 42 };
      var receiver = {
        __proto__: base,
        answer() { return super.answer; }
      };
      var i = 0;
      while (i < 5000) { var temporary = {}; i = i + 1; }
      print(receiver.answer());
    "#;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "object-home-gc.js").unwrap();
        if let Err(error) = vm.execute(&program) {
            panic!("{mode}: {}", vm.format_error(&program, &error));
        }
        assert_eq!(output.borrow().as_slice(), ["42"], "{mode}");
    }
}

#[cfg(not(quench_profiled))]
#[test]
fn lane_capture_reads_survive_collection_and_mutation() {
    assert_lane_matches_interpreter(
        r#"
      function outer() {
        let value = { n: 1 };
        function read(collect) {
          let seen;
          for (let i = 0; i < 32; i++) {
            seen = value;
            if (collect && i === 7) $262.gc();
          }
          return seen.n;
        }
        for (let i = 0; i < 64; i++) if (read(i === 63) !== 1) throw Error('capture');
        value = { n: 2 };
        if (read(true) !== 2) throw Error('capture mutation');
      }
      outer();
    "#,
        "js-jit-capture.js",
        &[],
    );
}
