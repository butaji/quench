//! Cranelift IR for a selected body: raw `i64` values in SSA variables, `if` as branches, `let`
//! as variables, and a self tail call as a jump to the loop header (parameters reassigned).
//! Comparisons are `i8` truth values, used only by `if` and `let` (a body returns `Int`).

use cranelift_codegen::ir::{BlockArg, Function, FuncRef, InstBuilder, Value, condcodes::IntCC, types};
use cranelift_codegen::isa::TargetFrontendConfig;
use cranelift_frontend::{FunctionBuilder, FunctionBuilderContext, Variable};
use rustc_hash::FxHashMap;

use crate::term::{Node, Store, Sym, T};

/// The truth value of an `if` on an integer: every integer is true.
const TRUTHY: i64 = 1;

struct Emitter<'a, 'f> {
    store: &'a Store,
    fb: FunctionBuilder<'f>,
    refs: &'a FxHashMap<Sym, FuncRef>,
    name: Sym,
    params: Vec<Variable>,
    header: cranelift_codegen::ir::Block,
    env: Vec<(Sym, Variable)>,
}

/// Defines `func` as the body of `name(params) = body`: `i64` parameters, `i64` result. `refs`
/// names every native definition this body may call, `name` included.
pub fn define(store: &Store, func: &mut Function, ctx: &mut FunctionBuilderContext, config: TargetFrontendConfig, refs: &FxHashMap<Sym, FuncRef>, name: Sym, params: &[Sym], body: T) {
    let mut fb = FunctionBuilder::new(func, ctx);
    let entry = fb.create_block();
    fb.append_block_params_for_function_params(entry);
    fb.switch_to_block(entry);
    let header = fb.create_block();
    let mut em = Emitter { store, fb, refs, name, params: Vec::new(), header, env: Vec::new() };
    for (i, &p) in params.iter().enumerate() {
        let var = em.fresh(types::I64);
        let arg = em.fb.block_params(entry)[i];
        em.fb.def_var(var, arg);
        em.params.push(var);
        em.env.push((p, var));
    }
    em.fb.ins().jump(header, &[]);
    em.fb.switch_to_block(header);
    em.tail(body);
    em.fb.seal_all_blocks();
    em.fb.finalize(config);
}

/// The integer operators: wrapping, as the kernel rows are (`shl`/`shr` mask their count to 63).
fn arith(fb: &mut FunctionBuilder, op: &str, x: Value, y: Value) -> Value {
    let ins = fb.ins();
    match op {
        "+" => ins.iadd(x, y),
        "-" => ins.isub(x, y),
        "*" => ins.imul(x, y),
        "band" => ins.band(x, y),
        "bor" => ins.bor(x, y),
        "shl" => ins.ishl(x, y),
        "shr" => ins.sshr(x, y),
        _ => unreachable!("checked: a binary operator"),
    }
}

impl<'a> Emitter<'a, '_> {
    fn fresh(&mut self, ty: cranelift_codegen::ir::Type) -> Variable {
        self.fb.declare_var(ty)
    }

    fn lookup(&self, s: Sym) -> Variable {
        self.env.iter().rev().find(|(v, _)| *v == s).map(|&(_, var)| var).expect("checked: a bound name")
    }

    /// Emits `e` in tail position: every path ends in a return or a jump.
    fn tail(&mut self, e: T) {
        let store = self.store;
        let form = match store.node(e) {
            Node::List(items) => items.split_first().and_then(|(&head, args)| store.as_sym(head).map(|s| (s, args))),
            _ => None,
        };
        match form {
            Some((s, args)) if store.name(s) == "if" => self.if_tail(args),
            Some((s, args)) if store.name(s) == "let" => self.let_tail(args),
            Some((s, args)) if s == self.name && args.len() == self.params.len() => self.self_call(args),
            _ => {
                let v = self.value(e);
                self.fb.ins().return_(&[v]);
            }
        }
    }

    fn if_tail(&mut self, args: &[T]) {
        let &[cond, then, els] = args else { unreachable!("checked: an if has a condition and two branches") };
        let c = self.truth(cond);
        let (then_block, else_block) = (self.fb.create_block(), self.fb.create_block());
        self.fb.ins().brif(c, then_block, &[], else_block, &[]);
        self.fb.switch_to_block(then_block);
        self.tail(then);
        self.fb.switch_to_block(else_block);
        self.tail(els);
    }

    fn let_tail(&mut self, args: &[T]) {
        let &[bindings, body] = args else { unreachable!("checked: a let has bindings and a body") };
        let depth = self.env.len();
        self.bind_all(bindings);
        self.tail(body);
        self.env.truncate(depth);
    }

    /// A self tail call: the arguments are all evaluated, then the parameters are reassigned.
    fn self_call(&mut self, args: &[T]) {
        let values: Vec<Value> = args.iter().map(|&a| self.value(a)).collect();
        for (&var, v) in self.params.clone().iter().zip(values) {
            self.fb.def_var(var, v);
        }
        self.fb.ins().jump(self.header, &[]);
    }

    /// Binds each `(name init)` in turn, as fresh variables.
    fn bind_all(&mut self, bindings: T) {
        let store = self.store;
        for &pair in store.items(bindings).expect("checked: bindings") {
            let &[name, init] = store.items(pair).expect("checked: a binding") else { unreachable!("checked: a pair") };
            let v = self.value(init);
            let ty = self.fb.func.dfg.value_type(v);
            let var = self.fresh(ty);
            self.fb.def_var(var, v);
            self.env.push((store.as_sym(name).expect("checked: a name"), var));
        }
    }

    /// The value of `e` (an `i64`, or an `i8` truth value for a comparison).
    fn value(&mut self, e: T) -> Value {
        let store = self.store;
        match store.node(e) {
            Node::Int(i) => self.fb.ins().iconst(types::I64, *i),
            Node::Sym(s) => {
                let var = self.lookup(*s);
                self.fb.use_var(var)
            }
            Node::List(items) => self.form_value(items),
            _ => unreachable!("checked: a native expression is an int, a name or a form"),
        }
    }

    fn form_value(&mut self, items: &[T]) -> Value {
        let store = self.store;
        let (&head, args) = items.split_first().expect("checked: a form");
        let name = store.as_sym(head).expect("checked: a form has a name");
        match store.name(name) {
            "if" => self.if_value(args),
            "let" => self.let_value(args),
            _ if self.refs.contains_key(&name) => self.call(name, args),
            op => {
                let [a, b] = args else { unreachable!("checked: a binary operator") };
                let (x, y) = (self.value(*a), self.value(*b));
                self.prim(op, x, y)
            }
        }
    }

    fn if_value(&mut self, args: &[T]) -> Value {
        let &[cond, then, els] = args else { unreachable!("checked: an if has a condition and two branches") };
        let c = self.truth(cond);
        let (then_block, else_block) = (self.fb.create_block(), self.fb.create_block());
        self.fb.ins().brif(c, then_block, &[], else_block, &[]);
        self.fb.switch_to_block(then_block);
        let tv = self.value(then);
        let merge = self.fb.create_block();
        let ty = self.fb.func.dfg.value_type(tv);
        self.fb.append_block_param(merge, ty);
        self.fb.ins().jump(merge, &[BlockArg::Value(tv)]);
        self.fb.switch_to_block(else_block);
        let fv = self.value(els);
        self.fb.ins().jump(merge, &[BlockArg::Value(fv)]);
        self.fb.switch_to_block(merge);
        self.fb.block_params(merge)[0]
    }

    fn let_value(&mut self, args: &[T]) -> Value {
        let &[bindings, body] = args else { unreachable!("checked: a let has bindings and a body") };
        let depth = self.env.len();
        self.bind_all(bindings);
        let v = self.value(body);
        self.env.truncate(depth);
        v
    }

    fn call(&mut self, name: Sym, args: &[T]) -> Value {
        let values: Vec<Value> = args.iter().map(|&a| self.value(a)).collect();
        let callee = self.refs[&name];
        let inst = self.fb.ins().call(callee, &values);
        self.fb.inst_results(inst)[0]
    }

    /// The truth value of `cond`: a comparison's, or `true` for an integer (evaluated first).
    fn truth(&mut self, cond: T) -> Value {
        let v = self.value(cond);
        if self.fb.func.dfg.value_type(v) == types::I8 { v } else { self.fb.ins().iconst(types::I8, TRUTHY) }
    }

    fn prim(&mut self, op: &str, x: Value, y: Value) -> Value {
        let cc = match op {
            "<" => IntCC::SignedLessThan,
            "<=" => IntCC::SignedLessThanOrEqual,
            "eq" => IntCC::Equal,
            _ => return arith(&mut self.fb, op, x, y),
        };
        self.fb.ins().icmp(cc, x, y)
    }
}
