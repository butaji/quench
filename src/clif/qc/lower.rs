//! The expanded QuenchCode forms of a `define` lowered to one Cranelift function. The first cut
//! takes the integer subset: every word is an `i64` (no tags, no Value), `nil` is 0, a comparison
//! is a 0 or 1. Forms: integer literals, variables (parameters, `let`, `set!`), `let`, `do`, `if`,
//! `while`, `return`, the operators `+ - * < <= > >= =` (binary), and calls of the unit's own
//! `define`s (direct calls, by their `FuncId`).

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{AbiParam, Block, InstBuilder, Value, types};
use cranelift_frontend::{FunctionBuilder, Variable};

use crate::block::{Atom, Blocks, Ref};
use crate::clif::R;
use crate::clif::code::{FuncId, Unit};
use crate::hash::FastMap;

/// A `define` of the unit: its function and its arity.
#[derive(Clone, Copy)]
pub struct Callee {
    pub id: FuncId,
    pub arity: usize,
}

/// The state of one function being lowered.
pub struct Lower<'a, 'b, 'f> {
    pub b: &'a mut FunctionBuilder<'b>,
    pub store: &'f Blocks,
    pub unit: &'f Unit,
    pub funcs: &'f FastMap<String, Callee>,
    /// The variables in scope, innermost last.
    scope: Vec<(String, Variable)>,
    /// Whether the current block takes instructions (false after a `return`, a jump or a branch).
    open: bool,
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

/// The binary operators: the comparisons yield a condition, the arithmetic a word.
#[derive(Clone, Copy)]
enum Op {
    Add,
    Sub,
    Mul,
    Cmp(IntCC),
}

fn op(name: &str) -> Option<Op> {
    Some(match name {
        "+" => Op::Add,
        "-" => Op::Sub,
        "*" => Op::Mul,
        "<" => Op::Cmp(IntCC::SignedLessThan),
        "<=" => Op::Cmp(IntCC::SignedLessThanOrEqual),
        ">" => Op::Cmp(IntCC::SignedGreaterThan),
        ">=" => Op::Cmp(IntCC::SignedGreaterThanOrEqual),
        "=" => Op::Cmp(IntCC::Equal),
        _ => return None,
    })
}

impl<'a, 'b, 'f> Lower<'a, 'b, 'f> {
    pub fn new(b: &'a mut FunctionBuilder<'b>, store: &'f Blocks, unit: &'f Unit, funcs: &'f FastMap<String, Callee>) -> Self {
        Lower { b, store, unit, funcs, scope: Vec::new(), open: true }
    }

    /// Binds the parameters of `d` to the entry's values.
    pub fn params(&mut self, d: &Define<'_>, values: &[Value]) {
        for (name, &v) in d.params.iter().zip(values) {
            let var = self.b.declare_var(types::I64);
            self.b.def_var(var, v);
            self.scope.push(((*name).to_string(), var));
        }
    }

    /// A body: its forms in order, the last one's value (0 for none).
    pub fn body(&mut self, forms: &[Ref]) -> R<Value> {
        let mut last = None;
        for &f in forms {
            last = Some(self.expr(f)?);
        }
        Ok(match last {
            Some(v) => v,
            None => self.zero(),
        })
    }

    /// The function's end: returns the body's value if the body falls through.
    pub fn finish(&mut self, value: Value) {
        if self.open {
            self.b.ins().return_(&[value]);
            self.open = false;
        }
    }

    fn zero(&mut self) -> Value {
        self.ensure_open();
        self.b.ins().iconst(types::I64, 0)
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

    /// An expression as a word.
    pub fn expr(&mut self, e: Ref) -> R<Value> {
        self.ensure_open();
        let store = self.store;
        match store.atom(e) {
            Atom::Int(i) => Ok(self.b.ins().iconst(types::I64, i)),
            Atom::Nil => Ok(self.zero()),
            Atom::Sym(_) => {
                let name = store.sym(e).ok_or("qc clif: a symbol")?;
                let var = self.lookup(name)?;
                Ok(self.b.use_var(var))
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
                Ok(self.zero())
            }
            ("if", [c, then, rest @ ..]) => self.if_form(*c, *then, rest.first().copied()),
            ("while", [c, body @ ..]) => self.while_form(*c, body),
            ("return", [v]) => {
                let v = self.expr(*v)?;
                self.b.ins().return_(&[v]);
                self.open = false;
                Ok(self.zero())
            }
            (name, [l, r]) if op(name).is_some() => {
                let (l, r) = (self.expr(*l)?, self.expr(*r)?);
                Ok(match op(name).ok_or("qc clif: an operator")? {
                    Op::Add => self.b.ins().iadd(l, r),
                    Op::Sub => self.b.ins().isub(l, r),
                    Op::Mul => self.b.ins().imul(l, r),
                    Op::Cmp(cc) => {
                        let c = self.b.ins().icmp(cc, l, r);
                        self.b.ins().uextend(types::I64, c)
                    }
                })
            }
            (name, args) => {
                let callee = *self.funcs.get(name).ok_or_else(|| format!("qc clif: no lowering for ({name} ...)"))?;
                if callee.arity != args.len() {
                    return Err(format!("qc clif: {name} takes {} arguments, given {}", callee.arity, args.len()));
                }
                let vals = args.iter().map(|&a| self.expr(a)).collect::<R<Vec<_>>>()?;
                let fref = self.unit.func_ref(callee.id, self.b.func);
                let call = self.b.ins().call(fref, &vals);
                Ok(self.b.inst_results(call)[0])
            }
        }
    }

    fn let_form(&mut self, bindings: &Ref, body: &[Ref]) -> R<Value> {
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
        let r = self.body(body);
        self.scope.truncate(mark);
        r
    }

    /// `(if c then else?)` as a value: the branches meet in a merge block with a variable.
    fn if_form(&mut self, c: Ref, then: Ref, other: Option<Ref>) -> R<Value> {
        let cond = self.expr(c)?;
        let cond = self.b.ins().icmp_imm_u(IntCC::NotEqual, cond, 0);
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
            None => self.zero(),
        };
        self.b.def_var(out, fv);
        self.jump(merge);
        self.b.switch_to_block(merge);
        self.open = true;
        Ok(self.b.use_var(out))
    }

    /// `(while c body...)`, rotated: the test runs before the loop and again at the foot of the
    /// body, so each iteration takes one branch back; its value is 0.
    fn while_form(&mut self, c: Ref, body: &[Ref]) -> R<Value> {
        let (run, exit) = (self.b.create_block(), self.b.create_block());
        let cond = self.test(c)?;
        self.branch(cond, run, exit);
        self.b.switch_to_block(run);
        self.open = true;
        self.body(body)?;
        if self.open {
            let cond = self.test(c)?;
            self.branch(cond, run, exit);
        }
        self.b.switch_to_block(exit);
        self.open = true;
        Ok(self.zero())
    }

    /// A condition as a flag: nonzero is true.
    fn test(&mut self, c: Ref) -> R<Value> {
        let v = self.expr(c)?;
        Ok(self.b.ins().icmp_imm_u(IntCC::NotEqual, v, 0))
    }
}

/// The signature of a function of `arity` words: each word in, one word out.
pub fn signature(unit: &Unit, arity: usize) -> cranelift_codegen::ir::Signature {
    let mut sig = unit.make_signature();
    sig.params = vec![AbiParam::new(types::I64); arity];
    sig.returns = vec![AbiParam::new(types::I64)];
    sig
}
