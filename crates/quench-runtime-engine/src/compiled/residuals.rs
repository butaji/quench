//! Residual counts of a compiled hot loop, the measure of execution law 4 (`quench-bench
//! --residuals`, kernels and specs in `quench-tier-corpus`).
//!
//! Under `QUENCH_TRACE=residuals` each loop the tiers compile reports one line on stderr:
//! `QUENCH_RESIDUALS tier=<tier> header=<pc> boxes=.. guards=.. spills=.. calls=.. instructions=..`
//! (b-jit adds `bytes=`). u-jit counts the CLIF of the loop's innermost blocks; b-jit counts the
//! rows of the stitched loop (`base_region/residuals.rs`).

#[allow(unused_imports)]
use crate::ext_traits::*;
use cranelift_codegen::{
    dominator_tree::DominatorTree, flowgraph::ControlFlowGraph, ir, loop_analysis::LoopAnalysis,
};
use quench_runtime::trace::Channel;

/// The categories of a count, in field order.
pub(crate) const NAMES: [&str; 5] = ["boxes", "guards", "spills", "calls", "instructions"];

/// The index of the registers parameter of the lane body signature (`body_signature_in_lane`):
/// the activation's register file, where a loop keeps nothing it can hold in a register.
const REGISTERS_PARAM: usize = 3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Residual {
    /// Stores of a value word to the register file.
    pub(crate) boxes: u32,
    /// Exits other than the loop's own test.
    pub(crate) guards: u32,
    /// Loop-variable traffic through the register file or the stack.
    pub(crate) spills: u32,
    pub(crate) calls: u32,
    pub(crate) instructions: u32,
}

impl Residual {
    pub(crate) fn counts(self) -> [u32; NAMES.len()] {
        [
            self.boxes,
            self.guards,
            self.spills,
            self.calls,
            self.instructions,
        ]
    }
}

/// Prints `residual` as one report line when the channel is on.
pub(crate) fn report(tier: &str, header: u32, residual: Residual, bytes: Option<usize>) {
    if !Channel::Residuals.on() {
        return;
    }
    let counts: Vec<String> = NAMES
        .iter()
        .zip(residual.counts())
        .map(|(name, count)| format!("{name}={count}"))
        .collect();
    let bytes = bytes
        .map(|bytes| format!(" bytes={bytes}"))
        .unwrap_or_default();
    eprintln!(
        "QUENCH_RESIDUALS tier={tier} header={header} {}{bytes}",
        counts.join(" ")
    );
}

/// Reports the u-jit loop `function` lowered at `header`.
pub(crate) fn report_clif(header: u32, function: &ir::Function) {
    if Channel::Residuals.on() {
        report("u-jit", header, of_clif(function), None);
    }
}

/// The counts of the deepest loops of `function`: of the blocks whose innermost loop is at the
/// greatest nesting level.
// HAND-WRITTEN [is is_call]
// Why: walks the Cranelift layout by hand to compute loop depth and find the registers parameter of the function
// Delete by: a residual's Emit projection through the emit driver (compiled/emit_machine) should report its loop shape, not this walk
pub(crate) fn of_clif(function: &ir::Function) -> Residual {
    let cfg = ControlFlowGraph::with_function(function);
    let dominators = DominatorTree::with_function(function, &cfg);
    let mut loops = LoopAnalysis::new();
    loops.compute(function, &cfg, &dominators);
    let deepest = function
        .layout
        .blocks()
        .map(|block| loops.loop_level(block).level())
        .max()
        .unwrap_or_default();
    let registers = function.layout.entry_block().and_then(|entry| {
        function
            .dfg
            .block_params(entry)
            .get(REGISTERS_PARAM)
            .copied()
    });
    let mut residual = Residual::default();
    let mut exits = 0;
    for block in function
        .layout
        .blocks()
        .filter(|block| deepest > 0 && loops.loop_level(*block).level() == deepest)
    {
        let own = loops.innermost_loop(block);
        exits += own
            .is_some_and(|own| leaves(function, block, |target| !loops.is_in_loop(target, own)))
            as u32;
        for inst in function.layout.block_insts(block) {
            residual.instructions += 1;
            count_memory(function, inst, registers, &mut residual);
            residual.calls += function.dfg.insts[inst].opcode().is_call() as u32;
        }
    }
    residual.guards = exits.saturating_sub(1);
    residual
}

/// Whether the block's terminator is a conditional branch to a block `outside` says is out.
fn leaves(function: &ir::Function, block: ir::Block, outside: impl Fn(ir::Block) -> bool) -> bool {
    let Some(last) = function.layout.last_inst(block) else {
        return false;
    };
    let data = &function.dfg.insts[last];
    data.opcode() == ir::Opcode::Brif
        && data
            .branch_destination(&function.dfg.jump_tables, &function.dfg.exception_tables)
            .iter()
            .any(|target| outside(target.block(&function.dfg.value_lists)))
}

/// Adds the register-file and stack traffic of `inst`: a store of a word to the file is a box, a
/// load from it or any access through a stack slot's address a spill.
fn count_memory(
    function: &ir::Function,
    inst: ir::Inst,
    registers: Option<ir::Value>,
    residual: &mut Residual,
) {
    let opcode = function.dfg.insts[inst].opcode();
    let args = function.dfg.inst_args(inst);
    let in_file = |address: Option<&ir::Value>| {
        address
            .zip(registers)
            .is_some_and(|(address, file)| function.dfg.resolve_aliases(*address) == file)
    };
    let on_stack = |address: Option<&ir::Value>| {
        address.is_some_and(|address| {
            function
                .dfg
                .value_def(*address)
                .inst()
                .is_some_and(|def| function.dfg.insts[def].opcode() == ir::Opcode::StackAddr)
        })
    };
    let address = if opcode.can_store() {
        args.get(1)
    } else {
        args.first()
    };
    match opcode {
        _ if (opcode.can_store() || opcode.can_load()) && on_stack(address) => residual.spills += 1,
        _ if opcode.can_store() && in_file(args.get(1)) => residual.boxes += 1,
        _ if opcode.can_load() && in_file(args.first()) => residual.spills += 1,
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn category_names_are_the_corpus_names() {
        assert_eq!(super::NAMES, quench_tier_corpus::residuals::CATEGORIES);
    }
}
