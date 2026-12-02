use super::*;

#[cfg(target_arch = "aarch64")]
#[test]
fn aarch64_logical_right_shift_selection_preserves_all_integer_widths() {
    let isa = quench_runtime::vm::jit_backend::target_isa().unwrap();
    for ty in [types::I8, types::I16, types::I32, types::I64] {
        let width = ty.bits();
        for operation in [NumberBitwise::And, NumberBitwise::Or, NumberBitwise::Xor] {
            for signed in [false, true] {
                for reversed in [false, true] {
                    for count in [0_u64, 1, 17, 31, 32, 63, 64, u64::MAX] {
                        let bytes =
                            compile_logical_shift(&*isa, ty, operation, signed, reversed, count);
                        if width >= u32::BITS && count == 17 {
                            assert_right_shift_folds(&bytes, ty, operation, signed, reversed);
                        }
                        let memory = CodeMemory::new(&bytes).unwrap();
                        // SAFETY: this verified native function has exactly two
                        // u64 inputs and one u64 result under the host C ABI.
                        let entry = unsafe {
                            std::mem::transmute::<*mut u8, unsafe extern "C" fn(u64, u64) -> u64>(
                                memory.pointer(),
                            )
                        };
                        assert_logical_shift_results(entry, ty, operation, signed, reversed, count);
                    }
                }
            }
        }
    }
}

/// The function of one logical operation over two `ty` inputs, with the right operand shifted by
/// `count` (arithmetically when `signed`), as the machine code the backend emits for it.
#[cfg(target_arch = "aarch64")]
// HAND-WRITTEN [emits machine code by hand]
// Why: builds a Cranelift test function by hand to check the logical shift lowering against the target ISA.
// Delete by: the emit projection of the shift row, through the emit driver in compiled/emit_machine, should replace this hand build.
fn compile_logical_shift(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
    operation: NumberBitwise,
    signed: bool,
    reversed: bool,
    count: u64,
) -> Vec<u8> {
    const TEST_NAMESPACE: u32 = u32::from_be_bytes(*b"QLSH");
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature
        .params
        .extend([AbiParam::new(types::I64), AbiParam::new(types::I64)]);
    signature.returns.push(AbiParam::new(types::I64));
    let mut function =
        ir::Function::with_name_signature(UserFuncName::user(TEST_NAMESPACE, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let block = builder.create_block();
    builder.append_block_params_for_function_params(block);
    builder.switch_to_block(block);
    let args = builder.block_params(block).to_vec();
    let result = logical_shift_value(&mut builder, ty, operation, signed, reversed, count, &args);
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    compile_built(isa, function)
}

/// The machine code of a built test `function`.
#[cfg(target_arch = "aarch64")]
fn compile_built(isa: &dyn cranelift_codegen::isa::TargetIsa, function: ir::Function) -> Vec<u8> {
    let mut compiler = cranelift_codegen::Context::for_function(function);
    let compiled = compiler
        .compile(
            isa,
            &mut cranelift_codegen::control::ControlPlane::default(),
        )
        .unwrap();
    compiled.buffer.data().to_vec()
}

/// The logical operation over the two parameters, with the right operand shifted by `count`, at the
/// width `ty` and widened to 64 bits.
#[cfg(target_arch = "aarch64")]
// HAND-WRITTEN [emits machine code by hand]
// Why: emits the shift instructions itself for the logical shift value, choosing the width and sign.
// Delete by: the emit projection of the staged shift row, via compiled/emit_machine, should build these; this test then checks it.
fn logical_shift_value(
    builder: &mut FunctionBuilder<'_>,
    ty: ir::Type,
    operation: NumberBitwise,
    signed: bool,
    reversed: bool,
    count: u64,
    args: &[ir::Value],
) -> ir::Value {
    let left = at_width(builder, ty, args[0]);
    let right = at_width(builder, ty, args[1]);
    let shifted = if signed {
        builder.ins().sshr_imm_u(right, count as i64)
    } else {
        builder.ins().ushr_imm_u(right, count as i64)
    };
    let (left, right) = if reversed {
        (shifted, left)
    } else {
        (left, shifted)
    };
    let result = match operation {
        NumberBitwise::And => builder.ins().band(left, right),
        NumberBitwise::Or => builder.ins().bor(left, right),
        NumberBitwise::Xor => builder.ins().bxor(left, right),
        _ => unreachable!("logical operation matrix"),
    };
    let result = if ty == types::I64 {
        result
    } else {
        builder.ins().uextend(types::I64, result)
    };
    result
}

/// Asserts that a 17-bit right shift folded into the shifted-register form of the logical operation.
#[cfg(target_arch = "aarch64")]
fn assert_right_shift_folds(
    bytes: &[u8],
    ty: ir::Type,
    operation: NumberBitwise,
    signed: bool,
    reversed: bool,
) {
    // A64 Logical (shifted register): fixed class bits, N=0; shift kind
    // occupies bits23:22. The test checks actual emitted instructions.
    const LOGICAL_CLASS_MASK: u32 = 0x1f20_0000;
    const LOGICAL_CLASS: u32 = 0x0a00_0000;
    const SHIFT_KIND_OFFSET: u32 = 22;
    const SHIFT_KIND_MASK: u32 = 0b11 << SHIFT_KIND_OFFSET;
    const LSR_KIND: u32 = 0b01 << SHIFT_KIND_OFFSET;
    const ASR_KIND: u32 = 0b10 << SHIFT_KIND_OFFSET;
    let kind = if signed { ASR_KIND } else { LSR_KIND };
    assert!(
        bytes
            .as_chunks::<{ std::mem::size_of::<u32>() }>()
            .0
            .iter()
            .any(|bytes| {
                let word = u32::from_le_bytes(*bytes);
                word & LOGICAL_CLASS_MASK == LOGICAL_CLASS && word & SHIFT_KIND_MASK == kind
            }),
        "right shift must fold: {ty} operation{operation:?} signed{signed} reversed{reversed}"
    );
}

/// Runs the compiled logical function on each operand pair and checks it against the reference shift.
#[cfg(target_arch = "aarch64")]
fn assert_logical_shift_results(
    entry: unsafe extern "C" fn(u64, u64) -> u64,
    ty: ir::Type,
    operation: NumberBitwise,
    signed: bool,
    reversed: bool,
    count: u64,
) {
    let width = ty.bits();
    let mask = u64::MAX >> (u64::BITS - width);
    for left in [0, 1, u64::MAX, 1_u64 << (width - 1)] {
        for right in [0, 1, u64::MAX, 1_u64 << (width - 1)] {
            let shift = count as u32 & (width - 1);
            let right = right & mask;
            let shifted = if signed {
                let widened = ((right << (u64::BITS - width)) as i64) >> (u64::BITS - width);
                (widened >> shift) as u64 & mask
            } else {
                right >> shift
            };
            let expected = match operation {
                NumberBitwise::And => left & shifted,
                NumberBitwise::Or => left | shifted,
                NumberBitwise::Xor => left ^ shifted,
                _ => unreachable!("logical operation matrix"),
            } & mask;
            assert_eq!(
                unsafe { entry(left, right) },
                expected,
                "{ty} operation{operation:?} signed{signed} reversed{reversed} shift{count}"
            );
        }
    }
}
