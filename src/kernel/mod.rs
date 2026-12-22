//! KQ, the kernel language: closures, `let` (letrec*), `if`, quoted data, delimited continuations
//! (`reset`, `shift`) and the machine ops of `ops`. A program is read by the QuenchCode reader,
//! converted into a `Term`, and compiled to register code (`bc`) that `bcvm` runs.

mod bc;
mod bcvm;
mod heap;
mod ops;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use crate::block::{Atom, Blocks, Ref};
use crate::qc::reader::read_all;
use heap::Ptr;

pub type Name = Rc<String>;

thread_local! {
    static SYMS: RefCell<HashSet<Name>> = RefCell::new(HashSet::new());
}

/// A KQ value. Booleans are the symbols `#t` and `#f`; only the int 0 and `#f` are false.
#[derive(Clone)]
pub enum Value {
    Int(i64),
    Float(f64),
    Sym(Name),
    Nil,
    Pair(Rc<(Value, Value)>),
    /// A mutable object of the run's heap: a block, a closure or a continuation.
    Ptr(Ptr),
}

/// A converted program. `App` and `Op` hold their operands in order, the head of `App` first.
pub enum Term {
    Lit(Value),
    Var(Name),
    Fn(Rc<[Name]>, Rc<Term>),
    Let(Rc<[Name]>, Rc<[Rc<Term>]>, Rc<Term>),
    If(Rc<Term>, Rc<Term>, Rc<Term>),
    Reset(Rc<Term>),
    Shift(Name, Rc<Term>),
    App(Rc<[Rc<Term>]>),
    Op(usize, Rc<[Rc<Term>]>),
}

impl Value {
    fn truthy(&self) -> bool {
        !matches!(self, Value::Int(0)) && !matches!(self, Value::Sym(s) if &**s == "#f")
    }
}

/// The converted single program of `src`.
fn program(src: &[u8]) -> Result<Rc<Term>, String> {
    let mut b = Blocks::default();
    let forms = read_all(&mut b, src)?;
    let [form] = b.list(forms).unwrap_or_default() else {
        return Err("a program is one expression".into());
    };
    compile(&b, *form)
}

/// Reads the single program of `src` and compiles it to bytecode; the result runs it to its final value.
pub fn compile_bc(src: &[u8]) -> Result<impl FnOnce() -> Result<Value, String>, String> {
    let (codes, top) = bc::compile(&*program(src)?);
    Ok(move || bcvm::run(&codes, top))
}

/// Reads the single program of `src` and runs it as bytecode; its final value.
pub fn run_bc_source(src: &[u8]) -> Result<Value, String> {
    compile_bc(src)?()
}

/// The same as `run_bc_source`: the kernel has one evaluator.
pub fn run_source(src: &[u8]) -> Result<Value, String> {
    run_bc_source(src)
}

/// A value as the program's output shows it.
/// Whether a symbol must print as a string literal to read back as the same symbol: it is empty, holds
/// a delimiter or a space, reads as a number, a boolean or nil, or starts with `#`.
fn needs_literal(s: &str) -> bool {
    s.is_empty() || s == "nil" || s.starts_with('#') || s.chars().any(|c| c.is_whitespace() || "()\";'`,\\".contains(c)) || s.parse::<f64>().is_ok()
        || s.trim_start_matches(['+', '-']).trim_start_matches('.').starts_with(|c: char| c.is_ascii_digit())
}

/// A value as its text: a symbol's name as it is (a Lua string's bytes), anything else as `show` prints it.
pub fn text(v: &Value) -> String {
    match v {
        Value::Sym(s) => s.to_string(),
        _ => show(v),
    }
}

pub fn show(v: &Value) -> String {
    show_as(v, false)
}

/// A value as text that reads back as the same value: a symbol that is not a plain token (a string
/// literal's text) is written as a string literal, which reads as that symbol.
pub fn write(v: &Value) -> String {
    show_as(v, true)
}

fn show_as(v: &Value, readable: bool) -> String {
    let show = |v: &Value| show_as(v, readable);
    match v {
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format!("{f:?}"),
        Value::Sym(s) if readable && needs_literal(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
        Value::Sym(s) => s.to_string(),
        Value::Nil => "()".into(),
        Value::Pair(_) => {
            let mut parts = Vec::new();
            let mut rest = v;
            while let Value::Pair(p) = rest { parts.push(show(&p.0)); rest = &p.1; }
            if !matches!(rest, Value::Nil) { parts.push(format!(". {}", show(rest))); }
            format!("({})", parts.join(" "))
        }
        Value::Ptr(p) => format!("#<heap {p}>"),
    }
}

/// The interned symbol `s`: equal symbols share one `Rc`, so symbol equality is pointer equality.
fn intern(s: &str) -> Name {
    SYMS.with(|t| {
        let mut t = t.borrow_mut();
        if let Some(n) = t.get(&s.to_string()) {
            return n.clone();
        }
        let n: Name = Rc::new(s.to_string());
        t.insert(n.clone());
        n
    })
}

fn lit(v: Value) -> Rc<Term> {
    Rc::new(Term::Lit(v))
}

/// Converts the form at `r` into a `Term`.
fn compile(b: &Blocks, r: Ref) -> Result<Rc<Term>, String> {
    match b.atom(r) {
        Atom::Int(i) => Ok(lit(Value::Int(i))),
        Atom::Float(f) => Ok(lit(Value::Float(f))),
        Atom::Bool(t) => Ok(lit(Value::Sym(intern(if t { "#t" } else { "#f" })))),
        Atom::Nil => Ok(lit(Value::Nil)),
        Atom::Sym(_) => Ok(Rc::new(Term::Var(intern(b.sym(r).unwrap_or_default())))),
        Atom::Str(s) => Ok(lit(Value::Sym(intern(&String::from_utf8_lossy(s))))),
        Atom::Node(_) => node(b, b.list(r).unwrap_or_default()),
    }
}

fn compile_all(b: &Blocks, refs: &[Ref]) -> Result<Rc<[Rc<Term>]>, String> {
    Ok(refs.iter().map(|&r| compile(b, r)).collect::<Result<Vec<_>, String>>()?.into())
}

fn node(b: &Blocks, items: &[Ref]) -> Result<Rc<Term>, String> {
    let Some((&head, args)) = items.split_first() else {
        return Ok(lit(Value::Nil));
    };
    let malformed = |form: &str| format!("malformed {form}");
    match (b.sym(head), args) {
        (Some("fn"), &[params, body]) => {
            let names: Rc<[Name]> = b.list(params).unwrap_or_default().iter().map(|&p| Ok(intern(b.sym(p).ok_or("parameter is not a symbol")?))).collect::<Result<Vec<_>, String>>()?.into();
            Ok(Rc::new(Term::Fn(names, compile(b, body)?)))
        }
        (Some("let"), &[binds, body]) => {
            let pairs = b.list(binds).unwrap_or_default().iter().map(|&p| match b.list(p) {
                Some(&[x, e]) => Ok((intern(b.sym(x).ok_or("binding is not a symbol")?), e)),
                _ => Err(malformed("let binding")),
            }).collect::<Result<Vec<_>, String>>()?;
            let names: Rc<[Name]> = pairs.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>().into();
            let inits = pairs.iter().map(|&(_, e)| compile(b, e)).collect::<Result<Vec<_>, String>>()?;
            Ok(Rc::new(Term::Let(names, inits.into(), compile(b, body)?)))
        }
        (Some("if"), &[c, t, e]) => Ok(Rc::new(Term::If(compile(b, c)?, compile(b, t)?, compile(b, e)?))),
        (Some("quote"), &[d]) => Ok(lit(datum(b, d)?)),
        (Some("reset"), &[body]) => Ok(Rc::new(Term::Reset(compile(b, body)?))),
        (Some("shift"), &[k, body]) => {
            let k = intern(b.sym(k).ok_or_else(|| malformed("shift"))?);
            Ok(Rc::new(Term::Shift(k, compile(b, body)?)))
        }
        (Some(form @ ("fn" | "let" | "if" | "quote" | "reset" | "shift")), _) => Err(malformed(form)),
        (Some(name), _) if name.starts_with('%') => {
            let i = ops::find(name).ok_or_else(|| format!("unknown op {name}"))?;
            let arity = ops::OPS[i].1;
            if arity != args.len() {
                return Err(format!("{name} takes {arity} operands, got {}", args.len()));
            }
            Ok(Rc::new(Term::Op(i, compile_all(b, args)?)))
        }
        _ => Ok(Rc::new(Term::App(compile_all(b, items)?))),
    }
}

/// The value of a quoted datum: symbols, numbers, and lists as chains of pairs.
fn datum(b: &Blocks, r: Ref) -> Result<Value, String> {
    match b.atom(r) {
        Atom::Int(i) => Ok(Value::Int(i)),
        Atom::Float(f) => Ok(Value::Float(f)),
        Atom::Bool(t) => Ok(Value::Sym(intern(if t { "#t" } else { "#f" }))),
        Atom::Nil => Ok(Value::Nil),
        Atom::Sym(_) => Ok(Value::Sym(intern(b.sym(r).unwrap_or_default()))),
        Atom::Str(s) => Ok(Value::Sym(intern(&String::from_utf8_lossy(s)))),
        Atom::Node(_) => b.list(r).unwrap_or_default().iter().rev().try_fold(Value::Nil, |tail, &x| Ok(Value::Pair(Rc::new((datum(b, x)?, tail))))),
    }
}
