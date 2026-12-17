//! Cranelift IR for an owned body (`ir`). Every value is a word (`i64`): a quoted atom is its word
//! as an immediate, `if` tests the word against nil and false, `let` is a variable, a row is a call
//! of the row helper over a frame of its argument words, and a native body is an indirect call
//! through its table slot (a null slot means it is not compiled yet: the call deoptimizes with the
//! cold fault). A self tail call is a jump to the loop header with the parameters reassigned. A
//! fault from a call branches to `bail`, which returns 0. A `shift` or a call that cannot run
//! natively deoptimizes (`deopt`): it sets the fault flag, so the entry reports the call undone.

use cranelift_codegen::ir::{Block, BlockArg, FuncRef, Function, InstBuilder, MemFlagsData, StackSlotData, StackSlotKind, Value, condcodes::IntCC, types};
use cranelift_codegen::isa::TargetFrontendConfig;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};

use super::entry;
use super::helpers::{COLD_FAULT, FAULT, FAULT_OFFSET, WORD_BYTES};
use super::ir::{Body, Callee, Ir};
use crate::heap::{FALSE_SYM, TRUE_SYM};
use crate::repr::word::Boxed;

/// `log2` of a word's alignment (for stack slots).
const WORD_ALIGN_SHIFT: u8 = 3;

/// What a body's code calls: the row helper, and the address of the table of native bodies'
/// entry points (one word per slot).
pub struct Refs {
    pub row: FuncRef,
    pub slots: usize,
}

/// The emitter's state for one body.
pub struct Emit<'f, 'r> {
    pub fb: FunctionBuilder<'f>,
    pub refs: &'r Refs,
    pub ctx: Value,
    pub vars: Vec<Variable>,
    pub arity: usize,
    pub header: Block,
    pub bail: Block,
    pub nil: u64,
    pub falsy: u64,
}

/// Defines `func` as the body `(ctx, words...) -> word`.
pub fn define(func: &mut Function, fcx: &mut FunctionBuilderContext, config: TargetFrontendConfig, refs: &Refs, body: &Body) {
    let mut fb = FunctionBuilder::new(func, fcx);
    let entry = fb.create_block();
    fb.append_block_params_for_function_params(entry);
    fb.switch_to_block(entry);
    let block_params = fb.block_params(entry).to_vec();
    let (header, bail) = (fb.create_block(), fb.create_block());
    let vars: Vec<Variable> = (0..body.vars).map(|_| fb.declare_var(types::I64)).collect();
    for (i, &var) in vars.iter().take(body.arity).enumerate() {
        fb.def_var(var, block_params[i + 1]);
    }
    fb.ins().jump(header, &[]);
    fb.switch_to_block(header);
    let mut em = Emit { fb, refs, ctx: block_params[0], vars, arity: body.arity, header, bail, nil: body.nil, falsy: body.falsy };
    em.tail(&body.root);
    em.fb.switch_to_block(bail);
    let zero = em.fb.ins().iconst(types::I64, 0);
    em.fb.ins().return_(&[zero]);
    em.fb.seal_all_blocks();
    em.fb.finalize(config);
}

impl Emit<'_, '_> {
    pub fn konst(&mut self, bits: u64) -> Value {
        self.fb.ins().iconst(types::I64, bits as i64)
    }

    /// Emits `ir` in tail position: every path ends in a return or a jump.
    fn tail(&mut self, ir: &Ir) {
        match ir {
            Ir::If(c, t, e) => self.branches(c, t, e, None),
            Ir::Let(binds, body) => {
                self.bind(binds);
                self.tail(body);
            }
            Ir::Loop(args) => self.loop_back(args),
            Ir::Deopt => {
                let v = self.deopt();
                self.fb.ins().return_(&[v]);
            }
            _ => {
                let v = self.value(ir);
                self.fb.ins().return_(&[v]);
            }
        }
    }

    /// Emits `ir` for its word.
    pub fn value(&mut self, ir: &Ir) -> Value {
        match ir {
            Ir::Word(bits) => self.konst(*bits),
            Ir::Var(v) => self.fb.use_var(self.vars[*v as usize]),
            Ir::If(c, t, e) => {
                let join = self.fb.create_block();
                self.fb.append_block_param(join, types::I64);
                self.branches(c, t, e, Some(join));
                self.fb.switch_to_block(join);
                self.fb.block_params(join)[0]
            }
            Ir::Let(binds, body) => {
                self.bind(binds);
                self.value(body)
            }
            Ir::Loop(_) | Ir::Deopt => self.deopt(),
            Ir::Call(callee, args) => self.call(callee, args),
        }
    }

    /// `if`: branches on the test, each branch in tail position (`join` None) or jumping to `join`
    /// with its value.
    fn branches(&mut self, c: &Ir, t: &Ir, e: &Ir, join: Option<Block>) {
        let test = self.truth(c);
        let (then_block, else_block) = (self.fb.create_block(), self.fb.create_block());
        self.fb.ins().brif(test, then_block, &[], else_block, &[]);
        for (block, branch) in [(then_block, t), (else_block, e)] {
            self.fb.switch_to_block(block);
            match join {
                Some(j) => {
                    let v = self.value(branch);
                    self.fb.ins().jump(j, &[BlockArg::Value(v)]);
                }
                None => self.tail(branch),
            }
        }
    }

    /// The truth of `c` as an `i8`: neither nil nor false.
    fn truth(&mut self, c: &Ir) -> Value {
        let v = self.value(c);
        let nil = self.konst(self.nil);
        let falsy = self.konst(self.falsy);
        let not_nil = self.fb.ins().icmp(IntCC::NotEqual, v, nil);
        let not_false = self.fb.ins().icmp(IntCC::NotEqual, v, falsy);
        self.fb.ins().band(not_nil, not_false)
    }

    /// Binds each `(var, init)` in order.
    fn bind(&mut self, binds: &[(u32, Ir)]) {
        for (var, init) in binds {
            let v = self.value(init);
            self.fb.def_var(self.vars[*var as usize], v);
        }
    }

    /// A self tail call: the arguments are all evaluated, then the parameters are reassigned.
    fn loop_back(&mut self, args: &[Ir]) {
        let values: Vec<Value> = args.iter().map(|a| self.value(a)).collect();
        for (i, v) in values.into_iter().enumerate().take(self.arity) {
            self.fb.def_var(self.vars[i], v);
        }
        self.fb.ins().jump(self.header, &[]);
    }

    fn call(&mut self, callee: &Callee, args: &[Ir]) -> Value {
        let vals: Vec<Value> = args.iter().map(|a| self.value(a)).collect();
        match *callee {
            Callee::Body { slot, arity } => self.body_call(slot, arity, &vals),
            Callee::Row(word) => self.row_value(word, &vals),
            Callee::Arith(op, word) => self.binary(word, op, vals[0], vals[1]),
            Callee::IsInt(word) => self.is_int(word, vals[0]),
            Callee::IsList(word) => self.is_list(word, vals[0]),
        }
    }

    /// A call of a native body through its table slot. A slot still empty (the body is not
    /// compiled) deoptimizes with the cold fault, which the entry reports as a plain deopt.
    fn body_call(&mut self, slot: usize, arity: usize, vals: &[Value]) -> Value {
        let slot_addr = self.konst((self.refs.slots + slot * WORD_BYTES) as u64);
        let f = self.fb.ins().load(types::I64, MemFlagsData::trusted(), slot_addr, 0);
        let (cold, live) = (self.fb.create_block(), self.fb.create_block());
        self.fb.ins().brif(f, live, &[], cold, &[]);
        self.fb.switch_to_block(cold);
        self.leave(COLD_FAULT);
        self.fb.switch_to_block(live);
        let sig = self.fb.import_signature(entry::body_signature(arity));
        let mut args = vec![self.ctx];
        args.extend_from_slice(vals);
        let inst = self.fb.ins().call_indirect(sig, f, &args);
        let result = self.fb.inst_results(inst)[0];
        self.check_fault(result)
    }

    /// The row at `word` on `vals`, checked for a fault.
    pub fn row_value(&mut self, word: u64, vals: &[Value]) -> Value {
        let r = self.row_call(word, vals);
        self.check_fault(r)
    }

    fn row_call(&mut self, word: u64, vals: &[Value]) -> Value {
        let bytes = vals.len().max(1) * WORD_BYTES;
        let slot = self.fb.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, bytes as u32, WORD_ALIGN_SHIFT));
        let frame = self.fb.ins().stack_addr(types::I64, slot, 0);
        for (i, &v) in vals.iter().enumerate() {
            self.fb.ins().store(MemFlagsData::trusted(), v, frame, (i * WORD_BYTES) as i32);
        }
        let f = self.konst(word);
        let n = self.fb.ins().iconst(types::I64, vals.len() as i64);
        let inst = self.fb.ins().call(self.refs.row, &[self.ctx, f, frame, n]);
        self.fb.inst_results(inst)[0]
    }

    /// Sets the fault flag to `code` and branches to `bail`: every caller returns, and the entry
    /// reports the call undone.
    fn leave(&mut self, code: u64) {
        let v = self.fb.ins().iconst(types::I64, code as i64);
        self.fb.ins().store(MemFlagsData::trusted(), v, self.ctx, FAULT_OFFSET);
        self.fb.ins().jump(self.bail, &[]);
    }

    /// A deoptimization point: continues in a dead block, with a placeholder word.
    fn deopt(&mut self) -> Value {
        self.leave(FAULT);
        let dead = self.fb.create_block();
        self.fb.switch_to_block(dead);
        self.fb.ins().iconst(types::I64, 0)
    }

    /// Continues with `result` when the call did not fault; otherwise branches to `bail`.
    fn check_fault(&mut self, result: Value) -> Value {
        let fault = self.fb.ins().load(types::I64, MemFlagsData::trusted(), self.ctx, FAULT_OFFSET);
        let next = self.fb.create_block();
        self.fb.ins().brif(fault, self.bail, &[], next, &[]);
        self.fb.switch_to_block(next);
        result
    }

    /// The boolean word for `c`: the true or false symbol.
    pub fn truth_word(&mut self, c: Value) -> Value {
        let (t, f) = (self.konst(Boxed::sym(TRUE_SYM).to_bits()), self.konst(Boxed::sym(FALSE_SYM).to_bits()));
        self.fb.ins().select(c, t, f)
    }
}
