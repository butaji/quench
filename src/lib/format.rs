//! `string.format`: the format string walked by `printf` (the spec rules), each conversion
//! written from its argument. Numbers go through `num`; `%c`, `%s` and `%q` are here.

use super::args::{LibResult, check_bytes, int_arg, type_error};
use super::printf::{self, Directive, Kind};
use super::{arg_error, lib_error};
use crate::num::{self, Num, Spec};
use crate::value::Value;
use crate::vm::{Args, N, Vm};

/// `%s` with no modifiers copies a string at least this long whole (`MAX_ITEM` in C).
const WHOLE_STRING_LEN: usize = 100;
const PERCENT: u8 = b'%';
const QUOTE: u8 = b'"';
const BACKSLASH: u8 = b'\\';
const NEWLINE: u8 = b'\n';
/// `%q` writes a control byte as decimal, zero-padded to this width when a digit follows it.
const CONTROL_WIDTH: usize = 3;
/// `%q` of infinity: a literal that reads back as it.
const HUGE_LITERAL: &str = "1e9999";
const NAN_LITERAL: &str = "(0/0)";
/// The first argument after the format string, 0-based.
const FIRST_ARG: usize = 1;

pub fn format(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let fmt = check_bytes(vm, a, 0, "string.format")?;
    let mut out = Vec::with_capacity(fmt.len());
    let (mut i, mut arg) = (0, FIRST_ARG);
    while i < fmt.len() {
        if fmt[i] != PERCENT {
            out.push(fmt[i]);
            i += 1;
        } else if fmt.get(i + 1) == Some(&PERCENT) {
            out.push(PERCENT);
            i += 2;
        } else {
            let (raw, letter, used) = printf::span(&fmt, i + 1).map_err(|m| lib_error(vm, &m))?;
            let dir = printf::directive(raw, letter).map_err(|m| lib_error(vm, &m))?;
            i += 1 + used;
            conversion(vm, a, arg, &dir, &mut out)?;
            arg += 1;
        }
    }
    let v = vm.string(&out);
    Ok(vm.ret(a, &[v]))
}

/// One conversion, from argument `arg` of the call.
fn conversion(vm: &mut Vm, a: Args, arg: usize, dir: &Directive, out: &mut Vec<u8>) -> LibResult<()> {
    if arg >= a.n {
        return Err(arg_error(vm, arg, "string.format", "no value"));
    }
    match dir.kind {
        Kind::Char => {
            let c = int_arg(vm, a, arg, "string.format")?;
            out.extend(pad_text(&[c as u8], &dir.spec));
        }
        Kind::Int(_) => {
            let i = int_arg(vm, a, arg, "string.format")?;
            out.extend(number_text(vm, Num::Int(i), dir)?);
        }
        Kind::Float(_) => {
            let n = check_number(vm, a, arg)?;
            out.extend(number_text(vm, n, dir)?);
        }
        Kind::Str => {
            let text = tostring_bytes(vm, a, arg)?;
            let whole = dir.spec.precision.is_none() && dir.spec.width == 0 && text.len() >= WHOLE_STRING_LEN;
            if whole {
                out.extend(text);
            } else if dir.spec.width > 0 || dir.spec.precision.is_some() {
                if text.contains(&0) {
                    return Err(arg_error(vm, arg, "string.format", "string contains zeros"));
                }
                out.extend(pad_text(&text, &dir.spec));
            } else {
                out.extend(text);
            }
        }
        Kind::Quoted => quoted(vm, a, arg, out)?,
    }
    Ok(())
}

/// Argument `i` as a number (a numeric string included).
fn check_number(vm: &mut Vm, a: Args, i: usize) -> LibResult<Num> {
    match Vm::to_number(vm.arg(a, i)) {
        Some(N::I(n)) => Ok(Num::Int(n)),
        Some(N::F(x)) => Ok(Num::Float(x)),
        None => Err(type_error(vm, a, i, "string.format", "number")),
    }
}

/// The text of a number conversion; an integer conversion of a float with no integer value is
/// Lua's "number has no integer representation".
fn number_text(vm: &mut Vm, n: Num, dir: &Directive) -> LibResult<Vec<u8>> {
    match printf::number(dir, n) {
        Some(text) => Ok(text),
        None => Err(lib_error(vm, "number has no integer representation")),
    }
}

/// `luaL_tolstring` of argument `arg`: its `tostring`, with metamethods.
fn tostring_bytes(vm: &mut Vm, a: Args, arg: usize) -> LibResult<Vec<u8>> {
    let v = vm.arg(a, arg);
    let s = vm.tostring(v)?;
    Ok(vm.str_bytes(s).unwrap_or(&[]).to_vec())
}

/// Pads text to the width (`-` left-justifies) and cuts it to the precision.
fn pad_text(text: &[u8], spec: &Spec) -> Vec<u8> {
    let kept = &text[..spec.precision.map_or(text.len(), |p| p.min(text.len()))];
    let fill = spec.width.saturating_sub(kept.len());
    let mut out = Vec::with_capacity(spec.width.max(kept.len()));
    if spec.minus {
        out.extend_from_slice(kept);
        out.resize(out.len() + fill, b' ');
    } else {
        out.resize(fill, b' ');
        out.extend_from_slice(kept);
    }
    out
}

/// `%q`: a value as Lua source that reads back as it.
fn quoted(vm: &mut Vm, a: Args, arg: usize, out: &mut Vec<u8>) -> LibResult<()> {
    let v: Value = vm.arg(a, arg);
    if let Some(bytes) = vm.str_bytes(v) {
        quote_string(bytes, out);
        return Ok(());
    }
    match Vm::number(v) {
        Some(N::I(i)) if i == i64::MIN => out.extend_from_slice(b"0x8000000000000000"),
        Some(N::I(i)) => out.extend_from_slice(i.to_string().as_bytes()),
        Some(N::F(f)) => out.extend_from_slice(&quote_float(f)),
        None if v.is_nil() || v == Value::TRUE || v == Value::FALSE => vm.raw_tostring(v, out),
        None => return Err(arg_error(vm, arg, "string.format", "value has no literal form")),
    }
    Ok(())
}

/// A float as a literal: hex (`%a`), or the infinities and NaN spelled as expressions.
fn quote_float(f: f64) -> Vec<u8> {
    if f == f64::INFINITY {
        HUGE_LITERAL.as_bytes().to_vec()
    } else if f == f64::NEG_INFINITY {
        format!("-{HUGE_LITERAL}").into_bytes()
    } else if f.is_nan() {
        NAN_LITERAL.as_bytes().to_vec()
    } else {
        num::float(f, b'a', &Spec::default())
    }
}

/// A string in double quotes, with `"`, `\` and newline escaped and control bytes as decimal.
fn quote_string(s: &[u8], out: &mut Vec<u8>) {
    out.push(QUOTE);
    for (i, &c) in s.iter().enumerate() {
        if c == QUOTE || c == BACKSLASH || c == NEWLINE {
            out.push(BACKSLASH);
            out.push(c);
        } else if c.is_ascii_control() {
            let width = if s.get(i + 1).is_some_and(u8::is_ascii_digit) { CONTROL_WIDTH } else { 0 };
            out.extend_from_slice(format!("\\{c:0width$}").as_bytes());
        } else {
            out.push(c);
        }
    }
    out.push(QUOTE);
}
