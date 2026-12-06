//! Object model tests: the primitive census of field helpers.

use super::*;

#[cfg(feature = "profile-field-primitives")]
/// The hint a child reads through: the child's own shape, with the warmed entry's holder and slot.
fn inherited_holder_hint(vm: &Vm, child: Value, hint: FieldCache) -> FieldCache {
    FieldCache {
        receiver: vm.core.heap.object(child).unwrap().exact_shape(),
        holder: hint.receiver,
        slot: hint.slot,
        holder_id: NO_FIELD_HOLDER_LAYOUT,
    }
}

#[cfg(feature = "profile-field-primitives")]
fn global_value(vm: &Vm, name: &str) -> Value {
    vm.own_property(vm.core.realm.globals, vm.lookup_atom(name).unwrap())
        .unwrap()
}

#[cfg(feature = "profile-field-primitives")]
#[test]
fn field_primitive_census_counts_successes_and_preserves_shape_rejections() {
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
    let receiver = global_value(&vm, "receiver");
    let other = global_value(&vm, "other");
    let child = global_value(&vm, "child");
    let third = global_value(&vm, "third");
    let hint = vm.field_cache_entry(site);
    vm.core.profile.field_primitives = Default::default();
    check_hinted_and_primary_reads(&mut vm, &program, site, hint, [receiver, other, child]);
    check_primary_stores(&mut vm, &program, [receiver, other], (atom, site));
    check_logged_primary_store(&mut vm, &program, receiver, (atom, site));
    check_hinted_primary_store(&mut vm, [receiver, other], atom, hint);
    check_own_and_general_stores(&mut vm, &program, [receiver, other], (atom, site), hint);
    check_polymorphic_site(&mut vm, &program, [other, third], (atom, site));
}

/// The reads that the warmed entry, its holder and the primary own slot serve.
#[cfg(feature = "profile-field-primitives")]
fn check_hinted_and_primary_reads(
    vm: &mut Vm,
    program: &ResidualProgram,
    site: u16,
    hint: FieldCache,
    [receiver, other, child]: [Value; 3],
) {
    use crate::profile::field_primitives::Path;
    assert_eq!(
        vm.record_field_entry_hit(hint, receiver),
        Some(Value::integer(0))
    );
    assert_eq!(vm.record_field_entry_hit(hint, other), None);
    assert_eq!(vm.core.profile.field_primitives.count(Path::HintOwnRead), 1);
    // The child inherits exactly the own data slot the warmed entry proves.
    let holder_hint = inherited_holder_hint(vm, child, hint);
    assert_eq!(
        vm.record_field_entry_hit(holder_hint, child),
        Some(Value::integer(0))
    );
    assert_eq!(vm.record_field_entry_hit(holder_hint, other), None);
    assert_eq!(
        vm.core.profile.field_primitives.count(Path::HintHolderRead),
        1
    );
    assert_eq!(
        vm.primary_own_field_hit(program, receiver, site),
        Some(Value::integer(0))
    );
    assert_eq!(vm.primary_own_field_hit(program, other, site), None);
    assert_eq!(
        vm.core.profile.field_primitives.count(Path::PrimaryOwnRead),
        1
    );
}

/// The primary own-slot stores, each counted on its own path.
#[cfg(feature = "profile-field-primitives")]
fn check_primary_stores(
    vm: &mut Vm,
    program: &ResidualProgram,
    [receiver, other]: [Value; 2],
    (atom, site): (u32, u16),
) {
    use crate::profile::field_primitives::Path;
    assert!(vm.primary_own_field_store_hit::<false>(
        program,
        receiver,
        atom,
        Value::integer(1),
        site,
        crate::heap::PropertyStoreLayout::Preserve
    ));
    assert!(!vm.primary_own_field_store_hit::<false>(
        program,
        other,
        atom,
        Value::integer(1),
        site,
        crate::heap::PropertyStoreLayout::Preserve
    ));
    assert_eq!(
        vm.core
            .profile
            .field_primitives
            .count(Path::PrimaryStoreNoLog),
        1
    );
}

/// The primary own-slot store that logs its owner, counted on its own path.
#[cfg(feature = "profile-field-primitives")]
fn check_logged_primary_store(
    vm: &mut Vm,
    program: &ResidualProgram,
    receiver: Value,
    (atom, site): (u32, u16),
) {
    use crate::profile::field_primitives::Path;
    assert!(vm.primary_own_field_store_hit::<true>(
        program,
        receiver,
        atom,
        Value::integer(2),
        site,
        crate::heap::PropertyStoreLayout::MayWiden
    ));
    assert_eq!(
        vm.core
            .profile
            .field_primitives
            .count(Path::PrimaryStoreLogged),
        1
    );
}

/// The stores through the warmed entry, which hit the receiver and miss the other object.
#[cfg(feature = "profile-field-primitives")]
fn check_hinted_primary_store(
    vm: &mut Vm,
    [receiver, other]: [Value; 2],
    atom: u32,
    hint: FieldCache,
) {
    use crate::profile::field_primitives::Path;
    assert!(vm.hinted_primary_field_store_hit::<false>(hint, receiver, atom, Value::integer(2)));
    assert!(!vm.hinted_primary_field_store_hit::<false>(hint, other, atom, Value::integer(2)));
    assert_eq!(
        vm.core
            .profile
            .field_primitives
            .count(Path::HintedPrimaryStore),
        1
    );
}

/// The hinted, cached and general stores on the receiver, which the other object must not take.
#[cfg(feature = "profile-field-primitives")]
fn check_own_and_general_stores(
    vm: &mut Vm,
    program: &ResidualProgram,
    [receiver, other]: [Value; 2],
    (atom, site): (u32, u16),
    hint: FieldCache,
) {
    use crate::profile::field_primitives::Path;
    assert!(vm.hinted_own_field_store_hit(hint, receiver, atom, Value::integer(3)));
    assert!(!vm.hinted_own_field_store_hit(hint, other, atom, Value::integer(3)));
    assert_eq!(vm.core.profile.field_primitives.count(Path::HintedStore), 1);
    assert!(vm.cached_field_store_hit(program, receiver, atom, Value::integer(4), site));
    assert_eq!(vm.core.profile.field_primitives.count(Path::CachedStore), 1);
    assert!(vm.set_field_cache_hit(program, receiver, atom, Value::integer(5), site, true));
    assert_eq!(
        vm.core.profile.field_primitives.count(Path::GeneralStore),
        1
    );
    assert_eq!(vm.own_property(receiver, atom), Some(Value::integer(5)));
    assert_eq!(vm.own_property(other, atom), Some(Value::integer(0)));
}

/// The polymorphic site that holds the other two shape/slot pairs, then stores through it.
#[cfg(feature = "profile-field-primitives")]
fn check_polymorphic_site(
    vm: &mut Vm,
    program: &ResidualProgram,
    [other, third]: [Value; 2],
    (atom, site): (u32, u16),
) {
    use crate::profile::field_primitives::Path;
    // Real reads install the other two shape/slot pairs at this same site.
    assert_eq!(
        vm.get_field_cached(program, other, atom, site).unwrap(),
        Value::integer(0)
    );
    assert_eq!(
        vm.get_field_cached(program, third, atom, site).unwrap(),
        Value::integer(0)
    );
    assert!(
        vm.polymorphic_own_field_store_hit(
            program,
            other,
            atom,
            Value::integer(6),
            site,
            crate::heap::PropertyStoreLayout::MayWiden
        )
        .is_some()
    );
    assert_eq!(
        vm.core
            .profile
            .field_primitives
            .count(Path::PolymorphicStore),
        1
    );
    assert_eq!(vm.own_property(other, atom), Some(Value::integer(6)));
}
