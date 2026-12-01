//! Compiled-tier regressions: entries.

use super::*;

unsafe extern "C" fn nested_outer_entry(
    context: *mut CallContext,
    _: u64,
    _: u64,
    arguments: *const u64,
    out: *mut u64,
) -> u32 {
    // Only borrowed raw inputs live across the poll: recovery skips no destructor.
    let inputs = unsafe { std::slice::from_raw_parts(arguments, 4) };
    let vm = unsafe { &mut *(inputs[0] as *mut Vm) };
    let method = unsafe { &*(inputs[1] as *const LaneMethod) };
    let program = unsafe { &*(inputs[2] as *const ResidualProgram) };
    let registers = inputs[3] as *mut Value;
    let result = vm.run_nested_lane_method(
        method,
        ProgramId::MAIN,
        program,
        registers,
        Value::DELETED,
        std::ptr::null(),
        std::ptr::null_mut(),
    );
    let LaneExit::Returned { value, .. } = result else {
        return NATIVE_JS_STOPPED;
    };
    unsafe {
        out.write(value.to_bits());
    }
    vm.execution_interrupt.request_termination();
    // The restored outer landing must own this fault, after the inner landing died.
    let poll = unsafe { (*context).poll_start as *const std::sync::atomic::AtomicBool };
    unsafe {
        (*poll).load(std::sync::atomic::Ordering::Acquire);
    }
    0
}

/// The binding fields a nested entry must borrow from the outer frame, not replace.
fn binding_fields(frame: *mut BodyRunContext) -> impl PartialEq + std::fmt::Debug {
    unsafe {
        let context = &(*frame).context;
        (
            context.stack_limit,
            context.entry_stack,
            context.interrupt,
            context.adapter_payload,
            context.poll_start,
            context.poll_end,
            context.interrupt_owner,
        )
    }
}

#[test]
#[allow(dangerous_implicit_autorefs)] // the test reads and restores the frame header through its raw pointer
fn nested_lane_entry_restores_outer_fault_binding() {
    if !FAULT_POLL_SUPPORTED {
        return;
    }
    let program = quench_runtime::Engine::specialize(
        "function count(n){n=n|0;let sum=0;for(let i=0;i<n;i=(i+1)|0)sum=(sum+1)|0;return sum;}",
        "nested-poll-binding.js",
    )
    .unwrap();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
    let method = vm
        .compile_lane_method(
            &program,
            1,
            &|_, _| Vec::new(),
            &|_| (0, 0),
            Vec::new(),
            &[],
        )
        .expect("polling lane body");
    assert!(method.fault_poll);
    let frame = frame_in_lane();
    // The real outer landing must survive an inner trampoline overwriting it.
    // This sentinel is never entered: the inner entry installs its own landing.
    let outer_landing = (&program as *const ResidualProgram).addr();
    let original_landing =
        unsafe { std::mem::replace(&mut (*frame).context.entry_stack, outer_landing) };
    // These outer program inputs are never dereferenced by the nested body:
    // entry must replace them, then restore them before returning to the caller.
    let original_program = unsafe {
        (
            (*frame).dispatch.program_id,
            (*frame).dispatch.field_entries,
        )
    };
    let outer_program = (
        ProgramId::from_raw(1),
        (&program as *const ResidualProgram).addr(),
    );
    unsafe {
        (
            (*frame).dispatch.program_id,
            (*frame).dispatch.field_entries,
        ) = outer_program;
    }
    let before = binding_fields(frame);
    let mut registers = vec![Value::number(7.0); usize::from(method.caller_registers)];
    let result = vm.run_nested_lane_method(
        &method,
        ProgramId::MAIN,
        &program,
        registers.as_mut_ptr(),
        Value::DELETED,
        std::ptr::null(),
        std::ptr::null_mut(),
    );
    assert!(matches!(result, LaneExit::Returned { value, .. } if value == Value::number(7.0)));
    assert_outer_binding_kept(frame, before, outer_program);
    unsafe {
        (
            (*frame).dispatch.program_id,
            (*frame).dispatch.field_entries,
        ) = original_program;
        (*frame).context.entry_stack = original_landing;
    }

    enter_nested_under_poll_page(&mut vm, &method, &program, &mut registers, frame);
}

/// Checks that a nested entry left the outer frame's native recovery binding and program table as
/// they were before it ran.
fn assert_outer_binding_kept<B: PartialEq + std::fmt::Debug>(
    frame: *mut BodyRunContext,
    before: B,
    outer_program: (ProgramId, usize),
) {
    assert_eq!(
        before,
        binding_fields(frame),
        "outer native recovery binding is borrowed, not replaced"
    );
    assert_eq!(
        unsafe {
            (
                (*frame).dispatch.program_id,
                (*frame).dispatch.field_entries,
            )
        },
        outer_program,
        "the nested entry must restore the outer program's field table"
    );
}

/// Enters the polling nested body under the outer frame's native binding with an owned poll page,
/// and checks that it returns the register value it was given.
fn enter_nested_under_poll_page(
    vm: &mut Vm,
    method: &LaneMethod,
    program: &ResidualProgram,
    registers: &mut Vec<Value>,
    frame: *mut BodyRunContext,
) {
    let inputs = [
        &mut *vm as *mut _ as u64,
        method as *const _ as u64,
        program as *const _ as u64,
        registers.as_mut_ptr() as u64,
    ];
    let page = native_poll_page(&vm.execution_interrupt).expect("owned poll page");
    let context = unsafe { &mut (*frame).context };
    context.bind_native_adapter(
        context.adapter_payload,
        vm.execution_interrupt.attention_flag(),
        Some(page),
    );
    let mut out = 0;
    let status =
        unsafe { enter_wasm(context, 0, 0, inputs.as_ptr(), &mut out, nested_outer_entry) };
    assert_eq!(i64::from(status), TERMINATED_STATUS);
    assert_eq!(Value::from_bits(out), Value::number(7.0));
}

#[test]
fn numeric_jit_shared_entry_observes_live_termination() {
    use std::{sync::mpsc, thread, time::Duration};
    const TIMEOUT: Duration = Duration::from_secs(5);
    fn started(
        context: &mut quench_runtime::NativeContext<'_>,
        _: quench_runtime::RootId,
        _: &[quench_runtime::RootId],
    ) -> Result<quench_runtime::RootId, quench_runtime::RootedError> {
        context
            .host_as::<quench_runtime::test_host::TestHost>()
            .state::<mpsc::Sender<()>>()
            .send(())
            .unwrap();
        Ok(context.undefined())
    }
    let (ready, entered) = mpsc::channel::<()>();
    let (send_handle, receive_handle) = mpsc::channel();
    let (complete, finished) = mpsc::channel();
    let worker = thread::Builder::new()
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(move || {
            let program = quench_runtime::Engine::specialize(
                r#"
                function spin(n){let x=1;for(let i=0;i<n;i=(i+1)|0)x=x^(x<<13);return x;}
                for(let warm=0;warm<64;warm++)spin(1);
                started();spin(Infinity);
            "#,
                "numeric-jit-interrupt.js",
            )
            .unwrap();
            let host = quench_runtime::test_host::TestHost::default()
                .with_natives(quench_runtime::host_functions![global "started" (0) => started])
                .with_state(Rc::new(ready));
            let mut vm = quench_runtime::test_support::vm(host);
            vm.set_execution_mode(ExecutionMode::Compiled);
            send_handle.send(vm.execution_interrupt.clone()).unwrap();
            let budget = quench_runtime::stack::GuestCallGuard::remaining();
            let error = quench_runtime::test_support::execute(&mut vm, &program).unwrap_err();
            assert!(error.is_execution_terminated(), "{error}");
            assert_eq!(quench_runtime::stack::GuestCallGuard::remaining(), budget);
            let Some(quench_runtime::vm::program_store::JsTierState::Compiled(native)) =
                vm.programs.js_tier(ProgramId::MAIN, 1)
            else {
                panic!("numeric function must compile");
            };
            #[cfg(not(quench_profiled))]
            assert!(native.native_entries() > 0);
            complete.send(()).unwrap();
        })
        .unwrap();
    let handle = receive_handle.recv_timeout(TIMEOUT).unwrap();
    entered.recv_timeout(TIMEOUT).unwrap();
    thread::sleep(Duration::from_millis(20));
    handle.request_termination();
    finished
        .recv_timeout(TIMEOUT)
        .expect("shared numeric JIT loop must observe live cancellation");
    worker.join().unwrap();
}

fn reset_realm_binding(vm: &mut Vm, other: &mut Vm, other_base: usize) {
    // Realm initialization destroys the old heap reservation. Rebuild the
    // caller frame as semantic_program does, then admit the current table;
    // allocators may reuse the address, so pointer inequality is no proof.
    let program = vm.programs.get(ProgramId::MAIN).unwrap();
    vm.initialize_for_snapshot(&program).unwrap();
    let current = vm.programs.get(ProgramId::MAIN).unwrap();
    let body = current.function(0);
    let mut frame = Box::new(Frame::empty(ProgramId::MAIN, 0));
    frame
        .registers
        .resize(usize::from(body.registers), Value::UNDEFINED);
    frame
        .locals
        .resize(usize::from(body.locals), Value::UNDEFINED);
    frame.initialized_registers = frame.registers.len();
    vm.frames.push(frame);
    vm.active_registers = vm.frames[0].registers.as_mut_ptr();
    let reset_base = vm.heap_reads().object_record_base().unwrap() as usize;
    assert_binding(vm, reset_base);
    assert_binding(other, other_base);
}

fn assert_binding(vm: &mut Vm, expected: usize) {
    JsStepDispatch::with(vm, ProgramId::MAIN, 0, 0, false, true, |activation, vm| {
        assert_ne!(expected, 0);
        assert_eq!(activation.object_record_base, expected);
        assert_eq!(
            vm.heap_reads().object_record_base().unwrap() as usize,
            expected
        );
    })
    .unwrap();
}

/// Publishes compiled `code` of a function lowered with `native_entry_signature` to
/// executable memory, and its entry.
#[test]
fn native_object_table_binding_tracks_heap_lifetime() {
    let source = "globalThis.tableProbe=0; throw 7;";
    let mut vm = semantic_vm(source);
    let original = vm.heap_reads().object_record_base().unwrap() as usize;
    let probe = vm.lookup_atom("tableProbe").unwrap();
    let program = vm.programs.get(ProgramId::MAIN).unwrap();
    assert_binding(&mut vm, original);
    // A normal semantic store may allocate/widen property storage; neither
    // it nor a full collection replaces the record-table reservation.
    vm.set_property(vm.realm.globals, probe, Value::number(1.5))
        .unwrap();
    vm.collect_now(&program);
    assert_binding(&mut vm, original);
    assert_eq!(
        vm.own_property(vm.realm.globals, probe),
        Some(Value::number(1.5))
    );

    let mut other = semantic_vm(source);
    let other_base = other.heap_reads().object_record_base().unwrap() as usize;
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
    let mut first_vm = semantic_vm(vm_source);
    let mut second_vm = semantic_vm(vm_source);
    let weak = JsStepDispatch::with(
        &mut first_vm,
        ProgramId::MAIN,
        0,
        0,
        false,
        true,
        |first, first_vm| {
            let first_program = first_vm.programs.get(ProgramId::MAIN).unwrap();
            JsStepDispatch::with(
                &mut second_vm,
                ProgramId::MAIN,
                0,
                0,
                false,
                true,
                |second, second_vm| {
                    let second_program = second_vm.programs.get(ProgramId::MAIN).unwrap();
                    assert_eq!(first.program_id, second.program_id);
                    assert!(!Rc::ptr_eq(&first_program, &second_program));
                    assert_eq!(first.residual, Rc::as_ptr(&first_program) as usize);
                    assert_eq!(first.body, first_program.function(0) as *const _);
                    assert_ne!(first.body, second.body);
                },
            )
            .unwrap();
            let mut shared = first_program.clone();
            assert!(
                Rc::get_mut(&mut shared).is_none(),
                "admitted records cannot be uniquely released"
            );
            Rc::downgrade(&first_program)
        },
    )
    .unwrap();
    // Only the VM owns the program after the native scope returns.
    assert_eq!(weak.strong_count(), 1);
    drop(first_vm);
    assert!(weak.upgrade().is_none());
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
    assert_eq!(vm.own_property(vm.realm.globals, atom), None);
}

#[test]
fn static_semantic_entry_executes_one_store_and_returns_to_native_control() {
    let mut vm = semantic_vm("globalThis.x = 1; globalThis.y = 2;");
    let (pc, instruction) = semantic_instruction(&vm, Op::SetField);
    vm.frames[0].registers[usize::from(instruction.register_b())] = vm.realm.globals;
    let value = Value::number(1.0);
    vm.frames[0].registers[usize::from(instruction.register_a())] = value;
    let (status, next, outcome) = invoke_semantic(
        &mut vm,
        pc,
        native_js_operation_entry::<{ Op::SetField as usize }>,
    );
    assert_eq!(status, 0);
    assert_eq!(next, (pc + 1) as u64);
    assert!(outcome.is_none());
    assert_eq!(
        vm.own_property(vm.realm.globals, instruction.atom_index()),
        Some(value)
    );
    let y = vm.lookup_atom("y").unwrap();
    assert_eq!(vm.own_property(vm.realm.globals, y), None);
}

#[test]
fn static_semantic_entry_rejects_mismatched_or_invalid_opcodes_before_effects() {
    let mut vm = semantic_vm("globalThis.x = 1;");
    let (pc, _) = semantic_instruction(&vm, Op::SetField);
    let before = vm.frames[0].registers.clone();
    for entry in [
        native_js_operation_entry::<{ Op::LoadConst as usize }>,
        native_js_operation_entry::<{ Op::COUNT }>,
        native_js_operation_entry::<{ usize::MAX }>,
    ] {
        let (status, _, outcome) = invoke_semantic(&mut vm, pc, entry);
        assert_eq!(
            status,
            i64::from(LANE_BODY_THREW),
            "a semantic stop is the body's own exception"
        );
        assert!(outcome.is_none());
        assert!(vm.lane_completion.take_raised().is_some());
        assert_eq!(vm.frames[0].registers[..], before[..]);
    }
}

#[test]
fn static_semantic_entry_admits_wide_opcodes_without_decoding_source_operands() {
    let mut program =
        quench_runtime::Engine::specialize("throw 7;", "wide-semantic-entry.js").unwrap();
    let body = &mut program.functions[0];
    let pc = body
        .instructions()
        .position(|instruction| quench_runtime::staged::Operation::<u64, ()>::is_throw(instruction))
        .unwrap();
    let instruction = body.widened(body.code[pc]);
    let wide_index = body.wide.len();
    body.wide.push(instruction);
    body.code[pc] = quench_runtime::bytecode::Instr::wide(wide_index).unwrap();
    let mut vm = semantic_program(program);
    vm.frames[0].registers[usize::from(instruction.register_a())] = Value::number(7.0);
    let (status, _, _) = invoke_semantic(
        &mut vm,
        pc,
        native_js_operation_entry::<{ Op::SetField as usize }>,
    );
    assert_eq!(status, i64::from(LANE_BODY_THREW));
    assert!(vm.lane_completion.take_raised().is_some());
    assert_eq!(
        vm.frames[0].registers[usize::from(instruction.register_a())],
        Value::number(7.0)
    );
    let (status, _, _) = invoke_semantic(
        &mut vm,
        pc,
        native_js_operation_entry::<{ Op::Throw as usize }>,
    );
    assert_eq!(status, i64::from(LANE_BODY_THREW));
    assert_eq!(raise_site_parts(vm.lane_raise_site).1 as usize, pc);
    let error = vm
        .lane_completion
        .take_raised()
        .expect("wide Throw must stop with its original value");
    assert_eq!(error.thrown_value(), Some(Value::number(7.0)));
}

#[test]
fn static_semantic_entry_preserves_thrown_value_and_exact_pc() {
    let mut vm = semantic_vm("throw 7;");
    let (pc, instruction) = semantic_instruction(&vm, Op::Throw);
    let value = Value::number(7.0);
    vm.frames[0].registers[usize::from(instruction.register_a())] = value;
    let (status, _, outcome) = invoke_semantic(
        &mut vm,
        pc,
        native_js_operation_entry::<{ Op::Throw as usize }>,
    );
    assert_eq!(status, i64::from(LANE_BODY_THREW));
    assert!(outcome.is_none());
    assert_eq!(raise_site_parts(vm.lane_raise_site).1 as usize, pc);
    let error = vm
        .lane_completion
        .take_raised()
        .expect("semantic throw must be abrupt");
    assert_eq!(error.thrown_value(), Some(value));
}

#[test]
fn static_semantic_entry_checks_termination_before_guest_effects() {
    let mut vm = semantic_vm("globalThis.x = 1;");
    let (pc, instruction) = semantic_instruction(&vm, Op::SetField);
    vm.frames[0].registers[usize::from(instruction.register_b())] = vm.realm.globals;
    vm.frames[0].registers[usize::from(instruction.register_a())] = Value::number(1.0);
    vm.execution_interrupt.request_termination();
    let (status, _, outcome) = invoke_semantic(
        &mut vm,
        pc,
        native_js_operation_entry::<{ Op::SetField as usize }>,
    );
    assert_eq!(
        status,
        i64::from(quench_bjit::call_record::TERMINATED_STATUS),
        "terminated entry must stop"
    );
    assert!(outcome.is_none());
    assert_eq!(
        vm.own_property(vm.realm.globals, instruction.atom_index()),
        None
    );
}

#[test]
fn per_import_callout_counts_use_function_indices_and_escape_json_names() {
    let names = vec![
        (0, 2, "env".to_owned(), "copy\"fast".to_owned()),
        (1, 5, "host\\api".to_owned(), "line\nfeed".to_owned()),
    ];
    let counters = [std::cell::Cell::new(0), std::cell::Cell::new(0)];
    // SAFETY: the pointer covers both initialized counters for their
    // entire use below.
    unsafe {
        note_import_callout_target(counters.as_ptr(), counters.len(), 1);
        note_import_callout_target(counters.as_ptr(), counters.len(), 1);
        note_import_callout_target(counters.as_ptr(), counters.len(), 99);
    }
    assert_eq!(counters[0].get(), 0);
    assert_eq!(counters[1].get(), 2);
    assert_eq!(
        quench_runtime::vm::engine_types::format_import_callout_targets(&names, &counters),
        "{\"function\":1,\"import_index\":5,\"module\":\"host\\\\api\",\"name\":\"line\\nfeed\",\"count\":2}"
    );
    assert_eq!(
        quench_runtime::vm::engine_types::json_string("\u{1}\t"),
        "\"\\u0001\\t\""
    );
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

#[test]
fn root_only_jit_defaults_to_none_and_accepts_explicit_opt_level() {
    assert_eq!(parse_jit_root_opt_level(true, None), Ok("none"));
    assert_eq!(parse_jit_root_opt_level(false, None), Ok("speed"));
    assert_eq!(parse_jit_root_opt_level(true, Some("none")), Ok("none"));
    assert_eq!(parse_jit_root_opt_level(true, Some("speed")), Ok("speed"));
    assert_eq!(
        parse_jit_root_opt_level(true, Some("speed_and_size")),
        Ok("speed_and_size")
    );
    assert_eq!(parse_jit_root_opt_level(true, Some("invalid")), Err(()));
}
