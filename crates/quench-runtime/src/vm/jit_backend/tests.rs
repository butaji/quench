//! The tests of `vm::jit_backend`: the lowering of a probe function, the code budget and publication failures.
use super::*;
use cranelift_codegen::ir::{self, AbiParam, InstBuilder, types};
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};

fn no_passes_before(_: &mut ir::Function) {}

fn no_passes_after(_: &mut ir::Function) -> bool {
    false
}

const NO_PASSES: BranchPasses = BranchPasses {
    before: no_passes_before,
    after_branches: no_passes_after,
};

fn function(isa: &TargetIsa, calls_import: bool) -> ir::Function {
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature.returns.push(AbiParam::new(types::I32));
    let mut function =
        ir::Function::with_name_signature(ir::UserFuncName::user(0, 0), signature.clone());
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut function, &mut context);
    let block = builder.create_block();
    builder.switch_to_block(block);
    builder.seal_block(block);
    let result = if calls_import {
        let signature = builder.import_signature(signature);
        let name = builder
            .func
            .declare_imported_user_function(ir::UserExternalName::new(0, 1));
        let callee = builder.import_function(ir::ExtFuncData {
            name: ir::ExternalName::user(name),
            signature,
            colocated: false,
            patchable: false,
        });
        let call = builder.ins().call(callee, &[]);
        builder.inst_results(call)[0]
    } else {
        builder.ins().iconst(types::I32, 0)
    };
    builder.ins().return_(&[result]);
    builder.finalize(isa.frontend_config());
    function
}

#[test]
fn symbolic_calls_survive_compilation() {
    let isa = target_isa().expect("host target");
    compile_function(
        function(&*isa, true),
        &*isa,
        &NO_PASSES,
        None,
        |compiled, function| {
            assert!(!compiled.buffer.relocs().is_empty());
            assert!(compiled.buffer.relocs().iter().any(|relocation| {
                let cranelift_codegen::RelocTarget::ExternalName(ir::ExternalName::User(name)) =
                    &relocation.target
                else {
                    return false;
                };
                function
                    .params
                    .user_named_funcs()
                    .get(*name)
                    .is_some_and(|name| name.namespace == 0 && name.index == 1)
            }));
            Ok(())
        },
    )
    .unwrap();
}

#[test]
fn code_budget_is_checked_before_publication_and_admits_exact_size() {
    let isa = target_isa().expect("host target");
    let size = compile_function(
        function(&*isa, false),
        &*isa,
        &NO_PASSES,
        None,
        |code, _| Ok(code.code_buffer().len()),
    )
    .unwrap();
    let rejected = compile_function(
        function(&*isa, false),
        &*isa,
        &NO_PASSES,
        Some(size - 1),
        |_, _| panic!("oversized code must not be published"),
    );
    assert_eq!(
        rejected,
        Err::<(), _>(NativeCompileRejection::CodeSizeBudget)
    );
    compile_function(
        function(&*isa, false),
        &*isa,
        &NO_PASSES,
        Some(size),
        |_, _| Ok(()),
    )
    .unwrap();
}

#[test]
fn publication_failure_is_preserved() {
    let isa = target_isa().expect("host target");
    let result = compile_function(function(&*isa, false), &*isa, &NO_PASSES, None, |_, _| {
        Err::<(), _>(NativeCompileRejection::Publish)
    });
    assert_eq!(result, Err(NativeCompileRejection::Publish));
}
