//! Object model tests: field census.

use super::*;

#[cfg(feature = "profile-field-primitives")]
mod primitive_census;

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
        vm.own_property(vm.core.realm.globals, result),
        Some(Value::integer(ITERATIONS * FIELD_VALUE))
    );
    assert!(vm.core.profile.field_primitives.count(Path::HintOwnRead) > 0);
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
    let receiver = vm
        .own_property(vm.core.realm.globals, receiver_atom)
        .unwrap();
    vm.collect_now(&program);
    let (shape, slot) = install_int32_slot_cache(&mut vm, receiver, atom, site);
    widen_slot_to_number(&mut vm, &program, receiver, (atom, site), (shape, slot));
    write_numbers_through_pointer(&mut vm, &program, receiver, (atom, site));
    check_reference_barrier(&mut vm, &program, receiver, (atom, site), slot);
}

/// Records the receiver's `value` slot as the site's cache and proves that slot is `INT32`.
fn install_int32_slot_cache(vm: &mut Vm, receiver: Value, atom: u32, site: u16) -> (u32, usize) {
    let shape = vm.core.heap.object(receiver).unwrap().shape();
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
    vm.core.heap.track_slot_representations(&vm.shape_layouts());
    assert_eq!(
        vm.core.heap.slot_type(shape, slot),
        crate::typed_ir::Type::INT32
    );
    (shape, slot)
}

/// Widens the slot to NUMBER, and declines a raw writer while a native caller is active.
fn widen_slot_to_number(
    vm: &mut Vm,
    program: &ResidualProgram,
    receiver: Value,
    (atom, site): (u32, u16),
    (shape, slot): (u32, usize),
) {
    // SAFETY: the receiver remains rooted by its global binding; no allocation
    // or collection happens between obtaining this slot and the Number write.
    assert!(
        unsafe {
            vm.cached_field_store_pointer(
                program,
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
        vm.core.heap.slot_type(shape, slot),
        crate::typed_ir::Type::NUMBER
    );
    assert_eq!(
        vm.core
            .heap
            .property_get(vm.core.heap.object(receiver).unwrap(), slot),
        Some(Value::integer(1))
    );
}

/// Writes Number values through the raw pointer the already-widened slot admits.
fn write_numbers_through_pointer(
    vm: &mut Vm,
    program: &ResidualProgram,
    receiver: Value,
    (atom, site): (u32, u16),
) {
    // The next admission consumes the already-widened domain.
    let pointer = unsafe {
        vm.cached_field_store_pointer(program, receiver, atom, site, crate::typed_ir::Type::NUMBER)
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
    assert_eq!(vm.core.heap.unrepresented_slots(), 0);
}

/// A reference store through the slot still logs its owner and keeps the collector's child live.
fn check_reference_barrier(
    vm: &mut Vm,
    program: &ResidualProgram,
    receiver: Value,
    (atom, site): (u32, u16),
    slot: usize,
) {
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
            vm.core.heap.record_property_set_flat::<false>(
                record,
                slot,
                child,
                crate::heap::PropertyStoreLayout::Preserve,
            )
        },
        "a Number pointer store must not consume the owner's reference barrier"
    );
    check_logged_reference_store(vm, program, receiver, slot, child);
}

/// A real reference store still logs its owner, and the collector follows it.
fn check_logged_reference_store(
    vm: &mut Vm,
    program: &ResidualProgram,
    receiver: Value,
    slot: usize,
    child: Value,
) {
    let record = receiver.direct_object_index().unwrap();
    assert!(unsafe {
        vm.core.heap.record_property_set_flat::<true>(
            record,
            slot,
            child,
            crate::heap::PropertyStoreLayout::MayWiden,
        )
    });
    vm.collect_slow(program, false);
    assert!(vm.core.heap.is_live(child));
    assert_eq!(
        vm.core
            .heap
            .property_get(vm.core.heap.object(receiver).unwrap(), slot),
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

        if vm.core.specialized {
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
        vm.field_state
            .field_caches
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
            vm.field_state.field_cache_writes.is_none(),
            written.len() > SITES / super::super::FIELD_CACHE_SPARSE_RESET_SHARE
        );
        vm.invalidate_field_caches();
        assert!(all_empty(&vm), "{} written sites reset", written.len());
        assert_eq!(vm.field_state.field_cache_writes.as_deref(), Some(&[][..]));
    }
}

/// A VM whose field caches all start empty and whose write log is armed.
fn cleared_field_cache_vm() -> Vm {
    let mut vm = Vm::new(TestHost::default());
    vm.field_state.field_caches = CacheSiteTable::with_empty(SITES);
    vm.refresh_active_field_entries();
    vm.field_state.megamorphic_field_indices = CacheSiteTable::with_empty(SITES);
    vm.field_state.field_add_indices = CacheSiteTable::with_empty(SITES);
    vm.field_state.inherited_field_indices = CacheSiteTable::with_empty(SITES);
    vm.field_state.accessor_field_indices = CacheSiteTable::with_empty(SITES);
    vm.field_state.field_cache_writes = Some(Vec::new());
    vm
}
