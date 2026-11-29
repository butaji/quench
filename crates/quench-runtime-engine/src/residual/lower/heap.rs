//! Heap values: function handles, arrays, strings, environment slots and startup initialization.
//! Objects live in one bump arena; an array's elements follow its kind and length words.

use cranelift_codegen::ir::{self, InstBuilder, Value, condcodes::IntCC, types};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::{DataId, Module};
use quench_runtime::bytecode::{Constant, Op, WideInstruction};

use super::super::plan::{FIRST_FIELD_WORD, KIND_WORD, LENGTH_WORD, WORD_BYTES};
use super::Body;
use super::memory::{data_addr, object_address};

const KIND_OBJECT: i64 = -1;
const KIND_ARRAY: i64 = -2;
const KIND_STRING: i64 = -3;
const BYTE: i32 = 1;
const STDOUT: i32 = 1;
/// A word is four bytes, so a word index shifts by two bits.
const WORD_SHIFT: i64 = 2;
/// oxc's unary operator codes the table shares (`UnaryOperator::{BitwiseNot,UnaryNegation,LogicalNot}`).
const BITWISE_NOT: u32 = 3;
const UNARY_NEGATION: u32 = 1;
const LOGICAL_NOT: u32 = 2;

impl Body<'_> {
    /// The function object handle for `function`.
    pub(super) fn load_function<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, function: u32) -> Value {
        let address = data_addr(module, builder, self.declared.funcs);
        let offset = i64::from(WORD_BYTES * function);
        let address = builder.ins().iadd_imm_s(address, offset);
        builder.ins().load(types::I32, ir::MemFlagsData::trusted(), address, 0)
    }

    /// The string handle for constant `index`.
    pub(super) fn load_string<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, index: u32) -> Value {
        let address = data_addr(module, builder, self.declared.strings);
        let address = builder.ins().iadd_imm_s(address, i64::from(WORD_BYTES * index));
        builder.ins().load(types::I32, ir::MemFlagsData::trusted(), address, 0)
    }

    pub(super) fn make_object<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable]) -> Result<(), String> {
        let bytes = builder.ins().iconst(types::I32, i64::from(self.plan.object_bytes));
        let handle = self.new_object(module, builder, bytes);
        let arena = self.declared.arena.expect("an object has an arena");
        let kind = builder.ins().iconst(types::I32, KIND_OBJECT);
        store_word(module, builder, arena, handle, KIND_WORD, kind);
        self.define(builder, registers, ins.result_register(), handle);
        Ok(())
    }

    pub(super) fn define_field<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable]) -> Result<(), String> {
        let offset = self.plan.field_offset(ins.atom_index()).expect("the layout has the field");
        let object = builder.use_var(registers[usize::from(ins.b())]);
        let value = builder.use_var(registers[usize::from(ins.a())]);
        let arena = self.declared.arena.expect("an object has an arena");
        store_word(module, builder, arena, object, offset, value);
        Ok(())
    }

    pub(super) fn make_array<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable]) -> Result<(), String> {
        let length = builder.ins().iconst(types::I32, i64::from(ins.imm()));
        let handle = self.new_array(module, builder, length);
        self.define(builder, registers, ins.result_register(), handle);
        Ok(())
    }

    pub(super) fn load_index<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable]) -> Result<(), String> {
        let array = builder.use_var(registers[usize::from(ins.b())]);
        let index = builder.use_var(registers[usize::from(ins.c())]);
        let address = element_address(module, builder, self.declared.arena.expect("an array has an arena"), array, index);
        let value = builder.ins().load(types::I32, ir::MemFlagsData::trusted(), address, 0);
        self.define(builder, registers, ins.result_register(), value);
        Ok(())
    }

    pub(super) fn store_index<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable]) -> Result<(), String> {
        let (value, index) = if ins.op() == Op::DefineArrayElement { (builder.use_var(registers[usize::from(ins.a())]), builder.ins().iconst(types::I32, i64::from(ins.imm()))) } else { (builder.use_var(registers[usize::from(ins.a())]), builder.use_var(registers[usize::from(ins.c())])) };
        let array = builder.use_var(registers[usize::from(ins.b())]);
        let address = element_address(module, builder, self.declared.arena.expect("an array has an arena"), array, index);
        builder.ins().store(ir::MemFlagsData::trusted(), value, address, 0);
        Ok(())
    }

    pub(super) fn environment<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable]) {
        let (slot, load) = match ins.op() {
            Op::LoadCapture => (ins.capture_slot(), true),
            Op::StoreCapture => (ins.capture_slot(), false),
            Op::LoadEnvLocal => (ins.local_slot() as u16, true),
            _ => (ins.local_slot() as u16, false),
        };
        let script = matches!(ins.op(), Op::LoadCapture | Op::StoreCapture) || self.id == 0;
        let atom = script.then(|| self.plan.env_atom(u32::from(slot))).flatten();
        if load {
            let value = match atom {
                Some(atom) => self.load_global(module, builder, atom),
                None => {
                    let address = data_addr(module, builder, self.declared.env);
                    let address = builder.ins().iadd_imm_s(address, i64::from(WORD_BYTES * (u32::from(slot) + 1)));
                    builder.ins().load(types::I32, ir::MemFlagsData::trusted(), address, 0)
                }
            };
            self.define(builder, registers, ins.result_register(), value);
        } else {
            let value = builder.use_var(registers[usize::from(ins.a())]);
            match atom {
                Some(atom) => self.store_global(module, builder, atom, value),
                None => {
                    let address = data_addr(module, builder, self.declared.env);
                    let address = builder.ins().iadd_imm_s(address, i64::from(WORD_BYTES * (u32::from(slot) + 1)));
                    builder.ins().store(ir::MemFlagsData::trusted(), value, address, 0);
                }
            }
        }
    }

    pub(super) fn increment(&self, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable]) -> Result<(), String> {
        let value = builder.use_var(registers[usize::from(ins.b())]);
        let one = builder.ins().iconst(types::I32, 1);
        let decremented = ins.boolean_flag().unwrap_or(false);
        let result = if decremented { builder.ins().isub(value, one) } else { builder.ins().iadd(value, one) };
        self.define(builder, registers, ins.result_register(), result);
        Ok(())
    }

    pub(super) fn unary<M: Module>(&self, _module: &mut M, builder: &mut FunctionBuilder, ins: WideInstruction, registers: &[Variable]) -> Result<(), String> {
        let value = builder.use_var(registers[usize::from(ins.b())]);
        if let Some((index, negated)) = quench_runtime::bytecode::typeof_test(ins.imm()) {
            let result = self.typeof_test(builder, value, index, negated);
            self.define(builder, registers, ins.result_register(), result);
            return Ok(());
        }
        let result = match ins.imm() {
            BITWISE_NOT => builder.ins().bxor_imm_s(value, -1),
            UNARY_NEGATION => builder.ins().ineg(value),
            LOGICAL_NOT => {
                let zero = builder.ins().iconst(types::I32, 0);
                let null = builder.ins().iconst(types::I32, i64::from(super::super::plan::NULL));
                let is_zero = builder.ins().icmp(IntCC::Equal, value, zero);
                let is_null = builder.ins().icmp(IntCC::Equal, value, null);
                let falsey = builder.ins().bor(is_zero, is_null);
                builder.ins().uextend(types::I32, falsey)
            }
            _ => value,
        };
        self.define(builder, registers, ins.result_register(), result);
        Ok(())
    }

    /// `typeof value` tested against `TYPEOF_NAMES[index]`, negated where the operator says so.
    fn typeof_test(&self, builder: &mut FunctionBuilder, value: Value, index: usize, negated: bool) -> Value {
        use quench_runtime::bytecode::TYPEOF_NAMES;
        let name = TYPEOF_NAMES.get(index).copied().unwrap_or("undefined");
        let null = builder.ins().iconst(types::I32, i64::from(super::super::plan::NULL));
        let is_null = builder.ins().icmp(IntCC::Equal, value, null);
        let null_name = TYPEOF_NAMES.iter().position(|candidate| *candidate == "undefined").unwrap_or(0) == index;
        let matches = if name == "undefined" {
            is_null
        } else {
            let zero = builder.ins().iconst(types::I32, 0);
            let non_null = builder.ins().icmp(IntCC::NotEqual, value, null);
            let non_zero = builder.ins().icmp(IntCC::NotEqual, value, zero);
            let _ = (null_name, non_zero);
            non_null
        };
        let result = if negated { builder.ins().bxor_imm_s(matches, 1) } else { matches };
        builder.ins().uextend(types::I32, result)
    }

    pub(super) fn abort<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder) {
        let abort = module.declare_func_in_func(self.declared.abort, builder.func);
        builder.ins().call(abort, &[]);
    }

    /// Writes the string handle's bytes and its trailing newline.
    pub(super) fn print_string<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, handle: Value) {
        let length_address = self.object_address(builder, handle, LENGTH_WORD);
        let length = builder.ins().load(types::I32, ir::MemFlagsData::trusted(), length_address, 0);
        let length = builder.ins().iadd_imm_s(length, i64::from(BYTE));
        let pointer = module.target_config().pointer_type();
        let length = if pointer == types::I32 { length } else { builder.ins().uextend(pointer, length) };
        let address = self.object_address(builder, handle, FIRST_FIELD_WORD);
        let stdout = builder.ins().iconst(types::I32, i64::from(STDOUT));
        let write = module.declare_func_in_func(self.declared.write.expect("a print has write"), builder.func);
        builder.ins().call(write, &[stdout, address, length]);
    }

    /// Allocates the function objects, prototypes and constant strings before the entry runs.
    pub(super) fn startup<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder) -> Result<(), String> {
        self.startup_functions(module, builder)?;
        self.startup_strings(module, builder)
    }

    fn startup_functions<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder) -> Result<(), String> {
        let bytes = builder.ins().iconst(types::I32, i64::from(self.plan.object_bytes));
        let prototype = self.program.atoms.iter().position(|name| name == "prototype").map(|atom| atom as u32);
        for function in 0..self.plan.functions.len() as u32 {
            let handle = self.new_object(module, builder, bytes);
            let kind = builder.ins().iconst(types::I32, i64::from(function));
            store_word(module, builder, self.declared.arena.expect("startup has an arena"), handle, KIND_WORD, kind);
            store_handle(module, builder, self.declared.funcs, function, handle);
            let object = self.new_object(module, builder, bytes);
            if let Some(offset) = prototype.and_then(|atom| self.plan.field_offset(atom)) {
                store_word(module, builder, self.declared.arena.expect("startup has an arena"), handle, offset, object);
            }
        }
        Ok(())
    }

    fn startup_strings<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder) -> Result<(), String> {
        for (index, constant) in self.program.constants.iter().enumerate() {
            let Constant::String(text) = constant else {
                continue;
            };
            let bytes = FIRST_FIELD_WORD + WORD_BYTES * ((text.len() as u32 + 1).div_ceil(WORD_BYTES));
            let size = builder.ins().iconst(types::I32, i64::from(bytes));
            let handle = self.new_object(module, builder, size);
            let arena = self.declared.arena.expect("startup has an arena");
            let kind = builder.ins().iconst(types::I32, KIND_STRING);
            store_word(module, builder, arena, handle, KIND_WORD, kind);
            let length = builder.ins().iconst(types::I32, text.len() as i64);
            store_word(module, builder, arena, handle, LENGTH_WORD, length);
            for (offset, byte) in text.bytes().chain(*b"\n").enumerate() {
                let address = self.object_address(builder, handle, FIRST_FIELD_WORD + offset as u32);
                let byte = builder.ins().iconst(types::I8, i64::from(byte));
                builder.ins().store(ir::MemFlagsData::trusted(), byte, address, 0);
            }
            store_handle(module, builder, self.declared.strings, index as u32, handle);
        }
        Ok(())
    }

    /// Allocates a zeroed object of the uniform layout.
    pub(super) fn new_object<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, bytes: Value) -> Value {
        let cursor = super::memory::load_i32(module, builder, self.declared.cursor.expect("an allocation has a cursor"));
        let next = builder.ins().iadd(cursor, bytes);
        super::memory::store_i32(module, builder, self.declared.cursor.expect("an allocation has a cursor"), next);
        let address = self.object_address(builder, cursor, 0);
        let zero = builder.ins().iconst(types::I32, 0);
        let memset = module.declare_func_in_func(self.declared.memset, builder.func);
        builder.ins().call(memset, &[address, zero, bytes]);
        cursor
    }

    /// Allocates a zeroed array header and elements.
    pub(super) fn new_array<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, length: Value) -> Value {
        let elements = builder.ins().ishl_imm_s(length, WORD_SHIFT);
        let bytes = builder.ins().iadd_imm_s(elements, i64::from(FIRST_FIELD_WORD));
        let handle = self.new_object(module, builder, bytes);
        let arena = self.declared.arena.expect("an array has an arena");
        let kind = builder.ins().iconst(types::I32, KIND_ARRAY);
        store_word(module, builder, arena, handle, KIND_WORD, kind);
        store_word(module, builder, arena, handle, LENGTH_WORD, length);
        handle
    }
}

fn element_address<M: Module>(module: &mut M, builder: &mut FunctionBuilder, arena: DataId, array: Value, index: Value) -> Value {
    let base = object_address(module, builder, arena, array, FIRST_FIELD_WORD);
    let offset = builder.ins().ishl_imm_s(index, WORD_SHIFT);
    let pointer = module.target_config().pointer_type();
    let offset = if pointer == types::I32 { offset } else { builder.ins().uextend(pointer, offset) };
    builder.ins().iadd(base, offset)
}

fn store_word<M: Module>(module: &mut M, builder: &mut FunctionBuilder, arena: DataId, handle: Value, offset: u32, value: Value) {
    let address = object_address(module, builder, arena, handle, offset);
    builder.ins().store(ir::MemFlagsData::trusted(), value, address, 0);
}

fn store_handle<M: Module>(module: &mut M, builder: &mut FunctionBuilder, table: DataId, index: u32, value: Value) {
    let address = data_addr(module, builder, table);
    let address = builder.ins().iadd_imm_s(address, i64::from(WORD_BYTES * index));
    builder.ins().store(ir::MemFlagsData::trusted(), value, address, 0);
}
