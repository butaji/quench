//! One residual function's Cranelift code (`lower`): a block per reached instruction, its
//! registers as variables of the kind each holds there (`kinds`), and on every edge the
//! widening its target's kinds ask for (an int32 that joins an int53, an integer that joins
//! a Number).
use super::kinds::{self, Context, FunctionKinds, Val, RANK_INT32, RANK_INT53, RANK_NUMBER};
use super::lower::{Edge, Key, Module, Variables, EDGES};
use super::ops::{self, float_condition, int_condition, is_op, Arith};
use oxc_ast::ast::{BinaryOperator as B, UnaryOperator as U};
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_runtime::bytecode::{Op, Operand, OperandKind, WideInstruction};
use quench_runtime::cranelift_codegen::ir::{self, types, InstBuilder};
use quench_runtime::cranelift_frontend::FunctionBuilder;

/// Bytes of the stack slot an argument's length is read from: the length is a 64-bit count.
const LENGTH_SLOT_BYTES: u32 = 8;
/// The alignment of that slot as a power of two: 2^3 bytes, a 64-bit word.
const LENGTH_SLOT_ALIGN_SHIFT: u8 = 3;

/// A value as the code holds it: nothing for a value the build knows, a number of a rank, or
/// an argument's bytes and length (a null pointer for `undefined`).
#[derive(Clone, Copy)]
pub(super) enum Held {
    Known,
    Number(ir::Value, u8),
    Bytes(ir::Value, ir::Value),
}

pub(super) struct Emitter<'a, 'f> {
    pub(super) module: &'a Module<'a>,
    pub(super) data: &'a mut crate::aot::replay::Data,
    pub(super) b: FunctionBuilder<'f>,
    index: u32,
    kinds: &'a FunctionKinds,
    code: Vec<WideInstruction>,
    registers: usize,
    blocks: Vec<Option<ir::Block>>,
    vars: Variables,
    edges: Vec<Option<ir::FuncRef>>,
}

impl<'a, 'f> Emitter<'a, 'f> {
    pub(super) fn new(module: &'a Module<'a>, data: &'a mut crate::aot::replay::Data, mut b: FunctionBuilder<'f>, index: u32,
        kinds: &'a FunctionKinds) -> Result<Self, String> {
        let function = module.program.function(index as usize);
        let code: Vec<WideInstruction> = function.instructions().collect();
        let blocks = kinds.states.iter().map(|state| state.as_ref().map(|_| b.create_block())).collect();
        Ok(Self {
            module, data, b, index, kinds, code, registers: usize::from(function.registers), blocks,
            vars: Variables::new(module.pointer), edges: vec![None; EDGES.len()],
        })
    }

    /// Emits the function and finishes its builder.
    pub(super) fn run(mut self) -> Result<(), String> {
        let entry = self.b.create_block();
        self.b.append_block_params_for_function_params(entry);
        self.b.switch_to_block(entry);
        let params = self.b.block_params(entry).to_vec();
        let mut next = params.into_iter();
        for (slot, kind) in self.kinds.params.clone().iter().enumerate() {
            if let Some(rank) = kind.rank() {
                let value = next.next().ok_or("a parameter without its value")?;
                self.write(slot, kind, Held::Number(value, rank));
            }
        }
        if self.index == self.module.analysis.entry {
            self.edge_call(Edge::IgnoreSigpipe, &[]);
        }
        let first = self.blocks.first().copied().flatten().ok_or("an empty function")?;
        self.b.ins().jump(first, &[]);
        for pc in 0..self.code.len() {
            let Some(block) = self.blocks[pc] else { continue };
            self.b.switch_to_block(block);
            self.order_loop_values(pc)?;
            self.instruction(pc)?;
        }
        self.b.seal_all_blocks();
        self.b.finalize(self.module.frontend);
        Ok(())
    }

    /// At a loop's head, reads its values in the order the loop last defines them, so the
    /// back edge passes them in that order and Cranelift computes each value its successors
    /// read (a step of a counter) after the values that read the old one: the old and new
    /// value then share a register, as in the loop C compiles.
    fn order_loop_values(&mut self, head: usize) -> Result<(), String> {
        let Some(end) = (head..self.code.len()).rev().find(|&at| is_jump(self.code[at]) && self.code[at].jump_target() as usize == head) else {
            return Ok(());
        };
        let state = self.state(head)?;
        let mut order: Vec<(usize, usize)> = (0..state.len()).map(|slot| (self.last_definition(head, end, slot), slot)).collect();
        order.sort_unstable();
        for (_, slot) in order {
            self.read(slot, &state[slot]);
        }
        Ok(())
    }

    /// The last instruction in `head..=end` that defines frame slot `slot`, `head` if none does.
    fn last_definition(&self, head: usize, end: usize, slot: usize) -> usize {
        (head..=end).rev().find(|&at| self.defined_slot(self.code[at]) == Some(slot)).unwrap_or(head)
    }

    /// The frame slot `instruction` writes: its result register, or an environment local.
    fn defined_slot(&self, instruction: WideInstruction) -> Option<usize> {
        match instruction.op() {
            Op::Jump | Op::JumpBinaryFalse | Op::Return => None,
            Op::StoreEnvLocal => Some(self.registers + instruction.local_slot()),
            _ => Some(usize::from(instruction.result_register())),
        }
    }

    fn state(&self, pc: usize) -> Result<Vec<Val>, String> {
        self.kinds.states[pc].clone().ok_or_else(|| "an unreached instruction".into())
    }

    /// The kinds after the instruction at `pc` (`kinds::transfer`).
    fn after(&self, pc: usize) -> Result<Vec<Val>, String> {
        let mut state = self.state(pc)?;
        let cx = Context { program: self.module.program, functions: &self.module.analysis.functions, registers: self.registers };
        kinds::transfer(&cx, pc, self.code[pc], &mut state, &mut Vec::new())?;
        Ok(state)
    }

    fn instruction(&mut self, pc: usize) -> Result<(), String> {
        let state = self.state(pc)?;
        let (instruction, returning) = self.code[pc].split_return();
        let value = match instruction.op() {
            Op::Return => {
                let kind = kinds::register(&state, instruction.register_a())?;
                let held = self.read(usize::from(instruction.register_a()), &kind);
                return self.ret(held);
            }
            Op::Jump => return self.back_jump(pc, instruction.jump_target() as usize),
            Op::JumpBinaryFalse => return self.compare_jump(pc, &state, instruction, pc + 1),
            Op::StoreEnvLocal => {
                let kind = kinds::register(&state, instruction.register_a())?;
                let held = self.read(usize::from(instruction.register_a()), &kind);
                self.write(self.registers + instruction.local_slot(), &kind, held);
                return self.jump(pc, pc + 1);
            }
            Op::Call => self.call(&state, instruction)?,
            _ => self.value(pc, &state, instruction)?,
        };
        if returning {
            return self.ret(value);
        }
        let after = self.after(pc)?;
        let result = usize::from(instruction.result_register());
        self.write(result, &after[result], value);
        self.jump(pc, pc + 1)
    }

    /// Returns `held` from the function: `main` returns the exit status 0.
    fn ret(&mut self, held: Held) -> Result<(), String> {
        if self.index == self.module.analysis.entry {
            let status = self.b.ins().iconst(types::I32, 0);
            self.b.ins().return_(&[status]);
            return Ok(());
        }
        match (self.kinds.returns.rank(), held) {
            (Some(rank), Held::Number(value, from)) => {
                let value = self.widen(value, from, rank);
                self.b.ins().return_(&[value]);
            }
            (Some(_), _) => return Err("a numeric return of a non-number".into()),
            (None, _) => {
                self.b.ins().return_(&[]);
            }
        }
        Ok(())
    }

    /// Goes from the instruction at `from` to `to`, widening what `to`'s kinds widen.
    fn jump(&mut self, from: usize, to: usize) -> Result<(), String> {
        let after = self.after(from)?;
        let target = self.kinds.states.get(to).cloned().flatten().ok_or("a jump to an unreached instruction")?;
        for (slot, (have, want)) in after.iter().zip(&target).enumerate() {
            let (Some(have_rank), Some(want_rank)) = (have.rank(), want.rank()) else { continue };
            if have_rank == want_rank {
                continue;
            }
            if let Held::Number(value, _) = self.read(slot, have) {
                let value = self.widen(value, have_rank, want_rank);
                self.write(slot, want, Held::Number(value, want_rank));
            }
        }
        let block = self.blocks[to].ok_or("a jump to an unreached instruction")?;
        self.b.ins().jump(block, &[]);
        Ok(())
    }

    /// A jump; one back to a loop's test repeats the test here, so the loop runs rotated, its
    /// test at the bottom (`compare_jump`).
    fn back_jump(&mut self, pc: usize, target: usize) -> Result<(), String> {
        let test = self.code[target];
        if target > pc || test.op() != Op::JumpBinaryFalse {
            return self.jump(pc, target);
        }
        let state = self.after(pc)?;
        self.compare_jump(pc, &state, test, target + 1)
    }

    /// A comparison jump from the instruction at `pc`: to `test`'s target where the
    /// comparison fails, else to `on`.
    fn compare_jump(&mut self, pc: usize, state: &[Val], instruction: WideInstruction, on: usize) -> Result<(), String> {
        let (left, left_kind) = self.operand(state, instruction.operand_b())?;
        let (right, right_kind) = self.operand(state, instruction.operand_c())?;
        let operator = instruction.binary_operator_field();
        let rank = ops::comparison(operator, &left_kind, &right_kind)?;
        let (Held::Number(a, ra), Held::Number(c, rc)) = (left, right) else { return Err("a comparison of non-numbers".into()) };
        let (a, c) = (self.widen(a, ra, rank), self.widen(c, rc, rank));
        let holds = self.compare(rank, operator, a, c);
        let (on_block, taken) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(holds, on_block, &[], taken, &[]);
        self.b.switch_to_block(on_block);
        self.jump(pc, on)?;
        self.b.switch_to_block(taken);
        self.jump(pc, instruction.jump_target() as usize)
    }

    /// The condition of comparing `a` and `c`, both of rank `rank`: a float comparison for a
    /// Number, an integer one otherwise.
    fn compare(&mut self, rank: u8, operator: u32, a: ir::Value, c: ir::Value) -> ir::Value {
        if rank == RANK_NUMBER {
            self.b.ins().fcmp(float_condition(operator), a, c)
        } else {
            self.b.ins().icmp(int_condition(operator), a, c)
        }
    }

    /// `value` of rank `from` as rank `to` (never narrower).
    pub(super) fn widen(&mut self, value: ir::Value, from: u8, to: u8) -> ir::Value {
        match (from, to) {
            (a, b) if a == b => value,
            (RANK_INT32, RANK_INT53) => self.b.ins().sextend(types::I64, value),
            (_, _) => self.b.ins().fcvt_from_sint(types::F64, value),
        }
    }

    /// ECMAScript's ToInt32 of `value` of rank `rank`.
    pub(super) fn int32(&mut self, value: ir::Value, rank: u8) -> ir::Value {
        match rank {
            RANK_INT32 => value,
            RANK_INT53 => self.b.ins().ireduce(types::I32, value),
            _ => self.edge_call(Edge::ToInt32, &[value])[0],
        }
    }

    /// Calls the edge row `edge` with `arguments`: its results.
    pub(super) fn edge_call(&mut self, edge: Edge, arguments: &[ir::Value]) -> Vec<ir::Value> {
        let index = edge as usize;
        let callee = match self.edges[index] {
            Some(callee) => callee,
            None => {
                let (_, params, returns) = EDGES[index];
                let name = self.b.func.declare_imported_user_function(ir::UserExternalName::new(NATIVE_FUNCTION_NAMESPACE, index as u32));
                let signature = self.b.import_signature(self.module.signature(params, returns));
                let callee = self.b.import_function(ir::ExtFuncData { name: ir::ExternalName::user(name), signature, colocated: false, patchable: false });
                self.edges[index] = Some(callee);
                callee
            }
        };
        let call = self.b.ins().call(callee, arguments);
        self.b.inst_results(call).to_vec()
    }

    pub(super) fn read(&mut self, slot: usize, kind: &Val) -> Held {
        match kind {
            Val::Argument => {
                let (bytes, length) = (self.vars.get(&mut self.b, Key::Bytes(slot)), self.vars.get(&mut self.b, Key::Length(slot)));
                Held::Bytes(self.b.use_var(bytes), self.b.use_var(length))
            }
            kind => match kind.rank() {
                Some(rank) => {
                    let var = self.vars.get(&mut self.b, Key::Numeric(slot, rank));
                    Held::Number(self.b.use_var(var), rank)
                }
                None => Held::Known,
            },
        }
    }

    pub(super) fn write(&mut self, slot: usize, kind: &Val, held: Held) {
        match (kind, held) {
            (Val::Argument, Held::Bytes(bytes, length)) => {
                let (bytes_var, length_var) = (self.vars.get(&mut self.b, Key::Bytes(slot)), self.vars.get(&mut self.b, Key::Length(slot)));
                self.b.def_var(bytes_var, bytes);
                self.b.def_var(length_var, length);
            }
            (kind, Held::Number(value, from)) => {
                let Some(rank) = kind.rank() else { return };
                let value = self.widen(value, from, rank);
                let var = self.vars.get(&mut self.b, Key::Numeric(slot, rank));
                self.b.def_var(var, value);
            }
            _ => {}
        }
    }

    /// An operand's code and kind: a register's variable, or a constant.
    pub(super) fn operand(&mut self, state: &[Val], operand: Operand) -> Result<(Held, Val), String> {
        let cx = Context { program: self.module.program, functions: &self.module.analysis.functions, registers: self.registers };
        let kind = kinds::operand(&cx, state, operand)?;
        if operand.kind() == Some(OperandKind::Register) {
            let register = usize::from(operand.register_index().ok_or("a register operand without its register")?);
            return Ok((self.read(register, &kind), kind));
        }
        let number = ops::constant_number(&cx, operand);
        Ok((match (&kind, number) {
            (Val::Int32, Some(number)) => Held::Number(self.b.ins().iconst(types::I32, i64::from(number as i32)), RANK_INT32),
            (Val::Number, Some(number)) => Held::Number(self.b.ins().f64const(number), RANK_NUMBER),
            _ => Held::Known,
        }, kind))
    }

    /// The value a non-call instruction defines.
    fn value(&mut self, pc: usize, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        Ok(match instruction.op() {
            Op::LoadConst => self.load_const(instruction),
            Op::LoadEnvLocal => self.load_env_local(state, instruction)?,
            Op::GetField => match self.after(pc)?[usize::from(instruction.result_register())] {
                Val::Int32 => Held::Number(self.edge_call(Edge::ArgumentCount, &[])[0], RANK_INT32),
                _ => Held::Known,
            },
            Op::GetIndex => self.argument(state, instruction)?,
            Op::Move => self.copy(state, instruction)?,
            Op::Unary => self.unary(state, instruction)?,
            Op::IncDec => self.inc_dec(state, instruction)?,
            Op::Binary => self.binary(pc, state, instruction)?,
            _ => Held::Known,
        })
    }

    /// The value of a constant: a number of its kind, or nothing for a value the build knows.
    fn load_const(&mut self, instruction: WideInstruction) -> Held {
        let program = self.module.program;
        match (kinds::constant(program, instruction.constant_index()), program.constants.get(instruction.constant_index())) {
            (Val::Int32, Some(quench_runtime::bytecode::Constant::Number(n))) => Held::Number(self.b.ins().iconst(types::I32, i64::from(*n as i32)), RANK_INT32),
            (Val::Number, Some(quench_runtime::bytecode::Constant::Number(n))) => Held::Number(self.b.ins().f64const(*n), RANK_NUMBER),
            _ => Held::Known,
        }
    }

    /// The value of an environment local, which the frame holds past its registers.
    fn load_env_local(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let slot = self.registers + instruction.local_slot();
        let kind = state.get(slot).cloned().ok_or("an environment local past the frame")?;
        Ok(self.read(slot, &kind))
    }

    /// The value of a register copy.
    fn copy(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let kind = kinds::register(state, instruction.register_b())?;
        Ok(self.read(usize::from(instruction.register_b()), &kind))
    }

    /// The value of `++` or `--`: a step of one in the register's own rank, widened to an int53
    /// or a Number.
    fn inc_dec(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let kind = kinds::register(state, instruction.register_b())?;
        let Held::Number(value, rank) = self.read(usize::from(instruction.register_b()), &kind) else { return Err("an update of a non-number".into()) };
        let step = if instruction.boolean_flag() == Some(true) { -1 } else { 1 };
        let target = if rank == RANK_NUMBER { RANK_NUMBER } else { RANK_INT53 };
        let value = self.widen(value, rank, target);
        let next = if target == RANK_NUMBER {
            let one = self.b.ins().f64const(step as f64);
            self.b.ins().fadd(value, one)
        } else {
            self.b.ins().iadd_imm_s(value, step)
        };
        Ok(Held::Number(next, target))
    }

    /// `process.argv[index]`: the edge row's bytes and length.
    fn argument(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let (Held::Number(index, rank), _) = self.operand(state, instruction.operand_c())? else { return Err("an argument index that is no number".into()) };
        let index = self.widen(index, rank, RANK_NUMBER);
        let pointer = self.module.pointer;
        let slot = self.b.create_sized_stack_slot(ir::StackSlotData::new(ir::StackSlotKind::ExplicitSlot, LENGTH_SLOT_BYTES, LENGTH_SLOT_ALIGN_SHIFT));
        let length_at = self.b.ins().stack_addr(pointer, slot, 0);
        let entry = self.module.entry_path.clone();
        let entry_length = self.b.ins().iconst(pointer, entry.len() as i64);
        let entry = self.data.address(&mut self.b, entry, pointer);
        let bytes = self.edge_call(Edge::Argument, &[index, length_at, entry, entry_length])[0];
        let length = self.b.ins().load(pointer, ir::MemFlagsData::trusted(), length_at, 0);
        Ok(Held::Bytes(bytes, length))
    }

    fn unary(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let kind = kinds::register(state, instruction.register_b())?;
        let held = self.read(usize::from(instruction.register_b()), &kind);
        Ok(match held {
            Held::Bytes(bytes, length) => Held::Number(self.edge_call(Edge::StringNumber, &[bytes, length])[0], RANK_NUMBER),
            Held::Number(value, rank) if instruction.unary_operator() == U::UnaryNegation as u32 => {
                let value = self.widen(value, rank, RANK_NUMBER);
                Held::Number(self.b.ins().fneg(value), RANK_NUMBER)
            }
            held => held,
        })
    }

    /// A numeric binary operator's value, or the operands a string `+` captures (`Key::Piece`).
    fn binary(&mut self, pc: usize, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let (left, _) = self.operand(state, instruction.operand_b())?;
        let (right, _) = self.operand(state, instruction.operand_c())?;
        let (Held::Number(a, ra), Held::Number(c, rc)) = (left, right) else {
            for (side, held) in [(0u8, left), (1u8, right)] {
                self.capture(pc as u32, side, held);
            }
            return Ok(Held::Known);
        };
        let cx = Context { program: self.module.program, functions: &self.module.analysis.functions, registers: self.registers };
        let arith = ops::arith(instruction.binary_operator(), ra, rc, ops::constant_number(&cx, instruction.operand_c())).ok_or("a binary operator")?;
        Ok(self.arith(arith, (a, ra), (c, rc)))
    }

    fn capture(&mut self, pc: u32, side: u8, held: Held) {
        match held {
            Held::Number(value, rank) => {
                let var = self.vars.get(&mut self.b, Key::Piece(pc, side, rank));
                self.b.def_var(var, value);
            }
            Held::Bytes(bytes, length) => {
                let (bytes_var, length_var) = (self.vars.get(&mut self.b, Key::PieceBytes(pc, side)), self.vars.get(&mut self.b, Key::PieceLength(pc, side)));
                self.b.def_var(bytes_var, bytes);
                self.b.def_var(length_var, length);
            }
            Held::Known => {}
        }
    }

    /// The code of a numeric binary operator, by the arithmetic `ops::arith` chose for it.
    fn arith(&mut self, arith: Arith, left: (ir::Value, u8), right: (ir::Value, u8)) -> Held {
        match arith {
            Arith::Bitwise(operator) => self.bitwise(operator, left, right),
            Arith::UnsignedShiftNarrow | Arith::UnsignedShift => self.unsigned_shift(arith, left, right),
            Arith::Integer(operator) => self.integer(operator, left, right),
            Arith::Float(operator) => self.float(operator, left, right),
        }
    }

    /// A bitwise operator on int32s.
    fn bitwise(&mut self, operator: u32, (a, ra): (ir::Value, u8), (c, rc): (ir::Value, u8)) -> Held {
        let (a, c) = (self.int32(a, ra), self.int32(c, rc));
        let ins = self.b.ins();
        Held::Number(match () {
            _ if is_op(operator, B::ShiftLeft) => ins.ishl(a, c),
            _ if is_op(operator, B::ShiftRight) => ins.sshr(a, c),
            _ if is_op(operator, B::BitwiseOR) => ins.bor(a, c),
            _ if is_op(operator, B::BitwiseXOR) => ins.bxor(a, c),
            _ => ins.band(a, c),
        }, RANK_INT32)
    }

    /// `>>>`: a narrow count keeps an int32, any other count leaves an unsigned 32-bit Number.
    fn unsigned_shift(&mut self, arith: Arith, (a, ra): (ir::Value, u8), (c, rc): (ir::Value, u8)) -> Held {
        let (a, c) = (self.int32(a, ra), self.int32(c, rc));
        let shifted = self.b.ins().ushr(a, c);
        if matches!(arith, Arith::UnsignedShiftNarrow) {
            return Held::Number(shifted, RANK_INT32);
        }
        let wide = self.b.ins().uextend(types::I64, shifted);
        Held::Number(self.b.ins().fcvt_from_sint(types::F64, wide), RANK_NUMBER)
    }

    /// A sum or difference of int32s, as an int53.
    fn integer(&mut self, operator: u32, (a, ra): (ir::Value, u8), (c, rc): (ir::Value, u8)) -> Held {
        let (a, c) = (self.widen(a, ra, RANK_INT53), self.widen(c, rc, RANK_INT53));
        let sum = if is_op(operator, B::Addition) { self.b.ins().iadd(a, c) } else { self.b.ins().isub(a, c) };
        Held::Number(sum, RANK_INT53)
    }

    /// A binary64 arithmetic operator.
    fn float(&mut self, operator: u32, (a, ra): (ir::Value, u8), (c, rc): (ir::Value, u8)) -> Held {
        let (a, c) = (self.widen(a, ra, RANK_NUMBER), self.widen(c, rc, RANK_NUMBER));
        let ins = self.b.ins();
        Held::Number(match () {
            _ if is_op(operator, B::Addition) => ins.fadd(a, c),
            _ if is_op(operator, B::Subtraction) => ins.fsub(a, c),
            _ if is_op(operator, B::Multiplication) => ins.fmul(a, c),
            _ => ins.fdiv(a, c),
        }, RANK_NUMBER)
    }

    fn call(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let window = instruction.call_window();
        match kinds::register(state, instruction.register_b())? {
            Val::Log => {
                for at in 0..window.count {
                    if at > 0 {
                        self.edge_call(Edge::LineSpace, &[]);
                    }
                    let slot = usize::from(window.base + at);
                    let kind = kinds::register(state, window.base + at)?;
                    super::print::print(self, slot, &kind)?;
                }
                self.edge_call(Edge::LineEnd, &[]);
                Ok(Held::Known)
            }
            Val::Closure(function) => self.call_closure(state, function, window),
            callee => Err(format!("a call of {callee:?}")),
        }
    }

    fn call_closure(&mut self, state: &[Val], function: u32, window: quench_runtime::bytecode::RegisterWindow) -> Result<Held, String> {
        let callee_kinds = self.module.analysis.functions.get(function as usize).and_then(Option::as_ref).ok_or("a call of an unreached function")?;
        let (index, signature) = self.module.declared.get(function as usize).cloned().flatten().ok_or("a call of an undeclared function")?;
        let mut arguments = Vec::new();
        for (at, param) in callee_kinds.params.iter().enumerate() {
            let Some(rank) = param.rank() else { continue };
            let held = match window.count > at as u16 {
                true => { let kind = kinds::register(state, window.base + at as u16)?; self.read(usize::from(window.base) + at, &kind) }
                false => Held::Known,
            };
            let Held::Number(value, from) = held else { return Err("a numeric parameter passed a non-number".into()) };
            arguments.push(self.widen(value, from, rank));
        }
        let name = self.b.func.declare_imported_user_function(ir::UserExternalName::new(NATIVE_FUNCTION_NAMESPACE, index));
        let signature = self.b.import_signature(signature);
        let callee = self.b.import_function(ir::ExtFuncData { name: ir::ExternalName::user(name), signature, colocated: true, patchable: false });
        let call = self.b.ins().call(callee, &arguments);
        Ok(match (callee_kinds.returns.rank(), self.b.inst_results(call).first().copied()) {
            (Some(rank), Some(value)) => Held::Number(value, rank),
            _ => Held::Known,
        })
    }

    pub(super) fn text(&mut self, text: &str) {
        let pointer = self.module.pointer;
        let length = self.b.ins().iconst(pointer, text.len() as i64);
        let bytes = self.data.address(&mut self.b, text.as_bytes().to_vec(), pointer);
        self.edge_call(Edge::LineText, &[bytes, length]);
    }

    pub(super) fn piece(&mut self, key: Key) -> ir::Value {
        let var = self.vars.get(&mut self.b, key);
        self.b.use_var(var)
    }
}

/// Whether `instruction` jumps to a target.
fn is_jump(instruction: WideInstruction) -> bool {
    matches!(instruction.op(), Op::Jump | Op::JumpBinaryFalse)
}
