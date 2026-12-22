//! The machine ops (`%name`), one table of (name, operand count, function). The count is checked when
//! a program is converted, so a function sees exactly its operands; a wrong operand type is a fault.

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use super::{Name, Value, show};

pub type OpFn = fn(&[&Value]) -> Result<Value, String>;

/// How an op runs: its plain function, a block load or store, or an int or float row with its inlined
/// function for the bytecode VM (comparisons give 1 or 0).
#[derive(Clone, Copy)]
pub enum Shape { Plain, Load, Store, Int(fn(i64, i64) -> i64), Flt(fn(f64, f64) -> Value) }

/// Each op's name, its operand count, and its function.
pub const OPS: &[(&str, usize, OpFn, Shape)] = &[
    ("%add", 2, |a| Ok(Value::Int(int(a[0])?.wrapping_add(int(a[1])?))), Shape::Int(i64::wrapping_add)),
    ("%sub", 2, |a| Ok(Value::Int(int(a[0])?.wrapping_sub(int(a[1])?))), Shape::Int(i64::wrapping_sub)),
    ("%mul", 2, |a| Ok(Value::Int(int(a[0])?.wrapping_mul(int(a[1])?))), Shape::Int(i64::wrapping_mul)),
    ("%div", 2, |a| Ok(Value::Int(int(a[0])?.checked_div(int(a[1])?).ok_or("division by zero")?)), Shape::Plain),
    ("%rem", 2, |a| Ok(Value::Int(int(a[0])?.checked_rem(int(a[1])?).ok_or("division by zero")?)), Shape::Plain),
    ("%and", 2, |a| Ok(Value::Int(int(a[0])? & int(a[1])?)), Shape::Int(|x, y| x & y)),
    ("%or", 2, |a| Ok(Value::Int(int(a[0])? | int(a[1])?)), Shape::Int(|x, y| x | y)),
    ("%xor", 2, |a| Ok(Value::Int(int(a[0])? ^ int(a[1])?)), Shape::Int(|x, y| x ^ y)),
    ("%shl", 2, |a| Ok(Value::Int(int(a[0])?.wrapping_shl(int(a[1])? as u32))), Shape::Plain),
    ("%shr", 2, |a| Ok(Value::Int(int(a[0])?.wrapping_shr(int(a[1])? as u32))), Shape::Plain),
    ("%neg", 1, |a| Ok(Value::Int(int(a[0])?.wrapping_neg())), Shape::Plain),
    ("%lt", 2, |a| Ok(Value::Int(i64::from(int(a[0])? < int(a[1])?))), Shape::Int(|x, y| i64::from(x < y))),
    ("%le", 2, |a| Ok(Value::Int(i64::from(int(a[0])? <= int(a[1])?))), Shape::Int(|x, y| i64::from(x <= y))),
    ("%eq", 2, |a| Ok(Value::Int(i64::from(int(a[0])? == int(a[1])?))), Shape::Int(|x, y| i64::from(x == y))),
    ("%fadd", 2, |a| Ok(Value::Float(flt(a[0])? + flt(a[1])?)), Shape::Flt(|x, y| Value::Float(x + y))),
    ("%fsub", 2, |a| Ok(Value::Float(flt(a[0])? - flt(a[1])?)), Shape::Flt(|x, y| Value::Float(x - y))),
    ("%fmul", 2, |a| Ok(Value::Float(flt(a[0])? * flt(a[1])?)), Shape::Flt(|x, y| Value::Float(x * y))),
    ("%fdiv", 2, |a| Ok(Value::Float(flt(a[0])? / flt(a[1])?)), Shape::Flt(|x, y| Value::Float(x / y))),
    ("%flt", 2, |a| Ok(Value::Int(i64::from(flt(a[0])? < flt(a[1])?))), Shape::Flt(|x, y| Value::Int(i64::from(x < y)))),
    ("%feq", 2, |a| Ok(Value::Int(i64::from(flt(a[0])? == flt(a[1])?))), Shape::Flt(|x, y| Value::Int(i64::from(x == y)))),
    ("%i2f", 1, |a| Ok(Value::Float(int(a[0])? as f64)), Shape::Plain),
    ("%f2i", 1, |a| Ok(Value::Int(flt(a[0])? as i64)), Shape::Plain),
    ("%alloc", 1, |a| Ok(Value::Block(Rc::new(RefCell::new(vec![Value::Int(0); usize::try_from(int(a[0])?).map_err(|_| "negative block size")?])))), Shape::Plain),
    ("%load", 2, |a| { let (cells, i) = slot(a[0], a[1])?; Ok(cells.borrow()[i].clone()) }, Shape::Load),
    ("%store", 3, |a| { let (cells, i) = slot(a[0], a[1])?; cells.borrow_mut()[i] = a[2].clone(); Ok(a[2].clone()) }, Shape::Store),
    ("%len", 1, |a| Ok(Value::Int(block(a[0])?.borrow().len() as i64)), Shape::Plain),
    ("%eq?", 2, |a| Ok(Value::Int(i64::from(same(a[0], a[1])))), Shape::Plain),
    ("%hash", 1, |a| Ok(Value::Int(hash(a[0]))), Shape::Plain),
    ("%kind", 1, |a| Ok(Value::Sym(kind(a[0]))), Shape::Plain),
    ("%symcat", 2, |a| Ok(Value::Sym(super::intern(&format!("{}{}", sym(a[0])?, sym(a[1])?)))), Shape::Plain),
    ("%symbytes", 1, |a| Ok(Value::Sym(super::intern(&bytes_text(a[0])?))), Shape::Plain),
    ("%symbyte", 2, |a| Ok(Value::Int(sym(a[0])?.as_bytes().get(usize::try_from(int(a[1])?).unwrap_or(usize::MAX)).map_or(-1, |&b| i64::from(b)))), Shape::Plain),
    // The float a decimal numeral spells (digits, a point, an exponent), correctly rounded; () when it spells none.
    ("%sym2f", 1, |a| Ok(sym(a[0])?.parse::<f64>().ok().filter(|_| sym(a[0]).is_ok_and(|t| t.bytes().all(|c| c.is_ascii_digit() || b".eE+-".contains(&c)))).map_or(Value::Nil, Value::Float)), Shape::Plain),
    ("%f2sym", 1, |a| Ok(Value::Sym(super::intern(&format!("{:e}", flt(a[0])?)))), Shape::Plain),
    ("%fpow", 2, |a| Ok(Value::Float(flt(a[0])?.powf(flt(a[1])?))), Shape::Plain),
    ("%frem", 2, |a| Ok(Value::Float(flt(a[0])? % flt(a[1])?)), Shape::Plain),
    ("%ffloor", 1, |a| Ok(Value::Float(flt(a[0])?.floor())), Shape::Plain),
    ("%car", 1, |a| Ok(pair(a[0])?.0.clone()), Shape::Plain),
    ("%cdr", 1, |a| Ok(pair(a[0])?.1.clone()), Shape::Plain),
    ("%cons", 2, |a| Ok(Value::Pair(Rc::new((a[0].clone(), a[1].clone())))), Shape::Plain),
    ("%null?", 1, |a| Ok(Value::Int(i64::from(matches!(a[0], Value::Nil)))), Shape::Plain),
    ("%write", 2, |a| { if int(a[0])? == 2 { eprintln!("{}", show(a[1])) } else { println!("{}", show(a[1])) } Ok(Value::Int(0)) }, Shape::Plain),
    ("%exit", 1, |a| { let _ = std::io::stdout().flush(); std::process::exit(int(a[0])? as i32) }, Shape::Plain),
];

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

pub fn block(v: &Value) -> Result<&RefCell<Vec<Value>>, String> {
    if let Value::Block(cells) = v { Ok(cells) } else { Err(format!("expected a heap block, got {}", show(v))) }
}

/// The cells of block `p` and the index `i` into them, checked.
fn slot<'a>(p: &'a Value, i: &Value) -> Result<(&'a RefCell<Vec<Value>>, usize), String> {
    let cells = block(p)?;
    let at = usize::try_from(int(i)?).ok().filter(|&k| k < cells.borrow().len()).ok_or("block index out of range")?;
    Ok((cells, at))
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
fn kind(v: &Value) -> Name {
    let i = match v {
        Value::Int(_) => 0,
        Value::Float(_) => 1,
        Value::Block(_) => 2,
        Value::Closure(_) | Value::Cont(_) | Value::Clo(_) | Value::Kont(_) => 3,
        Value::Sym(_) => 4,
        Value::Nil => 5,
        Value::Pair(_) => 6,
    };
    KINDS.with(|k| k[i].clone())
}

/// A hash that agrees with `same`: an int is itself, a symbol hashes its bytes (the same in every run),
/// a heap value its address (stable while it lives), a float or nil 0.
fn hash(v: &Value) -> i64 {
    match v {
        Value::Int(i) => *i,
        Value::Sym(s) => s.bytes().fold(0xcbf2_9ce4_8422_2325, |h: u64, b| (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)) as i64,
        Value::Block(b) => Rc::as_ptr(b) as *const () as usize as i64,
        Value::Pair(p) => Rc::as_ptr(p) as *const () as usize as i64,
        Value::Closure(c) => Rc::as_ptr(c) as *const () as usize as i64,
        Value::Cont(c) => Rc::as_ptr(c) as *const () as usize as i64,
        Value::Clo(c) => Rc::as_ptr(c) as *const () as usize as i64,
        Value::Kont(c) => Rc::as_ptr(c) as *const () as usize as i64,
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
        (Value::Block(x), Value::Block(y)) => Rc::ptr_eq(x, y),
        (Value::Closure(x), Value::Closure(y)) => Rc::ptr_eq(x, y),
        (Value::Cont(x), Value::Cont(y)) => Rc::ptr_eq(x, y),
        (Value::Clo(x), Value::Clo(y)) => Rc::ptr_eq(x, y),
        (Value::Kont(x), Value::Kont(y)) => Rc::ptr_eq(x, y),
        _ => false,
    }
}
