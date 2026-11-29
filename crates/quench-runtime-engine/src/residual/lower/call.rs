//! Direct calls, closed-set dispatch, constructions and returns. A construction bumps the arena,
//! writes the kind word, copies method handles and calls the constructor with the handle.

use cranelift_codegen::ir::{self, InstBuilder, Value, condcodes::IntCC, types};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::Module;
use quench_runtime::bytecode::{Op, WideInstruction};
use quench_runtime::staged::{Arguments, DecodeContext, Invocation, Receiver};

use super::super::plan::{ConstructSite, KIND_WORD, WORD_BYTES};
use super::Body;
use super::memory::{object_address, store_i32};

impl Body<'_> {
    /// A call, name call or construction.
    pub(super) fn invocation<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, pc: u32, ins: WideInstruction, registers: &[Variable], this: Value) -> Result<(), String> {
        if ins.op() == Op::Construct {
            return self.construct(module, builder, pc, ins, registers);
        }
        let invocation = Invocation::of(ins, DecodeContext::of(self.program)).ok_or_else(|| format!("function {} pc {pc}: an undecodable call", self.id))?;
        let function = &self.plan.functions[self.id as usize];
        if let Some(host) = function.host(pc) {
            return self.host(module, builder, host, invocation, registers);
        }
        let site = function.call(pc).ok_or_else(|| format!("function {} pc {pc}: no call site", self.id))?;
        if let Some(target) = site.target {
            if let Some(result) = self.inline_leaf(module, builder, target, invocation, registers, this)? {
                self.define(builder, registers, ins.result_register(), result);
                return Ok(());
            }
            if let Some(result) = self.inline_cfg(module, builder, target, invocation, registers, this)? {
                self.define(builder, registers, ins.result_register(), result);
                return Ok(());
            }
            let result = self.call_target(module, builder, target, invocation, registers, this);
            self.define(builder, registers, ins.result_register(), result);
            return Ok(());
        }
        let result = self.closed_call(module, builder, site.set.clone(), invocation, registers, this)?;
        self.define(builder, registers, ins.result_register(), result);
        Ok(())
    }

    fn host<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, host: super::super::plan::HostSite, invocation: Invocation, registers: &[Variable]) -> Result<(), String> {
        let value = self.argument(builder, invocation, 0, registers);
        if host.string {
            self.print_string(module, builder, value);
        } else {
            self.print_i32(module, builder, value);
        }
        Ok(())
    }

    /// Inlines a tiny leaf body into the caller; `None` falls back to a real call.
    fn inline_leaf<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, target: u32, invocation: Invocation, registers: &[Variable], this: Value) -> Result<Option<Value>, String> {
        let Some((code, registers_count, params, locals)) = self.inlinable(target) else { return Ok(None) };
        let variables: Vec<Variable> = (0..usize::from(registers_count + locals)).map(|_| builder.declare_var(types::I32)).collect();
        let receiver = self.receiver(builder, invocation, registers, this);
        self.bind_arguments(builder, &variables, params, invocation, registers);
        let body = super::Body {
            id: target, plan: self.plan, declared: self.declared, program: self.program,
            global_vars: std::cell::RefCell::new(Vec::new()), constants: std::cell::RefCell::new(Vec::new()),
            const_regs: std::cell::RefCell::new(vec![None; usize::from(registers_count)]),
            arena_base: std::cell::RefCell::new(*self.arena_base.borrow()),
        };
        let join = builder.create_block();
        builder.append_block_param(join, types::I32);
        for (pc, instruction) in code.iter().copied().enumerate() {
            if instruction.op() == Op::Return {
                let value = builder.use_var(variables[usize::from(instruction.a())]);
                builder.ins().jump(join, &[value.into()]);
            } else {
                body.value(module, builder, pc as u32, instruction, &variables, receiver)?;
            }
        }
        builder.switch_to_block(join);
        builder.seal_block(join);
        Ok(Some(builder.block_params(join)[0]))
    }

    /// The callee's code and register shape, where it is a small straight-line leaf.
    fn inlinable(&self, target: u32) -> Option<(Vec<WideInstruction>, u16, u16, u16)> {
        const MAX_INLINE_INS: usize = 10;
        let function = self.program.function(target as usize);
        let code: Vec<WideInstruction> = function.instructions().collect();
        if code.len() > MAX_INLINE_INS || code.last().map(|ins| ins.op()) != Some(Op::Return) { return None; }
        let allowed = code.iter().all(|ins| matches!(ins.op(), Op::LoadConst | Op::LoadName | Op::StoreName | Op::Move | Op::LoadThis | Op::GetField | Op::SetField | Op::SetThisField | Op::Binary | Op::NumericAdd | Op::IncDec | Op::Unary | Op::ToNumeric | Op::LoadCapture | Op::StoreCapture | Op::LoadEnvLocal | Op::StoreEnvLocal | Op::LoadLocalPlain | Op::StoreLocalPlain | Op::GetIndex | Op::SetIndex | Op::Nop | Op::Return));
        allowed.then_some((code, function.registers, function.params, function.locals))
    }

    fn bind_arguments(&self, builder: &mut FunctionBuilder, variables: &[Variable], params: u16, invocation: Invocation, registers: &[Variable]) {
        for index in 0..params {
            let argument = self.argument(builder, invocation, index, registers);
            if let Some(slot) = variables.get(usize::from(index)).copied() { builder.def_var(slot, argument); }
        }
    }

    fn call_target<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, target: u32, invocation: Invocation, registers: &[Variable], this: Value) -> Value {
        let params = self.program.function(target as usize).params;
        let mut arguments = vec![self.receiver(builder, invocation, registers, this)];
        for index in 0..params {
            arguments.push(self.argument(builder, invocation, index, registers));
        }
        let fref = module.declare_func_in_func(self.declared.functions[target as usize], builder.func);
        let call = builder.ins().call(fref, &arguments);
        let result = builder.inst_results(call).first().copied();
        result.unwrap_or_else(|| builder.ins().iconst(types::I32, 0))
    }

    /// Dispatches on the callee function object's kind word; every arm calls its target directly.
    fn closed_call<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, targets: Vec<u32>, invocation: Invocation, registers: &[Variable], this: Value) -> Result<Value, String> {
        let callee = match invocation.callee {
            quench_runtime::staged::Callee::Register(register) => builder.use_var(registers[usize::from(register)]),
            _ => builder.ins().iconst(types::I32, 0),
        };
        let address = self.object_address(builder, callee, KIND_WORD);
        let kind = builder.ins().load(types::I32, ir::MemFlagsData::trusted(), address, 0);
        let join = builder.create_block();
        builder.append_block_param(join, types::I32);
        let mut next = builder.create_block();
        builder.ins().jump(next, &[]);
        for (index, target) in targets.iter().enumerate() {
            builder.switch_to_block(next);
            builder.seal_block(next);
            let expected = builder.ins().iconst(types::I32, i64::from(*target));
            let condition = builder.ins().icmp(IntCC::Equal, kind, expected);
            let arm = builder.create_block();
            let following = if index + 1 == targets.len() { None } else { Some(builder.create_block()) };
            let miss = following.unwrap_or_else(|| builder.create_block());
            builder.ins().brif(condition, arm, &[], miss, &[]);
            builder.switch_to_block(arm);
            builder.seal_block(arm);
            let result = self.call_target(module, builder, *target, invocation, registers, this);
            builder.ins().jump(join, &[result.into()]);
            if let Some(following) = following {
                next = following;
            } else {
                builder.switch_to_block(miss);
                builder.seal_block(miss);
                let zero = builder.ins().iconst(types::I32, 0);
                builder.ins().jump(join, &[zero.into()]);
            }
        }
        builder.switch_to_block(join);
        builder.seal_block(join);
        Ok(builder.block_params(join)[0])
    }

    pub(super) fn receiver(&self, builder: &mut FunctionBuilder, invocation: Invocation, registers: &[Variable], this: Value) -> Value {
        match invocation.receiver {
            Receiver::Register(register) => builder.use_var(registers[usize::from(register)]),
            Receiver::This { .. } => this,
            _ => self.undefined(builder),
        }
    }

    fn undefined(&self, builder: &mut FunctionBuilder) -> Value {
        builder.ins().iconst(types::I32, i64::from(super::super::plan::NULL))
    }

    pub(crate) fn argument(&self, builder: &mut FunctionBuilder, invocation: Invocation, index: u16, registers: &[Variable]) -> Value {
        let Arguments::Window { first, count } = invocation.arguments else {
            return self.undefined(builder);
        };
        if index < count { builder.use_var(registers[usize::from(first + index)]) } else { self.undefined(builder) }
    }

    fn construct<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, pc: u32, ins: WideInstruction, registers: &[Variable]) -> Result<(), String> {
        let site = self.plan.functions[self.id as usize].construct(pc).ok_or_else(|| format!("function {} pc {pc}: no construction", self.id))?.clone();
        let handle = match site.class {
            Some(class) => self.construct_class(module, builder, pc, ins, &site, class, registers)?,
            None => self.construct_host(module, builder, pc, ins, &site, registers)?,
        };
        self.define(builder, registers, ins.result_register(), handle);
        Ok(())
    }

    fn construct_class<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, pc: u32, ins: WideInstruction, site: &ConstructSite, class: u32, registers: &[Variable]) -> Result<Value, String> {
        let bytes = builder.ins().iconst(types::I32, i64::from(self.plan.object_bytes));
        let handle = self.new_object(module, builder, bytes);
        let kind = builder.ins().iconst(types::I32, -1);
        store_word(module, builder, self.declared.arena.expect("a construction has an arena"), handle, KIND_WORD, kind);
        for (slot, function) in &site.methods {
            let address = self.object_address(builder, handle, WORD_BYTES * slot);
            let method = self.load_function(module, builder, *function);
            builder.ins().store(ir::MemFlagsData::trusted(), method, address, 0);
        }
        let invocation = Invocation::of(ins, DecodeContext::of(self.program)).ok_or_else(|| format!("function {} pc {pc}: an undecodable construction", self.id))?;
        let params = self.program.function(class as usize).params;
        let mut arguments = vec![handle];
        for index in 0..params {
            arguments.push(self.argument(builder, invocation, index, registers));
        }
        let fref = module.declare_func_in_func(self.declared.functions[class as usize], builder.func);
        builder.ins().call(fref, &arguments);
        Ok(handle)
    }

    fn construct_host<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, pc: u32, ins: WideInstruction, site: &ConstructSite, registers: &[Variable]) -> Result<Value, String> {
        if site.host == Some(quench_runtime::compile::aot_facts::HostOp::Array) {
            let invocation = Invocation::of(ins, DecodeContext::of(self.program)).ok_or_else(|| format!("function {} pc {pc}: an undecodable array construction", self.id))?;
            let length = self.argument(builder, invocation, 0, registers);
            return Ok(self.new_array(module, builder, length));
        }
        let bytes = builder.ins().iconst(types::I32, i64::from(self.plan.object_bytes));
        let handle = self.new_object(module, builder, bytes);
        let kind = builder.ins().iconst(types::I32, -1);
        store_word(module, builder, self.declared.arena.expect("a construction has an arena"), handle, KIND_WORD, kind);
        Ok(handle)
    }

    pub(super) fn return_value<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, value: Value, saved: Option<Value>) {
        if let Some(saved) = saved
            && let Some(cursor) = self.declared.cursor
        {
            store_i32(module, builder, cursor, saved);
        }
        builder.ins().return_(&[value]);
    }

    pub(super) fn return_zero<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, saved: Option<Value>) {
        let value = if self.id == 0 { builder.ins().iconst(types::I32, 0) } else { self.undefined(builder) };
        self.return_value(module, builder, value, saved);
    }
}

fn store_word<M: Module>(module: &mut M, builder: &mut FunctionBuilder, arena: cranelift_module::DataId, handle: Value, offset: u32, value: Value) {
    let address = object_address(module, builder, arena, handle, offset);
    builder.ins().store(ir::MemFlagsData::trusted(), value, address, 0);
}
