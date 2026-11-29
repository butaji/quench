//! Value moves through globals and fixed-offset field reads and stores. An object handle is a
//! 32-bit arena offset, so an address is `arena + handle + offset` with no tag or bounds test.

use cranelift_codegen::ir::{self, InstBuilder, Value, types};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::{DataId, Module};
use quench_runtime::bytecode::{FieldBase, FieldLookup, Op, WideInstruction};

use super::Body;

impl Body<'_> {
    pub(super) fn load_global<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        atom: u32,
    ) -> Value {
        let variables = self.global_vars.borrow();
        if let Ok(index) = variables.binary_search_by_key(&atom, |(constant, _)| *constant) {
            return builder.use_var(variables[index].1);
        }
        match self
            .declared
            .globals
            .binary_search_by_key(&atom, |(constant, _)| *constant)
        {
            Ok(index) => load_i32(module, builder, self.declared.globals[index].1),
            Err(_) => builder.ins().iconst(types::I32, 0),
        }
    }

    pub(super) fn store_global<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        atom: u32,
        value: Value,
    ) {
        let variables = self.global_vars.borrow_mut();
        if let Ok(index) = variables.binary_search_by_key(&atom, |(constant, _)| *constant) {
            builder.def_var(variables[index].1, value);
            return;
        }
        if let Ok(index) = self
            .declared
            .globals
            .binary_search_by_key(&atom, |(constant, _)| *constant)
        {
            store_i32(module, builder, self.declared.globals[index].1, value);
        }
    }

    /// A value move or load: a field read at its plan-fixed offset or a dead-end value.
    pub(super) fn memory<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        pc: u32,
        ins: WideInstruction,
        registers: &[Variable],
        this: Value,
    ) -> Result<(), String> {
        match ins.op() {
            Op::GetField => self.get_field(module, builder, pc, ins, registers, this),
            Op::SetField => self.set_field(module, builder, pc, ins, registers),
            _ => self.set_this_field(module, builder, pc, ins, registers, this),
        }
    }

    fn get_field<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        pc: u32,
        ins: WideInstruction,
        registers: &[Variable],
        this: Value,
    ) -> Result<(), String> {
        let Some(site) = self.plan.functions[self.id as usize].field(pc) else {
            let zero = builder.ins().iconst(types::I32, 0);
            self.define(builder, registers, ins.a(), zero);
            return Ok(());
        };
        let base = self.base(ins, builder, registers, this)?;
        let address = object_address(
            module,
            builder,
            self.declared.arena.expect("a field has an arena"),
            base,
            site.offset,
        );
        let value = builder
            .ins()
            .load(types::I32, ir::MemFlagsData::trusted(), address, 0);
        self.define(builder, registers, ins.a(), value);
        Ok(())
    }

    fn set_field<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        pc: u32,
        ins: WideInstruction,
        registers: &[Variable],
    ) -> Result<(), String> {
        let site = self.plan.functions[self.id as usize]
            .field(pc)
            .ok_or_else(|| format!("function {} pc {pc}: no field site", self.id))?;
        let base = builder.use_var(registers[usize::from(ins.b())]);
        let value = builder.use_var(registers[usize::from(ins.a())]);
        let address = object_address(
            module,
            builder,
            self.declared.arena.expect("a field has an arena"),
            base,
            site.offset,
        );
        builder
            .ins()
            .store(ir::MemFlagsData::trusted(), value, address, 0);
        Ok(())
    }

    fn set_this_field<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        pc: u32,
        ins: WideInstruction,
        registers: &[Variable],
        this: Value,
    ) -> Result<(), String> {
        let site = self.plan.functions[self.id as usize]
            .field(pc)
            .ok_or_else(|| format!("function {} pc {pc}: no field site", self.id))?;
        let value = builder.use_var(registers[usize::from(ins.a())]);
        let address = object_address(
            module,
            builder,
            self.declared.arena.expect("a field has an arena"),
            this,
            site.offset,
        );
        builder
            .ins()
            .store(ir::MemFlagsData::trusted(), value, address, 0);
        Ok(())
    }

    fn base(
        &self,
        instruction: WideInstruction,
        builder: &mut FunctionBuilder,
        registers: &[Variable],
        this: Value,
    ) -> Result<Value, String> {
        let base = match instruction.field_lookup() {
            Some(FieldLookup::Atom { base, .. }) => base,
            _ => return Err("a nested field lookup".into()),
        };
        match base.register_index() {
            Some(register) => Ok(builder.use_var(registers[usize::from(register)])),
            None if base == FieldBase::THIS => Ok(this),
            None => Err("a field base no value names".into()),
        }
    }
}

pub(super) fn data_addr<M: Module>(
    module: &mut M,
    builder: &mut FunctionBuilder,
    id: DataId,
) -> Value {
    let pointer = module.target_config().pointer_type();
    let value = module.declare_data_in_func(id, builder.func);
    builder.ins().symbol_value(pointer, value)
}

pub(super) fn load_i32<M: Module>(
    module: &mut M,
    builder: &mut FunctionBuilder,
    id: DataId,
) -> Value {
    let address = data_addr(module, builder, id);
    builder
        .ins()
        .load(types::I32, ir::MemFlagsData::trusted(), address, 0)
}

pub(super) fn store_i32<M: Module>(
    module: &mut M,
    builder: &mut FunctionBuilder,
    id: DataId,
    value: Value,
) {
    let address = data_addr(module, builder, id);
    builder
        .ins()
        .store(ir::MemFlagsData::trusted(), value, address, 0);
}

pub(super) fn object_address<M: Module>(
    module: &mut M,
    builder: &mut FunctionBuilder,
    arena: DataId,
    handle: Value,
    offset: u32,
) -> Value {
    let base = data_addr(module, builder, arena);
    let pointer = module.target_config().pointer_type();
    let offset_handle = if pointer == types::I32 {
        handle
    } else {
        builder.ins().uextend(pointer, handle)
    };
    let address = builder.ins().iadd(base, offset_handle);
    if offset == 0 {
        address
    } else {
        builder.ins().iadd_imm_s(address, i64::from(offset))
    }
}
