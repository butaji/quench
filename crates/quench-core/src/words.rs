//! Kernel rows for byte strings, number conversion and output (the `kernel` table names them).

use crate::kernel::{Fault, Machine, num, truth};
use crate::term::{Node, T};

fn bytes(m: &Machine, t: T) -> Result<&[u8], Fault> {
    m.store.as_bytes(t).ok_or(Fault::Type("bytes", t))
}

fn int(m: &Machine, t: T) -> Result<i64, Fault> {
    m.store.as_int(t).ok_or(Fault::Type("int", t))
}

pub fn is_bytes(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let b = m.store.as_bytes(a[0]).is_some();
    Ok(truth(m, b))
}

pub fn len(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let n = bytes(m, a[0])?.len();
    Ok(m.store.int(n as i64))
}

pub fn byte_at(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let i = usize::try_from(int(m, a[1])?).map_err(|_| Fault::Bounds(a[1]))?;
    let b = *bytes(m, a[0])?.get(i).ok_or(Fault::Bounds(a[1]))?;
    Ok(m.store.int(i64::from(b)))
}

pub fn concat(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let mut all = bytes(m, a[0])?.to_vec();
    all.extend_from_slice(bytes(m, a[1])?);
    Ok(m.store.bytes(&all))
}

pub fn slice(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let &[s, from, to] = a else { return Err(Fault::Arity("bytes-slice")) };
    let b = bytes(m, s)?;
    let clamp = |i: i64| usize::try_from(i).unwrap_or(0).min(b.len());
    let (from, to) = (clamp(int(m, from)?), clamp(int(m, to)?));
    let part = b[from..to.max(from)].to_vec();
    Ok(m.store.bytes(&part))
}

pub fn less(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let lt = bytes(m, a[0])? < bytes(m, a[1])?;
    Ok(truth(m, lt))
}

pub fn from_byte(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let b = u8::try_from(int(m, a[0])?).map_err(|_| Fault::Bounds(a[0]))?;
    Ok(m.store.bytes(&[b]))
}

/// Integers in decimal; floats in the shortest form that reads back exactly.
pub fn num_to_bytes(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let text = match m.store.node(a[0]) {
        Node::Int(i) => i.to_string(),
        Node::F64(bits) => format!("{:?}", f64::from_bits(*bits)),
        _ => return Err(Fault::Type("num", a[0])),
    };
    Ok(m.store.bytes(text.as_bytes()))
}

/// The number `bytes` spells, or `()` when it spells none.
pub fn bytes_to_num(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let text = String::from_utf8_lossy(bytes(m, a[0])?).trim().to_owned();
    Ok(match (text.parse::<i64>(), text.parse::<f64>()) {
        (Ok(i), _) => m.store.int(i),
        (_, Ok(f)) => m.store.f64(f),
        _ => m.store.nil,
    })
}

pub fn sym_to_bytes(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let s = m.store.as_sym(a[0]).ok_or(Fault::Type("sym", a[0]))?;
    let name = m.store.name(s).as_bytes().to_vec();
    Ok(m.store.bytes(&name))
}

pub fn bytes_to_sym(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let name = String::from_utf8_lossy(bytes(m, a[0])?).into_owned();
    Ok(m.store.atom(&name))
}

pub fn to_f64(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let f = num(m, a[0])?;
    Ok(m.store.f64(f))
}

pub fn floor(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let f = num(m, a[0])?.floor();
    Ok(m.store.f64(f))
}

pub fn sqrt(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let f = num(m, a[0])?.sqrt();
    Ok(m.store.f64(f))
}

/// The integer a float spells exactly, or `()`.
pub fn to_int(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let f = num(m, a[0])?;
    let exact = f.fract() == 0.0 && f >= i64::MIN as f64 && f < i64::MAX as f64;
    Ok(if exact { m.store.int(f as i64) } else { m.store.nil })
}

pub fn out(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let b = bytes(m, a[0])?.to_vec();
    m.out.extend_from_slice(&b);
    Ok(a[0])
}

pub fn pow(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let (x, y) = (num(m, a[0])?, num(m, a[1])?);
    Ok(m.store.f64(x.powf(y)))
}

pub fn sin(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let x = num(m, a[0])?.sin();
    Ok(m.store.f64(x))
}

pub fn cos(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let x = num(m, a[0])?.cos();
    Ok(m.store.f64(x))
}

/// `x` in fixed notation with `digits` after the point, as C's `%.<digits>f`.
pub fn fixed(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let x = num(m, a[0])?;
    let digits = usize::try_from(int(m, a[1])?).map_err(|_| Fault::Bounds(a[1]))?;
    let text = format!("{x:.digits$}");
    Ok(m.store.bytes(text.as_bytes()))
}

/// `x` in exponent notation with `digits` after the point, as Rust's `{:.<digits>e}`.
pub fn exp_form(m: &mut Machine, a: &[T]) -> Result<T, Fault> {
    let x = num(m, a[0])?;
    let digits = usize::try_from(int(m, a[1])?).map_err(|_| Fault::Bounds(a[1]))?;
    let text = format!("{x:.digits$e}");
    Ok(m.store.bytes(text.as_bytes()))
}
