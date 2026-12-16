//! The representations of a reached function's registers, settled by the one fixpoint the u-jit runs
//! (`base_region::repr::fixpoint`). The closed world supplies the facts: each row's writers from the solver's answers
//! (`Proofs::rep_at` at each successor, `rep_returned` at a return), the handlers' bound payloads and the parameters
//! the entry holds (the entries), and the wrapping sums' int32 results (`staged::demand`).
use super::super::homes::{self, Reps};
use super::super::module::Unit;
use super::super::refusal::{Missing, Refused};
use super::{catch, proven, source_of};
use quench_compiled::compiled::base_region::repr::fixpoint::{RepFacts, fixpoint, fixpoint_from, raise};
use quench_layers::engine::closed::Rep;
use quench_runtime::bytecode::{Op, Operand, Register, WideInstruction, instruction_successors};
use quench_runtime::staged::demand::Wraps;
use quench_runtime::staged::proofs::HeldClass;
use quench_runtime::staged::LoopWindow;

/// The closed world's facts of one reached function: its entries and its rows' writers.
struct Closed<'m> {
    module: &'m Unit<'m>,
    index: u32,
    source: u32,
    code: Vec<WideInstruction>,
    /// Each register's entry representation: a handler's bound payload, then a parameter the entry holds.
    entries: Vec<Option<Reps>>,
    /// The rows (pcs) whose wrapping sum takes `Int32` in the register it defines.
    wrapping: Vec<usize>,
}

impl<'m> Closed<'m> {
    /// The facts of reached function `index`, with its handlers' bound payloads as entries.
    fn new(module: &'m Unit<'m>, index: u32) -> Result<Self, Refused> {
        let source = source_of(module, index)?;
        let function = module.set.record(source);
        let mut entries = vec![None; usize::from(function.registers)];
        for (register, rep) in catch::bind_reps(module, index, &function.handlers)? {
            raise(&mut entries[register.index()], Some(Reps::of(rep)))?;
        }
        let code = module.set.instructions(source);
        Ok(Self { module, index, source, code, entries, wrapping: Vec::new() })
    }

    /// Raises the parameters' representations into `reprs`, for a function its calls enter (the root is entered by the
    /// runtime).
    fn parameters(&self, reprs: &mut [Option<Reps>]) -> Result<(), Refused> {
        let module = self.module;
        if module.is_root(self.index) || !proven(module, |proofs| proofs.reached(self.index, 0)) {
            return Ok(());
        }
        let function = module.set.record(self.source);
        for (_, home) in quench_runtime::bytecode::unfold::parameter_homes(function) {
            let at = home.index();
            let rep = homes::proven_rep(proven(module, |proofs| proofs.rep_at(self.index, 0, home)))
                .map_err(|why| Missing::Parameter { at, why: Box::new(why) })?;
            raise(&mut reprs[at], rep.map(Reps::of))?;
        }
        Ok(())
    }

    /// The representation register `register` takes on entry to successor `next`: the solve's proof, or `Static`
    /// where the register is dead there.
    fn successor(&self, next: usize, register: Register) -> Result<Option<Rep>, Missing> {
        let module = self.module;
        homes::proven_rep(proven(module, |proofs| proofs.rep_at(self.index, next, register))).or_else(|why| {
            let (program, local) = module.set.function(self.source);
            let masks = program.register_root_masks(local);
            if masks.is_some_and(|live| !live.is_live(next, register)) {
                Ok(Some(Rep::Static))
            } else {
                Err(why)
            }
        })
    }

    /// The representations the instruction at `pc` gives `register`, which it defines: the return's, or each
    /// successor's.
    fn produced(&self, pc: usize, instruction: WideInstruction, register: Register) -> Result<Vec<Option<Rep>>, Missing> {
        let (_, returning) = instruction.split_return();
        if returning {
            let returned = proven(self.module, |proofs| proofs.rep_returned(self.index));
            return Ok(vec![homes::proven_rep(returned)?]);
        }
        instruction_successors(pc, instruction)
            .into_iter()
            .map(|next| self.successor(next, register))
            .collect()
    }

    /// Row `pc`'s definitions raise each register it defines to each of its `produced` representations.
    fn definitions(&self, pc: usize, reprs: &mut [Option<Reps>]) -> Result<bool, Refused> {
        let instruction = self.code[pc];
        let op = instruction.op();
        let (row, _) = instruction.split_return();
        let mut registers: Vec<Register> = row.defined_register().into_iter().collect();
        registers.extend(window_writes(row));
        if registers.is_empty() || !proven(self.module, |proofs| proofs.reached(self.index, pc)) {
            return Ok(false);
        }
        let mut moved = false;
        for register in registers {
            let produced = self.produced(pc, instruction, register).map_err(|why| Refused::at_instruction(pc, op, why))?;
            for rep in produced {
                let slot = &mut reprs[register.index()];
                moved |= raise(slot, rep.map(Reps::of)).map_err(|why| Refused::at_instruction(pc, op, why))?;
            }
        }
        Ok(moved)
    }

    /// The wrapping sum at `pc` raises the register it defines to `Int32`.
    fn wrap(&self, pc: usize, reprs: &mut [Option<Reps>]) -> Result<bool, Refused> {
        let instruction = self.code[pc];
        let Some(register) = instruction.defined_register() else {
            return Ok(false);
        };
        let int32 = Reps::of(Rep::Int32);
        raise(&mut reprs[register.index()], Some(int32))
            .map_err(|why| Refused::at_instruction(pc, instruction.op(), why))
    }
}

impl RepFacts for Closed<'_> {
    type Value = Reps;
    type Refusal = Refused;

    fn webs(&self) -> usize {
        self.entries.len()
    }

    fn rows(&self) -> usize {
        self.code.len()
    }

    fn entry(&self, web: usize) -> Result<Option<Reps>, Refused> {
        Ok(self.entries[web])
    }

    fn settle(&self, pc: usize, reprs: &mut [Option<Reps>]) -> Result<bool, Refused> {
        let mut moved = self.definitions(pc, reprs)?;
        if self.wrapping.contains(&pc) {
            moved |= self.wrap(pc, reprs)?;
        }
        Ok(moved)
    }
}

/// The window registers a counted-loop row writes besides its result: the prepare writes the counter, remaining count
/// and mode, the step the counter and remaining count. Their reps come from the solve like any other definition.
fn window_writes(row: WideInstruction) -> Vec<Register> {
    let op = row.op();
    if op == Op::CountedLoopPrep {
        LoopWindow::from_base(row.register_a()).prepared().to_vec()
    } else if op == Op::CountedLoopStep {
        LoopWindow::from_base(row.register_b()).stepped().to_vec()
    } else {
        Vec::new()
    }
}

/// The settled representation of each register: a register no writer reaches keeps the empty `Reps`.
fn settled(reprs: Vec<Option<Reps>>) -> Vec<Reps> {
    reprs.into_iter().map(Option::unwrap_or_default).collect()
}

/// The representations of reached function `index`'s registers, and its wrapping sums. The definitions and handlers
/// settle first, which the wrapping sums' operands read; the parameters and the wrapping sums' `Int32` then join into
/// the same fixpoint. That second fixpoint starts from the first's settled state, since the first's facts are the
/// second's joined with the parameters and its wrapping `Int32`: the step only raises, so it reaches the same fixed point.
pub(super) fn representations(module: &Unit<'_>, index: u32) -> Result<(Vec<Reps>, Wraps), Refused> {
    let mut facts = Closed::new(module, index)?;
    let first = fixpoint(&facts)?;
    let wraps = match module.set.record(facts.source).handlers.is_empty() {
        true => wrapped(module, index, &facts.code, &settled(first.clone())),
        false => Wraps::default(),
    };
    facts.wrapping = wraps.wrapping_proofs().map(|proof| proof.pc()).collect();
    let mut reprs = first;
    facts.parameters(&mut reprs)?;
    Ok((settled(fixpoint_from(&facts, reprs)?), wraps))
}

/// The wrapping sums of the function's `code` (`staged::demand`): its operands are int32 where the solve proves them
/// so and their homes keep them so.
fn wrapped(module: &Unit<'_>, index: u32, code: &[WideInstruction], reps: &[Reps]) -> Wraps {
    let Some(source) = proven(module, |proofs| proofs.source_of(index)) else {
        return Wraps::default();
    };
    let (program, _) = module.set.function(source);
    let int32 = |pc: usize, operand: Operand| match operand.register_index() {
        Some(register) => {
            proven(module, |proofs| proofs.holds_int32(index, pc, register))
                && reps[register.index()].at(HeldClass::Int32) == Some(Rep::Int32)
        }
        None => homes::constant_is_int32(program, operand),
    };
    proven(module, |proofs| proofs.wraps_of(index, code, reps.len(), int32)).unwrap_or_default()
}
