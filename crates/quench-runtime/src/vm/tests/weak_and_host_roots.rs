//! VM regressions: weak and host roots.

use super::*;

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
        vm.heap
            .string(source)
            .is_some_and(|text| text.host_string() == "function inner() { return 1; }")
    );
    let source_weak = vm.heap.weak_handle(source).unwrap();
    let second = vm.closure(&program, inner, Value::NULL).unwrap();

    assert_eq!(vm.function_source_value(second), Some(source));
    vm.collect_now(&program);
    assert_eq!(vm.heap.weak_value(source_weak), Some(source));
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
    assert!(!vm.heap.is_live(dead));
    assert!(vm.heap.is_live(kept));
    assert!(
        !vm.function_values
            .contains_key(&(super::super::program_store::ProgramId::MAIN, 0))
    );
    assert!(
        vm.function_values
            .contains_key(&(super::super::program_store::ProgramId::MAIN, 1))
    );
    assert!(vm.release_root(root));
    vm.collect_now(&program);
    assert!(
        !vm.function_values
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
    let allocation_bound = vm.heap.stats().2 + 1;
    vm.collect_now(&program);
    assert!(!vm.function_values.contains_key(&key));
    let mut reused = false;
    for _ in 0..allocation_bound {
        let replacement = vm.heap.alloc_function(
            crate::heap::FunctionRecord {
                object: Vm::empty_object(Value::NULL),
                kind: crate::heap::FunctionKind::User(key.0, key.1),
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
    assert!(!vm.function_values.contains_key(&key));
}

#[test]
fn finalization_unregister_does_not_match_a_reused_dead_token_slot() {
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize("", "finalization-token-reuse.js").unwrap();
    let target = vm.heap.alloc_object(Vm::empty_object(Value::NULL));
    let token = vm.heap.alloc_object(Vm::empty_object(Value::NULL));
    let target_handle = vm.heap.weak_handle(target).unwrap();
    let token_handle = vm.heap.weak_handle(token).unwrap();
    let registry = vm.heap.alloc(crate::heap::Cell::FinalizationRegistry {
        object: Box::new(Vm::empty_object(Value::NULL)),
        callback: Value::UNDEFINED,
        entries: Box::new(crate::heap::FinalizationEntries(vec![
            crate::heap::FinalizationEntry {
                target: target_handle,
                held: Value::number(1.0),
                token: Some(token_handle),
            },
        ])),
    });
    let target_root = vm.heap.root(target);
    let registry_root = vm.heap.root(registry);

    assert!(vm.heap.collect([target, registry]).is_empty());
    assert!(vm.heap.is_live(target));
    let crate::heap::Cell::FinalizationRegistry { entries, .. } = vm.heap.get(registry).unwrap()
    else {
        panic!("registry remains live");
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].token, None);

    let allocation_bound = vm.heap.stats().2 + 1;
    let replacement = (0..allocation_bound)
        .map(|_| vm.heap.alloc_object(Vm::empty_object(Value::NULL)))
        .find(|value| *value == token)
        .expect("freed token slot is reused");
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
    assert!(vm.heap.release_root(target_root));
    assert!(vm.heap.release_root(registry_root));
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
            let weak = vm.own_property(vm.realm.globals, key).unwrap();
            let target = match vm.heap.get(weak) {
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
            assert!(vm.heap.weak_value(target).is_some());
            vm.clear_kept_objects();
            vm.collect_now(&program);
            assert!(vm.heap.weak_value(target).is_none());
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
        let target = vm.heap.alloc_object(Vm::empty_object(Value::NULL));
        let strong = vm.heap.root(target);
        let weak = vm.embedding_host_weak_root(strong).unwrap();
        vm.collect_now(&program);
        assert_eq!(
            vm.embedding_host_weak_value(weak),
            Some(vm.heap.root_value(strong).unwrap())
        );
        vm.heap.release_root(strong);
        vm.collect_now(&program);
        assert!(vm.embedding_host_weak_value(weak).is_none());
        let replacement = vm.heap.alloc_object(Vm::empty_object(Value::NULL));
        assert!(vm.heap.is_live(replacement));
        assert!(vm.embedding_host_weak_value(weak).is_none());
        let other = Vm::new(TestHost::default());
        assert!(other.embedding_host_weak_value(weak).is_none());
        vm.heap.release_root(weak);
    }
}

#[test]
fn owned_host_script_code_reclaims_after_owners_and_escaped_functions_drop() {
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize("void 0", "owned-code-lifetime.js").unwrap();
    vm.execute(&program).unwrap();
    let before = vm.programs.live_count();
    let script = vm
        .compile_embedding_host_script("({value:42})", "owned-object.js", (0, 0))
        .unwrap();
    let owner = Rc::downgrade(&script.state);
    vm.collect_now(&program);
    vm.collect_now(&program);
    let value = vm.evaluate_embedding_compiled_script(&script).unwrap();
    let root = vm.heap.root(value);
    vm.collect_now(&program);
    vm.collect_now(&program);
    assert!(vm.compiled_script_is_current(&script));
    drop(script);
    assert!(owner.upgrade().is_none());
    vm.heap.release_root(root);
    vm.collect_now(&program);
    vm.collect_now(&program);
    assert_eq!(vm.programs.live_count(), before);

    let script = vm
        .compile_embedding_host_script("(()=>41)", "escaped-owned.js", (0, 0))
        .unwrap();
    let function = vm.evaluate_embedding_compiled_script(&script).unwrap();
    let root = vm.heap.root(function);
    drop(script);
    vm.collect_now(&program);
    vm.collect_now(&program);
    assert!(vm.programs.live_count() > before);
    let function = vm.heap.root_value(root).unwrap();
    assert_eq!(
        vm.call_value(&program, function, Value::UNDEFINED, &[])
            .unwrap(),
        Value::number(41.0)
    );
    vm.heap.release_root(root);
    vm.collect_now(&program);
    vm.collect_now(&program);
    assert_eq!(vm.programs.live_count(), before);
}

#[test]
fn published_native_calls_retire_weak_callees_at_lifecycle_edges() {
    let program = Engine::specialize(
        r#"
      globalThis.receiver = {
        offset: 1,
        add(k) { return k + this.offset; },
        other(k) { return k + this.offset + 1; },
        step(k) { return this.add(k) + 3; }
      };
      for (let i = 0; i < 40; i++) receiver.step(i);
    "#,
        "published-native-calls.js",
    )
    .unwrap();
    for transition in ["collection", "realm", "reset"] {
        let mut vm = Vm::new(TestHost::default());
        vm.execute(&program).unwrap();
        let atom = vm.intern_atom("receiver");
        let receiver = vm.own_property(vm.realm.globals, atom).unwrap();
        let method_of = |vm: &mut Vm, name: &str| {
            let atom = vm.intern_atom(name);
            vm.get_property(&program, receiver, atom).unwrap()
        };
        let callee = method_of(&mut vm, "add");
        let caller = method_of(&mut vm, "step");
        let crate::heap::FunctionKind::User(_, caller_id) = vm.heap.function(caller).unwrap().kind
        else {
            panic!("caller")
        };
        let crate::heap::FunctionKind::User(_, callee_id) = vm.heap.function(callee).unwrap().kind
        else {
            panic!("callee")
        };
        let body = program.function(caller_id as usize);
        let call = body
            .instructions()
            .position(|instruction| instruction.op() == crate::bytecode::Op::Call)
            .unwrap();
        let mut targets = vec![None; body.code.len()];
        let other = method_of(&mut vm, "other");
        let crate::heap::FunctionKind::User(_, other_id) = vm.heap.function(other).unwrap().kind
        else {
            panic!("other")
        };
        targets[call] = Some(crate::vm::engine_types::CallTarget {
            callee: crate::vm::engine_types::CalleeBinding::Identity(callee),
            function: other_id,
        });
        assert!(
            vm.compile_lane_method(
                &program,
                caller_id,
                &|function, pc| if function == caller_id {
                    targets
                        .get(pc as usize)
                        .copied()
                        .flatten()
                        .into_iter()
                        .collect()
                } else {
                    Vec::new()
                },
                &|_| (0, 0),
                Vec::new(),
                &[]
            )
            .is_none(),
            "publication must reject a callee paired with the wrong function body"
        );
        targets[call] = Some(crate::vm::engine_types::CallTarget {
            callee: crate::vm::engine_types::CalleeBinding::Identity(callee),
            function: callee_id,
        });
        let method = vm
            .compile_lane_method(
                &program,
                caller_id,
                &|function, pc| {
                    if function == caller_id {
                        targets
                            .get(pc as usize)
                            .copied()
                            .flatten()
                            .into_iter()
                            .collect()
                    } else {
                        Vec::new()
                    }
                },
                &|_| (0, 0),
                Vec::new(),
                &[],
            )
            .unwrap();
        assert_eq!(method.inlined.len(), 1);
        let published = {
            let (mut facts, programs) = vm.fact_watch();
            programs.publish_lane_method(method, &mut facts)
        }
        .unwrap();
        vm.collect_now(&program);
        assert!(
            published.lease().is_some(),
            "a live callee binding survives collection"
        );
        match transition {
            "collection" => {
                // A second publication names a function nothing else reaches: its code
                // roots the callee, so a full collection keeps the locator its guard compares.
                let orphan = vm
                    .heap
                    .alloc_function(vm.heap.function(callee).unwrap().clone());
                targets[call] = Some(crate::vm::engine_types::CallTarget {
                    callee: crate::vm::engine_types::CalleeBinding::Identity(orphan),
                    function: callee_id,
                });
                let method = vm
                    .compile_lane_method(
                        &program,
                        caller_id,
                        &|function, pc| {
                            if function == caller_id {
                                targets
                                    .get(pc as usize)
                                    .copied()
                                    .flatten()
                                    .into_iter()
                                    .collect()
                            } else {
                                Vec::new()
                            }
                        },
                        &|_| (0, 0),
                        Vec::new(),
                        &[],
                    )
                    .unwrap();
                let rooted = {
                    let (mut facts, programs) = vm.fact_watch();
                    programs.publish_lane_method(method, &mut facts)
                }
                .unwrap();
                vm.collect_now(&program);
                assert!(
                    vm.heap.is_live(orphan),
                    "published code keeps the callee its guard names alive"
                );
                assert!(rooted.lease().is_some() && published.lease().is_some());
                let replacement = vm
                    .heap
                    .alloc_function(vm.heap.function(callee).unwrap().clone());
                assert_ne!(
                    replacement, orphan,
                    "a named callee's locator is not reused, so the guard tells the new function apart"
                );
                rooted.retire();
                vm.collect_now(&program);
                assert!(
                    !vm.heap.is_live(orphan),
                    "retiring the code drops its roots"
                );
                assert!(
                    published.lease().is_some(),
                    "an unrelated live binding is retained"
                );
            }
            "realm" => {
                let foreign = vm.create_realm_global(&program).unwrap();
                vm.switch_realm_global(foreign);
                assert!(published.lease().is_none());
            }
            "reset" => {
                vm.initialize(&program).unwrap();
                assert!(published.lease().is_none());
            }
            _ => unreachable!(),
        }
    }
}
