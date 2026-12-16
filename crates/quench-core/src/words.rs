//! Kernel rows for byte strings, number conversion and output. Each body is generic over
//! `Domain`, so terms and words run the same code.

use crate::domain::{Domain, Outcome};
use crate::kernel::Fault;
use crate::rows::{as_i64, num};

/// The byte string `v` is, or a type fault.
fn bytes_of<D: Domain>(d: &D, v: D::Value) -> Result<&[u8], Fault<D::Value>> {
    d.as_bytes(v).ok_or(Fault::Type("bytes", v))
}

pub fn is_bytes<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let b = d.as_bytes(a[0]).is_some();
    Ok(d.truth(b))
}

pub fn byte_len<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let n = bytes_of(d, a[0])?.len();
    Ok(d.int(n as i64))
}

pub fn byte_at<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let i = usize::try_from(as_i64(d, a[1])?).map_err(|_| Fault::Bounds(a[1]))?;
    let b = *bytes_of(d, a[0])?.get(i).ok_or(Fault::Bounds(a[1]))?;
    Ok(d.int(i64::from(b)))
}

pub fn from_byte<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let b = u8::try_from(as_i64(d, a[0])?).map_err(|_| Fault::Bounds(a[0]))?;
    Ok(d.bytes(&[b]))
}

pub fn bytes_concat<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let mut all = bytes_of(d, a[0])?.to_vec();
    all.extend_from_slice(bytes_of(d, a[1])?);
    Ok(d.bytes(&all))
}

/// Out-of-range bounds clamp to the string, so the slice never faults.
pub fn bytes_slice<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let &[s, from, to] = a else { return Err(Fault::Arity("bytes-slice")) };
    let b = bytes_of(d, s)?;
    let clamp = |i: i64| usize::try_from(i).unwrap_or(0).min(b.len());
    let (from, to) = (clamp(as_i64(d, from)?), clamp(as_i64(d, to)?));
    let part = b[from..to.max(from)].to_vec();
    Ok(d.bytes(&part))
}

pub fn less<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let lt = bytes_of(d, a[0])? < bytes_of(d, a[1])?;
    Ok(d.truth(lt))
}

/// Integers in decimal; doubles in the shortest form that reads back exactly.
pub fn num_to_bytes<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let text = match (d.as_int(a[0]), d.as_f64(a[0])) {
        (Some(i), _) => i.to_string(),
        (None, Some(x)) => format!("{x:?}"),
        _ => return Err(Fault::Type("num", a[0])),
    };
    Ok(d.bytes(text.as_bytes()))
}

/// The number the byte string spells, or nil when it spells none.
pub fn bytes_to_num<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let text = String::from_utf8_lossy(bytes_of(d, a[0])?).trim().to_owned();
    Ok(match (text.parse::<i64>(), text.parse::<f64>()) {
        (Ok(i), _) => d.int(i),
        (_, Ok(x)) => d.f64(x),
        _ => d.nil(),
    })
}

pub fn sym_to_bytes<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    d.sym_text(a[0]).ok_or(Fault::Type("sym", a[0]))
}

pub fn bytes_to_sym<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let name = String::from_utf8_lossy(bytes_of(d, a[0])?).into_owned();
    Ok(d.sym(&name))
}

pub fn to_f64<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let x = num(d, a[0])?;
    Ok(d.f64(x))
}

/// The integer a double spells exactly, or nil.
pub fn to_int<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let x = num(d, a[0])?;
    let exact = x.fract() == 0.0 && x >= i64::MIN as f64 && x < i64::MAX as f64;
    Ok(if exact { d.int(x as i64) } else { d.nil() })
}

fn unary<D: Domain>(d: &mut D, a: &[D::Value], f: fn(f64) -> f64) -> Outcome<D::Value> {
    let x = f(num(d, a[0])?);
    Ok(d.f64(x))
}

pub fn floor<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    unary(d, a, f64::floor)
}

pub fn sqrt<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    unary(d, a, f64::sqrt)
}

pub fn sin<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    unary(d, a, f64::sin)
}

pub fn cos<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    unary(d, a, f64::cos)
}

pub fn pow<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    let (x, y) = (num(d, a[0])?, num(d, a[1])?);
    Ok(d.f64(x.powf(y)))
}

/// A double rendered with `a[1]` digits after the point, by `render`.
fn rendered<D: Domain>(d: &mut D, a: &[D::Value], render: fn(f64, usize) -> String) -> Outcome<D::Value> {
    let x = num(d, a[0])?;
    let digits = usize::try_from(as_i64(d, a[1])?).map_err(|_| Fault::Bounds(a[1]))?;
    Ok(d.bytes(render(x, digits).as_bytes()))
}

/// C's `%.<digits>f`.
pub fn fixed<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    rendered(d, a, |x, digits| format!("{x:.digits$}"))
}

/// Exponent notation, as Rust's `{:.<digits>e}`.
pub fn exp_form<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    rendered(d, a, |x, digits| format!("{x:.digits$e}"))
}

/// Appends the byte string `a[0]` to the program's output.
pub fn out<D: Domain>(d: &mut D, a: &[D::Value]) -> Outcome<D::Value> {
    d.write(a[0]).ok_or(Fault::Type("bytes", a[0]))?;
    Ok(a[0])
}
