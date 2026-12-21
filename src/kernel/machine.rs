//! The CEK machine. Its control is a term to evaluate in an environment, or a value to return; its
//! continuation is the explicit `Vec<Frame>` stack. Evaluation never recurses on the Rust stack, and
//! a tail call pushes no frame, so a loop of any length runs in constant stack.

use std::cell::RefCell;
use std::rc::Rc;

use super::ops::{OPS, OpFn};
use super::{Closure, Env, Link, Name, Term, Value};

/// What a returned value does, by the frame it returns into.
#[derive(Clone)]
pub enum Frame {
    /// The delimiter a `reset` pushes.
    Marker,
    /// The operands of an `App` or `Op` evaluated so far.
    Collect { node: Rc<Term>, env: Link, vals: Vec<Value> },
    /// The test of an `if`, and its two branches.
    Branch { then: Rc<Term>, other: Rc<Term>, env: Link },
    /// The `i`th init of a `let`, whose bindings are `env`.
    Bind { inits: Rc<[Rc<Term>]>, body: Rc<Term>, env: Rc<Env>, i: usize },
}

enum Ctl {
    Eval(Rc<Term>, Link),
    Ret(Value),
}

/// Evaluates `term` to a value.
pub fn run(term: Rc<Term>) -> Result<Value, String> {
    let mut stack = Vec::new();
    let mut ctl = Ctl::Eval(term, None);
    loop {
        ctl = match ctl {
            Ctl::Eval(t, env) => eval(t, env, &mut stack)?,
            Ctl::Ret(v) => match stack.pop() {
                Some(f) => resume(f, v, &mut stack)?,
                None => return Ok(v),
            },
        };
    }
}

fn eval(t: Rc<Term>, env: Link, stack: &mut Vec<Frame>) -> Result<Ctl, String> {
    Ok(match &*t {
        Term::Lit(v) => Ctl::Ret(v.clone()),
        Term::Var(a, n) => Ctl::Ret(lookup(&env, *a, n)?),
        Term::Fn(params, body) => Ctl::Ret(Value::Closure(Rc::new(Closure { params: params.clone(), body: body.clone(), env }))),
        Term::App(_) | Term::Op(..) => collect(t.clone(), env, Vec::with_capacity(t.operands().len()), stack)?,
        Term::If(c, then, other) => match atom(c, &env)? {
            Some(v) => Ctl::Eval(if v.truthy() { then.clone() } else { other.clone() }, env),
            None => {
                stack.push(Frame::Branch { then: then.clone(), other: other.clone(), env: env.clone() });
                Ctl::Eval(c.clone(), env)
            }
        },
        Term::Let(names, inits, body) => {
            let frame = Rc::new(Env { vals: RefCell::new(vec![Value::Nil; names.len()]), up: env });
            match inits.first() {
                Some(init) => {
                    stack.push(Frame::Bind { inits: inits.clone(), body: body.clone(), env: frame.clone(), i: 0 });
                    Ctl::Eval(init.clone(), Some(frame))
                }
                None => Ctl::Eval(body.clone(), Some(frame)),
            }
        }
        Term::Reset(body) => {
            stack.push(Frame::Marker);
            Ctl::Eval(body.clone(), env)
        }
        Term::Shift(_, body) => {
            let at = stack.iter().rposition(|f| matches!(f, Frame::Marker)).ok_or("shift outside reset")?;
            let mut captured = stack.split_off(at);
            captured.remove(0);
            let frame = Rc::new(Env { vals: RefCell::new(vec![Value::Cont(Rc::new(captured))]), up: env });
            Ctl::Eval(body.clone(), Some(frame))
        }
    })
}

/// The value of a literal or variable, which needs no frame to evaluate; `None` for other terms.
fn atom(t: &Term, env: &Link) -> Result<Option<Value>, String> {
    Ok(match t {
        Term::Lit(v) => Some(v.clone()),
        Term::Var(a, n) => Some(lookup(env, *a, n)?),
        _ => None,
    })
}

/// Evaluates the operands of `node` after those in `vals`, then runs it. Literal and variable
/// operands are taken directly; any other operand is evaluated with a `Collect` frame.
fn collect(node: Rc<Term>, env: Link, mut vals: Vec<Value>, stack: &mut Vec<Frame>) -> Result<Ctl, String> {
    while let Some(x) = node.operands().get(vals.len()) {
        match atom(x, &env)? {
            Some(v) => vals.push(v),
            None => {
                let next = x.clone();
                stack.push(Frame::Collect { node, env: env.clone(), vals });
                return Ok(Ctl::Eval(next, env));
            }
        }
    }
    match &*node {
        Term::Op(i, _) => Ok(Ctl::Ret(call_op(OPS[*i].2, &vals)?)),
        _ => {
            let f = vals.remove(0);
            apply(f, vals, stack)
        }
    }
}

/// Runs an op on its operands. Ops take at most three, so the operand refs live on the stack.
fn call_op(f: OpFn, vals: &[Value]) -> Result<Value, String> {
    match vals {
        [] => f(&[]),
        [a] => f(&[a]),
        [a, b] => f(&[a, b]),
        [a, b, c, ..] => f(&[a, b, c]),
    }
}

fn apply(f: Value, args: Vec<Value>, stack: &mut Vec<Frame>) -> Result<Ctl, String> {
    match f {
        Value::Closure(c) if c.params.len() == args.len() => {
            let frame = Env { vals: RefCell::new(args), up: c.env.clone() };
            Ok(Ctl::Eval(c.body.clone(), Some(Rc::new(frame))))
        }
        Value::Cont(saved) if args.len() == 1 => {
            stack.push(Frame::Marker);
            stack.extend(saved.iter().cloned());
            Ok(Ctl::Ret(args[0].clone()))
        }
        other => Err(format!("cannot apply {} to {} operands", super::show(&other), args.len())),
    }
}

fn resume(f: Frame, v: Value, stack: &mut Vec<Frame>) -> Result<Ctl, String> {
    match f {
        Frame::Marker => Ok(Ctl::Ret(v)),
        Frame::Collect { node, env, mut vals } => {
            vals.push(v);
            collect(node, env, vals, stack)
        }
        Frame::Branch { then, other, env } => Ok(Ctl::Eval(if v.truthy() { then } else { other }, env)),
        Frame::Bind { inits, body, env, i } => {
            env.vals.borrow_mut()[i] = v;
            match inits.get(i + 1).cloned() {
                Some(init) => {
                    stack.push(Frame::Bind { inits, body, env: env.clone(), i: i + 1 });
                    Ok(Ctl::Eval(init, Some(env)))
                }
                None => Ok(Ctl::Eval(body, Some(env))),
            }
        }
    }
}

/// The value at a static address: `d` frames outward from `env`, then slot `i`.
fn lookup(env: &Link, addr: Option<(usize, usize)>, name: &Name) -> Result<Value, String> {
    let (d, i) = addr.ok_or_else(|| format!("unbound {name}"))?;
    let mut at = env.as_deref();
    for _ in 0..d {
        at = at.and_then(|e| e.up.as_deref());
    }
    at.map(|e| e.vals.borrow()[i].clone()).ok_or_else(|| format!("unbound {name}"))
}
