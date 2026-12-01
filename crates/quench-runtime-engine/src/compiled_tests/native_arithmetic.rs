//! Compiled-tier regressions: native arithmetic.

use super::*;

#[cfg(all(target_arch = "x86_64", unix))]
#[derive(Clone, Copy, Debug)]
enum Shape {
    Rotate,
    DistinctInputs,
    SignedRight,
    NonComplementaryShift,
}

/// Builds the signed checked multiply: stores the wrapped product and the overflow flag.
#[cfg(all(target_arch = "x86_64", unix))]
fn checked_multiply_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
) -> ir::Function {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 3]);
    let mut function = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let block = builder.create_block();
    builder.append_block_params_for_function_params(block);
    builder.switch_to_block(block);
    builder.seal_block(block);
    let args = builder.block_params(block).to_vec();
    let left = at_width(&mut builder, ty, args[0]);
    let right = at_width(&mut builder, ty, args[1]);
    let (product, overflow) = builder.ins().smul_overflow(left, right);
    let product = if ty == types::I64 {
        product
    } else {
        builder.ins().sextend(types::I64, product)
    };
    let overflow = builder.ins().uextend(types::I64, overflow);
    builder
        .ins()
        .store(MemFlagsData::trusted(), product, args[2], 0);
    builder.ins().store(
        MemFlagsData::trusted(),
        overflow,
        args[2],
        std::mem::size_of::<i64>() as i32,
    );
    builder.ins().return_(&[]);
    builder.finalize(isa.frontend_config());
    function
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn native_checked_signed_multiply_preserves_product_and_overflow() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for ty in [types::I16, types::I32, types::I64] {
        let function = checked_multiply_function(&*isa, ty);
        let code =
            compile_native_function(function, isa.as_ref(), usize::MAX, CodeMemory::new).unwrap();
        // SAFETY: the generated signature is (i64, i64, pointer) -> void; its only
        // memory accesses write the two i64 slots supplied below. Code stays live.
        let multiply = unsafe {
            std::mem::transmute::<*mut u8, unsafe extern "C" fn(i64, i64, *mut i64)>(code.pointer())
        };
        let bits = ty.bits();
        let min = -(1i128 << (bits - 1));
        let max = (1i128 << (bits - 1)) - 1;
        let cases = [min, min + 1, -46341, -2, -1, 0, 1, 2, 46341, max - 1, max];
        for left in cases
            .into_iter()
            .filter(|value| (min..=max).contains(value))
        {
            for right in cases
                .into_iter()
                .filter(|value| (min..=max).contains(value))
            {
                let exact = left * right;
                let wrapped = (exact << (128 - bits)) >> (128 - bits);
                let mut actual = [0i64; 2];
                unsafe { multiply(left as i64, right as i64, actual.as_mut_ptr()) };
                assert_eq!(
                    actual,
                    [wrapped as i64, i64::from(!(min..=max).contains(&exact))],
                    "{ty}: {left} * {right}"
                );
            }
        }
    }
}

/// The left-shift amount of a rotation by `rotate`; the non-complementary shape shifts one bit less.
#[cfg(all(target_arch = "x86_64", unix))]
fn rotation_left_amount(rotate: u32, shape: Shape) -> u32 {
    u64::BITS - rotate - u32::from(matches!(shape, Shape::NonComplementaryShift))
}

/// The second input of a rotation kernel: a separate load for distinct inputs, else the first input.
#[cfg(all(target_arch = "x86_64", unix))]
fn rotation_second_input(
    builder: &mut FunctionBuilder<'_>,
    shape: Shape,
    memory: MemFlagsData,
    cast: MemFlagsData,
    address: ir::Value,
    first: ir::Value,
) -> ir::Value {
    if matches!(shape, Shape::DistinctInputs) {
        let value = builder.ins().load(types::I8X16, memory, address, 0);
        builder.ins().bitcast(types::I64X2, cast, value)
    } else {
        first
    }
}

/// The left and right shifted halves of a rotation kernel: the first input shifted left by its
/// complement amount, and the second shifted right, arithmetically for the signed shape.
#[cfg(all(target_arch = "x86_64", unix))]
fn rotation_shifts(
    builder: &mut FunctionBuilder<'_>,
    shape: Shape,
    rotate: u32,
    first: ir::Value,
    second: ir::Value,
) -> (ir::Value, ir::Value) {
    let left_amount = rotation_left_amount(rotate, shape);
    let left_count = builder.ins().iconst(types::I32, i64::from(left_amount));
    let right_count = builder.ins().iconst(types::I32, i64::from(rotate));
    let left = builder.ins().ishl(first, left_count);
    let right = if matches!(shape, Shape::SignedRight) {
        builder.ins().sshr(second, right_count)
    } else {
        builder.ins().ushr(second, right_count)
    };
    (left, right)
}

/// Builds one vector rotation-by-shifts kernel over two loads and one store, combined in the given order.
#[cfg(all(target_arch = "x86_64", unix))]
fn rotation_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    shape: Shape,
    rotate: u32,
    reversed: bool,
) -> ir::Function {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 3]);
    let mut function = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let block = builder.create_block();
    builder.append_block_params_for_function_params(block);
    builder.switch_to_block(block);
    builder.seal_block(block);
    let args = builder.block_params(block).to_vec();
    let memory = MemFlagsData::new().with_notrap();
    let cast = MemFlagsData::new().with_endianness(ir::Endianness::Little);
    let first = builder.ins().load(types::I8X16, memory, args[0], 0);
    let first = builder.ins().bitcast(types::I64X2, cast, first);
    let second = rotation_second_input(&mut builder, shape, memory, cast, args[1], first);
    let (left, right) = rotation_shifts(&mut builder, shape, rotate, first, second);
    let left = builder.ins().bitcast(types::I8X16, cast, left);
    let right = builder.ins().bitcast(types::I8X16, cast, right);
    let value = if reversed {
        builder.ins().bor(right, left)
    } else {
        builder.ins().bor(left, right)
    };
    builder.ins().store(memory, value, args[2], 0);
    builder.ins().return_(&[]);
    builder.finalize(isa.frontend_config());
    function
}

/// Writes the two inputs' 64-bit lanes into their byte buffers at `offset`.
#[cfg(all(target_arch = "x86_64", unix))]
fn fill_rotation_lanes(
    first: &mut [u8; 32],
    second: &mut [u8; 32],
    offset: usize,
    left: [u64; 2],
    right: [u64; 2],
) {
    for lane in 0..2 {
        let start = offset + lane * std::mem::size_of::<u64>();
        first[start..start + 8].copy_from_slice(&left[lane].to_le_bytes());
        second[start..start + 8].copy_from_slice(&right[lane].to_le_bytes());
    }
}

/// Checks that each output lane at `offset` holds the scalar rotation of its inputs.
#[cfg(all(target_arch = "x86_64", unix))]
fn assert_rotated_lanes(
    output: &[u8; 32],
    offset: usize,
    left: [u64; 2],
    right: [u64; 2],
    shape: Shape,
    rotate: u32,
    reversed: bool,
    left_amount: u32,
) {
    for lane in 0..2 {
        let right = if matches!(shape, Shape::SignedRight) {
            (right[lane] as i64).wrapping_shr(rotate) as u64
        } else {
            right[lane].wrapping_shr(rotate)
        };
        let expected = left[lane].wrapping_shl(left_amount) | right;
        let start = offset + lane * std::mem::size_of::<u64>();
        assert_eq!(
            &output[start..start + 8],
            &expected.to_le_bytes(),
            "{shape:?}, rotate={rotate}, reversed={reversed}, offset={offset}"
        );
    }
    assert!(
        output[..offset]
            .iter()
            .chain(output[offset + 16..].iter())
            .all(|byte| *byte == 0xa5)
    );
}

/// Checks one rotation kernel at every input case, offset and lane against the scalar rotation.
#[cfg(all(target_arch = "x86_64", unix))]
fn assert_rotation_matches(
    run: unsafe extern "C" fn(*const u8, *const u8, *mut u8),
    cases: [u64; 10],
    shape: Shape,
    rotate: u32,
    reversed: bool,
    left_amount: u32,
) {
    for offset in [0, 1, 7] {
        for index in 0..cases.len() {
            let (left, right) = rotation_input_pair(shape, &cases, index);
            let mut first = [0u8; 32];
            let mut second = [0u8; 32];
            let mut output = [0xa5u8; 32];
            fill_rotation_lanes(&mut first, &mut second, offset, left, right);
            unsafe {
                run(
                    first.as_ptr().add(offset),
                    second.as_ptr().add(offset),
                    output.as_mut_ptr().add(offset),
                )
            };
            assert_rotated_lanes(
                &output,
                offset,
                left,
                right,
                shape,
                rotate,
                reversed,
                left_amount,
            );
        }
    }
}

/// The two operand lanes for the case at `index`: the left is the case and another case, and the
/// right is the left's complement under the distinct-inputs shape, else the left again.
#[cfg(all(target_arch = "x86_64", unix))]
fn rotation_input_pair(shape: Shape, cases: &[u64; 10], index: usize) -> ([u64; 2], [u64; 2]) {
    let left = [cases[index], cases[(index + 3) % cases.len()]];
    let right = if matches!(shape, Shape::DistinctInputs) {
        [!left[1], !left[0]]
    } else {
        left
    };
    (left, right)
}

/// Compiles one rotation kernel and checks it against the scalar rotation at every case and offset.
#[cfg(all(target_arch = "x86_64", unix))]
fn check_rotation_kernel(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    cases: [u64; 10],
    shape: Shape,
    rotate: u32,
    reversed: bool,
) {
    let function = rotation_function(isa, shape, rotate, reversed);
    let code = compile_native_function(function, isa, usize::MAX, CodeMemory::new).unwrap();
    // SAFETY: generated code accesses exactly sixteen bytes at
    // each pointer, promises no alignment, and stays live here.
    let run = unsafe {
        std::mem::transmute::<*mut u8, unsafe extern "C" fn(*const u8, *const u8, *mut u8)>(
            code.pointer(),
        )
    };
    assert_rotation_matches(
        run,
        cases,
        shape,
        rotate,
        reversed,
        rotation_left_amount(rotate, shape),
    );
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn native_vector_rotations_preserve_near_matches_and_unaligned_accesses() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    // A baseline x86-64 target has no optional SSSE3: it must retain
    // the existing shifts/OR lowering while producing the same values.
    let baseline = cranelift_codegen::isa::lookup(isa.triple().clone())
        .unwrap()
        .finish(isa.flags().clone())
        .unwrap();
    for isa in [isa, baseline] {
        let cases = [
            0,
            1,
            2,
            u32::MAX as u64,
            1 << 32,
            1 << 63,
            i64::MAX as u64,
            u64::MAX,
            0x0123_4567_89ab_cdef,
            0xaaaa_5555_aaaa_5555,
        ];
        for rotate in 0..u64::BITS {
            for reversed in [false, true] {
                for shape in [
                    Shape::Rotate,
                    Shape::DistinctInputs,
                    Shape::SignedRight,
                    Shape::NonComplementaryShift,
                ] {
                    check_rotation_kernel(&*isa, cases, shape, rotate, reversed);
                }
            }
        }
    }
}

#[path = "native_arithmetic/alias_regions.rs"]
mod alias_regions;

/// Builds the lane-product kernel: each input is a u32x4 optionally shuffled by `shuffle`, widened low, multiplied, stored.
fn widening_multiply_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    shuffle: Option<(u8, bool)>,
) -> ir::Function {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 3]);
    let mut function = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let block = builder.create_block();
    builder.append_block_params_for_function_params(block);
    builder.switch_to_block(block);
    builder.seal_block(block);
    let args = builder.block_params(block).to_vec();
    let left = shuffled_lane_input(&mut builder, shuffle, args[0]);
    let right = shuffled_lane_input(&mut builder, shuffle, args[1]);
    let left = builder.ins().uwiden_low(left);
    let right = builder.ins().uwiden_low(right);
    let product = builder.ins().imul(left, right);
    builder
        .ins()
        .store(MemFlagsData::trusted(), product, args[2], 0);
    builder.ins().return_(&[]);
    builder.finalize(isa.frontend_config());
    function
}

/// Shuffles the loaded vector with a poisoned vector by the selector, taking each lane from the right
/// operand when `rhs` is set.
fn shuffle_with_poison(
    builder: &mut FunctionBuilder<'_>,
    value: ir::Value,
    selector: u8,
    rhs: bool,
) -> ir::Value {
    let lanes: Vec<u8> = (0..16)
        .map(|byte| ((selector >> ((byte / 4) * 2)) & 3) * 4 + byte % 4 + if rhs { 16 } else { 0 })
        .collect();
    let mask = builder
        .func
        .dfg
        .immediates
        .push(ir::ConstantData::from(lanes));
    let poison = builder
        .func
        .dfg
        .constants
        .insert(ir::ConstantData::from(vec![0x5a; 16]));
    let poison = builder.ins().vconst(types::I8X16, poison);
    let (left, right) = if rhs {
        (poison, value)
    } else {
        (value, poison)
    };
    builder.ins().shuffle(left, right, mask)
}

/// Loads one u32x4 input, shuffled from it and a poisoned vector by the selector when there is one.
fn shuffled_lane_input(
    builder: &mut FunctionBuilder<'_>,
    shuffle: Option<(u8, bool)>,
    address: ir::Value,
) -> ir::Value {
    let value = builder
        .ins()
        .load(types::I8X16, MemFlagsData::trusted(), address, 0);
    let value = if let Some((selector, rhs)) = shuffle {
        shuffle_with_poison(builder, value, selector, rhs)
    } else {
        value
    };
    builder.ins().bitcast(
        types::I32X4,
        MemFlagsData::new().with_endianness(ir::Endianness::Little),
        value,
    )
}

#[test]
fn native_unsigned_widening_multiply_preserves_lane_products() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    // Exhaust both single-input shuffle encodings and all lane selectors,
    // including the unaffected cases, against scalar unsigned products.
    for shuffle in std::iter::once(None)
        .chain((0..=u8::MAX).flat_map(|mask| [Some((mask, false)), Some((mask, true))]))
    {
        let function = widening_multiply_function(&*isa, shuffle);
        let code =
            compile_native_function(function, isa.as_ref(), usize::MAX, CodeMemory::new).unwrap();
        // SAFETY: generated code reads two four-u32 inputs and writes two u64 outputs.
        // All arrays below outlive the call, as does the executable code mapping.
        let multiply = unsafe {
            std::mem::transmute::<*mut u8, unsafe extern "C" fn(*const u32, *const u32, *mut u64)>(
                code.pointer(),
            )
        };
        let cases = [0, 1, 2, 0xffff, 0x10000, 0x7fff_ffff, 0x8000_0000, u32::MAX];
        for a in cases {
            for b in cases {
                // Different lane values and poisoned unused lanes expose lane selection
                // errors as well as accidental signed extension or truncation.
                let left = [a, !b, u32::MAX, 0];
                let right = [b, !a, 0, u32::MAX];
                let mut actual = [0u64; 2];
                unsafe { multiply(left.as_ptr(), right.as_ptr(), actual.as_mut_ptr()) };
                let indices = shuffle.map_or([0, 1], |(selector, _)| {
                    [usize::from(selector & 3), usize::from((selector >> 2) & 3)]
                });
                let expected =
                    indices.map(|index| u64::from(left[index]) * u64::from(right[index]));
                assert_eq!(
                    actual, expected,
                    "shuffle {shuffle:?}, inputs {left:?} * {right:?}"
                );
            }
        }
    }
}
