//! Branch select lowering tests: diamond branches.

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
        let mut signature = ir::Signature::new(isa.default_call_conv());
        signature.params.push(ir::AbiParam::new(ir::types::I32));
        signature.returns.push(ir::AbiParam::new(ir::types::I32));
        let mut function =
            ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature);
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
        let right_value = match operation {
            Operation::Bitwise => builder.ins().bxor_imm_u(input, 1),
            Operation::RepresentedBitwise => {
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
            Operation::CompareSelect
            | Operation::DeadCompareSelect
            | Operation::LiveCompareSelect
            | Operation::AliasLiveCompareSelect => {
                if matches!(operation, Operation::DeadCompareSelect) {
                    builder.ins().bor_imm_u(input, 42);
                }
                let value = if matches!(
                    operation,
                    Operation::LiveCompareSelect | Operation::AliasLiveCompareSelect
                ) {
                    builder.ins().iadd_imm_s(input, 1)
                } else {
                    input
                };
                let holds =
                    builder
                        .ins()
                        .icmp_imm_s(ir::condcodes::IntCC::SignedLessThan, value, 0);
                let yes = builder.ins().iconst(ir::types::I32, 17);
                let no = builder.ins().iconst(ir::types::I32, -5);
                let selected = builder.ins().select(holds, yes, no);
                if matches!(operation, Operation::AliasLiveCompareSelect) {
                    let copy = builder.ins().iconst(ir::types::I32, 0);
                    let ir::ValueDef::Result(source, _) = builder.func.dfg.value_def(selected)
                    else {
                        unreachable!()
                    };
                    let ir::ValueDef::Result(destination, _) = builder.func.dfg.value_def(copy)
                    else {
                        unreachable!()
                    };
                    alias = Some((destination, source));
                    copy
                } else {
                    selected
                }
            }
            Operation::DeadLoad
            | Operation::DeadAtomic
            | Operation::DeadConversion
            | Operation::DeadCall => {
                match operation {
                    Operation::DeadLoad => {
                        let address = builder.ins().iconst(ir::types::I64, 0);
                        builder
                            .ins()
                            .load(ir::types::I32, ir::MemFlagsData::new(), address, 0);
                    }
                    Operation::DeadAtomic => {
                        let address = builder.ins().iconst(ir::types::I64, 0);
                        builder.ins().atomic_load(
                            ir::types::I32,
                            ir::MemFlagsData::trusted(),
                            address,
                        );
                    }
                    Operation::DeadConversion => {
                        let float =
                            builder
                                .ins()
                                .bitcast(ir::types::F32, ir::MemFlagsData::new(), input);
                        builder.ins().fcvt_to_sint(ir::types::I32, float);
                    }
                    Operation::DeadCall => {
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
                    _ => unreachable!(),
                }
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
            Operation::Load => {
                let address = builder.ins().iconst(ir::types::I64, 0);
                builder
                    .ins()
                    .load(ir::types::I32, ir::MemFlagsData::new(), address, 0)
            }
        };
        builder.ins().jump(join, &[right_value.into()]);
        builder.switch_to_block(join);
        let result = builder.block_params(join)[0];
        builder.ins().return_(&[result]);
        builder.seal_all_blocks();
        builder.finalize(isa.frontend_config());
        if let Some((destination, source)) = alias {
            function.dfg.replace_with_aliases(destination, source);
            function.layout.remove_inst(destination);
        }
        assert_eq!(
            convert(&mut function),
            usize::from(matches!(
                operation,
                Operation::Bitwise
                    | Operation::RepresentedBitwise
                    | Operation::CompareSelect
                    | Operation::DeadCompareSelect
            ))
        );
        cranelift_codegen::verify_function(&function, &*isa).unwrap();
    }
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
        let vector = ty.is_vector();
        let result_type = if vector { ty } else { ir::types::I64 };
        let mut signature = ir::Signature::new(isa.default_call_conv());
        signature.params.extend([
            ir::AbiParam::new(ir::types::I64),
            ir::AbiParam::new(ty),
            ir::AbiParam::new(ty),
        ]);
        signature.returns.push(ir::AbiParam::new(result_type));
        let mut function =
            ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature);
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
        let predicate = if vector {
            builder
                .ins()
                .icmp_imm_s(ir::condcodes::IntCC::SignedLessThan, args[0], 0)
        } else {
            builder
                .ins()
                .icmp(ir::condcodes::IntCC::SignedLessThan, args[1], args[2])
        };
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
        builder.seal_all_blocks();
        builder.finalize(isa.frontend_config());
        cranelift_codegen::verify_function(&function, &*isa).unwrap();
        assert_eq!(
            convert(&mut function),
            usize::from(ty.is_int() && ty.bits() <= ir::types::I64.bits()),
            "{ty}"
        );
        cranelift_codegen::verify_function(&function, &*isa).unwrap();
    }
}

#[test]
#[cfg(feature = "jit")]
fn predicated_integer_comparisons_preserve_canonical_results() {
    let isa = super::super::super::target_isa().unwrap();
    for cc in [
        ir::condcodes::IntCC::SignedLessThan,
        ir::condcodes::IntCC::UnsignedLessThan,
    ] {
        let mut signature = ir::Signature::new(isa.default_call_conv());
        signature.params.extend([
            ir::AbiParam::new(ir::types::I64),
            ir::AbiParam::new(ir::types::I32),
            ir::AbiParam::new(ir::types::I32),
        ]);
        signature.returns.push(ir::AbiParam::new(ir::types::I64));
        let mut function =
            ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature);
        let mut context = FunctionBuilderContext::new();
        let mut builder = FunctionBuilder::new(&mut function, &mut context);
        let [entry, left, right, join] = [(); 4].map(|_| builder.create_block());
        builder.append_block_params_for_function_params(entry);
        builder.append_block_param(join, ir::types::I64);
        builder.switch_to_block(entry);
        let args = builder.block_params(entry).to_vec();
        let yes = builder
            .ins()
            .iconst(ir::types::I64, crate::Value::TRUE.to_bits() as i64);
        let no = builder
            .ins()
            .iconst(ir::types::I64, crate::Value::FALSE.to_bits() as i64);
        builder.ins().brif(args[0], left, &[], right, &[]);
        builder.switch_to_block(left);
        builder.ins().jump(join, &[yes.into()]);
        builder.switch_to_block(right);
        let bits = builder.ins().uextend(ir::types::I64, args[1]);
        builder
            .ins()
            .bor_imm_u(bits, crate::value::ValueLayout::INT_TAG as i64);
        let predicate = builder.ins().icmp(cc, args[1], args[2]);
        let selected = builder.ins().select(predicate, yes, no);
        builder.ins().jump(join, &[selected.into()]);
        builder.switch_to_block(join);
        let result = builder.block_params(join)[0];
        builder.ins().return_(&[result]);
        builder.seal_all_blocks();
        builder.finalize(isa.frontend_config());
        assert_eq!(convert(&mut function), 1);
        cranelift_codegen::verify_function(&function, &*isa).unwrap();
        let memory = super::super::super::compile_function_reading(
            function,
            &*isa,
            None,
            false,
            |compiled, _| {
                Ok(
                    crate::vm::engine_types::CodeMemory::new(compiled.code_buffer())
                        .expect("executable mapping"),
                )
            },
        )
        .unwrap();
        // SAFETY: the owned code is pure, bounded and has exactly this C signature.
        let run: unsafe extern "C" fn(u64, i32, i32) -> u64 =
            unsafe { std::mem::transmute(memory.pointer()) };
        for condition in [0, 1, 2, u64::MAX] {
            for left in [i32::MIN, -1, 0, 1, i32::MAX] {
                for right in [i32::MIN, -1, 0, 1, i32::MAX] {
                    let relation = match cc {
                        ir::condcodes::IntCC::SignedLessThan => left < right,
                        ir::condcodes::IntCC::UnsignedLessThan => (left as u32) < (right as u32),
                        _ => unreachable!(),
                    };
                    let expected = if condition != 0 || relation {
                        crate::Value::TRUE
                    } else {
                        crate::Value::FALSE
                    };
                    assert_eq!(unsafe { run(condition, left, right) }, expected.to_bits());
                }
            }
        }
    }
}
