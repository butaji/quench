//! The calls a float outlives: the System V convention keeps no float register across a call, so a float value live
//! across one spills around it on its path, however cold the call. A driver gives such calls of a cold row a callee
//! that keeps every register (`preserve_all`), and the others the plain one, whose call costs nothing extra. A float
//! that some other call outlives spills for that call all the same, so only a call that outlives a float no other call
//! clobbers takes the keeping callee.
//! Liveness is the classic backward dataflow (live-in = uses + live-out - defs, live-out = the successors' live-in),
//! over the float values only, iterated to its fixpoint.
use cranelift_codegen::flowgraph::ControlFlowGraph;
use cranelift_codegen::ir;
use quench_runtime::bitset::BitSet;

/// Makes each call of `plain` in `function` that a float value outlives a call of the function `preserving` imports,
/// which it imports only where one does.
pub fn keep_floats(
    function: &mut ir::Function,
    plain: ir::FuncRef,
    preserving: impl FnOnce(&mut ir::Function) -> ir::FuncRef,
) {
    let outlived = outlived_calls(function, plain);
    if outlived.is_empty() {
        return;
    }
    let preserving = preserving(function);
    for inst in outlived {
        if let ir::InstructionData::Call { func_ref, .. } = &mut function.dfg.insts[inst] {
            *func_ref = preserving;
        }
    }
}

/// The calls of `plain` that outlive a float value no other call outlives (module docs).
#[quench_macros::test_visible]
fn outlived_calls(function: &ir::Function, plain: ir::FuncRef) -> Vec<ir::Inst> {
    let calls_plain = |inst: ir::Inst| matches!(function.dfg.insts[inst], ir::InstructionData::Call { func_ref, .. } if func_ref == plain);
    let live_out = live_out(function);
    let (mut outlived, mut clobbered) = (Vec::new(), BitSet::new(function.dfg.num_values()));
    for block in function.layout.blocks() {
        let mut live = live_out[block.as_u32() as usize].clone();
        for inst in function.layout.block_insts(block).rev() {
            define(function, inst, &mut live);
            if calls_plain(inst) {
                outlived.push((inst, live.clone()));
            } else if function.dfg.call_signature(inst).is_some() {
                live.iter().for_each(|value| {
                    clobbered.insert(value);
                });
            }
            uses(function, inst, |value| {
                live.insert(value);
            });
        }
    }
    outlived
        .into_iter()
        .filter(|(_, live)| live.iter().any(|value| !clobbered.contains(value)))
        .map(|(inst, _)| inst)
        .collect()
}

/// Each block's live-out float values, by block index, at the fixpoint.
fn live_out(function: &ir::Function) -> Vec<BitSet> {
    let graph = ControlFlowGraph::with_function(function);
    let values = function.dfg.num_values();
    let mut predecessors = vec![Vec::new(); function.dfg.num_blocks()];
    for block in function.layout.blocks() {
        for successor in graph.succ_iter(block) {
            predecessors[successor.as_u32() as usize].push(block.as_u32() as usize);
        }
    }
    let mut flow = Liveness {
        function,
        predecessors,
        values,
    };
    quench_runtime::dataflow::solve(&mut flow)
        .into_iter()
        .map(|live| live.unwrap_or_else(|| BitSet::new(values)))
        .collect()
}

/// Backward liveness of the float values: a block's state is its live-out set, and it sends its
/// live-in set to its predecessors.
struct Liveness<'a> {
    function: &'a ir::Function,
    predecessors: Vec<Vec<usize>>,
    values: usize,
}

impl quench_runtime::dataflow::Dataflow for Liveness<'_> {
    type State = BitSet;

    fn blocks(&self) -> usize {
        self.predecessors.len()
    }

    fn edges(&self, block: usize) -> &[usize] {
        &self.predecessors[block]
    }

    fn entry_state(&self, _block: usize) -> Option<BitSet> {
        Some(BitSet::new(self.values))
    }

    fn join(&self, into: &mut BitSet, incoming: &BitSet) -> bool {
        incoming
            .iter()
            .fold(false, |grew, value| into.insert(value) | grew)
    }

    fn transfer(&mut self, block: usize, live_out: &BitSet) -> BitSet {
        block_live_in(
            self.function,
            ir::Block::from_u32(block as u32),
            live_out.clone(),
        )
    }
}

/// The float values live into `block`, whose live-out ones are `live`.
fn block_live_in(function: &ir::Function, block: ir::Block, mut live: BitSet) -> BitSet {
    for inst in function.layout.block_insts(block).rev() {
        define(function, inst, &mut live);
        uses(function, inst, |value| {
            live.insert(value);
        });
    }
    function
        .dfg
        .block_params(block)
        .iter()
        .for_each(|param| live.remove(param.as_u32() as usize));
    live
}

/// Ends the liveness of the values `inst` defines.
fn define(function: &ir::Function, inst: ir::Inst, live: &mut BitSet) {
    function
        .dfg
        .inst_results(inst)
        .iter()
        .for_each(|result| live.remove(result.as_u32() as usize));
}

/// Calls `float` with the index of each float value `inst` uses, its branch arguments included.
fn uses(function: &ir::Function, inst: ir::Inst, mut float: impl FnMut(usize)) {
    let dfg = &function.dfg;
    let mut used = |value: ir::Value| {
        let value = dfg.resolve_aliases(value);
        if dfg.value_type(value).is_float() {
            float(value.as_u32() as usize);
        }
    };
    dfg.inst_values(inst).for_each(&mut used);
}

