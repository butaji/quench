//! The inlining decision of the residual compiler (`bodies`): one table of the facts each function carries and a
//! query over one call site's facts. The table is built once per round of the analysis from its solved kinds and
//! bodies (structure of arrays, indexed by function); the query reads it per site and decides whether the call
//! unfolds into its caller (`quench_runtime::bytecode::unfold`). The facts the analysis proved are the only inputs:
//! a callee the call names (`Val::Closure`), its length, its catches, whether it lies on a cycle of the static call
//! graph, and whether it reads `this`. Whether a call returns its value is the splicer's, not the decision's.
use super::kinds::{Analysis, Val};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{
    ControlFlowLayout, FieldBase, FieldLookup, ImmediateLayout, ResidualProgram, Traits,
    WideInstruction,
};
use quench_runtime::staged::Operation;
use quench_runtime::staged::meaning;
use quench_runtime::vm::tier_policy;

/// The longest callee inlined, in bytecodes: the accessors and predicates whose call costs more than their work.
pub(super) const INLINE_MAX_BYTECODES: usize = tier_policy::RESIDUAL_INLINE_MAX_BYTECODES;

/// The facts of every function a call site's decision reads, one column per fact.
pub(super) struct CalleeFacts {
    /// The body's length in bytecodes.
    code_len: Vec<usize>,
    /// Whether the callee catches nothing: its handlers' ranges name its own pcs, so its frame is its own.
    handlers_empty: BitSet,
    /// Whether the callee lies on a cycle of the static call graph, so unfolding it would not end.
    recursive: BitSet,
    /// Whether every instruction of the body unfolds (`unfolds`).
    unfolds: BitSet,
    /// Whether the body reads `this`, which the call's receiver must then be an object for.
    reads_this: BitSet,
    /// The body's loops as `(head, latch)` (`loop_access::loops`).
    loops: Vec<Vec<(usize, usize)>>,
    /// Whether some loop of the body calls: across a call only the callee-saved registers keep values.
    calls_in_loop: BitSet,
}

/// A call as the decision reads it: the closure it names (the one callee it can run) and whether its receiver is an
/// object.
pub(super) struct SiteFact {
    pub(super) callee: u32,
    pub(super) receiver_is_pointer: bool,
    /// The caller and the call's pc in it.
    pub(super) at: (u32, usize),
}

impl CalleeFacts {
    /// The facts of `analysis`'s functions. The program's entry is never a callee: its frame is the program's own.
    pub(super) fn of(program: &ResidualProgram, analysis: &Analysis) -> Self {
        let count = analysis.bodies.count();
        let graph = call_graph(analysis);
        let code = |function: usize| analysis.bodies.code(function as u32);
        Self {
            code_len: (0..count).map(|function| code(function).len()).collect(),
            handlers_empty: BitSet::from_fn(count, |function| {
                let origin = analysis.bodies.origin(function as u32);
                program.function(origin).handlers.is_empty()
            }),
            recursive: BitSet::from_fn(count, |function| on_cycle(&graph, function)),
            unfolds: BitSet::from_fn(count, |function| {
                function != analysis.entry as usize && unfolds(code(function))
            }),
            reads_this: BitSet::from_fn(count, |function| reads_this(code(function))),
            loops: (0..count)
                .map(|function| super::loop_access::loops(code(function)))
                .collect(),
            calls_in_loop: BitSet::from_fn(count, |function| calls_in_loop(code(function))),
        }
    }
}

/// Whether a call at a site unfolds into its caller: a callee it proves is one closure, which unfolds, catches nothing,
/// is on no cycle, is short enough, and reads `this` only of an object receiver. Unfolding saves one call per run of
/// the site and adds the caller's live values to the callee's loops. A looping callee unfolds where that pays: the
/// site runs per iteration of a loop of the caller, so the saved call is per iteration too, and the callee's loops call
/// nothing, so the caller's values need no callee-saved register there (with a call in the loop, each value past the
/// few callee-saved registers spills and reloads per iteration: richards' scheduler loop +652k Ir unfolded).
pub(super) fn inlines(facts: &CalleeFacts, site: &SiteFact) -> bool {
    let callee = site.callee as usize;
    facts.unfolds.contains(callee)
        && facts.handlers_empty.contains(callee)
        && !facts.recursive.contains(callee)
        && (facts.loops[callee].is_empty()
            || !facts.calls_in_loop.contains(callee)
                && in_loop(&facts.loops[site.at.0 as usize], site.at.1))
        && facts.code_len[callee] <= INLINE_MAX_BYTECODES
        && (!facts.reads_this.contains(callee) || site.receiver_is_pointer)
}

/// Whether a loop of `code` calls.
fn calls_in_loop(code: &[WideInstruction]) -> bool {
    super::loop_access::loops(code)
        .iter()
        .any(|&(head, latch)| {
            code[head..=latch].iter().any(|instruction| {
                instruction.op().control_flow_layout() == ControlFlowLayout::Call
            })
        })
}

/// Whether `pc` lies within one of `loops`.
fn in_loop(loops: &[(usize, usize)], pc: usize) -> bool {
    loops
        .iter()
        .any(|&(head, latch)| (head..=latch).contains(&pc))
}

/// The closure `instruction` calls where its state names one closure (`Val::Closure`), a call the decision can see.
pub(super) fn closure_callee(instruction: WideInstruction, state: &[Val]) -> Option<u32> {
    match state.get(usize::from(callee_register(instruction)?))? {
        Val::Closure(callee) => Some(*callee),
        _ => None,
    }
}

/// The register a call names its callee by; `None` for any other instruction.
pub(super) fn callee_register(
    instruction: WideInstruction,
) -> Option<quench_runtime::bytecode::Register> {
    meaning::is_call(instruction).then(|| instruction.register_b())
}

/// The static call graph of `analysis`: each function's callees among the reached calls that name one closure.
fn call_graph(analysis: &Analysis) -> Vec<Vec<usize>> {
    (0..analysis.bodies.count() as u32)
        .map(|function| callees(analysis, function))
        .collect()
}

fn callees(analysis: &Analysis, function: u32) -> Vec<usize> {
    let Some(Some(kinds)) = analysis.functions.get(function as usize) else {
        return Vec::new();
    };
    analysis
        .bodies
        .code(function)
        .iter()
        .zip(kinds.states.iter())
        .filter_map(|(instruction, state)| {
            closure_callee(*instruction, state.as_deref()?).map(|callee| callee as usize)
        })
        .collect()
}

/// Whether `start` reaches itself along `graph`.
fn on_cycle(graph: &[Vec<usize>], start: usize) -> bool {
    let mut seen = BitSet::new(graph.len());
    let mut stack: Vec<usize> = graph[start].clone();
    while let Some(next) = stack.pop() {
        if next == start {
            return true;
        }
        if seen.insert(next) {
            stack.extend_from_slice(&graph[next]);
        }
    }
    false
}

/// Whether every instruction of a body is one the unfolding renames: a `this` or named-field store (`this` and its
/// stores, by their traits), and the inlinable ops. A capture read unfolds where it reads the program's own scope
/// (`entry_captures`, per site).
fn unfolds(code: &[WideInstruction]) -> bool {
    code.iter().all(|instruction| {
        let traits = instruction.op().traits();
        traits.has(Traits::THIS_LEAF)
            || traits.has(Traits::THIS_FIELD_STORE)
            || traits.has(Traits::NAMED_FIELD_WRITE)
            || traits.has(Traits::INLINABLE)
            || local_move(*instruction, 0).is_some()
    })
}

/// `code`, a callee's body of `registers` registers, with each plain local access a move from or to the register past
/// them its slot names, and the registers it then needs: a plain local is a slot of the callee's frame alone, so its
/// unfolding holds it in a register of its own. Every other instruction is as it is.
pub(super) fn registered_locals(
    code: &[WideInstruction],
    registers: u16,
) -> Option<(Vec<WideInstruction>, u16)> {
    let mut top = registers;
    let code = code
        .iter()
        .map(
            |instruction| match instruction.op().traits().has(Traits::ACCESSES_LOCAL_SLOT) {
                false => Some(*instruction),
                true => local_move(*instruction, registers).map(|(moved, slot)| {
                    top = top.max(registers + slot + 1);
                    moved
                }),
            },
        )
        .collect::<Option<Vec<_>>>()?;
    Some((code, top))
}

/// The move a plain local access `instruction` is once its slot is the register `registers + slot`, and the slot;
/// `None` for any other instruction, a slot of an environment window, or a store that also defines a register.
fn local_move(instruction: WideInstruction, registers: u16) -> Option<(WideInstruction, u16)> {
    if quench_runtime::staged::window_base(instruction.imm()) != 0 {
        return None;
    }
    match Operation::<u64, ()>::decode_local(instruction)? {
        Operation::LoadLocalPlain { destination, slot } => Some((
            meaning::move_instruction(destination, registers + slot),
            slot,
        )),
        Operation::StoreLocalPlain {
            source,
            slot,
            result: None,
        } => Some((meaning::move_instruction(registers + slot, source), slot)),
        _ => None,
    }
}

/// `callee`'s code with each capture read at the depth `caller` reads the same binding by, for its unfolding into
/// `caller`; `None` where a read names a scope other than the program's own. The program's scope is made once, so
/// every function that reaches it reaches the one environment: the read is the same binding from either frame.
pub(super) fn entry_captures(
    analysis: &Analysis,
    (caller, callee): (u32, u32),
    code: &[WideInstruction],
) -> Option<Vec<WideInstruction>> {
    let mut caller_depth = None;
    let mut code = code.to_vec();
    for instruction in &mut code {
        if !instruction.op().traits().has(Traits::CAPTURE_LOAD) {
            continue;
        }
        let depth = usize::from(instruction.capture_depth());
        (depth_below_entry(analysis, callee)? == depth).then_some(())?;
        let at = *caller_depth.get_or_insert(depth_below_entry(analysis, caller)?);
        let imm = ImmediateLayout::capture_immediate(at, instruction.capture_slot());
        *instruction = WideInstruction::new(
            instruction.op(),
            instruction.a(),
            instruction.b(),
            instruction.c(),
            imm,
        );
    }
    Some(code)
}

/// The number of scopes between `function`'s frame and the program's own scope (`Analysis::entry`), where its chain of
/// parents reaches it; `None` where no scope of its chain is the program's.
fn depth_below_entry(analysis: &Analysis, function: u32) -> Option<usize> {
    let entry = analysis.entry;
    let mut frame = analysis.facts.parent(function);
    let mut depth = 0usize;
    while let Some(scope) = frame {
        if scope == entry {
            return Some(depth);
        }
        depth += 1;
        frame = analysis.facts.parent(scope);
    }
    None
}

/// Whether a body names `this`: a `this` read or `this` field store, or a field of the `this` base.
fn reads_this(code: &[WideInstruction]) -> bool {
    code.iter().any(|instruction| {
        let traits = instruction.op().traits();
        traits.has(Traits::THIS_LEAF)
            || traits.has(Traits::THIS_FIELD_STORE)
            || matches!(
                super::heap::field_lookup_if_role(*instruction),
                Some(FieldLookup::Atom { base, .. }) if base == FieldBase::THIS
            )
    })
}
