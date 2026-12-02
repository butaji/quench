//! Compiled-tier regressions: isa lowering.

use super::*;

#[cfg(target_arch = "aarch64")]
use quench_runtime::vm::operations::NumberBitwise;


/// The values a narrow store encodes: the immediates, the boxed kinds and the integers at the
/// edges of the narrow integer range.
fn narrow_store_values() -> Vec<Value> {
    use quench_runtime::value::NarrowLayout as N;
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
    values
}


/// Checks that `decode` returns the bits of the integers at the edges and in the middle of the
/// narrow integer range.
fn assert_narrow_integers_decode(decode: unsafe extern "C" fn(u32) -> u64) {
    use quench_runtime::value::NarrowLayout as N;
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
