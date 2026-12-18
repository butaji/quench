//! Conservative whole-entry scalar-demand proof. Normal execution still runs every row.

mod facts;
mod transfer;

use crate::bytecode::ResidualProgram;
use crate::staged::{DecodeContext, Operation};
use facts::State;
use std::collections::VecDeque;
use std::iter;

/// Proves one synchronous, import-free entry uses only scalar values, `process.argv` reads,
/// and `console.log` calls. Unsupported rows and imprecise joins decline conservatively.
pub(crate) fn prove(program: &ResidualProgram) -> bool {
    let Some(function) = eligible_entry(program) else {
        return false;
    };
    analyze(program, function)
}

fn eligible_entry(program: &ResidualProgram) -> Option<&crate::bytecode::Function> {
    if !module_is_closed(program) {
        return None;
    }
    let function = program.function(0);
    if function.params != 0
        || function.kind.is_async()
        || function.kind.is_generator()
        || !function.handlers.is_empty()
        || shadowed_host_name(program, function)
        || !bounded_entry(function)
    {
        return None;
    }
    Some(function)
}

fn module_is_closed(program: &ResidualProgram) -> bool {
    if !program.is_module()
        || program.function_count() != 1
        || !program.module_requests().is_empty()
        || !program.module_imports().is_empty()
    {
        return false;
    }
    let Some(plan) = program.module_link_plan.as_ref() else {
        return false;
    };
    plan.locals.is_empty() && plan.reexports.is_empty() && plan.hoisted_functions.is_empty()
}

fn shadowed_host_name(program: &ResidualProgram, function: &crate::bytecode::Function) -> bool {
    function
        .global_lexical_atoms()
        .iter()
        .chain(function.global_var_atoms())
        .any(|atom| {
            program.atoms.get(atom.index()).is_some_and(|name| {
                name == "Number" || crate::staged::abstract_host::named_global(name).is_some()
            })
        })
}

fn bounded_entry(function: &crate::bytecode::Function) -> bool {
    let code_len = function.code.len();
    let slots = usize::from(function.registers) + usize::from(function.locals);
    code_len != 0
        && code_len <= 16_384
        && slots <= 256
        && code_len.saturating_mul(slots) <= 1_000_000
}

fn analyze(program: &ResidualProgram, function: &crate::bytecode::Function) -> bool {
    let code_len = function.code.len();
    let initial = State::new(function.registers as usize, function.locals as usize);
    let constant_at = |index| transfer::typed_constant(program, index);
    let context = DecodeContext {
        constants: &[],
        constant_at: Some(&constant_at),
        method_sites: &program.method_sites,
    };
    let successors = crate::bytecode::Successors::of_code(function);
    let leaders = successors.leaders(code_len);
    run_blocks(program, function, context, &successors, &leaders, initial)
}

fn run_blocks(
    program: &ResidualProgram,
    function: &crate::bytecode::Function,
    context: DecodeContext<'_>,
    successors: &crate::bytecode::Successors,
    leaders: &crate::bitset::BitSet,
    initial: State,
) -> bool {
    BlockRunner { program, function, context, successors, leaders }.run(initial)
}

struct BlockRunner<'a> {
    program: &'a ResidualProgram,
    function: &'a crate::bytecode::Function,
    context: DecodeContext<'a>,
    successors: &'a crate::bytecode::Successors,
    leaders: &'a crate::bitset::BitSet,
}

impl BlockRunner<'_> {
    fn run(&self, initial: State) -> bool {
        let mut entries = vec![None::<State>; self.function.code.len()];
        entries[0] = Some(initial);
        let mut pending = VecDeque::from([0usize]);
        while let Some(pc) = pending.pop_front() {
            let Some(state) = entries.get(pc).and_then(Option::as_ref).cloned() else {
                return false;
            };
            if !self.run_block(pc, state, &mut entries, &mut pending) {
                return false;
            }
        }
        true
    }

    fn run_block(
        &self,
        start: usize,
        mut state: State,
        entries: &mut [Option<State>],
        pending: &mut VecDeque<usize>,
    ) -> bool {
        let mut pc = start;
        loop {
            let instruction = self.function.instruction_at(pc);
            let Some(row) = Operation::<u64, ()>::decode_routed(instruction, self.context) else {
                return false;
            };
            if transfer::validate(self.program, row, &mut state).is_none() {
                return false;
            }
            let mut edges = self.successors.at(pc).peekable();
            let Some(first) = edges.next() else { return true };
            if first.0 == pc + 1 && !self.leaders.contains(pc + 1) && edges.peek().is_none() {
                pc += 1;
                continue;
            }
            return propagate(iter::once(first).chain(edges), state, entries, pending);
        }
    }
}

fn propagate(
    edges: impl Iterator<Item = (usize, crate::bytecode::ControlEdge)>,
    state: State,
    entries: &mut [Option<State>],
    pending: &mut VecDeque<usize>,
) -> bool {
    for (pc, _) in edges {
        let Some(slot) = entries.get_mut(pc) else {
            return false;
        };
        match slot {
            Some(existing) => {
                if existing.join_from(&state) {
                    pending.push_back(pc);
                }
            }
            None => {
                *slot = Some(state.clone());
                pending.push_back(pc);
            }
        }
    }
    true
}
