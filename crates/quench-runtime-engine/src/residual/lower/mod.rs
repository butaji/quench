//! The shared Cranelift lowering of a planned standalone program. It is generic over
//! `cranelift_module::Module`, so the object backend and a future JIT module run the same code.
//!
//! Values are unboxed int32: integers, object handles (0 = null), and booleans. Objects live in a
//! 64 KiB bump arena at 32-bit offsets; a function whose objects never escape saves the cursor on
//! entry and restores it on every return, an O(1) scope reset. Field reads and writes are one load
//! or store at a plan-fixed offset; there is no tag, shape or bounds test.

mod call;
mod declare;
mod flow;
mod heap;
mod inline;
mod memory;

use std::cell::RefCell;

use cranelift_codegen::ir::{self, InstBuilder, Value, types};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::Module;
use quench_runtime::bytecode::{Op, ResidualProgram, WideInstruction};

use self::declare::Declared;
use super::plan::{Plan, constant};
pub use declare::lower;

/// A function's lowering state.
pub(super) struct Body<'a> {
    pub(super) id: u32,
    pub(super) plan: &'a Plan,
    pub(super) declared: &'a Declared,
    program: &'a ResidualProgram,
    /// The entry function's non-shared globals, as SSA variables, sorted by atom.
    pub(super) global_vars: RefCell<Vec<(u32, Variable)>>,
    /// The function's int32 constants, defined once in the entry block, sorted by value.
    constants: RefCell<Vec<(i32, Value)>>,
    /// The registers holding a compile-time int32, for a constant print and identity folds.
    const_regs: RefCell<Vec<Option<i32>>>,
    /// The arena's base address, loaded once in the entry block.
    pub(super) arena_base: RefCell<Option<Value>>,
}

impl Body<'_> {
    /// Emits the function's blocks, one per bytecode pc, and its arena scope.
    fn emit<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder) -> Result<(), String> {
        let function = self.program.function(self.id as usize);
        let (this, registers, saved) = self.prologue(module, builder, function)?;
        self.translate(module, builder, function, this, &registers, saved)
    }

    /// The entry block: this, registers, hoisted constants and the arena cursor.
    fn prologue<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, function: &quench_runtime::bytecode::Function) -> Result<(Value, Vec<Variable>, Option<Value>), String> {
        let entry = builder.create_block();
        builder.append_block_params_for_function_params(entry);
        builder.switch_to_block(entry);
        builder.seal_block(entry);
        let params = builder.block_params(entry).to_vec();
        let this = if self.id == 0 { builder.ins().iconst(types::I32, 0) } else { *params.first().ok_or("a standalone function has no this parameter")? };
        let registers = self.build_registers(builder);
        self.hoist_constants(builder, function);
        if let Some(arena) = self.declared.arena {
            let base = memory::data_addr(module, builder, arena);
            *self.arena_base.borrow_mut() = Some(base);
        }
        if self.id != 0 {
            for (register, value) in registers.iter().zip(params.iter().skip(1)) {
                builder.def_var(*register, *value);
            }
        } else {
            self.entry_globals(builder);
            self.startup(module, builder)?;
        }
        let saved = self.plan.functions[self.id as usize].reset.then(|| {
            let addr = memory::data_addr(module, builder, self.declared.cursor.expect("a reset function has a cursor"));
            builder.ins().load(types::I32, ir::MemFlagsData::trusted(), addr, 0)
        });
        Ok((this, registers, saved))
    }

    /// The entry's non-shared globals as SSA variables.
    fn entry_globals(&self, builder: &mut FunctionBuilder) {
        let zero = builder.ins().iconst(types::I32, 0);
        let mut globals = self.global_vars.borrow_mut();
        for atom in &self.plan.globals {
            if self.plan.is_shared(*atom) {
                continue;
            }
            let variable = builder.declare_var(types::I32);
            builder.def_var(variable, zero);
            globals.push((*atom, variable));
        }
    }

    /// Translates the bytecode's leader regions.
    fn translate<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, function: &quench_runtime::bytecode::Function, this: Value, registers: &[Variable], saved: Option<Value>) -> Result<(), String> {
        let (blocks, exit) = self.leader_blocks(builder, function)?;
        let first = blocks[0].ok_or("a function has no entry block")?;
        builder.ins().jump(first, &[]);
        self.regions(module, builder, function, this, registers, saved, &blocks, exit)?;
        builder.switch_to_block(exit);
        self.return_zero(module, builder, saved);
        Ok(())
    }

    /// Creates one Cranelift block per leader region and the shared exit block.
    fn leader_blocks(&self, builder: &mut FunctionBuilder, function: &quench_runtime::bytecode::Function) -> Result<(Vec<Option<ir::Block>>, ir::Block), String> {
        let mut blocks = vec![None; function.code.len().max(1)];
        for pc in flow::leaders(function) {
            if let Some(slot) = blocks.get_mut(pc as usize) {
                *slot = Some(builder.create_block());
            }
        }
        Ok((blocks, builder.create_block()))
    }

    /// Emits each instruction into its leader region and links consecutive regions.
    fn regions<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, function: &quench_runtime::bytecode::Function, this: Value, registers: &[Variable], saved: Option<Value>, blocks: &[Option<ir::Block>], exit: ir::Block) -> Result<(), String> {
        let mut terminated = false;
        let mut has_current = false;
        for (pc, instruction) in function.instructions().enumerate() {
            let pc = pc as u32;
            if let Some(block) = blocks.get(pc as usize).copied().flatten() {
                self.enter_block(builder, block, has_current, terminated);
                has_current = true;
            } else if terminated {
                continue;
            }
            terminated = self.step(module, builder, pc, instruction, function, registers, this, saved, blocks, exit)?;
        }
        Ok(())
    }

    /// Emits one instruction and, unless it terminated, the edge to the next region.
    #[allow(clippy::too_many_arguments)]
    fn step<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, pc: u32, ins: WideInstruction, function: &quench_runtime::bytecode::Function, registers: &[Variable], this: Value, saved: Option<Value>, blocks: &[Option<ir::Block>], exit: ir::Block) -> Result<bool, String> {
        if self.instruction(module, builder, pc, ins, registers, this, saved, blocks, exit)? {
            return Ok(true);
        }
        Ok(self.link_next(module, builder, pc, function, blocks, saved))
    }

    /// Jumps to the next region, or returns zero at the function's end.
    fn link_next<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, pc: u32, function: &quench_runtime::bytecode::Function, blocks: &[Option<ir::Block>], saved: Option<Value>) -> bool {
        if let Some(next) = blocks.get(pc as usize + 1).copied().flatten() {
            builder.ins().jump(next, &[]);
            return true;
        }
        if pc as usize + 1 >= function.code.len() {
            self.return_zero(module, builder, saved);
            return true;
        }
        false
    }

    /// Ends the previous region and starts `block`: the one branch into a leader region.
    fn enter_block(&self, builder: &mut FunctionBuilder, block: ir::Block, has_current: bool, terminated: bool) {
        if has_current && !terminated {
            builder.ins().jump(block, &[]);
        }
        builder.switch_to_block(block);
    }

    /// Declares every JS register as an i32 variable, initialised to 0.
    fn build_registers(&self, builder: &mut FunctionBuilder) -> Vec<Variable> {
        let function = &self.plan.functions[self.id as usize];
        let count = usize::from(function.registers + function.locals);
        let zero = builder.ins().iconst(types::I32, 0);
        let variables: Vec<Variable> = (0..count).map(|_| builder.declare_var(types::I32)).collect();
        for variable in &variables {
            builder.def_var(*variable, zero);
        }
        variables
    }

    /// Emits one instruction; `true` where it terminates its block.
    fn instruction<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, pc: u32, ins: WideInstruction, registers: &[Variable], this: Value, saved: Option<Value>, blocks: &[Option<ir::Block>], exit: ir::Block) -> Result<bool, String> {
        let written: Vec<u16> = ins.written_registers().collect();
        for register in &written {
            self.set_const(*register, None);
        }
        if matches!(ins.op(), Op::JumpBinaryFalse | Op::Jump | Op::JumpFalse | Op::JumpTrue | Op::Return) {
            return self.flow(module, builder, pc, ins, registers, saved, blocks, exit);
        }
        self.value(module, builder, pc, ins, registers, this)?;
        if ins.returns_from_frame() {
            let value = builder.use_var(registers[usize::from(ins.result_register())]);
            self.return_value(module, builder, value, saved);
            return Ok(true);
        }
        Ok(false)
    }

    /// Emits a non-terminating instruction.
    fn value<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, pc: u32, ins: WideInstruction, registers: &[Variable], this: Value) -> Result<(), String> {
        if self.value_read(module, builder, ins, registers, this)? {
            return Ok(());
        }
        if self.value_memory(module, builder, pc, ins, registers, this)? {
            return Ok(());
        }
        if self.value_compute(module, builder, ins, registers)? {
            return Ok(());
        }
        Err(format!("function {} pc {pc}: {:?} is outside the plan", self.id, ins.op()))
    }

    fn value_read<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable], this: Value) -> Result<bool, String> {
        match ins.op() {
            Op::LoadConst | Op::LoadName | Op::LoadNameCall | Op::StoreName | Op::Move | Op::LoadThis => self.simple(module, builder, ins, registers, this)?,
            Op::MakeClosure => {
                let handle = self.load_function(module, builder, ins.imm());
                self.define(builder, registers, ins.result_register(), handle);
            }
            Op::LoadCapture | Op::StoreCapture | Op::LoadEnvLocal | Op::StoreEnvLocal => self.environment(module, builder, ins, registers),
            Op::LoadGlobalLexical => {
                let atom = self.program.function(0).global_lexical_atoms()[ins.imm() as usize];
                let value = self.load_global(module, builder, atom);
                self.define(builder, registers, ins.result_register(), value);
            }
            Op::StoreGlobalLexical => {
                let atom = self.program.function(0).global_lexical_atoms()[ins.imm() as usize];
                let value = builder.use_var(registers[usize::from(ins.a())]);
                self.store_global(module, builder, atom, value);
            }
            Op::LoadLocalPlain => {
                let value = builder.use_var(registers[usize::from(ins.local_slot() as u16 + self.plan.functions[self.id as usize].registers)]);
                self.define(builder, registers, ins.result_register(), value);
            }
            Op::StoreLocalPlain => {
                let value = builder.use_var(registers[usize::from(ins.a())]);
                let slot = ins.local_slot() as u16 + self.plan.functions[self.id as usize].registers;
                builder.def_var(registers[usize::from(slot)], value);
            }
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn value_memory<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, pc: u32, ins: WideInstruction, registers: &[Variable], this: Value) -> Result<bool, String> {
        match ins.op() {
            Op::GetField | Op::SetField | Op::SetThisField => self.memory(module, builder, ins, registers, this),
            Op::Call | Op::Construct => self.invocation(module, builder, pc, ins, registers, this)?,
            Op::MakeArray => self.make_array(module, builder, ins, registers)?,
            Op::MakeObject | Op::MakeObject2 | Op::MakeObjectLiteral => self.make_object(module, builder, ins, registers)?,
            Op::DefineField => self.define_field(module, builder, ins, registers)?,
            Op::DefineArrayElement | Op::SetIndex => self.store_index(module, builder, ins, registers)?,
            Op::GetIndex => self.load_index(module, builder, ins, registers)?,
            _ => return Ok(false),
        }
        Ok(true)
    }

    fn value_compute<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable]) -> Result<bool, String> {
        match ins.op() {
            Op::Binary | Op::NumericAdd => self.binary(builder, ins, registers),
            Op::IncDec => self.increment(builder, ins, registers)?,
            Op::Unary => self.unary(module, builder, ins, registers)?,
            Op::ToNumeric => {
                let value = builder.use_var(registers[usize::from(ins.b())]);
                self.define(builder, registers, ins.result_register(), value);
            }
            Op::StringConcat | Op::Throw => self.abort(module, builder),
            _ => return Ok(false),
        }
        Ok(true)
    }

    pub(super) fn define(&self, builder: &mut FunctionBuilder, registers: &[Variable], register: u16, value: Value) {
        builder.def_var(registers[usize::from(register)], value);
    }

    fn set_const(&self, register: u16, value: Option<i32>) {
        if let Some(slot) = self.const_regs.borrow_mut().get_mut(usize::from(register)) {
            *slot = value;
        }
    }

    pub(super) fn const_of(&self, register: u16) -> Option<i32> {
        self.const_regs.borrow().get(usize::from(register)).copied().flatten()
    }

    /// Defines every int32 constant the function uses once in its entry block, so a loop never
    /// rematerialises a `mov`/`movk` pair.
    fn hoist_constants(&self, builder: &mut FunctionBuilder, function: &quench_runtime::bytecode::Function) {
        let mut values = Vec::new();
        for instruction in function.instructions() {
            if instruction.op() == Op::LoadConst
                && let Ok(value) = self.constant(instruction.constant_index() as u32)
            {
                values.push(value);
            }
            if matches!(instruction.op(), Op::Binary | Op::JumpBinaryFalse) {
                for operand in [instruction.operand_b(), instruction.operand_c()] {
                    if operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant)
                        && let Some(value) = constant(self.program, u32::from(operand.payload()))
                    {
                        values.push(value);
                    }
                }
            }
        }
        values.sort_unstable();
        values.dedup();
        let mut constants = self.constants.borrow_mut();
        for value in values {
            let value_ir = builder.ins().iconst(types::I32, i64::from(value));
            constants.push((value, value_ir));
        }
    }

    fn constant_value(&self, builder: &mut FunctionBuilder, value: i32) -> Value {
        let constants = self.constants.borrow();
        if let Ok(index) = constants.binary_search_by_key(&value, |(constant, _)| *constant) {
            return constants[index].1;
        }
        builder.ins().iconst(types::I32, i64::from(value))
    }

    pub(super) fn constant(&self, index: u32) -> Result<i32, String> {
        constant(self.program, index).ok_or_else(|| format!("function {}: a non-int32 constant", self.id))
    }
}
