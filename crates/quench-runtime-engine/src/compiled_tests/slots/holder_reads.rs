//! Compiled runtime tests: slots: holder reads.

use super::*;

// SAFETY: this function performs integer address arithmetic only and
// never dereferences the synthetic arena or returned address.
fn bound_field_entry(memory: &CodeMemory) -> unsafe extern "C" fn(u64, u64, u64, u64) -> u64 {
    unsafe {
        std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64, u64, u64) -> u64>(
            memory.pointer(),
        )
    }
}


#[test]
fn nullable_slot_observations_keep_checks_across_execution_tiers() {
    quench_runtime::test_support::on_compile_stack(|| {
        let source =
            include_str!("../../../../quench-runtime/tests/fixtures/nullable-slot-writes.js");
        let program =
            quench_runtime::Engine::specialize(source, "nullable-slot-writes.js").unwrap();
        let native = quench_runtime::NativeJsProgram::compile_eager(program.clone()).unwrap();
        for mode in [
            ExecutionMode::Interpreted,
            ExecutionMode::Compiled,
            ExecutionMode::NativeOnly,
        ] {
            let mut vm =
                quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
            vm.programs.enable_js_lane_methods();
            vm.set_execution_mode(mode);
            if mode == ExecutionMode::NativeOnly {
                vm.execute_native_program(&native, true).unwrap();
            } else {
                quench_runtime::test_support::execute(&mut vm, &program).unwrap();
            }
            let atom = vm.lookup_atom("answer").unwrap();
            // Local Node oracle: 3000 warm writes, 12 widening cases, 64 later writes.
            assert_eq!(
                vm.own_property(vm.realm.globals, atom),
                Some(Value::integer(3076))
            );
        }
    });
}


#[test]
fn activation_admits_only_authoritative_this_and_dense_function_captures() {
    let mut vm = semantic_vm("throw 7;");
    let receiver = vm.object();
    assert_authoritative_this_slot_is_null(&mut vm, receiver);
    assert_capture_slot_points_at_this(&mut vm);
    assert_cleared_root_hides_captures(&mut vm);
}

fn assert_authoritative_this_slot_is_null(vm: &mut Vm, receiver: Value) {
    vm.frames[0].this = receiver;
    vm.frames[0].fixed_this = false;
    JsStepDispatch::with(vm, ProgramId::MAIN, 0, 0, false, true, |activation, _| {
        assert!(activation.fixed_this_slot.is_null());
    })
    .unwrap();
}

fn assert_capture_slot_points_at_this(vm: &mut Vm) {
    vm.frames[0].fixed_this = true;
    let slots = quench_runtime::tier_surface::EnvironmentSlots::from(vec![Value::number(7.0)]);
    vm.frames[0].capture_cache = quench_runtime::vm::CaptureCache {
        env: vm.frames[0].env,
        captured: vm.frames[0].captured,
        epoch: vm.cache_epochs.gc,
        slots: &slots,
        root: None,
    };
    JsStepDispatch::with(vm, ProgramId::MAIN, 0, 0, false, true, |activation, vm| {
        assert_eq!(
            activation.fixed_this_slot,
            &vm.frames[0].this as *const Value
        );
        assert!(quench_bjit::shared_words::capture_values(activation.captures_word()) != 0);
    })
    .unwrap();
}

fn assert_cleared_root_hides_captures(vm: &mut Vm) {
    vm.frames[0].capture_cache.root = Some(Some(ProgramId::MAIN.raw()));
    JsStepDispatch::with(vm, ProgramId::MAIN, 0, 0, false, true, |activation, _| {
        assert_eq!(
            quench_bjit::shared_words::capture_values(activation.captures_word()),
            0
        );
    })
    .unwrap();
}
