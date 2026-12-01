//! Object model tests: field census.

use super::*;

#[cfg(feature = "profile-field-primitives")]
/// The hint a child reads through: the child's own shape, with the warmed entry's holder and slot.
fn inherited_holder_hint(vm: &Vm, child: Value, hint: FieldCache) -> FieldCache {
    FieldCache {
        receiver: vm.heap.object(child).unwrap().exact_shape(),
        holder: hint.receiver,
        slot: hint.slot,
        holder_id: NO_FIELD_HOLDER_LAYOUT,
    }
}

#[cfg(feature = "profile-field-primitives")]
#[test]
fn field_primitive_census_counts_successes_and_preserves_shape_rejections() {
    use crate::profile::field_primitives::Path;
    let program = Engine::specialize(
        "var receiver = {value: 0}; var other = {different: 0, value: 0};
         var third = {third: 0, different: 0, value: 0}; var child = Object.create(receiver);
         function write(o, v) { o.value = v; } write(receiver, 0);",
        "field-primitive-census.js",
    )
    .unwrap();
    program.compile_released();
    let instruction = program
        .functions
        .iter()
        .flat_map(|f| f.instructions())
        .find(|i| i.op() == Op::SetField)
        .unwrap();
    let (atom, site) = (instruction.atom_index(), instruction.cache_site_index());
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(crate::ExecutionMode::Interpreted);
    vm.execute(&program).unwrap();
    let receiver = vm
        .own_property(vm.realm.globals, vm.lookup_atom("receiver").unwrap())
        .unwrap();
    let other = vm
        .own_property(vm.realm.globals, vm.lookup_atom("other").unwrap())
        .unwrap();
    let child = vm
        .own_property(vm.realm.globals, vm.lookup_atom("child").unwrap())
        .unwrap();
    let third = vm
        .own_property(vm.realm.globals, vm.lookup_atom("third").unwrap())
        .unwrap();
    let hint = vm.field_cache_entry(site);
    vm.profile.field_primitives = Default::default();
    assert_eq!(
        vm.record_field_entry_hit(hint, receiver),
        Some(Value::integer(0))
    );
    assert_eq!(vm.record_field_entry_hit(hint, other), None);
    assert_eq!(vm.profile.field_primitives.count(Path::HintOwnRead), 1);
    // The child inherits exactly the own data slot the warmed entry proves.
    let holder_hint = inherited_holder_hint(&vm, child, hint);
    assert_eq!(
        vm.record_field_entry_hit(holder_hint, child),
        Some(Value::integer(0))
    );
    assert_eq!(vm.record_field_entry_hit(holder_hint, other), None);
    assert_eq!(vm.profile.field_primitives.count(Path::HintHolderRead), 1);
    assert_eq!(
        vm.primary_own_field_hit(&program, receiver, site),
        Some(Value::integer(0))
    );
    assert_eq!(vm.primary_own_field_hit(&program, other, site), None);
    assert_eq!(vm.profile.field_primitives.count(Path::PrimaryOwnRead), 1);
    assert!(vm.primary_own_field_store_hit::<false>(
        &program,
        receiver,
        atom,
        Value::integer(1),
        site,
        crate::heap::PropertyStoreLayout::Preserve
    ));
    assert!(!vm.primary_own_field_store_hit::<false>(
        &program,
        other,
        atom,
        Value::integer(1),
        site,
        crate::heap::PropertyStoreLayout::Preserve
    ));
    assert_eq!(
        vm.profile.field_primitives.count(Path::PrimaryStoreNoLog),
        1
    );
    assert!(vm.primary_own_field_store_hit::<true>(
        &program,
        receiver,
        atom,
        Value::integer(2),
        site,
        crate::heap::PropertyStoreLayout::MayWiden
    ));
    assert_eq!(
        vm.profile.field_primitives.count(Path::PrimaryStoreLogged),
        1
    );
    assert!(vm.hinted_primary_field_store_hit::<false>(hint, receiver, atom, Value::integer(2)));
    assert!(!vm.hinted_primary_field_store_hit::<false>(hint, other, atom, Value::integer(2)));
    assert_eq!(
        vm.profile.field_primitives.count(Path::HintedPrimaryStore),
        1
    );
    assert!(vm.hinted_own_field_store_hit(hint, receiver, atom, Value::integer(3)));
    assert!(!vm.hinted_own_field_store_hit(hint, other, atom, Value::integer(3)));
    assert_eq!(vm.profile.field_primitives.count(Path::HintedStore), 1);
    assert!(vm.cached_field_store_hit(&program, receiver, atom, Value::integer(4), site));
    assert_eq!(vm.profile.field_primitives.count(Path::CachedStore), 1);
    assert!(vm.set_field_cache_hit(&program, receiver, atom, Value::integer(5), site, true));
    assert_eq!(vm.profile.field_primitives.count(Path::GeneralStore), 1);
    assert_eq!(vm.own_property(receiver, atom), Some(Value::integer(5)));
    assert_eq!(vm.own_property(other, atom), Some(Value::integer(0)));
    // Real reads install the other two shape/slot pairs at this same site.
    assert_eq!(
        vm.get_field_cached(&program, other, atom, site).unwrap(),
        Value::integer(0)
    );
    assert_eq!(
        vm.get_field_cached(&program, third, atom, site).unwrap(),
        Value::integer(0)
    );
    assert!(
        vm.polymorphic_own_field_store_hit(
            &program,
            other,
            atom,
            Value::integer(6),
            site,
            crate::heap::PropertyStoreLayout::MayWiden
        )
        .is_some()
    );
    assert_eq!(vm.profile.field_primitives.count(Path::PolymorphicStore), 1);
    assert_eq!(vm.own_property(other, atom), Some(Value::integer(6)));
}

#[cfg(all(
    feature = "profile-field-primitives",
    not(any(feature = "profile-aggregate", feature = "profile-memory"))
))]
#[test]
fn field_primitive_census_keeps_warmed_lane_reads() {
    use crate::profile::field_primitives::Path;
    const ITERATIONS: i32 = 1024;
    const FIELD_VALUE: i32 = 3;
    let source = format!(
        "function sum(o, n) {{ var s = 0; for (var i = 0; i < n; i++) s += o.value; return s; }}
         var result = sum({{value: {FIELD_VALUE}}}, {ITERATIONS});"
    );
    let program = Engine::specialize(&source, "field-primitive-lanes.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(crate::ExecutionMode::Interpreted);
    vm.execute(&program).unwrap();
    let result = vm.lookup_atom("result").unwrap();
    assert_eq!(
        vm.own_property(vm.realm.globals, result),
        Some(Value::integer(ITERATIONS * FIELD_VALUE))
    );
    assert!(vm.profile.field_primitives.count(Path::HintOwnRead) > 0);
}

#[test]
fn warmed_field_stores_follow_descriptor_transitions() {
    let source = r#"
      function write(o, v) { o.value = v; }
      function strictWrite(o, v) { 'use strict'; o.value = v; }
      function warm(o) { for (var i = 0; i < 200; i++) { write(o, i); strictWrite(o, i); } }
      var frozen = {value: 0}; warm(frozen); Object.freeze(frozen);
      write(frozen, 900); print(frozen.value);
      try { strictWrite(frozen, 901); } catch (e) { print(e.name); }
      var readonly = {value: 0}; warm(readonly);
      Object.defineProperty(readonly, 'value', {writable: false});
      write(readonly, 900); print(readonly.value);
      try { strictWrite(readonly, 901); } catch (e) { print(e.name); }
      var accessor = {value: 0}, seen = 0; warm(accessor);
      Object.defineProperty(accessor, 'value', {set: function(v) { seen += v; }, get: function() { return seen; }});
      write(accessor, 3); strictWrite(accessor, 5); print(accessor.value);
      var sealed = {value: 0}; warm(sealed); Object.seal(sealed);
      write(sealed, 7); strictWrite(sealed, 8); print(sealed.value);
      var changed = {value: 0}; warm(changed); delete changed.value;
      changed.padding = 1; changed.value = 2; write(changed, 9); print(changed.value);
    "#;
    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.set_execution_mode(crate::ExecutionMode::Interpreted);
        let program = compile(source, "store-descriptor-transitions.js").unwrap();
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            ["199", "TypeError", "199", "TypeError", "8", "8", "9"]
        );
    }
}

#[test]
fn numeric_field_pointer_keeps_the_reference_store_barrier_intact() {
    let program = Engine::specialize(
        "var receiver = { value: 0, a: 1, b: 2 }; function write(value) { receiver.value = value; } write(1);",
        "numeric-pointer-barrier.js",
    ).unwrap();
    program.compile_released();
    let store = program
        .functions
        .iter()
        .flat_map(|function| function.instructions())
        .find(|instruction| instruction.op() == Op::SetField)
        .unwrap();
    let atom = store.atom_index();
    let site = store.cache_site_index();
    let mut vm = Vm::new(TestHost::default());
    vm.set_memory_policy(crate::MemoryPolicy::Throughput);
    vm.execute(&program).unwrap();
    let receiver_atom = vm.intern_atom("receiver");
    let receiver = vm.own_property(vm.realm.globals, receiver_atom).unwrap();
    vm.collect_now(&program);
    let shape = vm.heap.object(receiver).unwrap().shape();
    let slot = vm.shape_slot(shape, atom).unwrap();
    vm.record_field_cache(
        vm.field_cache_index(site),
        FieldCache {
            receiver: shape,
            holder: NO_FIELD_HOLDER,
            slot: slot as u16,
            holder_id: NO_FIELD_HOLDER_LAYOUT,
        },
    );
    vm.heap.track_slot_representations(&vm.shape_layouts());
    assert_eq!(vm.heap.slot_type(shape, slot), crate::typed_ir::Type::INT32);
    // SAFETY: the receiver remains rooted by its global binding; no allocation
    // or collection happens between obtaining this slot and the Number write.
    assert!(
        unsafe {
            vm.cached_field_store_pointer(
                &program,
                receiver,
                atom,
                site,
                crate::typed_ir::Type::NUMBER,
            )
        }
        .is_none(),
        "widening declines before exposing a raw writer to an active native caller"
    );
    assert_eq!(
        vm.heap.slot_type(shape, slot),
        crate::typed_ir::Type::NUMBER
    );
    assert_eq!(
        vm.heap
            .property_get(vm.heap.object(receiver).unwrap(), slot),
        Some(Value::integer(1))
    );
    // The next admission consumes the already-widened domain.
    let pointer = unsafe {
        vm.cached_field_store_pointer(
            &program,
            receiver,
            atom,
            site,
            crate::typed_ir::Type::NUMBER,
        )
    }
    .unwrap();
    for value in [
        Value::number(0.5),
        Value::number(-0.0),
        Value::number(f64::NAN),
        Value::integer(7),
    ] {
        unsafe {
            pointer.write(value);
        }
        assert_eq!(unsafe { pointer.read() }.to_bits(), value.to_bits());
    }
    assert_eq!(vm.heap.unrepresented_slots(), 0);
    let hint = vm.field_cache_entry(site);
    let child = vm.object();
    assert!(
        !vm.hinted_primary_field_store_hit::<true>(hint, receiver, atom, child),
        "the hinted no-log store must defer a reference barrier"
    );
    let record = receiver.direct_object_index().unwrap();
    // SAFETY: the same exact own-data shape still proves this initialized slot.
    assert!(
        !unsafe {
            vm.heap.record_property_set_flat::<false>(
                record,
                slot,
                child,
                crate::heap::PropertyStoreLayout::Preserve,
            )
        },
        "a Number pointer store must not consume the owner's reference barrier"
    );
    // A real reference store still logs its owner, and the collector follows it.
    assert!(unsafe {
        vm.heap.record_property_set_flat::<true>(
            record,
            slot,
            child,
            crate::heap::PropertyStoreLayout::MayWiden,
        )
    });
    vm.collect_slow(&program, false);
    assert!(vm.heap.is_live(child));
    assert_eq!(
        vm.heap
            .property_get(vm.heap.object(receiver).unwrap(), slot),
        Some(child)
    );
}

#[test]
fn cached_field_reads_follow_in_place_writes() {
    let source = r#"
      var receiver = { value: 1 };
      function readValue(value) { return value.value; }
      print(readValue(receiver));
      print(readValue(receiver));
      receiver.value = 2;
      print(readValue(receiver));
    "#;
    for (mode, compile) in [
        ("specialized", Engine::specialize as fn(&str, &str) -> _),
        ("unspecialized", Engine::specialize_unspecialized),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        let program = compile(source, "field-cache-write.js").unwrap();
        program.compile_released();
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["1", "1", "2"], "{mode}");

        if vm.specialized {
            let value = vm.intern_atom("value");
            assert!(
                field_cache_entries(&vm, &program, value)
                    .iter()
                    .any(|entry| entry.receiver != NO_FIELD_RECEIVER),
                "specialized field read should populate its cache"
            );
        }
    }
}

const SITES: usize = 64;

#[test]
fn field_cache_invalidation_resets_every_written_site() {
    let mut vm = cleared_field_cache_vm();
    let record = |vm: &mut Vm, site: usize| {
        for receiver in 1..=3 {
            vm.record_field_cache(
                site,
                FieldCache {
                    receiver,
                    holder: NO_FIELD_HOLDER,
                    slot: 0,
                    holder_id: NO_FIELD_HOLDER_LAYOUT,
                },
            );
        }
    };
    let all_empty = |vm: &Vm| {
        vm.field_caches
            .iter()
            .all(|cache| cache.receiver == EMPTY_CACHE.receiver)
            && vm
                .megamorphic_field_indices
                .iter()
                .all(|index| index == NO_MEGAMORPHIC_FIELD)
    };
    // Few writes reset one by one; more than the sparse share overflow to a full reset.
    for written in [vec![3, 40], (0..SITES).collect::<Vec<_>>()] {
        for &site in &written {
            record(&mut vm, site);
        }
        assert!(!all_empty(&vm));
        assert_eq!(
            vm.field_cache_writes.is_none(),
            written.len() > SITES / super::super::FIELD_CACHE_SPARSE_RESET_SHARE
        );
        vm.invalidate_field_caches();
        assert!(all_empty(&vm), "{} written sites reset", written.len());
        assert_eq!(vm.field_cache_writes.as_deref(), Some(&[][..]));
    }
}

/// A VM whose field caches all start empty and whose write log is armed.
fn cleared_field_cache_vm() -> Vm {
    let mut vm = Vm::new(TestHost::default());
    vm.field_caches = CacheSiteTable::with_empty(SITES);
    vm.refresh_active_field_entries();
    vm.megamorphic_field_indices = CacheSiteTable::with_empty(SITES);
    vm.field_add_indices = CacheSiteTable::with_empty(SITES);
    vm.inherited_field_indices = CacheSiteTable::with_empty(SITES);
    vm.accessor_field_indices = CacheSiteTable::with_empty(SITES);
    vm.field_cache_writes = Some(Vec::new());
    vm
}
