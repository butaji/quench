//! KQ, the kernel language: closures, `let` (letrec*), `if`, quoted data, delimited continuations
//! (`reset`, `shift`) and the machine ops of `ops`. A program is read by the QuenchCode reader,
//! converted into a `Term`, and compiled to register code (`bc`) that `bcvm` runs.

mod bc;
mod bcvm;
mod mem;
pub mod native;
mod ops;
mod read;
pub mod image;
pub mod sys;

use std::cell::RefCell;
use std::collections::HashSet;

/// The kernel's hash: fixed keys, so a run costs the same instructions every time.
pub type Fixed = std::hash::BuildHasherDefault<std::collections::hash_map::DefaultHasher>;
use std::rc::Rc;

use mem::{K_BLOCK, K_CLO, K_INT64, K_KONT, K_PAIR, K_STR, Mem, W};

pub type Name = Rc<String>;

thread_local! {
    /// The words the last run's objects took (layout.qc S-ALLOCATED).
    static ALLOCATED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    /// The names of the program text, interned so scope lookup compares pointers (compile time only:
    /// a run's symbols are strings in its heap).
    static NAMES: RefCell<HashSet<Name, Fixed>> = RefCell::new(HashSet::default());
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

/// The forms of `src` as the seed reader reads them (src/kernel/read.rs).
pub fn read(src: &[u8]) -> Result<Vec<Value>, String> { read::read_all(src) }

/// The converted single program of `src`, inside the heap prelude's bindings.
fn program(src: &[u8]) -> Result<Rc<Term>, String> {
    let [form] = &read::read_all(src)?[..] else {
        return Err("a program is one expression".into());
    };
    prelude().iter().try_fold(compile(form)?, |body, part| {
        let prelude = read::read_all(format!("({part})").as_bytes())?;
        let [binds] = &prelude[..] else { unreachable!("a prelude part is one list") };
        let (names, inits) = bindings(binds)?;
        Ok(Rc::new(Term::Let(names, inits, body)))
    })
}

thread_local! {
    /// While `counting` runs: per function of each run, (name, instructions, entries).
    static COUNTS: RefCell<Option<Vec<(Name, u64, u64)>>> = const { RefCell::new(None) };
    /// While `counting` runs: the instructions each counted run may run.
    static LIMIT: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
}

/// Runs `f`, counting the instructions and entries of each function of the kernel runs it makes on
/// this thread: its result and the counts, one entry per function of each run. Each run stops with
/// an error after `limit` instructions (its counts are kept).
pub fn counting<T>(limit: u64, f: impl FnOnce() -> T) -> (T, Vec<(Name, u64, u64)>) {
    count_start(limit);
    let v = f();
    (v, count_stop())
}
fn count_start(limit: u64) { COUNTS.with(|c| *c.borrow_mut() = Some(Vec::new())); LIMIT.with(|l| l.set(limit)) }
fn count_stop() -> Vec<(Name, u64, u64)> { COUNTS.with(|c| c.borrow_mut().take()).unwrap_or_default() }

/// `text`'s forms as quoted data, a list (the reader's format check is the only check).
fn forms(text: &str) -> Result<Value, String> {
    Ok(read::read_all(text.as_bytes())?.into_iter().rev().fold(Value::Nil, |tail, x| Value::Pair(Rc::new((x, tail)))))
}

/// The heap prelude, the first bindings of every program: the layout and the collector, then the
/// object model (shapes), which allocates.
/// The prelude's parts, innermost first: each is a let around the rest, so its bindings are set
/// before the next part runs.
fn prelude() -> [String; 2] {
    [SHAPE.into(), format!("{LAYOUT}{HEAP}")]
}

const LAYOUT: &str = include_str!("../../qc/kernel/layout.qc");
const HEAP: &str = include_str!("../../qc/kernel/heap.qc");
const SHAPE: &str = include_str!("../../qc/kernel/shape.qc");

/// Reads the single program of `src` and compiles it to bytecode; the result runs it to its final value.
pub fn compile_bc(src: &[u8]) -> Result<impl FnOnce() -> Result<Value, String>, String> {
    let mut mem = Mem::new();
    let (codes, top) = bc::compile(&*program(src)?, &mut mem);
    Ok(move || match COUNTS.with(|c| c.borrow().is_some()) {
        false => bcvm::run(&codes, top, mem),
        true => {
            let mut counts = vec![(0, 0); codes.len()];
            let v = bcvm::run_counting::<true>(&codes, top, mem, &mut counts, LIMIT.with(|l| l.get()));
            COUNTS.with(|c| if let Some(all) = c.borrow_mut().as_mut() {
                all.extend(codes.iter().zip(counts).filter(|(_, c)| c.0 > 0).map(|(c, (n, e))| (c.name.clone(), n, e)))
            });
            v
        }
    })
}

/// The words the objects of this thread's last run took, headers included.
pub fn allocated_words() -> u64 { ALLOCATED.get() }

/// Reads the single program of `src` and runs it as bytecode; its final value.
pub fn run_source(src: &[u8]) -> Result<Value, String> {
    compile_bc(src)?()
}

/// A value as the program's output shows it.
/// Whether a symbol must print as a string literal to read back as the same symbol: it is empty, holds
/// a delimiter or a space, reads as a number, a boolean or nil, or starts with `#`.
fn needs_literal(s: &str) -> bool {
    s.is_empty() || s == "nil" || (s.starts_with('#') && s != "#t" && s != "#f") || s.chars().any(|c| c.is_whitespace() || "()\";'`,\\".contains(c)) || s.parse::<f64>().is_ok()
        || s.trim_start_matches(['+', '-']).trim_start_matches('.').starts_with(|c: char| c.is_ascii_digit())
}

/// A value as its text: a symbol's name as it is (a Lua string's bytes), anything else as `show` prints it.
pub fn text(v: &Value) -> String {
    match v {
        Value::Sym(s) => s.to_string(),
        _ => show(v),
    }
}

pub fn show(v: &Value) -> String { show_as(v, false) }

/// A value as text that reads back as the same value: a symbol that is not a plain token (a string
/// literal's text) is written as a string literal, which reads as that symbol.
pub fn write(v: &Value) -> String { show_as(v, true) }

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

fn lit(v: Value) -> Rc<Term> { Rc::new(Term::Lit(v)) }

/// The elements of a proper list, or None.
fn items(v: &Value) -> Option<Vec<Value>> {
    let (mut out, mut rest) = (Vec::new(), v);
    while let Value::Pair(p) = rest { out.push(p.0.clone()); rest = &p.1; }
    matches!(rest, Value::Nil).then_some(out)
}

fn sym(v: &Value) -> Option<&str> { if let Value::Sym(s) = v { Some(s) } else { None } }

/// Converts the form `v` into a `Term`: a symbol is a variable, except `#t` and `#f`, which are
/// themselves; a list is a form; anything else is itself.
fn compile(v: &Value) -> Result<Rc<Term>, String> {
    match v {
        Value::Sym(s) if matches!(s.as_str(), "#t" | "#f") => Ok(lit(v.clone())),
        Value::Sym(s) => Ok(Rc::new(Term::Var(s.clone()))),
        Value::Pair(_) => node(&items(v).ok_or("a form is a proper list")?),
        _ => Ok(lit(v.clone())),
    }
}

fn compile_all(vs: &[Value]) -> Result<Rc<[Rc<Term>]>, String> {
    Ok(vs.iter().map(compile).collect::<Result<Vec<_>, String>>()?.into())
}

/// The names of a parameter list.
fn params(v: &Value) -> Result<Rc<[Name]>, String> {
    let list = items(v).ok_or("the parameters are not a list")?;
    Ok(list.iter().map(|p| sym(p).map(intern).ok_or("parameter is not a symbol")).collect::<Result<Vec<_>, _>>()?.into())
}

fn node(form: &[Value]) -> Result<Rc<Term>, String> {
    let Some((head, args)) = form.split_first() else {
        return Ok(lit(Value::Nil));
    };
    let malformed = |form: &str| format!("malformed {form}");
    match (sym(head), args) {
        (Some("fn"), [ps, body]) => Ok(Rc::new(Term::Fn(params(ps)?, compile(body)?))),
        (Some("let"), [binds, body]) => {
            let (names, inits) = bindings(binds)?;
            Ok(Rc::new(Term::Let(names, inits, compile(body)?)))
        }
        (Some("if"), [c, t, e]) => Ok(Rc::new(Term::If(compile(c)?, compile(t)?, compile(e)?))),
        (Some("quote"), [d]) => Ok(lit(d.clone())),
        (Some("reset"), [body]) => Ok(Rc::new(Term::Reset(compile(body)?))),
        (Some("shift"), [k, body]) => {
            let k = intern(sym(k).ok_or_else(|| malformed("shift"))?);
            Ok(Rc::new(Term::Shift(k, compile(body)?)))
        }
        (Some(form @ ("fn" | "let" | "if" | "quote" | "reset" | "shift")), _) => Err(malformed(form)),
        (Some(name), _) if name.starts_with('%') => {
            let i = ops::find(name).ok_or_else(|| format!("unknown op {name}"))?;
            let arity = ops::OPS[i].1;
            if arity != args.len() {
                return Err(format!("{name} takes {arity} operands, got {}", args.len()));
            }
            Ok(Rc::new(Term::Op(i, compile_all(args)?)))
        }
        _ => Ok(Rc::new(Term::App(compile_all(form)?))),
    }
}

/// The names and inits of a `let`'s binding list.
fn bindings(binds: &Value) -> Result<(Rc<[Name]>, Rc<[Rc<Term>]>), String> {
    let pairs = items(binds).ok_or("malformed let")?.iter().map(|p| match items(p).as_deref() {
        Some([x, e]) => Ok((intern(sym(x).ok_or("binding is not a symbol")?), compile(e)?)),
        other => Err(format!("malformed let binding {:?}", other.map(<[Value]>::len))),
    }).collect::<Result<Vec<_>, String>>()?;
    let (names, inits): (Vec<Name>, Vec<Rc<Term>>) = pairs.into_iter().unzip();
    Ok((names.into(), inits.into()))
}
