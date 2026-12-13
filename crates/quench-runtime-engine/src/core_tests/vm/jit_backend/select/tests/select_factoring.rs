//! Branch select lowering tests: select factoring.

use super::*;
use crate::ext_traits::*;

#[test]
fn nested_select_boolean_use_eliminates_full_word_constants() {
    #[cfg(feature = "jit")]
    let publication = super::super::super::CodePublication::ExecutableMemory;
    #[cfg(not(feature = "jit"))]
    let publication = super::super::super::CodePublication::RelocatableObject;
    let isa = super::super::super::target_isa_for("speed", publication).unwrap();
    for ty in [ir::types::I8, ir::types::I32, ir::types::I64] {
        let function = nested_select_fixture(&*isa, ty, ty, true);
        cranelift_codegen::verify_function(&function, &*isa).unwrap();
        super::super::super::compile_function_reading(function, &*isa, &PASSES, None, false, |_, function| {
            cranelift_codegen::verify_function(function, &*isa).unwrap();
            assert!(!function.layout.blocks().flat_map(|block| function.layout.block_insts(block)).any(|inst|
                matches!(function.dfg.insts[inst], ir::InstructionData::UnaryImm { opcode: ir::Opcode::Iconst, imm }
                    if [quench_runtime::Value::TRUE.to_bits(), quench_runtime::Value::FALSE.to_bits()].contains(&(imm.bits() as u64)))),
                "Boolean use must consume predicates instead of tagged words: {function}");
            Ok(())
        }).unwrap();
    }
}

#[test]
#[cfg(feature = "jit")]
fn nested_select_factoring_preserves_nonzero_conditions_and_exact_bits() {
    let isa = super::super::super::target_isa().unwrap();
    let rows = [
        (0, 2, 0, 0x7ff8_0000_0000_0042, 0x8000_0000_0000_0000),
        (2, 2, 0, 0x7ff8_0000_0000_0042, 0x8000_0000_0000_0000),
        (0, 0, 2, u64::MAX, 0),
        (1, 0, 2, 0, u64::MAX),
        (
            u64::MAX,
            1_u64 << ir::types::I32.bits(),
            1,
            0x0123_4567_89ab_cdef,
            0xfedc_ba98_7654_3210,
        ),
        (
            0,
            1,
            1_u64 << (ir::types::I64.bits() - 1),
            quench_runtime::Value::TRUE.to_bits(),
            quench_runtime::Value::FALSE.to_bits(),
        ),
        (1, 1_u64 << (ir::types::I8.bits() - 1), 0, 0, u64::MAX),
    ];
    for (x_type, y_type) in [
        (ir::types::I8, ir::types::I8),
        (ir::types::I32, ir::types::I32),
        (ir::types::I64, ir::types::I64),
        (ir::types::I8, ir::types::I64),
        (ir::types::I64, ir::types::I32),
    ] {
        check_nested_select_rows(&*isa, x_type, y_type, rows);
    }
}

/// The nested select over operands of `x_type` and `y_type`, run on each row: the chosen operand
/// decides the result by its nonzero bits at its own width.
#[cfg(feature = "jit")]
fn check_nested_select_rows(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    x_type: ir::Type,
    y_type: ir::Type,
    rows: [(u64, u64, u64, u64, u64); 7],
) {
    let memory = compile_nested_select(isa, x_type, y_type);
    // SAFETY: the owned, pure, bounded function has exactly this C signature.
    let run: unsafe extern "C" fn(u64, u64, u64, u64, u64) -> u64 =
        unsafe { std::mem::transmute(memory.pointer()) };
    for (condition, x, y, yes, no) in rows {
        let (chosen, ty) = if condition != 0 {
            (x, x_type)
        } else {
            (y, y_type)
        };
        let mask = u64::MAX >> (ir::types::I64.bits() - ty.bits());
        let expected = if chosen & mask != 0 { yes } else { no };
        assert_eq!(
            unsafe { run(condition, x, y, yes, no) },
            expected,
            "{x_type}/{y_type}, c={condition}, x={x}, y={y}"
        );
    }
}

/// The compiled nested select over operands of `x_type` and `y_type`.
#[cfg(feature = "jit")]
fn compile_nested_select(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    x_type: ir::Type,
    y_type: ir::Type,
) -> quench_runtime::vm::engine_types::CodeMemory {
    let function = nested_select_fixture(isa, x_type, y_type, false);
    cranelift_codegen::verify_function(&function, isa).unwrap();
    super::super::super::compile_function_reading(
        function,
        isa,
        &PASSES,
        None,
        false,
        |compiled, function| {
            cranelift_codegen::verify_function(function, isa).unwrap();
            Ok(
                quench_runtime::vm::engine_types::CodeMemory::new(compiled.code_buffer())
                    .expect("executable mapping"),
            )
        },
    )
    .unwrap()
}

#[test]
fn complementary_comparisons_are_removed_only_for_identical_operands() {
    #[cfg(feature = "jit")]
    let publication = super::super::super::CodePublication::ExecutableMemory;
    #[cfg(not(feature = "jit"))]
    let publication = super::super::super::CodePublication::RelocatableObject;
    let isa = super::super::super::target_isa_for("speed", publication).unwrap();
    for ty in [ir::types::I8, ir::types::I32, ir::types::I64] {
        for &cc in ir::condcodes::IntCC::all() {
            for mismatched in [false, true] {
                let function = complement_select_fixture(&*isa, ty, cc, mismatched);
                cranelift_codegen::verify_function(&function, &*isa).unwrap();
                super::super::super::compile_function_reading(
                    function,
                    &*isa,
                    &PASSES,
                    None,
                    false,
                    |_, function| {
                        cranelift_codegen::verify_function(function, &*isa).unwrap();
                        let comparisons = function
                            .layout
                            .blocks()
                            .flat_map(|block| function.layout.block_insts(block))
                            .filter(|inst| function.dfg.insts[*inst].opcode() == ir::Opcode::Icmp)
                            .count();
                        assert_eq!(
                            comparisons,
                            if mismatched { 2 } else { 1 },
                            "{ty}/{cc:?}, mismatched={mismatched}: {function}"
                        );
                        Ok(())
                    },
                )
                .unwrap();
            }
        }
    }
}

#[test]
#[cfg(feature = "jit")]
fn complementary_selects_preserve_arbitrary_bytes_and_integer_boundaries() {
    let isa = super::super::super::target_isa().unwrap();
    for ty in [ir::types::I8, ir::types::I32, ir::types::I64] {
        for &cc in ir::condcodes::IntCC::all() {
            for mismatched in [false, true] {
                let memory = complement_select_memory(&*isa, ty, cc, mismatched);
                // SAFETY: the owned pure, bounded function has exactly this C signature.
                let run: unsafe extern "C" fn(u64, u64, u64, u64) -> u64 =
                    unsafe { std::mem::transmute(memory.pointer()) };
                check_complement_select_rows(run, ty, cc, mismatched);
            }
        }
    }
}

/// The compiled `complement_select_fixture` for `ty`, `cc` and `mismatched`.
#[cfg(feature = "jit")]
fn complement_select_memory(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
    cc: ir::condcodes::IntCC,
    mismatched: bool,
) -> quench_runtime::vm::engine_types::CodeMemory {
    let function = complement_select_fixture(isa, ty, cc, mismatched);
    super::super::super::compile_function_reading(
        function,
        isa,
        &PASSES,
        None,
        false,
        |compiled, function| {
            cranelift_codegen::verify_function(function, isa).unwrap();
            Ok(
                quench_runtime::vm::engine_types::CodeMemory::new(compiled.code_buffer())
                    .expect("executable mapping"),
            )
        },
    )
    .unwrap()
}

/// Runs the compiled complementary select on every operand row of `ty`, checking each result.
#[cfg(feature = "jit")]
fn check_complement_select_rows(
    run: unsafe extern "C" fn(u64, u64, u64, u64) -> u64,
    ty: ir::Type,
    cc: ir::condcodes::IntCC,
    mismatched: bool,
) {
    let shift = ir::types::I64.bits() - ty.bits();
    let mask = u64::MAX >> shift;
    let sign = 1_u64 << (ty.bits() - 1);
    let values = [0, 1, sign - 1, sign, mask - 1, mask];
    for x in values {
        for y in values {
            for z in [y, x ^ mask] {
                for other in [0, 1, 2, 0x7f, 0x80, 0xff] {
                    let condition = complement_relation(cc, shift, x, y);
                    let opposite = u64::from(!complement_relation(
                        cc,
                        shift,
                        x,
                        if mismatched { z } else { y },
                    ));
                    let left = if condition { other } else { opposite };
                    let right = if condition { opposite } else { other };
                    let expected = left | (right << ir::types::I8.bits());
                    assert_eq!(
                        unsafe { run(x, y, z, other) },
                        expected,
                        "{ty}/{cc:?}, mismatch={mismatched}, x={x:#x}, y={y:#x}, z={z:#x}, other={other:#x}"
                    );
                }
            }
        }
    }
}

/// The comparison `cc` of the operands `x` and `y`, each read at the width whose unused high
/// bits are `shift`.
#[cfg(feature = "jit")]
fn complement_relation(cc: ir::condcodes::IntCC, shift: u32, x: u64, y: u64) -> bool {
    use ir::condcodes::IntCC;
    let sx = ((x << shift) as i64) >> shift;
    let sy = ((y << shift) as i64) >> shift;
    match cc {
        IntCC::Equal => x == y,
        IntCC::NotEqual => x != y,
        IntCC::SignedLessThan => sx < sy,
        IntCC::SignedGreaterThanOrEqual => sx >= sy,
        IntCC::SignedGreaterThan => sx > sy,
        IntCC::SignedLessThanOrEqual => sx <= sy,
        IntCC::UnsignedLessThan => x < y,
        IntCC::UnsignedGreaterThanOrEqual => x >= y,
        IntCC::UnsignedGreaterThan => x > y,
        IntCC::UnsignedLessThanOrEqual => x <= y,
    }
}

// A64 conditional-select class: exclude sf and operand fields; retain
// op=0 and o2=1, matching CSINC (including its aliases).
#[cfg(all(feature = "jit", target_arch = "aarch64"))]
const CSINC_OPCODE_MASK: u32 = 0x7fe0_0c00;
#[cfg(all(feature = "jit", target_arch = "aarch64"))]
const CSINC_OPCODE: u32 = 0x1a80_0400;

#[cfg(all(feature = "jit", target_arch = "aarch64"))]
#[derive(Clone, Copy, Debug)]
enum Arm {
    Add {
        constant_first: bool,
        other_incremented: bool,
    },
    One,
}

#[test]
#[cfg(all(feature = "jit", target_arch = "aarch64"))]
fn conditional_increments_preserve_width_wrap_and_nonzero_conditions() {
    let isa = super::super::super::target_isa().unwrap();
    for ty in [
        ir::types::I8,
        ir::types::I16,
        ir::types::I32,
        ir::types::I64,
    ] {
        for swapped in [false, true] {
            for case in increment_cases() {
                let memory = compile_conditional_increment(&*isa, ty, swapped, case);
                // SAFETY: this owned, pure, bounded function has exactly this C signature.
                let run: unsafe extern "C" fn(u64, u64, u64) -> u64 =
                    unsafe { std::mem::transmute(memory.pointer()) };
                check_increment_rows(run, ty, swapped, case);
            }
        }
    }
}

/// The arms the conditional-increment test covers.
#[cfg(all(feature = "jit", target_arch = "aarch64"))]
fn increment_cases() -> [Arm; 5] {
    [
        Arm::Add {
            constant_first: false,
            other_incremented: false,
        },
        Arm::Add {
            constant_first: true,
            other_incremented: false,
        },
        Arm::Add {
            constant_first: false,
            other_incremented: true,
        },
        Arm::Add {
            constant_first: true,
            other_incremented: true,
        },
        Arm::One,
    ]
}

/// The compiled conditional select of `case`, which must contain exactly one CSINC.
#[cfg(all(feature = "jit", target_arch = "aarch64"))]
fn compile_conditional_increment(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
    swapped: bool,
    case: Arm,
) -> quench_runtime::vm::engine_types::CodeMemory {
    let function = conditional_increment_function(isa, ty, swapped, case);
    cranelift_codegen::verify_function(&function, isa).unwrap();
    super::super::super::compile_function_reading(
        function,
        isa,
        &PASSES,
        None,
        false,
        |compiled, function| {
            cranelift_codegen::verify_function(function, isa).unwrap();
            let increments = compiled
                .code_buffer()
                .chunks_exact(std::mem::size_of::<u32>())
                .map(|bytes| u32::from_le_bytes(bytes.try_into().unwrap()))
                .filter(|word| word & CSINC_OPCODE_MASK == CSINC_OPCODE)
                .count();
            assert_eq!(
                increments, 1,
                "{ty}, swapped={swapped}, {case:?}: {function}"
            );
            Ok(
                quench_runtime::vm::engine_types::CodeMemory::new(compiled.code_buffer())
                    .expect("executable mapping"),
            )
        },
    )
    .unwrap()
}

/// The function that selects between the two arms of `case` on its first parameter.
#[cfg(all(feature = "jit", target_arch = "aarch64"))]
fn conditional_increment_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
    swapped: bool,
    case: Arm,
) -> ir::Function {
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature
        .params
        .extend([ir::AbiParam::new(ir::types::I64); 3]);
    signature.returns.push(ir::AbiParam::new(ir::types::I64));
    let mut function = ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    let mut operands = [args[1], args[2]];
    if ty != ir::types::I64 {
        for operand in &mut operands {
            *operand = builder.ins().ireduce(ty, *operand);
        }
    }
    let one = builder.ins().iconst(ty, 1);
    let (first, alternative) = increment_arms(&mut builder, case, operands, one);
    let result = select_increment_result(&mut builder, ty, swapped, args[0], first, alternative);
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    function
}

/// The select of the two arms on `condition`, widened to i64 when `ty` is narrower.
#[cfg(all(feature = "jit", target_arch = "aarch64"))]
fn select_increment_result(
    builder: &mut FunctionBuilder,
    ty: ir::Type,
    swapped: bool,
    condition: ir::Value,
    first: ir::Value,
    alternative: ir::Value,
) -> ir::Value {
    let result = if swapped {
        builder.ins().select(condition, alternative, first)
    } else {
        builder.ins().select(condition, first, alternative)
    };
    if ty == ir::types::I64 {
        result
    } else {
        builder.ins().uextend(ir::types::I64, result)
    }
}

/// The two arms of `case`: the value taken when the condition holds, and the other one.
#[cfg(all(feature = "jit", target_arch = "aarch64"))]
fn increment_arms(
    builder: &mut FunctionBuilder,
    case: Arm,
    operands: [ir::Value; 2],
    one: ir::Value,
) -> (ir::Value, ir::Value) {
    match case {
        Arm::Add {
            constant_first,
            other_incremented,
        } => {
            let first = if constant_first {
                builder.ins().iadd(one, operands[0])
            } else {
                builder.ins().iadd(operands[0], one)
            };
            let alternative = if other_incremented {
                builder.ins().iadd(operands[1], one)
            } else {
                operands[1]
            };
            (first, alternative)
        }
        Arm::One => (one, operands[1]),
    }
}

/// Runs the compiled increment select on every condition and operand row, checking each result.
#[cfg(all(feature = "jit", target_arch = "aarch64"))]
fn check_increment_rows(
    run: unsafe extern "C" fn(u64, u64, u64) -> u64,
    ty: ir::Type,
    swapped: bool,
    case: Arm,
) {
    let mask = u64::MAX >> (ir::types::I64.bits() - ty.bits());
    let sign = 1_u64 << (ty.bits() - 1);
    for condition in [0, 1, 2, u64::MAX, 1_u64 << (ir::types::I64.bits() - 1)] {
        for x in [0, 1, sign - 1, sign, mask - 1, mask, u64::MAX] {
            for y in [0, sign, mask] {
                let (first, alternative) = match case {
                    Arm::Add {
                        other_incremented, ..
                    } => (
                        x.wrapping_add(1),
                        if other_incremented {
                            y.wrapping_add(1)
                        } else {
                            y
                        },
                    ),
                    Arm::One => (1, y),
                };
                let expected = if (condition != 0) != swapped {
                    first & mask
                } else {
                    alternative & mask
                };
                assert_eq!(
                    unsafe { run(condition, x, y) },
                    expected,
                    "{ty}, swapped={swapped}, {case:?}, c={condition:#x}, x={x:#x}, y={y:#x}"
                );
            }
        }
    }
}
