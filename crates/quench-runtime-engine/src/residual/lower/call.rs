//! Direct calls, constructions and returns. A proven call is one `call` of a local function; a
//! construction bumps the arena, writes the class tag and calls the constructor with the handle.

use cranelift_codegen::ir::{self, InstBuilder, Value, types};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::Module;
use quench_runtime::bytecode::{Op, WideInstruction};
use quench_runtime::staged::{Arguments, DecodeContext, Invocation, Receiver};

use super::Body;
use super::memory::{load_i32, object_address, store_i32};

impl Body<'_> {
    /// A call or construction.
    pub(super) fn invocation<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        pc: u32,
        ins: WideInstruction,
        registers: &[Variable],
        this: Value,
    ) -> Result<(), String> {
        if ins.op() == Op::Call {
            self.call(module, builder, pc, ins, registers, this)
        } else {
            self.construct(module, builder, pc, ins, registers)
        }
    }

    fn call<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        pc: u32,
        ins: WideInstruction,
        registers: &[Variable],
        this: Value,
    ) -> Result<(), String> {
        let invocation = Invocation::of(ins, DecodeContext::of(self.program))
            .ok_or_else(|| format!("function {} pc {pc}: an undecodable call", self.id))?;
        if self.plan.functions[self.id as usize].host(pc).is_some() {
            return self.print(module, builder, invocation, registers);
        }
        let target = self.plan.functions[self.id as usize]
            .call(pc)
            .ok_or_else(|| format!("function {} pc {pc}: no call target", self.id))?;
        let params = self.program.function(target as usize).params;
        let mut arguments = vec![self.receiver(builder, invocation, registers, this)];
        for index in 0..params {
            arguments.push(self.argument(builder, invocation, index, registers));
        }
        let fref =
            module.declare_func_in_func(self.declared.functions[target as usize], builder.func);
        let call = builder.ins().call(fref, &arguments);
        let result = *builder
            .inst_results(call)
            .first()
            .ok_or("a call returned no value")?;
        self.define(builder, registers, ins.a(), result);
        Ok(())
    }

    fn receiver(
        &self,
        builder: &mut FunctionBuilder,
        invocation: Invocation,
        registers: &[Variable],
        this: Value,
    ) -> Value {
        match invocation.receiver {
            Receiver::Register(register) => builder.use_var(registers[usize::from(register)]),
            Receiver::This { .. } => this,
            _ => builder.ins().iconst(types::I32, 0),
        }
    }

    pub(crate) fn argument(
        &self,
        builder: &mut FunctionBuilder,
        invocation: Invocation,
        index: u16,
        registers: &[Variable],
    ) -> Value {
        let Arguments::Window { first, count } = invocation.arguments else {
            return builder.ins().iconst(types::I32, 0);
        };
        if index < count {
            builder.use_var(registers[usize::from(first + index)])
        } else {
            builder.ins().iconst(types::I32, 0)
        }
    }

    fn construct<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        pc: u32,
        ins: WideInstruction,
        registers: &[Variable],
    ) -> Result<(), String> {
        let site = self.plan.functions[self.id as usize]
            .construct(pc)
            .ok_or_else(|| format!("function {} pc {pc}: no construction", self.id))?;
        let handle = self.alloc(module, builder, site.size);
        let tag = builder.ins().iconst(types::I32, i64::from(site.class));
        let address = object_address(
            module,
            builder,
            self.declared.arena.expect("a construction has an arena"),
            handle,
            0,
        );
        builder
            .ins()
            .store(ir::MemFlagsData::trusted(), tag, address, 0);
        let invocation = Invocation::of(ins, DecodeContext::of(self.program))
            .ok_or_else(|| format!("function {} pc {pc}: an undecodable construction", self.id))?;
        let params = self.program.function(site.class as usize).params;
        let mut arguments = vec![handle];
        for index in 0..params {
            arguments.push(self.argument(builder, invocation, index, registers));
        }
        let fref =
            module.declare_func_in_func(self.declared.functions[site.class as usize], builder.func);
        builder.ins().call(fref, &arguments);
        self.define(builder, registers, ins.a(), handle);
        Ok(())
    }

    fn alloc<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, size: u32) -> Value {
        let cursor = load_i32(
            module,
            builder,
            self.declared
                .cursor
                .expect("a construction has an arena cursor"),
        );
        let size = builder.ins().iconst(types::I32, i64::from(size));
        let next = builder.ins().iadd(cursor, size);
        store_i32(
            module,
            builder,
            self.declared
                .cursor
                .expect("a construction has an arena cursor"),
            next,
        );
        next
    }

    pub(super) fn return_value<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        value: Value,
        saved: Option<Value>,
    ) {
        if let Some(saved) = saved
            && let Some(cursor) = self.declared.cursor
        {
            store_i32(module, builder, cursor, saved);
        }
        builder.ins().return_(&[value]);
    }

    pub(super) fn return_zero<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        saved: Option<Value>,
    ) {
        let zero = builder.ins().iconst(types::I32, 0);
        self.return_value(module, builder, zero, saved);
    }
}
