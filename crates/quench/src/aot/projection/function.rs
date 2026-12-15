//! One reached function of the closed program, defined by its rows: its signature from the solve's facts
//! (`signature`), then each reached instruction's staged row over the registers' homes (`closed::step`), the
//! control and calls the rows end in realized as blocks, jumps, returns and direct calls (`define`).
#[path = "function/allocated.rs"]
mod allocated;
#[path = "function/calls.rs"]
mod calls;
#[path = "function/catch.rs"]
mod catch;
#[path = "function/fields.rs"]
mod fields;
#[path = "function/flow.rs"]
mod flow;
#[path = "function/host.rs"]
mod host;
#[path = "function/numbers.rs"]
mod numbers;

use allocated::Emitted;
use super::homes::{self, Registers, Reps, Vars};
use std::collections::HashMap;
use super::module::{Edge, FIRST_FILE, Unit};
use super::refusal::{Missing, Refused};
use quench_layers::engine::closed::{self, ClosedPlans, ClosedProofs, Rep, Stepped};
use quench_layers::engine::closed_code::frontend::{
    Builder, FunctionBuilderContext, Variable,
};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_runtime::bytecode::{
    Handler, Operand, Register, WideInstruction, falls_into_next, instruction_successors,
};
use quench_runtime::staged::proofs::{EnvironmentCell, HeldClass, Making, Proofs, RowFacts, Site, Target};
use quench_runtime::staged::demand::Wraps;

/// A reached function's calling convention, from the solve: its parameters' homes and machine types, and what
/// it returns; with the representation each register keeps over the whole function.
#[derive(Clone)]
pub(super) struct Signature {
    pub(super) params: Vec<ir::Type>,
    pub(super) returns: Vec<ir::Type>,
    /// The home register of each passed parameter, in the order `params` lists them.
    homes: Vec<(u16, Register)>,
    returned: Option<Rep>,
    reps: Vec<Reps>,
    /// The representation each parameter of `homes` is passed in.
    passed: Vec<Rep>,
    /// The wrapping int32 sums and the reads that take their int32s (`staged::demand`).
    wraps: Wraps,
    /// Whether the function takes its `this`, a record's address, as its first parameter.
    this: bool,
}

/// The solve's answer for reached function `index`: `Missing` where the solve does not reach it.
fn reached<T>(module: &Unit<'_>, index: u32, query: impl FnOnce(&Proofs<'_>) -> Option<T>) -> Result<T, Missing> {
    proven(module, query).ok_or(Missing::NotReached { function: index })
}

/// The global function whose rows reached function `index` is defined by (`Proofs::source_of`).
fn source_of(module: &Unit<'_>, index: u32) -> Result<u32, Missing> {
    reached(module, index, |proofs| proofs.source_of(index))
}

/// The solve's sealed facts of the program, answering one question (`ClosedWorld::proven`): the answer is an owned value
/// (a decision), never a borrow of the solve.
fn proven<T>(module: &Unit<'_>, query: impl FnOnce(&Proofs<'_>) -> T) -> T {
    module.world.proven(query)
}

/// Each register's representation over function `index`: the join of what every definition of it leaves in it
/// (its slot where each successor starts) and, for a parameter, what its calls enter it with.
fn reps(module: &Unit<'_>, index: u32) -> Result<(Vec<Reps>, Wraps), Refused> {
    let source = source_of(module, index)?;
    let function = module.set.record(source);
    let mut reps = vec![Reps::default(); usize::from(function.registers)];
    let code: Vec<WideInstruction> = module.set.instructions(source);
    for (pc, instruction) in code.iter().enumerate() {
        if !proven(module, |proofs| proofs.reached(index, pc)) {
            continue;
        }
        let (row, returning) = instruction.split_return();
        let Some(register) = row.defined_register() else {
            continue;
        };
        let at = register.index();
        let op = instruction.op();
        reps[at] = definition_reps(module, index, (pc, *instruction), (register, returning), reps[at])
            .map_err(|why| Refused::at_instruction(pc, op, why))?;
    }
    catch::bind_reps(module, index, &function.handlers, &mut reps)?;
    let wraps = match function.handlers.is_empty() {
        true => wrapped(module, index, &code, &reps),
        false => Wraps::default(),
    };
    let wrapped = wraps.wrapping_proofs().map(|proof| code[proof.pc()]);
    for register in wrapped.filter_map(|instruction| instruction.defined_register()) {
        let at = register.index();
        reps[at] = reps[at].with(Some(Rep::Int32))?;
    }
    if !module.is_root(index) {
        parameter_reps(module, index, &mut reps)?;
    }
    Ok((reps, wraps))
}

fn parameter_reps(module: &Unit<'_>, index: u32, reps: &mut [Reps]) -> Result<(), Missing> {
    let function = module.set.record(source_of(module, index)?);
    if proven(module, |proofs| proofs.reached(index, 0)) {
        for (_, home) in quench_runtime::bytecode::unfold::parameter_homes(function) {
            let at = home.index();
            let rep = homes::rep_of(&module.stage(), entry.slots[at])
                .map_err(|why| Missing::Parameter { at, why: Box::new(why) })?;
            reps[at] = reps[at].with(rep)?;
        }
    }
    Ok(())
}

/// A join can mix unrelated temporaries after their last use. Only a live
/// result needs a home there. The row still runs, including all its effects.
/// A return always contributes to the ABI, even without a local successor.
fn definition_reps(
    module: &Unit<'_>,
    index: u32,
    (pc, instruction): (usize, WideInstruction),
    (register, returning): (Register, bool),
    mut reps: Reps,
) -> Result<Reps, Missing> {
    let source = source_of(module, index)?;
    if returning {
        return reps.with(homes::proven_rep(proven(module, |proofs| proofs.rep_returned(index)))?);
    }
    for next in instruction_successors(pc, instruction) {
        let Some(Some(after)) = solved.before.get(next) else {
            continue;
        };
        let slot = after.slots[register.index()];
        let rep = homes::rep_of(&stage, slot).or_else(|why| {
            let masks = module.program.register_root_masks(solved.source);
            if masks.is_some_and(|live| !live.is_live(next, register)) {
                Ok(Some(Rep::Static))
            } else {
                Err(why)
            }
        })?;
        reps = reps.with(rep)?;
    }
    Ok(reps)
}

/// The wrapping sums of the function's `code` (`staged::demand`): its operands are int32 where the solve proves them
/// so and their homes keep them so. A function with handlers wraps none: a handler may read any register.
fn wrapped(module: &Module<'_>, (code, solved): (&[WideInstruction], &Solved), reps: &[Reps]) -> Wraps {
    let int32 = |pc: usize, operand: Operand| match (operand.register_index(), solved.before.get(pc)) {
        (Some(register), Some(Some(before))) => {
            let slot = before.slots[register.index()];
            homes::int32_slot(slot) && reps[register.index()].at(slot) == Some(Rep::Int32)
        }
        (Some(_), _) => false,
        (None, _) => homes::constant_is_int32(module.program, operand),
    };
    let (program, _) = module.set.function(source);
    let int32 = |pc: usize, operand: Operand| match operand.register_index() {
        Some(register) => {
            proven(module, |proofs| proofs.holds_int32(index, pc, register))
                && reps[usize::from(register)].at(HeldClass::Int32) == Some(Rep::Int32)
        }
        None => homes::constant_is_int32(program, operand),
    };
    proven(module, |proofs| proofs.wraps_of(index, code, reps.len(), int32)).unwrap_or_default()
}

/// The signature of reached function `index`: the entry is `main`, which returns the process's status.
pub(super) fn signature(module: &Unit<'_>, index: u32) -> Result<Signature, Refused> {
    let (reps, wraps) = reps(module, index)?;
    let mut signature = Signature {
        params: Vec::new(),
        returns: Vec::new(),
        homes: Vec::new(),
        returned: None,
        reps,
        passed: Vec::new(),
        wraps,
        this: false,
    };
    if module.is_root(index) {
        signature.returns.push(types::I32);
    } else {
        let source = source_of(module, index)?;
        signature.parameters(module, index, source)?;
        signature.returned = homes::proven_rep(proven(module, |proofs| proofs.rep_returned(index)))
            .map_err(|why| Missing::Return(Box::new(why)))?;
        signature.returns.extend(signature.returned.and_then(homes::machine));
    }
    Ok(signature)
}

impl Signature {
    /// Derive each parameter's machine type and home together. A value held
    /// entirely by the solve consumes no argument in the residual call.
    fn parameters(&mut self, module: &Unit<'_>, index: u32, source: u32) -> Result<(), Missing> {
        let function = module.set.record(source);
        let homes = proven(module, |proofs| proofs.parameter_homes(function, source)).map_err(Missing::Parameters)?;
        let this = proven(module, |proofs| proofs.rep_of_this(index)).ok().flatten();
        if this == Some(Rep::Word) {
            self.this = true;
            self.params.push(types::I64);
        }
        for (position, home) in homes {
            let at = home.index();
            let slot = entry.map_or(quench_runtime::staged::abstract_frame::Slot::UNSET, |row| row.slots[at]);
            let Some(rep) = self.reps[at].at(slot) else { continue };
            let Some(ty) = homes::machine(rep) else { continue };
            self.homes.push((position, home));
            self.passed.push(rep);
            self.params.push(ty);
        }
        Ok(())
    }
}

/// What a step's realization needs of the function being defined.
struct Definer<'m, 'b, 'f> {
    module: &'m Unit<'m>,
    index: u32,
    /// The row (pc) being defined: with `index`, the key of the solve's sealed answers about its registers.
    row: usize,
    /// The global function whose rows the body is defined by (`Proofs::source_of`).
    source: u32,
    builder: &'b mut Builder<'f>,
    signature: &'m Signature,
    vars: Vec<Vars>,
    locals: closed::Locals,
    blocks: Vec<Option<ir::Block>>,
    /// The function's `this`, where it takes one (`Signature::this`).
    this: Option<ir::Value>,
    /// The variable and representation of each field of each record kept in variables (`Placed::Register`).
    fields: HashMap<(Site, u32), (Variable, Rep)>,
    /// The catch block a call or throw in the row being defined resumes at, where the row lies in a try (`catch_at`).
    catching: Option<ir::Block>,
    /// Each handler of the function with its catch block (`catch::catch_blocks`).
    catches: Vec<(Handler, ir::Block)>,
}

/// The function `index` as a Cranelift function, defined by its rows.
pub(super) fn define(
    module: &Unit<'_>,
    context: &mut FunctionBuilderContext,
    index: u32,
) -> Result<ir::Function, Refused> {
    let (declared, signature) = module.declared[index as usize]
        .as_ref()
        .ok_or(Missing::Undeclared)?;
    let name = ir::UserFuncName::user(NATIVE_FUNCTION_NAMESPACE, *declared);
    let mut function = ir::Function::with_name_signature(name, module.image.abi(signature));
    let mut builder = Builder::new(&mut function, context);
    let source = source_of(module, index)?;
    let (program, local) = module.set.function(source);
    let code: Vec<_> = module.set.instructions(source);
    let mut blocks = vec![None; code.len() + 1];
    for pc in reached(module, index, |proofs| proofs.leaders(index))? {
        blocks[pc] = Some(builder.create_block());
    }
    let vars = signature.reps.iter().map(|&reps| homes::declare(&mut builder, reps)).collect();
    let catches = catch::catch_blocks(&mut builder, &module.set.record(source).handlers);
    let mut definer = Definer {
        module,
        index,
        row: 0,
        source,
        builder: &mut builder,
        signature,
        vars,
        locals: closed::Locals::new(program, program.function(local as usize)),
        blocks,
        this: None,
        fields: HashMap::new(),
        catching: None,
        catches,
    };
    definer.enter();
    definer.body(&code)?;
    definer.catch_bodies()?;
    builder.seal_all_blocks();
    builder.finalize(module.image.frontend);
    Ok(function)
}

impl Definer<'_, '_, '_> {
    /// The solve's sealed facts of the program, answering one question. The view borrows the solve's stage only for
    /// the question, so the answer is an owned value (a decision), never a borrow of the solve.
    pub(super) fn proven<T>(&self, query: impl FnOnce(&Proofs<'_>) -> T) -> T {
        proven(self.module, query)
    }
}

impl<'f> Definer<'_, '_, 'f> {
    /// The entry block: the parameters defined in their homes, then on to pc 0.
    pub(super) fn enter(&mut self) {
        let entry = self.builder.create_block();
        self.builder.append_block_params_for_function_params(entry);
        self.builder.switch_to_block(entry);
        if self.index == self.module.roots[FIRST_FILE as usize] {
            self.register_roots();
        }
        let mut params = self.builder.block_params(entry).to_vec();
        if self.signature.this {
            self.this = Some(params.remove(0));
        }
        for ((&(_, home), &rep), value) in self.signature.homes.iter().zip(&self.signature.passed).zip(params) {
            // A passed value is of its home's class, so no other class's home refuses it.
            let _ = homes::define(self.builder, &self.vars[home.index()], value, rep);
        }
        if let Some(first) = self.blocks[0] {
            code::jump(self.builder, first, &[]);
        }
    }

    /// The entry registers the image's site table (none yet, so 0) and its root table before any code runs: the
    /// collector's roots from its first allocation (`frames::quench_sites`).
    fn register_roots(&mut self) {
        let table = code::constant(self.builder, types::I64, 0);
        let roots = super::module::data_address(self.builder, super::statics::ROOTS);
        self.edge(Edge::Sites, &[table, roots]);
    }

    /// Every instruction of the function, in order, each block opened at its leader.
    pub(super) fn body(&mut self, code: &[WideInstruction]) -> Result<(), Refused> {
        let mut open = false;
        for (pc, &instruction) in code.iter().enumerate() {
            self.row = pc;
            self.catching = self.catch_at(pc);
            if let Some(block) = self.blocks[pc] {
                if open {
                    code::jump(self.builder, block, &[]);
                }
                self.builder.switch_to_block(block);
                open = true;
            }
            if !open {
                continue;
            }
            let Some(before) = self.proven(|proofs| proofs.row(self.index, pc)) else {
                // No path reaches this pc: its block traps, which no run reaches.
                code::unreachable(self.builder);
                open = false;
                continue;
            };
            open = self
                .instruction(pc, instruction, &before)
                .map_err(|why| Refused::at_instruction(pc, instruction.op(), why))?;
        }
        if open {
            code::unreachable(self.builder);
        }
        Ok(())
    }

    /// The instruction at `pc` by its row: whether control falls into the next instruction.
    pub(super) fn instruction(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
    ) -> Result<bool, Missing> {
        let (instruction, returning) = instruction.split_return();
        let falls = self.step(pc, instruction, before)?;
        if returning {
            if !before.returns() {
                return Err(Missing::NoReturnValue);
            }
            let returnable = self.returned_value()?;
            self.ret(instruction.result_register(), returnable, before)?;
            return Ok(false);
        }
        Ok(falls)
    }

    /// The instruction at `pc`, with no return of its own, by its row: whether control falls into the next one.
    pub(super) fn step(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
    ) -> Result<bool, Missing> {
        if self.static_fold(pc, instruction)? {
            return Ok(falls_into_next(pc, instruction));
        }
        let plans = self.plans(pc, instruction, before)?;
        let stepped = self.emit(pc, instruction, before, plans)?;
        match stepped {
            Stepped::Value => Ok(falls_into_next(pc, instruction)),
            Stepped::Realized => Ok(false),
            Stepped::Control(flow) => self.flow(flow, before),
            Stepped::Call(site) => self.call(pc, site, before),
        }
    }

    /// The blocks of `instruction`'s ordinary successors at `pc`, in `instruction_successors` order, for the row to
    /// realize its jump or branch on (`ClosedPlans::successors`); a successor with no block is `None`.
    fn successors(&self, pc: usize, instruction: WideInstruction) -> [Option<ir::Block>; 2] {
        let mut successors = [None; 2];
        for (slot, next) in successors.iter_mut().zip(instruction_successors(pc, instruction)) {
            *slot = self.blocks.get(next).copied().flatten();
        }
        successors
    }

    fn environment_plan(
        &mut self,
        cell: Option<EnvironmentCell>,
        tickets: &mut ClosedProofs,
    ) -> Result<Option<closed::SlotAt>, Missing> {
        let module = self.module;
        module.storage.cell(cell, &mut tickets.stored, || {
            module.cells.map(|cells| super::module::data_address(self.builder, cells.index()))
        }).map_err(Missing::Storage)
    }

    fn plans(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
    ) -> Result<ClosedPlans, Missing> {
        let host = self.host_value(pc, before)?;
        let mut tickets = ClosedProofs::default();
        let target = self.proven(|proofs| proofs.target_at(self.index, pc));
        let text = self.text_host(pc);
        let (field, store) = self.field_plans(pc, instruction, &mut tickets)?;
        let (element_read, element_store, element_write) = self.element_plans(pc, &mut tickets).map_err(Missing::Storage)?;
        let made = match self.proven(|proofs| proofs.making_at(self.index, pc)) {
            Some(Making::Record(site)) => Some(self.record(self.proof_of(site))),
            Some(Making::Array(site)) => Some(self.allocate_array(site).map_err(Missing::Storage)?),
            None => None,
        };
        let named = self.proven(|proofs| proofs.field_at(self.index, pc).map(|access| access.atom()));
        let environment = self.environment_plan(self.proven(|proofs| proofs.environment_at(self.index, pc)), &mut tickets)?;
        let unobserved = self.proven(|proofs| proofs.unobserved_return_count(self.source));
        let truncated_sum = self.signature.wraps.proof_at(pc).map(|proof| tickets.wraps.push(proof));
        Ok(ClosedPlans {
            allocated: made.as_ref().map(Emitted::record),
            clock: matches!(target, Target::Clock),
            line: matches!(target, Target::Line),
            text,
            named,
            slot: environment,
            environment: true,
            generic: true,
            call: true,
            unobserved_return_count: unobserved,
            truncated_sum,
            host,
            field,
            store,
            element_read,
            element_store,
            element_write,
            this: self.this.is_some(),
            successors: self.successors(pc, instruction),
            proofs: tickets,
            ..ClosedPlans::default()
        })
    }

    /// All row, call and edge accesses use the same Cranelift homes.
    fn registers<'a>(&'a mut self, before: &'a RowFacts) -> (&'a mut Builder<'f>, Registers<'a>) {
        let homes = Registers {
            locals: &mut self.locals,
            module: self.module,
            source: self.source,
            at: (self.index, self.row),
            vars: &self.vars,
            reps: &self.signature.reps,
            before,
            refused: None,
            this: self.this,
            wrapped: None,
        };
        (self.builder, homes)
    }

    fn emit(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &RowFacts,
        plans: ClosedPlans,
    ) -> Result<Stepped, Missing> {
        let module = self.module;
        let (facts, context) = (module.world.facts(), module.set.context(self.source));
        let edges: &dyn closed::EdgeEmitter = &host::RowEdges { image: module.image, catching: self.catching };
        let wraps = &self.signature.wraps;
        let (builder, mut homes) = self.registers(before);
        homes.wrapped = wraps.proof_at(pc).map(|proof| (wraps, proof));
        let stepped = closed::step(builder, &mut homes, (plans, facts), instruction, context, Some(edges))
            .map_err(|_| Missing::OpenGuard)?;
        if let Some(why) = homes.refused {
            return Err(why);
        }
        stepped.ok_or_else(|| Missing::NoClosedRow { family: instruction.op().staged() })
    }
}
