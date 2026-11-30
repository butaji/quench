//! One residual function's Cranelift code (`lower`): a block per reached instruction, its
//! registers as variables of the kind each holds there (`kinds`), and on every edge the
//! widening its target's kinds ask for (an int32 that joins an int53, an integer that joins
//! a Number).
use super::kinds::{self, Context, FunctionKinds, Val, RANK_INT32, RANK_INT53, RANK_NUMBER};
use super::lower::{Edge, Key, Module, Variables, EDGES};
use super::ops::{self, float_condition, int_condition};
use oxc_ast::ast::UnaryOperator as U;
use quench_layers::engine::NATIVE_FUNCTION_NAMESPACE;
use quench_runtime::bytecode::{Op, Operand, OperandKind, WideInstruction};
use quench_runtime::cranelift_codegen::ir::{self, types, InstBuilder};
use quench_runtime::cranelift_frontend::FunctionBuilder;

/// A value as the code holds it: nothing for a value the build knows, a number of a rank, or
/// an argument's bytes and length (a null pointer for `undefined`).
#[derive(Clone, Copy)]
pub(super) enum Held {
    Known,
    Number(ir::Value, u8),
    Bytes(ir::Value, ir::Value),
    /// An object's address, or 0 for `null`.
    Pointer(ir::Value),
    /// A boolean byte.
    Boolean(ir::Value),
}

pub(super) struct Emitter<'a, 'f> {
    pub(super) module: &'a Module<'a>,
    pub(super) data: &'a mut crate::aot::replay::Data,
    pub(super) b: &'a mut FunctionBuilder<'f>,
    pub(super) index: u32,
    pub(super) kinds: &'a FunctionKinds,
    code: Vec<WideInstruction>,
    pub(super) registers: usize,
    blocks: Vec<Option<ir::Block>>,
    pub(super) vars: Variables,
    edges: Vec<Option<ir::FuncRef>>,
    /// What `after` hands `kinds::transfer` to gather, which the lowering drops.
    scratch: std::cell::RefCell<kinds::Out>,
}

impl<'a, 'f> Emitter<'a, 'f> {
    pub(super) fn new(module: &'a Module<'a>, data: &'a mut crate::aot::replay::Data, b: &'a mut FunctionBuilder<'f>, index: u32,
        kinds: &'a FunctionKinds) -> Result<Self, String> {
        let bodies = &module.analysis.bodies;
        let code: Vec<WideInstruction> = bodies.code(index).to_vec();
        let leaders = leaders(&code);
        let blocks = kinds.states.iter().zip(&leaders).map(|(state, leader)| (state.is_some() && *leader).then(|| b.create_block())).collect();
        Ok(Self {
            module, data, b, index, kinds, code, registers: bodies.registers(index), blocks,
            vars: Variables::new(module.pointer), edges: vec![None; EDGES.len()],
            scratch: std::cell::RefCell::new(kinds::Out { calls: Vec::new(), facts: module.analysis.facts.clone() }),
        })
    }

    /// Emits the function and finishes its builder.
    pub(super) fn run(mut self) -> Result<(), String> {
        let entry = self.b.create_block();
        self.b.append_block_params_for_function_params(entry);
        self.b.switch_to_block(entry);
        self.parameters(entry)?;
        if self.index == self.module.analysis.entry {
            self.edge_call(Edge::IgnoreSigpipe, &[]);
        }
        if self.kinds.region {
            let mark = self.edge_call(Edge::ArenaMark, &[])[0];
            let var = self.vars.get(self.b, Key::Mark);
            self.b.def_var(var, mark);
        }
        let first = self.blocks.first().copied().flatten().ok_or("an empty function")?;
        self.b.ins().jump(first, &[]);
        for pc in 0..self.code.len() {
            if self.kinds.states[pc].is_none() {
                continue;
            }
            if let Some(block) = self.blocks[pc] {
                self.b.switch_to_block(block);
            }
            self.instruction(pc)?;
        }
        self.b.seal_all_blocks();
        Ok(())
    }

    fn state(&self, pc: usize) -> Result<Vec<Val>, String> {
        self.kinds.states[pc].clone().ok_or_else(|| "an unreached instruction".into())
    }

    /// What `kinds` reads beside an instruction of this function.
    pub(super) fn context(&self) -> Context<'_> {
        let analysis = &self.module.analysis;
        Context { program: self.module.program, bodies: &analysis.bodies, functions: &analysis.functions, registers: self.registers, function: self.index,
            this: &self.kinds.this, facts: &analysis.facts }
    }

    /// The kinds after the instruction at `pc` (`kinds::transfer`).
    pub(super) fn after(&self, pc: usize) -> Result<Vec<Val>, String> {
        let mut state = self.state(pc)?;
        let mut scratch = self.scratch.borrow_mut();
        scratch.calls.clear();
        kinds::transfer(&self.context(), pc, self.code[pc], &mut state, &mut scratch)?;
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
            Op::Jump => return self.jump(pc, instruction.jump_target() as usize),
            Op::JumpFalse | Op::JumpTrue => return self.branch(pc, &state, instruction),
            Op::DefineArrayElement => {
                self.define_element(&state, instruction)?;
                return self.jump(pc, pc + 1);
            }
            Op::JumpBinaryFalse => return self.compare_jump(pc, &state, instruction),
            Op::StoreEnvLocal => {
                self.store_env_local(&state, instruction)?;
                return self.jump(pc, pc + 1);
            }
            Op::InitializeTdz => return self.jump(pc, pc + 1),
            Op::SetThisField | Op::SetField | Op::DefineField => {
                self.store_field(&state, instruction)?;
                return self.jump(pc, pc + 1);
            }
            Op::Call => self.call(pc, &state, instruction)?,
            Op::Construct => self.construct(pc, &state, instruction)?,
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
        if self.kinds.region {
            let var = self.vars.get(self.b, Key::Mark);
            let mark = self.b.use_var(var);
            self.edge_call(Edge::ArenaRelease, &[mark]);
        }
        if self.index == self.module.analysis.entry {
            // The host's line loop runs after the module body, where Node's interface reads on.
            if self.module.runs_readline {
                self.edge_call(Edge::ReadlineRun, &[]);
            }
            let status = self.b.ins().iconst(types::I32, 0);
            self.b.ins().return_(&[status]);
            return Ok(());
        }
        let value = match (self.kinds.returns.rank(), held) {
            (Some(rank), Held::Number(value, from)) => Some(self.widen(value, from, rank)),
            (Some(_), _) => return Err("a numeric return of a non-number".into()),
            (None, Held::Boolean(value)) => Some(value),
            (None, Held::Pointer(value)) if self.kinds.returns.is_pointer() => Some(value),
            (None, _) => None,
        };
        self.b.ins().return_(&value.into_iter().collect::<Vec<_>>());
        Ok(())
    }

    /// Goes from the instruction at `from` to `to`, widening what `to`'s kinds widen.
    pub(super) fn jump(&mut self, from: usize, to: usize) -> Result<(), String> {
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
        // An instruction that only its predecessor reaches goes on in the same block.
        if let Some(block) = self.blocks[to] {
            self.b.ins().jump(block, &[]);
        }
        Ok(())
    }

    /// A comparison jump: to its target where the comparison fails, else on.
    fn compare_jump(&mut self, pc: usize, state: &[Val], instruction: WideInstruction) -> Result<(), String> {
        if let Some(only) = self.decided(pc, instruction) {
            return self.jump(pc, only);
        }
        let (left, left_kind) = self.operand(state, instruction.operand_b())?;
        let (right, right_kind) = self.operand(state, instruction.operand_c())?;
        let operator = instruction.binary_operator_field();
        let rank = ops::comparison(operator, &left_kind, &right_kind)?;
        if rank == ops::RANK_TEXT {
            let (a, a_length) = self.text_bytes(&left, &left_kind)?;
            let (c, c_length) = self.text_bytes(&right, &right_kind)?;
            let equal = self.edge_call(Edge::TextEqual, &[a, a_length, c, c_length])[0];
            let zero = self.b.ins().iconst(types::I8, 0);
            let equal = self.b.ins().icmp(quench_runtime::cranelift_codegen::ir::condcodes::IntCC::NotEqual, equal, zero);
            let equality = [oxc_ast::ast::BinaryOperator::StrictEquality as u32,
                oxc_ast::ast::BinaryOperator::Equality as u32].contains(&operator);
            let holds = if equality { equal } else { self.b.ins().bnot(equal) };
            let (on, taken) = (self.b.create_block(), self.b.create_block());
            self.b.ins().brif(holds, on, &[], taken, &[]);
            self.b.switch_to_block(on);
            self.jump(pc, pc + 1)?;
            self.b.switch_to_block(taken);
            return self.jump(pc, instruction.jump_target() as usize);
        }
        let holds = match (left, right) {
            (Held::Number(a, ra), Held::Number(c, rc)) => {
                let (a, c) = (self.widen(a, ra, rank), self.widen(c, rc, rank));
                self.compare(rank, operator, a, c)
            }
            (Held::Pointer(a), Held::Pointer(c)) => self.b.ins().icmp(int_condition(operator), a, c),
            _ => return Err("a comparison of values of different kinds".into()),
        };
        let (on, taken) = (self.b.create_block(), self.b.create_block());
        self.b.ins().brif(holds, on, &[], taken, &[]);
        self.b.switch_to_block(on);
        self.jump(pc, pc + 1)?;
        self.b.switch_to_block(taken);
        self.jump(pc, instruction.jump_target() as usize)
    }

    /// The one successor a two-way jump at `pc` has where the analysis reaches only it: its test is decided by
    /// what the build knows (a Static input), so it folds to a jump and its operands are not read (Jones: no
    /// residual row computes what the static input determines).
    pub(super) fn decided(&self, pc: usize, instruction: WideInstruction) -> Option<usize> {
        let reached = |to: usize| self.kinds.states.get(to).is_some_and(Option::is_some);
        let (on, taken) = (pc + 1, instruction.jump_target() as usize);
        match (reached(on), reached(taken)) {
            (true, false) => Some(on),
            (false, true) => Some(taken),
            _ => None,
        }
    }

    /// A text operand's bytes and length: the runtime pair, or a known text's data address.
    pub(super) fn text_bytes(&mut self, held: &Held, kind: &Val) -> Result<(ir::Value, ir::Value), String> {
        match (held, kind) {
            (Held::Bytes(bytes, length), _) => Ok((*bytes, *length)),
            (_, Val::Text(text)) => {
                let pointer = self.module.pointer;
                let bytes = self.data.address(self.b, text.as_bytes().to_vec(), pointer);
                let length = self.b.ins().iconst(types::I64, text.len() as i64);
                Ok((bytes, length))
            }
            _ => Err(format!("a text comparison of {kind:?}")),
        }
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
            Val::Argument | Val::Line => {
                let (bytes, length) = (self.vars.get(self.b, Key::Bytes(slot)), self.vars.get(self.b, Key::Length(slot)));
                Held::Bytes(self.b.use_var(bytes), self.b.use_var(length))
            }
            kind if kind.is_pointer() => {
                let var = self.vars.get(self.b, Key::Pointer(slot));
                Held::Pointer(self.b.use_var(var))
            }
            Val::Boolean => {
                let var = self.vars.get(self.b, Key::Boolean(slot));
                Held::Boolean(self.b.use_var(var))
            }
            kind => match kind.rank() {
                Some(rank) => {
                    let var = self.vars.get(self.b, Key::Numeric(slot, rank));
                    Held::Number(self.b.use_var(var), rank)
                }
                None => Held::Known,
            },
        }
    }

    pub(super) fn write(&mut self, slot: usize, kind: &Val, held: Held) {
        match (kind, held) {
            (Val::Argument | Val::Line, Held::Bytes(bytes, length)) => {
                let (bytes_var, length_var) = (self.vars.get(self.b, Key::Bytes(slot)), self.vars.get(self.b, Key::Length(slot)));
                self.b.def_var(bytes_var, bytes);
                self.b.def_var(length_var, length);
            }
            (kind, Held::Number(value, from)) => {
                let Some(rank) = kind.rank() else { return };
                let value = self.widen(value, from, rank);
                let var = self.vars.get(self.b, Key::Numeric(slot, rank));
                self.b.def_var(var, value);
            }
            (kind, Held::Pointer(value)) if kind.is_pointer() => {
                let var = self.vars.get(self.b, Key::Pointer(slot));
                self.b.def_var(var, value);
            }
            (Val::Boolean, Held::Boolean(value)) => {
                let var = self.vars.get(self.b, Key::Boolean(slot));
                self.b.def_var(var, value);
            }
            _ => {}
        }
    }

    /// An operand's code and kind: a register's variable, or a constant.
    pub(super) fn operand(&mut self, state: &[Val], operand: Operand) -> Result<(Held, Val), String> {
        let cx = self.context();
        let kind = kinds::operand(&cx, state, operand)?;
        if operand.kind() == Some(OperandKind::Register) {
            let register = usize::from(operand.register_index().ok_or("a register operand without its register")?);
            return Ok((self.read(register, &kind), kind));
        }
        let number = ops::constant_number(&cx, operand);
        Ok((match (&kind, number) {
            (Val::Int32, Some(number)) => Held::Number(self.b.ins().iconst(types::I32, i64::from(number as i32)), RANK_INT32),
            (Val::Number, Some(number)) => Held::Number(self.b.ins().f64const(number), RANK_NUMBER),
            (Val::Null, _) => self.null(),
            _ => Held::Known,
        }, kind))
    }

    /// The value a non-call instruction defines.
    fn value(&mut self, pc: usize, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        Ok(match instruction.op() {
            Op::LoadConst => self.load_const(instruction),
            Op::LoadEnvLocal => self.load_env_local(state, instruction)?,
            Op::LoadCapture => self.load_capture(pc, state, instruction)?,
            Op::GetField => self.get_field(pc, state, instruction)?,
            Op::GetIndex => self.index(state, instruction)?,
            Op::LoadThis => self.this(),
            Op::MakeArray => self.make_array(pc, instruction),
            Op::StringConcat => { self.string_concat(pc, state, instruction)?; Held::Known }
            Op::Move | Op::Await => self.copy(state, instruction)?,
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
            (Val::Null, _) => self.null(),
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

    /// The value of `++` or `--`: a step of one in the rank of its kind (`ops::inc_dec`).
    fn inc_dec(&mut self, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
        let kind = kinds::register(state, instruction.register_b())?;
        let Held::Number(value, rank) = self.read(usize::from(instruction.register_b()), &kind) else { return Err("an update of a non-number".into()) };
        let step = if instruction.boolean_flag() == Some(true) { -1 } else { 1 };
        let target = ops::inc_dec(state, instruction)?.rank().ok_or("an update of a non-number")?;
        let value = self.widen(value, rank, target);
        let next = if target == RANK_NUMBER {
            let one = self.b.ins().f64const(step as f64);
            self.b.ins().fadd(value, one)
        } else {
            self.b.ins().iadd_imm_s(value, step)
        };
        Ok(Held::Number(next, target))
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
        let (left, left_kind) = self.operand(state, instruction.operand_b())?;
        let (right, right_kind) = self.operand(state, instruction.operand_c())?;
        // A comparison of numbers is a boolean (`ops::binary`).
        if let (Held::Number(..), Held::Number(..), Ok(_)) = (left, right, ops::comparison(instruction.binary_operator(), &left_kind, &right_kind)) {
            return Ok(self.compare_value(instruction.binary_operator(), left, right));
        }
        let (Held::Number(a, ra), Held::Number(c, rc)) = (left, right) else {
            for (side, held) in [(0u8, left), (1u8, right)] {
                self.capture(pc as u32, side, held);
            }
            return Ok(Held::Known);
        };
        let cx = self.context();
        let constants = [ops::constant_number(&cx, instruction.operand_b()), ops::constant_number(&cx, instruction.operand_c())];
        let arith = ops::arith(instruction.binary_operator(), &left_kind, &right_kind, constants).ok_or("a binary operator")?;
        Ok(self.arith(arith, (a, ra), (c, rc)))
    }

    /// A `StringConcat`: each register of the window in order, held where a `+`'s pieces are
    /// held so a host call that takes the string can write them (`readline.prompt`).
    fn string_concat(&mut self, pc: usize, state: &[Val], instruction: WideInstruction) -> Result<(), String> {
        let window = instruction.register_window();
        for at in 0..window.count {
            let kind = kinds::register(state, window.base + at)?;
            let held = self.read(usize::from(window.base + at), &kind);
            self.capture(pc as u32, at as u8, held);
        }
        Ok(())
    }

    fn capture(&mut self, pc: u32, side: u8, held: Held) {
        match held {
            Held::Number(value, rank) => {
                let var = self.vars.get(self.b, Key::Piece(pc, side, rank));
                self.b.def_var(var, value);
            }
            Held::Bytes(bytes, length) => {
                let (bytes_var, length_var) = (self.vars.get(self.b, Key::PieceBytes(pc, side)), self.vars.get(self.b, Key::PieceLength(pc, side)));
                self.b.def_var(bytes_var, bytes);
                self.b.def_var(length_var, length);
            }
            Held::Known | Held::Pointer(_) | Held::Boolean(_) => {}
        }
    }

    fn call(&mut self, pc: usize, state: &[Val], instruction: WideInstruction) -> Result<Held, String> {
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
            Val::Closure(function) => self.call_method(state, function, instruction.register_c(), window),
            Val::Method(atom) => self.dispatch(pc, state, instruction, atom),
            Val::HostFunction(function) => self.host_call(state, instruction, function),
            callee => Err(format!("a call of {callee:?}")),
        }
    }

    pub(super) fn text(&mut self, text: &str) {
        let pointer = self.module.pointer;
        let length = self.b.ins().iconst(pointer, text.len() as i64);
        let bytes = self.data.address(self.b, text.as_bytes().to_vec(), pointer);
        self.edge_call(Edge::LineText, &[bytes, length]);
    }

    pub(super) fn piece(&mut self, key: Key) -> ir::Value {
        let var = self.vars.get(self.b, key);
        self.b.use_var(var)
    }
}

/// Which instructions start a block: the first, and each a jump reaches other than by falling
/// through from an instruction that only falls through.
fn leaders(code: &[WideInstruction]) -> Vec<bool> {
    let mut leaders = vec![false; code.len()];
    if let Some(first) = leaders.first_mut() {
        *first = true;
    }
    for (pc, instruction) in code.iter().enumerate() {
        let mut targets = Vec::new();
        quench_runtime::bytecode::for_each_instruction_successor(pc, *instruction, |next| targets.push(next));
        if targets != [pc + 1] {
            for next in targets.into_iter().filter(|next| *next < code.len()) {
                leaders[next] = true;
            }
        }
    }
    leaders
}
