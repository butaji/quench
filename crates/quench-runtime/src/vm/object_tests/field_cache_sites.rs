//! Object model tests: field cache sites.

use quench_rows::SlotIndex;

use super::*;

#[test]
fn third_receiver_promotes_field_site_to_megamorphic() {
    let mut vm = Vm::new(TestHost::default());
    vm.field.caches.push(EMPTY_CACHE);
    vm.refresh_active_field_entries();
    vm.field.megamorphic_indices.push(NO_MEGAMORPHIC_FIELD);
    for receiver in 1..=4 {
        vm.record_field_cache(
            0,
            FieldCache {
                receiver,
                holder: NO_FIELD_HOLDER,
                slot: SlotIndex::from_word(0),
                holder_id: NO_FIELD_HOLDER_LAYOUT,
            },
        );
    }
    let table = &vm.field.megamorphic[0];
    assert_eq!(table.len(), 4);
    assert!(table.get(1, NO_FIELD_HOLDER).is_some() && table.get(4, NO_FIELD_HOLDER).is_some());
    assert_eq!(vm.field.megamorphic_indices.iter().collect::<Vec<_>>(), [0]);
}

#[test]
fn shape_slot_index_is_derived_from_immutable_shape_keys() {
    let mut vm = Vm::new(TestHost::default());
    let first = crate::vm::static_atoms::static_atom!("first");
    let second = crate::vm::static_atoms::static_atom!("second");
    let first_shape = vm.transition_shape(quench_rows::ShapeId::from_word(0), first);
    let shape = vm.transition_shape(first_shape, second);
    assert_eq!(vm.shape_slot(shape, first).map(SlotIndex::index), Some(0));
    assert_eq!(vm.shape_slot(shape, second).map(SlotIndex::index), Some(1));
    let missing = crate::vm::static_atoms::static_atom!("missing");
    assert_eq!(vm.shape_slot(shape, missing), None);
}

/// The specialized-VM checks of `static_index_field_cache_admits_only_shape_backed_storage`.
fn assert_index_keys_skip_field_sites(vm: &mut Vm, program: &ResidualProgram) {
    // A canonical index literal reads by its integer (`literal_index_key`), never
    // through a named field site.
    let index = vm.intern_atom("0");
    assert!(
        field_cache_entries(vm, program, index).is_empty(),
        "canonical index names read as integer keys"
    );
    let atom = crate::vm::static_atoms::static_atom!("view");
    let view = vm.own_property(vm.realm.globals, atom).unwrap();
    let noncanonical = vm.intern_atom("01");
    assert!(
        field_cache_entries(vm, program, noncanonical)
            .iter()
            .any(|entry| entry.receiver == vm.object_data(view).unwrap().shape()),
        "noncanonical typed-array names use ordinary shape storage"
    );
}

#[test]
fn static_index_field_cache_admits_only_shape_backed_storage() {
    let source = r#"
      var ordinary = {'0': 41};
      var array = [42];
      var view = new Uint8Array([43]);
      view['01'] = 44;
      function first(value) {return value['0'];}
      function noncanonical(value) {return value['01'];}
      print(first(ordinary)); print(first(ordinary));
      print(first(array)); print(first(view));
      print(noncanonical(view)); print(noncanonical(view));
    "#;
    for (mode, compile) in [
        (crate::vm::static_atoms::static_atom!("specialized"), Engine::specialize as fn(Atom, &str) -> _),
        (crate::vm::static_atoms::static_atom!("unspecialized"), Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "static-index-cache.js").unwrap();
        program.compile_released();
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            ["41", "41", "42", "43", "44", "44"],
            "{mode}"
        );
        if vm.specialized {
            assert_index_keys_skip_field_sites(&mut vm, &program);
        }
    }
}

#[test]
fn exhausted_field_cache_preserves_generic_reads() {
    let count = FIELD_MEGAMORPHIC_LIMIT + 1;
    let source = format!(
        "var sum = 0; function read(value) {{return value.payload;}} for (var index = 1; index <= {count}; index++) {{var value = {{payload:index}}; value['shape' + index] = index; sum += read(value);}} print(sum);"
    );
    let expected = (count * (count + 1) / 2).to_string();
    for (mode, compile) in [
        (crate::vm::static_atoms::static_atom!("specialized"), Engine::specialize as fn(Atom, &str) -> _),
        (crate::vm::static_atoms::static_atom!("unspecialized"), Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(&source, "field-cache-exhaustion.js").unwrap();
        vm.initialize(&program).unwrap();
        vm.heap.retain_allocations_for_test();
        let root = vm.closure(&program, 0, Value::NULL).unwrap();
        vm.call_value(&program, root, vm.realm.globals, &[])
            .unwrap();
        assert_eq!(
            vm.heap.stats().1,
            0,
            "cache budget must fill before collection clears it"
        );
        assert_eq!(output.borrow().as_slice(), [expected.as_str()], "{mode}");
        if vm.specialized {
            let sets = &vm.field.megamorphic;
            assert!(
                sets.iter().any(|set| set.len() == FIELD_MEGAMORPHIC_LIMIT),
                "test must exhaust the existing per-site shape budget"
            );
            assert!(sets.iter().all(|set| set.len() <= FIELD_MEGAMORPHIC_LIMIT));
        }
    }
}

#[test]
fn an_empty_field_cache_stores_as_zero_words() {
    use super::super::site_table::SiteEntry;
    assert_eq!(
        EMPTY_CACHE.store(),
        crate::staged::field_cache_layout::FieldCacheWords {
            receiver: 0,
            holder: 0,
            slot: SlotIndex::from_word(0),
            holder_id: 0
        }
    );
    assert_eq!(NO_MEGAMORPHIC_FIELD.store(), 0);
    assert_eq!(NO_FIELD_ADD_SET.store(), 0);
    assert_eq!(NO_INHERITED_FIELD.store(), 0);
}

#[test]
fn fresh_names_skip_slot_memo_until_added_even_out_of_order() {
    let mut vm = Vm::new(TestHost::default());
    let older = crate::vm::static_atoms::static_atom!("older");
    let newer = crate::vm::static_atoms::static_atom!("newer");
    let fresh = crate::vm::static_atoms::static_atom!("fresh");
    let first = vm.transition_shape(ROOT_SHAPE, newer);
    let second = vm.transition_shape(first, older);
    assert_eq!(vm.shape_slot(second, newer), Some(SlotIndex::from_word(0)));
    assert_eq!(vm.shape_slot(second, older), Some(SlotIndex::from_word(1)));
    assert_eq!(vm.shape_slot(second, fresh), None);
    let key = property_key::PropertyKey::string(fresh);
    assert_eq!(vm.shape.slot_memo.get(second, key), None);
    let third = vm.transition_shape(second, fresh);
    assert_eq!(vm.shape_slot(third, fresh), Some(SlotIndex::from_word(2)));
    assert_eq!(vm.shape_slot(second, fresh), None);
}
