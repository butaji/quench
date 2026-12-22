//! KQ, the kernel language: closures, `let` (letrec*), `if`, quoted data, delimited continuations
//! (`reset`, `shift`) and the machine ops of `ops`. A program is read by the QuenchCode reader and
//! converted once into a `Term`; `machine` evaluates it with an explicit continuation stack, so no
//! evaluation recurses on the Rust stack.

pub mod tests;
mod bc;
mod bcvm;
mod machine;
mod ops;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use crate::block::{Atom, Blocks, Ref};
use crate::qc::reader::read_all;
use machine::Frame;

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
    Block(Rc<RefCell<Vec<Value>>>),
    Closure(Rc<Closure>),
    Cont(Rc<Vec<Frame>>),
    Clo(Rc<bcvm::Clo>),
    Kont(Rc<bcvm::Kont>),
}

pub struct Closure {
    params: Rc<[Name]>,
    body: Rc<Term>,
    env: Link,
}

/// The bindings of one `let` (or one application of a closure), chained to the enclosing ones.
pub struct Env {
    vals: RefCell<Vec<Value>>,
    up: Link,
}

pub type Link = Option<Rc<Env>>;

/// A converted program. `App` and `Op` hold their operands in order, the head of `App` first.
pub enum Term {
    Lit(Value),
    /// A variable: its name, and its static address (None: unbound).
    Var(Option<(usize, usize)>, Name),
    Fn(Rc<[Name]>, Rc<Term>),
    Let(Rc<[Name]>, Rc<[Rc<Term>]>, Rc<Term>),
    If(Rc<Term>, Rc<Term>, Rc<Term>),
    Reset(Rc<Term>),
    Shift(Name, Rc<Term>),
    App(Rc<[Rc<Term>]>),
    Op(usize, Rc<[Rc<Term>]>),
}

impl Term {
    fn operands(&self) -> &[Rc<Term>] {
        match self {
            Term::App(xs) | Term::Op(_, xs) => xs,
            _ => &[],
        }
    }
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
    compile(&b, *form, &mut Vec::new())
}

/// Reads the single program of `src` and runs it on the CEK machine; its final value.
pub fn run_source(src: &[u8]) -> Result<Value, String> {
    machine::run(program(src)?)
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

/// A value as the program's output shows it.
pub fn show(v: &Value) -> String {
    show_as(v, false)
}

/// A value as text that reads back as the same value: a symbol that is not a plain token (a string
/// literal's text) is written as a string literal, which reads as that symbol.
pub fn write(v: &Value) -> String {
    show_as(v, true)
}

fn plain_token(s: &str) -> bool {
    !s.is_empty() && s.parse::<f64>().is_err() && s.bytes().all(|c| c > b' ' && c < 127 && !b"()'\"`,;|\\".contains(&c))
}

fn show_as(v: &Value, readable: bool) -> String {
    let show = |v: &Value| show_as(v, readable);
    match v {
        Value::Int(i) => i.to_string(),
        Value::Float(f) => format!("{f:?}"),
        Value::Sym(s) if readable && !plain_token(s) => format!("{:?}", s.as_str()),
        Value::Sym(s) => s.to_string(),
        Value::Nil => "()".into(),
        Value::Pair(_) => {
            let mut parts = Vec::new();
            let mut rest = v;
            while let Value::Pair(p) = rest { parts.push(show(&p.0)); rest = &p.1; }
            if !matches!(rest, Value::Nil) { parts.push(format!(". {}", show(rest))); }
            format!("({})", parts.join(" "))
        }
        Value::Block(b) => format!("#<block {}>", b.borrow().len()),
        Value::Closure(_) | Value::Clo(_) => "#<fn>".into(),
        Value::Cont(_) | Value::Kont(_) => "#<cont>".into(),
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

/// The frames in scope at a form, innermost last: each frame is the names one `let`, `fn` or `shift`
/// binds, and the machine's environment has the same frames in the same order.
type Scope = Vec<Rc<[Name]>>;

/// The static address of a variable: its frame's distance outward and its index in that frame.
fn address(sc: &Scope, n: &Name) -> Option<(usize, usize)> {
    sc.iter().rev().enumerate().find_map(|(d, names)| names.iter().position(|x| Rc::ptr_eq(x, n)).map(|i| (d, i)))
}

/// Converts the form at `r` into a `Term`, in the scope `sc`.
fn compile(b: &Blocks, r: Ref, sc: &mut Scope) -> Result<Rc<Term>, String> {
    match b.atom(r) {
        Atom::Int(i) => Ok(lit(Value::Int(i))),
        Atom::Float(f) => Ok(lit(Value::Float(f))),
        Atom::Bool(t) => Ok(lit(Value::Sym(intern(if t { "#t" } else { "#f" })))),
        Atom::Nil => Ok(lit(Value::Nil)),
        Atom::Sym(_) => {
            let n = intern(b.sym(r).unwrap_or_default());
            Ok(Rc::new(Term::Var(address(sc, &n), n)))
        }
        Atom::Str(t) => Ok(lit(Value::Sym(intern(&String::from_utf8_lossy(t))))),
        Atom::Node(_) => node(b, b.list(r).unwrap_or_default(), sc),
    }
}

fn compile_all(b: &Blocks, refs: &[Ref], sc: &mut Scope) -> Result<Rc<[Rc<Term>]>, String> {
    Ok(refs.iter().map(|&r| compile(b, r, sc)).collect::<Result<Vec<_>, String>>()?.into())
}

/// Converts `body` in `sc` with one more frame `names` in scope.
fn under(b: &Blocks, names: Rc<[Name]>, body: Ref, sc: &mut Scope) -> Result<Rc<Term>, String> {
    sc.push(names);
    let t = compile(b, body, sc);
    sc.pop();
    t
}

fn node(b: &Blocks, items: &[Ref], sc: &mut Scope) -> Result<Rc<Term>, String> {
    let Some((&head, args)) = items.split_first() else {
        return Ok(lit(Value::Nil));
    };
    let malformed = |form: &str| format!("malformed {form}");
    match (b.sym(head), args) {
        (Some("fn"), &[params, body]) => {
            let names: Rc<[Name]> = b.list(params).unwrap_or_default().iter().map(|&p| Ok(intern(b.sym(p).ok_or("parameter is not a symbol")?))).collect::<Result<Vec<_>, String>>()?.into();
            Ok(Rc::new(Term::Fn(names.clone(), under(b, names, body, sc)?)))
        }
        (Some("let"), &[binds, body]) => {
            let pairs = b.list(binds).unwrap_or_default().iter().map(|&p| match b.list(p) {
                Some(&[x, e]) => Ok((intern(b.sym(x).ok_or("binding is not a symbol")?), e)),
                _ => Err(malformed("let binding")),
            }).collect::<Result<Vec<_>, String>>()?;
            let names: Rc<[Name]> = pairs.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>().into();
            sc.push(names.clone());
            let inits = pairs.iter().map(|&(_, e)| compile(b, e, sc)).collect::<Result<Vec<_>, String>>();
            let body = compile(b, body, sc);
            sc.pop();
            Ok(Rc::new(Term::Let(names, inits?.into(), body?)))
        }
        (Some("if"), &[c, t, e]) => Ok(Rc::new(Term::If(compile(b, c, sc)?, compile(b, t, sc)?, compile(b, e, sc)?))),
        (Some("quote"), &[d]) => Ok(lit(datum(b, d)?)),
        (Some("reset"), &[body]) => Ok(Rc::new(Term::Reset(compile(b, body, sc)?))),
        (Some("shift"), &[k, body]) => {
            let k = intern(b.sym(k).ok_or_else(|| malformed("shift"))?);
            Ok(Rc::new(Term::Shift(k.clone(), under(b, Rc::new([k]), body, sc)?)))
        }
        (Some(form @ ("fn" | "let" | "if" | "quote" | "reset" | "shift")), _) => Err(malformed(form)),
        (Some(name), _) if name.starts_with('%') => {
            let i = ops::find(name).ok_or_else(|| format!("unknown op {name}"))?;
            let arity = ops::OPS[i].1;
            if arity != args.len() {
                return Err(format!("{name} takes {arity} operands, got {}", args.len()));
            }
            Ok(Rc::new(Term::Op(i, compile_all(b, args, sc)?)))
        }
        _ => Ok(Rc::new(Term::App(compile_all(b, items, sc)?))),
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
        Atom::Str(t) => Ok(Value::Sym(intern(&String::from_utf8_lossy(t)))),
        Atom::Node(_) => b.list(r).unwrap_or_default().iter().rev().try_fold(Value::Nil, |tail, &x| Ok(Value::Pair(Rc::new((datum(b, x)?, tail))))),
    }
}
