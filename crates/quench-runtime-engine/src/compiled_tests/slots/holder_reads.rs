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
fn bound_field_arena_preserves_slot_bounds() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for bound in [false, true] {
        let native = bound_field_function(&*isa, bound);
        let memory = compile_native_function(native, &*isa, usize::MAX, CodeMemory::new).unwrap();
        let run = bound_field_entry(&memory);
        let width = quench_runtime::tier_surface::NATIVE_OBJECT_LAYOUT.property_value_size as u64;
        let base = width;
        for (length, storage, slot) in [
            (0, 0, 0),
            (1, 0, 0),
            (1, 0, 1),
            (1, 0, 2),
            (3, 1, 1),
            (3, 2, 1),
            (u64::from(u32::MAX), u64::from(u32::MAX), 0),
            (
                u64::from(u32::MAX) + u64::from(u16::MAX) + 1,
                u64::from(u32::MAX),
                u64::from(u16::MAX),
            ),
        ] {
            let expected = if storage + slot < length {
                base + (storage + slot) * width
            } else {
                Value::DELETED.to_bits()
            };
            assert_eq!(
                unsafe { run(base, length, storage, slot) },
                expected,
                "bound={bound}, length={length}, storage={storage}, slot={slot}"
            );
        }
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
fn native_holder_read_does_not_require_receiver_arena_storage() {
    for (source, inline_holder) in [
        (
            "function read(o){return o.method;} function Box(){} Box.prototype.method=42; Box.prototype.pad=0; globalThis.box=new Box(); box.own=1; read(box);",
            false,
        ),
        (
            "function read(o){return o.method;} function Box(){} Box.prototype.method=42; globalThis.box=new Box(); box.own=1; read(box);",
            true,
        ),
    ] {
        let program = quench_runtime::Engine::specialize(source, "packed-holder.js").unwrap();
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        quench_runtime::test_support::execute(&mut vm, &program).unwrap();
        let atom = vm.lookup_atom("box").unwrap();
        let receiver = vm.own_property(vm.realm.globals, atom).unwrap();
        assert!(
            vm.heap_reads()
                .object(receiver)
                .unwrap()
                .inline_properties()
                .is_some()
        );
        let (cache, site) = assert_holder_field_cache(&vm, receiver, inline_holder);
        assert_native_holder_read(&vm, receiver, cache, site);
    }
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
