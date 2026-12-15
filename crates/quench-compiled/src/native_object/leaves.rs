//! Splicing a module's leaf functions into their callers (Cranelift's inliner, `quench_emit::codegen::inline`): a defined
//! function that calls nothing, cannot trap and is a few instructions long is the composition of its caller's call with its body,
//! so the caller holds the body itself, and the call's argument moves, frame and return fold away. A leaf raises
//! nothing and needs no site of its own, so the splice changes no table the image reads. The leaf stays defined for
//! any caller that keeps its call. A leaf may not call even where no site is needed: measured on the V8 images
//! (2026-12-08), splicing bodies that call the allocation's slow way grew each image 0.5-1.7 KB for 1.5% of deltablue's
//! instructions.
use super::{NATIVE_FUNCTION_NAMESPACE, NativeFunction};
use quench_emit::codegen::control::ControlPlane;
use quench_emit::codegen::entity::EntitySet;
use quench_emit::codegen::flowgraph::ControlFlowGraph;
use quench_emit::codegen::inline::{Inline, InlineCommand};
use quench_emit::codegen::isa::TargetIsa;
use quench_emit::codegen::{Context, ir};
use std::borrow::Cow;

/// The most instructions a leaf's optimized body spliced into its callers has. Measured on deltablue's image
/// (2026-12-05): 12 left its hot accessor bodies called (11.41M Ir), 32 spliced them (10.97M Ir at 40) within the
/// same image pages; a longer body would add more to each caller than its call costs.
const LEAF_MOST_INSTRUCTIONS: usize = 32;

/// The instructions of `function` a path from its entry reaches, or `None` where one calls (it has a call signature)
/// or may trap: a trap's site is its function's (a fault under a protected call resumes at that call's handler),
/// which a splice would move. A block no path reaches (a restart block no row's check took) is not the leaf's.
fn call_free_size(function: &ir::Function) -> Option<usize> {
    let mut count = 0;
    for block in reached_blocks(function) {
        for inst in function.layout.block_insts(block) {
            let data = &function.dfg.insts[inst];
            let traps = data.opcode().can_trap()
                || data.trap_code().is_some()
                || data.memflags_trap_code(&function.dfg).is_some();
            if traps || function.dfg.call_signature(inst).is_some() {
                return None;
            }
            count += 1;
        }
    }
    Some(count)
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
        reached.extend(
            graph
                .succ_iter(block)
                .filter(|successor| seen.insert(*successor)),
        );
    }
    reached
}

/// `function` as a leaf body: optimized for `isa` (folded, legalized, as the inliner takes a callee), where it calls
/// nothing and the optimized body has at most `LEAF_MOST_INSTRUCTIONS` instructions.
fn leaf(function: &ir::Function, isa: &dyn TargetIsa) -> Option<ir::Function> {
    call_free_size(function)?;
    let mut context = Context::for_function(function.clone());
    quench_emit::regions::declare_regions(&mut context.func);
    context.optimize(isa, &mut ControlPlane::default()).ok()?;
    (call_free_size(&context.func)? <= LEAF_MOST_INSTRUCTIONS).then_some(context.func)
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

/// Only a declaration named by another IR body can pay back the cost of
/// optimizing a copy. Ignore data names and leave invalid references to validation.
pub(super) fn targets(function: &ir::Function) -> impl Iterator<Item = usize> + '_ {
    function.params.user_named_funcs().values()
        .filter(|name| name.namespace == NATIVE_FUNCTION_NAMESPACE)
        .map(|name| name.index as usize)
}

/// Splices every leaf of `functions` (`leaf`, for `isa`) into each defined function that calls it.
pub(super) fn inline_leaves(
    functions: &mut [NativeFunction],
    isa: &dyn TargetIsa,
) -> Result<(), String> {
    let mut called = quench_runtime::bitset::BitSet::new(functions.len());
    for definition in functions.iter() {
        if let NativeFunction::Definition { function, .. } = definition {
            for index in targets(function) {
                called.checked_insert(index);
            }
        }
    }
    let mut leaves = vec![None; functions.len()];
    for index in called.iter() {
        if let NativeFunction::Definition { function, .. } = &functions[index] {
            leaves[index] = leaf(function, isa);
        }
    }
    for definition in functions {
        let NativeFunction::Definition { function, .. } = definition else {
            continue;
        };
        if targets(function).any(|index| leaves.get(index).is_some_and(Option::is_some)) {
            *function = spliced(std::mem::replace(function, ir::Function::new()), &leaves)?;
        }
    }
    Ok(())
}

/// `function` with each call of a leaf among `leaves` (by declaration index) spliced in.
fn spliced(
    function: ir::Function,
    leaves: &[Option<ir::Function>],
) -> Result<ir::Function, String> {
    let mut context = Context::for_function(function);
    quench_emit::regions::declare_regions(&mut context.func);
    context
        .inline(Leaves { functions: leaves })
        .map_err(|error| format!("splicing leaves: {error}"))?;
    Ok(context.func)
}

/// Splices leaves into each definition as it is defined, callees first, so a caller sees every leaf it calls: its
/// IR can then be compiled and dropped at once, where `inline_leaves` holds every definition's until the module's
/// last. Only the leaves' own bodies are kept.
pub struct LeafSplicer<'i> {
    leaves: Vec<Option<ir::Function>>,
    isa: &'i dyn TargetIsa,
}

impl<'i> LeafSplicer<'i> {
    /// A splicer for the module's functions, compiled for `isa`.
    #[quench_macros::test_visible]
    pub fn new(isa: &'i dyn TargetIsa) -> Self {
        LeafSplicer {
            leaves: Vec::new(),
            isa,
        }
    }

    /// Definition `index`'s `function` with the leaves defined so far spliced in, kept as a leaf itself where it is one.
    pub fn splice(&mut self, index: usize, function: ir::Function) -> Result<ir::Function, String> {
        let function = spliced(function, &self.leaves)?;
        if self.leaves.len() <= index {
            self.leaves.resize(index + 1, None);
        }
        self.leaves[index] = leaf(&function, self.isa);
        Ok(function)
    }
}
