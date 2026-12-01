//! Compiled-tier regressions: isa lowering.

use super::*;

#[cfg(target_arch = "aarch64")]
use quench_runtime::vm::operations::NumberBitwise;

#[test]
fn native_narrow_store_encoding_matches_shared_values() {
    use quench_runtime::value::NarrowLayout as N;
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature.params.push(AbiParam::new(types::I64));
    signature.returns.push(AbiParam::new(types::I64));
    let mut function = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let value = builder.block_params(entry)[0];
    let mut stage = object_slots::Emit {
        builder: &mut builder,
        property_values: None,
        gate: None,
        payload: None,
    };
    let encoded =
        quench_runtime::staged::narrow::narrow_form(&mut stage, value, typed_ir::Type::ANY);
    builder.ins().return_(&[encoded]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    let memory = compile_native_function(function, &*isa, usize::MAX, CodeMemory::new).unwrap();
    // SAFETY: the generated function accepts and returns a single u64.
    let encode: unsafe extern "C" fn(u64) -> u64 = unsafe { std::mem::transmute(memory.pointer()) };
    let limit = 1_i32 << (N::INTEGER_BITS - 1);
    let mut values = vec![
        Value::NULL,
        Value::UNDEFINED,
        Value::TRUE,
        Value::DELETED,
        Value::heap(0),
        Value::direct_string(0),
        Value::number(-0.0),
        Value::number(1.5),
        Value::number(f64::NAN),
    ];
    values.extend(
        [
            i32::MIN,
            -limit - 1,
            -limit,
            -1,
            0,
            1,
            limit - 1,
            limit,
            i32::MAX,
        ]
        .map(Value::integer),
    );
    values.extend(
        [0, 1, (1 << N::INDEX_BITS) - 1, 1 << N::INDEX_BITS, u32::MAX].map(Value::direct_object),
    );
    for value in values {
        let expected = value.to_narrow().map_or(u64::MAX, u64::from);
        assert_eq!(unsafe { encode(value.to_bits()) }, expected, "{value:?}");
    }
}

#[test]
fn native_narrow_decoder_matches_value_bits() {
    use quench_runtime::value::NarrowLayout as N;
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature.params.push(AbiParam::new(types::I32));
    signature.returns.push(AbiParam::new(types::I64));
    let mut function = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let narrow = builder.block_params(entry)[0];
    let done = builder.create_block();
    let result = builder.append_block_param(done, types::I64);
    let table = process_narrow_table(&mut builder);
    emit_narrow_read(&mut builder, narrow, table, done);
    builder.switch_to_block(done);
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    let memory = compile_native_function(function, &*isa, usize::MAX, CodeMemory::new).unwrap();
    // SAFETY: the function above accepts one u32 and returns its decoded u64.
    let decode: unsafe extern "C" fn(u32) -> u64 = unsafe { std::mem::transmute(memory.pointer()) };
    let indices = [0, 1, (1 << N::INTEGER_BITS) - 1, u32::MAX];
    for code in 0..=N::CODE_MASK {
        for index in indices {
            let narrow = (index << N::INDEX_SHIFT) | (code << N::CODE_SHIFT);
            assert_eq!(
                unsafe { decode(narrow) },
                Value::from_narrow(narrow).to_bits()
            );
        }
    }
    let half = 1_i32 << (N::INTEGER_BITS - 1);
    for integer in [
        i32::MIN,
        -half,
        -half + 1,
        -1,
        0,
        1,
        half - 1,
        half,
        i32::MAX,
    ] {
        let narrow = ((integer as u32) << N::CODE_SHIFT) | N::INTEGER_FLAG;
        assert_eq!(
            unsafe { decode(narrow) },
            Value::from_narrow(narrow).to_bits()
        );
    }
}

#[cfg(target_arch = "aarch64")]
#[path = "isa_lowering/logical_shift.rs"]
mod logical_shift;

#[test]
fn private_store_commits_preserve_overlapping_bytes_and_zero_trips() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    const BYTE_XOR: u8 = 7;
    const BYTE_OFFSET: usize = 1;
    let function = private_store_function(&*isa, BYTE_XOR, BYTE_OFFSET);
    let mut compiler = cranelift_codegen::Context::for_function(function);
    let code = compiler.compile(&*isa, &mut Default::default()).unwrap();
    let memory = CodeMemory::new(code.buffer.data()).unwrap();
    compiler.compute_cfg();
    compiler.compute_domtree();
    compiler.compute_loop_analysis();
    assert!(
        !compiler
            .func
            .layout
            .blocks()
            .filter(|block| compiler.loop_analysis.innermost_loop(*block).is_some())
            .flat_map(|block| compiler.func.layout.block_insts(block))
            .any(|inst| compiler.func.dfg.insts[inst].opcode().can_store()),
        "{}",
        compiler.func
    );
    // SAFETY: the verified signature receives an aligned, live word and a count.
    let run: unsafe extern "C" fn(*mut u64, u64) = unsafe { std::mem::transmute(memory.pointer()) };
    const SENTINEL: u64 = 0x9182_7364_5546_3728;
    for count in [0, 1, 2, 17, 257] {
        let mut actual = SENTINEL;
        let mut expected = SENTINEL.to_ne_bytes();
        if count != 0 {
            expected[..size_of::<u32>()].copy_from_slice(&1_u32.to_ne_bytes());
            expected[BYTE_OFFSET] = 1 ^ BYTE_XOR;
        }
        unsafe {
            run(&mut actual, count);
        }
        assert_eq!(actual.to_ne_bytes(), expected, "count={count}");
    }
}

/// Stores the low word and the xored low byte of `count` at `address`, and marks both stores private.
fn push_private_stores(
    builder: &mut FunctionBuilder<'_>,
    count: ir::Value,
    address: ir::Value,
    byte_xor: u8,
    byte_offset: usize,
) {
    let word = builder.ins().ireduce(types::I32, count);
    let first = builder
        .ins()
        .store(MemFlagsData::trusted(), word, address, 0);
    let byte = builder.ins().ireduce(types::I8, count);
    let byte = builder.ins().bxor_imm_u(byte, i64::from(byte_xor));
    let second = builder
        .ins()
        .store(MemFlagsData::trusted(), byte, address, byte_offset as i32);
    builder.func.private_stores.extend([first, second]);
}

/// A loop over a block parameter count: each trip stores a word and a byte into the first argument,
/// both marked private, so the loop's stores must commit once each on exit.
fn private_store_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    byte_xor: u8,
    byte_offset: usize,
) -> ir::Function {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 2]);
    let mut function = ir::Function::with_name_signature(
        UserFuncName::testcase("private_store_commit"),
        signature,
    );
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    let body = builder.create_block();
    let exit = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    let count = builder.append_block_param(body, types::I64);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    builder
        .ins()
        .brif(args[1], body, &[args[1].into()], exit, &[]);
    builder.switch_to_block(body);
    push_private_stores(&mut builder, count, args[0], byte_xor, byte_offset);
    let next = builder.ins().iadd_imm_s(count, -1);
    builder.ins().brif(next, body, &[next.into()], exit, &[]);
    builder.switch_to_block(exit);
    builder.ins().return_(&[]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}

#[test]
fn conditional_xor_masks_preserve_integer_words_and_bit_positions() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for ty in [types::I8, types::I16, types::I32, types::I64] {
        let word = u64::MAX >> (u64::BITS - ty.bits());
        let sign = 1_u64 << (ty.bits() - 1);
        for tested in (0..ty.bits()).map(|bit| 1_u64 << bit).chain([0, word]) {
            for invert in [false, true] {
                for comparison in [None, Some(IntCC::Equal), Some(IntCC::NotEqual)] {
                    for factored in [false, true] {
                        let function = conditional_xor_function(
                            &*isa, ty, tested, invert, comparison, factored,
                        );
                        let mut compiler = cranelift_codegen::Context::for_function(function);
                        compiler.compile(&*isa, &mut Default::default()).unwrap();
                        if tested.is_power_of_two() {
                            assert_no_select(&compiler, ty, tested, invert);
                        }
                        let (_memory, run) = load_three_word_function(&compiler);
                        assert_conditional_xor_results(
                            run,
                            ConditionalXor {
                                ty,
                                tested,
                                invert,
                                comparison,
                                factored,
                                word,
                                sign,
                            },
                        );
                    }
                }
            }
        }
    }
}

/// The parameters of one conditional-xor function: its word type, the bits it tests, and its shape.
#[derive(Clone, Copy)]
struct ConditionalXor {
    ty: ir::Type,
    tested: u64,
    invert: bool,
    comparison: Option<IntCC>,
    factored: bool,
    word: u64,
    sign: u64,
}

/// The function of one conditional xor over three words: the condition is the tested bits of its
/// first argument, optionally compared with zero, and selects between the xor and the unchanged word.
fn conditional_xor_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
    tested: u64,
    invert: bool,
    comparison: Option<IntCC>,
    factored: bool,
) -> ir::Function {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 3]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut function =
        ir::Function::with_name_signature(UserFuncName::testcase("conditional_xor"), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    let values: Vec<_> = args
        .into_iter()
        .map(|value| at_width(&mut builder, ty, value))
        .collect();
    let condition = builder.ins().band_imm_u(values[0], tested as i64);
    let condition = comparison.map_or(condition, |cc| builder.ins().icmp_imm_u(cc, condition, 0));
    let result = conditional_xor_result(&mut builder, ty, condition, &values, factored, invert);
    let result = if ty == types::I64 {
        result
    } else {
        builder.ins().uextend(types::I64, result)
    };
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}

/// The selected word of a conditional xor: the xor of the base and the source, or the base, chosen by
/// the condition; the factored form selects the source before the xor.
fn conditional_xor_result(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    condition: ir::Value,
    values: &[ir::Value],
    factored: bool,
    invert: bool,
) -> ir::Value {
    if factored {
        let zero = builder.ins().iconst(ty, 0);
        let selected = if invert {
            builder.ins().select(condition, zero, values[2])
        } else {
            builder.ins().select(condition, values[2], zero)
        };
        builder.ins().bxor(values[1], selected)
    } else {
        let changed = builder.ins().bxor(values[1], values[2]);
        if invert {
            builder.ins().select(condition, values[1], changed)
        } else {
            builder.ins().select(condition, changed, values[1])
        }
    }
}

/// The words a conditional-xor check runs over: every byte for `I8`, otherwise a few edge words.
fn conditional_xor_words(ty: ir::Type, word: u64, sign: u64, tested: u64) -> Vec<u64> {
    if ty == types::I8 {
        (0..=word).collect()
    } else {
        vec![0, 1, sign, word, tested, word ^ tested]
    }
}

/// Maps the compiled three-word function; the returned mapping must stay alive while it is called.
fn load_three_word_function(
    compiler: &cranelift_codegen::Context,
) -> (CodeMemory, unsafe extern "C" fn(u64, u64, u64) -> u64) {
    let memory = CodeMemory::new(compiler.compiled_code().unwrap().buffer.data()).unwrap();
    // SAFETY: verified native ABI accepts and returns machine words; mapping stays live.
    let run: unsafe extern "C" fn(u64, u64, u64) -> u64 =
        unsafe { std::mem::transmute(memory.pointer()) };
    (memory, run)
}

/// Checks that a single-bit condition folded to a bit test: the function has no `select`.
fn assert_no_select(
    compiler: &cranelift_codegen::Context,
    ty: ir::Type,
    tested: u64,
    invert: bool,
) {
    assert!(
        !compiler
            .func
            .layout
            .blocks()
            .flat_map(|block| compiler.func.layout.block_insts(block))
            .any(|inst| compiler.func.dfg.insts[inst].opcode() == ir::Opcode::Select),
        "{ty} mask{tested} invert{invert}: {}",
        compiler.func
    );
}

/// Runs the compiled conditional xor on each source and base word, and checks it against the reference.
fn assert_conditional_xor_results(
    run: unsafe extern "C" fn(u64, u64, u64) -> u64,
    shape: ConditionalXor,
) {
    let ConditionalXor {
        ty,
        tested,
        invert,
        comparison,
        factored,
        word,
        sign,
    } = shape;
    let sources = conditional_xor_words(ty, word, sign, tested);
    let deltas = conditional_xor_words(ty, word, sign, tested);
    for source in sources {
        for base in [0, 1, sign, word] {
            for &delta in &deltas {
                let expected = base
                    ^ if (source & tested != 0) ^ invert ^ (comparison == Some(IntCC::Equal)) {
                        delta
                    } else {
                        0
                    };
                assert_eq!(
                    unsafe { run(source, base, delta) },
                    expected,
                    "{ty} mask{tested} invert{invert} factored{factored} source{source} base{base} delta{delta}"
                );
            }
        }
    }
}

#[path = "isa_lowering/signed_shift.rs"]
mod signed_shift;

#[test]
fn masked_integer_conditions_preserve_width_polarity_and_other_uses() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for ty in [types::I8, types::I16, types::I32, types::I64] {
        let word_mask = u64::MAX >> (u64::BITS - ty.bits());
        let sign_bit = 1_u64 << (ty.bits() - 1);
        for mask in [0, 1, sign_bit, sign_bit | 1, word_mask, 0x55 & word_mask] {
            for condition in [None, Some(IntCC::Equal), Some(IntCC::NotEqual)] {
                let function = masked_condition_function(&*isa, ty, mask, condition);
                let code =
                    compile_native_function(function, isa.as_ref(), usize::MAX, CodeMemory::new)
                        .unwrap();
                let run = unsafe {
                    std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64, u64) -> u64>(
                        code.pointer(),
                    )
                };
                assert_masked_condition_results(run, ty, mask, condition, sign_bit, word_mask);
            }
        }
    }
}

/// The function of a masked condition: the first argument masked by `mask` selects between the other
/// two arguments, through a comparison with zero when `condition` is set, and the masked value is
/// also xored into the result.
fn masked_condition_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
    mask: u64,
    condition: Option<IntCC>,
) -> ir::Function {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 3]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut function =
        ir::Function::with_name_signature(UserFuncName::testcase("masked_condition"), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    let source = at_width(&mut builder, ty, args[0]);
    let masked = builder.ins().band_imm_u(source, mask as i64);
    let predicate = match condition {
        None => masked,
        Some(condition) => builder.ins().icmp_imm_u(condition, masked, 0),
    };
    let selected = builder.ins().select(predicate, args[1], args[2]);
    // Keep a second consumer: folding the predicate must not remove its value.
    let masked = if ty == types::I64 {
        masked
    } else {
        builder.ins().uextend(types::I64, masked)
    };
    let result = builder.ins().bxor(selected, masked);
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}

/// Checks a compiled masked condition on each source word and each pair of selected values.
fn assert_masked_condition_results(
    run: unsafe extern "C" fn(u64, u64, u64) -> u64,
    ty: ir::Type,
    mask: u64,
    condition: Option<IntCC>,
    sign_bit: u64,
    word_mask: u64,
) {
    for source in (0..=255).chain([sign_bit, sign_bit - 1, word_mask, !word_mask, u64::MAX]) {
        let masked = source & mask;
        let choose_first = if condition == Some(IntCC::Equal) {
            masked == 0
        } else {
            masked != 0
        };
        for (first, second) in [(0, u64::MAX), (sign_bit, 1)] {
            let expected = (if choose_first { first } else { second }) ^ masked;
            assert_eq!(
                unsafe { run(source, first, second) },
                expected,
                "{ty} source={source:x} mask={mask:x} condition={condition:?}"
            );
        }
    }
}
