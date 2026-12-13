//! One reached function of the closed program, defined by its rows: its signature from the solve's facts
//! (`signature`), then each reached instruction's staged row over the registers' homes (`closed::step`), the
//! control and calls the rows end in realized as blocks, jumps, returns and direct calls (`define`).
use super::homes::{self, Registers, Reps, Vars};
use super::module::{Edge, Module};
use quench_layers::engine::closed::{self, ClosedPlans, FieldAt, Flow, Homes, Rep, StoreAt, Stepped};
use quench_layers::engine::closed_code::frontend::{
    FunctionBuilder, FunctionBuilderContext,
};
use quench_layers::engine::closed_code::{self as code, ir, ir::types};
use quench_layers::engine::{NATIVE_DATA_NAMESPACE, NATIVE_FUNCTION_NAMESPACE};
use quench_runtime::bytecode::{
    Op, Operand, Register, WideInstruction, falls_into_next, for_each_instruction_successor,
};
use quench_runtime::staged::abstract_flow::Solved;
use quench_runtime::staged::abstract_frame::AbstractFrame;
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
                homes::rep_of(&*module.stage(), slot).map_err(|why| format!("pc {pc} {op}: {why}"))?;
            reps[at] = reps[at].with(rep).map_err(|why| format!("pc {pc} {op}: {why}"))?;
        }
    }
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
    let blocks = leaders
        .iter()
        .map(|&leader| leader.then(|| builder.create_block()))
        .collect();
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
    fn enter(&mut self) {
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

    /// The instruction at `pc` where it reads the host or the image's data, realized by the support object's edges
    /// (`Edge`): a string constant's string value, `argv.length`, `argv[key]`, and a host object's own host objects,
    /// which the build holds. `None` for any other instruction, which its row realizes.
    fn edge_step(
        &mut self,
        pc: usize,
        instruction: WideInstruction,
        before: &AbstractFrame,
    ) -> Result<Option<bool>, String> {
        use quench_runtime::bytecode::{Decoder, FieldLookup, ImmediateRole};
        use quench_runtime::staged::abstract_host::HostObject;
        let Some(destination) = instruction.defined_register() else {
            return Ok(None);
        };
        let words = self.signature.reps[usize::from(destination)].keeps(Rep::Word);
        let falls = falls_into_next(pc, instruction);
        if words
            && instruction.op().immediate_role() == ImmediateRole::ConstantIndex
        {
            let Some(data) = self.module.string_data(instruction.constant_index()) else {
                return Ok(None);
            };
            let value = self.data_address(data);
            self.write(destination, value, Rep::Word, before)?;
            return Ok(Some(falls));
        }
        let base_of = |register: Register| {
            homes::host(&*self.module.stage(), before.slots[usize::from(register)])
        };
        let (host, read) = if instruction.op().immediate_role() == ImmediateRole::FieldLookup {
            match instruction.field_lookup() {
                Some(FieldLookup::Atom { atom, base, .. }) if base.register_index().is_some() => {
                    let host = base.register_index().and_then(base_of);
                    let name = self
                        .module
                        .program
                        .atoms
                        .get(atom as usize)
                        .map(|name| name.to_string());
                    (host, name)
                }
                _ => (None, None),
            }
        } else if instruction.op().staged() == Some(Decoder::Element) {
            let host = instruction.operand_b().register_index().and_then(base_of);
            (host, None)
        } else {
            (None, None)
        };
        let Some(host) = host else {
            return Ok(None);
        };
        // What the read defines, as the solve holds it where the next instruction starts.
        let defined = solved(self.module, self.index)?
            .before
            .get(pc + 1)
            .cloned()
            .flatten()
            .map(|after| after.slots[usize::from(destination)]);
        let rep = match defined {
            Some(slot) => homes::rep_of(&*self.module.stage(), slot)?,
            None => None,
        };
        match (host, read.as_deref(), rep) {
            (_, _, Some(Rep::Static)) => Ok(Some(falls)),
            (HostObject::Arguments, Some("length"), Some(_)) => {
                let count = self.edge(Edge::ArgumentCount, &[])[0];
                self.write(destination, count, Rep::Int32, before)?;
                Ok(Some(falls))
            }
            (HostObject::Arguments, None, Some(Rep::Word)) => {
                let key = self.operand(instruction.operand_c(), Rep::Float64, before)?;
                let string = self.edge(Edge::ArgumentString, &[key])[0];
                self.write(destination, string, Rep::Word, before)?;
                Ok(Some(falls))
            }
            (host, read, rep) => Err(format!("a read of host {host:?} ({read:?}) into a {rep:?}")),
        }
    }

    /// The places a named read or store of the program's records takes (`objects::Layouts`): `Some(Err(true))` where
    /// the access folds (a read of a value the build holds whole, a store of one), `None` where the instruction is
    /// no such access.
    #[allow(clippy::type_complexity)]
    fn field_plans(
        &self,
        pc: usize,
        instruction: WideInstruction,
        before: &AbstractFrame,
    ) -> Result<Option<Result<(Option<FieldAt>, Option<StoreAt>), bool>>, String> {
        use super::objects::{Access, access, base_slot};
        let Some(access) = access(instruction, self.module.context) else {
            return Ok(None);
        };
        let (base, atom) = match access {
            Access::Read { base, atom, .. } | Access::Store { base, atom, .. } => (base, atom),
        };
        let base = base_slot(before, base);
        if homes::host(&*self.module.stage(), base).is_some() {
            return Ok(None);
        }
        match access {
            Access::Read { destination, .. } if self.defines_static(pc, instruction, destination)? => {
                return Ok(Some(Err(true)));
            }
            Access::Store { value, .. }
                if homes::rep_of(&*self.module.stage(), before.slots[usize::from(value)])? == Some(Rep::Static)
                    && self.module.layouts.place(&*self.module.stage().sites(base.value), atom).ok().flatten().is_none() =>
            {
                return Ok(Some(Ok((None, Some(StoreAt::Folded)))));
            }
            _ => {}
        }
        let name = || self.module.program.atoms.get(atom as usize).unwrap_or("?").to_owned();
        // A read or store through `null` or `undefined` raises a TypeError, which no sealed place realizes: the
        // solve must prove the base a record.
        let records = quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Object)
            .join(quench_runtime::typed_ir::Type::language(quench_runtime::ValueType::Function));
        if !base.ty.is_subtype(records) {
            return Err(format!("a field access of a value that may be no record (`{}`)", name()));
        }
        let place = self
            .module
            .layouts
            .place(&*self.module.stage().sites(base.value), atom)
            .map_err(|why| format!("{why} (`{}`)", name()))?
            .ok_or_else(|| format!("a field that keeps no word read as one (`{}`)", name()))?;
        Ok(Some(Ok(match access {
            Access::Read { .. } => (Some(FieldAt::Sealed(place)), None),
            Access::Store { .. } => (None, Some(StoreAt::Sealed(place))),
        })))
    }

    /// The value a string operator's row takes from its frame (`ClosedPlans::host`), which the support object
    /// computes at the edge: `+string`'s Number, and a concatenation's string value, built of its operands' texts.
    /// `None` where no operand is a string.
    fn string_operator(
        &mut self,
        instruction: WideInstruction,
        before: &AbstractFrame,
    ) -> Result<Option<(ir::Value, Rep)>, String> {
        use quench_runtime::bytecode::ImmediateRole;
        use quench_runtime::vm::operations::{binary_operator, unary_operator};
        let role = instruction.op().immediate_role();
        let stringy = |definer: &Self, operand: Operand| match operand.register_index() {
            Some(register) => {
                definer.signature.reps[usize::from(register)].at(before.slots[usize::from(register)]) == Some(Rep::Word)
            }
            None => constant_of(operand).is_some_and(|index| {
                matches!(
                    definer.module.program.constants.get(index),
                    Some(quench_runtime::bytecode::Constant::String(_))
                )
            }),
        };
        if role == ImmediateRole::UnaryOperator
            && instruction.unary_operator() == unary_operator::UnaryPlus
            && stringy(self, instruction.operand_b())
        {
            let string = self.string_operand(instruction.operand_b(), before)?;
            let number = self.edge(Edge::StringNumber, &[string])[0];
            return Ok(Some((number, Rep::Float64)));
        }
        let concatenates = role == ImmediateRole::BinaryOperator
            && instruction.binary_operator() == binary_operator::Addition
            && (stringy(self, instruction.operand_b()) || stringy(self, instruction.operand_c()));
        if !concatenates {
            return Ok(None);
        }
        self.edge(Edge::TextBegin, &[]);
        for operand in [instruction.operand_b(), instruction.operand_c()] {
            match stringy(self, operand) {
                true => {
                    let string = self.string_operand(operand, before)?;
                    self.edge(Edge::TextString, &[string]);
                }
                false => {
                    let number = self.operand(operand, Rep::Float64, before)?;
                    self.edge(Edge::TextNumber, &[number]);
                }
            }
        }
        let string = self.edge(Edge::TextValue, &[])[0];
        Ok(Some((string, Rep::Word)))
    }

    /// A string operand's string value word: its register's, or a string constant's data.
    fn string_operand(
        &mut self,
        operand: Operand,
        before: &AbstractFrame,
    ) -> Result<ir::Value, String> {
        if let Some(index) = constant_of(operand) {
            let data = self
                .module
                .string_data(index)
                .ok_or("a constant operand that is no string")?;
            return Ok(self.data_address(data));
        }
        self.operand(operand, Rep::Word, before)
    }

    /// The address of the image's data `data`.
    fn data_address(&mut self, data: u32) -> ir::Value {
        let name = self
            .builder
            .func
            .declare_imported_user_function(ir::UserExternalName::new(NATIVE_DATA_NAMESPACE, data));
        let symbol = self
            .builder
            .func
            .create_global_value(ir::GlobalValueData::Symbol {
                name: ir::ExternalName::user(name),
                offset: ir::Imm64::new(0),
                colocated: true,
                tls: false,
            });
        code::data_address(self.builder, types::I64, symbol)
    }

    /// Writes `value` of representation `rep` to `register`'s home.
    fn write(
        &mut self,
        register: Register,
        value: ir::Value,
        rep: Rep,
        before: &AbstractFrame,
    ) -> Result<(), String> {
        let mut homes = Registers {
            program: self.module.program,
            vars: &self.vars,
            reps: &self.signature.reps,
            before,
            refused: None,
            this: self.this,
            wrapped: None,
        };
        homes.write(self.builder, register, value, rep);
        homes.refused.map_or(Ok(()), Err)
    }

    /// The Number operation a `Binary` is on its operands' facts: its int32 row where both operands and its result
    /// are int32s (the solve proved it, so the row's overflow and `-0` guards fold on the same facts), else the
    /// binary64 row its decode names.
    fn number_plan(
        &self,
        pc: usize,
        instruction: WideInstruction,
    ) -> Option<quench_runtime::staged::NumberOperation> {
        use quench_runtime::bytecode::ImmediateRole;
        use quench_runtime::staged::numeric::{binary_operation, int32_binary_operation};
        use quench_runtime::staged::{NumberOperation, Operation, numeric::Overflow};
        // A wrapping int32 sum (`wraps`) keeps the low 32 bits its one ToInt32 reader reads.
        if self.signature.wraps[pc + 1].is_some() {
            return match int32_operation(self.module, instruction) {
                Some(NumberOperation::Arithmetic(mut sum)) => {
                    sum.overflow = Overflow::Wrap;
                    Some(NumberOperation::Arithmetic(sum))
                }
                Some(NumberOperation::IncDec(mut step)) => {
                    step.overflow = Overflow::Wrap;
                    Some(NumberOperation::IncDec(step))
                }
                other => other,
            };
        }
        let int32_home = |register: Register| {
            self.signature.reps.get(usize::from(register)).and_then(Reps::one) == Some(Rep::Int32)
        };
        if let Some(Operation::Number(NumberOperation::IncDec(mut step))) =
            Operation::<(), ()>::decode(instruction, self.module.context)
        {
            // A step whose result the solve keeps in no int32 home may leave int32: it goes on as the binary64 one.
            if !int32_home(step.destination) {
                step.overflow = Overflow::Widen;
            }
            return Some(NumberOperation::IncDec(step));
        }
        if instruction.op().immediate_role() != ImmediateRole::BinaryOperator {
            return None;
        }
        let (left, right) = (instruction.operand_b(), instruction.operand_c());
        let int32 = |operand: Operand| match operand.register_index() {
            Some(register) => {
                self.signature.reps.get(usize::from(register)).and_then(Reps::one) == Some(Rep::Int32)
            }
            None => homes::constant_is_int32(self.module.program, operand),
        };
        let destination = instruction.result_register();
        let result = instruction.defined_register().is_none_or(|register| {
            self.signature.reps.get(usize::from(register)).and_then(Reps::one) == Some(Rep::Int32)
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
    fn static_fold(
        &self,
        pc: usize,
        instruction: WideInstruction,
        before: &AbstractFrame,
    ) -> Result<bool, String> {
        use quench_runtime::bytecode::Decoder;
        Ok(match instruction.op().staged() {
            Some(
                Decoder::Call
                | Decoder::Property
                | Decoder::Element
                | Decoder::Generic
                | Decoder::Flow,
            )
            | None => false,
            Some(Decoder::Names | Decoder::Local) if instruction.defined_register().is_none() => {
                let stored = before.slots[usize::from(instruction.register_a())];
                homes::rep_of(&*self.module.stage(), stored)? == Some(Rep::Static)
            }
            Some(_) => match instruction.defined_register() {
                Some(register) => self.defines_static(pc, instruction, register)?,
                None => false,
            },
        })
    }

    /// Whether `instruction` at `pc` defines `register` with a value the build holds whole, as the solve holds it
    /// where each successor starts.
    fn defines_static(&self, pc: usize, instruction: WideInstruction, register: Register) -> Result<bool, String> {
        let solved = solved(self.module, self.index)?;
        let mut defined = None;
        for_each_instruction_successor(pc, instruction, |successor| {
            if let Some(Some(after)) = solved.before.get(successor) {
                defined = Some(after.slots[usize::from(register)]);
            }
        });
        Ok(match defined {
            Some(slot) => homes::rep_of(&*self.module.stage(), slot)? == Some(Rep::Static),
            None => false,
        })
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
            this: self.this,
            wrapped: None,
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
        pc: usize,
        site: Invocation,
        before: &quench_runtime::staged::abstract_frame::AbstractFrame,
    ) -> Result<bool, String> {
        use quench_runtime::staged::Receiver;
        let Arguments::Window { first, count } = site.arguments else {
            return Err("a call with a list of arguments".into());
        };
        let arguments: Vec<Register> = (0..count).map(|at| first + at).collect();
        if let Callee::Register(register) = site.callee {
            if let Some(path) = self.hosts[usize::from(register)].clone() {
                return self.host_call(&path, &arguments, before);
            }
        }
        if let Some(falls) = self.realm_construction(site, before)? {
            return Ok(falls);
        }
        let callee = match site.callee {
            Callee::Known(function) => u32::from(function),
            Callee::Register(register) => {
                homes::closure(&*self.module.stage(), before.slots[usize::from(register)])
                    .ok_or("a callee the facts name no one function of")?
            }
            Callee::Method { .. } => *self
                .module
                .methods
                .get(&(self.index, pc))
                .ok_or("a method call the facts name no one function of")?,
        };
        let (declared, signature) = self.module.declared[callee as usize]
            .clone()
            .ok_or("a callee the solve does not reach")?;
        let constructed = match site.receiver {
            Receiver::Allocated => Some(self.allocate(pc, site.result)?),
            _ => None,
        };
        let mut passed = Vec::new();
        if signature.this {
            let this = match (site.receiver, constructed) {
                (_, Some(record)) => record,
                (Receiver::Register(register), _) => {
                    self.operand(Operand::register(register), Rep::Word, before)?
                }
                (Receiver::This { path: None }, _) => self.this.ok_or("a `this` the caller takes none of")?,
                _ => code::constant(self.builder, types::I64, code::UNDEFINED_WORD as i64),
            };
            passed.push(this);
        }
        let params = &signature.params[usize::from(signature.this)..];
        for ((&(parameter, _), &rep), &ty) in signature.homes.iter().zip(&signature.passed).zip(params) {
            let argument = arguments
                .get(usize::from(parameter))
                .ok_or("a parameter its call does not pass")?;
            let value = self.operand(Operand::register(*argument), rep, before)?;
            debug_assert_eq!(self.builder.func.dfg.value_type(value), ty);
            passed.push(value);
        }
        let abi = self.module.abi(&signature);
        let reference = self.import(declared, abi);
        let results = code::call(self.builder, reference, &passed);
        let result = match constructed {
            Some(record) => Some((record, Rep::Word)),
            None => results.first().copied().zip(signature.returned),
        };
        if let Some((value, rep)) = result {
            let mut homes = Registers {
                program: self.module.program,
                vars: &self.vars,
                reps: &self.signature.reps,
                before,
                refused: None,
                this: self.this,
                wrapped: None,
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

    /// A construction of a realm constructor the build holds whole: `new Date()`, the time value the clock edge reads
    /// (`dates`). `None` where the call is no such construction.
    fn realm_construction(&mut self, site: Invocation, before: &AbstractFrame) -> Result<Option<bool>, String> {
        use quench_runtime::staged::Receiver;
        use quench_runtime::vm::native_rows::Made;
        let (Receiver::Allocated, Callee::Register(callee)) = (site.receiver, site.callee) else {
            return Ok(None);
        };
        if self.module.stage().made(before.slots[usize::from(callee)]) != Some(Made::Time) {
            return Ok(None);
        }
        if !matches!(site.arguments, Arguments::Window { count: 0, .. }) {
            return Err("a Date of arguments".into());
        }
        let time = self.edge(Edge::TimeValue, &[])[0];
        self.write(site.result, time, Rep::Float64, before)?;
        if site.returns {
            self.ret(site.result, before)?;
            return Ok(Some(false));
        }
        Ok(Some(true))
    }

    /// A record of the construction at `pc`, from the arena: as many words as its site's records keep fields
    /// (`objects::Layouts`), its site the one the solve gives the result the construction defines.
    fn allocate(&mut self, pc: usize, result: Register) -> Result<ir::Value, String> {
        let after = self.module.solved[self.index as usize]
            .as_ref()
            .and_then(|solve| solve.before.get(pc + 1).cloned().flatten())
            .ok_or("a construction whose result no instruction reads")?;
        let sites = self.module.stage().sites(after.slots[usize::from(result)].value).to_vec();
        let bytes = sites.iter().map(|&site| self.module.layouts.bytes(site)).max().ok_or("a construction of no site")?;
        let bytes = code::constant(self.builder, types::I64, bytes as i64);
        Ok(self.edge(Edge::Allocate, &[bytes])[0])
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
            let rep = self.signature.reps[usize::from(argument)].at(before.slots[usize::from(argument)]);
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
                Some(Rep::Word) => {
                    let value = self.operand(Operand::register(argument), Rep::Word, before)?;
                    self.edge(Edge::LineString, &[value]);
                }
                other => return Err(format!("console.log of a {other:?}")),
            }
        }
        self.edge(Edge::LineEnd, &[]);
        Ok(true)
    }

    /// Calls the support object's `edge` with `arguments`: its results.
    fn edge(&mut self, edge: Edge, arguments: &[ir::Value]) -> Vec<ir::Value> {
        let abi = self.module.edge_abi(edge);
        let reference = self.import(edge.index(), abi);
        code::call(self.builder, reference, arguments)
    }
}

/// The program constant an operand names, where it names one.
fn constant_of(operand: Operand) -> Option<usize> {
    (operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant))
        .then(|| usize::from(operand.payload()))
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
