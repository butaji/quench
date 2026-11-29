//! Decimal printing for the standalone residual: a constant through `puts`, a value through one
//! non-variadic `write` of a stack buffer. No variadic ABI and no formatting libc.

use cranelift_codegen::ir::{self, InstBuilder, types};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_module::Module;
use quench_runtime::bytecode::{Op, ResidualProgram};
use quench_runtime::staged::{Arguments, DecodeContext, Invocation};

use super::lower::Body;
use super::plan::{Plan, constant};

const BUFFER: i32 = 24;
const NEWLINE: i32 = 10;
const ASCII_ZERO: i32 = 48;
const ASCII_MINUS: i32 = 45;
const TEN: i32 = 10;
const STDOUT: i32 = 1;
const ALIGN_SHIFT: u8 = 4;
const STEP: i64 = -1;

impl Body<'_> {
    pub(super) fn print<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        invocation: Invocation,
        registers: &[Variable],
    ) -> Result<(), String> {
        let constant = match invocation.arguments {
            Arguments::Window { first, .. } => self.const_of(first),
            Arguments::List(_) => None,
        };
        match constant {
            Some(value) => self.print_constant(module, builder, value),
            None => {
                let value = self.argument(builder, invocation, 0, registers);
                self.print_i32(module, builder, value);
            }
        }
        let zero = builder.ins().iconst(types::I32, 0);
        self.define(builder, registers, invocation.result, zero);
        Ok(())
    }

    /// Writes a compile-time `value` through `puts`: no digit loop, no formatting.
    fn print_constant<M: Module>(&self, module: &mut M, builder: &mut FunctionBuilder, value: i32) {
        let pointer = module.target_config().pointer_type();
        let slot = builder.create_sized_stack_slot(ir::StackSlotData::new(
            ir::StackSlotKind::ExplicitSlot,
            BUFFER as u32,
            ALIGN_SHIFT,
        ));
        let buffer = builder.ins().stack_addr(pointer, slot, 0);
        let end = builder.ins().iadd_imm_s(buffer, i64::from(BUFFER));
        let text = format!("{value}\0").into_bytes();
        let mut cursor = end;
        for byte in text.iter().rev() {
            cursor = builder.ins().iadd_imm_s(cursor, STEP);
            let byte = builder.ins().iconst(types::I8, i64::from(*byte));
            builder
                .ins()
                .store(ir::MemFlagsData::trusted(), byte, cursor, 0);
        }
        let puts = self.declared.puts.expect("a constant print has puts");
        let fref = module.declare_func_in_func(puts, builder.func);
        builder.ins().call(fref, &[cursor]);
    }

    /// Writes `value` in decimal and a newline with one `write`.
    fn print_i32<M: Module>(
        &self,
        module: &mut M,
        builder: &mut FunctionBuilder,
        value: cranelift_codegen::ir::Value,
    ) {
        let (cursor, end, negative, magnitude) = print_setup(module, builder, value);
        let zero_value = builder.ins().iconst(types::I32, 0);
        let zero_block = builder.create_block();
        let digits = builder.create_block();
        let done = builder.create_block();
        let is_zero = builder.ins().icmp(
            cranelift_codegen::ir::condcodes::IntCC::Equal,
            magnitude,
            zero_value,
        );
        builder.ins().brif(is_zero, zero_block, &[], digits, &[]);
        builder.switch_to_block(zero_block);
        builder.seal_block(zero_block);
        push_byte(builder, cursor, ASCII_ZERO);
        builder.ins().jump(done, &[]);
        builder.switch_to_block(digits);
        builder.seal_block(digits);
        self.digits(builder, cursor, magnitude, done);
        builder.switch_to_block(done);
        builder.seal_block(done);
        self.sign(builder, cursor, negative);
        let start = builder.use_var(cursor);
        let length = builder.ins().isub(end, start);
        let stdout = builder.ins().iconst(types::I32, i64::from(STDOUT));
        let write = self.declared.write.expect("print has write");
        let fref = module.declare_func_in_func(write, builder.func);
        builder.ins().call(fref, &[stdout, start, length]);
        let cont = builder.create_block();
        builder.ins().jump(cont, &[]);
        builder.switch_to_block(cont);
        builder.seal_block(cont);
    }

    fn digits(
        &self,
        builder: &mut FunctionBuilder,
        cursor: Variable,
        value: cranelift_codegen::ir::Value,
        done: ir::Block,
    ) {
        let value_var = builder.declare_var(types::I32);
        builder.def_var(value_var, value);
        let header = builder.create_block();
        let body = builder.create_block();
        builder.ins().jump(header, &[]);
        builder.switch_to_block(header);
        let current_value = builder.use_var(value_var);
        let zero = builder.ins().iconst(types::I32, 0);
        let more = builder.ins().icmp(
            cranelift_codegen::ir::condcodes::IntCC::NotEqual,
            current_value,
            zero,
        );
        builder.ins().brif(more, body, &[], done, &[]);
        builder.switch_to_block(body);
        builder.seal_block(body);
        let ten = builder.ins().iconst(types::I32, i64::from(TEN));
        let digit = builder.ins().srem(current_value, ten);
        let next = builder.ins().sdiv(current_value, ten);
        builder.def_var(value_var, next);
        let character = builder.ins().iadd_imm_s(digit, i64::from(ASCII_ZERO));
        let character = builder.ins().ireduce(types::I8, character);
        let current = builder.use_var(cursor);
        let at = builder.ins().iadd_imm_s(current, STEP);
        builder
            .ins()
            .store(ir::MemFlagsData::trusted(), character, at, 0);
        builder.def_var(cursor, at);
        builder.ins().jump(header, &[]);
        builder.seal_block(header);
    }

    fn sign(
        &self,
        builder: &mut FunctionBuilder,
        cursor: Variable,
        negative: cranelift_codegen::ir::Value,
    ) {
        let sign = builder.create_block();
        let cont = builder.create_block();
        builder.ins().brif(negative, sign, &[], cont, &[]);
        builder.switch_to_block(sign);
        builder.seal_block(sign);
        push_byte(builder, cursor, ASCII_MINUS);
        builder.ins().jump(cont, &[]);
        builder.switch_to_block(cont);
        builder.seal_block(cont);
    }
}

/// The stack buffer, cursor, newline and sign/magnitude of an int print.
fn print_setup<M: Module>(
    module: &mut M,
    builder: &mut FunctionBuilder,
    value: cranelift_codegen::ir::Value,
) -> (
    Variable,
    cranelift_codegen::ir::Value,
    cranelift_codegen::ir::Value,
    cranelift_codegen::ir::Value,
) {
    let pointer = module.target_config().pointer_type();
    let slot = builder.create_sized_stack_slot(ir::StackSlotData::new(
        ir::StackSlotKind::ExplicitSlot,
        BUFFER as u32,
        ALIGN_SHIFT,
    ));
    let buffer = builder.ins().stack_addr(pointer, slot, 0);
    let end = builder.ins().iadd_imm_s(buffer, i64::from(BUFFER));
    let cursor = builder.declare_var(pointer);
    let current = builder.ins().iadd_imm_s(end, STEP);
    let newline = builder.ins().iconst(types::I8, i64::from(NEWLINE));
    builder
        .ins()
        .store(ir::MemFlagsData::trusted(), newline, current, 0);
    builder.def_var(cursor, current);
    let zero_value = builder.ins().iconst(types::I32, 0);
    let negative = builder.ins().icmp(
        cranelift_codegen::ir::condcodes::IntCC::SignedLessThan,
        value,
        zero_value,
    );
    let magnitude = builder.ins().isub(zero_value, value);
    let magnitude = builder.ins().select(negative, magnitude, value);
    (cursor, end, negative, magnitude)
}

fn push_byte(builder: &mut FunctionBuilder, cursor: Variable, character: i32) {
    let current = builder.use_var(cursor);
    let at = builder.ins().iadd_imm_s(current, STEP);
    let value = builder.ins().iconst(types::I8, i64::from(character));
    builder
        .ins()
        .store(ir::MemFlagsData::trusted(), value, at, 0);
    builder.def_var(cursor, at);
}

/// Whether a host print call has a compile-time int argument, which `puts` writes without a loop.
pub(super) fn constant_print(program: &ResidualProgram, plan: &Plan) -> bool {
    for id in 0..program.function_count() as u32 {
        let function = program.function(id as usize);
        let mut constants = vec![None; usize::from(function.registers)];
        for (pc, instruction) in function.instructions().enumerate() {
            for register in instruction.written_registers() {
                constants[usize::from(register)] = None;
            }
            match instruction.op() {
                Op::LoadConst => {
                    constants[usize::from(instruction.a())] =
                        constant(program, instruction.constant_index() as u32)
                }
                Op::Move => {
                    constants[usize::from(instruction.a())] =
                        constants[usize::from(instruction.b())]
                }
                Op::Call if plan.functions[id as usize].host(pc as u32).is_some() => {
                    if let Some(invocation) =
                        Invocation::of(instruction, DecodeContext::of(program))
                        && let Arguments::Window { first, .. } = invocation.arguments
                        && constants[usize::from(first)].is_some()
                    {
                        return true;
                    }
                }
                _ => {}
            }
        }
    }
    false
}
