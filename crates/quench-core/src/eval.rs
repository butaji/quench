//! Eval/apply over terms: the kernel's reference evaluator (spec rule W1: the oracle and the
//! bootstrap, never the shipped interpreter).
//!
//! The machine's continuation is a stack of frames, and every frame is a term, so control is
//! data (decision 17): `(shift k body)` captures the frames up to the nearest `(reset ...)`
//! as the term `(cont frame ...)`, and applying it pushes them back. Exceptions, generators,
//! async and deopt are written in the DSL on these two forms.
//!
//! Forms: `quote`, `if`, `fn`, `let`, `do`, `define`, `reset`, `shift`; anything else is an
//! application. Values are terms: closures are `(closure params body env)`, primitives
//! `(prim name)`, environments association lists `((name value) ...)`.

use crate::kernel::{self, Fault, Machine};
use crate::term::T;

enum Control {
    Eval(T, T),
    Return(T),
}

type Step = Result<Control, Fault>;

/// Evaluates `expr` in the global environment.
pub fn eval(m: &mut Machine, expr: T) -> Result<T, Fault> {
    let mut stack = Vec::new();
    let mut control = Control::Eval(expr, m.store.nil);
    loop {
        control = match control {
            Control::Eval(e, env) => eval_step(m, &mut stack, e, env)?,
            Control::Return(v) => match stack.pop() {
                None => return Ok(v),
                Some(frame) => resume(m, &mut stack, frame, v)?,
            },
        };
    }
}

/// How many rewrites one top-level form may take before it runs as it stands.
pub const EXPAND_BUDGET: usize = 1 << 16;

/// Reads every top-level form of `src`, rewrites it by the live rules (rules are the
/// macros), and evaluates it, returning the last value.
pub fn run(m: &mut Machine, src: &str) -> Result<T, Fault> {
    let forms = crate::read::read_all(&mut m.store, src).map_err(|_| Fault::Syntax(m.store.nil))?;
    let mut last = m.store.nil;
    for form in forms {
        let mut budget = EXPAND_BUDGET;
        let form = m.rules.rewrite(&mut m.store, &m.facts, form, &mut budget);
        last = eval(m, form)?;
    }
    Ok(last)
}

fn eval_step(m: &mut Machine, stack: &mut Vec<T>, e: T, env: T) -> Step {
    if m.store.as_sym(e).is_some() {
        return lookup(m, e, env).map(Control::Return);
    }
    let Some(items) = m.store.items(e).map(<[T]>::to_vec) else {
        return Ok(Control::Return(e));
    };
    let Some(&head) = items.first() else {
        return Ok(Control::Return(e));
    };
    let name = m.store.as_sym(head).map(|s| m.store.name(s).to_owned()).unwrap_or_default();
    if let Some(step) = special(m, stack, &name, &items, env) {
        return step.map_err(|f| if f == Fault::Syntax(m.store.nil) { Fault::Syntax(e) } else { f });
    }
    let (done, rest) = (m.store.nil, m.store.list(&items[1..]));
    stack.push(m.store.app("k-args", &[done, rest, env]));
    Ok(Control::Eval(head, env))
}

/// The special forms; `None` for an application.
fn special(m: &mut Machine, stack: &mut Vec<T>, name: &str, items: &[T], env: T) -> Option<Step> {
    let bad = Err(Fault::Syntax(m.store.nil));
    Some(match (name, items) {
        ("quote", &[_, x]) => Ok(Control::Return(x)),
        ("if", &[_, c, then, ref els @ ..]) if els.len() <= 1 => {
            let els = els.first().copied().unwrap_or(m.store.nil);
            Ok(branch(m, stack, c, then, els, env))
        }
        ("fn", &[_, params, ref forms @ ..]) => {
            let body = body(m, forms);
            Ok(Control::Return(m.store.app("closure", &[params, body, env])))
        }
        ("do", &[_, ref forms @ ..]) => Ok(seq(m, stack, forms, env)),
        ("let", &[_, bindings, ref forms @ ..]) => let_form(m, stack, bindings, forms, env),
        ("define", &[_, name, value]) => {
            stack.push(m.store.app("k-define", &[name]));
            Ok(Control::Eval(value, env))
        }
        ("reset", &[_, ref forms @ ..]) => {
            stack.push(m.store.app("k-reset", &[]));
            Ok(seq(m, stack, forms, env))
        }
        ("shift", &[_, k, ref forms @ ..]) => shift(m, stack, k, forms, env),
        ("quote" | "if" | "fn" | "let" | "define" | "shift", _) => bad,
        _ => return None,
    })
}

fn branch(m: &mut Machine, stack: &mut Vec<T>, c: T, then: T, els: T, env: T) -> Control {
    stack.push(m.store.app("k-if", &[then, els, env]));
    Control::Eval(c, env)
}

/// A body of several forms is one `do`.
fn body(m: &mut Machine, forms: &[T]) -> T {
    if let [one] = forms { *one } else { m.store.app("do", forms) }
}

fn seq(m: &mut Machine, stack: &mut Vec<T>, forms: &[T], env: T) -> Control {
    match forms {
        [] => Control::Return(m.store.nil),
        [last] => Control::Eval(*last, env),
        [first, rest @ ..] => {
            let rest = m.store.list(rest);
            stack.push(m.store.app("k-seq", &[rest, env]));
            Control::Eval(*first, env)
        }
    }
}

/// `(let ((x e) ...) body ...)`: binds in order, each binding seeing the ones before it.
fn let_form(m: &mut Machine, stack: &mut Vec<T>, bindings: T, forms: &[T], env: T) -> Step {
    let body = body(m, forms);
    let syntax = Fault::Syntax(bindings);
    let Some(&[first, ref rest @ ..]) = m.store.items(bindings) else {
        return Ok(Control::Eval(body, env));
    };
    let rest = rest.to_vec();
    let Some(&[name, init]) = m.store.items(first) else { return Err(syntax) };
    let rest = m.store.list(&rest);
    let inner = m.store.app("let", &[rest, body]);
    stack.push(m.store.app("k-let", &[name, inner, env]));
    Ok(Control::Eval(init, env))
}

/// `(shift k body ...)`: the frames above the nearest reset become `(cont ...)`, bound to `k`.
fn shift(m: &mut Machine, stack: &mut Vec<T>, k: T, forms: &[T], env: T) -> Step {
    let reset = stack.iter().rposition(|&f| m.store.head(f).is_some_and(|s| m.store.name(s) == "k-reset"));
    let reset = reset.ok_or(Fault::NoReset)?;
    let mut captured = vec![m.store.atom("cont")];
    captured.extend(stack.drain(reset + 1..));
    let cont = m.store.list(&captured);
    let env = bind(m, env, k, cont);
    let body = body(m, forms);
    Ok(Control::Eval(body, env))
}

fn bind(m: &mut Machine, env: T, name: T, value: T) -> T {
    let pair = m.store.list(&[name, value]);
    let mut all = vec![pair];
    all.extend_from_slice(m.store.items(env).unwrap_or(&[]));
    m.store.list(&all)
}

fn lookup(m: &mut Machine, name: T, env: T) -> Result<T, Fault> {
    let local = m.store.items(env).unwrap_or(&[]).iter().find_map(|&pair| match m.store.items(pair)? {
        &[n, v] if n == name => Some(v),
        _ => None,
    });
    if let Some(v) = local {
        return Ok(v);
    }
    let s = m.store.as_sym(name).ok_or(Fault::Unbound(name))?;
    if let Some(&v) = m.globals.get(&s) {
        return Ok(v);
    }
    match m.store.name(s) {
        "true" | "false" => Ok(name),
        "eval" => Ok(m.store.app("prim", &[name])),
        _ if kernel::lookup(&m.store, s).is_some() => Ok(m.store.app("prim", &[name])),
        _ => Err(Fault::Unbound(name)),
    }
}

fn truthy(m: &Machine, v: T) -> bool {
    v != m.store.nil && !m.store.is(v, "false")
}

fn resume(m: &mut Machine, stack: &mut Vec<T>, frame: T, v: T) -> Step {
    let parts = m.store.items(frame).ok_or(Fault::Syntax(frame))?.to_vec();
    let tag = m.store.head(frame).map(|s| m.store.name(s).to_owned()).unwrap_or_default();
    match (tag.as_str(), parts.as_slice()) {
        ("k-if", &[_, then, els, env]) => Ok(Control::Eval(if truthy(m, v) { then } else { els }, env)),
        ("k-seq", &[_, rest, env]) => {
            let rest = m.store.items(rest).unwrap_or(&[]).to_vec();
            Ok(seq(m, stack, &rest, env))
        }
        ("k-let", &[_, name, inner, env]) => {
            let env = bind(m, env, name, v);
            Ok(Control::Eval(inner, env))
        }
        ("k-define", &[_, name]) => {
            let s = m.store.as_sym(name).ok_or(Fault::Syntax(frame))?;
            m.globals.insert(s, v);
            Ok(Control::Return(v))
        }
        ("k-reset", _) => Ok(Control::Return(v)),
        ("k-args", &[_, done, rest, env]) => next_arg(m, stack, done, rest, env, v),
        _ => Err(Fault::Syntax(frame)),
    }
}

fn next_arg(m: &mut Machine, stack: &mut Vec<T>, done: T, rest: T, env: T, v: T) -> Step {
    let mut done = m.store.items(done).unwrap_or(&[]).to_vec();
    done.push(v);
    let rest = m.store.items(rest).unwrap_or(&[]).to_vec();
    let Some((&next, rest)) = rest.split_first() else {
        return apply(m, stack, done[0], &done[1..]);
    };
    let (done, rest) = (m.store.list(&done), m.store.list(rest));
    stack.push(m.store.app("k-args", &[done, rest, env]));
    Ok(Control::Eval(next, env))
}

fn apply(m: &mut Machine, stack: &mut Vec<T>, f: T, args: &[T]) -> Step {
    let parts = m.store.items(f).ok_or(Fault::NotCallable(f))?.to_vec();
    let tag = m.store.head(f).map(|s| m.store.name(s).to_owned()).unwrap_or_default();
    match (tag.as_str(), parts.as_slice()) {
        ("prim", &[_, name]) => call_prim(m, f, name, args),
        ("closure", &[_, params, body, env]) => {
            let params = m.store.items(params).ok_or(Fault::NotCallable(f))?.to_vec();
            if params.len() != args.len() {
                return Err(Fault::Arity("closure"));
            }
            let env = params.iter().zip(args).fold(env, |env, (&p, &a)| bind(m, env, p, a));
            Ok(Control::Eval(body, env))
        }
        ("cont", &[_, ref frames @ ..]) => {
            stack.push(m.store.app("k-reset", &[]));
            stack.extend_from_slice(frames);
            Ok(Control::Return(args.first().copied().unwrap_or(m.store.nil)))
        }
        _ => Err(Fault::NotCallable(f)),
    }
}

fn call_prim(m: &mut Machine, f: T, name: T, args: &[T]) -> Step {
    if m.store.is(name, "eval") {
        let &[expr] = args else { return Err(Fault::Arity("eval")) };
        return Ok(Control::Eval(expr, m.store.nil));
    }
    let s = m.store.as_sym(name).ok_or(Fault::NotCallable(f))?;
    let p = kernel::lookup(&m.store, s).ok_or(Fault::NotCallable(f))?;
    kernel::call(m, p, args).map(Control::Return)
}
