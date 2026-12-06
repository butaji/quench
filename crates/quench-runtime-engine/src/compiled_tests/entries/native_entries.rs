//! Compiled runtime tests: entries: native entries.

use super::*;

fn other_vm_with_base(source: &str) -> (Vm, usize) {
    let other = semantic_vm(source);
    let other_base = other.heap_reads().object_record_base().unwrap() as usize;
    (other, other_base)
}

fn two_semantic_vms(source: &str) -> (Vm, Vm) {
    (semantic_vm(source), semantic_vm(source))
}

fn assert_program_not_unique<T>(program: &Rc<T>) {
    let mut shared = program.clone();
    assert!(
        Rc::get_mut(&mut shared).is_none(),
        "admitted records cannot be uniquely released"
    );
}

fn assert_released_when_vm_drops<T>(weak: std::rc::Weak<T>, vm: Vm) {
    assert_eq!(weak.strong_count(), 1);
    drop(vm);
    assert!(weak.upgrade().is_none());
}

/// Publishes compiled `code` of a function lowered with `native_entry_signature` to
/// executable memory, and its entry.
#[test]
fn native_object_table_binding_tracks_heap_lifetime() {
    let source = "globalThis.tableProbe=0; throw 7;";
    let mut vm = semantic_vm(source);
    let original = vm.heap_reads().object_record_base().unwrap() as usize;
    let probe = vm.lookup_atom("tableProbe").unwrap();
    let program = vm.program_state.programs.get(ProgramId::MAIN).unwrap();
    assert_binding(&mut vm, original);
    // A normal semantic store may allocate/widen property storage; neither
    // it nor a full collection replaces the record-table reservation.
    vm.set_property(vm.core.realm.globals, probe, Value::number(1.5))
        .unwrap();
    vm.collect_now(&program);
    assert_binding(&mut vm, original);
    assert_eq!(
        vm.own_property(vm.core.realm.globals, probe),
        Some(Value::number(1.5))
    );

    let (mut other, other_base) = other_vm_with_base(source);
    // Reentry in another VM admits that VM's table, without changing the
    // outer activation's admitted base or retaining it for later entries.
    JsStepDispatch::with(
        &mut vm,
        ProgramId::MAIN,
        0,
        0,
        false,
        true,
        |activation, _| {
            assert_binding(&mut other, other_base);
            assert_eq!(activation.object_record_base, original);
        },
    )
    .unwrap();

    reset_realm_binding(&mut vm, &mut other, other_base);
}

#[test]
fn native_activation_owns_metadata_without_retaining_it_between_entries() {
    let vm_source = "throw 7;";
    let (mut first_vm, mut second_vm) = two_semantic_vms(vm_source);
    let weak = JsStepDispatch::with(
        &mut first_vm,
        ProgramId::MAIN,
        0,
        0,
        false,
        true,
        |first, first_vm| {
            let first_program = first_vm
                .program_state
                .programs
                .get(ProgramId::MAIN)
                .unwrap();
            JsStepDispatch::with(
                &mut second_vm,
                ProgramId::MAIN,
                0,
                0,
                false,
                true,
                |second, second_vm| {
                    let second_program = second_vm
                        .program_state
                        .programs
                        .get(ProgramId::MAIN)
                        .unwrap();
                    assert_eq!(first.program_id, second.program_id);
                    assert!(!Rc::ptr_eq(&first_program, &second_program));
                    assert_eq!(first.residual, Rc::as_ptr(&first_program) as usize);
                    assert_eq!(first.body, first_program.function(0) as *const _);
                    assert_ne!(first.body, second.body);
                },
            )
            .unwrap();
            assert_program_not_unique(&first_program);
            Rc::downgrade(&first_program)
        },
    )
    .unwrap();
    // Only the VM owns the program after the native scope returns.
    assert_released_when_vm_drops(weak, first_vm);
}

#[cfg(feature = "native-execution")]
#[test]
fn native_only_rejects_unlinked_roots_before_guest_effects() {
    let program =
        quench_runtime::Engine::specialize("globalThis.effect = 1;", "unlinked.js").unwrap();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
    vm.set_execution_mode(ExecutionMode::NativeOnly);
    let error = quench_runtime::test_support::execute(&mut vm, &program).unwrap_err();
    assert!(error.to_string().contains("native guest code required"));
    let atom = vm.lookup_atom("effect").unwrap();
    assert_eq!(vm.own_property(vm.core.realm.globals, atom), None);
}

#[test]
fn static_semantic_entry_executes_one_store_and_returns_to_native_control() {
    let mut vm = semantic_vm("globalThis.x = 1; globalThis.y = 2;");
    let (pc, instruction) = semantic_instruction(&vm, Op::SetField);
    vm.call_stack.frames[0].registers[usize::from(instruction.register_b())] =
        vm.core.realm.globals;
    let value = Value::number(1.0);
    vm.call_stack.frames[0].registers[usize::from(instruction.register_a())] = value;
    let (status, next, outcome) = invoke_semantic(
        &mut vm,
        pc,
        native_js_operation_entry::<{ Op::SetField as usize }>,
    );
    assert_eq!(status, 0);
    assert_eq!(next, (pc + 1) as u64);
    assert!(outcome.is_none());
    assert_eq!(
        vm.own_property(vm.core.realm.globals, instruction.atom_index()),
        Some(value)
    );
    let y = vm.lookup_atom("y").unwrap();
    assert_eq!(vm.own_property(vm.core.realm.globals, y), None);
}

#[test]
fn native_entry_sampling_is_sparse_and_deterministic() {
    assert!(!native_entry_sample_due(0));
    assert!(!native_entry_sample_due(1));
    assert!(native_entry_sample_due(JIT_NATIVE_ENTRY_SAMPLE_INTERVAL));
    assert!(!native_entry_sample_due(
        JIT_NATIVE_ENTRY_SAMPLE_INTERVAL + 1
    ));
    assert!(native_entry_sample_due(
        JIT_NATIVE_ENTRY_SAMPLE_INTERVAL * 2
    ));
}
