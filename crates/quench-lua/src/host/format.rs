//! Lua `tostring`, `print`, and `string.format` formatting helpers.

use quench_runtime::{NativeContext, RootId, RootedError, ValueType};

/// Appends the Lua `print` representation of `val` into `out`.
pub(super) fn lua_print_value(
    cx: &mut NativeContext<'_>,
    val: RootId,
    out: &mut String,
) -> Result<(), RootedError> {
    out.push_str(&lua_tostring(cx, val)?);
    Ok(())
}

const EXP_SCI_MIN: f64 = 1e-4;
const EXP_SCI_MAX: f64 = 1e14;
const GENERAL_SIG_DIGITS: i32 = 13;
const GENERAL_FRAC_MAX: i32 = 14;
const FLOAT_DEFAULT_PREC: usize = 6;
const DECIMAL_RADIX: usize = 10;

/// Converts a guest value to its Lua string representation.
pub(super) fn lua_tostring(cx: &mut NativeContext<'_>, val: RootId) -> Result<String, RootedError> {
    match cx.value_type_rooted(val) {
        Some(ValueType::Undefined | ValueType::Null) => Ok("nil".to_owned()),
        Some(ValueType::Boolean) => Ok(if cx.truthy_rooted(val)? {
            "true".to_owned()
        } else {
            "false".to_owned()
        }),
        Some(ValueType::Number) => Ok(format_lua_number(cx.to_number(val)?)),
        Some(ValueType::String) => Ok(cx.string_text(val)?.unwrap_or_default()),
        Some(ValueType::Function) => Ok("function".to_owned()),
        _ => Ok("table".to_owned()),
    }
}

/// Formats `f64` matching Lua output (`%.14g` style, integers without `.0`).
pub(super) fn format_lua_number(n: f64) -> String {
    if n.is_nan() {
        return "nan".to_owned();
    }
    if n == f64::INFINITY {
        return "inf".to_owned();
    }
    if n == f64::NEG_INFINITY {
        return "-inf".to_owned();
    }
    if n == 0.0 {
        return if n.is_sign_negative() { "-0" } else { "0" }.to_owned();
    }
    if n.fract() == 0.0 && n.abs() < EXP_SCI_MAX {
        return format!("{n:.0}");
    }
    format_general_14(n)
}

fn format_general_14(n: f64) -> String {
    let abs = n.abs();
    if !(EXP_SCI_MIN..EXP_SCI_MAX).contains(&abs) {
        let s = format!("{n:.prec$e}", prec = GENERAL_SIG_DIGITS as usize);
        return trim_exp_zeros(s);
    }
    let exp = abs.log10().floor() as i32;
    let dec = (GENERAL_SIG_DIGITS - exp).clamp(0, GENERAL_FRAC_MAX) as usize;
    let mut s = format!("{n:.prec$}", prec = dec);
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    s
}

fn trim_exp_zeros(s: String) -> String {
    let Some((mantissa, exp)) = s.split_once('e') else {
        return s;
    };
    let mut m = mantissa.to_owned();
    if m.contains('.') {
        while m.ends_with('0') {
            m.pop();
        }
        if m.ends_with('.') {
            m.pop();
        }
    }
    let exp_val: i32 = exp.parse().unwrap_or(0);
    format!("{m}e{exp_val:+03}")
}

/// Implements Lua's `string.format(fmt, ...)`.
pub(super) fn format_lua_string(
    cx: &mut NativeContext<'_>,
    fmt: &str,
    args: &[RootId],
) -> Result<String, RootedError> {
    let bytes = fmt.as_bytes();
    let mut out = String::with_capacity(fmt.len());
    let mut pos = 0usize;
    let mut arg_idx = 0usize;
    while pos < bytes.len() {
        if bytes[pos] != b'%' {
            out.push(bytes[pos] as char);
            pos += 1;
            continue;
        }
        pos += 1;
        if pos < bytes.len() && bytes[pos] == b'%' {
            out.push('%');
            pos += 1;
            continue;
        }
        let spec = parse_spec(bytes, &mut pos);
        let arg = args.get(arg_idx).copied().unwrap_or_else(|| cx.undefined());
        arg_idx += 1;
        format_one(cx, spec, arg, &mut out)?;
    }
    Ok(out)
}

struct FormatSpec {
    left: bool,
    plus: bool,
    zero: bool,
    width: usize,
    prec: Option<usize>,
    conv: u8,
}

fn parse_spec(bytes: &[u8], pos: &mut usize) -> FormatSpec {
    let mut left = false;
    let mut plus = false;
    let mut zero = false;
    while *pos < bytes.len() && matches!(bytes[*pos], b'-' | b'+' | b'0' | b' ' | b'#') {
        match bytes[*pos] {
            b'-' => left = true,
            b'+' => plus = true,
            b'0' => zero = true,
            _ => {}
        }
        *pos += 1;
    }
    let width = parse_digits(bytes, pos).unwrap_or(0);
    let prec = if *pos < bytes.len() && bytes[*pos] == b'.' {
        *pos += 1;
        Some(parse_digits(bytes, pos).unwrap_or(0))
    } else {
        None
    };
    let conv = *bytes.get(*pos).unwrap_or(&b's');
    if *pos < bytes.len() {
        *pos += 1;
    }
    FormatSpec {
        left,
        plus,
        zero,
        width,
        prec,
        conv,
    }
}

fn parse_digits(bytes: &[u8], pos: &mut usize) -> Option<usize> {
    let start = *pos;
    let mut val = 0usize;
    while *pos < bytes.len() && bytes[*pos].is_ascii_digit() {
        val = val
            .saturating_mul(DECIMAL_RADIX)
            .saturating_add(usize::from(bytes[*pos] - b'0'));
        *pos += 1;
    }
    (*pos > start).then_some(val)
}

fn format_one(
    cx: &mut NativeContext<'_>,
    spec: FormatSpec,
    arg: RootId,
    out: &mut String,
) -> Result<(), RootedError> {
    let rendered = match spec.conv {
        b'd' | b'i' | b'u' | b'x' | b'X' | b'o' | b'c' => format_int_spec(cx, &spec, arg)?,
        b'f' | b'e' | b'g' => format_float_spec(cx, &spec, arg)?,
        b'q' => format!("{:?}", lua_tostring(cx, arg)?),
        _ => lua_tostring(cx, arg)?,
    };
    pad_into(&rendered, &spec, out);
    Ok(())
}

fn format_int_spec(
    cx: &mut NativeContext<'_>,
    spec: &FormatSpec,
    arg: RootId,
) -> Result<String, RootedError> {
    let num = cx.to_number(arg)?;
    Ok(match spec.conv {
        b'd' | b'i' => {
            let n = num as i64;
            if spec.plus && n >= 0 { format!("+{n}") } else { format!("{n}") }
        }
        b'u' => format!("{}", num as u64),
        b'x' => format!("{:x}", num as u64),
        b'X' => format!("{:X}", num as u64),
        b'o' => format!("{:o}", num as u64),
        _ => char::from_u32(num as u32).map(|c| c.to_string()).unwrap_or_default(),
    })
}

fn format_float_spec(
    cx: &mut NativeContext<'_>,
    spec: &FormatSpec,
    arg: RootId,
) -> Result<String, RootedError> {
    let num = cx.to_number(arg)?;
    let prec = spec.prec.unwrap_or(FLOAT_DEFAULT_PREC);
    Ok(match spec.conv {
        b'f' => format_float(num, prec),
        b'e' => format!("{num:.prec$e}"),
        _ => format_lua_number(num),
    })
}

fn format_float(n: f64, prec: usize) -> String {
    if n.is_nan() {
        "nan".to_owned()
    } else if n == f64::INFINITY {
        "inf".to_owned()
    } else if n == f64::NEG_INFINITY {
        "-inf".to_owned()
    } else {
        format!("{n:.prec$}")
    }
}

fn pad_into(s: &str, spec: &FormatSpec, out: &mut String) {
    if s.len() >= spec.width {
        out.push_str(s);
        return;
    }
    let pad = spec.width - s.len();
    let ch = if spec.zero && !spec.left { '0' } else { ' ' };
    if spec.left {
        out.push_str(s);
        for _ in 0..pad {
            out.push(' ');
        }
    } else {
        for _ in 0..pad {
            out.push(ch);
        }
        out.push_str(s);
    }
}
