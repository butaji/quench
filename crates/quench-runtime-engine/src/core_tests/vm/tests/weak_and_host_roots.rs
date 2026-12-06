//! VM regressions: weak and host roots.

use super::*;
use quench_runtime::ResidualProgram;

#[test]
fn closures_share_on_demand_function_source_and_program_roots_it() {
    let program = Engine::specialize(
        "function outer() { return function inner() { return 1; }; }",
        "closure-source-cache.js",
    )
    .unwrap();
    program.compile_released();
    let inner = program
        .functions
        .iter()
        .position(|function| {
            function.parent.is_some()
                && function
                    .name
                    .is_some_and(|atom| &program.atoms[atom as usize] == "inner")
        })
        .unwrap() as u32;
    let mut vm = Vm::new(TestHost::default());
    vm.initialize(&program).unwrap();

    let first = vm.closure(&program, inner, Value::NULL).unwrap();
    let source_atom = vm.intern_atom("\0quench:function-source");
    // Creating a closure records no source; the text is made on first request.
    assert_eq!(vm.own_property(first, source_atom), None);
    let source = vm.function_source_value(first).unwrap();
    assert!(
        vm.core
            .heap
            .string(source)
            .is_some_and(|text| text.host_string() == "function inner() { return 1; }")
    );
    let source_weak = vm.core.heap.weak_handle(source).unwrap();
    let second = vm.closure(&program, inner, Value::NULL).unwrap();

    assert_eq!(vm.function_source_value(second), Some(source));
    vm.collect_now(&program);
    assert_eq!(vm.core.heap.weak_value(source_weak), Some(source));
}

#[test]
fn closure_identity_cache_prunes_collected_cells_and_keeps_rooted_cells() {
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize("function kept() {}", "closure-cache-gc.js").unwrap();
    vm.initialize(&program).unwrap();
    let dead = vm.closure(&program, 0, Value::NULL).unwrap();
    let kept = vm.closure(&program, 1, Value::NULL).unwrap();
    let root = vm.root(kept);
    vm.collect_now(&program);
    assert!(!vm.core.heap.is_live(dead));
    assert!(vm.core.heap.is_live(kept));
    assert!(
        !vm.object_tables
            .function_values
            .contains_key(&(super::super::program_store::ProgramId::MAIN, 0))
    );
    assert!(
        vm.object_tables
            .function_values
            .contains_key(&(super::super::program_store::ProgramId::MAIN, 1))
    );
    assert!(vm.release_root(root));
    vm.collect_now(&program);
    assert!(
        !vm.object_tables
            .function_values
            .contains_key(&(super::super::program_store::ProgramId::MAIN, 1))
    );
}

#[test]
fn closure_identity_cache_rejects_reused_function_slots() {
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize("function kept() {}", "closure-cache-reuse.js").unwrap();
    vm.initialize(&program).unwrap();
    let old = vm.closure(&program, 1, Value::NULL).unwrap();
    let key = (super::super::program_store::ProgramId::MAIN, 1);
    let allocation_bound = vm.core.heap.stats().2 + 1;
    vm.collect_now(&program);
    assert!(!vm.object_tables.function_values.contains_key(&key));
    let mut reused = false;
    for _ in 0..allocation_bound {
        let replacement = vm.core.heap.alloc_function(
            quench_runtime::heap::FunctionRecord {
                object: Vm::empty_object(Value::NULL),
                kind: quench_runtime::heap::FunctionKind::User(key.0, key.1),
                env: Value::NULL,
            }
            .with_realm(Value::NULL),
        );
        if replacement == old {
            reused = true;
            break;
        }
    }
    assert!(reused, "the collected function slot must be reused");
    assert!(
        vm.cached_functions_in_environment(key.0, key.1, Value::NULL)
            .next()
            .is_none()
    );
    vm.prune_function_values(true);
    assert!(!vm.object_tables.function_values.contains_key(&key));
}

#[test]
fn finalization_unregister_does_not_match_a_reused_dead_token_slot() {
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize("", "finalization-token-reuse.js").unwrap();
    let (target, token, registry) = alloc_registry_with_token(&mut vm);
    let target_root = vm.core.heap.root(target);
    let registry_root = vm.core.heap.root(registry);

    collect_entry_token(&mut vm, target, registry);
    let replacement = reuse_token_slot(&mut vm, token);
    assert_eq!(
        vm.call_finalization_registry_native(
            &program,
            Native::FinalizationRegistryUnregister,
            registry,
            &[replacement],
        )
        .unwrap(),
        Value::FALSE
    );
    assert!(vm.core.heap.release_root(target_root));
    assert!(vm.core.heap.release_root(registry_root));
}

/// Allocates a target and a token, and a registry whose one entry holds `target` under `token`.
fn alloc_registry_with_token(vm: &mut Vm) -> (Value, Value, Value) {
    let target = vm.core.heap.alloc_object(Vm::empty_object(Value::NULL));
    let token = vm.core.heap.alloc_object(Vm::empty_object(Value::NULL));
    let target_handle = vm.core.heap.weak_handle(target).unwrap();
    let token_handle = vm.core.heap.weak_handle(token).unwrap();
    let registry = vm
        .heap
        .alloc(quench_runtime::heap::Cell::FinalizationRegistry {
            object: Box::new(Vm::empty_object(Value::NULL)),
            callback: Value::UNDEFINED,
            entries: Box::new(quench_runtime::heap::FinalizationEntries(vec![
                quench_runtime::heap::FinalizationEntry {
                    target: target_handle,
                    held: Value::number(1.0),
                    token: Some(token_handle),
                },
            ])),
        });
    (target, token, registry)
}

/// Collects with `target` and `registry` as the only roots, then checks the dead token was cleared.
fn collect_entry_token(vm: &mut Vm, target: Value, registry: Value) {
    assert!(vm.core.heap.collect([target, registry]).is_empty());
    assert!(vm.core.heap.is_live(target));
    let quench_runtime::heap::Cell::FinalizationRegistry { entries, .. } =
        vm.core.heap.get(registry).unwrap()
    else {
        panic!("registry remains live");
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].token, None);
}

/// Allocates objects until the freed `token` slot is reused, and returns the object that took it.
fn reuse_token_slot(vm: &mut Vm, token: Value) -> Value {
    let allocation_bound = vm.core.heap.stats().2 + 1;
    (0..allocation_bound)
        .map(|_| vm.core.heap.alloc_object(Vm::empty_object(Value::NULL)))
        .find(|value| *value == token)
        .expect("freed token slot is reused")
}

#[test]
fn weak_ref_targets_are_kept_until_host_checkpoint() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        for dereference in [false, true] {
            let mut vm = Vm::new(TestHost::default());
            let program = compile("var weak = new WeakRef({});", "weak-ref-job.js").unwrap();
            vm.execute(&program).unwrap();
            let key = vm.intern_atom("weak");
            let weak = vm.own_property(vm.core.realm.globals, key).unwrap();
            let target = match vm.core.heap.get(weak) {
                Some(super::super::Cell::WeakRef { target, .. }) => target.unwrap(),
                _ => panic!("expected weak reference"),
            };
            if dereference {
                vm.clear_kept_objects();
                let value = vm
                    .call_collection_native(&program, Native::WeakRefDeref, weak, &[])
                    .unwrap();
                assert!(!value.is_undefined());
            }
            vm.collect_now(&program);
            assert!(vm.core.heap.weak_value(target).is_some());
            vm.clear_kept_objects();
            vm.collect_now(&program);
            assert!(vm.core.heap.weak_value(target).is_none());
        }
    }
}

#[test]
fn private_host_weak_roots_clear_before_slot_reuse_without_kept_objects() {
    for compile in [
        Engine::specialize as fn(&str, &str) -> _,
        Engine::specialize_unspecialized,
    ] {
        let mut vm = Vm::new(TestHost::default());
        let program = compile("0;", "host-weak.js").unwrap();
        vm.execute(&program).unwrap();
        let target = vm.core.heap.alloc_object(Vm::empty_object(Value::NULL));
        let strong = vm.core.heap.root(target);
        let weak = vm.embedding_host_weak_root(strong).unwrap();
        vm.collect_now(&program);
        assert_eq!(
            vm.embedding_host_weak_value(weak),
            Some(vm.core.heap.root_value(strong).unwrap())
        );
        vm.core.heap.release_root(strong);
        vm.collect_now(&program);
        assert!(vm.embedding_host_weak_value(weak).is_none());
        let replacement = vm.core.heap.alloc_object(Vm::empty_object(Value::NULL));
        assert!(vm.core.heap.is_live(replacement));
        assert!(vm.embedding_host_weak_value(weak).is_none());
        let other = Vm::new(TestHost::default());
        assert!(other.embedding_host_weak_value(weak).is_none());
        vm.core.heap.release_root(weak);
    }
}

#[test]
fn owned_host_script_code_reclaims_after_owners_and_escaped_functions_drop() {
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize("void 0", "owned-code-lifetime.js").unwrap();
    vm.execute(&program).unwrap();
    let before = vm.program_state.programs.live_count();
    owned_script_reclaims_after_owner_drop(&mut vm, &program, before);
    escaped_function_outlives_script_owner(&mut vm, &program, before);
}

/// A script whose object value is rooted only by the host is reclaimed once both are released.
fn owned_script_reclaims_after_owner_drop(vm: &mut Vm, program: &ResidualProgram, before: usize) {
    let script = vm
        .compile_embedding_host_script("({value:42})", "owned-object.js", (0, 0))
        .unwrap();
    let owner = Rc::downgrade(&script.state);
    vm.collect_now(program);
    vm.collect_now(program);
    let value = vm.evaluate_embedding_compiled_script(&script).unwrap();
    let root = vm.core.heap.root(value);
    vm.collect_now(program);
    vm.collect_now(program);
    assert!(vm.compiled_script_is_current(&script));
    drop(script);
    assert!(owner.upgrade().is_none());
    vm.core.heap.release_root(root);
    vm.collect_now(program);
    vm.collect_now(program);
    assert_eq!(vm.program_state.programs.live_count(), before);
}

/// A function escaping its script keeps the script's code alive until it is released.
fn escaped_function_outlives_script_owner(vm: &mut Vm, program: &ResidualProgram, before: usize) {
    let script = vm
        .compile_embedding_host_script("(()=>41)", "escaped-owned.js", (0, 0))
        .unwrap();
    let function = vm.evaluate_embedding_compiled_script(&script).unwrap();
    let root = vm.core.heap.root(function);
    drop(script);
    vm.collect_now(program);
    vm.collect_now(program);
    assert!(vm.program_state.programs.live_count() > before);
    let function = vm.core.heap.root_value(root).unwrap();
    assert_eq!(
        vm.call_value(program, function, Value::UNDEFINED, &[])
            .unwrap(),
        Value::number(41.0)
    );
    vm.core.heap.release_root(root);
    vm.collect_now(program);
    vm.collect_now(program);
    assert_eq!(vm.program_state.programs.live_count(), before);
}
