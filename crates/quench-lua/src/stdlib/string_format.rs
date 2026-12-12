//! Lua 5.4 `string.format` engine supporting `%d/%i/%u/%o/%x/%X/%f/%e/%E/%g/%G/%a/%A/%s/%q/%c/%p/%%`.

use super::base::tostring_bytes;
use super::helpers::{
    LuaNum, alloc_lua_bytes, bad_arg, check_arg, extract_lua_bytes, format_lua_float, opt_lua_num,
};
use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

struct FmtSpec {
    left: bool,
    plus: bool,
    space: bool,
    alt: bool,
    zero: bool,
    width: Option<usize>,
    prec: Option<usize>,
    conv: u8,
}

const FMT_BUF_SLACK: usize = 16;
const DEC_BASE: usize = 10;
const LOW_BYTE_MASK: i64 = 0xFF;
const DEFAULT_FLOAT_PREC: usize = 6;
const G_SCI_MIN_EXP: i32 = -4;
const ASCII_CTRL_MAX: u8 = 0x1F;
const ASCII_DEL: u8 = 0x7F;

pub(crate) fn host_str_format(
    cx: &mut NativeContext<'_>,
    _this: RootId,
    args: &[RootId],
) -> Result<RootId, RootedError> {
    let fmt_val = check_arg(args, cx, "format", 1)?;
    let fmt = extract_lua_bytes(cx, fmt_val)?
        .ok_or_else(|| bad_arg(cx, "format", 1, "string expected"))?;
    let mut out = Vec::with_capacity(fmt.len() + FMT_BUF_SLACK);
    let mut i = 0;
    let mut arg_idx = 1_usize;
    while i < fmt.len() {
        if fmt[i] != b'%' {
            out.push(fmt[i]);
            i += 1;
            continue;
        }
        i += 1;
        if fmt.get(i) == Some(&b'%') {
            out.push(b'%');
            i += 1;
            continue;
        }
        let (spec, next_i) =
            parse_spec(&fmt, i).ok_or_else(|| bad_arg(cx, "format", 1, "invalid conversion"))?;
        i = next_i;
        let arg = args
            .get(arg_idx)
            .copied()
            .ok_or_else(|| bad_arg(cx, "format", arg_idx + 1, "no value"))?;
        arg_idx += 1;
        apply_spec(cx, &spec, arg, arg_idx, &mut out)?;
    }
    Ok(alloc_lua_bytes(cx, &out))
}

fn parse_spec(fmt: &[u8], mut i: usize) -> Option<(FmtSpec, usize)> {
    let mut spec = FmtSpec {
        left: false,
        plus: false,
        space: false,
        alt: false,
        zero: false,
        width: None,
        prec: None,
        conv: 0,
    };
    while let Some(&b) = fmt.get(i) {
        match b {
            b'-' => spec.left = true,
            b'+' => spec.plus = true,
            b' ' => spec.space = true,
            b'#' => spec.alt = true,
            b'0' => spec.zero = true,
            _ => break,
        }
        i += 1;
    }
    spec.width = parse_dec_opt(fmt, &mut i);
    if fmt.get(i) == Some(&b'.') {
        i += 1;
        spec.prec = Some(parse_dec_opt(fmt, &mut i).unwrap_or(0));
    }
    spec.conv = *fmt.get(i)?;
    Some((spec, i + 1))
}

fn parse_dec_opt(fmt: &[u8], i: &mut usize) -> Option<usize> {
    let start = *i;
    let mut acc = 0_usize;
    while let Some(&d) = fmt.get(*i).filter(|c| c.is_ascii_digit()) {
        acc = acc
            .saturating_mul(DEC_BASE)
            .saturating_add(usize::from(d - b'0'));
        *i += 1;
    }
    (*i > start).then_some(acc)
}

fn apply_spec(
    cx: &mut NativeContext<'_>,
    spec: &FmtSpec,
    arg: RootId,
    arg_pos: usize,
    out: &mut Vec<u8>,
) -> Result<(), RootedError> {
    match spec.conv {
        b'd' | b'i' => fmt_signed_int(cx, spec, arg, arg_pos, out),
        b'u' | b'o' | b'x' | b'X' => fmt_unsigned_int(cx, spec, arg, arg_pos, out),
        b'f' | b'e' | b'E' | b'g' | b'G' => fmt_float(cx, spec, arg, arg_pos, out),
        b'c' => fmt_char_spec(cx, spec, arg, arg_pos, out),
        b's' => fmt_str_spec(cx, spec, arg, out),
        b'q' => fmt_quoted(cx, arg, arg_pos, out),
        b'p' => {
            fmt_ptr_spec(cx, spec, arg, out);
            Ok(())
        }
        _ => Err(bad_arg(
            cx,
            "format",
            arg_pos,
            "invalid conversion specifier",
        )),
    }
}

fn fmt_char_spec(
    cx: &mut NativeContext<'_>,
    spec: &FmtSpec,
    arg: RootId,
    arg_pos: usize,
    out: &mut Vec<u8>,
) -> Result<(), RootedError> {
    let v = req_int_for_fmt(cx, arg, arg_pos)?;
    pad_bytes(&[(v & LOW_BYTE_MASK) as u8], spec, out);
    Ok(())
}

fn fmt_str_spec(
    cx: &mut NativeContext<'_>,
    spec: &FmtSpec,
    arg: RootId,
    out: &mut Vec<u8>,
) -> Result<(), RootedError> {
    let mut s = tostring_bytes(cx, arg)?;
    if let Some(p) = spec.prec
        && s.len() > p
    {
        s.truncate(p);
    }
    pad_bytes(&s, spec, out);
    Ok(())
}

fn fmt_ptr_spec(cx: &NativeContext<'_>, spec: &FmtSpec, arg: RootId, out: &mut Vec<u8>) {
    let s = match cx.value_type_rooted(arg) {
        None | Some(ValueType::Undefined | ValueType::Null) => "(null)".to_owned(),
        _ => match cx.heap_identity_rooted(arg) {
            Some(ptr) => format!("0x{ptr:x}"),
            None => "(null)".to_owned(),
        },
    };
    pad_bytes(s.as_bytes(), spec, out);
}

fn req_int_for_fmt(
    cx: &mut NativeContext<'_>,
    arg: RootId,
    pos: usize,
) -> Result<i64, RootedError> {
    match opt_lua_num(cx, arg)? {
        Some(LuaNum::Int(i)) => Ok(i),
        Some(LuaNum::Float(f)) => super::helpers::float_as_exact_i64(f)
            .ok_or_else(|| bad_arg(cx, "format", pos, "number has no integer representation")),
        None => Err(bad_arg(cx, "format", pos, "number expected")),
    }
}

fn fmt_signed_int(
    cx: &mut NativeContext<'_>,
    spec: &FmtSpec,
    arg: RootId,
    pos: usize,
    out: &mut Vec<u8>,
) -> Result<(), RootedError> {
    let v = req_int_for_fmt(cx, arg, pos)?;
    let neg = v < 0;
    let abs_u = v.unsigned_abs();
    let mut digits = if spec.prec == Some(0) && abs_u == 0 {
        Vec::new()
    } else {
        abs_u.to_string().into_bytes()
    };
    if let Some(p) = spec.prec {
        while digits.len() < p {
            digits.insert(0, b'0');
        }
    }
    let sign = if neg {
        Some(b'-')
    } else if spec.plus {
        Some(b'+')
    } else if spec.space {
        Some(b' ')
    } else {
        None
    };
    emit_numeric_padded(sign, b"", &digits, spec, out);
    Ok(())
}

fn fmt_unsigned_int(
    cx: &mut NativeContext<'_>,
    spec: &FmtSpec,
    arg: RootId,
    pos: usize,
    out: &mut Vec<u8>,
) -> Result<(), RootedError> {
    let v = req_int_for_fmt(cx, arg, pos)? as u64;
    let mut digits = if spec.prec == Some(0) && v == 0 {
        Vec::new()
    } else {
        format_unsigned_digits(v, spec.conv)
    };
    if let Some(p) = spec.prec {
        while digits.len() < p {
            digits.insert(0, b'0');
        }
    }
    let prefix = if spec.alt && v != 0 {
        unsigned_alt_prefix(spec.conv)
    } else {
        b""
    };
    emit_numeric_padded(None, prefix, &digits, spec, out);
    Ok(())
}

fn format_unsigned_digits(v: u64, conv: u8) -> Vec<u8> {
    match conv {
        b'u' => format!("{v}").into_bytes(),
        b'o' => format!("{v:o}").into_bytes(),
        b'x' => format!("{v:x}").into_bytes(),
        b'X' => format!("{v:X}").into_bytes(),
        _ => unreachable!(),
    }
}

fn unsigned_alt_prefix(conv: u8) -> &'static [u8] {
    match conv {
        b'o' => b"0",
        b'x' => b"0x",
        b'X' => b"0X",
        _ => b"",
    }
}

fn fmt_float(
    cx: &mut NativeContext<'_>,
    spec: &FmtSpec,
    arg: RootId,
    pos: usize,
    out: &mut Vec<u8>,
) -> Result<(), RootedError> {
    let num = opt_lua_num(cx, arg)?.ok_or_else(|| bad_arg(cx, "format", pos, "number expected"))?;
    let val = match num {
        LuaNum::Int(i) => i as f64,
        LuaNum::Float(f) => f,
    };
    let prec = spec.prec.unwrap_or(DEFAULT_FLOAT_PREC);
    let neg = val.is_sign_negative() && !val.is_nan();
    let abs = val.abs();
    let sign = if neg {
        Some(b'-')
    } else if spec.plus {
        Some(b'+')
    } else if spec.space {
        Some(b' ')
    } else {
        None
    };
    let body = format_float_body(abs, prec, spec.conv);
    emit_numeric_padded(sign, b"", body.as_bytes(), spec, out);
    Ok(())
}

fn format_float_body(abs: f64, prec: usize, conv: u8) -> String {
    if !abs.is_finite() {
        return if abs.is_nan() { "nan" } else { "inf" }.to_owned();
    }
    match conv {
        b'f' => format!("{abs:.prec$}"),
        b'e' => format_sci(abs, prec, b'e'),
        b'E' => format_sci(abs, prec, b'E'),
        b'g' => format_g(abs, prec, false),
        b'G' => format_g(abs, prec, true),
        _ => unreachable!(),
    }
}

fn format_sci(abs: f64, prec: usize, exp_ch: u8) -> String {
    let raw = if exp_ch == b'E' {
        format!("{abs:.prec$E}")
    } else {
        format!("{abs:.prec$e}")
    };
    if let Some((mant, exp_s)) = raw.split_once(exp_ch as char) {
        let e: i32 = exp_s.parse().unwrap_or(0);
        return format!("{mant}{}{:+03}", exp_ch as char, e);
    }
    raw
}

fn format_g(abs: f64, sig: usize, upper: bool) -> String {
    let sig = sig.max(1);
    if abs == 0.0 {
        return "0".to_owned();
    }
    let exp = abs.log10().floor() as i32;
    if exp < G_SCI_MIN_EXP || exp >= sig as i32 {
        let mut s = format_sci(abs, sig - 1, if upper { b'E' } else { b'e' });
        if let Some((m, e)) = s.split_once(if upper { 'E' } else { 'e' }) {
            let trimmed = m.trim_end_matches('0').trim_end_matches('.');
            s = format!("{trimmed}{}{e}", if upper { 'E' } else { 'e' });
        }
        return s;
    }
    let frac = (sig as i32 - 1 - exp).max(0) as usize;
    let s = format!("{abs:.frac$}");
    if s.contains('.') {
        s.trim_end_matches('0').trim_end_matches('.').to_owned()
    } else {
        s
    }
}

fn fmt_quoted(
    cx: &mut NativeContext<'_>,
    arg: RootId,
    pos: usize,
    out: &mut Vec<u8>,
) -> Result<(), RootedError> {
    if let Some(bytes) = extract_lua_bytes(cx, arg)? {
        push_quoted_bytes(&bytes, out);
        return Ok(());
    }
    if let Some(i) = cx.from_exact_int64(arg) {
        out.extend_from_slice(i.to_string().as_bytes());
        return Ok(());
    }
    match cx.value_type_rooted(arg) {
        None | Some(ValueType::Undefined | ValueType::Null) => out.extend_from_slice(b"nil"),
        Some(ValueType::Boolean) => out.extend_from_slice(if cx.truthy_rooted(arg)? {
            b"true"
        } else {
            b"false"
        }),
        Some(ValueType::Number) => {
            out.extend_from_slice(format_lua_float(cx.to_number(arg)?).as_bytes())
        }
        _ => return Err(bad_arg(cx, "format", pos, "value has no literal form")),
    }
    Ok(())
}

fn push_quoted_bytes(bytes: &[u8], out: &mut Vec<u8>) {
    out.push(b'"');
    for (idx, &b) in bytes.iter().enumerate() {
        match b {
            b'"' | b'\\' => {
                out.push(b'\\');
                out.push(b);
            }
            b'\n' => out.extend_from_slice(b"\\\n"),
            0..=ASCII_CTRL_MAX | ASCII_DEL => {
                if bytes.get(idx + 1).is_some_and(u8::is_ascii_digit) {
                    out.extend_from_slice(format!("\\{b:03}").as_bytes());
                } else {
                    out.extend_from_slice(format!("\\{b}").as_bytes());
                }
            }
            _ => out.push(b),
        }
    }
    out.push(b'"');
}

fn emit_numeric_padded(
    sign: Option<u8>,
    prefix: &[u8],
    digits: &[u8],
    spec: &FmtSpec,
    out: &mut Vec<u8>,
) {
    let total = usize::from(sign.is_some()) + prefix.len() + digits.len();
    let width = spec.width.unwrap_or(0);
    let pad = width.saturating_sub(total);
    let zero_pad = spec.zero && !spec.left && spec.prec.is_none();
    if !spec.left && !zero_pad {
        out.resize(out.len() + pad, b' ');
    }
    if let Some(s) = sign {
        out.push(s);
    }
    out.extend_from_slice(prefix);
    if zero_pad {
        out.resize(out.len() + pad, b'0');
    }
    out.extend_from_slice(digits);
    if spec.left {
        out.resize(out.len() + pad, b' ');
    }
}

fn pad_bytes(s: &[u8], spec: &FmtSpec, out: &mut Vec<u8>) {
    let pad = spec.width.unwrap_or(0).saturating_sub(s.len());
    if !spec.left {
        out.resize(out.len() + pad, b' ');
    }
    out.extend_from_slice(s);
    if spec.left {
        out.resize(out.len() + pad, b' ');
    }
}
