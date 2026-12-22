//! KQ, the kernel language: closures, `let` (letrec*), `if`, quoted data, delimited continuations
//! (`reset`, `shift`) and the machine ops of `ops`. A program is read by the QuenchCode reader,
//! converted into a `Term`, and compiled to register code (`bc`) that `bcvm` runs.

mod bc;
mod bcvm;
mod mem;
mod ops;

use std::cell::RefCell;
use std::collections::HashSet;
use std::rc::Rc;

use crate::block::{Atom, Blocks, Ref};
use crate::qc::reader::read_all;
use mem::{K_BLOCK, K_CLO, K_INT64, K_KONT, K_PAIR, K_STR, Mem, W};

pub type Name = Rc<String>;

thread_local! {
    /// The names of the program text, interned so scope lookup compares pointers (compile time only:
    /// a run's symbols are strings in its heap).
    static NAMES: RefCell<HashSet<Name>> = RefCell::new(HashSet::new());
}

/// A KQ value at the edge of a run: a literal of the program text, or what a run returns. In a run a
/// value is one word of `mem` (layout.qc); booleans are the symbols `#t` and `#f`.
#[derive(Clone)]
pub enum Value {
    Int(i64),
    Float(f64),
    Sym(Name),
    Nil,
    Pair(Rc<(Value, Value)>),
    /// A mutable object (a block, a closure, a continuation), shown by its kind.
    Obj(String),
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

/// The converted single program of `src`.
fn program(src: &[u8]) -> Result<Rc<Term>, String> {
    let mut b = Blocks::default();
    let forms = read_all(&mut b, src)?;
    let [form] = b.list(forms).unwrap_or_default() else {
        return Err("a program is one expression".into());
    };
    let user = compile(&b, *form)?;
    let mut p = Blocks::default();
    let prelude = format!("({LAYOUT}{HEAP})");
    let binds = read_all(&mut p, prelude.as_bytes())?;
    let Some(&[binds]) = p.list(binds) else { unreachable!("the prelude is one list") };
    let (names, inits) = bindings(&p, binds)?;
    Ok(Rc::new(Term::Let(names, inits, user)))
}

thread_local! {
    /// While `counting` runs: per function of each run, (name, instructions, entries).
    static COUNTS: RefCell<Option<Vec<(Name, u64, u64)>>> = const { RefCell::new(None) };
}

/// Runs `f`, counting the instructions and entries of each function of the kernel runs it makes on
/// this thread: its result and the counts, one entry per function of each run.
pub fn counting<T>(f: impl FnOnce() -> T) -> (T, Vec<(Name, u64, u64)>) {
    COUNTS.with(|c| *c.borrow_mut() = Some(Vec::new()));
    let v = f();
    (v, COUNTS.with(|c| c.borrow_mut().take()).unwrap_or_default())
}

/// The heap prelude: the layout and the collector, the first bindings of every program.
const LAYOUT: &str = include_str!("../../qc/kernel/layout.qc");
const HEAP: &str = include_str!("../../qc/kernel/heap.qc");

/// Reads the single program of `src` and compiles it to bytecode; the result runs it to its final value.
pub fn compile_bc(src: &[u8]) -> Result<impl FnOnce() -> Result<Value, String>, String> {
    let mut mem = Mem::new();
    let (codes, top) = bc::compile(&*program(src)?, &mut mem);
    Ok(move || match COUNTS.with(|c| c.borrow().is_some()) {
        false => bcvm::run(&codes, top, mem),
        true => {
            let mut counts = vec![(0, 0); codes.len()];
            let v = bcvm::run_counting::<true>(&codes, top, mem, &mut counts);
            COUNTS.with(|c| if let Some(all) = c.borrow_mut().as_mut() {
                all.extend(codes.iter().zip(counts).filter(|(_, c)| c.0 > 0).map(|(c, (n, e))| (c.name.clone(), n, e)))
            });
            v
        }
    })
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
        Value::Obj(s) => s.clone(),
    }
}

/// The edge value of the word `w`: numbers and symbols, and pairs read out of the heap.
fn lift(w: W) -> Value {
    if w.is_small() { return Value::Int(w.small_of()) }
    if w.is_float() { return Value::Float(w.as_float()) }
    if w == W::FALSE || w == W::TRUE { return Value::Sym(intern(if w == W::TRUE { "#t" } else { "#f" })) }
    if !w.is_ptr() { return Value::Nil }
    match mem::kind_of(w) {
        K_PAIR => Value::Pair(Rc::new((lift(mem::get(w, mem::PAIR_CAR)), lift(mem::get(w, mem::PAIR_CDR))))),
        K_INT64 => Value::Int(mem::get(w, 1).0 as i64),
        K_STR => Value::Sym(Rc::new(String::from_utf8_lossy(mem::str_bytes(w)).into_owned())),
        K_BLOCK => Value::Obj(format!("#<block {}>", mem::size_of(w))),
        K_CLO => Value::Obj("#<fn>".into()),
        K_KONT => Value::Obj("#<cont>".into()),
        _ => Value::Obj("#<object>".into()),
    }
}

/// The word of the literal `v`; its pairs and big ints go to the static region.
fn lower(mem: &mut Mem, v: &Value) -> W {
    match v {
        Value::Int(i) => W::small(*i).unwrap_or_else(|| { let b = mem.alloc_static(K_INT64, 1); mem::set(b, 1, W(*i as u64)); b }),
        Value::Float(f) => W::float(*f),
        Value::Sym(s) if &***s == "#t" => W::TRUE,
        Value::Sym(s) if &***s == "#f" => W::FALSE,
        Value::Sym(s) => mem.static_str(s.as_bytes()),
        Value::Nil | Value::Obj(_) => W::NIL,
        Value::Pair(p) => {
            let (a, d) = (lower(mem, &p.0), lower(mem, &p.1));
            let w = mem.alloc_static(K_PAIR, 2);
            mem::set(w, mem::PAIR_CAR, a);
            mem::set(w, mem::PAIR_CDR, d);
            w
        }
    }
}

/// A word as the program's output shows it.
fn show_w(w: W) -> String { show(&lift(w)) }

/// The interned symbol `s`: equal symbols share one `Rc`, so symbol equality is pointer equality.
fn intern(s: &str) -> Name {
    NAMES.with(|t| {
        let mut t = t.borrow_mut();
        if let Some(n) = t.get(&s.to_string()) { return n.clone() }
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
            let (names, inits) = bindings(b, binds)?;
            Ok(Rc::new(Term::Let(names, inits, compile(b, body)?)))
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

/// The names and inits of a `let`'s binding list.
fn bindings(b: &Blocks, binds: Ref) -> Result<(Rc<[Name]>, Rc<[Rc<Term>]>), String> {
    let pairs = b.list(binds).unwrap_or_default().iter().map(|&p| match b.list(p) {
        Some(&[x, e]) => Ok((intern(b.sym(x).ok_or("binding is not a symbol")?), e)),
        _ => Err(format!("malformed let binding {:?}", b.list(p).map(|l| l.len()))),
    }).collect::<Result<Vec<_>, String>>()?;
    let names: Rc<[Name]> = pairs.iter().map(|(n, _)| n.clone()).collect::<Vec<_>>().into();
    let inits = pairs.iter().map(|&(_, e)| compile(b, e)).collect::<Result<Vec<_>, String>>()?;
    Ok((names, inits.into()))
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
