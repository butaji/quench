
mod mem;
pub mod native;
mod ops;
mod read;
pub mod image;
pub mod sys;
mod walk;

use std::cell::RefCell;
use std::collections::HashSet;

pub type Fixed = std::hash::BuildHasherDefault<std::collections::hash_map::DefaultHasher>;
use std::rc::Rc;

use mem::{K_BLOCK, K_CLO, K_INT64, K_PAIR, K_STR, Mem, W};

pub type Name = Rc<String>;

thread_local! {
    static ALLOCATED: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
    static NAMES: RefCell<HashSet<Name, Fixed>> = RefCell::new(HashSet::default());
}

#[derive(Clone)]
pub enum Value {
    Int(i64),
    Float(f64),
    Sym(Name),
    /// A string whose bytes are not UTF-8 (a lone surrogate in WTF-8, say): written with \x escapes, so it keeps every byte.
    Bytes(Rc<Vec<u8>>),
    Bool(bool),
    Nil,
    Pair(Rc<(Value, Value)>),
    /// A K-BLOCK of words, written `#[ w1 w2 ... ]`, or `#N=#[ ... ]` when it is reached again as `#N#`:
    /// data built at build time, shared and cyclic blocks included, travels into an image this way.
    Block(Option<u32>, Rc<Vec<Value>>),
    Ref(u32),
    Obj(String),
}

pub enum Term {
    Lit(Value),
    Var(Name),
    Fn(Rc<[Name]>, Rc<Term>),
    Let(Rc<[Name]>, Rc<[Rc<Term>]>, Rc<Term>),
    If(Rc<Term>, Rc<Term>, Rc<Term>),
    App(Rc<[Rc<Term>]>),
    Op(usize, Rc<[Rc<Term>]>),
}

pub fn read(src: &[u8]) -> Result<Vec<Value>, String> { read::read_all(src) }

pub fn list(xs: impl IntoIterator<Item = Value, IntoIter: DoubleEndedIterator>) -> Value {
    xs.into_iter().rev().fold(Value::Nil, |tail, x| Value::Pair(Rc::new((x, tail))))
}

fn program(src: &[u8]) -> Result<Rc<Term>, String> {
    let [form] = &read::read_all(src)?[..] else {
        return Err("a program is one expression".into());
    };
    prelude()?.iter().try_fold(compile(form)?, |body, part| {
        let prelude = read::read_all(format!("({part})").as_bytes())?;
        let [binds] = &prelude[..] else { unreachable!("a prelude part is one list") };
        let (names, inits) = bindings(binds)?;
        Ok(Rc::new(Term::Let(names, inits, body)))
    })
}

thread_local! {
    static COUNTS: RefCell<Option<Vec<(Name, u64, u64)>>> = const { RefCell::new(None) };
    static LIMIT: std::cell::Cell<u64> = const { std::cell::Cell::new(u64::MAX) };
}

fn count_start(limit: u64) { COUNTS.with(|c| *c.borrow_mut() = Some(Vec::new())); LIMIT.with(|l| l.set(limit)) }
fn count_stop() -> Vec<(Name, u64, u64)> { COUNTS.with(|c| c.borrow_mut().take()).unwrap_or_default() }

fn forms(text: &str) -> Result<Value, String> {
    Ok(list(read::read_all(text.as_bytes())?))
}

static ROOT: std::sync::OnceLock<String> = std::sync::OnceLock::new();

pub fn set_root(path: &str) { let _ = ROOT.set(path.to_string()); }

pub fn files(group: &str) -> Result<Vec<String>, String> {
    let rows = read(source("qc/files.qc")?.as_bytes())?.into_iter().flat_map(|l| sys::items(&l)).map(|r| sys::items(&r));
    Ok(rows.filter(|r| r.first().is_some_and(|h| text(h) == group)).flat_map(|r| r[1..].iter().map(text).collect::<Vec<_>>()).collect())
}

pub fn source(rel: &str) -> Result<String, String> {
    let root = ROOT.get().ok_or("no QC source root was set")?;
    std::fs::read_to_string(format!("{root}/{rel}")).map_err(|e| format!("{rel}: {e}"))
}

fn prelude() -> Result<[String; 2], String> {
    Ok([source("qc/kernel/shape.qc")?, format!("{LAYOUT}{}", source("qc/kernel/heap.qc")?)])
}

const LAYOUT: &str = include_str!("../../qc/kernel/layout.qc");

pub fn allocated_words() -> u64 { ALLOCATED.get() }

pub fn run_source(src: &[u8]) -> Result<Value, String> {
    let program = program(src)?;
    let mut counts = COUNTS.with(|c| c.borrow_mut().take());
    let v = walk::run(&program, Mem::new(), counts.as_mut(), LIMIT.with(|l| l.get()));
    COUNTS.with(|c| if counts.is_some() { *c.borrow_mut() = counts });
    v
}

fn needs_literal(s: &str) -> bool {
    s.is_empty() || s == "nil" || s.starts_with('#') || s.chars().any(|c| c.is_whitespace() || "()\";'`,\\".contains(c)) || (s.starts_with(|c: char| "+-.iInN".contains(c)) && s.parse::<f64>().is_ok())
        || s.trim_start_matches(['+', '-']).trim_start_matches('.').starts_with(|c: char| c.is_ascii_digit())
}

fn float_text(f: f64) -> String { if f.is_infinite() { format!("{:?}e999", f.signum()) } else { format!("{f:?}") } }
pub fn text(v: &Value) -> String { show_as(v, false) }

pub fn write(v: &Value) -> String { show_as(v, true) }

fn show_as(v: &Value, readable: bool) -> String {
    let show = |v: &Value| show_as(v, readable);
    match v {
        Value::Int(i) => i.to_string(),
        Value::Float(f) => float_text(*f),
        Value::Sym(s) if readable && needs_literal(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
        Value::Sym(s) => s.to_string(),
        Value::Bytes(b) if readable => format!("\"{}\"", b.iter().map(|&c| if c == b'"' || c == b'\\' { format!("\\{}", c as char) } else if (32..127).contains(&c) { (c as char).to_string() } else { format!("\\x{c:02x}") }).collect::<String>()),
        Value::Bytes(b) => String::from_utf8_lossy(b).into_owned(),
        Value::Bool(b) => (if *b { "#t" } else { "#f" }).into(),
        Value::Nil => "()".into(),
        Value::Pair(_) => {
            let mut parts = Vec::new();
            let mut rest = v;
            while let Value::Pair(p) = rest { parts.push(show(&p.0)); rest = &p.1; }
            if !matches!(rest, Value::Nil) { parts.push(format!(". {}", show(rest))); }
            format!("({})", parts.join(" "))
        }
        Value::Block(l, ws) if readable => format!("{}#[{} ]", l.map_or(String::new(), |l| format!("#{l}=")), ws.iter().map(|w| format!(" {}", show(w))).collect::<String>()),
        Value::Block(_, ws) => format!("#<block {}>", ws.len()),
        Value::Ref(l) => format!("#{l}#"),
        Value::Obj(s) => s.clone(),
    }
}

fn lift(w: W) -> Value {
    let mut l = Lift { seen: std::collections::HashMap::new(), labels: std::collections::HashMap::new() };
    l.scan(w);
    l.go(w)
}

impl Lift { fn go(&mut self, w: W) -> Value {
    if w.is_small() { return Value::Int(w.small_of()) }
    if w.is_float() { return Value::Float(w.as_float()) }
    if w == W::FALSE || w == W::TRUE { return Value::Bool(w == W::TRUE) }
    if !w.is_ptr() { return Value::Nil }
    match mem::kind_of(w) {
        K_PAIR => Value::Pair(Rc::new((self.go(mem::get(w, mem::PAIR_CAR)), self.go(mem::get(w, mem::PAIR_CDR))))),
        K_INT64 => Value::Int(mem::get(w, 1).0 as i64),
        K_STR => match std::str::from_utf8(mem::str_bytes(w)) { Ok(t) => Value::Sym(Rc::new(t.to_owned())), Err(_) => Value::Bytes(Rc::new(mem::str_bytes(w).to_vec())) },
        K_BLOCK => self.block(w),
        K_CLO => Value::Obj("#<fn>".into()),
        _ => Value::Obj("#<object>".into()),
    }
} }

// Blocks reached more than once get a label, so shared and cyclic data keep their shape.
struct Lift { seen: std::collections::HashMap<u64, u32>, labels: std::collections::HashMap<u64, u32> }

impl Lift {
    fn scan(&mut self, w: W) {
        if !w.is_ptr() { return }
        match mem::kind_of(w) {
            K_PAIR => { self.scan(mem::get(w, mem::PAIR_CAR)); self.scan(mem::get(w, mem::PAIR_CDR)) }
            K_BLOCK => {
                let n = self.seen.entry(w.0).or_insert(0);
                *n += 1;
                if *n == 1 { for i in 1..=mem::size_of(w) { self.scan(mem::get(w, i)) } }
            }
            _ => {}
        }
    }
    fn block(&mut self, w: W) -> Value {
        if let Some(&l) = self.labels.get(&w.0) { return Value::Ref(l) }
        let label = (self.seen.get(&w.0).copied().unwrap_or(0) > 1).then(|| { let l = self.labels.len() as u32; self.labels.insert(w.0, l); l });
        Value::Block(label, Rc::new((1..=mem::size_of(w)).map(|i| self.go(mem::get(w, i))).collect()))
    }
}

fn lower(mem: &mut Mem, v: &Value, labels: &mut std::collections::HashMap<u32, W>) -> W {
    match v {
        Value::Int(i) => W::small(*i).unwrap_or_else(|| { let b = mem.alloc_static(K_INT64, 1); mem::set(b, 1, W(*i as u64)); b }),
        Value::Float(f) => W::float(*f),
        Value::Bool(b) => if *b { W::TRUE } else { W::FALSE },
        Value::Sym(s) => mem.static_str(s.as_bytes()),
        Value::Bytes(b) => mem.static_str(b),
        Value::Nil | Value::Obj(_) => W::NIL,
        Value::Block(l, ws) => {
            let w = mem.alloc_static(K_BLOCK, ws.len());
            if let Some(l) = l { labels.insert(*l, w); }
            for (i, v) in ws.iter().enumerate() { let x = lower(mem, v, labels); mem::set(w, i + 1, x) }
            w
        }
        Value::Ref(l) => labels.get(l).copied().unwrap_or(W::NIL),
        Value::Pair(p) => {
            let (a, d) = (lower(mem, &p.0, labels), lower(mem, &p.1, labels));
            let w = mem.alloc_static(K_PAIR, 2);
            mem::set(w, mem::PAIR_CAR, a);
            mem::set(w, mem::PAIR_CDR, d);
            w
        }
    }
}

fn show_w(w: W) -> String { let mut s = String::new(); write_w(w, false, &mut s); s }

pub fn write_w(w: W, readable: bool, out: &mut String) {
    use std::fmt::Write;
    if w.is_small() { let _ = write!(out, "{}", w.small_of()); return }
    if w.is_float() { return out.push_str(&if readable { float_text(w.as_float()) } else { format!("{:?}", w.as_float()) }) }
    if w == W::FALSE || w == W::TRUE { return out.push_str(if w == W::TRUE { "#t" } else { "#f" }) }
    if !w.is_ptr() { return out.push_str("()") }
    match mem::kind_of(w) {
        K_PAIR => {
            out.push('(');
            let mut r = w;
            loop {
                write_w(mem::get(r, mem::PAIR_CAR), readable, out);
                r = mem::get(r, mem::PAIR_CDR);
                if !r.is_ptr() || mem::kind_of(r) != K_PAIR { break }
                out.push(' ');
            }
            if r != W::NIL { out.push_str(" . "); write_w(r, readable, out) }
            out.push(')')
        }
        K_BLOCK if !readable => { use std::fmt::Write; let _ = write!(out, "#<block {}>", mem::size_of(w)); }

        _ => match mem::kind_of(w) { K_STR => { let s = String::from_utf8_lossy(mem::str_bytes(w)); if readable && needs_literal(&s) { out.push_str(&show_as(&lift(w), readable)) } else { out.push_str(&s) } } _ => out.push_str(&show_as(&lift(w), readable)) },
    }
}

fn intern(s: &str) -> Name {
    NAMES.with(|t| {
        let mut t = t.borrow_mut();
        if let Some(n) = t.get(&s.to_string()) { return n.clone() }
        let n: Name = Rc::new(s.to_string());
        t.insert(n.clone());
        n
    })
}

fn sy(s: &str) -> Value { Value::Sym(intern(s)) }
fn fun(x: &str, body: Value) -> Value { list([sy("fn"), list([sy(x)]), body]) }
fn uses(k: &Value, v: &Value) -> bool { match v { Value::Pair(p) => uses(k, &p.0) || uses(k, &p.1), Value::Sym(s) => matches!(k, Value::Sym(x) if x == s), _ => false } }

fn lit(v: Value) -> Rc<Term> { Rc::new(Term::Lit(v)) }

fn items(v: &Value) -> Option<Vec<Value>> {
    let (mut out, mut rest) = (Vec::new(), v);
    while let Value::Pair(p) = rest { out.push(p.0.clone()); rest = &p.1; }
    matches!(rest, Value::Nil).then_some(out)
}

fn sym(v: &Value) -> Option<&str> { if let Value::Sym(s) = v { Some(s) } else { None } }

fn compile(v: &Value) -> Result<Rc<Term>, String> {
    match v {
        Value::Sym(s) => Ok(Rc::new(Term::Var(s.clone()))),
        Value::Pair(_) => node(&items(v).ok_or("a form is a proper list")?),
        _ => Ok(lit(v.clone())),
    }
}

fn compile_all(vs: &[Value]) -> Result<Rc<[Rc<Term>]>, String> {
    Ok(vs.iter().map(compile).collect::<Result<Vec<_>, String>>()?.into())
}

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
        (Some("reset"), [body]) => node(&[sy("%seg-run"), fun("%u", body.clone())]),
        (Some("shift"), [k @ Value::Sym(_), body]) if uses(k, body) => node(&[sy("%seg-suspend"), fun("%kont", list([sy("let"),
            list([list([k.clone(), fun("%v", list([sy("%seg-resume"), sy("%kont"), sy("%v")]))])]), body.clone()]))]),
        (Some("shift"), [Value::Sym(_), body]) => node(&[sy("%seg-exit"), fun("%u", body.clone())]),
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

type Bindings = (Rc<[Name]>, Rc<[Rc<Term>]>);

fn bindings(binds: &Value) -> Result<Bindings, String> {
    let pairs = items(binds).ok_or("malformed let")?.iter().map(|p| match items(p).as_deref() {
        Some([x, e]) => Ok((intern(sym(x).ok_or("binding is not a symbol")?), compile(e)?)),
        other => Err(format!("malformed let binding {:?}", other.map(<[Value]>::len))),
    }).collect::<Result<Vec<_>, String>>()?;
    let (names, inits): (Vec<Name>, Vec<Rc<Term>>) = pairs.into_iter().unzip();
    Ok((names.into(), inits.into()))
}
