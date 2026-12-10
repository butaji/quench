//! Block parameters every predecessor passes one value to: trivial phis (Braun et al., "Simple and Efficient
//! Construction of Static Single Assignment Form", CC 2013). Cranelift's SSA builder drops such a parameter when it
//! seals the block, but not one it kept while a predecessor still held a placeholder that later collapsed into this
//! very parameter: sealed all at once, a loop header and the merge before its back edge pass a value the loop never
//! changes back and forth. A pointer so passed is a fresh root on every pass, spilled at the header and reloaded in
//! each arm. A parameter whose arguments are all itself or one other value is that value; dropping one can make
//! another trivial, so the removal runs to its fixpoint (Braun et al.'s `tryRemoveTrivialPhi` recursion).
use cranelift_codegen::entity::SecondaryMap;
use cranelift_codegen::ir::{self, BlockArg};

/// A branch into a block: the instruction, and which of its destinations it is.
type Incoming = (ir::Inst, usize);

/// Replaces each trivial block parameter of `function` with the one value it receives (module docs).
pub fn remove_trivial_params(function: &mut ir::Function) {
    while remove_once(function) {}
}

/// Removes the trivial parameters of the function's blocks as they stand; whether it removed any.
fn remove_once(function: &mut ir::Function) -> bool {
    let incoming = incoming(function);
    let entry = function.layout.entry_block();
    let mut removed = false;
    for block in function.layout.blocks().collect::<Vec<_>>() {
        let Some(calls) = incoming[block].as_deref().filter(|_| Some(block) != entry) else {
            continue;
        };
        let params = function.dfg.block_params(block).to_vec();
        for (index, param) in params.into_iter().enumerate().rev() {
            if let Some(value) = sole_argument(&function.dfg, calls, index, param) {
                remove(&mut function.dfg, calls, index, (param, value));
                removed = true;
            }
        }
    }
    removed
}

/// Each block's incoming branches, or `None` where one is not a plain `jump` or `brif`: a table's or a `try_call`'s
/// destinations may be shared or carry results, and are left as they are.
fn incoming(function: &ir::Function) -> SecondaryMap<ir::Block, Option<Vec<Incoming>>> {
    let dfg = &function.dfg;
    let mut incoming: SecondaryMap<ir::Block, Option<Vec<Incoming>>> = SecondaryMap::new();
    let mut opaque = Vec::new();
    for inst in function
        .layout
        .blocks()
        .flat_map(|block| function.layout.block_insts(block))
    {
        let plain = matches!(
            dfg.insts[inst].opcode(),
            ir::Opcode::Jump | ir::Opcode::Brif
        );
        let destinations =
            dfg.insts[inst].branch_destination(&dfg.jump_tables, &dfg.exception_tables);
        for (at, call) in destinations.iter().enumerate() {
            let block = call.block(&dfg.value_lists);
            match plain {
                true => incoming[block]
                    .get_or_insert_with(Vec::new)
                    .push((inst, at)),
                false => opaque.push(block),
            }
        }
    }
    for block in opaque {
        incoming[block] = None;
    }
    incoming
}

/// The one value other than `param` that `calls` pass as parameter `index`, if they pass exactly one.
fn sole_argument(
    dfg: &ir::DataFlowGraph,
    calls: &[Incoming],
    index: usize,
    param: ir::Value,
) -> Option<ir::Value> {
    let mut sole = None;
    for &(inst, at) in calls {
        let call = dfg.insts[inst].branch_destination(&dfg.jump_tables, &dfg.exception_tables)[at];
        let BlockArg::Value(value) = call.args(&dfg.value_lists).nth(index)? else {
            return None;
        };
        let value = dfg.resolve_aliases(value);
        if value != param && sole.replace(value).is_some_and(|other| other != value) {
            return None;
        }
    }
    sole
}

/// Drops parameter `index`, `param`, from its block and its argument from `calls`, and makes `param` an alias of
/// `value`.
fn remove(
    dfg: &mut ir::DataFlowGraph,
    calls: &[Incoming],
    index: usize,
    (param, value): (ir::Value, ir::Value),
) {
    for &(inst, at) in calls {
        let destinations =
            dfg.insts[inst].branch_destination_mut(&mut dfg.jump_tables, &mut dfg.exception_tables);
        destinations[at].remove(index, &mut dfg.value_lists);
    }
    dfg.remove_block_param(param);
    dfg.change_to_alias(param, value);
}

#[cfg(test)]
mod tests {
    use super::*;
    use cranelift_codegen::ir::{AbiParam, InstBuilder, types};
    use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};

    /// `f(x, y)`: a loop whose header takes `x` on entry and, on its back edge, itself or (where `changes`) `y`;
    /// it returns what the header holds.
    fn looping(changes: bool) -> ir::Function {
        let mut signature = ir::Signature::new(cranelift_codegen::isa::CallConv::SystemV);
        signature
            .params
            .extend([AbiParam::new(types::I64), AbiParam::new(types::I64)]);
        signature.returns.push(AbiParam::new(types::I64));
        let mut function =
            ir::Function::with_name_signature(ir::UserFuncName::default(), signature);
        let mut context = FunctionBuilderContext::new();
        let mut builder = FunctionBuilder::new(&mut function, &mut context);
        let [entry, header, back, exit] = [(); 4].map(|_| builder.create_block());
        builder.append_block_params_for_function_params(entry);
        let held = builder.append_block_param(header, types::I64);
        builder.switch_to_block(entry);
        let [x, y] = [0, 1].map(|at| builder.block_params(entry)[at]);
        builder.ins().jump(header, &[x.into()]);
        builder.switch_to_block(header);
        builder.ins().brif(y, back, &[], exit, &[]);
        builder.switch_to_block(back);
        builder
            .ins()
            .jump(header, &[if changes { y } else { held }.into()]);
        builder.switch_to_block(exit);
        builder.ins().return_(&[held]);
        builder.seal_all_blocks();
        builder.finalize(
            quench_runtime::vm::jit_backend::target_isa()
                .unwrap()
                .frontend_config(),
        );
        function
    }

    #[test]
    fn a_value_the_loop_never_changes_leaves_its_header() {
        let mut function = looping(false);
        remove_trivial_params(&mut function);
        let header = function.layout.blocks().nth(1).unwrap();
        assert!(function.dfg.block_params(header).is_empty());
    }

    #[test]
    fn a_value_the_loop_changes_stays_a_parameter() {
        let mut function = looping(true);
        remove_trivial_params(&mut function);
        let header = function.layout.blocks().nth(1).unwrap();
        assert_eq!(function.dfg.block_params(header).len(), 1);
    }
}
