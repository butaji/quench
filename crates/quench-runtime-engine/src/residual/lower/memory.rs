//! Value moves through globals and fixed-offset field reads and stores. An object handle is a
//! 32-bit arena offset, so an address is `arena + handle + offset` with no tag or bounds test.

use cranelift_codegen::ir::{self, InstBuilder, Value, types};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::{DataId, Module};
use quench_runtime::bytecode::{FieldBase, FieldLookup, Op, WideInstruction};

use super::Body;

impl Body<'_> {
    pub(super) fn load_global<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, atom: u32) -> Value {
        let variables = self.global_vars.borrow();
        if let Ok(index) = variables.binary_search_by_key(&atom, |(constant, _)| *constant) {
            return builder.use_var(variables[index].1);
        }
        match self.declared.globals.binary_search_by_key(&atom, |(constant, _)| *constant) {
            Ok(index) => load_i32(module, builder, self.declared.globals[index].1),
            Err(_) => builder.ins().iconst(types::I32, 0),
        }
    }

    pub(super) fn store_global<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, atom: u32, value: Value) {
        let variables = self.global_vars.borrow_mut();
        if let Ok(index) = variables.binary_search_by_key(&atom, |(constant, _)| *constant) {
            builder.def_var(variables[index].1, value);
            return;
        }
        if let Ok(index) = self.declared.globals.binary_search_by_key(&atom, |(constant, _)| *constant) {
            store_i32(module, builder, self.declared.globals[index].1, value);
        }
    }

    /// A field read or store at the atom's plan-fixed slot.
    pub(super) fn memory<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable], this: Value) {
        match ins.op() {
            Op::GetField => self.get_field(module, builder, ins, registers, this),
            Op::SetField => self.set_field(module, builder, ins, registers),
            _ => self.set_this_field(module, builder, ins, registers, this),
        }
    }

    fn get_field<M: Module>(&self, _module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable], this: Value) {
        let lookup = ins.field_lookup().expect("a field read has a lookup");
        let (atoms, mut base) = match lookup {
            FieldLookup::Atom { atom, base, .. } => (vec![atom], self.field_base(base, builder, registers, this)),
            FieldLookup::Site(index) => {
                let site = self.program.field_sites.get(index).expect("a nested read has a site");
                let atoms = [Some(site.first.0), site.second.map(|(atom, _)| atom)].into_iter().flatten().collect();
                (atoms, self.field_base(site.base, builder, registers, this))
            }
        };
        for atom in atoms {
            let offset = self.plan.field_offset(atom).expect("the layout has the field");
            let address = self.object_address(builder, base, offset);
            base = builder.ins().load(types::I32, ir::MemFlagsData::trusted(), address, 0);
        }
        self.define(builder, registers, ins.result_register(), base);
    }

    fn set_field<M: Module>(&self, _module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable]) {
        let offset = self.plan.field_offset(ins.atom_index()).expect("the layout has the field");
        let base = builder.use_var(registers[usize::from(ins.b())]);
        let value = builder.use_var(registers[usize::from(ins.a())]);
        let address = self.object_address(builder, base, offset);
        builder.ins().store(ir::MemFlagsData::trusted(), value, address, 0);
    }

    fn set_this_field<M: Module>(&self, _module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable], this: Value) {
        let offset = self.plan.field_offset(ins.atom_index()).expect("the layout has the field");
        let value = builder.use_var(registers[usize::from(ins.a())]);
        let address = self.object_address(builder, this, offset);
        builder.ins().store(ir::MemFlagsData::trusted(), value, address, 0);
    }

    /// A handle's address in the arena, whose base the entry block loaded once.
    pub(super) fn object_address(&self, builder: &mut FunctionBuilder, handle: Value, offset: u32) -> Value {
        let base = self.arena_base.borrow().expect("an allocation has an arena");
        address_from_base(builder, base, handle, offset)
    }

    fn field_base(&self, base: FieldBase, builder: &mut FunctionBuilder, registers: &[Variable], this: Value) -> Value {
        match base.register_index() {
            Some(register) => builder.use_var(registers[usize::from(register)]),
            None if base == FieldBase::THIS => this,
            None => builder.ins().iconst(types::I32, 0),
        }
    }
}

pub(super) fn data_addr<M: Module>(module: &mut M, builder: &mut FunctionBuilder, id: DataId) -> Value {
    let pointer = module.target_config().pointer_type();
    let value = module.declare_data_in_func(id, builder.func);
    builder.ins().symbol_value(pointer, value)
}

pub(super) fn load_i32<M: Module>(module: &mut M, builder: &mut FunctionBuilder, id: DataId) -> Value {
    let address = data_addr(module, builder, id);
    builder.ins().load(types::I32, ir::MemFlagsData::trusted(), address, 0)
}

pub(super) fn store_i32<M: Module>(module: &mut M, builder: &mut FunctionBuilder, id: DataId, value: Value) {
    let address = data_addr(module, builder, id);
    builder.ins().store(ir::MemFlagsData::trusted(), value, address, 0);
}

pub(super) fn address_from_base(builder: &mut FunctionBuilder, base: Value, handle: Value, offset: u32) -> Value {
    let pointer = builder.func.dfg.value_type(base);
    let offset_handle = if pointer == types::I32 { handle } else { builder.ins().uextend(pointer, handle) };
    let address = builder.ins().iadd(base, offset_handle);
    if offset == 0 { address } else { builder.ins().iadd_imm_s(address, i64::from(offset)) }
}

pub(super) fn object_address<M: Module>(module: &mut M, builder: &mut FunctionBuilder, arena: DataId, handle: Value, offset: u32) -> Value {
    let base = data_addr(module, builder, arena);
    address_from_base(builder, base, handle, offset)
}
