//! The harness: each row's function compiled through `Emit`, and the fewest instructions of its fast path.

use super::*;
use super::cases::Case;

/// The signature of a harness over operands of `kinds` and a result pointer.
fn harness_signature(isa: &dyn quench_emit::codegen::isa::TargetIsa, kinds: [Domain; 2]) -> Signature {
    let home = |kind: Domain| {
        if kind == Domain::Int32 {
            types::I32
        } else {
            types::F64
        }
    };
    let mut signature = Signature::new(isa.default_call_conv());
    signature.params.extend([
        AbiParam::new(home(kinds[0])),
        AbiParam::new(home(kinds[1])),
        AbiParam::new(types::I64),
    ]);
    signature
}

/// The word a row defined, or why it defined none on its facts.
fn defined(
    stage: &mut Emit<'_, '_>,
    frame: &mut EmitNumberFrame,
    operation: NumberOperation,
) -> Result<ir::Value, String> {
    match staged::step_of::<staged::op_kind::kind_types::Number_, _, _>(
        stage,
        frame,
        staged::Operation::Number(operation),
    ) {
        staged::Step::Value(predicate)
            if matches!(
                operation,
                NumberOperation::Relation(RelationOperation { .. })
            ) =>
        {
            Ok(predicate)
        }
        staged::Step::Value(_) => frame.values[usize::from(DESTINATION)]
            .map(|(word, _)| word)
            .ok_or_else(|| "defines no destination".to_owned()),
        staged::Step::Unresolved => Err("unresolved on its facts".to_owned()),
        staged::Step::Control(_) => Err("transfers control".to_owned()),
    }
}

/// The code of `operation` (`None`: the harness, defining its first operand) on operands of `kinds`.
fn compiled(
    isa: &dyn quench_emit::codegen::isa::TargetIsa,
    operation: Option<NumberOperation>,
    kinds: [Domain; 2],
) -> Result<Vec<u8>, String> {
    let mut native =
        ir::Function::with_name_signature(UserFuncName::user(0, 0), harness_signature(isa, kinds));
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
    };
    let mut frame = EmitNumberFrame {
        values: [Some((left, kinds[0])), Some((right, kinds[1])), None],
        miss,
    };
    let word = operation.map_or(Ok(left), |op| defined(&mut stage, &mut frame, op))?;
    // The result pointer receives the word as 64 bits, as the production result store writes it.
    let widen = builder.func().dfg.value_type(word) == types::I32;
    emitted_words::store_result(&mut builder, MemFlagsData::trusted(), result, word, widen);
    emitted_words::leave(&mut builder, &[]);
    builder.switch_to_block(miss);
    emitted_words::leave(&mut builder, &[]);
    builder.seal_all_blocks();
    builder.finalize(isa.frontend_config());
    quench_emit::jit_backend::compile_function(native, isa, None, |compiled, _| {
        Ok(compiled.code_buffer().to_vec())
    })
    .map_err(|rejection| format!("{rejection:?}"))
}

/// The fewest instructions from the entry of `code` to a return, a trap ending a leaving path; `None`
/// where no return is reached, or an indirect branch's targets are unknown.
fn fast_path(code: &[u8]) -> Option<usize> {
    let instructions: Vec<Instruction> = Decoder::with_ip(u64::BITS, code, 0, DecoderOptions::NONE)
        .into_iter()
        .collect();
    let mut executed = vec![0_usize; instructions.len()];
    executed[0] = 1;
    let mut queue = VecDeque::from([0]);
    while let Some(index) = queue.pop_front() {
        let instruction = &instructions[index];
        let target = || {
            instructions
                .binary_search_by_key(&instruction.near_branch_target(), Instruction::ip)
                .ok()
        };
        let successors = match instruction.flow_control() {
            FlowControl::Return => return Some(executed[index]),
            FlowControl::Next | FlowControl::Call | FlowControl::IndirectCall => {
                [Some(index + 1), None]
            }
            FlowControl::UnconditionalBranch => [target(), None],
            FlowControl::ConditionalBranch => [Some(index + 1), target()],
            FlowControl::Exception | FlowControl::Interrupt => [None, None],
            FlowControl::IndirectBranch | FlowControl::XbeginXabortXend => return None,
        };
        for next in successors
            .into_iter()
            .flatten()
            .filter(|&next| next < instructions.len())
        {
            if executed[next] == 0 {
                executed[next] = executed[index] + 1;
                queue.push_back(next);
            }
        }
    }
    None
}

/// The predicted fast-path instructions of `case`, the harness on the same operands subtracted.
pub(super) fn predicted(isa: &dyn quench_emit::codegen::isa::TargetIsa, case: &Case) -> Result<usize, String> {
    let path = |operation| {
        fast_path(&compiled(isa, operation, case.kinds)?)
            .ok_or_else(|| "no decodable path to its return".to_owned())
    };
    Ok(path(Some(case.operation))?.saturating_sub(path(None)?))
}
