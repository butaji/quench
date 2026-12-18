//! Row code: each staged Number row compiled through `Emit` as a one-row function, and its miss and return.

use super::*;

fn return_defined(
    builder: &mut Builder<'_>,
    defined: Option<(ir::Value, Domain)>,
    result: ir::Value,
    miss: ir::Block,
) {
    match defined {
        Some((word, fact)) => {
            // The result pointer receives the word as 64 bits: an integer zero-extended, a binary64's bits.
            let widen = builder.func().dfg.value_type(word) == types::I32;
            emitted_words::store_result(builder, MemFlagsData::trusted(), result, word, widen);
            let status = if fact == Domain::Int32 {
                DEFINED_INT32
            } else {
                DEFINED_FLOAT64
            };
            emitted_words::exit_with_status(builder, status as i64, None);
        }
        None => {
            emitted_words::goto(builder, miss, &[]);
        }
    }
}

/// The signature of a row function: two operand words and a result pointer, returning a status.
fn row_signature(isa: &dyn quench_emit::codegen::isa::TargetIsa) -> Signature {
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([AbiParam::new(types::I64); 3]);
    signature.returns.push(AbiParam::new(types::I64));
    signature
}

/// Native code running `operation` on operands of the representations `kinds`, passed as words
/// (`fn(left, right, result) -> status`): `LEFT` where it leaves, else the defined word's
/// representation with the word stored at `result`. A relation defines its predicate as an int32.
pub(super) fn compiled_row(
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
    operation: NumberOperation,
    kinds: [Domain; 2],
) -> CodeMemory {
    let mut native =
        ir::Function::with_name_signature(UserFuncName::user(0, 0), row_signature(isa));
    let mut context = FunctionBuilderContext::new();
    let mut builder = Builder::new(&mut native, &mut context);
    let entry = builder.create_block();
    builder.append_block_params_for_function_params(entry);
    builder.switch_to_block(entry);
    let [left, right, result] = builder.block_params(entry).try_into().unwrap();
    let miss = builder.create_block();
    let mut stage = Emit {
        builder: &mut builder,
        property_values: None,
        gate: None,
        payload: None,
        counts_clear_proven: false,
    };
    let [left, right] = [(left, kinds[0]), (right, kinds[1])].map(|(word, kind)| match kind {
        Domain::Int32 => (stage.narrow(word), kind),
        Domain::Float64 => (stage.f64_from_bits(word), kind),
    });
    let mut frame = EmitNumberFrame {
        values: [Some(left), Some(right), None],
        miss,
    };
    let defined = defined_word(&mut stage, &mut frame, operation);
    return_defined(&mut builder, defined, result, miss);
    builder.switch_to_block(miss);
    emitted_words::exit_with_status(&mut builder, LEFT as i64, None);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    compile_row(isa, native)
}

/// The machine code of the finished row function `native`.
fn compile_row(isa: &dyn quench_emit::codegen::isa::TargetIsa, native: ir::Function) -> CodeMemory {
    quench_emit::jit_backend::compile_function(native, isa, None, |compiled, _| {
        CodeMemory::new(compiled.code_buffer())
            .ok_or(quench_emit::jit_backend::NativeCompileRejection::Publish)
    })
    .unwrap()
}

/// The word and representation `operation` defines on `frame`'s facts, `None` where it is unresolved.
fn defined_word(
    stage: &mut Emit<'_, '_>,
    frame: &mut EmitNumberFrame,
    operation: NumberOperation,
) -> Option<(ir::Value, Domain)> {
    let step = staged::step_of::<staged::op_kind::kind_types::Number_, _, _>(
        stage,
        frame,
        staged::Operation::Number(operation),
    );
    match step {
        staged::Step::Value(predicate)
            if matches!(
                operation,
                NumberOperation::Relation(RelationOperation { .. })
            ) =>
        {
            Some((predicate, Domain::Int32))
        }
        staged::Step::Value(_) => Some(frame.values[2].expect("a row defines its destination")),
        staged::Step::Unresolved => None,
        staged::Step::Control(_) => panic!("a Number row transfers no control"),
    }
}
