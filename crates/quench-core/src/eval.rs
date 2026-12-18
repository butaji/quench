//! Eval/apply over terms: the kernel's reference evaluator (spec rule W1: the oracle and the
//! bootstrap, never the shipped interpreter).
//!
//! The machine's continuation is a stack of frames, so control is data (decision 17):
//! `(shift k body)` captures the frames up to the nearest `(reset ...)` as the term
//! `(cont frame ...)`, and applying it pushes them back. While the machine runs, a frame is a
//! Rust value (`Frame`); it becomes its term (`(k-if ...)`, `(k-args ...)`, ...) only when a
//! continuation captures it, which is the only place DSL code can see one. Exceptions,
//! generators, async and deopt are written in the DSL on these two forms.
//!
//! Forms: `quote`, `if`, `fn`, `let`, `do`, `define`, `reset`, `shift`; anything else is an
//! application. Values are terms: closures are `(closure params body env)`, primitives
//! `(prim name)`, environments association lists `((name value) ...)`.

mod env;

use std::rc::Rc;

use crate::kernel::{self, Fault, Machine, SymSlot};
use env::{bind, bind_all, local};
use crate::term::{Store, Sym, T};

enum Control {
    Eval(T, T),
    Return(T),
}

type Step = Result<Control, Fault>;

/// A continuation frame: what the machine does with the value it returns to.
enum Frame {
    If { then: T, els: T, env: T },
    /// Awaiting the value of `forms[at]`; `forms[at + 1..]` run after it.
    Seq { forms: Rc<[T]>, at: usize, env: T },
    Let { name: T, inner: T, env: T },
    Define { name: T },
    Reset,
    /// Awaiting the value of `exprs[at]`; `done` holds the values of `exprs[..at]`.
    Args { done: Vec<T>, exprs: Rc<[T]>, at: usize, env: T },
}

/// Evaluates `expr` in the global environment.
pub fn eval(m: &mut Machine, expr: T) -> Result<T, Fault> {
    let mut stack = Vec::new();
    let mut control = Control::Eval(expr, m.store.nil);
    loop {
        if m.store.collect_due() {
            let roots = gc_roots(m, &control, &stack);
            m.store.collect(&roots);
        }
        control = match control {
            Control::Eval(e, env) => eval_step(m, &mut stack, e, env)?,
            Control::Return(v) => match stack.pop() {
                None => return Ok(v),
                Some(frame) => resume(m, &mut stack, frame, v)?,
            },
        };
    }
}

/// Every term the evaluation holds: the control, the frames, and what the machine keeps (its
/// cells, globals, emitted output, facts, rules and pins). A collection frees the rest.
fn gc_roots(m: &Machine, control: &Control, stack: &[Frame]) -> Vec<T> {
    let mut roots = Vec::new();
    match control {
        Control::Eval(e, env) => roots.extend([*e, *env]),
        Control::Return(v) => roots.push(*v),
    }
    for frame in stack {
        frame.roots(&mut roots);
    }
    m.roots(&mut roots);
    roots
}

impl Frame {
    fn roots(&self, out: &mut Vec<T>) {
        match self {
            Frame::If { then, els, env } => out.extend([*then, *els, *env]),
            Frame::Seq { forms, env, .. } => {
                out.extend_from_slice(forms);
                out.push(*env);
            }
            Frame::Let { name, inner, env } => out.extend([*name, *inner, *env]),
            Frame::Define { name } => out.push(*name),
            Frame::Reset => {}
            Frame::Args { done, exprs, env, .. } => {
                out.extend_from_slice(done);
                out.extend_from_slice(exprs);
                out.push(*env);
            }
        }
    }
}

/// How many rewrites one top-level form may take before it runs as it stands.
pub const EXPAND_BUDGET: usize = 1 << 16;

/// Reads every top-level form of `src`, rewrites it by the live rules (rules are the
/// macros), and evaluates it, returning the last value.
pub fn run(m: &mut Machine, src: &str) -> Result<T, Fault> {
    let forms = crate::read::read_all(&mut m.store, src).map_err(|_| Fault::Syntax(m.store.nil))?;
    // The forms and each value are pins: a collection during one form must keep the rest.
    let pins = m.pinned.len();
    m.pinned.extend_from_slice(&forms);
    let result = run_forms(m, forms);
    m.pinned.truncate(pins);
    result
}

fn run_forms(m: &mut Machine, forms: Vec<T>) -> Result<T, Fault> {
    let mut last = m.store.nil;
    for form in forms {
        let mut budget = EXPAND_BUDGET;
        let form = crate::rule::rewrite(m, form, &mut budget);
        last = eval(m, form)?;
        m.pinned.push(last);
    }
    Ok(last)
}

/// The names of the special forms.
const FORMS: &[&str] = &["quote", "if", "fn", "let", "do", "define", "reset", "shift"];
/// The names of the callable heads of a value.
const CALLEES: &[&str] = &["prim", "closure", "cont"];

/// The name among `names` that the head symbol of list `t` is, if any.
fn head_among(store: &Store, t: T, names: &[&'static str]) -> Option<&'static str> {
    let head = store.head(t).map(|s| store.name(s))?;
    names.iter().copied().find(|&n| n == head)
}

fn eval_step(m: &mut Machine, stack: &mut Vec<Frame>, e: T, env: T) -> Step {
    if m.store.as_sym(e).is_some() {
        return lookup(m, e, env).map(Control::Return);
    }
    let Some(exprs) = m.store.items_rc(e) else {
        return Ok(Control::Return(e));
    };
    let Some(&head) = exprs.first() else {
        return Ok(Control::Return(e));
    };
    if let Some(step) = head_among(&m.store, e, FORMS).and_then(|form| special(m, stack, form, &exprs, env)) {
        return step.map_err(|f| if f == Fault::Syntax(m.store.nil) { Fault::Syntax(e) } else { f });
    }
    stack.push(Frame::Args { done: Vec::with_capacity(exprs.len()), exprs: Rc::clone(&exprs), at: 0, env });
    Ok(Control::Eval(head, env))
}

/// The special forms; `None` for an application.
fn special(m: &mut Machine, stack: &mut Vec<Frame>, form: &str, exprs: &Rc<[T]>, env: T) -> Option<Step> {
    let items = &exprs[..];
    let bad = Err(Fault::Syntax(m.store.nil));
    Some(match (form, items) {
        ("quote", &[_, x]) => Ok(Control::Return(x)),
        ("if", &[_, c, then, ref els @ ..]) if els.len() <= 1 => {
            let els = els.first().copied().unwrap_or(m.store.nil);
            Ok(branch(stack, c, then, els, env))
        }
        ("fn", &[_, params, ref forms @ ..]) => {
            let body = body(m, forms);
            Ok(Control::Return(m.store.app("closure", &[params, body, env])))
        }
        ("do", _) => Ok(seq_from(m, stack, exprs, 1, env)),
        ("let", &[_, bindings, ref forms @ ..]) => let_form(m, stack, bindings, forms, env),
        ("define", &[_, name, value]) => {
            stack.push(Frame::Define { name });
            Ok(Control::Eval(value, env))
        }
        ("reset", _) => {
            stack.push(Frame::Reset);
            Ok(seq_from(m, stack, exprs, 1, env))
        }
        ("shift", &[_, k, ref forms @ ..]) => shift(m, stack, k, forms, env),
        ("quote" | "if" | "fn" | "let" | "define" | "shift", _) => bad,
        _ => return None,
    })
}

fn branch(stack: &mut Vec<Frame>, c: T, then: T, els: T, env: T) -> Control {
    stack.push(Frame::If { then, els, env });
    Control::Eval(c, env)
}

/// A body of several forms is one `do`.
fn body(m: &mut Machine, forms: &[T]) -> T {
    if let [one] = forms { *one } else { m.store.app("do", forms) }
}

/// Evaluates `forms[at..]` in order; the value of the last one is the value of the sequence.
fn seq_from(m: &Machine, stack: &mut Vec<Frame>, forms: &Rc<[T]>, at: usize, env: T) -> Control {
    match forms.get(at..) {
        None | Some([]) => Control::Return(m.store.nil),
        Some([last]) => Control::Eval(*last, env),
        Some(_) => {
            stack.push(Frame::Seq { forms: Rc::clone(forms), at, env });
            Control::Eval(forms[at], env)
        }
    }
}

/// `(let ((x e) ...) body ...)`: binds in order, each binding seeing the ones before it.
fn let_form(m: &mut Machine, stack: &mut Vec<Frame>, bindings: T, forms: &[T], env: T) -> Step {
    let body = body(m, forms);
    let syntax = Fault::Syntax(bindings);
    let Some(&[first, ref rest @ ..]) = m.store.items(bindings) else {
        return Ok(Control::Eval(body, env));
    };
    let rest = rest.to_vec();
    let Some(&[name, init]) = m.store.items(first) else { return Err(syntax) };
    let rest = m.store.list(&rest);
    let inner = m.store.app("let", &[rest, body]);
    stack.push(Frame::Let { name, inner, env });
    Ok(Control::Eval(init, env))
}

/// `(shift k body ...)`: the frames above the nearest reset become `(cont ...)`, bound to `k`.
fn shift(m: &mut Machine, stack: &mut Vec<Frame>, k: T, forms: &[T], env: T) -> Step {
    let reset = stack.iter().rposition(|f| matches!(f, Frame::Reset));
    let reset = reset.ok_or(Fault::NoReset)?;
    let mut captured = vec![m.store.atom("cont")];
    captured.extend(stack.drain(reset + 1..).map(|f| frame_term(&mut m.store, f)));
    let cont = m.store.list(&captured);
    let env = bind(m, env, k, cont);
    let body = body(m, forms);
    Ok(Control::Eval(body, env))
}

/// The term of a frame, as DSL code sees it inside a captured continuation.
fn frame_term(store: &mut Store, frame: Frame) -> T {
    match frame {
        Frame::If { then, els, env } => store.app("k-if", &[then, els, env]),
        Frame::Seq { forms, at, env } => {
            let rest = store.list(&forms[at + 1..]);
            store.app("k-seq", &[rest, env])
        }
        Frame::Let { name, inner, env } => store.app("k-let", &[name, inner, env]),
        Frame::Define { name } => store.app("k-define", &[name]),
        Frame::Reset => store.app("k-reset", &[]),
        Frame::Args { done, exprs, at, env } => {
            let (done, rest) = (store.list(&done), store.list(&exprs[at + 1..]));
            store.app("k-args", &[done, rest, env])
        }
    }
}

/// A frame from its term, as `frame_term` made it. The awaited value of an `Args` or `Seq`
/// frame read back is the placeholder `()` at position 0.
fn term_frame(m: &Machine, t: T) -> Result<Frame, Fault> {
    let bad = Fault::Syntax(t);
    let parts = m.store.items(t).ok_or(Fault::Syntax(t))?;
    let tag = m.store.head(t).map(|s| m.store.name(s)).unwrap_or_default();
    let items = |t: T| m.store.items(t).unwrap_or(&[]).to_vec();
    Ok(match (tag, parts) {
        ("k-if", &[_, then, els, env]) => Frame::If { then, els, env },
        ("k-seq", &[_, rest, env]) => {
            let forms: Vec<T> = std::iter::once(m.store.nil).chain(items(rest)).collect();
            Frame::Seq { forms: forms.into(), at: 0, env }
        }
        ("k-let", &[_, name, inner, env]) => Frame::Let { name, inner, env },
        ("k-define", &[_, name]) => Frame::Define { name },
        ("k-reset", _) => Frame::Reset,
        ("k-args", &[_, done, rest, env]) => {
            let exprs: Vec<T> = std::iter::once(m.store.nil).chain(items(rest)).collect();
            Frame::Args { done: items(done), exprs: exprs.into(), at: 0, env }
        }
        _ => return Err(bad),
    })
}

/// What symbol `s` resolves to when read as a name, decided once per symbol.
fn slot(m: &mut Machine, s: Sym) -> SymSlot {
    let i = s.0 as usize;
    if i >= m.slots.len() {
        m.slots.resize(m.store.names().len().max(i + 1), SymSlot::Unknown);
    }
    if matches!(m.slots[i], SymSlot::Unknown) {
        m.slots[i] = resolve(m, s);
    }
    m.slots[i]
}

fn resolve(m: &mut Machine, s: Sym) -> SymSlot {
    match m.store.name(s) {
        "true" | "false" => SymSlot::Literal,
        "eval" => SymSlot::Eval(prim_term(m, s)),
        _ => match kernel::lookup(&m.store, s) {
            Some(row) => SymSlot::Prim { row, term: prim_term(m, s) },
            None => SymSlot::Unbound,
        },
    }
}

/// The term `(prim name)` for symbol `s`.
fn prim_term(m: &mut Machine, s: Sym) -> T {
    let name = m.store.sym_term(s);
    m.store.app("prim", &[name])
}

fn lookup(m: &mut Machine, name: T, env: T) -> Result<T, Fault> {
    if let Some(v) = local(&m.store, name, env) {
        return Ok(v);
    }
    let s = m.store.as_sym(name).ok_or(Fault::Unbound(name))?;
    if let Some(&v) = m.globals.get(&s) {
        return Ok(v);
    }
    match slot(m, s) {
        SymSlot::Literal => Ok(name),
        SymSlot::Eval(term) | SymSlot::Prim { term, .. } => Ok(term),
        SymSlot::Unknown | SymSlot::Unbound => Err(Fault::Unbound(name)),
    }
}

fn truthy(m: &Machine, v: T) -> bool {
    v != m.store.nil && !m.store.is(v, "false")
}

fn resume(m: &mut Machine, stack: &mut Vec<Frame>, frame: Frame, v: T) -> Step {
    match frame {
        Frame::If { then, els, env } => Ok(Control::Eval(if truthy(m, v) { then } else { els }, env)),
        Frame::Seq { forms, at, env } => Ok(seq_from(m, stack, &forms, at + 1, env)),
        Frame::Let { name, inner, env } => {
            let env = bind(m, env, name, v);
            Ok(Control::Eval(inner, env))
        }
        Frame::Define { name } => {
            let Some(s) = m.store.as_sym(name) else {
                return Err(Fault::Syntax(m.store.app("k-define", &[name])));
            };
            m.globals.insert(s, v);
            Ok(Control::Return(v))
        }
        Frame::Reset => Ok(Control::Return(v)),
        Frame::Args { mut done, exprs, at, env } => {
            done.push(v);
            let next = at + 1;
            if next == exprs.len() {
                return apply(m, stack, done[0], &done[1..]);
            }
            let expr = exprs[next];
            stack.push(Frame::Args { done, exprs, at: next, env });
            Ok(Control::Eval(expr, env))
        }
    }
}

fn apply(m: &mut Machine, stack: &mut Vec<Frame>, f: T, args: &[T]) -> Step {
    let parts = m.store.items_rc(f).ok_or(Fault::NotCallable(f))?;
    match (head_among(&m.store, f, CALLEES), &parts[..]) {
        (Some("prim"), &[_, name]) => call_prim(m, f, name, args),
        (Some("closure"), &[_, params, body, env]) => {
            // A variadic `(fn args body)` binds its one symbol to the list of all the arguments.
            if m.store.as_sym(params).is_some() {
                let all = m.store.list(args);
                let env = bind(m, env, params, all);
                return Ok(Control::Eval(body, env));
            }
            let names = m.store.items_rc(params).ok_or(Fault::NotCallable(f))?;
            if names.len() != args.len() {
                return Err(Fault::Arity("closure"));
            }
            let env = bind_all(m, env, &names, args);
            Ok(Control::Eval(body, env))
        }
        (Some("cont"), &[_, ref frames @ ..]) => {
            let frames = frames.iter().map(|&t| term_frame(m, t)).collect::<Result<Vec<_>, _>>()?;
            stack.push(Frame::Reset);
            stack.extend(frames);
            Ok(Control::Return(args.first().copied().unwrap_or(m.store.nil)))
        }
        _ => Err(Fault::NotCallable(f)),
    }
}

fn call_prim(m: &mut Machine, f: T, name: T, args: &[T]) -> Step {
    let s = m.store.as_sym(name).ok_or(Fault::NotCallable(f))?;
    match slot(m, s) {
        SymSlot::Eval(_) => {
            let &[expr] = args else { return Err(Fault::Arity("eval")) };
            Ok(Control::Eval(expr, m.store.nil))
        }
        SymSlot::Prim { row, .. } => kernel::call(m, row, args).map(Control::Return),
        SymSlot::Unknown | SymSlot::Unbound | SymSlot::Literal => Err(Fault::NotCallable(f)),
    }
}
