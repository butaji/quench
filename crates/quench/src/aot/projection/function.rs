//! One reached function of the closed program, defined by its rows: its signature from the solve's facts
//! (`signature`), then each reached instruction's staged row over the registers' homes (`closed::step`), the
//! control and calls the rows end in realized as blocks, jumps, returns and direct calls (`define`).
use super::homes::{self, Registers};
use super::module::{Edge, Module};
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_layers::engine::closed::{self, ClosedPlans, Flow, Homes, Rep, Stepped};
use quench_layers::engine::closed_code::frontend::{
    FunctionBuilder, FunctionBuilderContext, Variable,
};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_runtime::bytecode::{
    Op, Operand, Register, WideInstruction, falls_into_next, for_each_instruction_successor,
};
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::{self, Arguments, Callee, DecodeContext, Invocation};

/// A reached function's calling convention, from the solve: its parameters' homes and machine types, and what
/// it returns; with the representation each register keeps over the whole function.
#[derive(Clone)]
pub(super) struct Signature {
    pub(super) params: Vec<ir::Type>,
    pub(super) returns: Vec<ir::Type>,
    /// The home register of each passed parameter, in the order `params` lists them.
    homes: Vec<(u16, Register)>,
    returned: Option<Rep>,
    reps: Vec<Option<Rep>>,
}

/// The solve of reached function `index`.
fn solved<'m>(module: &'m Module<'_>, index: u32) -> Result<&'m Solved, String> {
    module.solved[index as usize]
        .as_ref()
        .ok_or_else(|| format!("function {index} is not reached"))
}

/// Each register's representation over function `index`: the join of what every definition of it leaves in it
/// (its slot where each successor starts) and, for a parameter, what its calls enter it with.
fn reps(module: &Module<'_>, index: u32) -> Result<Vec<Option<Rep>>, String> {
    let function = module.program.function(index as usize);
    let solved = solved(module, index)?;
    let mut reps = vec![None; usize::from(function.registers)];
    let code: Vec<WideInstruction> = function.instructions().collect();
    let hosts = host_paths(module.program, &code);
    for (pc, instruction) in code.iter().enumerate() {
        if solved.before.get(pc).is_none_or(Option::is_none) {
            continue;
        }
        let Some(register) = instruction.defined_register() else {
            continue;
        };
        if hosts[pc].is_some() {
            continue;
        }
        let mut defined = instruction.split_return().1.then_some(solved.returned);
        for_each_instruction_successor(pc, *instruction, |successor| {
            if let Some(Some(after)) = solved.before.get(successor) {
                defined = Some(after.slots[usize::from(register)]);
            }
        });
        if let Some(slot) = defined {
            let at = usize::from(register);
            let op = Op::NAMES[instruction.op() as usize];
            let rep =
                homes::rep_of(module.stage, slot).map_err(|why| format!("pc {pc} {op}: {why}"))?;
            reps[at] = homes::join(reps[at], rep).map_err(|why| format!("pc {pc} {op}: {why}"))?;
        }
    }
    if index != module.entry {
        if let Some(Some(entry)) = solved.before.first() {
            for (_, home) in quench_runtime::bytecode::unfold::parameter_homes(function) {
                let at = usize::from(home);
                reps[at] = homes::join(reps[at], homes::rep_of(module.stage, entry.slots[at])?)?;
            }
        }
    }
    Ok(reps)
}

/// The signature of reached function `index`: the entry is `main`, which returns the process's status.
pub(super) fn signature(module: &Module<'_>, index: u32) -> Result<Signature, String> {
    let reps = reps(module, index)?;
    if index == module.entry {
        return Ok(Signature {
            params: Vec::new(),
            returns: vec![types::I32],
            homes: Vec::new(),
            returned: None,
            reps,
        });
    }
    let function = module.program.function(index as usize);
    let mut homes = quench_runtime::bytecode::unfold::parameter_homes(function);
    if homes.len() != usize::from(function.params) {
        return Err("a parameter kept in the environment".into());
    }
    homes.sort_unstable();
    homes.retain(|&(_, home)| reps[usize::from(home)].and_then(homes::machine).is_some());
    let params = homes
        .iter()
        .filter_map(|&(_, home)| reps[usize::from(home)].and_then(homes::machine))
        .collect();
    let returned = homes::rep_of(module.stage, solved(module, index)?.returned)?;
    let returns = returned.and_then(homes::machine).into_iter().collect();
    Ok(Signature {
        params,
        returns,
        homes,
        returned,
        reps,
    })
}

/// The first pc of each block: the function's start, every jump's target, and the pc after any instruction
/// that does not only fall into it.
fn leaders(code: &[WideInstruction]) -> Vec<bool> {
    let mut leaders = vec![false; code.len() + 1];
    leaders[0] = true;
    for (pc, instruction) in code.iter().enumerate() {
        let mut only_next = true;
        for_each_instruction_successor(pc, *instruction, |successor| {
            if successor != pc + 1 {
                only_next = false;
                if let Some(leader) = leaders.get_mut(successor) {
                    *leader = true;
                }
            }
        });
        if !only_next || !falls_into_next(pc, *instruction) {
            leaders[pc + 1] = true;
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
    vars: Vec<Option<(Variable, Rep)>>,
    blocks: Vec<Option<ir::Block>>,
    /// The host value each register holds (`host_paths`), by register.
    hosts: Vec<Option<Vec<String>>>,
    /// The host value each instruction defines (`host_paths`), by pc.
    host_defs: Vec<Option<Vec<String>>>,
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
    let blocks = leaders
        .iter()
        .map(|&leader| leader.then(|| builder.create_block()))
        .collect();
    let vars = signature
        .reps
        .iter()
        .map(|rep| {
            let rep = (*rep)?;
            homes::machine(rep).map(|ty| (builder.declare_var(ty), rep))
        })
        .collect();
    let mut definer = Definer {
        module,
        index,
        builder: &mut builder,
        signature,
        vars,
        blocks,
        hosts: vec![None; usize::from(module.program.function(index as usize).registers)],
        host_defs: host_paths(module.program, &code),
    };
    definer.enter();
    definer.body(&code)?;
    builder.seal_all_blocks();
    builder.finalize(module.frontend);
    Ok(function)
}

impl Definer<'_, '_, '_> {
    /// The entry block: the parameters defined in their homes, then on to pc 0.
    fn enter(&mut self) {
        let entry = self.builder.create_block();
        self.builder.append_block_params_for_function_params(entry);
        self.builder.switch_to_block(entry);
        let params = self.builder.block_params(entry).to_vec();
        for (&(_, home), value) in self.signature.homes.iter().zip(params) {
            if let Some((variable, _)) = self.vars[usize::from(home)] {
                self.builder.def_var(variable, value);
            }
        }
        if let Some(first) = self.blocks[0] {
            code::jump(self.builder, first, &[]);
        }
    }

    /// Every instruction of the function, in order, each block opened at its leader.
    fn body(&mut self, code: &[WideInstruction]) -> Result<(), String> {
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
    fn instruction(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<bool, String> {
        let (instruction, returning) = instruction.split_return();
        let falls = self.step(pc, instruction, before)?;
        if returning {
            self.ret(instruction.result_register(), before)?;
            return Ok(false);
        }
        Ok(falls)
    }

    /// The instruction at `pc`, with no return of its own, by its row: whether control falls into the next one.
    fn step(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<bool, String> {
        if let Some(path) = self.host_defs[pc]
            .clone()
            .filter(|path| path != &[HOST_RESULT])
        {
            self.hosts[usize::from(instruction.result_register())] = Some(path);
            return Ok(true);
        }
        if self.static_fold(instruction) {
            return Ok(falls_into_next(pc, instruction));
        }
        let plans = ClosedPlans {
            generic: true,
            call: true,
            number: self.number_plan(instruction),
            ..ClosedPlans::default()
        };
        let mut homes = Registers {
            program: self.module.program,
            vars: &self.vars,
            reps: &self.signature.reps,
            before,
            refused: None,
        };
        let stepped = closed::step(
            self.builder,
            &mut homes,
            plans,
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
            let held = instruction.defined_register().is_some_and(|register| {
                self.signature.reps[usize::from(register)] == Some(Rep::Static)
            });
            return match held {
                true => Ok(falls_into_next(pc, instruction)),
                false => Err(format!("no closed row ({:?})", instruction.op().staged())),
            };
        };
        match stepped {
            Stepped::Value => Ok(falls_into_next(pc, instruction)),
            Stepped::Control(flow) => self.flow(pc, instruction, flow, before),
            Stepped::Call(site) => self.call(site, before),
        }
    }

    /// The Number operation a `Binary` is on its operands' facts: its int32 row where both operands and its result
    /// are int32s (the solve proved it, so the row's overflow and `-0` guards fold on the same facts), else the
    /// binary64 row its decode names.
    fn number_plan(
        &self,
        instruction: WideInstruction,
    ) -> Option<quench_runtime::staged::NumberOperation> {
        use quench_runtime::bytecode::ImmediateRole;
        use quench_runtime::staged::numeric::{binary_operation, int32_binary_operation};
        if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
            return None;
        }
        let (left, right) = (instruction.operand_b(), instruction.operand_c());
        let int32 = |operand: Operand| match operand.register_index() {
            Some(register) => {
                self.signature.reps.get(usize::from(register)) == Some(&Some(Rep::Int32))
            }
            None => homes::constant_is_int32(self.module.program, operand),
        };
        let destination = instruction.result_register();
        let result = instruction.defined_register().is_none_or(|register| {
            self.signature.reps.get(usize::from(register)) == Some(&Some(Rep::Int32))
        });
        let operator = instruction.binary_operator();
        match int32(left) && int32(right) && result {
            true => int32_binary_operation(operator, destination, left, right),
            false => binary_operation(operator, destination, left, right),
        }
    }

    /// Whether `instruction` is a Static fold: it only moves a value the build holds whole (a closure of the program,
    /// a constant) into a register or an environment slot, so it emits nothing. Every read of such a slot reads the
    /// value whole too (its fact is the join of its stores), so no store needs to happen.
    fn static_fold(&self, instruction: WideInstruction) -> bool {
        use quench_runtime::bytecode::Decoder;
        let held = |register: Register| {
            self.signature.reps.get(usize::from(register)) == Some(&Some(Rep::Static))
        };
        match instruction.op().staged() {
            Some(
                Decoder::Call
                | Decoder::Property
                | Decoder::Element
                | Decoder::Generic
                | Decoder::Flow,
            )
            | None => false,
            Some(Decoder::Names | Decoder::Local) if instruction.defined_register().is_none() => {
                held(instruction.register_a())
            }
            Some(_) => instruction.defined_register().is_some_and(held),
        }
    }

    /// The control a row ends in, realized.
    fn flow(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        flow: Flow,
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<bool, String> {
        let target = || instruction.jump_target() as usize;
        match flow {
            Flow::Jump => {
                let block = self.block(target())?;
                code::jump(self.builder, block, &[]);
            }
            Flow::Branch(condition) => {
                let (taken, on) = (self.block(target())?, self.block(pc + 1)?);
                closed::branch(self.builder, condition, taken, on);
            }
            Flow::Return(register) => self.ret(register, before)?,
            Flow::Raise(_) => return Err("a throw".into()),
            Flow::Table(..) => return Err("a branch table".into()),
        }
        Ok(false)
    }

    fn block(&self, pc: usize) -> Result<ir::Block, String> {
        self.blocks
            .get(pc)
            .copied()
            .flatten()
            .ok_or_else(|| format!("no block at pc {pc}"))
    }

    /// Returns `register` as the signature returns it; the entry returns status 0.
    fn ret(
        &mut self,
        register: Register,
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<(), String> {
        if self.index == self.module.entry {
            let status = code::constant(self.builder, types::I32, 0);
            code::ret(self.builder, &[status]);
            return Ok(());
        }
        let Some(rep) = self
            .signature
            .returned
            .filter(|rep| homes::machine(*rep).is_some())
        else {
            code::ret(self.builder, &[]);
            return Ok(());
        };
        let value = self.operand(Operand::register(register), rep, before)?;
        code::ret(self.builder, &[value]);
        Ok(())
    }

    /// `operand`'s word in representation `rep`: an int32 widens to a binary64, a binary64 the facts prove an int32
    /// narrows.
    fn operand(
        &mut self,
        operand: Operand,
        rep: Rep,
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<ir::Value, String> {
        let mut homes = Registers {
            program: self.module.program,
            vars: &self.vars,
            reps: &self.signature.reps,
            before,
            refused: None,
        };
        let (value, held) = homes
            .read(self.builder, operand)
            .ok_or("an operand no word holds")?;
        match (held, rep) {
            (held, rep) if held == rep => Ok(value),
            (Rep::Int32, Rep::Float64) => Ok(code::widen(self.builder, value)),
            // `rep` is the solve's fact of what this operand passes (a return's or a parameter's join covers it):
            // a binary64 home that also holds Numbers elsewhere holds an int32 here.
            (Rep::Float64, Rep::Int32) => Ok(code::narrow(self.builder, value)),
            (held, rep) => Err(format!("a {held:?} passed as a {rep:?}")),
        }
    }

    /// The call a row decoded, realized: a host edge the build knows (`console.log`), or a direct call of the
    /// one closed function its callee's facts name. Whether control falls into the next instruction.
    fn call(
        &mut self,
        site: Invocation,
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<bool, String> {
        let Arguments::Window { first, count } = site.arguments else {
            return Err("a call with a list of arguments".into());
        };
        let arguments: Vec<Register> = (0..count).map(|at| first + at).collect();
        if let Callee::Register(register) = site.callee {
            if let Some(path) = self.hosts[usize::from(register)].clone() {
                return self.host_call(&path, &arguments, before);
            }
        }
        let callee = match site.callee {
            Callee::Known(function) => u32::from(function),
            Callee::Register(register) => {
                homes::closure(self.module.stage, before.slots[usize::from(register)])
                    .ok_or("a callee the facts name no one function of")?
            }
            Callee::Method { .. } => {
                return Err("a method call the facts name no function of".into());
            }
        };
        let (declared, signature) = self.module.declared[callee as usize]
            .clone()
            .ok_or("a callee the solve does not reach")?;
        let mut passed = Vec::new();
        for (&(parameter, home), &ty) in signature.homes.iter().zip(&signature.params) {
            let argument = arguments
                .get(usize::from(parameter))
                .ok_or("a parameter its call does not pass")?;
            let rep = signature.reps[usize::from(home)].ok_or("a parameter with no home")?;
            let value = self.operand(Operand::register(*argument), rep, before)?;
            debug_assert_eq!(self.builder.func.dfg.value_type(value), ty);
            passed.push(value);
        }
        let abi = self.module.abi(&signature);
        let reference = self.import(declared, abi);
        let results = code::call(self.builder, reference, &passed);
        if let (Some(&value), Some(rep)) = (results.first(), signature.returned) {
            let mut homes = Registers {
                program: self.module.program,
                vars: &self.vars,
                reps: &self.signature.reps,
                before,
                refused: None,
            };
            homes.write(self.builder, site.result, value, rep);
            if let Some(why) = homes.refused {
                return Err(why);
            }
        }
        if site.returns {
            self.ret(site.result, before)?;
            return Ok(false);
        }
        Ok(true)
    }

    /// The function reference of declaration `declared` with signature `abi`, in the function being defined.
    fn import(&mut self, declared: u32, abi: ir::Signature) -> ir::FuncRef {
        let signature = self.builder.import_signature(abi);
        let name = self
            .builder
            .func
            .declare_imported_user_function(ir::UserExternalName::new(
                NATIVE_FUNCTION_NAMESPACE,
                declared,
            ));
        self.builder.import_function(ir::ExtFuncData {
            name: ir::ExternalName::user(name),
            signature,
            colocated: true,
            patchable: false,
        })
    }

    /// A call of a host function the build holds whole: `console.log` of Numbers, one line.
    fn host_call(
        &mut self,
        path: &[String],
        arguments: &[Register],
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<bool, String> {
        if path != ["console", "log"] {
            return Err(format!("host function {}", path.join(".")));
        }
        for (at, &argument) in arguments.iter().enumerate() {
            if at > 0 {
                self.edge(Edge::LineSpace, &[]);
            }
            let rep = self.vars[usize::from(argument)].map(|(_, rep)| rep);
            match rep {
                Some(Rep::Int32) => {
                    let value = self.operand(Operand::register(argument), Rep::Int32, before)?;
                    let wide = code::sign_extended(self.builder, value);
                    self.edge(Edge::LineInteger, &[wide]);
                }
                Some(Rep::Float64) => {
                    let value = self.operand(Operand::register(argument), Rep::Float64, before)?;
                    self.edge(Edge::LineNumber, &[value]);
                }
                other => return Err(format!("console.log of a {other:?}")),
            }
        }
        self.edge(Edge::LineEnd, &[]);
        Ok(true)
    }

    /// Calls the support object's `edge` with `arguments`.
    fn edge(&mut self, edge: Edge, arguments: &[ir::Value]) {
        let abi = self.module.edge_abi(edge);
        let reference = self.import(edge.index(), abi);
        code::call(self.builder, reference, arguments);
    }
}

/// The host value a register holds at each instruction that defines one, as the path of names it is read by from
/// the host realm (`console`, `console.log`): the build holds it whole, it emits nothing, and a call of it is the
/// support object's edge. `None` where the instruction defines no host value.
pub(super) fn host_paths(
    program: &quench_runtime::ResidualProgram,
    code: &[WideInstruction],
) -> Vec<Option<Vec<String>>> {
    let mut held: Vec<Option<Vec<String>>> = Vec::new();
    let mut at_pc = vec![None; code.len()];
    for (pc, &instruction) in code.iter().enumerate() {
        let Some(register) = instruction.defined_register() else {
            continue;
        };
        let register = usize::from(register);
        if held.len() <= register {
            held.resize(register + 1, None);
        }
        let name = |atom: u32| {
            program
                .atoms
                .get(atom as usize)
                .map(|name| name.to_string())
        };
        let path = if quench_runtime::staged::meaning::loads_name(instruction) {
            name(instruction.atom_index())
                .filter(|name| HOST_ROOTS.contains(&name.as_str()))
                .map(|name| vec![name])
        } else if instruction.op().immediate_role()
            == quench_runtime::bytecode::ImmediateRole::FieldLookup
        {
            match instruction.field_lookup() {
                Some(quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. }) => held
                    .get(usize::from(base.0))
                    .cloned()
                    .flatten()
                    .and_then(|mut path| {
                        path.push(name(atom)?);
                        Some(path)
                    }),
                _ => None,
            }
        } else if let Some(site) = staged::Invocation::of(instruction, DecodeContext::of(program)) {
            // A call of a host function defines what the edge returns: `undefined`, which no later step reads.
            match site.callee {
                Callee::Register(callee)
                    if held.get(usize::from(callee)).cloned().flatten().is_some() =>
                {
                    Some(vec![HOST_RESULT.to_owned()])
                }
                _ => None,
            }
        } else {
            None
        };
        held[register] = path.clone();
        at_pc[pc] = path;
    }
    at_pc
}

/// The path of what a host call defines: `undefined`, held whole.
const HOST_RESULT: &str = "(host result)";

/// The host realm's names the build holds whole.
const HOST_ROOTS: [&str; 1] = ["console"];
