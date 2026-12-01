//! Compiled runtime tests: slots: widening.

use super::*;

#[test]
fn slot_widening_unlinks_compiled_readers_without_releasing_active_code() {
    let program = quench_runtime::Engine::specialize(
        "var receiver={edgeValue:1}; function read(){var n=0;for(var i=0;i<5;i++)n=(n+receiver.edgeValue)|0;return n;} read();",
        "slot-reader-retirement.js").unwrap();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
    quench_runtime::test_support::execute(&mut vm, &program).unwrap();
    vm.programs.enable_js_lane_methods();
    let function = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == "read")
        })
        .unwrap();
    let method = vm
        .compile_lane_method(
            &program,
            function as u32,
            &|_, _| Vec::new(),
            &|_| (0, 0),
            Vec::new(),
            &[],
        )
        .unwrap();
    assert!(
        !method.dependencies.slots.is_empty(),
        "the actual field read must subscribe"
    );
    let published = {
        let (mut facts, programs) = vm.fact_watch();
        programs.publish_lane_method(method, &mut facts)
    }
    .unwrap();
    let active = published.lease().unwrap();
    let weak = Rc::downgrade(&active);
    let receiver_atom = vm.intern_atom("receiver");
    let receiver = vm.own_property(vm.realm.globals, receiver_atom).unwrap();
    let atom = vm.intern_atom("edgeValue");
    let shape = vm.heap_reads().object(receiver).unwrap().shape();
    let slot = vm.shape_slot(shape, atom).unwrap();
    vm.store_property_slot(receiver, slot, Value::integer(2));
    assert!(published.lease().is_some());
    vm.store_property_slot(receiver, slot, Value::number(0.5));
    assert!(
        published.lease().is_none(),
        "widening retires future entry at the write"
    );
    assert_eq!(
        vm.heap_reads()
            .property_get(vm.heap_reads().object(receiver).unwrap(), slot),
        Some(Value::number(0.5))
    );
    assert!(
        weak.upgrade().is_some(),
        "retirement preserves the active code lease"
    );
    drop(active);
    assert!(weak.upgrade().is_none());
}

#[test]
fn native_widening_edges_retire_readers_before_guest_store() {
    for edge in [Edge::Store, Edge::Domain, Edge::Pointer] {
        let (program, mut vm) = widening_program_and_vm();
        let reader = function_named(&program, "read");
        let writer = function_named(&program, "write");
        // merge: HEAD found the register-receiver store (`base: Some`, not strict).
        let store = program
            .function(writer)
            .instructions()
            .find(|i| {
                matches!(
                    quench_runtime::staged::Operation::<u64, ()>::of(*i),
                    Some(quench_runtime::staged::Operation::SetField {
                        base: Some(_),
                        strict: false,
                        ..
                    })
                )
            })
            .unwrap();
        let method = vm
            .compile_lane_method(
                &program,
                reader as u32,
                &|_, _| Vec::new(),
                &|_| (0, 0),
                Vec::new(),
                &[],
            )
            .unwrap();
        assert!(!method.dependencies.slots.is_empty());
        let published = {
            let (mut facts, programs) = vm.fact_watch();
            programs.publish_lane_method(method, &mut facts)
        }
        .unwrap();
        let active = published.lease().unwrap();
        let atom = vm.intern_atom("receiver");
        let receiver = vm.own_property(vm.realm.globals, atom).unwrap();
        let shape = vm.heap_reads().object(receiver).unwrap().shape();
        let slot = vm.shape_slot(shape, store.atom_index()).unwrap();
        let residual = (&program as *const ResidualProgram).addr() as u64;
        let machine = (&mut vm as *mut Vm).addr() as u64;
        // Each edge uses the same live VM/program and exact slot as a native
        // region; rejection must precede the guest store or raw pointer escape.
        let admitted = unsafe {
            match edge {
                Edge::Domain => field_write_admission_in_lane(
                    machine,
                    residual,
                    shape as u64,
                    slot as u64,
                    quench_runtime::typed_ir::SlotType::from_type(
                        quench_runtime::typed_ir::Type::NUMBER,
                    ) as u64,
                ),
                Edge::Store => field_set_in_lane(
                    machine,
                    residual,
                    receiver,
                    store.atom_index() as u64,
                    store.cache_site_index() as u64,
                    Value::number(0.5),
                ),
                Edge::Pointer => u64::from(
                    vm.cached_field_store_pointer(
                        &program,
                        receiver,
                        store.atom_index(),
                        store.cache_site_index(),
                        quench_runtime::typed_ir::Type::NUMBER,
                    )
                    .is_some(),
                ),
            }
        };
        assert_eq!(admitted, 0, "widening must exit before mutation");
        assert!(published.lease().is_none());
        assert_slot_widens_on_next_entry(&mut vm, receiver, shape, slot);
        drop(active);
    }
}

#[test]
fn jit_loop_slots_preserve_widening_and_reentry() {
    let source = concat!(
        "run({count:4096,value:0},1);\n",
        include_str!("../../../../quench-runtime/tests/fixtures/loop-slot-lifetime.js"),
        "\nthrow 42;"
    );
    for typescript in [false, true] {
        let program = if typescript {
            quench_runtime::Engine::specialize_typescript(source, "jit-loop-slots.cts")
        } else {
            quench_runtime::Engine::specialize(source, "jit-loop-slots.cjs")
        }
        .unwrap();
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        vm.set_execution_mode(ExecutionMode::Compiled);
        let error = quench_runtime::test_support::execute(&mut vm, &program).unwrap_err();
        assert_eq!(error.thrown_value(), Some(Value::integer(42)), "{error}");
    }
}

#[test]
fn typed_native_loops_preserve_stores_in_native_only_and_unspecialized_execution() {
    let source = "function tail(node) { while(node.next!==null) { node.mark=node.mark+1; node=node.next; } return node; } const end={next:null,mark:0}; const head={next:end,mark:0}; for(let i=0;i<40;i++) { if(tail(head)!==end) throw 'identity'; } throw head.mark;";
    for specialized in [false, true] {
        let mut program =
            quench_runtime::Engine::specialize(source, "native-loop-store.js").unwrap();
        program.specialized = specialized;
        let native = quench_runtime::NativeJsProgram::compile_eager(program).unwrap();
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        vm.set_execution_mode(ExecutionMode::NativeOnly);
        let error = vm.execute_native_program(&native, true).unwrap_err();
        assert_eq!(error.thrown_value(), Some(Value::number(40.0)));
    }
}
