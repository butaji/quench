//! The machine ops (`%name`), one table of (name, operand count, function). The count is checked when
//! a program is converted, so a function sees exactly its operands; a wrong operand type is a fault.

use std::io::Write;
use std::rc::Rc;

use super::heap::{Heap, Obj};
use super::{Name, Value, show};

pub type OpFn = fn(&mut Heap, &[&Value]) -> Result<Value, String>;

/// How an op runs: its plain function, a block load or store, or an int or float row with its inlined
/// function for the bytecode VM (comparisons give 1 or 0).
#[derive(Clone, Copy)]
pub enum Shape { Plain, Load, Store, Int(fn(i64, i64) -> i64), Flt(fn(f64, f64) -> Value) }

/// Each op's name, its operand count, and its function.
pub const OPS: &[(&str, usize, OpFn, Shape)] = &[
    ("%add", 2, |_, a| Ok(Value::Int(int(a[0])?.wrapping_add(int(a[1])?))), Shape::Int(i64::wrapping_add)),
    ("%sub", 2, |_, a| Ok(Value::Int(int(a[0])?.wrapping_sub(int(a[1])?))), Shape::Int(i64::wrapping_sub)),
    ("%mul", 2, |_, a| Ok(Value::Int(int(a[0])?.wrapping_mul(int(a[1])?))), Shape::Int(i64::wrapping_mul)),
    ("%div", 2, |_, a| Ok(Value::Int(int(a[0])?.checked_div(int(a[1])?).ok_or("division by zero")?)), Shape::Plain),
    ("%rem", 2, |_, a| Ok(Value::Int(int(a[0])?.checked_rem(int(a[1])?).ok_or("division by zero")?)), Shape::Plain),
    ("%and", 2, |_, a| Ok(Value::Int(int(a[0])? & int(a[1])?)), Shape::Int(|x, y| x & y)),
    ("%or", 2, |_, a| Ok(Value::Int(int(a[0])? | int(a[1])?)), Shape::Int(|x, y| x | y)),
    ("%xor", 2, |_, a| Ok(Value::Int(int(a[0])? ^ int(a[1])?)), Shape::Int(|x, y| x ^ y)),
    ("%shl", 2, |_, a| Ok(Value::Int(int(a[0])?.wrapping_shl(int(a[1])? as u32))), Shape::Plain),
    ("%shr", 2, |_, a| Ok(Value::Int(int(a[0])?.wrapping_shr(int(a[1])? as u32))), Shape::Plain),
    ("%neg", 1, |_, a| Ok(Value::Int(int(a[0])?.wrapping_neg())), Shape::Plain),
    ("%lt", 2, |_, a| Ok(Value::Int(i64::from(int(a[0])? < int(a[1])?))), Shape::Int(|x, y| i64::from(x < y))),
    ("%le", 2, |_, a| Ok(Value::Int(i64::from(int(a[0])? <= int(a[1])?))), Shape::Int(|x, y| i64::from(x <= y))),
    ("%eq", 2, |_, a| Ok(Value::Int(i64::from(int(a[0])? == int(a[1])?))), Shape::Int(|x, y| i64::from(x == y))),
    ("%fadd", 2, |_, a| Ok(Value::Float(flt(a[0])? + flt(a[1])?)), Shape::Flt(|x, y| Value::Float(x + y))),
    ("%fsub", 2, |_, a| Ok(Value::Float(flt(a[0])? - flt(a[1])?)), Shape::Flt(|x, y| Value::Float(x - y))),
    ("%fmul", 2, |_, a| Ok(Value::Float(flt(a[0])? * flt(a[1])?)), Shape::Flt(|x, y| Value::Float(x * y))),
    ("%fdiv", 2, |_, a| Ok(Value::Float(flt(a[0])? / flt(a[1])?)), Shape::Flt(|x, y| Value::Float(x / y))),
    ("%flt", 2, |_, a| Ok(Value::Int(i64::from(flt(a[0])? < flt(a[1])?))), Shape::Flt(|x, y| Value::Int(i64::from(x < y)))),
    ("%feq", 2, |_, a| Ok(Value::Int(i64::from(flt(a[0])? == flt(a[1])?))), Shape::Flt(|x, y| Value::Int(i64::from(x == y)))),
    ("%i2f", 1, |_, a| Ok(Value::Float(int(a[0])? as f64)), Shape::Plain),
    ("%f2i", 1, |_, a| Ok(Value::Int(flt(a[0])? as i64)), Shape::Plain),
    ("%alloc", 1, |h, a| Ok(Value::Ptr(h.alloc(Obj::Block(vec![Value::Int(0); usize::try_from(int(a[0])?).map_err(|_| "negative block size")?].into())))), Shape::Plain),
    ("%load", 2, |h, a| { let cells = h.block(a[0])?; Ok(cells[slot(cells, a[1])?].clone()) }, Shape::Load),
    ("%store", 3, |h, a| { let i = slot(h.block(a[0])?, a[1])?; h.block_mut(a[0])?[i] = a[2].clone(); Ok(a[2].clone()) }, Shape::Store),
    ("%len", 1, |h, a| Ok(Value::Int(h.block(a[0])?.len() as i64)), Shape::Plain),
    ("%eq?", 2, |_, a| Ok(Value::Int(i64::from(same(a[0], a[1])))), Shape::Plain),
    ("%hash", 1, |_, a| Ok(Value::Int(hash(a[0]))), Shape::Plain),
    ("%kind", 1, |h, a| Ok(Value::Sym(kind(h, a[0]))), Shape::Plain),
    ("%symcat", 2, |_, a| Ok(Value::Sym(super::intern(&format!("{}{}", sym(a[0])?, sym(a[1])?)))), Shape::Plain),
    ("%symbytes", 1, |_, a| Ok(Value::Sym(super::intern(&bytes_text(a[0])?))), Shape::Plain),
    ("%symbyte", 2, |_, a| Ok(Value::Int(sym(a[0])?.as_bytes().get(usize::try_from(int(a[1])?).unwrap_or(usize::MAX)).map_or(-1, |&b| i64::from(b)))), Shape::Plain),
    ("%sym2f", 1, |_, a| Ok(sym(a[0])?.parse::<f64>().ok().filter(|_| sym(a[0]).is_ok_and(|t| t.bytes().all(|c| c.is_ascii_digit() || b".eE+-".contains(&c)))).map_or(Value::Nil, Value::Float)), Shape::Plain),
    ("%f2sym", 1, |_, a| Ok(Value::Sym(super::intern(&format!("{:e}", flt(a[0])?)))), Shape::Plain),
    ("%fpow", 2, |_, a| Ok(Value::Float(flt(a[0])?.powf(flt(a[1])?))), Shape::Plain),
    ("%frem", 2, |_, a| Ok(Value::Float(flt(a[0])? % flt(a[1])?)), Shape::Plain),
    ("%ffloor", 1, |_, a| Ok(Value::Float(flt(a[0])?.floor())), Shape::Plain),
    ("%car", 1, |_, a| Ok(pair(a[0])?.0.clone()), Shape::Plain),
    ("%cdr", 1, |_, a| Ok(pair(a[0])?.1.clone()), Shape::Plain),
    ("%cons", 2, |_, a| Ok(Value::Pair(Rc::new((a[0].clone(), a[1].clone())))), Shape::Plain),
    ("%null?", 1, |_, a| Ok(Value::Int(i64::from(matches!(a[0], Value::Nil)))), Shape::Plain),
    ("%write", 2, |_, a| { if int(a[0])? == 2 { eprintln!("{}", show(a[1])) } else { println!("{}", show(a[1])) } Ok(Value::Int(0)) }, Shape::Plain),
    ("%exit", 1, |_, a| { let _ = std::io::stdout().flush(); std::process::exit(int(a[0])? as i32) }, Shape::Plain),
    ("%now", 0, |_, _| Ok(Value::Int(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64))), Shape::Plain),
    ("%clock", 0, |_, _| Ok(Value::Float(clock_start().elapsed().as_secs_f64())), Shape::Plain),
];

/// The process's clock: the time since the first call of `%clock`.
fn clock_start() -> &'static std::time::Instant {
    static START: std::sync::OnceLock<std::time::Instant> = std::sync::OnceLock::new();
    START.get_or_init(std::time::Instant::now)
}

/// The index in `OPS` of the op named `name`: the bytecode opcode of that op.
pub fn find(name: &str) -> Option<usize> {
    OPS.iter().position(|(n, _, _, _)| *n == name)
}

fn int(v: &Value) -> Result<i64, String> {
    if let Value::Int(i) = v { Ok(*i) } else { Err(format!("expected an int, got {}", show(v))) }
}

fn flt(v: &Value) -> Result<f64, String> {
    if let Value::Float(f) = v { Ok(*f) } else { Err(format!("expected a float, got {}", show(v))) }
}

/// The index `i` of a cell of `cells`, checked.
fn slot(cells: &[Value], i: &Value) -> Result<usize, String> {
    usize::try_from(int(i)?).ok().filter(|&k| k < cells.len()).ok_or_else(|| "block index out of range".into())
}

/// The text of a list of byte codes (a Lua string's bytes as KQ ints).
fn bytes_text(v: &Value) -> Result<String, String> {
    let mut text = Vec::new();
    let mut rest = v;
    while let Value::Pair(p) = rest { text.push(u8::try_from(int(&p.0)?).map_err(|_| "symbol byte out of range")?); rest = &p.1; }
    String::from_utf8(text).map_err(|_| "symbol bytes are not UTF-8".into())
}

fn sym(v: &Value) -> Result<&str, String> {
    if let Value::Sym(s) = v { Ok(s) } else { Err(format!("expected a symbol, got {}", show(v))) }
}

fn pair(v: &Value) -> Result<&(Value, Value), String> {
    if let Value::Pair(p) = v { Ok(p) } else { Err(format!("expected a pair, got {}", show(v))) }
}

thread_local! {
    /// The kind names, interned once: `%kind` returns one of these.
    static KINDS: [Name; 7] = ["int", "float", "ptr", "fn", "sym", "nil", "list"].map(super::intern);
}

/// The symbol naming the kind of `v`.
fn kind(h: &Heap, v: &Value) -> Name {
    let i = match v {
        Value::Int(_) => 0,
        Value::Float(_) => 1,
        Value::Ptr(p) => if matches!(h.get(*p), Obj::Block(_)) { 2 } else { 3 },
        Value::Sym(_) => 4,
        Value::Nil => 5,
        Value::Pair(_) => 6,
    };
    KINDS.with(|k| k[i].clone())
}

/// A hash that agrees with `same`: an int is itself, a symbol hashes its bytes (the same in every run),
/// a heap value its handle (stable while it lives), a float or nil 0.
fn hash(v: &Value) -> i64 {
    match v {
        Value::Int(i) => *i,
        Value::Sym(s) => s.bytes().fold(0xcbf2_9ce4_8422_2325, |h: u64, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)) as i64,
        Value::Ptr(p) => i64::from(*p),
        Value::Pair(p) => Rc::as_ptr(p) as *const () as usize as i64,
        Value::Float(_) | Value::Nil => 0,
    }
}

/// Identity for heap values and pairs; value equality for numbers and symbols.
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Int(x), Value::Int(y)) => x == y,
        (Value::Float(x), Value::Float(y)) => x == y,
        (Value::Sym(x), Value::Sym(y)) => Rc::ptr_eq(x, y),
        (Value::Nil, Value::Nil) => true,
        (Value::Pair(x), Value::Pair(y)) => Rc::ptr_eq(x, y),
        (Value::Ptr(x), Value::Ptr(y)) => x == y,
        _ => false,
    }
}
