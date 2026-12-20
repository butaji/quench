//! The expanded QuenchCode forms of a `define` lowered to one Cranelift function. Two representations
//! of a word. `Repr::Word` is the integer subset: every word is an `i64`, `nil` is 0, a comparison is
//! a 0 or 1, and the function returns the value. `Repr::Value` is the VM's `Value`: NaN-boxed words
//! (`crate::value`), the integer and float operators check their operands' tags, `nil`, `true` and
//! `false` are the VM's constants, and the function returns a status with its value (0, or 1 when an
//! operation is outside the subset: a non-number operand, an integer past 48 bits). Forms: literals,
//! variables (parameters, `let`, `set!`), `let`, `do`, `if`, `while`, `return`, the operators
//! `+ - * < <= > >= =` (binary), `break` out of the innermost `while`, calls of the unit's own `define`s (direct calls, by their `FuncId`),
//! and kernel primitives `(prim NAME ARGS...)` (the host's callee table, called through its shim). A
//! `Repr::Value` function takes the VM as its first word, bound to the name `vm`, and its string
//! literals are the Values interned at build time (`Strs`).

use cranelift_codegen::ir::condcodes::{FloatCC, IntCC};
use cranelift_codegen::isa::CallConv;
use cranelift_codegen::ir::{AbiParam, Block, InstBuilder, MemFlagsData, Signature, Value, types};
use cranelift_frontend::{FunctionBuilder, Variable};

use crate::block::{Atom, Blocks, Ref};
use crate::clif::R;
use crate::clif::code::{FuncId, Unit};
use crate::hash::FastMap;
use crate::value as vl;
use crate::vm::abi::{Return, SOME};

/// A `define` of the unit: its function and its arity.
#[derive(Clone, Copy)]
pub struct Callee {
    pub id: FuncId,
    pub arity: usize,
}

/// A kernel primitive the unit calls: its shim, its input words (the receiver included), and how its
/// result comes back.
#[derive(Clone, Copy)]
pub struct Kernel {
    pub id: FuncId,
    pub nargs: usize,
    pub result: Return,
}

/// What a word is: a bare integer, or a tagged `Value` (and the function returns a status with it).
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Repr {
    Word,
    Value,
}

/// The string literals of a unit, interned at build time: each literal's bytes and its Value word.
pub type Strs = FastMap<Vec<u8>, u64>;

/// The state of one function being lowered.
pub struct Lower<'a, 'b, 'f> {
    pub b: &'a mut FunctionBuilder<'b>,
    pub store: &'f Blocks,
    pub unit: &'f Unit,
    pub funcs: &'f FastMap<String, Callee>,
    pub kernels: &'f FastMap<String, Kernel>,
    pub strs: &'f Strs,
    pub repr: Repr,
    /// The VM of a Value function: its first word, passed on to every call.
    vm: Option<Value>,
    /// The variables in scope, innermost last.
    scope: Vec<(String, Variable)>,
    /// Whether the current block takes instructions (false after a `return`, a jump or a branch).
    open: bool,
    /// The block that returns status 1 (Value repr): the target of every failed operation.
    fail: Option<Block>,
    /// The exits of the `while`s being lowered, innermost last: a `break` jumps to the last.
    exits: Vec<Block>,
}

/// The parameters of a `define`: its name, its parameter names and its body forms.
pub struct Define<'f> {
    pub name: &'f str,
    pub params: Vec<&'f str>,
    pub body: &'f [Ref],
}

/// The `define`s among the top-level forms of the store: `(define (name params...) body...)`.
pub fn defines<'f>(store: &'f Blocks, forms: &[Ref]) -> R<Vec<Define<'f>>> {
    let mut out = Vec::new();
    for &f in forms {
        let Some(("define", [head, body @ ..])) = store.form(f) else {
            return Err(format!("qc clif: a top-level form that is not a define: {}", text(store, f)));
        };
        let items = store.list(*head).ok_or("qc clif: define wants (name params...)")?;
        let (&name, params) = items.split_first().ok_or("qc clif: define of ()")?;
        let name = store.sym(name).ok_or("qc clif: a define's name is a symbol")?;
        let params = params.iter().map(|&p| store.sym(p).ok_or("qc clif: a parameter is a symbol")).collect::<Result<Vec<_>, _>>()?;
        out.push(Define { name, params, body });
    }
    Ok(out)
}

fn text(store: &Blocks, r: Ref) -> String {
    let mut s = String::new();
    store.write(r, 0, &mut s);
    s
}

/// The binary operators: the comparisons yield a condition (both its integer and its float form),
/// the arithmetic a word.
#[derive(Clone, Copy)]
enum Op {
    Add,
    Sub,
    Mul,
    Cmp(IntCC, FloatCC),
}

fn op(name: &str) -> Option<Op> {
    Some(match name {
        "+" => Op::Add,
        "-" => Op::Sub,
        "*" => Op::Mul,
        "<" => Op::Cmp(IntCC::SignedLessThan, FloatCC::LessThan),
        "<=" => Op::Cmp(IntCC::SignedLessThanOrEqual, FloatCC::LessThanOrEqual),
        ">" => Op::Cmp(IntCC::SignedGreaterThan, FloatCC::GreaterThan),
        ">=" => Op::Cmp(IntCC::SignedGreaterThanOrEqual, FloatCC::GreaterThanOrEqual),
        "=" => Op::Cmp(IntCC::Equal, FloatCC::Equal),
        _ => return None,
    })
}

/// The words a float is below: every tag at or above `TAG_MIN` is not a float.
const FLOAT_LIMIT: i64 = (vl::TAG_MIN << vl::PAYLOAD_BITS) as i64;
/// The top 16 bits of an integer word (`TAG_INT`), as a mask over the tag.
const INT_TAG: i64 = (vl::TAG_INT << vl::PAYLOAD_BITS) as i64;
/// A payload's shift: the payload sign-extends from `PAYLOAD_BITS`.
const SIGN_SHIFT: i64 = (64 - vl::PAYLOAD_BITS) as i64;

impl<'a, 'b, 'f> Lower<'a, 'b, 'f> {
    pub fn new(
        b: &'a mut FunctionBuilder<'b>,
        store: &'f Blocks,
        unit: &'f Unit,
        funcs: &'f FastMap<String, Callee>,
        kernels: &'f FastMap<String, Kernel>,
        strs: &'f Strs,
        repr: Repr,
    ) -> Self {
        Lower { b, store, unit, funcs, kernels, strs, repr, vm: None, scope: Vec::new(), open: true, fail: None, exits: Vec::new() }
    }

    /// Binds the parameters of `d` to the function's block parameters: for a Value function the VM
    /// comes first, bound to `vm`.
    pub fn params(&mut self, d: &Define<'_>, values: &[Value]) {
        let words = match self.repr {
            Repr::Word => values,
            Repr::Value => {
                let vm = values[0];
                self.vm = Some(vm);
                let var = self.b.declare_var(types::I64);
                self.b.def_var(var, vm);
                self.scope.push(("vm".to_string(), var));
                &values[1..]
            }
        };
        for (name, &v) in d.params.iter().zip(words) {
            let var = self.b.declare_var(types::I64);
            self.b.def_var(var, v);
            self.scope.push(((*name).to_string(), var));
        }
    }

    /// A body in tail position: its forms in order, the last one in tail position (`nil` for none).
    fn body_tail(&mut self, forms: &[Ref]) -> R<()> {
        match forms.split_last() {
            None => {
                let v = self.nil();
                self.ret(v);
                Ok(())
            }
            Some((last, init)) => {
                for &f in init {
                    self.expr(f)?;
                }
                self.tail(*last)
            }
        }
    }

    /// An expression in tail position: it returns from the function. A call of the unit's own
    /// `define` there is a `return_call`, whose callee's status and value are this function's; an
    /// `if`, `let`, `do` or `return` passes the tail on to the forms it leaves.
    fn tail(&mut self, e: Ref) -> R<()> {
        self.ensure_open();
        let store = self.store;
        match store.form(e) {
            Some(("let", [bindings, body @ ..])) => {
                let mark = self.bind(bindings)?;
                let r = self.body_tail(body);
                self.scope.truncate(mark);
                r
            }
            Some(("do", forms)) => self.body_tail(forms),
            Some(("return", [v])) => self.tail(*v),
            Some(("if", [c, then, rest @ ..])) => self.if_tail(*c, *then, rest.first().copied()),
            Some((name, args)) if op(name).is_none() && self.funcs.contains_key(name) => {
                let callee = self.funcs[name];
                if callee.arity != args.len() {
                    return Err(format!("qc clif: {name} takes {} arguments, given {}", callee.arity, args.len()));
                }
                let mut vals: Vec<Value> = self.vm.into_iter().collect();
                for &a in args {
                    vals.push(self.expr(a)?);
                }
                let fref = self.unit.func_ref(callee.id, self.b.func);
                self.b.ins().return_call(fref, &vals);
                self.open = false;
                Ok(())
            }
            _ => {
                let v = self.expr(e)?;
                self.ret(v);
                Ok(())
            }
        }
    }

    /// `if` in tail position: each branch is in tail position.
    fn if_tail(&mut self, c: Ref, then: Ref, other: Option<Ref>) -> R<()> {
        let cond = self.test(c)?;
        let (t, f) = (self.b.create_block(), self.b.create_block());
        self.branch(cond, t, f);
        self.b.switch_to_block(t);
        self.open = true;
        self.tail(then)?;
        self.b.switch_to_block(f);
        self.open = true;
        match other {
            Some(e) => self.tail(e),
            None => {
                let v = self.nil();
                self.ret(v);
                Ok(())
            }
        }
    }

    /// A body: its forms in order, the last one's value (`nil` for none).
    pub fn body(&mut self, forms: &[Ref]) -> R<Value> {
        let mut last = None;
        for &f in forms {
            last = Some(self.expr(f)?);
        }
        match last {
            Some(v) => Ok(v),
            None => Ok(self.nil()),
        }
    }

    /// The function's body in tail position: every path ends in a return (see `tail`).
    pub fn function(&mut self, forms: &[Ref]) -> R<()> {
        self.body_tail(forms)
    }

    /// The function's end: the fail block, when an operation may fail.
    pub fn finish(&mut self) {
        if let Some(f) = self.fail {
            self.b.switch_to_block(f);
            let st = self.b.ins().iconst(types::I64, 1);
            let nil = self.b.ins().iconst(types::I64, vl::NIL_BITS as i64);
            self.b.ins().return_(&[st, nil]);
        }
    }

    /// Returns `v` from the function: its word, or a status 0 with it.
    fn ret(&mut self, v: Value) {
        match self.repr {
            Repr::Word => {
                self.b.ins().return_(&[v]);
            }
            Repr::Value => {
                let ok = self.b.ins().iconst(types::I64, 0);
                self.b.ins().return_(&[ok, v]);
            }
        };
        self.open = false;
    }

    /// The block a failed operation leaves to.
    fn fail_block(&mut self) -> Block {
        match self.fail {
            Some(f) => f,
            None => {
                let f = self.b.create_block();
                self.fail = Some(f);
                f
            }
        }
    }

    /// The value `nil`: 0 as a word, the VM's nil as a Value.
    fn nil(&mut self) -> Value {
        self.ensure_open();
        let bits = match self.repr {
            Repr::Word => 0,
            Repr::Value => vl::NIL_BITS as i64,
        };
        self.b.ins().iconst(types::I64, bits)
    }

    /// A block the next instruction goes into: the current one, or a fresh unreachable one after a
    /// terminator (a `return` in the middle of a body).
    fn ensure_open(&mut self) {
        if !self.open {
            let dead = self.b.create_block();
            self.b.switch_to_block(dead);
            self.open = true;
        }
    }

    fn jump(&mut self, to: Block) {
        if self.open {
            self.b.ins().jump(to, &[]);
            self.open = false;
        }
    }

    fn branch(&mut self, cond: Value, then: Block, other: Block) {
        self.b.ins().brif(cond, then, &[], other, &[]);
        self.open = false;
    }

    /// Continues after a call's status: 0 goes on, anything else leaves to the fail block.
    fn check(&mut self, status: Value) {
        let (bad, ok) = (self.fail_block(), self.b.create_block());
        self.b.ins().brif(status, bad, &[], ok, &[]);
        self.b.switch_to_block(ok);
        self.open = true;
    }

    /// An integer literal as a word of this repr.
    fn int_word(&mut self, i: i64) -> R<Value> {
        let bits = match self.repr {
            Repr::Word => i,
            Repr::Value if vl::Value::int_fits(i) => vl::Value::int(i).0 as i64,
            Repr::Value => return Err(format!("qc clif: the integer {i} is past 48 bits, not in the value subset")),
        };
        Ok(self.b.ins().iconst(types::I64, bits))
    }

    /// An expression as a word.
    pub fn expr(&mut self, e: Ref) -> R<Value> {
        self.ensure_open();
        let store = self.store;
        match store.atom(e) {
            Atom::Int(i) => self.int_word(i),
            Atom::Nil => Ok(self.nil()),
            Atom::Bool(b) => {
                let bits = match self.repr {
                    Repr::Word => i64::from(b),
                    Repr::Value => vl::Value::bool(b).0 as i64,
                };
                Ok(self.b.ins().iconst(types::I64, bits))
            }
            Atom::Float(f) if self.repr == Repr::Value => Ok(self.b.ins().iconst(types::I64, vl::Value::float(f).0 as i64)),
            Atom::Str(s) => match (self.repr, self.strs.get(s)) {
                (Repr::Value, Some(&bits)) => Ok(self.b.ins().iconst(types::I64, bits as i64)),
                (Repr::Value, None) => Err(format!("qc clif: the string {s:?} is not interned")),
                (Repr::Word, _) => Err("qc clif: a string is a value, outside the word subset".into()),
            },
            Atom::Sym(_) => {
                let name = store.sym(e).ok_or("qc clif: a symbol")?;
                match (self.lookup(name), name) {
                    (Ok(var), _) => Ok(self.b.use_var(var)),
                    (Err(_), "nil") => Ok(self.nil()),
                    (Err(_), "true" | "false") if self.repr == Repr::Value => {
                        Ok(self.b.ins().iconst(types::I64, vl::Value::bool(name == "true").0 as i64))
                    }
                    (Err(e), _) => Err(e),
                }
            }
            Atom::Node(_) => self.form(e),
            other => Err(format!("qc clif: no lowering for the atom {other:?}")),
        }
    }

    fn lookup(&self, name: &str) -> R<Variable> {
        self.scope.iter().rev().find(|(n, _)| n == name).map(|(_, v)| *v).ok_or_else(|| format!("qc clif: unbound {name}"))
    }

    fn form(&mut self, e: Ref) -> R<Value> {
        let store = self.store;
        if let Some(datum) = store.quoted(e) {
            return match store.atom(datum) {
                Atom::Str(_) => self.expr(datum),
                _ => Err(format!("qc clif: a quoted datum outside the string subset: {}", text(store, e))),
            };
        }
        let Some((head, args)) = store.form(e) else {
            return Err(format!("qc clif: not a form: {}", text(store, e)));
        };
        match (head, args) {
            ("let", [bindings, body @ ..]) => self.let_form(bindings, body),
            ("do", forms) => self.body(forms),
            ("set!", [name, value]) => {
                let v = self.expr(*value)?;
                let var = self.lookup(store.sym(*name).ok_or("qc clif: set! wants a name")?)?;
                self.b.def_var(var, v);
                Ok(self.nil())
            }
            ("prim", [name, args @ ..]) => self.kernel(*name, args),
            ("if", [c, then, rest @ ..]) => self.if_form(*c, *then, rest.first().copied()),
            ("while", [c, body @ ..]) => self.while_form(*c, body),
            ("break", []) => {
                let exit = *self.exits.last().ok_or("qc clif: break outside a while")?;
                self.jump(exit);
                Ok(self.nil())
            }
            ("return", [v]) => {
                let v = self.expr(*v)?;
                self.ret(v);
                Ok(self.nil())
            }
            (name, [l, r]) if op(name).is_some() => {
                let (l, r) = (self.expr(*l)?, self.expr(*r)?);
                let o = op(name).ok_or("qc clif: an operator")?;
                match self.repr {
                    Repr::Word => Ok(self.word_op(o, l, r)),
                    Repr::Value => Ok(self.value_op(o, l, r)),
                }
            }
            (name, args) => {
                let callee = *self.funcs.get(name).ok_or_else(|| format!("qc clif: no lowering for ({name} ...)"))?;
                if callee.arity != args.len() {
                    return Err(format!("qc clif: {name} takes {} arguments, given {}", callee.arity, args.len()));
                }
                let mut vals: Vec<Value> = self.vm.into_iter().collect();
                for &a in args {
                    vals.push(self.expr(a)?);
                }
                let fref = self.unit.func_ref(callee.id, self.b.func);
                let call = self.b.ins().call(fref, &vals);
                let res = self.b.inst_results(call).to_vec();
                match self.repr {
                    Repr::Word => Ok(res[0]),
                    Repr::Value => {
                        self.check(res[0]);
                        Ok(res[1])
                    }
                }
            }
        }
    }

    /// A kernel primitive's call. Its result: an effect is nil, a word is the word, and a coded
    /// result goes on with its payload on `SOME`; `NONE` and `ERR` leave to the fail block, as a
    /// failed operation does (the caller then runs the operation in its full path).
    fn kernel(&mut self, name: Ref, args: &[Ref]) -> R<Value> {
        let store = self.store;
        let name = store.sym(name).ok_or("qc clif: prim wants a name")?;
        if self.repr == Repr::Word {
            return Err(format!("qc clif: kernel prim {name} is outside the word subset"));
        }
        let k = *self.kernels.get(name).ok_or_else(|| format!("qc clif: no kernel prim {name}"))?;
        if k.nargs != args.len() {
            return Err(format!("qc clif: prim {name} takes {} inputs, given {}", k.nargs, args.len()));
        }
        let vals = args.iter().map(|&a| self.expr(a)).collect::<R<Vec<_>>>()?;
        let fref = self.unit.func_ref(k.id, self.b.func);
        let call = self.b.ins().call(fref, &vals);
        let res = self.b.inst_results(call).to_vec();
        match k.result {
            Return::Effect => Ok(self.nil()),
            Return::Word => Ok(res[0]),
            Return::Coded => {
                let (ok, bad) = (self.b.create_block(), self.fail_block());
                let some = self.b.ins().icmp_imm_s(IntCC::Equal, res[0], SOME as i64);
                self.b.ins().brif(some, ok, &[], bad, &[]);
                self.b.switch_to_block(ok);
                self.open = true;
                Ok(res[1])
            }
        }
    }

    /// A word operator: plain machine arithmetic on the words.
    fn word_op(&mut self, o: Op, l: Value, r: Value) -> Value {
        match o {
            Op::Add => self.b.ins().iadd(l, r),
            Op::Sub => self.b.ins().isub(l, r),
            Op::Mul => self.b.ins().imul(l, r),
            Op::Cmp(cc, _) => {
                let c = self.b.ins().icmp(cc, l, r);
                self.b.ins().uextend(types::I64, c)
            }
        }
    }

    /// The payload of an integer word, sign-extended from the payload's bits.
    fn unbox(&mut self, w: Value) -> Value {
        let s = self.b.ins().ishl_imm_s(w, SIGN_SHIFT);
        self.b.ins().sshr_imm_s(s, SIGN_SHIFT)
    }

    /// A binary operator on two Values. Two integers: the operator on their payloads; an arithmetic
    /// result must fit 48 bits, or the operation fails. Two floats: the float operator. Anything else
    /// (a mixed pair, a non-number) fails. The result is a Value word, merged through a variable.
    fn value_op(&mut self, o: Op, l: Value, r: Value) -> Value {
        let out = self.b.declare_var(types::I64);
        let (int_bb, not_int, float_bb, done) = (self.b.create_block(), self.b.create_block(), self.b.create_block(), self.b.create_block());
        let both = self.b.ins().band(l, r);
        let tags = self.b.ins().band_imm_s(both, !vl::PAYLOAD_MASK as i64);
        let both_int = self.b.ins().icmp_imm_s(IntCC::Equal, tags, INT_TAG);
        self.b.ins().brif(both_int, int_bb, &[], not_int, &[]);

        // Integers.
        self.b.switch_to_block(int_bb);
        let (a, c) = (self.unbox(l), self.unbox(r));
        match o {
            Op::Cmp(cc, _) => {
                let cond = self.b.ins().icmp(cc, a, c);
                let (t, f) = (self.b.ins().iconst(types::I64, vl::TRUE_BITS as i64), self.b.ins().iconst(types::I64, vl::FALSE_BITS as i64));
                let v = self.b.ins().select(cond, t, f);
                self.b.def_var(out, v);
                self.b.ins().jump(done, &[]);
            }
            Op::Add | Op::Sub | Op::Mul => {
                let (res, overflow) = match o {
                    Op::Add => (self.b.ins().iadd(a, c), None),
                    Op::Sub => (self.b.ins().isub(a, c), None),
                    _ => {
                        let (res, of) = self.b.ins().smul_overflow(a, c);
                        (res, Some(of))
                    }
                };
                // Integers held unboxed: -2^47 <= res < 2^47, i.e. res + 2^47 unsigned below 2^48.
                let shifted = self.b.ins().iadd_imm_s(res, 1 << (vl::PAYLOAD_BITS - 1));
                let mut ok = self.b.ins().icmp_imm_s(IntCC::UnsignedLessThan, shifted, 1 << vl::PAYLOAD_BITS);
                if let Some(of) = overflow {
                    let no_of = self.b.ins().icmp_imm_s(IntCC::Equal, of, 0);
                    ok = self.b.ins().band(ok, no_of);
                }
                let (boxed_bb, fail) = (self.b.create_block(), self.fail_block());
                self.b.ins().brif(ok, boxed_bb, &[], fail, &[]);
                self.b.switch_to_block(boxed_bb);
                let v = self.b.ins().bor_imm_s(res, INT_TAG);
                self.b.def_var(out, v);
                self.b.ins().jump(done, &[]);
            }
        }

        // Not two integers: two floats, or a failure.
        self.b.switch_to_block(not_int);
        let lt = self.b.ins().icmp_imm_s(IntCC::UnsignedLessThan, l, FLOAT_LIMIT);
        let rt = self.b.ins().icmp_imm_s(IntCC::UnsignedLessThan, r, FLOAT_LIMIT);
        let both_float = self.b.ins().band(lt, rt);
        let fail = self.fail_block();
        self.b.ins().brif(both_float, float_bb, &[], fail, &[]);

        self.b.switch_to_block(float_bb);
        let flags = MemFlagsData::trusted();
        let fa = self.b.ins().bitcast(types::F64, flags, l);
        let fc = self.b.ins().bitcast(types::F64, flags, r);
        let v = match o {
            Op::Cmp(_, fcc) => {
                let cond = self.b.ins().fcmp(fcc, fa, fc);
                let (t, f) = (self.b.ins().iconst(types::I64, vl::TRUE_BITS as i64), self.b.ins().iconst(types::I64, vl::FALSE_BITS as i64));
                self.b.ins().select(cond, t, f)
            }
            Op::Add | Op::Sub | Op::Mul => {
                let res = match o {
                    Op::Add => self.b.ins().fadd(fa, fc),
                    Op::Sub => self.b.ins().fsub(fa, fc),
                    _ => self.b.ins().fmul(fa, fc),
                };
                self.b.ins().bitcast(types::I64, flags, res)
            }
        };
        self.b.def_var(out, v);
        self.b.ins().jump(done, &[]);

        self.b.switch_to_block(done);
        self.open = true;
        self.b.use_var(out)
    }

    /// The values of a `let`'s bindings, in scope from the mark it returns.
    fn bind(&mut self, bindings: &Ref) -> R<usize> {
        let store = self.store;
        let pairs = store.list(*bindings).ok_or("qc clif: let wants ((name value)...)")?;
        let mut vals = Vec::with_capacity(pairs.len());
        for &p in pairs {
            let (&name, value) = match store.list(p) {
                Some([n, v]) => (n, *v),
                _ => return Err("qc clif: a let binding is (name value)".into()),
            };
            let v = self.expr(value)?;
            vals.push((store.sym(name).ok_or("qc clif: a let name is a symbol")?.to_string(), v));
        }
        let mark = self.scope.len();
        for (name, v) in vals {
            let var = self.b.declare_var(types::I64);
            self.b.def_var(var, v);
            self.scope.push((name, var));
        }
        Ok(mark)
    }

    fn let_form(&mut self, bindings: &Ref, body: &[Ref]) -> R<Value> {
        let mark = self.bind(bindings)?;
        let r = self.body(body);
        self.scope.truncate(mark);
        r
    }

    /// `(if c then else?)` as a value: the branches meet in a merge block with a variable.
    fn if_form(&mut self, c: Ref, then: Ref, other: Option<Ref>) -> R<Value> {
        let cond = self.test(c)?;
        let (t, f, merge) = (self.b.create_block(), self.b.create_block(), self.b.create_block());
        let out = self.b.declare_var(types::I64);
        self.branch(cond, t, f);
        self.b.switch_to_block(t);
        self.open = true;
        let tv = self.expr(then)?;
        self.b.def_var(out, tv);
        self.jump(merge);
        self.b.switch_to_block(f);
        self.open = true;
        let fv = match other {
            Some(e) => self.expr(e)?,
            None => self.nil(),
        };
        self.b.def_var(out, fv);
        self.jump(merge);
        self.b.switch_to_block(merge);
        self.open = true;
        Ok(self.b.use_var(out))
    }

    /// `(while c body...)`, rotated: the test runs before the loop and again at the foot of the
    /// body, so each iteration takes one branch back; its value is nil.
    fn while_form(&mut self, c: Ref, body: &[Ref]) -> R<Value> {
        let (run, exit) = (self.b.create_block(), self.b.create_block());
        let cond = self.test(c)?;
        self.branch(cond, run, exit);
        self.b.switch_to_block(run);
        self.open = true;
        self.exits.push(exit);
        let r = self.body(body);
        self.exits.pop();
        r?;
        if self.open {
            let cond = self.test(c)?;
            self.branch(cond, run, exit);
        }
        self.b.switch_to_block(exit);
        self.open = true;
        Ok(self.nil())
    }

    /// A condition as a flag. A word is true unless it is 0; a Value is true unless it is `nil` or
    /// `false`.
    fn test(&mut self, c: Ref) -> R<Value> {
        let v = self.expr(c)?;
        Ok(match self.repr {
            Repr::Word => self.b.ins().icmp_imm_s(IntCC::NotEqual, v, 0),
            Repr::Value => {
                let not_false = self.b.ins().icmp_imm_s(IntCC::NotEqual, v, vl::FALSE_BITS as i64);
                let not_nil = self.b.ins().icmp_imm_s(IntCC::NotEqual, v, vl::NIL_BITS as i64);
                self.b.ins().band(not_false, not_nil)
            }
        })
    }
}

/// The signature of a function of `arity` words: each word in (a Value function takes its VM first);
/// out, one word (`Repr::Word`), or a status and a Value (`Repr::Value`). The unit's functions call
/// each other in `preserve_none`, the convention a `return_call` needs; only the entries are called
/// from outside the unit.
pub fn signature(unit: &Unit, arity: usize, repr: Repr) -> Signature {
    let mut sig = unit.make_signature();
    sig.call_conv = CallConv::PreserveNone;
    let vm = usize::from(repr == Repr::Value);
    sig.params = vec![AbiParam::new(types::I64); arity + vm];
    sig.returns = match repr {
        Repr::Word => vec![AbiParam::new(types::I64)],
        Repr::Value => vec![AbiParam::new(types::I64), AbiParam::new(types::I64)],
    };
    sig
}

/// The native entry's signature: `(vm, args, nargs) -> status`.
pub fn entry_signature(unit: &Unit) -> Signature {
    let mut sig = unit.make_signature();
    sig.params = vec![AbiParam::new(types::I64); 3];
    sig.returns = vec![AbiParam::new(types::I64)];
    sig
}

/// The native entry of a Value-repr `define`, `(vm, args, nargs) -> status`: `args` points at the
/// arguments' words and has room for one word, which holds the value on status 0. Status 2 is a
/// wrong argument count; otherwise the body's status (1 when an operation fails) is returned and
/// `args` is left as the arguments.
pub fn entry(b: &mut FunctionBuilder, unit: &Unit, callee: Callee) {
    let start = b.create_block();
    b.append_block_params_for_function_params(start);
    b.switch_to_block(start);
    let params = b.block_params(start).to_vec();
    let (vm, ptr, n) = (params[0], params[1], params[2]);
    let (body, wrong, fail, store) = (b.create_block(), b.create_block(), b.create_block(), b.create_block());
    let right = b.ins().icmp_imm_s(IntCC::Equal, n, callee.arity as i64);
    b.ins().brif(right, body, &[], wrong, &[]);

    b.switch_to_block(wrong);
    let st = b.ins().iconst(types::I64, 2);
    b.ins().return_(&[st]);

    b.switch_to_block(body);
    let mut words = vec![vm];
    for i in 0..callee.arity {
        words.push(b.ins().load(types::I64, MemFlagsData::trusted(), ptr, (i * 8) as i32));
    }
    let fref = unit.func_ref(callee.id, b.func);
    let call = b.ins().call(fref, &words);
    let res = b.inst_results(call).to_vec();
    b.ins().brif(res[0], fail, &[], store, &[]);

    b.switch_to_block(fail);
    b.ins().return_(&[res[0]]);

    b.switch_to_block(store);
    b.ins().store(MemFlagsData::trusted(), res[1], ptr, 0);
    let ok = b.ins().iconst(types::I64, 0);
    b.ins().return_(&[ok]);
}
