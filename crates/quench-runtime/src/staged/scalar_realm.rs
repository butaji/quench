//! Conservative whole-entry scalar-demand proof. Normal execution still runs every row.

mod bare;
pub mod closed;
mod facts;
mod transfer;

use crate::bytecode::ResidualProgram;
use crate::staged::{DecodeContext, Operation};
use facts::State;
use std::collections::{BTreeMap, VecDeque};
use std::rc::Rc;

/// An unforgeable admission proof tied to the validated program it covers.
pub(crate) struct ScalarProof {
    program: Rc<ResidualProgram>,
    entry: ScalarEntryKind,
    lua_parser: Option<&'static crate::staged::host_rows::NumberParser>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ScalarEntryKind {
    Module,
    Bare { alias: &'static str },
}

impl ScalarProof {
    pub(crate) fn program(&self) -> &ResidualProgram {
        &self.program
    }

    pub(crate) fn covers(&self, program: &ResidualProgram) -> bool {
        std::ptr::eq(Rc::as_ptr(&self.program), program as *const ResidualProgram)
    }

    pub(crate) fn entry_kind(&self) -> ScalarEntryKind {
        self.entry
    }

    pub(crate) fn lua_parser(&self) -> Option<&'static crate::staged::host_rows::NumberParser> {
        self.lua_parser
    }
}

pub(crate) fn prove_entry(program: Rc<ResidualProgram>) -> Option<ScalarProof> {
    prove(&program).then_some(ScalarProof {
        program,
        entry: ScalarEntryKind::Module,
        lua_parser: None,
    })
}

/// Proves one synchronous, import-free entry uses only scalar values, `process.argv` reads,
/// and `console.log` calls. Unsupported rows and imprecise joins decline conservatively.
pub(crate) fn prove(program: &ResidualProgram) -> bool {
    let Some(function) = eligible_entry(program) else {
        return false;
    };
    analyze(program, function, bare::Entry::Module)
}

pub(crate) fn prove_bare(
    program: &ResidualProgram,
    host: &dyn crate::Host,
    alias: &'static str,
) -> bool {
    let Some(function) = eligible_bare_entry(program) else {
        return false;
    };
    analyze(program, function, bare::Entry::Bare { host, alias })
}

pub(crate) fn prove_bare_entry(
    program: Rc<ResidualProgram>,
    host: &dyn crate::Host,
    alias: &'static str,
) -> Option<ScalarProof> {
    if !prove_bare(&program, host, alias) {
        return None;
    }
    let parser = bare::number_parser(host, alias)?;
    Some(ScalarProof {
        program,
        entry: ScalarEntryKind::Bare { alias },
        lua_parser: Some(parser),
    })
}

fn eligible_bare_entry(program: &ResidualProgram) -> Option<&crate::bytecode::Function> {
    if program.is_module()
        || program.function_count() != 1
        || !program.module_requests().is_empty()
        || !program.module_imports().is_empty()
    {
        return None;
    }
    let function = program.function(0);
    (function.params == 0
        && !function.kind.is_async()
        && !function.kind.is_generator()
        && function.handlers.is_empty()
        && bounded_entry(function))
    .then_some(function)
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

fn analyze(
    program: &ResidualProgram,
    function: &crate::bytecode::Function,
    entry: bare::Entry<'_>,
) -> bool {
    let initial = State::new(function.registers as usize, function.locals as usize);
    let constant_at = |index| transfer::typed_constant(program, index);
    let context = DecodeContext {
        constants: &[],
        constant_at: Some(&constant_at),
        method_sites: &program.method_sites,
    };
    BlockRunner {
        program,
        function,
        context,
        entry,
        max_work: function
            .code
            .len()
            .saturating_mul(usize::from(function.registers) + usize::from(function.locals))
            .saturating_mul(4)
            .max(function.code.len()),
    }
    .run(initial)
}

struct BlockRunner<'a> {
    program: &'a ResidualProgram,
    function: &'a crate::bytecode::Function,
    context: DecodeContext<'a>,
    entry: bare::Entry<'a>,
    max_work: usize,
}

struct Incoming {
    state: State,
    queued: bool,
}

enum Advance {
    Next(usize),
    Stop,
    Fail,
}

impl BlockRunner<'_> {
    fn run(&self, initial: State) -> bool {
        let mut entries = BTreeMap::from([(
            0,
            Incoming {
                state: initial,
                queued: true,
            },
        )]);
        let mut pending = VecDeque::from([0]);
        let mut remaining = self.max_work;
        while let Some(pc) = pending.pop_front() {
            let Some(incoming) = entries.get_mut(&pc) else {
                return false;
            };
            incoming.queued = false;
            let state = incoming.state.clone();
            if !self.run_block(pc, state, &mut entries, &mut pending, &mut remaining) {
                return false;
            }
        }
        true
    }

    fn run_block(
        &self,
        start: usize,
        mut state: State,
        entries: &mut BTreeMap<usize, Incoming>,
        pending: &mut VecDeque<usize>,
        remaining: &mut usize,
    ) -> bool {
        let mut pc = start;
        loop {
            match self.advance(start, pc, &mut state, entries, pending, remaining) {
                Advance::Next(next) => pc = next,
                Advance::Stop => return true,
                Advance::Fail => return false,
            }
        }
    }

    fn advance(
        &self,
        start: usize,
        pc: usize,
        state: &mut State,
        entries: &mut BTreeMap<usize, Incoming>,
        pending: &mut VecDeque<usize>,
        remaining: &mut usize,
    ) -> Advance {
        if pc != start && entries.contains_key(&pc) {
            return if merge_entry(
                entries,
                pending,
                pc,
                state.clone(),
                self.function.code.len(),
            ) {
                Advance::Stop
            } else {
                Advance::Fail
            };
        }
        let Some((instruction, row)) = self.transfer_at(pc, state, remaining) else {
            return Advance::Fail;
        };
        let Some((targets, count)) = successor_targets(pc, instruction) else {
            return Advance::Fail;
        };
        self.advance_successors(
            pc,
            state,
            row,
            instruction,
            &targets[..count],
            entries,
            pending,
        )
    }

    fn advance_successors(
        &self,
        pc: usize,
        state: &mut State,
        row: Operation<u64, ()>,
        instruction: crate::bytecode::WideInstruction,
        successors: &[usize],
        entries: &mut BTreeMap<usize, Incoming>,
        pending: &mut VecDeque<usize>,
    ) -> Advance {
        if successors.is_empty() {
            return Advance::Stop;
        }
        if successors.len() == 1 && successors[0] == pc + 1 {
            return self.fallthrough(pc, state, entries, pending);
        }
        if propagate_edges(
            successors,
            state,
            row,
            pc,
            instruction.jump_target() as usize,
            self.entry,
            entries,
            pending,
            self.function.code.len(),
        ) {
            Advance::Stop
        } else {
            Advance::Fail
        }
    }

    fn fallthrough(
        &self,
        pc: usize,
        state: &State,
        entries: &mut BTreeMap<usize, Incoming>,
        pending: &mut VecDeque<usize>,
    ) -> Advance {
        let next = pc + 1;
        if next >= self.function.code.len() {
            return Advance::Fail;
        }
        if entries.contains_key(&next) {
            return if merge_entry(
                entries,
                pending,
                next,
                state.clone(),
                self.function.code.len(),
            ) {
                Advance::Stop
            } else {
                Advance::Fail
            };
        }
        Advance::Next(next)
    }

    fn transfer_at(
        &self,
        pc: usize,
        state: &mut State,
        remaining: &mut usize,
    ) -> Option<(crate::bytecode::WideInstruction, Operation<u64, ()>)> {
        if *remaining == 0 {
            return None;
        }
        *remaining -= 1;
        let instruction = self.function.instruction_at(pc);
        if matches!(self.entry, bare::Entry::Bare { .. })
            && instruction.op() == crate::bytecode::Op::Return
            && !instruction.returns_no_values()
        {
            return None;
        }
        let row =
            Operation::<u64, ()>::decode_projected(instruction, self.context, (|| (), ()), true)?;
        transfer::validate(self.program, row, state, self.entry)?;
        Some((instruction, row))
    }
}

fn successor_targets(
    pc: usize,
    instruction: crate::bytecode::WideInstruction,
) -> Option<([usize; 2], usize)> {
    let mut targets = [0; 2];
    let mut count = 0;
    let mut overflow = false;
    crate::bytecode::for_each_instruction_successor(pc, instruction, |target| {
        if count < targets.len() {
            targets[count] = target;
            count += 1;
        } else {
            overflow = true;
        }
    });
    (!overflow).then_some((targets, count))
}

fn propagate_edges(
    successors: &[usize],
    state: &State,
    row: Operation<u64, ()>,
    source_pc: usize,
    jump_target: usize,
    entry: bare::Entry<'_>,
    entries: &mut BTreeMap<usize, Incoming>,
    pending: &mut VecDeque<usize>,
    code_len: usize,
) -> bool {
    if successors.len() == 1 {
        return merge_entry(entries, pending, successors[0], state.clone(), code_len);
    }
    for &pc in successors {
        if pc >= code_len {
            return false;
        }
        let mut incoming = state.clone();
        if !refine_edge(&mut incoming, row, source_pc, jump_target, entry, pc) {
            continue;
        }
        if !merge_entry(entries, pending, pc, incoming, code_len) {
            return false;
        }
    }
    true
}

fn refine_edge(
    state: &mut State,
    row: Operation<u64, ()>,
    source_pc: usize,
    jump_target: usize,
    entry: bare::Entry<'_>,
    target: usize,
) -> bool {
    let (
        Operation::JumpIf {
            register,
            taken,
            truth,
            ..
        },
        bare::Entry::Bare { .. },
    ) = (row, entry)
    else {
        return true;
    };
    if jump_target == source_pc + 1 {
        return true;
    }
    transfer::refine_branch(state, register, truth, (target == jump_target) == taken)
}

fn merge_entry(
    entries: &mut BTreeMap<usize, Incoming>,
    pending: &mut VecDeque<usize>,
    pc: usize,
    state: State,
    code_len: usize,
) -> bool {
    if pc >= code_len {
        return false;
    }
    if let Some(slot) = entries.get_mut(&pc) {
        if slot.state.join_from(&state) && !slot.queued {
            slot.queued = true;
            pending.push_back(pc);
        }
        return true;
    }
    entries.insert(
        pc,
        Incoming {
            state,
            queued: true,
        },
    );
    pending.push_back(pc);
    true
}
