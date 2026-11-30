//! Compiled-tier regressions: native arithmetic.

use super::*;

#[cfg(all(target_arch = "x86_64", unix))]
#[derive(Clone, Copy, Debug)]
enum Shape { Rotate, DistinctInputs, SignedRight, NonComplementaryShift }

/// Builds the signed checked multiply: stores the wrapped product and the overflow flag.
#[cfg(all(target_arch = "x86_64", unix))]
fn checked_multiply_function(isa: &dyn cranelift_codegen::isa::TargetIsa, ty: ir::Type) -> ir::Function {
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
    let left = if ty == types::I64 { args[0] } else { builder.ins().ireduce(ty, args[0]) };
    let right = if ty == types::I64 { args[1] } else { builder.ins().ireduce(ty, args[1]) };
    let (product, overflow) = builder.ins().smul_overflow(left, right);
    let product = if ty == types::I64 { product } else { builder.ins().sextend(types::I64, product) };
    let overflow = builder.ins().uextend(types::I64, overflow);
    builder.ins().store(MemFlagsData::trusted(), product, args[2], 0);
    builder.ins().store(MemFlagsData::trusted(), overflow, args[2], std::mem::size_of::<i64>() as i32);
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
        let code = compile_native_function(function, isa.as_ref(), usize::MAX, CodeMemory::new).unwrap();
        // SAFETY: the generated signature is (i64, i64, pointer) -> void; its only
        // memory accesses write the two i64 slots supplied below. Code stays live.
        let multiply = unsafe { std::mem::transmute::<*mut u8, unsafe extern "C" fn(i64, i64, *mut i64)>(code.pointer()) };
        let bits = ty.bits();
        let min = -(1i128 << (bits - 1));
        let max = (1i128 << (bits - 1)) - 1;
        let cases = [min, min + 1, -46341, -2, -1, 0, 1, 2, 46341, max - 1, max];
        for left in cases.into_iter().filter(|value| (min..=max).contains(value)) {
            for right in cases.into_iter().filter(|value| (min..=max).contains(value)) {
                let exact = left * right;
                let wrapped = (exact << (128 - bits)) >> (128 - bits);
                let mut actual = [0i64; 2];
                unsafe { multiply(left as i64, right as i64, actual.as_mut_ptr()) };
                assert_eq!(actual, [wrapped as i64, i64::from(!(min..=max).contains(&exact))], "{ty}: {left} * {right}");
            }
        }
    }
}

/// The left-shift amount of a rotation by `rotate`; the non-complementary shape shifts one bit less.
#[cfg(all(target_arch = "x86_64", unix))]
fn rotation_left_amount(rotate: u32, shape: Shape) -> u32 {
    u64::BITS - rotate - u32::from(matches!(shape, Shape::NonComplementaryShift))
}

/// Builds one vector rotation-by-shifts kernel over two loads and one store, combined in the given order.
#[cfg(all(target_arch = "x86_64", unix))]
fn rotation_function(isa: &dyn cranelift_codegen::isa::TargetIsa, shape: Shape, rotate: u32, reversed: bool) -> ir::Function {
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
    let second = if matches!(shape, Shape::DistinctInputs) {
        let value = builder.ins().load(types::I8X16, memory, args[1], 0);
        builder.ins().bitcast(types::I64X2, cast, value)
    } else { first };
    let left_amount = rotation_left_amount(rotate, shape);
    let left_count = builder.ins().iconst(types::I32, i64::from(left_amount));
    let right_count = builder.ins().iconst(types::I32, i64::from(rotate));
    let left = builder.ins().ishl(first, left_count);
    let right = if matches!(shape, Shape::SignedRight) {
        builder.ins().sshr(second, right_count)
    } else { builder.ins().ushr(second, right_count) };
    let left = builder.ins().bitcast(types::I8X16, cast, left);
    let right = builder.ins().bitcast(types::I8X16, cast, right);
    let value = if reversed { builder.ins().bor(right, left) } else { builder.ins().bor(left, right) };
    builder.ins().store(memory, value, args[2], 0);
    builder.ins().return_(&[]);
    builder.finalize(isa.frontend_config());
    function
}

/// Checks one rotation kernel at every input case, offset and lane against the scalar rotation.
#[cfg(all(target_arch = "x86_64", unix))]
fn assert_rotation_matches(
    run: unsafe extern "C" fn(*const u8, *const u8, *mut u8), cases: [u64; 10],
    shape: Shape, rotate: u32, reversed: bool, left_amount: u32,
) {
    for offset in [0, 1, 7] {
        for (index, input) in cases.into_iter().enumerate() {
            let left = [input, cases[(index + 3) % cases.len()]];
            let right = if matches!(shape, Shape::DistinctInputs) { [!left[1], !left[0]] } else { left };
            let mut first = [0u8; 32];
            let mut second = [0u8; 32];
            let mut output = [0xa5u8; 32];
            for lane in 0..2 {
                let start = offset + lane * std::mem::size_of::<u64>();
                first[start..start + 8].copy_from_slice(&left[lane].to_le_bytes());
                second[start..start + 8].copy_from_slice(&right[lane].to_le_bytes());
            }
            unsafe { run(first.as_ptr().add(offset), second.as_ptr().add(offset), output.as_mut_ptr().add(offset)) };
            for lane in 0..2 {
                let right = if matches!(shape, Shape::SignedRight) { (right[lane] as i64).wrapping_shr(rotate) as u64 } else { right[lane].wrapping_shr(rotate) };
                let expected = left[lane].wrapping_shl(left_amount) | right;
                let start = offset + lane * std::mem::size_of::<u64>();
                assert_eq!(&output[start..start + 8], &expected.to_le_bytes(), "{shape:?}, rotate={rotate}, reversed={reversed}, offset={offset}");
            }
            assert!(output[..offset].iter().chain(output[offset + 16..].iter()).all(|byte| *byte == 0xa5));
        }
    }
}

#[test]
#[cfg(all(target_arch = "x86_64", unix))]
fn native_vector_rotations_preserve_near_matches_and_unaligned_accesses() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    // A baseline x86-64 target has no optional SSSE3: it must retain
    // the existing shifts/OR lowering while producing the same values.
    let baseline = cranelift_codegen::isa::lookup(isa.triple().clone())
        .unwrap().finish(isa.flags().clone()).unwrap();
    for isa in [isa, baseline] {
    let cases = [0, 1, 2, u32::MAX as u64, 1 << 32, 1 << 63, i64::MAX as u64, u64::MAX, 0x0123_4567_89ab_cdef, 0xaaaa_5555_aaaa_5555];
    for rotate in 0..u64::BITS {
        for reversed in [false, true] {
            for shape in [Shape::Rotate, Shape::DistinctInputs, Shape::SignedRight, Shape::NonComplementaryShift] {
                let function = rotation_function(&*isa, shape, rotate, reversed);
                let code = compile_native_function(function, isa.as_ref(), usize::MAX, CodeMemory::new).unwrap();
                // SAFETY: generated code accesses exactly sixteen bytes at
                // each pointer, promises no alignment, and stays live here.
                let run = unsafe { std::mem::transmute::<*mut u8, unsafe extern "C" fn(*const u8, *const u8, *mut u8)>(code.pointer()) };
                assert_rotation_matches(run, cases, shape, rotate, reversed, rotation_left_amount(rotate, shape));
            }
        }
    }
    }
}

/// Builds a kernel that loads and stores one u64 through two alias regions chosen by the tags.
fn alias_region_function(isa: &dyn cranelift_codegen::isa::TargetIsa, tagged_load: bool, tagged_store: bool) -> ir::Function {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.push(AbiParam::new(types::I64));
    signature.returns.push(AbiParam::new(types::I64));
    let mut function = ir::Function::with_name_signature(UserFuncName::user(0, 0), signature);
    let region = function.dfg.alias_regions.insert(ir::AliasRegionData {
        user_id: 0,
        description: "overlapping test accesses".into(),
    });
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let block = builder.create_block();
    builder.append_block_params_for_function_params(block);
    builder.switch_to_block(block);
    builder.seal_block(block);
    let address = builder.block_params(block)[0];
    let load_flags = MemFlagsData::trusted().with_alias_region(tagged_load.then_some(region));
    let store_flags = MemFlagsData::trusted().with_alias_region(tagged_store.then_some(region));
    let first = builder.ins().load(types::I64, load_flags, address, 0);
    let zero = builder.ins().iconst(types::I64, 0);
    builder.ins().store(store_flags, zero, address, 0);
    let second = builder.ins().load(types::I64, load_flags, address, 0);
    let result = builder.ins().iadd(first, second);
    builder.ins().return_(&[result]);
    builder.finalize(isa.frontend_config());
    function
}

#[test]
fn native_alias_regions_preserve_overlapping_untagged_accesses() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for tagged_load in [false, true] {
        for tagged_store in [false, true] {
            let function = alias_region_function(&*isa, tagged_load, tagged_store);
            let code = compile_native_function(function, isa.as_ref(), usize::MAX, CodeMemory::new).unwrap();
            // SAFETY: the generated function reads and writes one live u64,
            // and its executable mapping remains alive throughout each call.
            let run = unsafe {
                std::mem::transmute::<*mut u8, unsafe extern "C" fn(*mut u64) -> u64>(code.pointer())
            };
            for input in [0, 1, 42, i64::MAX as u64, u64::MAX] {
                let mut memory = input;
                assert_eq!(unsafe { run(&mut memory) }, input, "load tagged={tagged_load}, store tagged={tagged_store}");
                assert_eq!(memory, 0);
            }
        }
    }
}

/// Builds the lane-product kernel: each input is a u32x4 optionally shuffled by `shuffle`, widened low, multiplied, stored.
fn widening_multiply_function(isa: &dyn cranelift_codegen::isa::TargetIsa, shuffle: Option<(u8, bool)>) -> ir::Function {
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
    builder.ins().store(MemFlagsData::trusted(), product, args[2], 0);
    builder.ins().return_(&[]);
    builder.finalize(isa.frontend_config());
    function
}

/// Loads one u32x4 input, shuffled from it and a poisoned vector by the selector when there is one.
fn shuffled_lane_input(builder: &mut FunctionBuilder<'_>, shuffle: Option<(u8, bool)>, address: ir::Value) -> ir::Value {
    let value = builder.ins().load(types::I8X16, MemFlagsData::trusted(), address, 0);
    let value = if let Some((selector, rhs)) = shuffle {
        let lanes: Vec<u8> = (0..16).map(|byte| {
            ((selector >> ((byte / 4) * 2)) & 3) * 4 + byte % 4 + if rhs { 16 } else { 0 }
        }).collect();
        let mask = builder.func.dfg.immediates.push(ir::ConstantData::from(lanes));
        let poison = builder.func.dfg.constants.insert(ir::ConstantData::from(vec![0x5a; 16]));
        let poison = builder.ins().vconst(types::I8X16, poison);
        let (left, right) = if rhs { (poison, value) } else { (value, poison) };
        builder.ins().shuffle(left, right, mask)
    } else { value };
    builder.ins().bitcast(types::I32X4, MemFlagsData::new().with_endianness(ir::Endianness::Little), value)
}

#[test]
fn native_unsigned_widening_multiply_preserves_lane_products() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    // Exhaust both single-input shuffle encodings and all lane selectors,
    // including the unaffected cases, against scalar unsigned products.
    for shuffle in std::iter::once(None).chain(
        (0..=u8::MAX).flat_map(|mask| [Some((mask, false)), Some((mask, true))]),
    ) {
        let function = widening_multiply_function(&*isa, shuffle);
        let code = compile_native_function(function, isa.as_ref(), usize::MAX, CodeMemory::new).unwrap();
        // SAFETY: generated code reads two four-u32 inputs and writes two u64 outputs.
        // All arrays below outlive the call, as does the executable code mapping.
        let multiply = unsafe {
            std::mem::transmute::<*mut u8, unsafe extern "C" fn(*const u32, *const u32, *mut u64)>(code.pointer())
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
                let indices = shuffle.map_or([0, 1], |(selector, _)| [usize::from(selector & 3), usize::from((selector >> 2) & 3)]);
                let expected = indices.map(|index| u64::from(left[index]) * u64::from(right[index]));
                assert_eq!(actual, expected, "shuffle {shuffle:?}, inputs {left:?} * {right:?}");
            }
        }
    }
}
