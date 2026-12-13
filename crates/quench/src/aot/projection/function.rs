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

use self::host::{HOST_RESULT, host_paths};
use super::homes::{self, Registers, Reps, Vars};
use super::module::Module;
use quench_layers::engine::closed::{self, ClosedPlans, Rep, Stepped};
use quench_layers::engine::closed_code::frontend::{
    FunctionBuilder, FunctionBuilderContext,
};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{
    Op, Operand, Register, WideInstruction, falls_into_next, for_each_instruction_successor,
};
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged;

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
    /// Each pc's wrapped register (`wraps::wraps`): an int32 sum the pc before defined for this pc's ToInt32 alone.
    wraps: Vec<Option<Register>>,
    /// Whether the function takes its `this`, a record's address, as its first parameter.
    this: bool,
}

/// The solve of reached function `index`.
fn solved<'m>(module: &'m Module<'_>, index: u32) -> Result<&'m Solved, String> {
    module.solved[index as usize]
        .as_ref()
        .ok_or_else(|| format!("function {index} is not reached"))
}

/// Each register's representation over function `index`: the join of what every definition of it leaves in it
/// (its slot where each successor starts) and, for a parameter, what its calls enter it with.
fn reps(module: &Module<'_>, index: u32) -> Result<(Vec<Reps>, Vec<Option<Register>>), String> {
    let function = module.program.function(index as usize);
    let solved = solved(module, index)?;
    let mut reps = vec![Reps::default(); usize::from(function.registers)];
    let code: Vec<WideInstruction> = function.instructions().collect();
    plan_definitions(module, solved, &code, &mut reps)?;
    let wraps = match function.handlers.is_empty() {
        true => wrapped(module, (&code, &solved), &reps),
        false => vec![None; code.len() + 1],
    };
    for register in wraps.iter().flatten() {
        let at = usize::from(*register);
        reps[at] = reps[at].with(Some(Rep::Int32))?;
    }
    if index != module.entry {
        if let Some(Some(entry)) = solved.before.first() {
            for (_, home) in quench_runtime::bytecode::unfold::parameter_homes(function) {
                let at = usize::from(home);
                reps[at] = reps[at]
                    .with(homes::rep_of(&*module.stage(), entry.slots[at]).map_err(|why| format!("parameter {at}: {why}"))?)?;
            }
        }
    }
    Ok((reps, wraps))
}

/// Reserve the storage needed by every reached definition, including a fused return's temporary.
fn plan_definitions(
    module: &Module<'_>,
    solved: &Solved,
    code: &[WideInstruction],
    reps: &mut [Reps],
) -> Result<(), String> {
    let hosts = host_paths(module.program, code);
    for (pc, instruction) in code.iter().enumerate() {
        if solved.before.get(pc).is_none_or(Option::is_none) {
            continue;
        }
        // Emission splits a fused return into a definition followed by a read of its result.
        let (operation, returning) = instruction.split_return();
        let Some(register) = operation.defined_register() else {
            continue;
        };
        if hosts[pc].is_some() {
            continue;
        }
        let mut defined = returning.then_some(solved.returned);
        for_each_instruction_successor(pc, *instruction, |successor| {
            if let Some(Some(after)) = solved.before.get(successor) {
                defined = Some(after.slots[usize::from(register)]);
            }
        });
        if let Some(slot) = defined {
            let at = usize::from(register);
            let op = Op::NAMES[instruction.op() as usize];
            let rep =
                homes::rep_of(&*module.stage(), slot).map_err(|why| format!("pc {pc} {op}: {why}"))?;
            reps[at] = reps[at].with(rep).map_err(|why| format!("pc {pc} {op}: {why}"))?;
        }
    }
    Ok(())
}

/// Each pc's wrapped register (`wraps::wraps`) over the function's `code`, whose operands are int32 where the solve
/// proves them so and their homes keep them so. A function with handlers wraps none: a handler may read any register.
fn wrapped(module: &Module<'_>, (code, solved): (&[WideInstruction], &Solved), reps: &[Reps]) -> Vec<Option<Register>> {
    let leaders = leaders(code);
    let int32 = |pc: usize, operand: Operand| match (operand.register_index(), solved.before.get(pc)) {
        (Some(register), Some(Some(before))) => {
            let slot = before.slots[usize::from(register)];
            homes::int32_slot(slot) && reps[usize::from(register)].at(slot) == Some(Rep::Int32)
        }
        (Some(_), _) => false,
        (None, _) => homes::constant_is_int32(module.program, operand),
    };
    let sums = |pc: usize| {
        let operands = super::wraps::sum(int32_operation(module, code[pc]));
        operands.is_some_and(|operands| operands.iter().all(|&operand| int32(pc, operand)))
    };
    super::wraps::wraps(code, (reps.len(), &leaders), sums)
}

/// `instruction`'s Number operation over int32 operands, where it is one.
fn int32_operation(module: &Module<'_>, instruction: WideInstruction) -> Option<staged::NumberOperation> {
    use quench_runtime::bytecode::ImmediateRole;
    if let Some(staged::Operation::Number(operation)) = staged::Operation::<(), ()>::decode(instruction, module.context) {
        if matches!(operation, staged::NumberOperation::IncDec(_)) {
            return Some(operation);
        }
    }
    if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
        return None;
    }
    let (left, right) = (instruction.operand_b(), instruction.operand_c());
    staged::numeric::int32_binary_operation(instruction.binary_operator(), instruction.result_register(), left, right)
}

/// The signature of reached function `index`: the entry is `main`, which returns the process's status.
pub(super) fn signature(module: &Module<'_>, index: u32) -> Result<Signature, String> {
    let (reps, wraps) = reps(module, index)?;
    if index == module.entry {
        return Ok(Signature {
            params: Vec::new(),
            returns: vec![types::I32],
            homes: Vec::new(),
            returned: None,
            reps,
            passed: Vec::new(),
            wraps,
            this: false,
        });
    }
    let function = module.program.function(index as usize);
    let mut homes = quench_runtime::bytecode::unfold::parameter_homes(function);
    if homes.len() != usize::from(function.params) {
        return Err("a parameter kept in the environment".into());
    }
    homes.sort_unstable();
    let solve = solved(module, index)?;
    let entry = solve.before.first().cloned().flatten();
    let passed_rep = |home: Register| {
        let slot = entry.as_ref().map_or(quench_runtime::staged::abstract_frame::Slot::UNSET, |entry| entry.slots[usize::from(home)]);
        reps[usize::from(home)].at(slot)
    };
    homes.retain(|&(_, home)| passed_rep(home).and_then(homes::machine).is_some());
    let passed: Vec<Rep> = homes.iter().filter_map(|&(_, home)| passed_rep(home)).collect();
    let this = match solve.before.first() {
        // A `this` no word holds is passed to no one: a row that reads it finds no `this` and refuses.
        Some(Some(entry)) => homes::rep_of(&*module.stage(), entry.this).ok().flatten() == Some(Rep::Word),
        _ => false,
    };
    let params = this
        .then_some(types::I64)
        .into_iter()
        .chain(
            passed.iter().filter_map(|&rep| homes::machine(rep)),
        )
        .collect();
    let returned = homes::rep_of(&*module.stage(), solve.returned).map_err(|why| format!("its return: {why}"))?;
    let returns = returned.and_then(homes::machine).into_iter().collect();
    Ok(Signature {
        params,
        returns,
        homes,
        returned,
        reps,
        passed,
        wraps,
        this,
    })
}

/// The first pc of each block: the function's start, every jump's target, and the pc after any instruction
/// that does not only fall into it.
pub(super) fn leaders(code: &[WideInstruction]) -> BitSet {
    let mut leaders = BitSet::new(code.len() + 1);
    leaders.insert(0);
    for (pc, instruction) in code.iter().enumerate() {
        let mut only_next = true;
        for_each_instruction_successor(pc, *instruction, |successor| {
            if successor != pc + 1 {
                only_next = false;
                if successor <= code.len() {
                    leaders.insert(successor);
                }
            }
        });
        if !only_next || !falls_into_next(pc, *instruction) {
            leaders.insert(pc + 1);
        }
    }
    leaders
}

/// What a step's realization needs of the function being defined.
struct Definer<'m, 'b, 'f> {
    module: &'m Module<'m>,
    index: u32,
    builder: &'b mut FunctionBuilder<'f>,
    signature: Signature,
    vars: Vec<Vars>,
    blocks: Vec<Option<ir::Block>>,
    /// The host value each register holds (`host_paths`), by register.
    hosts: Vec<Option<Vec<String>>>,
    /// The host value each instruction defines (`host_paths`), by pc.
    host_defs: Vec<Option<Vec<String>>>,
    /// The function's `this`, where it takes one (`Signature::this`).
    this: Option<ir::Value>,
}

/// The function `index` as a Cranelift function, defined by its rows.
pub(super) fn define(
    module: &Module<'_>,
    context: &mut FunctionBuilderContext,
    index: u32,
) -> Result<ir::Function, String> {
    let (declared, signature) = module.declared[index as usize]
        .clone()
        .ok_or("a function without its declaration")?;
    let name = ir::UserFuncName::user(NATIVE_FUNCTION_NAMESPACE, declared);
    let mut function = ir::Function::with_name_signature(name, module.abi(&signature));
    let mut builder = FunctionBuilder::new(&mut function, context);
    let code: Vec<WideInstruction> = module
        .program
        .function(index as usize)
        .instructions()
        .collect();
    let leaders = leaders(&code);
    let mut blocks = vec![None; code.len() + 1];
    for pc in leaders.iter() {
        blocks[pc] = Some(builder.create_block());
    }
    let vars = signature.reps.iter().map(|&reps| homes::declare(&mut builder, reps)).collect();
    let mut definer = Definer {
        module,
        index,
        builder: &mut builder,
        signature,
        vars,
        blocks,
        hosts: vec![None; usize::from(module.program.function(index as usize).registers)],
        host_defs: host_paths(module.program, &code),
        this: None,
    };
    definer.enter();
    definer.body(&code)?;
    builder.seal_all_blocks();
    builder.finalize(module.frontend);
    Ok(function)
}

impl Definer<'_, '_, '_> {
    /// The entry block: the parameters defined in their homes, then on to pc 0.
    pub(super) fn enter(&mut self) {
        let entry = self.builder.create_block();
        self.builder.append_block_params_for_function_params(entry);
        self.builder.switch_to_block(entry);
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

    /// Every instruction of the function, in order, each block opened at its leader.
    pub(super) fn body(&mut self, code: &[WideInstruction]) -> Result<(), String> {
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
            open = self.instruction(pc, instruction, before).map_err(|why| {
                format!("pc {pc} {}: {why}", Op::NAMES[instruction.op() as usize])
            })?;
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
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<bool, String> {
        let (instruction, returning) = instruction.split_return();
        let falls = self.step(pc, instruction, before)?;
        if returning {
            self.ret(instruction.result_register(), flow::ReturnSource::Written)?;
            return Ok(false);
        }
        Ok(falls)
    }

    /// The instruction at `pc`, with no return of its own, by its row: whether control falls into the next one.
    pub(super) fn step(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<bool, String> {
        if let Some(why) = self.module.misread_dates.get(&(self.index, pc)) {
            return Err(why.clone());
        }
        if let Some(path) = self.host_defs[pc]
            .clone()
            .filter(|path| path != &[HOST_RESULT])
        {
            self.hosts[usize::from(instruction.result_register())] = Some(path);
            return Ok(true);
        }
        if let Some(falls) = self.edge_step(pc, instruction, before)? {
            return Ok(falls);
        }
        if self.static_fold(pc, instruction, before)? {
            return Ok(falls_into_next(pc, instruction));
        }
        let host = self.string_operator(instruction, before)?;
        let (field, store) = match self.field_plans(pc, instruction, before)? {
            Some(Err(_)) => return Ok(falls_into_next(pc, instruction)),
            Some(Ok(plans)) => plans,
            None => (None, None),
        };
        let slot = match self.module.cells {
            Some(cells) if super::statics::Statics::touches(self.module, self.index, instruction) => {
                let address = self.data_address(cells);
                let reps = &self.signature.reps;
                let written = |register: Register| reps[usize::from(register)].at(before.slots[usize::from(register)]);
                self.module.statics.plan(self.module, (self.index, instruction), (address, written))
            }
            _ => None,
        };
        let plans = ClosedPlans {
            slot,
            generic: true,
            call: true,
            number: self.number_plan(pc, instruction),
            host,
            field,
            store,
            this: self.this.is_some(),
            ..ClosedPlans::default()
        };
        let mut homes = Registers {
            program: self.module.program,
            vars: &self.vars,
            reps: &self.signature.reps,
            before,
            refused: None,
            this: self.this,
            wrapped: self.signature.wraps[pc],
        };
        let stepped = closed::step(
            self.builder,
            &mut homes,
            (plans, self.module.facts),
            instruction,
            self.module.context,
        )
        .map_err(|_| "its row leaves a guard the facts do not decide".to_owned())?;
        if let Some(why) = homes.refused {
            return Err(why);
        }
        let Some(stepped) = stepped else {
            // An instruction no row admits whose one definition the build holds whole (a closure of the program)
            // is a Static fold: it emits nothing.
            let held = match instruction.defined_register() {
                Some(register) => self.defines_static(pc, instruction, register)?,
                None => false,
            };
            return match held {
                true => Ok(falls_into_next(pc, instruction)),
                false => Err(format!("no closed row ({:?})", instruction.op().staged())),
            };
        };
        match stepped {
            Stepped::Value => Ok(falls_into_next(pc, instruction)),
            Stepped::Control(flow) => self.flow(pc, instruction, flow, before),
            Stepped::Call(site) => self.call(pc, site, before),
        }
    }
}
