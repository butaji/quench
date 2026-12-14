//! Branch select lowering tests: diamond branches.

use cranelift_frontend::FunctionBuilder;
use super::*;
use crate::ext_traits::*;

#[test]
fn diamonds_require_total_integer_operations_and_preserve_verified_ssa() {
    #[cfg(feature = "jit")]
    let publication = super::super::super::CodePublication::ExecutableMemory;
    #[cfg(not(feature = "jit"))]
    let publication = super::super::super::CodePublication::RelocatableObject;
    let isa = super::super::super::target_isa_for("speed", publication).unwrap();
    for operation in [
        Operation::Bitwise,
        Operation::RepresentedBitwise,
        Operation::CompareSelect,
        Operation::DeadCompareSelect,
        Operation::LiveCompareSelect,
        Operation::AliasLiveCompareSelect,
        Operation::NumericConversion,
        Operation::Division,
        Operation::Load,
        Operation::DeadLoad,
        Operation::DeadAtomic,
        Operation::DeadConversion,
        Operation::DeadCall,
    ] {
        check_diamond(&*isa, &operation);
    }
}

/// One diamond: the left arm shifts the input, the right arm runs `operation`, and the join
/// returns the merged value. The function must verify, and `convert` must report the rows
/// the assertion below names.
fn check_diamond(isa: &dyn cranelift_codegen::isa::TargetIsa, operation: &Operation) {
    let mut function = typed_fixture_function(isa, &[ir::types::I32], ir::types::I32);
    let mut alias = None;
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let entry = builder.create_block();
    let left = builder.create_block();
    let right = builder.create_block();
    let join = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(join, ir::types::I32);
    builder.switch_to_block(entry);
    let input = builder.block_params(entry)[0];
    builder.ins().brif(input, left, &[], right, &[]);
    builder.switch_to_block(left);
    let left_value = builder.ins().sshr_imm_u(input, 1);
    builder.ins().jump(join, &[left_value.into()]);
    builder.switch_to_block(right);
    let right_value = right_arm_value(&mut builder, isa, operation, input, &mut alias);
    builder.ins().jump(join, &[right_value.into()]);
    builder.switch_to_block(join);
    let result = builder.block_params(join)[0];
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    apply_alias(&mut function, alias);
    assert_eq!(convert(&mut function), diamond_conversions(operation));
    cranelift_codegen::verify_function(&function, isa).unwrap();
}

/// How many rows `convert` reports for a diamond whose right arm runs `operation`.
fn diamond_conversions(operation: &Operation) -> usize {
    usize::from(matches!(
        operation,
        Operation::Bitwise
            | Operation::RepresentedBitwise
            | Operation::CompareSelect
            | Operation::DeadCompareSelect
    ))
}

/// The represented bitwise row: the bitwise result round-trips through a float32.
fn represented_bitwise_value(builder: &mut FunctionBuilder, input: ir::Value) -> ir::Value {
    let bits = builder.ins().bxor_imm_u(input, 1);
    let float = builder
        .ins()
        .bitcast(ir::types::F32, ir::MemFlagsData::new(), bits);
    let bits = builder
        .ins()
        .bitcast(ir::types::I32, ir::MemFlagsData::new(), float);
    let wide = builder.ins().sextend(ir::types::I64, bits);
    builder.ins().ireduce(ir::types::I32, wide)
}

/// The load row: an i32 load from the zero address.
fn load_value(builder: &mut FunctionBuilder) -> ir::Value {
    let address = builder.ins().iconst(ir::types::I64, 0);
    builder
        .ins()
        .load(ir::types::I32, ir::MemFlagsData::new(), address, 0)
}

/// Drops the copy an alias-live row made, so its uses read the select directly.
fn apply_alias(function: &mut ir::Function, alias: Option<(ir::Inst, ir::Inst)>) {
    if let Some((destination, source)) = alias {
        function.dfg.replace_with_aliases(destination, source);
        function.layout.remove_inst(destination);
    }
}

/// The value the right arm of a diamond computes from `input`.
fn right_arm_value(
    builder: &mut FunctionBuilder,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    operation: &Operation,
    input: ir::Value,
    alias: &mut Option<(ir::Inst, ir::Inst)>,
) -> ir::Value {
    match operation {
        Operation::Bitwise => builder.ins().bxor_imm_u(input, 1),
        Operation::RepresentedBitwise => represented_bitwise_value(builder, input),
        Operation::CompareSelect
        | Operation::DeadCompareSelect
        | Operation::LiveCompareSelect
        | Operation::AliasLiveCompareSelect => {
            compare_select_value(builder, operation, input, alias)
        }
        Operation::DeadLoad
        | Operation::DeadAtomic
        | Operation::DeadConversion
        | Operation::DeadCall => {
            dead_operation_effect(builder, isa, operation, input);
            builder.ins().iconst(ir::types::I32, 1)
        }
        Operation::NumericConversion => {
            let float = builder
                .ins()
                .bitcast(ir::types::F32, ir::MemFlagsData::new(), input);
            builder.ins().fcvt_to_sint(ir::types::I32, float)
        }
        Operation::Division => {
            let zero = builder.ins().iconst(ir::types::I32, 0);
            builder.ins().sdiv(input, zero)
        }
        Operation::Load => load_value(builder),
    }
}

/// The compare-and-select rows. An alias-live row also records the copy it makes of the select,
/// so the function can later drop the select in favour of the copy.
fn compare_select_value(
    builder: &mut FunctionBuilder,
    operation: &Operation,
    input: ir::Value,
    alias: &mut Option<(ir::Inst, ir::Inst)>,
) -> ir::Value {
    if matches!(operation, Operation::DeadCompareSelect) {
        builder.ins().bor_imm_u(input, 42);
    }
    let selected = compared_select(builder, operation, input);
    if matches!(operation, Operation::AliasLiveCompareSelect) {
        let copy = builder.ins().iconst(ir::types::I32, 0);
        let ir::ValueDef::Result(source, _) = builder.func.dfg.value_def(selected) else {
            unreachable!()
        };
        let ir::ValueDef::Result(destination, _) = builder.func.dfg.value_def(copy) else {
            unreachable!()
        };
        *alias = Some((destination, source));
        copy
    } else {
        selected
    }
}

/// The select of `input` against zero, or of `input` plus one for the live rows.
fn compared_select(
    builder: &mut FunctionBuilder,
    operation: &Operation,
    input: ir::Value,
) -> ir::Value {
    let value = if matches!(
        operation,
        Operation::LiveCompareSelect | Operation::AliasLiveCompareSelect
    ) {
        builder.ins().iadd_imm_s(input, 1)
    } else {
        input
    };
    let holds = builder
        .ins()
        .icmp_imm_s(ir::condcodes::IntCC::SignedLessThan, value, 0);
    let yes = builder.ins().iconst(ir::types::I32, 17);
    let no = builder.ins().iconst(ir::types::I32, -5);
    builder.ins().select(holds, yes, no)
}

/// The rows whose result is dead: only their effects reach the function.
fn dead_operation_effect(
    builder: &mut FunctionBuilder,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    operation: &Operation,
    input: ir::Value,
) {
    match operation {
        Operation::DeadLoad => {
            let address = builder.ins().iconst(ir::types::I64, 0);
            builder
                .ins()
                .load(ir::types::I32, ir::MemFlagsData::new(), address, 0);
        }
        Operation::DeadAtomic => {
            let address = builder.ins().iconst(ir::types::I64, 0);
            builder
                .ins()
                .atomic_load(ir::types::I32, ir::MemFlagsData::trusted(), address);
        }
        Operation::DeadConversion => {
            let float = builder
                .ins()
                .bitcast(ir::types::F32, ir::MemFlagsData::new(), input);
            builder.ins().fcvt_to_sint(ir::types::I32, float);
        }
        Operation::DeadCall => dead_call(builder, isa),
        _ => unreachable!(),
    }
}

/// A call to an imported function that returns one i32 and whose result is dropped.
fn dead_call(builder: &mut FunctionBuilder, isa: &dyn cranelift_codegen::isa::TargetIsa) {
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature.returns.push(ir::AbiParam::new(ir::types::I32));
    let signature = builder.import_signature(signature);
    let name = builder
        .func
        .declare_imported_user_function(ir::UserExternalName::new(0, 1));
    let target = builder.import_function(ir::ExtFuncData {
        name: ir::ExternalName::user(name),
        signature,
        colocated: false,
        patchable: false,
    });
    builder.ins().call(target, &[]);
}

#[test]
fn a_branch_whose_edges_share_one_arm_keeps_its_blocks() {
    #[cfg(feature = "jit")]
    let publication = super::super::super::CodePublication::ExecutableMemory;
    #[cfg(not(feature = "jit"))]
    let publication = super::super::super::CodePublication::RelocatableObject;
    let isa = super::super::super::target_isa_for("speed", publication).unwrap();
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature.params.push(ir::AbiParam::new(ir::types::I32));
    signature.returns.push(ir::AbiParam::new(ir::types::I32));
    let mut function = ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let [entry, arm, join] = [(); 3].map(|_| builder.create_block());
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(join, ir::types::I32);
    builder.switch_to_block(entry);
    let input = builder.block_params(entry)[0];
    builder.ins().brif(input, arm, &[], arm, &[]);
    builder.switch_to_block(arm);
    let value = builder.ins().bxor_imm_u(input, 1);
    builder.ins().jump(join, &[value.into()]);
    builder.switch_to_block(join);
    let result = builder.block_params(join)[0];
    builder.ins().return_(&[result]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    assert_eq!(convert(&mut function), 0);
    assert_eq!(function.layout.entry_block(), Some(entry));
    cranelift_codegen::verify_function(&function, &*isa).unwrap();
}

#[test]
fn integer_compare_width_is_checked_even_when_its_result_is_i8() {
    #[cfg(feature = "jit")]
    let publication = super::super::super::CodePublication::ExecutableMemory;
    #[cfg(not(feature = "jit"))]
    let publication = super::super::super::CodePublication::RelocatableObject;
    let isa = super::super::super::target_isa_for("speed", publication).unwrap();
    for ty in [
        ir::types::I8,
        ir::types::I16,
        ir::types::I32,
        ir::types::I64,
        ir::types::I128,
        ir::types::I32X4,
    ] {
        let mut function = width_checked_function(&*isa, ty);
        cranelift_codegen::verify_function(&function, &*isa).unwrap();
        assert_eq!(
            convert(&mut function),
            usize::from(ty.is_int() && ty.bits() <= ir::types::I64.bits()),
            "{ty}"
        );
        cranelift_codegen::verify_function(&function, &*isa).unwrap();
    }
}

/// The select's predicate: for vectors, the sign of the i64 condition; for scalars, the signed
/// comparison of the two operands.
fn width_checked_predicate(
    builder: &mut FunctionBuilder,
    vector: bool,
    args: &[ir::Value],
) -> ir::Value {
    if vector {
        builder
            .ins()
            .icmp_imm_s(ir::condcodes::IntCC::SignedLessThan, args[0], 0)
    } else {
        builder
            .ins()
            .icmp(ir::condcodes::IntCC::SignedLessThan, args[1], args[2])
    }
}

/// A select between `yes` and `no` on a comparison of width `ty`, with the vector and scalar
/// forms of the comparison and of the constants.
fn width_checked_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    ty: ir::Type,
) -> ir::Function {
    let vector = ty.is_vector();
    let result_type = if vector { ty } else { ir::types::I64 };
    let mut function = typed_fixture_function(isa, &[ir::types::I64, ty, ty], result_type);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let [entry, left, right, join] = [(); 4].map(|_| builder.create_block());
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(join, result_type);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    let yes = if vector {
        args[1]
    } else {
        builder.ins().iconst(result_type, 1)
    };
    builder.ins().brif(args[0], left, &[], right, &[]);
    builder.switch_to_block(left);
    builder.ins().jump(join, &[yes.into()]);
    builder.switch_to_block(right);
    let predicate = width_checked_predicate(&mut builder, vector, &args);
    let no = if vector {
        args[2]
    } else {
        builder.ins().iconst(result_type, 0)
    };
    let selected = builder.ins().select(predicate, yes, no);
    builder.ins().jump(join, &[selected.into()]);
    builder.switch_to_block(join);
    let result = builder.block_params(join)[0];
    builder.ins().return_(&[result]);
    finish_fixture(builder, isa);
    function
}

#[test]
#[cfg(feature = "jit")]
fn predicated_integer_comparisons_preserve_canonical_results() {
    let isa = super::super::super::target_isa().unwrap();
    for cc in [
        ir::condcodes::IntCC::SignedLessThan,
        ir::condcodes::IntCC::UnsignedLessThan,
    ] {
        let mut function = predicated_comparison_function(&*isa, cc);
        assert_eq!(convert(&mut function), 1);
        cranelift_codegen::verify_function(&function, &*isa).unwrap();
        let memory = super::super::super::compile_function_reading(
            function,
            &*isa,
            None,
            false,
            |compiled, _| {
                Ok(
                    quench_runtime::vm::engine_types::CodeMemory::new(compiled.code_buffer())
                        .expect("executable mapping"),
                )
            },
        )
        .unwrap();
        // SAFETY: the owned code is pure, bounded and has exactly this C signature.
        let run: unsafe extern "C" fn(u64, i32, i32) -> u64 =
            unsafe { std::mem::transmute(memory.pointer()) };
        assert_canonical_results(run, cc);
    }
}

/// `condition != 0 || left cc right`, as the canonical TRUE or FALSE, for every operand pair.
fn assert_canonical_results(
    run: unsafe extern "C" fn(u64, i32, i32) -> u64,
    cc: ir::condcodes::IntCC,
) {
    for condition in [0, 1, 2, u64::MAX] {
        for left in [i32::MIN, -1, 0, 1, i32::MAX] {
            for right in [i32::MIN, -1, 0, 1, i32::MAX] {
                let relation = match cc {
                    ir::condcodes::IntCC::SignedLessThan => left < right,
                    ir::condcodes::IntCC::UnsignedLessThan => (left as u32) < (right as u32),
                    _ => unreachable!(),
                };
                let expected = if condition != 0 || relation {
                    quench_runtime::Value::TRUE
                } else {
                    quench_runtime::Value::FALSE
                };
                assert_eq!(unsafe { run(condition, left, right) }, expected.to_bits());
            }
        }
    }
}

/// The function that selects the canonical TRUE or FALSE by an integer comparison of its two
/// i32 operands, when its i64 condition is nonzero.
fn predicated_comparison_function(
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    cc: ir::condcodes::IntCC,
) -> ir::Function {
    let mut function = typed_fixture_function(
        isa,
        &[ir::types::I64, ir::types::I32, ir::types::I32],
        ir::types::I64,
    );
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let [entry, left, right, join] = [(); 4].map(|_| builder.create_block());
    builder.append_block_params_for_function_params(entry);
    builder.append_block_param(join, ir::types::I64);
    builder.switch_to_block(entry);
    let args = builder.block_params(entry).to_vec();
    let yes = builder
        .ins()
        .iconst(ir::types::I64, quench_runtime::Value::TRUE.to_bits() as i64);
    let no = builder.ins().iconst(
        ir::types::I64,
        quench_runtime::Value::FALSE.to_bits() as i64,
    );
    builder.ins().brif(args[0], left, &[], right, &[]);
    builder.switch_to_block(left);
    builder.ins().jump(join, &[yes.into()]);
    builder.switch_to_block(right);
    let selected = predicated_selection(&mut builder, &args, cc, yes, no);
    builder.ins().jump(join, &[selected.into()]);
    builder.switch_to_block(join);
    let result = builder.block_params(join)[0];
    builder.ins().return_(&[result]);
    finish_fixture(builder, isa);
    function
}

/// The right arm of a predicated comparison: `yes` or `no` by the integer comparison `cc` of the
/// two i32 operands.
fn predicated_selection(
    builder: &mut FunctionBuilder,
    args: &[ir::Value],
    cc: ir::condcodes::IntCC,
    yes: ir::Value,
    no: ir::Value,
) -> ir::Value {
    let bits = builder.ins().uextend(ir::types::I64, args[1]);
    builder
        .ins()
        .bor_imm_u(bits, quench_runtime::value::ValueLayout::INT_TAG as i64);
    let predicate = builder.ins().icmp(cc, args[1], args[2]);
    builder.ins().select(predicate, yes, no)
}
