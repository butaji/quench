//! The calls a float outlives: the System V convention keeps no float register across a call, so a float value live
//! across one spills around it on its path, however cold the call. A driver gives such calls of a cold row a callee
//! that keeps every register (`preserve_all`), and the others the plain one, whose call costs nothing extra. A float
//! that some other call outlives spills for that call all the same, so only a call that outlives a float no other call
//! clobbers takes the keeping callee.
//! Liveness is the classic backward dataflow (live-in = uses + live-out - defs, live-out = the successors' live-in),
//! over the float values only, iterated to its fixpoint.
use quench_emit::codegen::flowgraph::ControlFlowGraph;
use quench_emit::codegen::ir;
use quench_rows::Lattice;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{Analysis, Backward, Cfg, ControlEdge, fold_cfg};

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
                clobbered.union_with(&live);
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

/// The float values live on some path out of a block: the fact of a block in the liveness fold.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Live(BitSet);

impl Lattice for Live {
    const TOP: Self = Self(BitSet::EMPTY);
    const BOTTOM: Self = Self(BitSet::EMPTY);

    fn join(mut self, other: Self) -> Self {
        self.0.union_with(&other.0);
        self
    }

    fn meet(mut self, other: Self) -> Self {
        self.0.intersect_with(&other.0);
        self
    }
}

/// The blocks of a function as a fold graph: a block's successors are its control-flow successors.
struct Blocks<'a> {
    function: &'a ir::Function,
    graph: ControlFlowGraph,
}

impl Cfg for Blocks<'_> {
    fn count(&self) -> usize {
        self.function.dfg.num_blocks()
    }

    fn successors(&self, block: usize, visit: &mut dyn FnMut(usize, ControlEdge)) {
        for successor in self.graph.succ_iter(ir::Block::from_u32(block as u32)) {
            visit(successor.as_u32() as usize, ControlEdge::Normal);
        }
    }
}

/// Backward liveness of the float values: a block's fact is its live-out set, and `transfer` takes it to live-in.
struct FloatLive<'a> {
    function: &'a ir::Function,
    values: usize,
}

impl Analysis<Live> for FloatLive<'_> {
    fn transfer(&mut self, block: usize, live: &Live) -> Live {
        let block = ir::Block::from_u32(block as u32);
        Live(block_live_in(self.function, block, live.0.clone()))
    }

    fn seed(&self, _block: usize) -> Live {
        Live(BitSet::new(self.values))
    }
}

/// Each block's live-out float values, by block index, at the fixpoint.
fn live_out(function: &ir::Function) -> Vec<BitSet> {
    let blocks = Blocks {
        function,
        graph: ControlFlowGraph::with_function(function),
    };
    let mut analysis = FloatLive {
        function,
        values: function.dfg.num_values(),
    };
    fold_cfg::<Live, Backward, _, _>(&blocks, &mut analysis)
        .into_iter()
        .map(|live| live.0)
        .collect()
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

