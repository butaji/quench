//! Splicing a module's leaf functions into their callers (Cranelift's inliner, `cranelift_codegen::inline`): a defined
//! function that cannot trap, calls nothing but the module's plain safepoints and is a few instructions long is the
//! composition of its caller's call with its body, so the caller holds the body itself, and the call's argument moves,
//! frame and return fold away. A plain safepoint (an allocation's slow path) raises nothing and reads no site but its
//! stack map, which the inliner extends with the spliced call's (the caller's words live across it), and the site
//! table is read from the compiled code; so the splice keeps every table the image reads. The leaf stays defined for any
//! caller that keeps its call, and goes once none does (`prune`).
use super::{NATIVE_FUNCTION_NAMESPACE, NativeFunction};
use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::entity::EntitySet;
use cranelift_codegen::flowgraph::ControlFlowGraph;
use cranelift_codegen::inline::{Inline, InlineCommand};
use cranelift_codegen::isa::TargetIsa;
use cranelift_codegen::{Context, ir};
use std::borrow::Cow;

/// The most instructions a leaf's optimized body spliced into its callers has. Measured on deltablue's image
/// (2026-12-05): 12 left its hot accessor bodies called (11.41M Ir), 32 spliced them (10.97M Ir at 40) within the
/// same image pages; a longer body would add more to each caller than its call costs. Counting only the hot path's
/// non-jump instructions (`call_free_size`) and admitting an allocation's slow way (2026-12-07): richards 404.6K ->
/// 387.8K, deltablue 730.0K -> 715.8K, raytrace 3.79M -> 3.67M Ir per run.
const LEAF_MOST_INSTRUCTIONS: usize = 32;

/// The instructions of `function`'s hot blocks a path from its entry reaches, but for jumps, which lowering folds into
/// fallthroughs: what a splice adds to its callers' paths (a cold block, such as an allocation's slow way, is laid out
/// after them). `None` where one calls anything but a plain `safepoint` or may trap: a trap's site is its function's
/// (a fault under a protected call resumes at that call's handler), which a splice would move. A block no path reaches
/// (a restart block no row's check took) is not the leaf's.
fn call_free_size(function: &ir::Function, safepoint: &dyn Fn(u32) -> bool) -> Option<usize> {
    let mut count = 0;
    for block in reached_blocks(function) {
        let hot = usize::from(!function.layout.is_cold(block));
        for inst in function.layout.block_insts(block) {
            let data = &function.dfg.insts[inst];
            let traps = data.opcode().can_trap()
                || data.trap_code().is_some()
                || data.memflags_trap_code(&function.dfg).is_some();
            if traps || (function.dfg.call_signature(inst).is_some() && !calls_safepoint(function, data, safepoint)) {
                return None;
            }
            count += hot * usize::from(data.opcode() != ir::Opcode::Jump);
        }
    }
    Some(count)
}

/// Whether `data` is a plain call of a function `safepoint` admits by declaration index.
fn calls_safepoint(function: &ir::Function, data: &ir::InstructionData, safepoint: &dyn Fn(u32) -> bool) -> bool {
    let ir::InstructionData::Call { opcode: ir::Opcode::Call, func_ref, .. } = data else {
        return false;
    };
    let ir::ExternalName::User(name) = &function.dfg.ext_funcs[*func_ref].name else {
        return false;
    };
    let name = &function.params.user_named_funcs()[*name];
    name.namespace == NATIVE_FUNCTION_NAMESPACE && safepoint(name.index)
}

/// The blocks of `function` a path from its entry reaches.
fn reached_blocks(function: &ir::Function) -> Vec<ir::Block> {
    let graph = ControlFlowGraph::with_function(function);
    let mut seen = EntitySet::<ir::Block>::new();
    let mut reached: Vec<ir::Block> = function.layout.entry_block().into_iter().collect();
    reached.iter().for_each(|block| {
        seen.insert(*block);
    });
    let mut next = 0;
    while let Some(&block) = reached.get(next) {
        next += 1;
        reached.extend(graph.succ_iter(block).filter(|successor| seen.insert(*successor)));
    }
    reached
}

/// `function` as a leaf body: optimized for `isa` (folded, legalized, as the inliner takes a callee), where it calls
/// nothing but plain safepoints and the optimized body has at most `LEAF_MOST_INSTRUCTIONS` instructions.
fn leaf(function: &ir::Function, isa: &dyn TargetIsa, safepoint: &dyn Fn(u32) -> bool) -> Option<ir::Function> {
    call_free_size(function, safepoint)?;
    let mut context = Context::for_function(function.clone());
    context.optimize(isa, &mut ControlPlane::default()).ok()?;
    (call_free_size(&context.func, safepoint)? <= LEAF_MOST_INSTRUCTIONS).then_some(context.func)
}

/// The module's leaves by declaration index (`NATIVE_FUNCTION_NAMESPACE`), which the inliner gives a call of one.
struct Leaves<'a> {
    functions: &'a [Option<ir::Function>],
}

impl Inline for Leaves<'_> {
    fn inline(
        &mut self,
        caller: &ir::Function,
        _call: ir::Inst,
        opcode: ir::Opcode,
        callee: ir::FuncRef,
        _arguments: &[ir::Value],
    ) -> InlineCommand<'_> {
        // A protected call keeps its callee's frame: a fault in the callee (a null object's field read) resumes at
        // the call's handler through that frame (`residual::unwind::Table::from_fault`).
        let ir::ExternalName::User(name) = &caller.dfg.ext_funcs[callee].name else {
            return InlineCommand::KeepCall;
        };
        if opcode != ir::Opcode::Call {
            return InlineCommand::KeepCall;
        }
        let name = &caller.params.user_named_funcs()[*name];
        let leaf = (name.namespace == NATIVE_FUNCTION_NAMESPACE)
            .then(|| {
                self.functions
                    .get(name.index as usize)
                    .and_then(Option::as_ref)
            })
            .flatten();
        match leaf {
            Some(callee) => InlineCommand::Inline {
                callee: Cow::Borrowed(callee),
                visit_callee: false,
            },
            None => InlineCommand::KeepCall,
        }
    }
}

/// Splices every leaf of `functions` (`leaf`, for `isa`) into each defined function that calls it; a leaf may call
/// the imports named in `safepoints`, the module's plain safepoints (module docs). A function whose calls were all of
/// leaves is a leaf once they are spliced, so the splicing repeats until no new leaf appears: once per level of the
/// deepest leaf call chain, since a leaf stays one.
pub fn inline_leaves(
    functions: &mut [NativeFunction],
    isa: &dyn TargetIsa,
    safepoints: &[&str],
) -> Result<(), String> {
    let admitted: Vec<u32> = (0..functions.len() as u32)
        .filter(|&index| {
            matches!(&functions[index as usize], NativeFunction::Import { name, .. } if safepoints.contains(&name.as_str()))
        })
        .collect();
    let safepoint = |index: u32| admitted.contains(&index);
    let mut known = 0;
    loop {
        let leaves: Vec<Option<ir::Function>> = functions
            .iter()
            .map(|function| match function {
                NativeFunction::Definition { function, .. } => leaf(function, isa, &safepoint),
                _ => None,
            })
            .collect();
        splice(functions, &leaves)?;
        let found = leaves.iter().flatten().count();
        if found == known {
            return Ok(());
        }
        known = found;
    }
}

/// Splices `leaves` into each defined function of `functions` that calls one.
fn splice(functions: &mut [NativeFunction], leaves: &[Option<ir::Function>]) -> Result<(), String> {
    for function in functions.iter_mut() {
        let NativeFunction::Definition { function, .. } = function else {
            continue;
        };
        let mut context = Context::for_function(std::mem::replace(function, ir::Function::new()));
        context
            .inline(Leaves { functions: leaves })
            .map_err(|error| format!("splicing leaves: {error}"))?;
        *function = context.func;
    }
    Ok(())
}
