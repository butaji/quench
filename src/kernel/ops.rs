//! The machine ops (`%name`), one table of (name, operand count, function). The count is checked when
//! a program is converted, so a function sees exactly its operands; a wrong operand type is a fault.

use std::cell::RefCell;
use std::io::Write;
use std::rc::Rc;

use super::{Name, Value, show};

pub type OpFn = fn(&[&Value]) -> Result<Value, String>;

/// Each op's name, its operand count, and its function.
pub const OPS: &[(&str, usize, OpFn)] = &[
    ("%add", 2, |a| Ok(Value::Int(int(a[0])?.wrapping_add(int(a[1])?)))),
    ("%sub", 2, |a| Ok(Value::Int(int(a[0])?.wrapping_sub(int(a[1])?)))),
    ("%mul", 2, |a| Ok(Value::Int(int(a[0])?.wrapping_mul(int(a[1])?)))),
    ("%div", 2, |a| Ok(Value::Int(int(a[0])?.checked_div(int(a[1])?).ok_or("division by zero")?))),
    ("%rem", 2, |a| Ok(Value::Int(int(a[0])?.checked_rem(int(a[1])?).ok_or("division by zero")?))),
    ("%and", 2, |a| Ok(Value::Int(int(a[0])? & int(a[1])?))),
    ("%or", 2, |a| Ok(Value::Int(int(a[0])? | int(a[1])?))),
    ("%xor", 2, |a| Ok(Value::Int(int(a[0])? ^ int(a[1])?))),
    ("%shl", 2, |a| Ok(Value::Int(int(a[0])?.wrapping_shl(int(a[1])? as u32)))),
    ("%shr", 2, |a| Ok(Value::Int(int(a[0])?.wrapping_shr(int(a[1])? as u32)))),
    ("%neg", 1, |a| Ok(Value::Int(int(a[0])?.wrapping_neg()))),
    ("%lt", 2, |a| Ok(Value::Int(i64::from(int(a[0])? < int(a[1])?)))),
    ("%le", 2, |a| Ok(Value::Int(i64::from(int(a[0])? <= int(a[1])?)))),
    ("%eq", 2, |a| Ok(Value::Int(i64::from(int(a[0])? == int(a[1])?)))),
    ("%fadd", 2, |a| Ok(Value::Float(flt(a[0])? + flt(a[1])?))),
    ("%fsub", 2, |a| Ok(Value::Float(flt(a[0])? - flt(a[1])?))),
    ("%fmul", 2, |a| Ok(Value::Float(flt(a[0])? * flt(a[1])?))),
    ("%fdiv", 2, |a| Ok(Value::Float(flt(a[0])? / flt(a[1])?))),
    ("%flt", 2, |a| Ok(Value::Int(i64::from(flt(a[0])? < flt(a[1])?)))),
    ("%feq", 2, |a| Ok(Value::Int(i64::from(flt(a[0])? == flt(a[1])?)))),
    ("%i2f", 1, |a| Ok(Value::Float(int(a[0])? as f64))),
    ("%f2i", 1, |a| Ok(Value::Int(flt(a[0])? as i64))),
    ("%alloc", 1, |a| {
        let n = usize::try_from(int(a[0])?).map_err(|_| "negative block size")?;
        Ok(Value::Block(Rc::new(RefCell::new(vec![Value::Int(0); n]))))
    }),
    ("%load", 2, |a| {
        let (cells, i) = slot(a[0], a[1])?;
        Ok(cells.borrow()[i].clone())
    }),
    ("%store", 3, |a| {
        let (cells, i) = slot(a[0], a[1])?;
        cells.borrow_mut()[i] = a[2].clone();
        Ok(a[2].clone())
    }),
    ("%len", 1, |a| Ok(Value::Int(block(a[0])?.borrow().len() as i64))),
    ("%eq?", 2, |a| Ok(Value::Int(i64::from(same(a[0], a[1]))))),
    ("%kind", 1, |a| Ok(Value::Sym(kind(a[0])))),
    ("%symcat", 2, |a| Ok(Value::Sym(super::intern(&format!("{}{}", sym(a[0])?, sym(a[1])?))))),
    ("%symbytes", 1, |a| Ok(Value::Sym(super::intern(&bytes_text(a[0])?)))),
    ("%symbyte", 2, |a| Ok(Value::Int(sym(a[0])?.as_bytes().get(usize::try_from(int(a[1])?).unwrap_or(usize::MAX)).map_or(-1, |&b| i64::from(b))))),
    ("%car", 1, |a| Ok(pair(a[0])?.0.clone())),
    ("%cdr", 1, |a| Ok(pair(a[0])?.1.clone())),
    ("%cons", 2, |a| Ok(Value::Pair(Rc::new((a[0].clone(), a[1].clone()))))),
    ("%null?", 1, |a| Ok(Value::Int(i64::from(matches!(a[0], Value::Nil))))),
    ("%write", 2, |a| {
        let text = show(a[1]);
        if int(a[0])? == 2 { eprintln!("{text}") } else { println!("{text}") }
        Ok(Value::Int(0))
    }),
    ("%exit", 1, |a| {
        let _ = std::io::stdout().flush();
        std::process::exit(int(a[0])? as i32)
    }),
];

/// The index in `OPS` of the op named `name`: the bytecode opcode of that op.
pub fn find(name: &str) -> Option<usize> {
    OPS.iter().position(|(n, _, _)| *n == name)
}

/// The inlined int form of a two-operand int row (comparisons give 1 or 0), for the bytecode VM.
pub fn int_fast(name: &str) -> Option<fn(i64, i64) -> i64> {
    Some(match name {
        "%add" => i64::wrapping_add,
        "%sub" => i64::wrapping_sub,
        "%mul" => i64::wrapping_mul,
        "%and" => |x, y| x & y,
        "%or" => |x, y| x | y,
        "%xor" => |x, y| x ^ y,
        "%lt" => |x, y| i64::from(x < y),
        "%le" => |x, y| i64::from(x <= y),
        "%eq" => |x, y| i64::from(x == y),
        _ => return None,
    })
}

/// The inlined float form of a two-operand float row (comparisons give 1 or 0), for the bytecode VM.
pub fn float_fast(name: &str) -> Option<fn(f64, f64) -> Value> {
    Some(match name {
        "%fadd" => |x, y| Value::Float(x + y),
        "%fsub" => |x, y| Value::Float(x - y),
        "%fmul" => |x, y| Value::Float(x * y),
        "%fdiv" => |x, y| Value::Float(x / y),
        "%flt" => |x, y| Value::Int(i64::from(x < y)),
        "%feq" => |x, y| Value::Int(i64::from(x == y)),
        _ => return None,
    })
}

fn int(v: &Value) -> Result<i64, String> {
    match v {
        Value::Int(i) => Ok(*i),
        other => Err(format!("expected an int, got {}", show(other))),
    }
}

fn flt(v: &Value) -> Result<f64, String> {
    match v {
        Value::Float(f) => Ok(*f),
        other => Err(format!("expected a float, got {}", show(other))),
    }
}

fn block(v: &Value) -> Result<&RefCell<Vec<Value>>, String> {
    match v {
        Value::Block(cells) => Ok(cells),
        other => Err(format!("expected a heap block, got {}", show(other))),
    }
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
    match v {
        Value::Sym(s) => Ok(&**s),
        other => Err(format!("expected a symbol, got {}", show(other))),
    }
}

fn pair(v: &Value) -> Result<&(Value, Value), String> {
    match v {
        Value::Pair(p) => Ok(p),
        other => Err(format!("expected a pair, got {}", show(other))),
    }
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
