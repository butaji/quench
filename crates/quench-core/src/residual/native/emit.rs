//! Cranelift IR for a selected body. Every value is a word (`i64`): a quoted atom is its word as an
//! immediate, `if` tests the word against nil and false, `let` is a variable, a row is a call of
//! the row helper over a frame of its argument words, and a native callee is a direct call. A
//! self tail call is a jump to the loop header with the parameters reassigned. A fault from a
//! call branches to `bail`, which returns 0. A `shift` or a call of a non-native definition
//! deoptimizes (`deopt`): it sets the fault flag, so the entry reports the call undone.

use cranelift_codegen::ir::{Block, BlockArg, FuncRef, Function, InstBuilder, MemFlagsData, StackSlotData, StackSlotKind, Value, condcodes::IntCC, types};
use cranelift_codegen::isa::TargetFrontendConfig;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use rustc_hash::{FxHashMap, FxHashSet};

use super::arith::{BINARY_ARITY, Binary};
use super::helpers::Ctx;
use super::words::{Words, false_bits};

use crate::kernel;

use crate::term::{Node, Sym, T};

/// Bytes per word, and `log2` of a word's alignment (for stack slots).
const WORD_BYTES: i64 = std::mem::size_of::<u64>() as i64;
const WORD_ALIGN_SHIFT: u8 = 3;
/// The byte offset of the fault flag in `Ctx`.
const FAULT_OFFSET: i32 = std::mem::offset_of!(Ctx, fault) as i32;

/// The native definitions a body may call, by name, and the row helper.
pub struct Refs {
    pub row: FuncRef,
    /// The native bodies, by the name they are called by.
    pub bodies: FxHashMap<Sym, FuncRef>,
    /// Every residual definition's name: a call of one that is not in `bodies` deoptimizes.
    pub named: FxHashSet<Sym>,
}

pub struct Body<'a, 'f, 'r> {
    pub words: Words<'a>,
    pub fb: FunctionBuilder<'f>,
    pub refs: &'r Refs,
    /// The function's own name, when it has one: a call of it in tail position loops.
    pub name: Option<Sym>,
    pub arity: usize,
    pub ctx: Value,
    pub params: Vec<Variable>,
    pub header: Block,
    pub bail: Block,
    pub env: Vec<(Sym, Variable)>,
}

/// Defines `func` as the body of `name(params) = body`: `(ctx, words...) -> word`. Returns the
/// words, which the caller keeps for the next definition.
pub fn define<'a>(words: Words<'a>, func: &mut Function, fcx: &mut FunctionBuilderContext, config: TargetFrontendConfig, refs: &Refs, name: Option<Sym>, params: &[Sym], body: T) -> Words<'a> {
    let mut fb = FunctionBuilder::new(func, fcx);
    let entry = fb.create_block();
    fb.append_block_params_for_function_params(entry);
    fb.switch_to_block(entry);
    let block_params = fb.block_params(entry).to_vec();
    let (header, bail) = (fb.create_block(), fb.create_block());
    let mut em = Body { words, fb, refs, name, arity: params.len(), ctx: block_params[0], params: Vec::new(), header, bail, env: Vec::new() };
    for (i, &p) in params.iter().enumerate() {
        let var = em.fresh();
        em.fb.def_var(var, block_params[i + 1]);
        em.params.push(var);
        em.env.push((p, var));
    }
    em.fb.ins().jump(header, &[]);
    em.fb.switch_to_block(header);
    em.tail(body);
    em.fb.switch_to_block(bail);
    let zero = em.fb.ins().iconst(types::I64, 0);
    em.fb.ins().return_(&[zero]);
    em.fb.seal_all_blocks();
    em.fb.finalize(config);
    em.words
}

impl Body<'_, '_, '_> {
    fn fresh(&mut self) -> Variable {
        self.fb.declare_var(types::I64)
    }

    fn lookup(&self, s: Sym) -> Option<Variable> {
        self.env.iter().rev().find(|(v, _)| *v == s).map(|&(_, var)| var)
    }

    pub fn konst(&mut self, bits: u64) -> Value {
        self.fb.ins().iconst(types::I64, bits as i64)
    }

    /// Emits `t` in tail position: every path ends in a return or a jump.
    fn tail(&mut self, t: T) {
        let store = self.words.store;
        match split_form(store, t) {
            Some((s, args)) if store.name(s) == "if" => self.if_branches(args, None),
            Some((s, args)) if store.name(s) == "let" => {
                let depth = self.env.len();
                self.bind_all(args[0]);
                self.tail(args[1]);
                self.env.truncate(depth);
            }
            Some((s, args)) if Some(s) == self.name && args.len() == self.arity => self.self_call(args),
            Some((s, args)) if store.name(s) == "reset" => self.tail(args[0]),
            Some((s, _)) if store.name(s) == "shift" => {
                let v = self.deopt();
                self.fb.ins().return_(&[v]);
            }
            _ => {
                let v = self.value(t);
                self.fb.ins().return_(&[v]);
            }
        }
    }

    /// Emits `t` for its word.
    fn value(&mut self, t: T) -> Value {
        let store = self.words.store;
        match store.node(t) {
            Node::Sym(s) => match self.lookup(*s) {
                Some(var) => self.fb.use_var(var),
                None => self.atom(t),
            },
            Node::List(_) => match split_form(store, t) {
                Some((s, args)) => self.form_value(s, args),
                None => self.atom(t),
            },
            _ => self.atom(t),
        }
    }

    fn atom(&mut self, t: T) -> Value {
        let bits = self.words.atom(t);
        self.konst(bits)
    }

    fn form_value(&mut self, s: Sym, args: &[T]) -> Value {
        match self.words.store.name(s) {
            "quote" => self.atom(args[0]),
            "if" => {
                let join = self.fb.create_block();
                self.fb.append_block_param(join, types::I64);
                self.if_branches(args, Some(join));
                self.fb.switch_to_block(join);
                self.fb.block_params(join)[0]
            }
            "let" => {
                let depth = self.env.len();
                self.bind_all(args[0]);
                let v = self.value(args[1]);
                self.env.truncate(depth);
                v
            }
            "reset" => self.value(args[0]),
            "shift" => self.deopt(),
            _ => self.call(s, args),
        }
    }

    /// `if`: branches on the test, each branch in tail position (`join` None) or jumping to `join`
    /// with its value.
    fn if_branches(&mut self, args: &[T], join: Option<Block>) {
        let c = self.truth(args[0]);
        let (then_block, else_block) = (self.fb.create_block(), self.fb.create_block());
        self.fb.ins().brif(c, then_block, &[], else_block, &[]);
        for (block, branch) in [(then_block, args[1]), (else_block, args[2])] {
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

    /// The truth of `t` as an `i8`: neither nil nor false.
    fn truth(&mut self, t: T) -> Value {
        let v = self.value(t);
        let nil = self.konst(self.words.nil_bits());
        let falsy = self.konst(false_bits());
        let not_nil = self.fb.ins().icmp(IntCC::NotEqual, v, nil);
        let not_false = self.fb.ins().icmp(IntCC::NotEqual, v, falsy);
        self.fb.ins().band(not_nil, not_false)
    }

    /// Binds each `(name init)` of `bindings` in turn, as fresh variables.
    fn bind_all(&mut self, bindings: T) {
        let store = self.words.store;
        for &pair in store.items(bindings).unwrap_or(&[]) {
            let Some(&[name, init]) = store.items(pair) else { unreachable!("checked: a binding is a pair") };
            let v = self.value(init);
            let var = self.fresh();
            self.fb.def_var(var, v);
            let Some(s) = store.as_sym(name) else { unreachable!("checked: a binding names a variable") };
            self.env.push((s, var));
        }
    }

    /// A self tail call: the arguments are all evaluated, then the parameters are reassigned.
    fn self_call(&mut self, args: &[T]) {
        let values: Vec<Value> = args.iter().map(|&a| self.value(a)).collect();
        for (var, v) in self.params.clone().into_iter().zip(values) {
            self.fb.def_var(var, v);
        }
        self.fb.ins().jump(self.header, &[]);
    }

    /// A call of a native definition (direct) or of a row (through the row helper).
    fn call(&mut self, s: Sym, args: &[T]) -> Value {
        let vals: Vec<Value> = args.iter().map(|&a| self.value(a)).collect();
        match self.refs.bodies.get(&s).copied() {
            Some(callee) => {
                let mut call_args = vec![self.ctx];
                call_args.extend(vals);
                let inst = self.fb.ins().call(callee, &call_args);
                let result = self.fb.inst_results(inst)[0];
                self.check_fault(result)
            }
            None if self.refs.named.contains(&s) => self.deopt(),
            None => match Binary::of(self.words.store.name(s)) {
                Some(op) if vals.len() == BINARY_ARITY => self.binary(s, op, vals[0], vals[1]),
                _ => self.row_value(s, &vals),
            },
        }
    }

    /// The row `s` on `vals`, checked for a fault.
    pub fn row_value(&mut self, s: Sym, vals: &[Value]) -> Value {
        let r = self.row_call(s, vals);
        self.check_fault(r)
    }

    fn row_call(&mut self, s: Sym, vals: &[Value]) -> Value {
        let Some(word) = kernel::lookup(self.words.store, s).and_then(|p| p.word) else { unreachable!("checked: a row with a word body") };
        let bytes = vals.len().max(1) as i64 * WORD_BYTES;
        let slot = self.fb.create_sized_stack_slot(StackSlotData::new(StackSlotKind::ExplicitSlot, bytes as u32, WORD_ALIGN_SHIFT));
        let frame = self.fb.ins().stack_addr(types::I64, slot, 0);
        for (i, &v) in vals.iter().enumerate() {
            self.fb.ins().store(MemFlagsData::trusted(), v, frame, (i as i64 * WORD_BYTES) as i32);
        }
        let f = self.konst(word as usize as u64);
        let n = self.fb.ins().iconst(types::I64, vals.len() as i64);
        let inst = self.fb.ins().call(self.refs.row, &[self.ctx, f, frame, n]);
        self.fb.inst_results(inst)[0]
    }

    /// A `shift` aborts to the closure path: the fault flag is set, so every caller returns, and
    /// the entry reports the call undone (the rerun performs the abort). Continues in a dead block.
    fn deopt(&mut self) -> Value {
        let one = self.fb.ins().iconst(types::I64, 1);
        self.fb.ins().store(MemFlagsData::trusted(), one, self.ctx, FAULT_OFFSET);
        self.fb.ins().jump(self.bail, &[]);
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
}

/// The head symbol and arguments of a list form, if `t` is one.
fn split_form(store: &crate::term::Store, t: T) -> Option<(Sym, &[T])> {
    let Node::List(items) = store.node(t) else { return None };
    let (&head, args) = items.split_first()?;
    Some((store.as_sym(head)?, args))
}
