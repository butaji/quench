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
mod frame_terms;

use std::rc::Rc;

use smallvec::SmallVec;

use crate::kernel::{self, Callee, Fault, Form, Heads, Machine, SymSlot};
use crate::term::{Sym, T};
use env::{bind, bind_list, local};
use frame_terms::{frame_term, term_frame};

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
    /// Awaiting the value of `exprs[at]` (`exprs` is the application's list term); `done` holds
    /// the values of `exprs[..at]`.
    Args { done: SmallVec<[T; INLINE_VALUES]>, exprs: T, at: usize, env: T },
}

/// Values of an application kept inline, before its frame spills to the heap.
const INLINE_VALUES: usize = 4;

/// Evaluates `expr` in the global environment.
pub fn eval(m: &mut Machine, expr: T) -> Result<T, Fault> {
    let store = &mut m.store;
    m.heads.get_or_insert_with(|| Heads::intern(store));
    let mut stack = Vec::new();
    let mut control = Control::Eval(expr, m.store.nil);
    loop {
        if m.store.collect_due(&m.cells) {
            let roots = gc_roots(m, &control, &stack);
            m.store.collect(&roots, &mut m.heap, &mut m.cells);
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
                out.extend([*exprs, *env]);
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

fn eval_step(m: &mut Machine, stack: &mut Vec<Frame>, e: T, env: T) -> Step {
    if m.store.as_sym(e).is_some() {
        return lookup(m, e, env).map(Control::Return);
    }
    let Some(&head) = m.store.items(e).and_then(<[T]>::first) else {
        return Ok(Control::Return(e));
    };
    if let Some(form) = form_of(m, head) {
        let Some(exprs) = m.store.items_rc(e) else {
            return Ok(Control::Return(e));
        };
        return special(m, stack, form, &exprs, env).map_err(|f| if f == Fault::Syntax(m.store.nil) { Fault::Syntax(e) } else { f });
    }
    stack.push(Frame::Args { done: SmallVec::new(), exprs: e, at: 0, env });
    Ok(Control::Eval(head, env))
}

/// The special form that `head` names, if it is one (`slot` decides it once per symbol).
fn form_of(m: &mut Machine, head: T) -> Option<Form> {
    let s = m.store.as_sym(head)?;
    let SymSlot::Form(form) = slot(m, s) else { return None };
    Some(form)
}

/// The callable head of the value `f`, if it has one.
fn callee(m: &mut Machine, f: T) -> Option<Callee> {
    let s = m.store.head(f)?;
    let SymSlot::Callee(callee) = slot(m, s) else { return None };
    Some(callee)
}

/// The special forms; anything of the wrong shape is a syntax error.
fn special(m: &mut Machine, stack: &mut Vec<Frame>, form: Form, exprs: &Rc<[T]>, env: T) -> Step {
    let items = &exprs[..];
    let bad = Err(Fault::Syntax(m.store.nil));
    match (form, items) {
        (Form::Quote, &[_, x]) => Ok(Control::Return(x)),
        (Form::If, &[_, c, then, ref els @ ..]) if els.len() <= 1 => {
            let els = els.first().copied().unwrap_or(m.store.nil);
            Ok(branch(stack, c, then, els, env))
        }
        (Form::Fn, &[_, params, ref forms @ ..]) => {
            let body = body(m, forms);
            Ok(Control::Return(m.store.app_sym(heads(m).closure, &[params, body, env])))
        }
        (Form::Do, _) => Ok(seq_from(m, stack, exprs, 1, env)),
        (Form::Let, &[_, bindings, ref forms @ ..]) => let_form(m, stack, bindings, forms, env),
        (Form::Define, &[_, name, value]) => {
            stack.push(Frame::Define { name });
            Ok(Control::Eval(value, env))
        }
        (Form::Reset, _) => {
            stack.push(Frame::Reset);
            Ok(seq_from(m, stack, exprs, 1, env))
        }
        (Form::Shift, &[_, k, ref forms @ ..]) => shift(m, stack, k, forms, env),
        _ => bad,
    }
}

fn branch(stack: &mut Vec<Frame>, c: T, then: T, els: T, env: T) -> Control {
    stack.push(Frame::If { then, els, env });
    Control::Eval(c, env)
}

/// A body of several forms is one `do`.
fn body(m: &mut Machine, forms: &[T]) -> T {
    if let [one] = forms { *one } else { m.store.app_sym(heads(m).do_form, forms) }
}

/// The head symbols of the terms built here; `eval` interns them at its first entry.
fn heads(m: &Machine) -> Heads {
    m.heads.unwrap_or_default()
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
    let inner = m.store.app_sym(heads(m).let_form, &[rest, body]);
    stack.push(Frame::Let { name, inner, env });
    Ok(Control::Eval(init, env))
}

/// `(shift k body ...)`: the frames above the nearest reset become `(cont ...)`, bound to `k`.
fn shift(m: &mut Machine, stack: &mut Vec<Frame>, k: T, forms: &[T], env: T) -> Step {
    let reset = stack.iter().rposition(|f| matches!(f, Frame::Reset));
    let reset = reset.ok_or(Fault::NoReset)?;
    let heads = heads(m);
    let mut captured = vec![m.store.sym_term(heads.cont)];
    captured.extend(stack.drain(reset + 1..).map(|f| frame_term(&mut m.store, heads, f)));
    let cont = m.store.list(&captured);
    let env = bind(m, env, k, cont);
    let body = body(m, forms);
    Ok(Control::Eval(body, env))
}

/// What symbol `s` resolves to when read as a name, decided once per symbol.
#[inline]
fn slot(m: &mut Machine, s: Sym) -> SymSlot {
    match m.slots.get(s.0 as usize) {
        Some(&known) if !matches!(known, SymSlot::Unknown) => known,
        _ => resolve_slot(m, s),
    }
}

fn resolve_slot(m: &mut Machine, s: Sym) -> SymSlot {
    let i = s.0 as usize;
    if i >= m.slots.len() {
        m.slots.resize(m.store.name_count().max(i + 1), SymSlot::Unknown);
    }
    m.slots[i] = resolve(m, s);
    m.slots[i]
}

fn resolve(m: &mut Machine, s: Sym) -> SymSlot {
    let name = m.store.name(s);
    if matches!(name, "true" | "false") {
        return SymSlot::Literal;
    }
    if let Some(form) = Form::named(name) {
        return SymSlot::Form(form);
    }
    if let Some(callee) = Callee::named(name) {
        return SymSlot::Callee(callee);
    }
    if name == "eval" {
        return SymSlot::Eval(None);
    }
    match kernel::lookup(&m.store, s) {
        Some(row) => SymSlot::Prim { row, term: None },
        None => SymSlot::Unbound,
    }
}

/// The term `(prim name)` for symbol `s`, built at its first read.
fn prim_value(m: &mut Machine, s: Sym) -> T {
    let i = s.0 as usize;
    if let SymSlot::Eval(Some(term)) | SymSlot::Prim { term: Some(term), .. } = m.slots[i] {
        return term;
    }
    let name = m.store.sym_term(s);
    let term = m.store.app_sym(heads(m).prim, &[name]);
    m.slots[i] = match m.slots[i] {
        SymSlot::Prim { row, .. } => SymSlot::Prim { row, term: Some(term) },
        _ => SymSlot::Eval(Some(term)),
    };
    term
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
        SymSlot::Eval(_) | SymSlot::Prim { .. } => Ok(prim_value(m, s)),
        SymSlot::Unknown | SymSlot::Unbound | SymSlot::Form(_) | SymSlot::Callee(_) => Err(Fault::Unbound(name)),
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
            let Some(&expr) = m.store.items(exprs).and_then(|items| items.get(next)) else {
                return apply(m, stack, done[0], &done[1..]);
            };
            stack.push(Frame::Args { done, exprs, at: next, env });
            Ok(Control::Eval(expr, env))
        }
    }
}

fn apply(m: &mut Machine, stack: &mut Vec<Frame>, f: T, args: &[T]) -> Step {
    let callee = callee(m, f);
    let parts = m.store.items(f).ok_or(Fault::NotCallable(f))?;
    match (callee, parts) {
        (Some(Callee::Prim), &[_, name]) => call_prim(m, f, name, args),
        (Some(Callee::Closure), &[_, params, body, env]) => {
            // A variadic `(fn args body)` binds its one symbol to the list of all the arguments.
            if m.store.as_sym(params).is_some() {
                let all = m.store.list(args);
                let env = bind(m, env, params, all);
                return Ok(Control::Eval(body, env));
            }
            let arity = m.store.items(params).ok_or(Fault::NotCallable(f))?.len();
            if arity != args.len() {
                return Err(Fault::Arity("closure"));
            }
            let env = bind_list(&mut m.store, env, params, args);
            Ok(Control::Eval(body, env))
        }
        (Some(Callee::Cont), &[_, ref frames @ ..]) => {
            let frames = frames.to_vec().into_iter().map(|t| term_frame(m, t)).collect::<Result<Vec<_>, _>>()?;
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
        SymSlot::Unknown | SymSlot::Unbound | SymSlot::Literal | SymSlot::Form(_) | SymSlot::Callee(_) => Err(Fault::NotCallable(f)),
    }
}
