//! Lane region lowering tests: comparisons and numbers.

use super::*;

#[test]
fn comparison_boolean_proofs_survive_branch_joins() {
    let program = quench_runtime::Engine::specialize(
        "function predicate(x){let result;if(x<0)result=x===-1;else result=x===1;if(result)return 7;return 9;}",
        "boolean-join.js").unwrap();
    let unit = caller_unit_without_calls(&program);
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let function = lower_comparison_join(&program, &unit, &*isa);
    let code = compile_native_function(function, &*isa, usize::MAX, CodeMemory::new).unwrap();
    // SAFETY: the lowered function uses the shared lane-entry ABI and only live frame/register storage.
    let entry = unsafe { std::mem::transmute::<*mut u8, super::super::BodyEntry>(code.pointer()) };
    let mut frame = super::super::BodyRunContext::new();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
    frame.dispatch.refresh_object_bases(&vm);
    frame.dispatch.bind_native_storage(&mut vm);
    frame.context.adapter_payload = (&mut frame.dispatch as *mut JsStepDispatch).cast();
    assert_comparison_join_results(entry, &mut frame, &unit);
    assert_recovering_numbers_leave(entry, &mut frame, usize::from(unit.caller_registers));
}

/// The lane unit of a caller that has no call sites to resolve.
fn caller_unit_without_calls(program: &ResidualProgram) -> super::super::lane_unit::Unit {
    super::super::lane_unit::unit(
        &program,
        1,
        program.function(1),
        &|_, _| Vec::new(),
        &|_| None,
    )
    .unwrap()
}

/// The boolean join lowered to its native function, with coverage of the whole body.
fn lower_comparison_join(
    program: &ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> ir::Function {
    let region = lower_request(
        &program,
        1,
        &unit,
        LaneHelpers::Process(&[std::ptr::null(); LaneHelper::COUNT]),
        &[],
        &Default::default(),
        VmFacts::STATIC,
        &[],
        &BTreeMap::new(),
        &[],
        &*isa,
        &NO_ENTRY_FIELDS,
        &[],
        (&[], &[], &[]),
        &[],
        &[],
        Coverage::Full,
        Completion::Body,
        ElementViews::Dense,
        true,
    )
    .unwrap();
    region.function
}

/// Each input of the boolean join returns its branch value natively.
fn assert_comparison_join_results(
    entry: super::super::BodyEntry,
    frame: &mut super::super::BodyRunContext,
    unit: &super::super::lane_unit::Unit,
) {
    for input in [-2.0, -1.0, 0.0, 1.0, 2.0] {
        let mut registers = comparison_framed(usize::from(unit.caller_registers));
        registers[COMPARISON_FRAME] = Value::number(input);
        let window = unsafe { registers.as_mut_ptr().add(COMPARISON_FRAME) };
        let BodyReturn {
            status,
            value: word,
        } = unsafe {
            entry(
                &mut frame.context,
                Value::UNDEFINED.to_bits(),
                0,
                window.cast(),
            )
        };
        assert_eq!(
            status, LANE_BODY_RETURNED,
            "comparison result must continue natively: {input}, stopped at {word}"
        );
        assert_eq!(
            Value::from_bits(word),
            Value::number(if input == -1.0 || input == 1.0 {
                7.0
            } else {
                9.0
            })
        );
    }
}

#[test]
fn native_to_int32_keeps_number_inputs_unboxed_and_misses_exactly() {
    let program = quench_runtime::Engine::specialize(
        "function words(x){x=x|0;return x|0;}",
        "unboxed-word-input.js",
    )
    .unwrap();
    let unit = caller_unit_without_calls(&program);
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let (number_result, function) = lower_int32_region(&program, &unit, &*isa);
    assert_eq!(number_result, Some(NativeNumberResult::Int32));
    assert_int32_results_unboxed(&function);
    let code = compile_native_function(function, &*isa, usize::MAX, CodeMemory::new).unwrap();
    // SAFETY: the region has the lane body ABI and borrows one tagged Number.
    let entry = unsafe { std::mem::transmute::<*mut u8, super::super::BodyEntry>(code.pointer()) };
    assert_int32_samples(entry);
}

/// The lowered `ToInt32` region of a word-conversion caller: its number result and its function.
fn lower_int32_region(
    program: &ResidualProgram,
    unit: &super::super::lane_unit::Unit,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
) -> (Option<NativeNumberResult>, ir::Function) {
    let region = lower_request(
        &program,
        1,
        &unit,
        LaneHelpers::Process(&[std::ptr::null(); LaneHelper::COUNT]),
        &[],
        &Default::default(),
        VmFacts::STATIC,
        &[],
        &BTreeMap::new(),
        &[],
        &*isa,
        &NO_ENTRY_FIELDS,
        &[],
        (&[], &[], &[]),
        &[],
        &[],
        Coverage::Full,
        Completion::Number,
        ElementViews::Dense,
        true,
    )
    .unwrap();
    (region.number_result, region.function)
}

/// No float round trip: every bitcast of the lowered region is an int32 result, not an f64 one.
fn assert_int32_results_unboxed(function: &ir::Function) {
    for instruction in function
        .layout
        .blocks()
        .flat_map(|block| function.layout.block_insts(block))
    {
        if function.dfg.insts[instruction].opcode() == ir::Opcode::Bitcast {
            let result = function.dfg.first_result(instruction);
            assert_ne!(
                function.dfg.value_type(result),
                types::I64,
                "int32 result must not round trip through f64"
            );
        }
    }
}

/// Each sample converts to its unsigned word natively, or misses when it is out of exact range.
fn assert_int32_samples(entry: super::super::BodyEntry) {
    let interrupt = quench_runtime::ExecutionInterrupt::default();
    let mut context = CallContext::interrupt_only(&interrupt);
    for number in int32_samples() {
        let input = [Value::number(number).to_bits()];
        let BodyReturn { status, value: out } =
            unsafe { entry(&mut context, 0, 0, input.as_ptr()) };
        if number.abs() < EXACT_I64_TRUNCATION_LIMIT {
            assert_eq!(status, 0, "{number:?}");
            assert_eq!(
                out,
                u64::from(quench_runtime::value::number_to_u32(number)),
                "{number:?}"
            );
        } else {
            assert_eq!(i64::from(status), NUMBER_ENTRY_MISS, "{number:?}");
            assert_eq!(out, 0, "miss may not publish a result");
        }
        assert_eq!(
            input[0],
            Value::number(number).to_bits(),
            "borrowed Number is never canonicalized in place"
        );
    }
}

#[test]
fn a_masked_index_reads_the_element_it_names_whatever_the_array_length() {
    // `i & 255` is at most 255: a 256-element array proves every access at the loop's entry, and a
    // 16-element one fails that entry compare on every entry. Its loop runs interpreted, not wrong.
    let source = r#"
        function sum(arr, n) { let a = 0; for (let i = 0; i < n; i++) { a = (a + arr[i & 255].v) | 0; } return a; }
        const big = []; for (let i = 0; i < 256; i++) big.push({ v: i });
        const small = []; for (let i = 0; i < 16; i++) small.push({ v: i });
        for (let warm = 0; warm < 96; warm++) { sum(big, 256); sum(small, 10); }
        if (sum(big, 256) !== 32640) throw 'big';
        if (sum(big, 300) !== 33586) throw 'wrapped';
        if (sum(small, 10) !== 45) throw 'small';
        if (sum(small, 0) !== 0) throw 'empty';
        throw 42;
    "#;
    let source = format!(
        "(function(exports,require,module,__filename,__dirname){{{source}}})(undefined,undefined,undefined,undefined,undefined);"
    );
    let program = quench_runtime::Engine::specialize(&source, "masked-index.cjs").unwrap();
    for mode in [
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::ExecutionMode::Compiled,
    ] {
        let mut vm =
            quench_runtime::test_support::vm(quench_runtime::test_host::TestHost::default());
        vm.set_execution_mode(mode);
        #[cfg(not(quench_profiled))]
        vm.programs.enable_js_jit_diagnostics();
        vm.programs.enable_js_lane_methods();
        let error = quench_runtime::test_support::execute(&mut vm, &program).unwrap_err();
        assert_eq!(
            error.thrown_value(),
            Some(Value::integer(42)),
            "{mode:?}: {error}"
        );
    }
}
