//! One reached function of the closed program, defined by its rows: its signature from the solve's facts
//! (`signature`), then each reached instruction's staged row over the registers' homes (`closed::step`), the
//! control and calls the rows end in realized as blocks, jumps, returns and direct calls (`define`).
#[path = "function/calls.rs"]
mod calls;
#[path = "function/fields.rs"]
mod fields;
#[path = "function/flow.rs"]
mod flow;
#[path = "function/host.rs"]
mod host;
#[path = "function/numbers.rs"]
mod numbers;

use super::homes::{self, Registers, Reps, Vars};
use std::collections::HashMap;
use super::module::{Edge, FIRST_FILE, FileUnit};
use super::refusal::{Missing, Refused};
use quench_layers::engine::closed::{self, ClosedPlans, Rep, Stepped};
use quench_layers::engine::closed_code::frontend::{
    Builder, FunctionBuilderContext, Variable,
};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_runtime::bytecode::{
    Operand, Register, WideInstruction, falls_into_next, instruction_successors,
};
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_stage::Site;
use quench_runtime::staged::abstract_frame::{Snapshot, Effect};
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

/// The solve of reached function `index`.
fn solved<'m>(module: &'m FileUnit<'_>, index: u32) -> Result<&'m Solved, Missing> {
    module.solved[index as usize]
        .as_ref()
        .ok_or(Missing::NotReached { function: index })
}

/// Each register's representation over function `index`: the join of what every definition of it leaves in it
/// (its slot where each successor starts) and, for a parameter, what its calls enter it with.
fn reps(module: &FileUnit<'_>, index: u32) -> Result<(Vec<Reps>, Wraps), Refused> {
    let solved = solved(module, index)?;
    let function = module.program.function(solved.source as usize);
    let mut reps = vec![Reps::default(); usize::from(function.registers)];
    let code: Vec<WideInstruction> = function.instructions().collect();
    for (pc, instruction) in code.iter().enumerate() {
        if solved.before.get(pc).is_none_or(Option::is_none) {
            continue;
        }
        let (row, returning) = instruction.split_return();
        let Some(register) = row.defined_register() else {
            continue;
        };
        let at = usize::from(register);
        let op = instruction.op();
        reps[at] = definition_reps(module, index, (pc, *instruction), (register, returning), reps[at])
            .map_err(|why| Refused::at_instruction(pc, op, why))?;
    }
    let wraps = match function.handlers.is_empty() {
        true => wrapped(module, (&code, &solved), &reps),
        false => Wraps::default(),
    };
    let wrapped = wraps.wrapping.iter().map(|pc| code[pc]);
    for register in wrapped.filter_map(|instruction| instruction.defined_register()) {
        let at = usize::from(register);
        reps[at] = reps[at].with(Some(Rep::Int32))?;
    }
    if index != module.entry {
        parameter_reps(module, index, &mut reps)?;
    }
    Ok((reps, wraps))
}

fn parameter_reps(module: &FileUnit<'_>, index: u32, reps: &mut [Reps]) -> Result<(), Missing> {
    let solve = solved(module, index)?;
    let function = module.program.function(solve.source as usize);
    if let Some(Some(entry)) = solve.before.first() {
        for (_, home) in quench_runtime::bytecode::unfold::parameter_homes(function) {
            let at = usize::from(home);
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
    module: &FileUnit<'_>,
    index: u32,
    (pc, instruction): (usize, WideInstruction),
    (register, returning): (Register, bool),
    mut reps: Reps,
) -> Result<Reps, Missing> {
    let solved = solved(module, index)?;
    let stage = module.stage();
    if returning {
        return reps.with(homes::rep_of(&stage, solved.returned)?);
    }
    for next in instruction_successors(pc, instruction) {
        let Some(Some(after)) = solved.before.get(next) else {
            continue;
        };
        let slot = after.slots[usize::from(register)];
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
fn wrapped(module: &FileUnit<'_>, (code, solved): (&[WideInstruction], &Solved), reps: &[Reps]) -> Wraps {
    let int32 = |pc: usize, operand: Operand| match (operand.register_index(), solved.before.get(pc)) {
        (Some(register), Some(Some(before))) => {
            let slot = before.slots[usize::from(register)];
            homes::int32_slot(slot) && reps[usize::from(register)].at(slot) == Some(Rep::Int32)
        }
        (Some(_), _) => false,
        (None, _) => homes::constant_is_int32(module.program, operand),
    };
    quench_runtime::staged::demand::wraps(
        code,
        reps.len(),
        |pc| quench_runtime::staged::Operation::number_of(code[pc]),
        int32,
        &solved.demand,
    )
}

/// The signature of reached function `index`: the entry is `main`, which returns the process's status.
pub(super) fn signature(module: &FileUnit<'_>, index: u32) -> Result<Signature, Refused> {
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
    if index == module.entry {
        signature.returns.push(types::I32);
    } else {
        let solve = solved(module, index)?;
        signature.parameters(module, solve)?;
        signature.returned = homes::rep_of(&module.stage(), solve.returned)
            .map_err(|why| Missing::Return(Box::new(why)))?;
        signature.returns.extend(signature.returned.and_then(homes::machine));
    }
    Ok(signature)
}

impl Signature {
    /// Derive each parameter's machine type and home together. A value held
    /// entirely by the solve consumes no argument in the residual call.
    fn parameters(&mut self, module: &FileUnit<'_>, solve: &Solved) -> Result<(), Missing> {
        let function = module.program.function(solve.source as usize);
        let homes = closed::parameter_homes(&module.stage(), function, solve.source).map_err(Missing::Parameters)?;
        let entry = solve.before.first().and_then(Option::as_ref);
        if entry.is_some_and(|row| {
            homes::rep_of(&module.stage(), row.this).ok().flatten() == Some(Rep::Word)
        }) {
            self.this = true;
            self.params.push(types::I64);
        }
        for (position, home) in homes {
            let at = usize::from(home);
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
    module: &'m FileUnit<'m>,
    index: u32,
    builder: &'b mut Builder<'f>,
    signature: &'m Signature,
    vars: Vec<Vars>,
    locals: closed::Locals,
    blocks: Vec<Option<ir::Block>>,
    /// The function's `this`, where it takes one (`Signature::this`).
    this: Option<ir::Value>,
    /// The variable and representation of each field of each record kept in variables (`Placement::Register`).
    fields: HashMap<(Site, u32), (Variable, Rep)>,
}

/// The function `index` as a Cranelift function, defined by its rows.
pub(super) fn define(
    module: &FileUnit<'_>,
    context: &mut FunctionBuilderContext,
    index: u32,
) -> Result<ir::Function, Refused> {
    let (declared, signature) = module.declared[index as usize]
        .as_ref()
        .ok_or(Missing::Undeclared)?;
    let name = ir::UserFuncName::user(NATIVE_FUNCTION_NAMESPACE, *declared);
    let mut function = ir::Function::with_name_signature(name, module.image.abi(signature));
    let mut builder = Builder::new(&mut function, context);
    let solve = solved(module, index)?;
    let body = module.program.function(solve.source as usize);
    let code: Vec<_> = body.instructions().collect();
    let mut blocks = vec![None; code.len() + 1];
    for pc in solve.leaders.iter() {
        blocks[pc] = Some(builder.create_block());
    }
    let vars = signature.reps.iter().map(|&reps| homes::declare(&mut builder, reps)).collect();
    let mut definer = Definer {
        module,
        index,
        builder: &mut builder,
        signature,
        vars,
        locals: closed::Locals::new(module.program, body),
        blocks,
        this: None,
        fields: HashMap::new(),
    };
    definer.enter();
    definer.body(&code)?;
    builder.seal_all_blocks();
    builder.finalize(module.image.frontend);
    Ok(function)
}

impl<'f> Definer<'_, '_, 'f> {
    /// The entry block: the parameters defined in their homes, then on to pc 0.
    pub(super) fn enter(&mut self) {
        let entry = self.builder.create_block();
        self.builder.append_block_params_for_function_params(entry);
        self.builder.switch_to_block(entry);
        if self.module.file == FIRST_FILE && self.index == self.module.entry {
            self.register_roots();
        }
        let mut params = self.builder.block_params(entry).to_vec();
        if self.signature.this {
            self.this = Some(params.remove(0));
        }
        for ((&(_, home), &rep), value) in self.signature.homes.iter().zip(&self.signature.passed).zip(params) {
            // A passed value is of its home's class, so no other class's home refuses it.
            let _ = homes::define(self.builder, &self.vars[usize::from(home)], value, rep);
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
        let solved = solved(self.module, self.index)?;
        let mut open = false;
        for (pc, &instruction) in code.iter().enumerate() {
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
            let Some(Some(before)) = solved.before.get(pc) else {
                // No path reaches this pc: its block traps, which no run reaches.
                code::unreachable(self.builder);
                open = false;
                continue;
            };
            open = self
                .instruction(pc, instruction, before)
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
        before: &Snapshot,
    ) -> Result<bool, Missing> {
        let (instruction, returning) = instruction.split_return();
        let falls = self.step(pc, instruction, before)?;
        if returning {
            let after = before.returned.as_deref().ok_or(Missing::NoReturnValue)?;
            self.ret(instruction.result_register(), after)?;
            return Ok(false);
        }
        Ok(falls)
    }

    /// The instruction at `pc`, with no return of its own, by its row: whether control falls into the next one.
    pub(super) fn step(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &Snapshot,
    ) -> Result<bool, Missing> {
        if self.static_fold(pc, instruction, before)? {
            return Ok(falls_into_next(pc, instruction));
        }
        if self.register_field(before)? {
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

    fn environment_plan(&mut self, effect: Option<Effect>) -> Result<Option<closed::SlotAt>, Missing> {
        let module = self.module;
        module.storage.cell(&module.stage(), effect, || {
            module.cells.map(|cells| super::module::data_address(self.builder, cells.index()))
        }).map_err(Missing::Storage)
    }

    /// The exporter's cell an import read at `pc` loads (`ClosedPlans::import`): the place of the exported slot in the
    /// cells of an exporter lowered before this file. An exporter not lowered yet, or one that keeps no word for the
    /// cell, refuses the read.
    fn import_plan(&mut self, pc: usize) -> Result<Option<closed::SlotAt>, Missing> {
        let module = self.module;
        let Some(local) = module.stage().import_read(self.index, pc as u32) else {
            return Ok(None);
        };
        // A function of another file is only called (`Effect::External`), so reading it loads no cell.
        if module.stage().imports_external(self.index, pc as u32) {
            return Ok(Some(closed::SlotAt::Known));
        }
        let (exporter, exported) = module.links.cell(module.file, local);
        let refuse = |why: &str| Missing::Import { slot: local, why: why.to_owned() };
        let lowered = module.image.lowered.borrow();
        let not_lowered = || refuse("its exporter is not lowered before it");
        let cells = lowered.get(exporter as usize).ok_or_else(not_lowered)?;
        let no_word = || refuse("its exporter keeps no word for the cell");
        let place = cells.storage.cell_place(exported).ok_or_else(no_word)?;
        let data = cells.cells.ok_or_else(|| refuse("its exporter has no cell data"))?;
        let record = super::module::data_address(self.builder, data.index());
        Ok(Some(closed::SlotAt::Sealed { record, links: 0, place, widen: false }))
    }

    fn plans(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &Snapshot,
    ) -> Result<ClosedPlans, Missing> {
        let host = self.host_value(before)?;
        let (field, store) = self.field_plans(pc, instruction, before)?;
        let (element_read, element_store, element_write) = self.element_plans(before)?;
        let allocated = match before.effect {
            Some(Effect::EmptyRecord(site)) => Some(self.record(site)),
            Some(Effect::Allocated(site)) => Some(self.allocate_array(site)?),
            _ => None,
        };
        let named = match before.effect {
            Some(Effect::Field { atom, .. }) => Some(atom),
            _ => None,
        };
        Ok(ClosedPlans {
            allocated,
            named,
            slot: self.environment_plan(before.effect)?,
            import: self.import_plan(pc)?,
            environment: true,
            generic: true,
            call: true,
            unobserved_return_count: self.module.stage().unobserved_return_count(solved(self.module, self.index)?.source),
            truncated_sum: self.signature.wraps.wrapping.contains(pc),
            host,
            field,
            store,
            element_read,
            element_store,
            element_write,
            this: self.this.is_some(),
            successors: self.successors(pc, instruction),
            ..ClosedPlans::default()
        })
    }

    /// All row, call and edge accesses use the same Cranelift homes.
    fn registers<'a>(&'a mut self, before: &'a Snapshot) -> (&'a mut Builder<'f>, Registers<'a>) {
        let homes = Registers {
            locals: &mut self.locals,
            module: self.module,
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
        before: &Snapshot,
        plans: ClosedPlans,
    ) -> Result<Stepped, Missing> {
        let module = self.module;
        let (facts, context) = (&module.facts, module.context);
        let wrapped = &self.signature.wraps;
        let (builder, mut homes) = self.registers(before);
        homes.wrapped = Some((wrapped, pc));
        let stepped = closed::step(builder, &mut homes, (plans, facts), instruction, context)
            .map_err(|_| Missing::OpenGuard)?;
        if let Some(why) = homes.refused {
            return Err(why);
        }
        stepped.ok_or_else(|| Missing::NoClosedRow { family: instruction.op().staged() })
    }
}
