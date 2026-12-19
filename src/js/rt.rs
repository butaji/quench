//! Minimal Rust native helpers for JS runtime (`qc/es-rt.qc`).
//! Registered into a VM via `ql::js::open(&mut vm)`.

use std::cell::Cell;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::value::Value;
use crate::vm::{Args, N, NativeFn, Vm};

thread_local! {
    static TICK_REMAINING: Cell<u64> = const { Cell::new(u64::MAX) };
    static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// Resets the per-test loop tick budget on the current thread.
pub fn set_tick_budget(budget: u64) {
    TICK_REMAINING.with(|c| c.set(budget));
}

/// Sets a per-test wall-clock deadline in milliseconds from now (`0` disables).
pub fn set_deadline_ms(ms: u64) {
    let dl = if ms == 0 { None } else { Some(Instant::now() + Duration::from_millis(ms)) };
    DEADLINE.with(|c| c.set(dl));
}

const NATIVES: &[(&str, NativeFn)] = &[
    ("js-parse", js_parse),
    ("js-tick", js_tick),
    ("js-num-to-str", js_num_to_str),
    ("js-num-to-radix", js_num_to_radix),
    ("js-num-to-fixed", js_num_to_fixed),
    ("js-num-to-exp", js_num_to_exp),
    ("js-num-to-prec", js_num_to_prec),
    ("js-parse-int", js_parse_int),
    ("js-parse-float", js_parse_float),
    ("js-str-len", js_str_len),
    ("js-str-char-at", js_str_char_at),
    ("js-str-char-code-at", js_str_char_code_at),
    ("js-str-code-point-at", js_str_code_point_at),
    ("js-str-from-char-code", js_str_from_char_code),
    ("js-str-from-code-point", js_str_from_code_point),
    ("js-str-index-of", js_str_index_of),
    ("js-str-last-index-of", js_str_last_index_of),
    ("js-str-slice", js_str_slice),
    ("js-str-to-lower", js_str_to_lower),
    ("js-str-to-upper", js_str_to_upper),
    ("js-str-trim", js_str_trim),
    ("js-str-trim-start", js_str_trim_start),
    ("js-str-trim-end", js_str_trim_end),
    ("js-str-replace-once", js_str_replace_once),
    ("js-str-replace-all", js_str_replace_all),
    ("js-str-split", js_str_split),
    ("js-str-repeat", js_str_repeat),
    ("js-str-starts-with", js_str_starts_with),
    ("js-str-ends-with", js_str_ends_with),
    ("js-encode-uri", js_encode_uri),
    ("js-encode-uri-component", js_encode_uri_component),
    ("js-decode-uri", js_decode_uri),
    ("js-decode-uri-component", js_decode_uri_component),
    ("js-float-is-finite", js_float_is_finite),
    ("js-float-is-nan", js_float_is_nan),
    ("js-float-bits-neg-zero", js_float_is_neg_zero),
    ("js-json-parse", js_json_parse),
    ("js-re-parse", js_re_parse),
    ("js-date-now", js_date_now),
    ("js-str-to-num", js_str_to_num),
    ("js-f64-byte", js_f64_byte),
    ("js-bytes-f64", js_bytes_f64),
    ("js-f32-byte", js_f32_byte),
    ("js-bytes-f32", js_bytes_f32),
    ("js-f16-byte", js_f16_byte),
    ("js-bytes-f16", js_bytes_f16),
    ("js-f16-bits", js_f16_bits),
    ("js-bits-f16", js_bits_f16),
    ("js-f16-round", js_f16_round),
    ("js-math-expm1", js_math_expm1),
    ("js-math-log1p", js_math_log1p),
    ("js-math-cbrt", js_math_cbrt),
    ("js-json-escape-str", js_json_escape_str),
    ("js-re-prop-match", js_re_prop_match),
];

/// Registers JS runtime natives on `vm` (alongside `crate::lib::open_all`).
pub fn open(vm: &mut Vm) {
    for &(name, f) in NATIVES {
        vm.register_native(name, f);
    }
}

fn sarg(vm: &Vm, a: Args, i: usize) -> String {
    let v = vm.arg(a, i);
    vm.str_bytes(v).map(|b| String::from_utf8_lossy(b).into_owned()).unwrap_or_default()
}

fn farg(a: &Vm, args: Args, i: usize) -> f64 {
    let _ = a;
    match Vm::number(a.arg(args, i)) {
        Some(N::I(n)) => n as f64,
        Some(N::F(f)) => f,
        None => f64::NAN,
    }
}

fn ret1(vm: &mut Vm, a: Args, v: Value) -> Result<usize, Value> {
    Ok(vm.ret(a, &[v]))
}

fn js_date_now(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0.0, |d| d.as_millis() as f64);
    ret1(vm, a, Value::float(ms))
}

fn js_err(vm: &mut Vm, kind: &str, msg: &str) -> Value {
    let prefix = format!("{kind}: ");
    let clean = msg.strip_prefix(&prefix).unwrap_or(msg);
    let make = vm.get_global("es-make-error");
    let wrap = vm.get_global("es-err-wrap");
    if make.is(crate::value::TAG_FUNC) && wrap.is(crate::value::TAG_FUNC) {
        let kv = vm.string(kind.as_bytes());
        let mv = vm.string(clean.as_bytes());
        if let Ok(r1) = vm.call(make, &[kv, mv])
            && let Some(&obj) = r1.first()
            && let Ok(r2) = vm.call(wrap, &[obj])
            && let Some(&boxed) = r2.first()
        {
            return boxed;
        }
    }
    vm.string(format!("{kind}: {clean}").as_bytes())
}

fn js_syntax_err(vm: &mut Vm, msg: &str) -> Value {
    js_err(vm, "SyntaxError", msg)
}

fn js_parse(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let src = sarg(vm, a, 0);
    let is_module = vm.arg(a, 1) == Value::TRUE;
    match super::source_with_mode(vm, &src, "<eval>", is_module) {
        Ok(ast) => ret1(vm, a, ast),
        Err(msg) => Err(js_syntax_err(vm, &msg)),
    }
}

fn js_tick(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let (ok, check_time) = TICK_REMAINING.with(|c| {
        let r = c.get();
        if r == u64::MAX {
            (true, false)
        } else if r == 0 {
            (false, false)
        } else {
            let next = r - 1;
            c.set(next);
            (true, (next & 0x3FF) == 0)
        }
    });
    if !ok {
        return Err(vm.string(b"RangeError: execution tick budget exceeded"));
    }
    if check_time {
        let expired = DEADLINE.with(|d| d.get().is_some_and(|dl| Instant::now() >= dl));
        if expired {
            return Err(vm.string(b"RangeError: execution timeout"));
        }
    }
    ret1(vm, a, Value::NIL)
}

fn format_js_num(f: f64) -> String {
    if f.is_nan() {
        return "NaN".into();
    }
    if f.is_infinite() {
        return if f.is_sign_positive() { "Infinity".into() } else { "-Infinity".into() };
    }
    if f == 0.0 {
        return "0".into();
    }
    let abs = f.abs();
    if abs >= 1e21 || abs < 1e-6 {
        let e = format!("{f:e}");
        if let Some((mant, exp_s)) = e.split_once('e')
            && let Ok(exp) = exp_s.parse::<i32>()
        {
            let sign = if exp >= 0 { "+" } else { "" };
            return format!("{mant}e{sign}{exp}");
        }
        return e;
    }
    if abs.fract() == 0.0 {
        if abs < (i64::MAX as f64) {
            return format!("{}", f as i64);
        }
        return format!("{f:.0}");
    }
    format!("{f}")
}

fn js_num_to_str(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let v = vm.arg(a, 0);
    let s = match Vm::number(v) {
        Some(N::I(n)) => n.to_string(),
        Some(N::F(f)) => format_js_num(f),
        None => "NaN".into(),
    };
    let sv = vm.string(s.as_bytes());
    ret1(vm, a, sv)
}

fn js_num_to_radix(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let n = farg(vm, a, 0);
    let radix = farg(vm, a, 1) as i64;
    if !(2..=36).contains(&radix) {
        return Err(js_err(vm, "RangeError", "toString() radix argument must be between 2 and 36"));
    }
    if n.is_nan() || n.is_infinite() || n == 0.0 || radix == 10 {
        let s = format_js_num(n);
        let sv = vm.string(s.as_bytes());
        return ret1(vm, a, sv);
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let neg = n.is_sign_negative();
    let mut int_part = n.abs().trunc() as u128;
    let mut buf = Vec::new();
    if int_part == 0 {
        buf.push(b'0');
    } else {
        while int_part > 0 {
            buf.push(DIGITS[(int_part % (radix as u128)) as usize]);
            int_part /= radix as u128;
        }
        if neg {
            buf.push(b'-');
        }
        buf.reverse();
    }
    let sv = vm.string(&buf);
    ret1(vm, a, sv)
}

fn js_num_to_fixed(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let n = farg(vm, a, 0);
    let d_raw = farg(vm, a, 1);
    let d = if d_raw.is_nan() { 0.0 } else { d_raw.trunc() };
    if !(0.0..=100.0).contains(&d) {
        return Err(js_err(vm, "RangeError", "toFixed() digits argument must be between 0 and 100"));
    }
    let x = if n == 0.0 { 0.0 } else { n };
    let s = if x.is_nan() || x.is_infinite() || x.abs() >= 1e21 {
        format_js_num(x)
    } else {
        format!("{:.*}", d as usize, x)
    };
    let sv = vm.string(s.as_bytes());
    ret1(vm, a, sv)
}

fn format_exp_str(x: f64, frac: Option<usize>) -> String {
    let x = if x == 0.0 { 0.0 } else { x };
    let Some(d) = frac else {
        let raw = format!("{x:e}");
        if let Some((mant, exp_s)) = raw.split_once('e')
            && let Ok(exp) = exp_s.parse::<i32>()
        {
            return if exp >= 0 {
                format!("{mant}e+{exp}")
            } else {
                format!("{mant}e{exp}")
            };
        }
        return raw;
    };
    let sign = if x.is_sign_negative() { "-" } else { "" };
    if x == 0.0 {
        return if d == 0 {
            format!("{sign}0e+0")
        } else {
            format!("{sign}0.{}e+0", "0".repeat(d))
        };
    }
    // Extract exact shortest decimal digits & exponent, then round half-away-from-zero.
    let base = format!("{:e}", x.abs());
    let (mant_s, exp_s) = base.split_once('e').unwrap_or((&base, "0"));
    let mut exp: i32 = exp_s.parse().unwrap_or(0);
    let mut digits: Vec<u8> = mant_s.bytes().filter(|b| b.is_ascii_digit()).collect();
    let keep = d + 1;
    if digits.len() > keep {
        let round_up = digits[keep] >= b'5';
        digits.truncate(keep);
        if round_up {
            let mut carry = true;
            for b in digits.iter_mut().rev() {
                if !carry {
                    break;
                }
                if *b == b'9' {
                    *b = b'0';
                } else {
                    *b += 1;
                    carry = false;
                }
            }
            if carry {
                digits.fill(b'0');
                digits[0] = b'1';
                exp += 1;
            }
        }
    } else if digits.len() < keep {
        digits.resize(keep, b'0');
    }
    let lead = digits[0] as char;
    let exp_fmt = if exp >= 0 { format!("e+{exp}") } else { format!("e{exp}") };
    if d == 0 {
        format!("{sign}{lead}{exp_fmt}")
    } else {
        let tail = std::str::from_utf8(&digits[1..]).unwrap_or("");
        format!("{sign}{lead}.{tail}{exp_fmt}")
    }
}

fn js_num_to_exp(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let n = farg(vm, a, 0);
    if n.is_nan() || n.is_infinite() {
        let s = format_js_num(n);
        let sv = vm.string(s.as_bytes());
        return ret1(vm, a, sv);
    }
    let has_frac = a.n >= 2 && vm.arg(a, 1) != Value::NIL;
    let frac = if has_frac {
        let d_raw = farg(vm, a, 1);
        let d = if d_raw.is_nan() { 0.0 } else { d_raw.trunc() };
        if !(0.0..=100.0).contains(&d) {
            return Err(js_err(vm, "RangeError", "toExponential() argument must be between 0 and 100"));
        }
        Some(d as usize)
    } else {
        None
    };
    let s = format_exp_str(n, frac);
    let sv = vm.string(s.as_bytes());
    ret1(vm, a, sv)
}

fn js_num_to_prec(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let n = farg(vm, a, 0);
    if a.n < 2 || vm.arg(a, 1) == Value::NIL {
        let s = format_js_num(n);
        let sv = vm.string(s.as_bytes());
        return ret1(vm, a, sv);
    }
    let p_raw = farg(vm, a, 1);
    let p = if p_raw.is_nan() { 0.0 } else { p_raw.trunc() };
    if n.is_nan() || n.is_infinite() {
        let s = format_js_num(n);
        let sv = vm.string(s.as_bytes());
        return ret1(vm, a, sv);
    }
    if !(1.0..=100.0).contains(&p) {
        return Err(js_err(vm, "RangeError", "toPrecision() argument must be between 1 and 100"));
    }
    let prec = p as i32;
    let x = if n == 0.0 { 0.0 } else { n };
    let s = if x == 0.0 {
        if prec == 1 {
            "0".into()
        } else {
            format!("0.{}", "0".repeat((prec - 1) as usize))
        }
    } else {
        let e = x.abs().log10().floor() as i32;
        if e < -6 || e >= prec {
            format_exp_str(x, Some((prec - 1) as usize))
        } else if e == prec - 1 {
            format!("{x:.0}")
        } else {
            let dec = (prec - 1 - e).max(0) as usize;
            format!("{x:.*}", dec)
        }
    };
    let sv = vm.string(s.as_bytes());
    ret1(vm, a, sv)
}

fn js_parse_int(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let raw = sarg(vm, a, 0);
    let s = raw.trim_start_matches(is_es_ws);
    let (neg, s) = if let Some(r) = s.strip_prefix('-') {
        (true, r)
    } else if let Some(r) = s.strip_prefix('+') {
        (false, r)
    } else {
        (false, s)
    };
    let r_arg = farg(vm, a, 1);
    let mut radix = if r_arg.is_nan() || r_arg.is_infinite() { 0 } else { r_arg.trunc() as i32 };
    let mut strip_prefix = true;
    if radix != 0 {
        if !(2..=36).contains(&radix) {
            return ret1(vm, a, Value::float(f64::NAN));
        }
        if radix != 16 {
            strip_prefix = false;
        }
    } else {
        radix = 10;
    }
    let s = if strip_prefix && (s.starts_with("0x") || s.starts_with("0X")) {
        radix = 16;
        &s[2..]
    } else {
        s
    };
    let mut val: f64 = 0.0;
    let mut any = false;
    for b in s.bytes() {
        let d = match b {
            b'0'..=b'9' => (b - b'0') as i32,
            b'a'..=b'z' => (b - b'a' + 10) as i32,
            b'A'..=b'Z' => (b - b'A' + 10) as i32,
            _ => break,
        };
        if d >= radix {
            break;
        }
        any = true;
        val = val * (radix as f64) + (d as f64);
    }
    if !any {
        return ret1(vm, a, Value::float(f64::NAN));
    }
    let out = if neg { -val } else { val };
    if out.abs() <= (i64::MAX as f64) && out.fract() == 0.0 && !(out == 0.0 && neg) {
        let v = vm.int(out as i64);
        ret1(vm, a, v)
    } else {
        ret1(vm, a, Value::float(out))
    }
}

fn js_parse_float(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let raw = sarg(vm, a, 0);
    let s = raw.trim_start_matches(is_es_ws);
    if s.starts_with("Infinity") || s.starts_with("+Infinity") {
        return ret1(vm, a, Value::float(f64::INFINITY));
    }
    if s.starts_with("-Infinity") {
        return ret1(vm, a, Value::float(f64::NEG_INFINITY));
    }
    // Find longest valid decimal prefix
    let bytes = s.as_bytes();
    let mut i = 0;
    if i < bytes.len() && (bytes[i] == b'+' || bytes[i] == b'-') {
        i += 1;
    }
    let mut digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
        digits += 1;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
            digits += 1;
        }
    }
    if digits == 0 {
        return ret1(vm, a, Value::float(f64::NAN));
    }
    let mut end = i;
    if i < bytes.len() && (bytes[i] == b'e' || bytes[i] == b'E') {
        let mut j = i + 1;
        if j < bytes.len() && (bytes[j] == b'+' || bytes[j] == b'-') {
            j += 1;
        }
        let mut edigits = 0;
        while j < bytes.len() && bytes[j].is_ascii_digit() {
            j += 1;
            edigits += 1;
        }
        if edigits > 0 {
            end = j;
        }
    }
    let out = s[..end].parse::<f64>().unwrap_or(f64::NAN);
    ret1(vm, a, Value::float(out))
}

fn utf16_units(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

fn js_str_len(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let len = s.encode_utf16().count() as i64;
    let v = vm.int(len);
    ret1(vm, a, v)
}

fn js_str_char_at(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let idx = farg(vm, a, 1);
    let idx = if idx.is_nan() { 0 } else { idx.trunc() as isize };
    let units = utf16_units(&s);
    if idx < 0 || idx as usize >= units.len() {
        let sv = vm.string(b"");
        return ret1(vm, a, sv);
    }
    let u = units[idx as usize];
    let out = char::from_u32(u as u32).map(|c| c.to_string()).unwrap_or_else(|| "\u{fffd}".into());
    let sv = vm.string(out.as_bytes());
    ret1(vm, a, sv)
}

fn js_str_char_code_at(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let idx = farg(vm, a, 1);
    let idx = if idx.is_nan() { 0 } else { idx.trunc() as isize };
    let units = utf16_units(&s);
    if idx < 0 || idx as usize >= units.len() {
        return ret1(vm, a, Value::float(f64::NAN));
    }
    let v = vm.int(units[idx as usize] as i64);
    ret1(vm, a, v)
}

fn js_str_code_point_at(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let idx = farg(vm, a, 1);
    let idx = if idx.is_nan() { 0 } else { idx.trunc() as isize };
    let units = utf16_units(&s);
    if idx < 0 || idx as usize >= units.len() {
        return ret1(vm, a, Value::NIL);
    }
    let i = idx as usize;
    let first = units[i] as u32;
    let cp = if (0xD800..=0xDBFF).contains(&first) && i + 1 < units.len() {
        let second = units[i + 1] as u32;
        if (0xDC00..=0xDFFF).contains(&second) {
            ((first - 0xD800) << 10) + (second - 0xDC00) + 0x10000
        } else {
            first
        }
    } else {
        first
    };
    let v = vm.int(cp as i64);
    ret1(vm, a, v)
}

fn js_str_from_char_code(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let mut out = String::new();
    for i in 0..a.n {
        let n = farg(vm, a, i);
        let u = if n.is_finite() { n.trunc().rem_euclid(65536.0) as u16 } else { 0 };
        if let Some(c) = char::from_u32(u as u32) {
            out.push(c);
        } else {
            out.push('\u{fffd}');
        }
    }
    let sv = vm.string(out.as_bytes());
    ret1(vm, a, sv)
}

fn js_str_from_code_point(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let mut out = String::new();
    for i in 0..a.n {
        let n = farg(vm, a, i);
        if !n.is_finite() || n.fract() != 0.0 || n < 0.0 || n > 0x10FFFF as f64 {
            return Err(js_err(vm, "RangeError", "Invalid code point"));
        }
        let cp = n as u32;
        match char::from_u32(cp) {
            Some(c) => out.push(c),
            None => out.push('\u{fffd}'),
        }
    }
    let sv = vm.string(out.as_bytes());
    ret1(vm, a, sv)
}

fn js_str_index_of(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let needle = sarg(vm, a, 1);
    let pos_val = farg(vm, a, 2);
    let pos = if pos_val.is_nan() { 0 } else { pos_val.trunc().max(0.0) as usize };
    let units = utf16_units(&s);
    let nunits = utf16_units(&needle);
    let pos = pos.min(units.len());
    if nunits.is_empty() {
        let v = vm.int(pos as i64);
        return ret1(vm, a, v);
    }
    if nunits.len() > units.len() {
        let v = vm.int(-1);
        return ret1(vm, a, v);
    }
    for i in pos..=units.len() - nunits.len() {
        if units[i..i + nunits.len()] == nunits[..] {
            let v = vm.int(i as i64);
            return ret1(vm, a, v);
        }
    }
    let v = vm.int(-1);
    ret1(vm, a, v)
}

fn js_str_last_index_of(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let needle = sarg(vm, a, 1);
    let units = utf16_units(&s);
    let nunits = utf16_units(&needle);
    let pos = if a.n < 3 {
        units.len()
    } else {
        let p = farg(vm, a, 2);
        if p.is_nan() {
            units.len()
        } else {
            p.trunc().max(0.0).min(units.len() as f64) as usize
        }
    };
    if nunits.len() > units.len() {
        let v = vm.int(-1);
        return ret1(vm, a, v);
    }
    let max_i = pos.min(units.len() - nunits.len());
    for i in (0..=max_i).rev() {
        if units[i..i + nunits.len()] == nunits[..] {
            let v = vm.int(i as i64);
            return ret1(vm, a, v);
        }
    }
    let v = vm.int(-1);
    ret1(vm, a, v)
}

fn js_str_slice(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let units = utf16_units(&s);
    let len = units.len() as f64;
    let st = farg(vm, a, 1);
    let start = {
        let t = if st.is_nan() { 0.0 } else { st.trunc() };
        if t < 0.0 { (len + t).max(0.0) as usize } else { t.min(len) as usize }
    };
    let end = if a.n < 3 {
        units.len()
    } else {
        let en = farg(vm, a, 2);
        let t = if en.is_nan() { 0.0 } else { en.trunc() };
        if t < 0.0 { (len + t).max(0.0) as usize } else { t.min(len) as usize }
    };
    let out = if start >= end {
        String::new()
    } else {
        String::from_utf16_lossy(&units[start..end])
    };
    let sv = vm.string(out.as_bytes());
    ret1(vm, a, sv)
}

fn js_str_to_lower(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0).to_lowercase();
    let sv = vm.string(s.as_bytes());
    ret1(vm, a, sv)
}

fn js_str_to_upper(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0).to_uppercase();
    let sv = vm.string(s.as_bytes());
    ret1(vm, a, sv)
}

fn is_es_ws(c: char) -> bool {
    matches!(
        c,
        '\u{0009}'
            | '\u{000A}'
            | '\u{000B}'
            | '\u{000C}'
            | '\u{000D}'
            | '\u{0020}'
            | '\u{00A0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200A}'
            | '\u{2028}'
            | '\u{2029}'
            | '\u{202F}'
            | '\u{205F}'
            | '\u{3000}'
            | '\u{FEFF}'
    )
}

fn js_str_trim(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let t = s.trim_matches(is_es_ws);
    let sv = vm.string(t.as_bytes());
    ret1(vm, a, sv)
}

fn js_str_trim_start(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let t = s.trim_start_matches(is_es_ws);
    let sv = vm.string(t.as_bytes());
    ret1(vm, a, sv)
}

fn js_str_trim_end(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let t = s.trim_end_matches(is_es_ws);
    let sv = vm.string(t.as_bytes());
    ret1(vm, a, sv)
}

fn js_str_replace_once(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let search = sarg(vm, a, 1);
    let repl = sarg(vm, a, 2);
    let out = s.replacen(&search, &repl, 1);
    let sv = vm.string(out.as_bytes());
    ret1(vm, a, sv)
}

fn js_str_replace_all(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let search = sarg(vm, a, 1);
    let repl = sarg(vm, a, 2);
    let out = s.replace(&search, &repl);
    let sv = vm.string(out.as_bytes());
    ret1(vm, a, sv)
}

fn js_str_split(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let sep = sarg(vm, a, 1);
    let t = vm.table();
    let parts: Vec<String> = if sep.is_empty() {
        s.chars().map(|c| c.to_string()).collect()
    } else {
        s.split(&sep).map(str::to_string).collect()
    };
    for (i, p) in parts.into_iter().enumerate() {
        let sv = vm.string(p.as_bytes());
        vm.set(t, Value::int(i as i64 + 1), sv).ok();
    }
    ret1(vm, a, t)
}

fn js_str_repeat(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let n = farg(vm, a, 1);
    if n.is_infinite() {
        return Err(js_err(vm, "RangeError", "Invalid count value"));
    }
    let t = if n.is_nan() { 0.0 } else { n.trunc() };
    if t < 0.0 {
        return Err(js_err(vm, "RangeError", "Invalid count value"));
    }
    if t > 10_000_000.0 {
        return Err(js_err(vm, "RangeError", "Invalid count value"));
    }
    let count = t as usize;
    let out = s.repeat(count);
    let sv = vm.string(out.as_bytes());
    ret1(vm, a, sv)
}

fn js_str_starts_with(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let p = sarg(vm, a, 1);
    if a.n < 3 {
        return ret1(vm, a, Value::bool(s.starts_with(&p)));
    }
    let units = utf16_units(&s);
    let punits = utf16_units(&p);
    let pv = farg(vm, a, 2);
    let pos = if pv.is_nan() { 0 } else { pv.trunc().max(0.0).min(units.len() as f64) as usize };
    let ok = pos + punits.len() <= units.len() && units[pos..pos + punits.len()] == punits[..];
    ret1(vm, a, Value::bool(ok))
}

fn js_str_ends_with(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let p = sarg(vm, a, 1);
    if a.n < 3 {
        return ret1(vm, a, Value::bool(s.ends_with(&p)));
    }
    let units = utf16_units(&s);
    let punits = utf16_units(&p);
    let ev = farg(vm, a, 2);
    let end = if ev.is_nan() { 0 } else { ev.trunc().max(0.0).min(units.len() as f64) as usize };
    let ok = punits.len() <= end && units[end - punits.len()..end] == punits[..];
    ret1(vm, a, Value::bool(ok))
}

fn encode_uri_with(s: &str, unescaped: impl Fn(u8) -> bool) -> String {
    const HEX: &[u8] = b"0123456789ABCDEF";
    let mut out = String::with_capacity(s.len());
    for &b in s.as_bytes() {
        if b.is_ascii_alphanumeric() || unescaped(b) {
            out.push(b as char);
        } else {
            out.push('%');
            out.push(HEX[(b >> 4) as usize] as char);
            out.push(HEX[(b & 0xf) as usize] as char);
        }
    }
    out
}

fn decode_hex_byte(bytes: &[u8], i: usize) -> Result<u8, &'static str> {
    if i + 2 >= bytes.len() || bytes[i] != b'%' {
        return Err("URIError: URI malformed");
    }
    let h1 = (bytes[i + 1] as char).to_digit(16);
    let h2 = (bytes[i + 2] as char).to_digit(16);
    match (h1, h2) {
        (Some(a), Some(b)) => Ok(((a << 4) | b) as u8),
        _ => Err("URIError: URI malformed"),
    }
}

fn decode_uri_bytes(s: &str, preserve_reserved: bool) -> Result<String, &'static str> {
    const RESERVED: &[u8] = b";/?:@&=+$,#";
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let b0 = decode_hex_byte(bytes, i)?;
            if b0 < 0x80 {
                if preserve_reserved && RESERVED.contains(&b0) {
                    out.extend_from_slice(&bytes[i..i + 3]);
                } else {
                    out.push(b0);
                }
                i += 3;
            } else if (0xC2..=0xDF).contains(&b0) {
                let b1 = decode_hex_byte(bytes, i + 3)?;
                if (b1 & 0xC0) != 0x80 {
                    return Err("URIError: URI malformed");
                }
                out.push(b0);
                out.push(b1);
                i += 6;
            } else if (0xE0..=0xEF).contains(&b0) {
                let b1 = decode_hex_byte(bytes, i + 3)?;
                let b2 = decode_hex_byte(bytes, i + 6)?;
                if (b1 & 0xC0) != 0x80 || (b2 & 0xC0) != 0x80 {
                    return Err("URIError: URI malformed");
                }
                let cp = ((u32::from(b0 & 0x0F)) << 12)
                    | ((u32::from(b1 & 0x3F)) << 6)
                    | u32::from(b2 & 0x3F);
                if cp < 0x800 || (0xD800..=0xDFFF).contains(&cp) {
                    return Err("URIError: URI malformed");
                }
                out.extend_from_slice(&[b0, b1, b2]);
                i += 9;
            } else if (0xF0..=0xF4).contains(&b0) {
                let b1 = decode_hex_byte(bytes, i + 3)?;
                let b2 = decode_hex_byte(bytes, i + 6)?;
                let b3 = decode_hex_byte(bytes, i + 9)?;
                if (b1 & 0xC0) != 0x80 || (b2 & 0xC0) != 0x80 || (b3 & 0xC0) != 0x80 {
                    return Err("URIError: URI malformed");
                }
                let cp = ((u32::from(b0 & 0x07)) << 18)
                    | ((u32::from(b1 & 0x3F)) << 12)
                    | ((u32::from(b2 & 0x3F)) << 6)
                    | u32::from(b3 & 0x3F);
                if !(0x10000..=0x10FFFF).contains(&cp) {
                    return Err("URIError: URI malformed");
                }
                out.extend_from_slice(&[b0, b1, b2, b3]);
                i += 12;
            } else {
                // Rejects 0x80..=0xC1 (continuation / overlong) and 0xF5..=0xFF.
                return Err("URIError: URI malformed");
            }
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| "URIError: URI malformed")
}

fn js_encode_uri(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let out = encode_uri_with(&s, |b| b";,/?:@&=+$-_.!~*'()#".contains(&b));
    let sv = vm.string(out.as_bytes());
    ret1(vm, a, sv)
}

fn js_encode_uri_component(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let out = encode_uri_with(&s, |b| b"-_.!~*'()".contains(&b));
    let sv = vm.string(out.as_bytes());
    ret1(vm, a, sv)
}

fn js_decode_uri(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    match decode_uri_bytes(&s, true) {
        Ok(out) => {
            let sv = vm.string(out.as_bytes());
            ret1(vm, a, sv)
        }
        Err(msg) => Err(js_err(vm, "URIError", msg)),
    }
}

fn js_decode_uri_component(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    match decode_uri_bytes(&s, false) {
        Ok(out) => {
            let sv = vm.string(out.as_bytes());
            ret1(vm, a, sv)
        }
        Err(msg) => Err(js_err(vm, "URIError", msg)),
    }
}

fn js_float_is_finite(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let f = farg(vm, a, 0);
    ret1(vm, a, Value::bool(f.is_finite()))
}

fn js_float_is_nan(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let f = farg(vm, a, 0);
    ret1(vm, a, Value::bool(f.is_nan()))
}

fn js_float_is_neg_zero(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let f = farg(vm, a, 0);
    ret1(vm, a, Value::bool(f == 0.0 && f.is_sign_negative()))
}

// Strict RFC 8259 / ECMA-262 recursive-descent JSON parser returning tagged tables for es-rt.qc.
struct JsonParser<'a> {
    bytes: &'a [u8],
    pos: usize,
    depth: usize,
}

impl<'a> JsonParser<'a> {
    fn skip_ws(&mut self) {
        while self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b' ' | b'\t' | b'\r' | b'\n') {
            self.pos += 1;
        }
    }

    fn parse_u16_hex(&mut self) -> Result<u32, &'static str> {
        let hex = self.bytes.get(self.pos..self.pos + 4).ok_or("SyntaxError: bad unicode escape")?;
        let hs = std::str::from_utf8(hex).map_err(|_| "SyntaxError: bad unicode escape")?;
        let cp = u32::from_str_radix(hs, 16).map_err(|_| "SyntaxError: bad unicode escape")?;
        self.pos += 4;
        Ok(cp)
    }

    fn parse_str(&mut self) -> Result<String, &'static str> {
        if self.bytes.get(self.pos) != Some(&b'"') {
            return Err("SyntaxError: expected '\"'");
        }
        self.pos += 1;
        let mut out = String::new();
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            self.pos += 1;
            match b {
                b'"' => return Ok(out),
                b'\\' => {
                    let esc = *self.bytes.get(self.pos).ok_or("SyntaxError: unexpected end")?;
                    self.pos += 1;
                    match esc {
                        b'"' => out.push('"'),
                        b'\\' => out.push('\\'),
                        b'/' => out.push('/'),
                        b'b' => out.push('\u{0008}'),
                        b'f' => out.push('\u{000c}'),
                        b'n' => out.push('\n'),
                        b'r' => out.push('\r'),
                        b't' => out.push('\t'),
                        b'u' => {
                            let cp = self.parse_u16_hex()?;
                            if (0xD800..=0xDBFF).contains(&cp)
                                && self.bytes.get(self.pos..self.pos + 2) == Some(b"\\u")
                            {
                                let save = self.pos;
                                self.pos += 2;
                                let lo = self.parse_u16_hex()?;
                                if (0xDC00..=0xDFFF).contains(&lo) {
                                    let full = 0x10000 + ((cp - 0xD800) << 10) + (lo - 0xDC00);
                                    out.push(char::from_u32(full).unwrap_or('\u{fffd}'));
                                } else {
                                    self.pos = save;
                                    out.push('\u{fffd}');
                                }
                            } else {
                                out.push(char::from_u32(cp).unwrap_or('\u{fffd}'));
                            }
                        }
                        _ => return Err("SyntaxError: invalid escape"),
                    }
                }
                c if c < 0x20 => return Err("SyntaxError: control char in JSON string"),
                _ => {
                    // Decode UTF-8 char starting at self.pos - 1
                    let start = self.pos - 1;
                    let s = std::str::from_utf8(&self.bytes[start..]).map_err(|_| "SyntaxError: invalid utf8")?;
                    let ch = s.chars().next().ok_or("SyntaxError: unexpected end")?;
                    out.push(ch);
                    self.pos = start + ch.len_utf8();
                }
            }
        }
        Err("SyntaxError: unterminated string")
    }

    fn parse_val(&mut self, vm: &mut Vm, obj_new: Value, arr_new: Value, null_v: Value) -> Result<Value, &'static str> {
        if self.depth > 512 {
            return Err("SyntaxError: JSON nesting too deep");
        }
        self.skip_ws();
        let &b = self.bytes.get(self.pos).ok_or("SyntaxError: unexpected end of JSON input")?;
        match b {
            b'"' => {
                let s = self.parse_str()?;
                Ok(vm.string(s.as_bytes()))
            }
            b't' if self.bytes[self.pos..].starts_with(b"true") => {
                self.pos += 4;
                Ok(Value::TRUE)
            }
            b'f' if self.bytes[self.pos..].starts_with(b"false") => {
                self.pos += 5;
                Ok(Value::FALSE)
            }
            b'n' if self.bytes[self.pos..].starts_with(b"null") => {
                self.pos += 4;
                Ok(null_v)
            }
            b'[' => {
                self.pos += 1;
                self.depth += 1;
                let arr = vm.call(arr_new, &[]).map_err(|_| "SyntaxError: arr alloc")?[0];
                vm.registry.push(arr);
                let res = (|| -> Result<Value, &'static str> {
                    self.skip_ws();
                    if self.bytes.get(self.pos) == Some(&b']') {
                        self.pos += 1;
                        return Ok(arr);
                    }
                    let mut idx = 0i64;
                    loop {
                        let v = self.parse_val(vm, obj_new, arr_new, null_v)?;
                        let k = vm.string(idx.to_string().as_bytes());
                        let _ = vm.set(arr, k, v);
                        idx += 1;
                        let lk = vm.string(b"length");
                        let _ = vm.set(arr, lk, Value::int(idx));
                        self.skip_ws();
                        match self.bytes.get(self.pos) {
                            Some(b',') => self.pos += 1,
                            Some(b']') => {
                                self.pos += 1;
                                return Ok(arr);
                            }
                            _ => return Err("SyntaxError: expected ',' or ']' in array"),
                        }
                    }
                })();
                vm.registry.pop();
                self.depth -= 1;
                res
            }
            b'{' => {
                self.pos += 1;
                self.depth += 1;
                let obj = vm.call(obj_new, &[]).map_err(|_| "SyntaxError: obj alloc")?[0];
                vm.registry.push(obj);
                let res = (|| -> Result<Value, &'static str> {
                    self.skip_ws();
                    if self.bytes.get(self.pos) == Some(&b'}') {
                        self.pos += 1;
                        return Ok(obj);
                    }
                    loop {
                        self.skip_ws();
                        let key = self.parse_str()?;
                        self.skip_ws();
                        if self.bytes.get(self.pos) != Some(&b':') {
                            return Err("SyntaxError: expected ':' in object");
                        }
                        self.pos += 1;
                        let v = self.parse_val(vm, obj_new, arr_new, null_v)?;
                        let k = vm.string(key.as_bytes());
                        let _ = vm.set(obj, k, v);
                        self.skip_ws();
                        match self.bytes.get(self.pos) {
                            Some(b',') => self.pos += 1,
                            Some(b'}') => {
                                self.pos += 1;
                                return Ok(obj);
                            }
                            _ => return Err("SyntaxError: expected ',' or '}' in object"),
                        }
                    }
                })();
                vm.registry.pop();
                self.depth -= 1;
                res
            }
            b'-' | b'0'..=b'9' => {
                let start = self.pos;
                if self.bytes[self.pos] == b'-' {
                    self.pos += 1;
                }
                match self.bytes.get(self.pos) {
                    Some(b'0') => {
                        self.pos += 1;
                        if matches!(self.bytes.get(self.pos), Some(b'0'..=b'9')) {
                            return Err("SyntaxError: unexpected leading zero in JSON number");
                        }
                    }
                    Some(b'1'..=b'9') => {
                        self.pos += 1;
                        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                            self.pos += 1;
                        }
                    }
                    _ => return Err("SyntaxError: bad number"),
                }
                if self.bytes.get(self.pos) == Some(&b'.') {
                    self.pos += 1;
                    let fstart = self.pos;
                    while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                        self.pos += 1;
                    }
                    if self.pos == fstart {
                        return Err("SyntaxError: bad number");
                    }
                }
                if matches!(self.bytes.get(self.pos), Some(b'e' | b'E')) {
                    self.pos += 1;
                    if matches!(self.bytes.get(self.pos), Some(b'+' | b'-')) {
                        self.pos += 1;
                    }
                    let estart = self.pos;
                    while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                        self.pos += 1;
                    }
                    if self.pos == estart {
                        return Err("SyntaxError: bad number");
                    }
                }
                let s = std::str::from_utf8(&self.bytes[start..self.pos]).map_err(|_| "SyntaxError: bad number")?;
                let n = s.parse::<f64>().map_err(|_| "SyntaxError: bad number")?;
                if n.is_finite() && n.fract() == 0.0 && n.abs() < (i64::MAX as f64) && !(n == 0.0 && s.starts_with('-')) {
                    Ok(vm.int(n as i64))
                } else {
                    Ok(Value::float(n))
                }
            }
            _ => Err("SyntaxError: unexpected token in JSON"),
        }
    }
}

fn js_json_parse(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let obj_new = vm.get_global("es-obj-new");
    let arr_new = vm.get_global("es-arr-new");
    let null_v = vm.get_global("ES-NULL");
    let mut p = JsonParser { bytes: s.as_bytes(), pos: 0, depth: 0 };
    match p.parse_val(vm, obj_new, arr_new, null_v) {
        Ok(v) => {
            p.skip_ws();
            if p.pos != p.bytes.len() {
                return Err(js_syntax_err(vm, "unexpected trailing characters in JSON"));
            }
            ret1(vm, a, v)
        }
        Err(msg) => Err(js_syntax_err(vm, msg)),
    }
}

fn validate_re_flags(flags: &str) -> Result<(), &'static str> {
    let mut seen = 0u16;
    for b in flags.bytes() {
        let bit = match b {
            b'd' => 1 << 0,
            b'g' => 1 << 1,
            b'i' => 1 << 2,
            b'm' => 1 << 3,
            b's' => 1 << 4,
            b'u' => 1 << 5,
            b'v' => 1 << 6,
            b'y' => 1 << 7,
            _ => return Err("SyntaxError: Invalid regular expression flags"),
        };
        if (seen & bit) != 0 {
            return Err("SyntaxError: Invalid regular expression flags");
        }
        seen |= bit;
    }
    if (seen & (1 << 5)) != 0 && (seen & (1 << 6)) != 0 {
        return Err("SyntaxError: Invalid regular expression flags");
    }
    Ok(())
}

struct ReLower<'a> {
    b: &'a mut crate::block::Blocks,
    caps: i64,
}

impl ReLower<'_> {
    fn tag(&mut self, s: &str) -> crate::block::Ref {
        self.b.string(s.as_bytes())
    }
    fn node(&mut self, tag: &str, kids: &[crate::block::Ref]) -> crate::block::Ref {
        super::node(self.b, tag, kids)
    }
    fn list(&mut self, items: Vec<crate::block::Ref>) -> crate::block::Ref {
        self.b.node_of(&items)
    }

    fn disj(&mut self, d: &oxc_regular_expression::ast::Disjunction<'_>) -> crate::block::Ref {
        let mut alts = Vec::with_capacity(d.body.len());
        for a in &d.body {
            alts.push(self.seq(a));
        }
        let alts_r = self.list(alts);
        self.node("Disj", &[alts_r])
    }

    fn seq(&mut self, a: &oxc_regular_expression::ast::Alternative<'_>) -> crate::block::Ref {
        let mut terms = Vec::with_capacity(a.body.len());
        for t in &a.body {
            terms.push(self.term(t));
        }
        let terms_r = self.list(terms);
        self.node("Seq", &[terms_r])
    }

    fn term(&mut self, t: &oxc_regular_expression::ast::Term<'_>) -> crate::block::Ref {
        use oxc_regular_expression::ast::{BoundaryAssertionKind, LookAroundAssertionKind, Term};
        match t {
            Term::Character(c) => {
                let cp = self.b.int(c.value as i64);
                self.node("Char", &[cp])
            }
            Term::Dot(_) => self.node("Dot", &[]),
            Term::BoundaryAssertion(ba) => {
                let k = match ba.kind {
                    BoundaryAssertionKind::Start => "^",
                    BoundaryAssertionKind::End => "$",
                    BoundaryAssertionKind::Boundary => "b",
                    BoundaryAssertionKind::NegativeBoundary => "B",
                    BoundaryAssertionKind::StartBuffer => "^",
                    BoundaryAssertionKind::EndBuffer | BoundaryAssertionKind::EndBufferOptionalNewline => "$",
                };
                let kr = self.tag(k);
                self.node("Anchor", &[kr])
            }
            Term::CharacterClass(cc) => {
                use oxc_regular_expression::ast::CharacterClassContentsKind as K;
                let mut ranges = Vec::with_capacity(cc.body.len());
                for el in &cc.body {
                    ranges.push(self.class_el(el));
                }
                let neg = self.b.int(i64::from(cc.negative));
                let rr = self.list(ranges);
                if cc.kind == K::Union {
                    self.node("Class", &[neg, rr])
                } else {
                    let kr = self.tag(if cc.kind == K::Intersection { "i" } else { "s" });
                    self.node("ClassOp", &[neg, kr, rr])
                }
            }
            Term::CharacterClassEscape(ce) => {
                use oxc_regular_expression::ast::CharacterClassEscapeKind;
                let k = match ce.kind {
                    CharacterClassEscapeKind::D => "d",
                    CharacterClassEscapeKind::NegativeD => "D",
                    CharacterClassEscapeKind::W => "w",
                    CharacterClassEscapeKind::NegativeW => "W",
                    CharacterClassEscapeKind::S => "s",
                    CharacterClassEscapeKind::NegativeS => "S",
                };
                let neg = self.b.int(0);
                let kr = self.tag(k);
                let s = self.node("Short", &[kr]);
                let rr = self.list(vec![s]);
                self.node("Class", &[neg, rr])
            }
            Term::CapturingGroup(g) => {
                self.caps += 1;
                let idx = self.caps;
                let body = self.disj(&g.body);
                let ir = self.b.int(idx);
                self.node("Group", &[ir, body])
            }
            Term::IgnoreGroup(g) => {
                let body = self.disj(&g.body);
                if let Some(ref m) = g.modifiers {
                    use oxc_regular_expression::ast::Modifier;
                    let mut add = String::new();
                    if m.enabling.contains(Modifier::I) { add.push('i'); }
                    if m.enabling.contains(Modifier::M) { add.push('m'); }
                    if m.enabling.contains(Modifier::S) { add.push('s'); }
                    let mut rem = String::new();
                    if m.disabling.contains(Modifier::I) { rem.push('i'); }
                    if m.disabling.contains(Modifier::M) { rem.push('m'); }
                    if m.disabling.contains(Modifier::S) { rem.push('s'); }
                    let add_r = self.tag(&add);
                    let rem_r = self.tag(&rem);
                    self.node("ModGroup", &[add_r, rem_r, body])
                } else {
                    let ir = self.b.int(0);
                    self.node("Group", &[ir, body])
                }
            }
            Term::Quantifier(q) => {
                let body = self.term(&q.body);
                let min_r = self.b.int(q.min as i64);
                let max_r = self.b.int(q.max.map_or(-1, |m| m as i64));
                let greedy_r = self.b.int(i64::from(q.greedy));
                self.node("Quant", &[min_r, max_r, greedy_r, body])
            }
            Term::IndexedReference(r) => {
                let ir = self.b.int(r.index as i64);
                self.node("Backref", &[ir])
            }
            Term::NamedReference(r) => {
                let nr = self.tag(r.name.as_str());
                self.node("NamedRef", &[nr])
            }
            Term::UnicodePropertyEscape(pe) => {
                let neg = self.b.int(i64::from(pe.negative));
                let name = self.tag(pe.name.as_str());
                let val = self.tag(pe.value.as_deref().unwrap_or(""));
                self.node("Prop", &[neg, name, val])
            }
            Term::LookAroundAssertion(la) => {
                let k = match la.kind {
                    LookAroundAssertionKind::Lookahead => "la",
                    LookAroundAssertionKind::NegativeLookahead => "nla",
                    LookAroundAssertionKind::Lookbehind => "lb",
                    LookAroundAssertionKind::NegativeLookbehind => "nlb",
                };
                let kr = self.tag(k);
                let body = self.disj(&la.body);
                self.node("Look", &[kr, body])
            }
        }
    }

    fn class_el(&mut self, el: &oxc_regular_expression::ast::CharacterClassContents<'_>) -> crate::block::Ref {
        use oxc_regular_expression::ast::{CharacterClassContents, CharacterClassEscapeKind};
        match el {
            CharacterClassContents::Character(c) => {
                let lo = self.b.int(c.value as i64);
                let hi = self.b.int(c.value as i64);
                self.node("Range", &[lo, hi])
            }
            CharacterClassContents::CharacterClassRange(r) => {
                let lo = self.b.int(r.min.value as i64);
                let hi = self.b.int(r.max.value as i64);
                self.node("Range", &[lo, hi])
            }
            CharacterClassContents::CharacterClassEscape(ce) => {
                let k = match ce.kind {
                    CharacterClassEscapeKind::D => "d",
                    CharacterClassEscapeKind::NegativeD => "D",
                    CharacterClassEscapeKind::W => "w",
                    CharacterClassEscapeKind::NegativeW => "W",
                    CharacterClassEscapeKind::S => "s",
                    CharacterClassEscapeKind::NegativeS => "S",
                };
                let kr = self.tag(k);
                self.node("Short", &[kr])
            }
            CharacterClassContents::UnicodePropertyEscape(pe) => {
                let neg = self.b.int(i64::from(pe.negative));
                let name = self.tag(pe.name.as_str());
                let val = self.tag(pe.value.as_deref().unwrap_or(""));
                self.node("Prop", &[neg, name, val])
            }
            CharacterClassContents::NestedCharacterClass(nc) => {
                use oxc_regular_expression::ast::CharacterClassContentsKind as K;
                let ranges: Vec<_> = nc.body.iter().map(|e| self.class_el(e)).collect();
                let neg = self.b.int(i64::from(nc.negative));
                let kr = self.tag(match nc.kind { K::Union => "u", K::Intersection => "i", K::Subtraction => "s" });
                let rr = self.list(ranges);
                self.node("NestedClass", &[neg, kr, rr])
            }
            CharacterClassContents::ClassStringDisjunction(sd) => {
                let strs: Vec<_> = sd.body.iter().map(|cs| {
                    let s: String = cs.body.iter().filter_map(|c| char::from_u32(c.value)).collect();
                    self.tag(&s)
                }).collect();
                let sr = self.list(strs);
                self.node("StrDisj", &[sr])
            }
        }
    }
}

fn js_re_parse(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let pat = sarg(vm, a, 0);
    let flags = sarg(vm, a, 1);
    if let Err(msg) = validate_re_flags(&flags) {
        return Err(js_syntax_err(vm, msg));
    }
    let allocator = oxc_allocator::Allocator::default();
    let parsed = oxc_regular_expression::LiteralParser::new(
        &allocator,
        &pat,
        Some(&flags),
        oxc_regular_expression::Options::default(),
    )
    .parse()
    .map_err(|e| js_syntax_err(vm, &e.to_string()))?;
    let mut lower = ReLower { b: &mut vm.blocks, caps: 0 };
    let body = lower.disj(&parsed.body);
    let caps_r = lower.b.int(lower.caps);
    let root = lower.node("Re", &[caps_r, body]);
    vm.adopt_syms();
    let val = vm.block_value(root);
    ret1(vm, a, val)
}

fn js_str_to_num(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let raw = sarg(vm, a, 0);
    let s = raw.trim_matches(is_es_ws);
    if s.is_empty() {
        let z = vm.int(0);
        return ret1(vm, a, z);
    }
    match s {
        "Infinity" | "+Infinity" => return ret1(vm, a, Value::float(f64::INFINITY)),
        "-Infinity" => return ret1(vm, a, Value::float(f64::NEG_INFINITY)),
        _ => {}
    }
    if let Some(bin) = s.strip_prefix("0b").or_else(|| s.strip_prefix("0B")) {
        if bin.is_empty() || !bin.bytes().all(|b| b == b'0' || b == b'1') {
            return ret1(vm, a, Value::float(f64::NAN));
        }
        let mut val: f64 = 0.0;
        for b in bin.bytes() {
            val = val * 2.0 + f64::from(b - b'0');
        }
        return if val <= (i64::MAX as f64) && val.fract() == 0.0 {
            let v = vm.int(val as i64);
            ret1(vm, a, v)
        } else {
            ret1(vm, a, Value::float(val))
        };
    }
    if let Some(oct) = s.strip_prefix("0o").or_else(|| s.strip_prefix("0O")) {
        if oct.is_empty() || !oct.bytes().all(|b| (b'0'..=b'7').contains(&b)) {
            return ret1(vm, a, Value::float(f64::NAN));
        }
        let mut val: f64 = 0.0;
        for b in oct.bytes() {
            val = val * 8.0 + f64::from(b - b'0');
        }
        return if val <= (i64::MAX as f64) && val.fract() == 0.0 {
            let v = vm.int(val as i64);
            ret1(vm, a, v)
        } else {
            ret1(vm, a, Value::float(val))
        };
    }
    if let Some(hex) = s.strip_prefix("0x").or_else(|| s.strip_prefix("0X")) {
        if hex.is_empty() || !hex.bytes().all(|b| b.is_ascii_hexdigit()) {
            return ret1(vm, a, Value::float(f64::NAN));
        }
        let mut val: f64 = 0.0;
        for b in hex.bytes() {
            let d = match b {
                b'0'..=b'9' => b - b'0',
                b'a'..=b'f' => b - b'a' + 10,
                b'A'..=b'F' => b - b'A' + 10,
                _ => return ret1(vm, a, Value::float(f64::NAN)),
            };
            val = val * 16.0 + f64::from(d);
        }
        return if val <= (i64::MAX as f64) && val.fract() == 0.0 {
            let v = vm.int(val as i64);
            ret1(vm, a, v)
        } else {
            ret1(vm, a, Value::float(val))
        };
    }
    let b = s.as_bytes();
    let lower = s.to_ascii_lowercase();
    if lower.contains("inf") || lower.contains("nan") || b.contains(&b'_') {
        return ret1(vm, a, Value::float(f64::NAN));
    }
    match s.parse::<f64>() {
        Ok(f) => {
            if f.is_finite() && f.fract() == 0.0 && f.abs() <= (i64::MAX as f64) && !(f == 0.0 && f.is_sign_negative()) {
                let v = vm.int(f as i64);
                ret1(vm, a, v)
            } else {
                ret1(vm, a, Value::float(f))
            }
        }
        Err(_) => ret1(vm, a, Value::float(f64::NAN)),
    }
}

fn js_f64_byte(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let f = farg(vm, a, 0);
    let idx = (farg(vm, a, 1) as usize).min(7);
    let le = vm.arg(a, 2) == Value::TRUE;
    let bytes = if le { f.to_le_bytes() } else { f.to_be_bytes() };
    let v = vm.int(bytes[idx] as i64);
    ret1(vm, a, v)
}

fn js_bytes_f64(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let le = vm.arg(a, 8) == Value::TRUE;
    let mut bytes = [0u8; 8];
    for (i, slot) in bytes.iter_mut().enumerate() {
        *slot = (farg(vm, a, i) as i64 & 0xFF) as u8;
    }
    let f = if le { f64::from_le_bytes(bytes) } else { f64::from_be_bytes(bytes) };
    ret1(vm, a, Value::float(f))
}

fn js_f32_byte(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let f = farg(vm, a, 0) as f32;
    let idx = (farg(vm, a, 1) as usize).min(3);
    let le = vm.arg(a, 2) == Value::TRUE;
    let bytes = if le { f.to_le_bytes() } else { f.to_be_bytes() };
    let v = vm.int(bytes[idx] as i64);
    ret1(vm, a, v)
}

fn js_bytes_f32(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let le = vm.arg(a, 4) == Value::TRUE;
    let mut bytes = [0u8; 4];
    for (i, slot) in bytes.iter_mut().enumerate() {
        *slot = (farg(vm, a, i) as i64 & 0xFF) as u8;
    }
    let f = if le { f32::from_le_bytes(bytes) } else { f32::from_be_bytes(bytes) };
    ret1(vm, a, Value::float(f as f64))
}

fn f64_to_f16_bits(f: f64) -> u16 {
    let bits = f.to_bits();
    let sign = ((bits >> 48) & 0x8000) as u16;
    let exp = ((bits >> 52) & 0x7ff) as i32;
    let mant = bits & 0x000f_ffff_ffff_ffff;

    if exp == 0x7ff {
        return if mant != 0 { sign | 0x7e00 } else { sign | 0x7c00 };
    }
    let unb = exp - 1023;
    if unb > 15 {
        return sign | 0x7c00;
    }
    if unb < -25 {
        return sign;
    }
    if unb >= -14 {
        let h_exp = ((unb + 15) as u16) << 10;
        let q = (mant >> 42) as u16;
        let rem = mant & ((1u64 << 42) - 1);
        let half = 1u64 << 41;
        let round_up = rem > half || (rem == half && (q & 1) != 0);
        return sign | (h_exp + q + u16::from(round_up));
    }
    // Subnormal: -25 <= unb <= -15
    let full = mant | (1u64 << 52);
    let shift = (28 - unb) as u32;
    let q = (full >> shift) as u16;
    let mask = (1u64 << shift) - 1;
    let rem = full & mask;
    let half = 1u64 << (shift - 1);
    let round_up = rem > half || (rem == half && (q & 1) != 0);
    sign | (q + u16::from(round_up))
}

fn f16_bits_to_f64(bits: u16) -> f64 {
    let sign = if (bits & 0x8000) != 0 { -1.0 } else { 1.0 };
    let exp = (bits >> 10) & 0x1f;
    let mant = bits & 0x03ff;
    if exp == 0x1f {
        return if mant != 0 { f64::NAN } else { sign * f64::INFINITY };
    }
    if exp == 0 {
        if mant == 0 {
            return if (bits & 0x8000) != 0 { -0.0 } else { 0.0 };
        }
        return sign * (f64::from(mant)) * f64::from_bits(0x3e70_0000_0000_0000); // 2^-24
    }
    let f_exp = ((u64::from(exp) + 1023 - 15) << 52) | (u64::from(mant) << 42);
    let s_bit = if (bits & 0x8000) != 0 { 1u64 << 63 } else { 0 };
    f64::from_bits(s_bit | f_exp)
}

fn js_f16_byte(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let bits = f64_to_f16_bits(farg(vm, a, 0));
    let idx = (farg(vm, a, 1) as usize).min(1);
    let le = vm.arg(a, 2) == Value::TRUE;
    let bytes = if le { bits.to_le_bytes() } else { bits.to_be_bytes() };
    let v = vm.int(bytes[idx] as i64);
    ret1(vm, a, v)
}

fn js_bytes_f16(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let b0 = (farg(vm, a, 0) as i64 & 0xFF) as u8;
    let b1 = (farg(vm, a, 1) as i64 & 0xFF) as u8;
    let le = vm.arg(a, 2) == Value::TRUE;
    let bits = if le { u16::from_le_bytes([b0, b1]) } else { u16::from_be_bytes([b0, b1]) };
    ret1(vm, a, Value::float(f16_bits_to_f64(bits)))
}

fn js_f16_bits(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let bits = f64_to_f16_bits(farg(vm, a, 0));
    let v = vm.int(bits as i64);
    ret1(vm, a, v)
}

fn js_bits_f16(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let bits = (farg(vm, a, 0) as i64 & 0xFFFF) as u16;
    ret1(vm, a, Value::float(f16_bits_to_f64(bits)))
}

fn js_f16_round(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let bits = f64_to_f16_bits(farg(vm, a, 0));
    ret1(vm, a, Value::float(f16_bits_to_f64(bits)))
}

fn js_math_expm1(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    ret1(vm, a, Value::float(farg(vm, a, 0).exp_m1()))
}

fn js_math_log1p(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    ret1(vm, a, Value::float(farg(vm, a, 0).ln_1p()))
}

fn js_math_cbrt(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    ret1(vm, a, Value::float(farg(vm, a, 0).cbrt()))
}

fn js_json_escape_str(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = sarg(vm, a, 0);
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\u{0008}' => out.push_str("\\b"),
            '\u{0009}' => out.push_str("\\t"),
            '\u{000A}' => out.push_str("\\n"),
            '\u{000C}' => out.push_str("\\f"),
            '\u{000D}' => out.push_str("\\r"),
            c if (c as u32) < 0x20 => {
                use std::fmt::Write;
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    let sv = vm.string(out.as_bytes());
    ret1(vm, a, sv)
}

#[inline]
fn in_cp_ranges(cp: u32, ranges: &[(u32, u32)]) -> bool {
    ranges
        .binary_search_by(|&(lo, hi)| {
            if cp < lo {
                std::cmp::Ordering::Greater
            } else if cp > hi {
                std::cmp::Ordering::Less
            } else {
                std::cmp::Ordering::Equal
            }
        })
        .is_ok()
}

#[inline]
fn is_nonchar_cp(cp: u32) -> bool {
    (0xFDD0..=0xFDEF).contains(&cp) || (cp & 0xFFFE) == 0xFFFE
}

const ZS_RANGES: &[(u32, u32)] = &[
    (0x0020, 0x0020), (0x00A0, 0x00A0), (0x1680, 0x1680), (0x2000, 0x200A),
    (0x202F, 0x202F), (0x205F, 0x205F), (0x3000, 0x3000),
];

const MARK_RANGES: &[(u32, u32)] = &[
    (0x0300, 0x036F), (0x0483, 0x0489), (0x0591, 0x05BD), (0x05BF, 0x05BF),
    (0x05C1, 0x05C2), (0x05C4, 0x05C5), (0x05C7, 0x05C7), (0x0610, 0x061A),
    (0x064B, 0x065F), (0x0670, 0x0670), (0x0900, 0x0903), (0x093A, 0x094F),
    (0x0951, 0x0957), (0x0962, 0x0963), (0x1AB0, 0x1AFF), (0x1DC0, 0x1DFF),
    (0x20D0, 0x20FF), (0x302A, 0x302F), (0x3099, 0x309A), (0xFE00, 0xFE0F),
    (0xFE20, 0xFE2F), (0xE0100, 0xE01EF),
];

const CF_RANGES: &[(u32, u32)] = &[
    (0x00AD, 0x00AD), (0x0600, 0x0605), (0x061C, 0x061C), (0x06DD, 0x06DD),
    (0x070F, 0x070F), (0x0890, 0x0891), (0x08E2, 0x08E2), (0x180E, 0x180E),
    (0x200B, 0x200F), (0x202A, 0x202E), (0x2060, 0x2064), (0x2066, 0x206F),
    (0xFEFF, 0xFEFF), (0xFFF9, 0xFFFB), (0x110BD, 0x110BD), (0x110CD, 0x110CD),
    (0x1BCA0, 0x1BCA3), (0x1D173, 0x1D17A), (0xE0001, 0xE0001), (0xE0020, 0xE007F),
];

const BIDI_CONTROL_RANGES: &[(u32, u32)] = &[
    (0x061C, 0x061C), (0x200E, 0x200F), (0x202A, 0x202E), (0x2066, 0x2069),
];

const DASH_RANGES: &[(u32, u32)] = &[
    (0x002D, 0x002D), (0x058A, 0x058A), (0x05BE, 0x05BE), (0x1400, 0x1400),
    (0x1806, 0x1806), (0x2010, 0x2015), (0x2E17, 0x2E17), (0x2E1A, 0x2E1A),
    (0x2E3A, 0x2E3B), (0x2E40, 0x2E40), (0x301C, 0x301C), (0x3030, 0x3030),
    (0x30A0, 0x30A0), (0xFE31, 0xFE32), (0xFE58, 0xFE58), (0xFE63, 0xFE63),
    (0xFF0D, 0xFF0D),
];

const QMARK_RANGES: &[(u32, u32)] = &[
    (0x0022, 0x0022), (0x0027, 0x0027), (0x00AB, 0x00AB), (0x00BB, 0x00BB),
    (0x2018, 0x201F), (0x2039, 0x203A), (0x2E42, 0x2E42), (0x300C, 0x300F),
    (0x301D, 0x301F), (0xFE41, 0xFE44), (0xFF02, 0xFF02), (0xFF07, 0xFF07),
    (0xFF62, 0xFF63),
];

const PUNCT_RANGES: &[(u32, u32)] = &[
    (0x0021, 0x0023), (0x0025, 0x002A), (0x002C, 0x002F), (0x003A, 0x003B),
    (0x003F, 0x0040), (0x005B, 0x005D), (0x005F, 0x005F), (0x007B, 0x007B),
    (0x007D, 0x007D), (0x00A1, 0x00A1), (0x00A7, 0x00A7), (0x00AB, 0x00AB),
    (0x00B6, 0x00B7), (0x00BB, 0x00BB), (0x00BF, 0x00BF), (0x2010, 0x2027),
    (0x2030, 0x205E), (0x3001, 0x3003), (0x3008, 0x3011), (0x3014, 0x301F),
    (0x3030, 0x3030), (0x303D, 0x303D), (0x30A0, 0x30A0), (0x30FB, 0x30FB),
    (0xFE10, 0xFE19), (0xFE30, 0xFE52), (0xFE54, 0xFE61), (0xFE63, 0xFE63),
    (0xFE68, 0xFE68), (0xFE6A, 0xFE6B), (0xFF01, 0xFF03), (0xFF05, 0xFF0A),
    (0xFF0C, 0xFF0F), (0xFF1A, 0xFF1B), (0xFF1F, 0xFF20), (0xFF3B, 0xFF3D),
    (0xFF3F, 0xFF3F), (0xFF5B, 0xFF5B), (0xFF5D, 0xFF5D), (0xFF5F, 0xFF65),
];

const SYM_RANGES: &[(u32, u32)] = &[
    (0x0024, 0x0024), (0x002B, 0x002B), (0x003C, 0x003E), (0x005E, 0x005E),
    (0x0060, 0x0060), (0x007C, 0x007C), (0x007E, 0x007E), (0x00A2, 0x00A6),
    (0x00A8, 0x00A9), (0x00AC, 0x00AC), (0x00AE, 0x00B1), (0x00B4, 0x00B4),
    (0x00B8, 0x00B8), (0x00D7, 0x00D7), (0x00F7, 0x00F7), (0x20A0, 0x20CF),
    (0x2190, 0x2BFF), (0x1F000, 0x1FAFF),
];

const PAT_WS_RANGES: &[(u32, u32)] = &[
    (0x0009, 0x000D), (0x0020, 0x0020), (0x0085, 0x0085), (0x200E, 0x200F),
    (0x2028, 0x2029),
];

const LOE_RANGES: &[(u32, u32)] = &[
    (0x0E40, 0x0E44), (0x0EC0, 0x0EC4), (0x19B5, 0x19B7), (0x19BA, 0x19BA),
    (0xAAB5, 0xAAB6), (0xAAB9, 0xAAB9), (0xAABB, 0xAABC),
];

const TITLE_RANGES: &[(u32, u32)] = &[
    (0x01C5, 0x01C5), (0x01C8, 0x01C8), (0x01CB, 0x01CB), (0x01F2, 0x01F2),
    (0x1F88, 0x1F8F), (0x1F98, 0x1F9F), (0x1FA8, 0x1FAF), (0x1FBC, 0x1FBC),
    (0x1FCC, 0x1FCC), (0x1FFC, 0x1FFC),
];

const LATIN_RANGES: &[(u32, u32)] = &[
    (0x0041, 0x005A), (0x0061, 0x007A), (0x00AA, 0x00AA), (0x00BA, 0x00BA),
    (0x00C0, 0x00D6), (0x00D8, 0x00F6), (0x00F8, 0x02B8), (0x02E0, 0x02E4),
    (0x1D00, 0x1D25), (0x1D2C, 0x1D5C), (0x1D62, 0x1D65), (0x1D6B, 0x1D77),
    (0x1D79, 0x1DBE), (0x1E00, 0x1EFF), (0x2071, 0x2071), (0x207F, 0x207F),
    (0x2090, 0x209C), (0x212A, 0x212B), (0x2132, 0x2132), (0x214E, 0x214E),
    (0x2160, 0x2188), (0x2C60, 0x2C7F), (0xA722, 0xA787), (0xA78B, 0xA7CA),
    (0xA7D0, 0xA7D1), (0xA7D3, 0xA7D3), (0xA7D5, 0xA7D9), (0xA7F2, 0xA7FF),
    (0xAB30, 0xAB5A), (0xAB5C, 0xAB64), (0xAB66, 0xAB69), (0xFB00, 0xFB06),
    (0xFF21, 0xFF3A), (0xFF41, 0xFF5A),
];

const GREEK_RANGES: &[(u32, u32)] = &[
    (0x0370, 0x0373), (0x0375, 0x0377), (0x037A, 0x037D), (0x037F, 0x037F),
    (0x0384, 0x0384), (0x0386, 0x0386), (0x0388, 0x038A), (0x038C, 0x038C),
    (0x038E, 0x03A1), (0x03A3, 0x03E1), (0x03F0, 0x03FF), (0x1D26, 0x1D2A),
    (0x1D5D, 0x1D61), (0x1D66, 0x1D6A), (0x1DBF, 0x1DBF), (0x1F00, 0x1F15),
    (0x1F18, 0x1F1D), (0x1F20, 0x1F45), (0x1F48, 0x1F4D), (0x1F50, 0x1F57),
    (0x1F59, 0x1F59), (0x1F5B, 0x1F5B), (0x1F5D, 0x1F5D), (0x1F5F, 0x1F7D),
    (0x1F80, 0x1FB4), (0x1FB6, 0x1FC4), (0x1FC6, 0x1FD3), (0x1FD6, 0x1FDB),
    (0x1FDD, 0x1FEF), (0x1FF2, 0x1FF4), (0x1FF6, 0x1FFE), (0x2126, 0x2126),
    (0xAB65, 0xAB65), (0x10140, 0x1018E), (0x101A0, 0x101A0), (0x1D200, 0x1D245),
];

const CYRILLIC_RANGES: &[(u32, u32)] = &[
    (0x0400, 0x0484), (0x0487, 0x052F), (0x1C80, 0x1C88), (0x1D2B, 0x1D2B),
    (0x1D78, 0x1D78), (0x2DE0, 0x2DFF), (0xA640, 0xA69F), (0xFE2E, 0xFE2F),
];

const HAN_RANGES: &[(u32, u32)] = &[
    (0x2E80, 0x2E99), (0x2E9B, 0x2EF3), (0x2F00, 0x2FD5), (0x3005, 0x3005),
    (0x3007, 0x3007), (0x3021, 0x3029), (0x3038, 0x303B), (0x3400, 0x4DBF),
    (0x4E00, 0x9FFF), (0xF900, 0xFA6D), (0xFA70, 0xFAD9), (0x20000, 0x2A6DF),
    (0x2A700, 0x2B81D), (0x2B820, 0x2CEAD), (0x2CEB0, 0x2EBE0), (0x2EBF0, 0x2EE5D),
    (0x2F800, 0x2FA1D), (0x30000, 0x3134A), (0x31350, 0x323AF),
];

const HIRAGANA_RANGES: &[(u32, u32)] = &[
    (0x3041, 0x3096), (0x309D, 0x309F), (0x1B001, 0x1B11F), (0x1B132, 0x1B132),
    (0x1B150, 0x1B152), (0x1F200, 0x1F200),
];

const KATAKANA_RANGES: &[(u32, u32)] = &[
    (0x30A1, 0x30FA), (0x30FD, 0x30FF), (0x31F0, 0x31FF), (0x32D0, 0x32FE),
    (0x3300, 0x3357), (0xFF66, 0xFF6F), (0xFF71, 0xFF9D), (0x1AFF0, 0x1AFF3),
    (0x1AFF5, 0x1AFFB), (0x1AFFD, 0x1AFFE), (0x1B000, 0x1B000), (0x1B120, 0x1B122),
    (0x1B155, 0x1B155), (0x1B164, 0x1B167),
];

const ARABIC_RANGES: &[(u32, u32)] = &[
    (0x0600, 0x0604), (0x0606, 0x060B), (0x060D, 0x061A), (0x061C, 0x061E),
    (0x0620, 0x063F), (0x0641, 0x064A), (0x0656, 0x066F), (0x0671, 0x06DC),
    (0x06DE, 0x06FF), (0x0750, 0x077F), (0x0870, 0x0891), (0x0898, 0x08E1),
    (0x08E3, 0x08FF), (0xFB50, 0xFD3D), (0xFD40, 0xFDCF), (0xFDF0, 0xFDFF),
    (0xFE70, 0xFE74), (0xFE76, 0xFEFC), (0x10EC2, 0x10EC4), (0x10EFC, 0x10EFF),
    (0x1EE00, 0x1EEFF),
];

const HEBREW_RANGES: &[(u32, u32)] = &[
    (0x0591, 0x05C7), (0x05D0, 0x05EA), (0x05EF, 0x05F4), (0xFB1D, 0xFB36),
    (0xFB38, 0xFB3C), (0xFB3E, 0xFB3E), (0xFB40, 0xFB41), (0xFB43, 0xFB44),
    (0xFB46, 0xFB4F),
];

const DEVANAGARI_RANGES: &[(u32, u32)] = &[
    (0x0900, 0x0950), (0x0955, 0x0963), (0x0966, 0x097F), (0xA8E0, 0xA8FF),
    (0x11B00, 0x11B09),
];

const HANGUL_RANGES: &[(u32, u32)] = &[
    (0x1100, 0x11FF), (0x302E, 0x302F), (0x3131, 0x318E), (0x3200, 0x321E),
    (0x3260, 0x327E), (0xA960, 0xA97C), (0xAC00, 0xD7A3), (0xD7B0, 0xD7C6),
    (0xD7CB, 0xD7FB), (0xFFA0, 0xFFDC),
];

const SC_RANGES: &[(u32, u32)] = &[
    (0x0024, 0x0024), (0x00A2, 0x00A5), (0x058F, 0x058F), (0x060B, 0x060B),
    (0x07FE, 0x07FF), (0x09F2, 0x09F3), (0x09FB, 0x09FB), (0x0AF1, 0x0AF1),
    (0x0BF9, 0x0BF9), (0x0E3F, 0x0E3F), (0x17DB, 0x17DB), (0x20A0, 0x20CF),
    (0xA838, 0xA838), (0xFDFC, 0xFDFC), (0xFE69, 0xFE69), (0xFF04, 0xFF04),
    (0xFFE0, 0xFFE1), (0xFFE5, 0xFFE6),
];

const PC_RANGES: &[(u32, u32)] = &[
    (0x005F, 0x005F), (0x203F, 0x2040), (0x2054, 0x2054), (0xFE33, 0xFE34),
    (0xFE4D, 0xFE4F), (0xFF3F, 0xFF3F),
];

const PS_RANGES: &[(u32, u32)] = &[
    (0x0028, 0x0028), (0x005B, 0x005B), (0x007B, 0x007B), (0x0F3A, 0x0F3A),
    (0x0F3C, 0x0F3C), (0x169B, 0x169B), (0x201A, 0x201A), (0x201E, 0x201E),
    (0x2045, 0x2045), (0x207D, 0x207D), (0x208D, 0x208D), (0x2308, 0x2308),
    (0x230A, 0x230A), (0x2329, 0x2329), (0x2768, 0x2768), (0x276A, 0x276A),
    (0x276C, 0x276C), (0x276E, 0x276E), (0x2770, 0x2770), (0x2772, 0x2772),
    (0x2774, 0x2774), (0x27C5, 0x27C5), (0x27E6, 0x27E6), (0x27E8, 0x27E8),
    (0x27EA, 0x27EA), (0x27EC, 0x27EC), (0x27EE, 0x27EE), (0x2983, 0x2983),
    (0x2985, 0x2985), (0x2987, 0x2987), (0x2989, 0x2989), (0x298B, 0x298B),
    (0x298D, 0x298D), (0x298F, 0x298F), (0x2991, 0x2991), (0x2993, 0x2993),
    (0x2995, 0x2995), (0x2997, 0x2997), (0x29D8, 0x29D8), (0x29DA, 0x29DA),
    (0x29FC, 0x29FC), (0x2E22, 0x2E22), (0x2E24, 0x2E24), (0x2E26, 0x2E26),
    (0x2E28, 0x2E28), (0x3008, 0x3008), (0x300A, 0x300A), (0x300C, 0x300C),
    (0x300E, 0x300E), (0x3010, 0x3010), (0x3014, 0x3014), (0x3016, 0x3016),
    (0x3018, 0x3018), (0x301A, 0x301A), (0x301D, 0x301D), (0xFD3F, 0xFD3F),
    (0xFE17, 0xFE17), (0xFE35, 0xFE35), (0xFE37, 0xFE37), (0xFE39, 0xFE39),
    (0xFE3B, 0xFE3B), (0xFE3D, 0xFE3D), (0xFE3F, 0xFE3F), (0xFE41, 0xFE41),
    (0xFE43, 0xFE43), (0xFE47, 0xFE47), (0xFE59, 0xFE59), (0xFE5B, 0xFE5B),
    (0xFE5D, 0xFE5D), (0xFF08, 0xFF08), (0xFF3B, 0xFF3B), (0xFF5B, 0xFF5B),
    (0xFF5F, 0xFF5F), (0xFF62, 0xFF62),
];

const PE_RANGES: &[(u32, u32)] = &[
    (0x0029, 0x0029), (0x005D, 0x005D), (0x007D, 0x007D), (0x0F3B, 0x0F3B),
    (0x0F3D, 0x0F3D), (0x169C, 0x169C), (0x2046, 0x2046), (0x207E, 0x207E),
    (0x208E, 0x208E), (0x2309, 0x2309), (0x230B, 0x230B), (0x232A, 0x232A),
    (0x2769, 0x2769), (0x276B, 0x276B), (0x276D, 0x276D), (0x276F, 0x276F),
    (0x2771, 0x2771), (0x2773, 0x2773), (0x2775, 0x2775), (0x27C6, 0x27C6),
    (0x27E7, 0x27E7), (0x27E9, 0x27E9), (0x27EB, 0x27EB), (0x27ED, 0x27ED),
    (0x27EF, 0x27EF), (0x2984, 0x2984), (0x2986, 0x2986), (0x2988, 0x2988),
    (0x298A, 0x298A), (0x298C, 0x298C), (0x298E, 0x298E), (0x2990, 0x2990),
    (0x2992, 0x2992), (0x2994, 0x2994), (0x2996, 0x2996), (0x2998, 0x2998),
    (0x29D9, 0x29D9), (0x29DB, 0x29DB), (0x29FD, 0x29FD), (0x2E23, 0x2E23),
    (0x2E25, 0x2E25), (0x2E27, 0x2E27), (0x2E29, 0x2E29), (0x3009, 0x3009),
    (0x300B, 0x300B), (0x300D, 0x300D), (0x300F, 0x300F), (0x3011, 0x3011),
    (0x3015, 0x3015), (0x3017, 0x3017), (0x3019, 0x3019), (0x301B, 0x301B),
    (0x301E, 0x301F), (0xFD3E, 0xFD3E), (0xFE18, 0xFE18), (0xFE36, 0xFE36),
    (0xFE38, 0xFE38), (0xFE3A, 0xFE3A), (0xFE3C, 0xFE3C), (0xFE3E, 0xFE3E),
    (0xFE40, 0xFE40), (0xFE42, 0xFE42), (0xFE44, 0xFE44), (0xFE48, 0xFE48),
    (0xFE5A, 0xFE5A), (0xFE5C, 0xFE5C), (0xFE5E, 0xFE5E), (0xFF09, 0xFF09),
    (0xFF3D, 0xFF3D), (0xFF5D, 0xFF5D), (0xFF60, 0xFF60), (0xFF63, 0xFF63),
];

const PI_RANGES: &[(u32, u32)] = &[
    (0x00AB, 0x00AB), (0x2018, 0x2018), (0x201B, 0x201C), (0x201F, 0x201F),
    (0x2039, 0x2039), (0x2E02, 0x2E02), (0x2E04, 0x2E04), (0x2E09, 0x2E09),
    (0x2E0C, 0x2E0C), (0x2E1C, 0x2E1C), (0x2E20, 0x2E20),
];

const PF_RANGES: &[(u32, u32)] = &[
    (0x00BB, 0x00BB), (0x2019, 0x2019), (0x201D, 0x201D), (0x203A, 0x203A),
    (0x2E03, 0x2E03), (0x2E05, 0x2E05), (0x2E0A, 0x2E0A), (0x2E0D, 0x2E0D),
    (0x2E1D, 0x2E1D), (0x2E21, 0x2E21),
];

const VS_RANGES: &[(u32, u32)] = &[
    (0x180B, 0x180D), (0x180F, 0x180F), (0xFE00, 0xFE0F), (0xE0100, 0xE01EF),
];

const EMOJI_MOD_RANGES: &[(u32, u32)] = &[(0x1F3FB, 0x1F3FF)];

const PAT_SYN_RANGES: &[(u32, u32)] = &[
    (0x0021, 0x002F), (0x003A, 0x0040), (0x005B, 0x005E), (0x0060, 0x0060),
    (0x007B, 0x007E), (0x00A1, 0x00A7), (0x00A9, 0x00A9), (0x00AB, 0x00AC),
    (0x00AE, 0x00AE), (0x00B0, 0x00B1), (0x00B6, 0x00B6), (0x00BB, 0x00BB),
    (0x00BF, 0x00BF), (0x00D7, 0x00D7), (0x00F7, 0x00F7), (0x2010, 0x2027),
    (0x2030, 0x203E), (0x2041, 0x2053), (0x2055, 0x205E), (0x2190, 0x245F),
    (0x2500, 0x2775), (0x2794, 0x2BFF), (0x2E00, 0x2E7F), (0x3001, 0x3003),
    (0x3008, 0x3020), (0x3030, 0x3030), (0xFD3E, 0xFD3F), (0xFE45, 0xFE46),
];

const UNIFIED_IDEO_RANGES: &[(u32, u32)] = &[
    (0x3400, 0x4DBF), (0x4E00, 0x9FFF), (0xFA0E, 0xFA0F), (0xFA11, 0xFA11),
    (0xFA13, 0xFA14), (0xFA1F, 0xFA1F), (0xFA21, 0xFA21), (0xFA23, 0xFA24),
    (0xFA27, 0xFA29), (0x20000, 0x2A6DF), (0x2A700, 0x2B81D), (0x2B820, 0x2CEAD),
    (0x2CEB0, 0x2EBE0), (0x2EBF0, 0x2EE5D), (0x30000, 0x3134A), (0x31350, 0x323AF),
];

const DEPRECATED_RANGES: &[(u32, u32)] = &[
    (0x0149, 0x0149), (0x0673, 0x0673), (0x0F77, 0x0F77), (0x0F79, 0x0F79),
    (0x17A3, 0x17A4), (0x206A, 0x206F), (0x2329, 0x232A), (0xE0001, 0xE0001),
];

const EXTENDER_RANGES: &[(u32, u32)] = &[
    (0x00B7, 0x00B7), (0x02D0, 0x02D1), (0x0640, 0x0640), (0x07FA, 0x07FA),
    (0x0E46, 0x0E46), (0x0EC6, 0x0EC6), (0x1843, 0x1843), (0x3005, 0x3005),
    (0x3031, 0x3035), (0x309D, 0x309E), (0x30FC, 0x30FE), (0xFF70, 0xFF70),
    (0xFF9E, 0xFF9F),
];

const SOFT_DOTTED_RANGES: &[(u32, u32)] = &[
    (0x0069, 0x006A), (0x012F, 0x012F), (0x0249, 0x0249), (0x0268, 0x0268),
    (0x029D, 0x029D), (0x02B2, 0x02B2), (0x03F3, 0x03F3), (0x0456, 0x0456),
    (0x0458, 0x0458), (0x1D62, 0x1D62), (0x1D96, 0x1D96), (0x1DA4, 0x1DA4),
    (0x1DA8, 0x1DA8), (0x1E2D, 0x1E2D), (0x1ECB, 0x1ECB), (0x2071, 0x2071),
    (0x2148, 0x2149), (0x2C7C, 0x2C7C),
];

fn re_script_match(val: &str, cp: u32) -> bool {
    match val {
        "Latin" | "Latn" => in_cp_ranges(cp, LATIN_RANGES),
        "Greek" | "Grek" => in_cp_ranges(cp, GREEK_RANGES),
        "Cyrillic" | "Cyrl" => in_cp_ranges(cp, CYRILLIC_RANGES),
        "Han" | "Hani" => in_cp_ranges(cp, HAN_RANGES),
        "Hiragana" | "Hira" => in_cp_ranges(cp, HIRAGANA_RANGES),
        "Katakana" | "Kana" => in_cp_ranges(cp, KATAKANA_RANGES),
        "Arabic" | "Arab" => in_cp_ranges(cp, ARABIC_RANGES),
        "Hebrew" | "Hebr" => in_cp_ranges(cp, HEBREW_RANGES),
        "Devanagari" | "Deva" => in_cp_ranges(cp, DEVANAGARI_RANGES),
        "Hangul" | "Hang" => in_cp_ranges(cp, HANGUL_RANGES),
        "Inherited" | "Zinh" | "Qaai" => in_cp_ranges(cp, &[(0x0300, 0x036F), (0x1AB0, 0x1AFF), (0x1DC0, 0x1DFF), (0x20D0, 0x20FF), (0xFE00, 0xFE0F), (0xFE20, 0xFE2F), (0xE0100, 0xE01EF)]),
        "Common" | "Zyyy" => {
            !in_cp_ranges(cp, LATIN_RANGES)
                && !in_cp_ranges(cp, GREEK_RANGES)
                && !in_cp_ranges(cp, CYRILLIC_RANGES)
                && !in_cp_ranges(cp, HAN_RANGES)
                && !in_cp_ranges(cp, HIRAGANA_RANGES)
                && !in_cp_ranges(cp, KATAKANA_RANGES)
                && !in_cp_ranges(cp, ARABIC_RANGES)
                && !in_cp_ranges(cp, HEBREW_RANGES)
                && !in_cp_ranges(cp, DEVANAGARI_RANGES)
                && !in_cp_ranges(cp, HANGUL_RANGES)
                && cp <= 0x10FFFF
                && !(0xD800..=0xDFFF).contains(&cp)
        }
        _ => false,
    }
}

fn re_prop_match(name: &str, val: &str, cp: u32) -> bool {
    if matches!(name, "Script" | "sc" | "Script_Extensions" | "scx") {
        return re_script_match(val, cp);
    }
    let key = if val.is_empty() { name } else { val };
    let ch = char::from_u32(cp);
    match key {
        "ASCII" => cp <= 0x7F,
        "ASCII_Hex_Digit" | "AHex" => matches!(cp, 0x30..=0x39 | 0x41..=0x46 | 0x61..=0x66),
        "Hex_Digit" | "Hex" => matches!(cp, 0x30..=0x39 | 0x41..=0x46 | 0x61..=0x66 | 0xFF10..=0xFF19 | 0xFF21..=0xFF26 | 0xFF41..=0xFF46),
        "Any" => cp <= 0x10FFFF,
        "Assigned" => cp <= 0x10FFFF && !is_nonchar_cp(cp) && !(0xD800..=0xDFFF).contains(&cp),
        "Unassigned" | "Cn" => is_nonchar_cp(cp),
        "Noncharacter_Code_Point" | "NChar" => is_nonchar_cp(cp),
        "Bidi_Control" | "Bidi_C" => in_cp_ranges(cp, BIDI_CONTROL_RANGES),
        "Join_Control" | "Join_C" => cp == 0x200C || cp == 0x200D,
        "Dash" => in_cp_ranges(cp, DASH_RANGES),
        "Quotation_Mark" | "QMark" => in_cp_ranges(cp, QMARK_RANGES),
        "Pattern_White_Space" | "Pat_WS" => in_cp_ranges(cp, PAT_WS_RANGES),
        "Logical_Order_Exception" | "LOE" => in_cp_ranges(cp, LOE_RANGES),
        "White_Space" | "space" => ch.is_some_and(char::is_whitespace),
        "Alphabetic" | "Alpha" => ch.is_some_and(char::is_alphabetic),
        "Lowercase" | "Lower" | "Ll" | "Lowercase_Letter" => ch.is_some_and(char::is_lowercase),
        "Uppercase" | "Upper" | "Lu" | "Uppercase_Letter" => ch.is_some_and(char::is_uppercase),
        "Lt" | "Titlecase_Letter" => in_cp_ranges(cp, TITLE_RANGES),
        "L" | "Letter" | "LC" | "Cased_Letter" => ch.is_some_and(char::is_alphabetic),
        "Nd" | "Decimal_Number" | "digit" => (0x30..=0x39).contains(&cp) || ch.is_some_and(|c| c.is_numeric() && c.is_ascii()),
        "N" | "Number" => ch.is_some_and(char::is_numeric),
        "Zs" | "Space_Separator" => in_cp_ranges(cp, ZS_RANGES),
        "Zl" | "Line_Separator" => cp == 0x2028,
        "Zp" | "Paragraph_Separator" => cp == 0x2029,
        "Z" | "Separator" => in_cp_ranges(cp, ZS_RANGES) || cp == 0x2028 || cp == 0x2029,
        "Cc" | "Control" | "cntrl" => cp <= 0x1F || (0x7F..=0x9F).contains(&cp),
        "Cf" | "Format" => in_cp_ranges(cp, CF_RANGES),
        "Cs" | "Surrogate" => (0xD800..=0xDFFF).contains(&cp),
        "Co" | "Private_Use" => (0xE000..=0xF8FF).contains(&cp) || (0xF0000..=0xFFFFD).contains(&cp) || (0x100000..=0x10FFFD).contains(&cp),
        "C" | "Other" => {
            cp <= 0x1F
                || (0x7F..=0x9F).contains(&cp)
                || (0xD800..=0xDFFF).contains(&cp)
                || in_cp_ranges(cp, CF_RANGES)
                || (0xE000..=0xF8FF).contains(&cp)
                || (0xF0000..=0xFFFFD).contains(&cp)
                || (0x100000..=0x10FFFD).contains(&cp)
        }
        "P" | "Punctuation" | "punct" => in_cp_ranges(cp, PUNCT_RANGES),
        "S" | "Symbol" => in_cp_ranges(cp, SYM_RANGES),
        "M" | "Mark" | "Combining_Mark" | "Mn" | "Nonspacing_Mark" => in_cp_ranges(cp, MARK_RANGES),
        "Cased" => ch.is_some_and(|c| c.is_lowercase() || c.is_uppercase()) || in_cp_ranges(cp, TITLE_RANGES),
        "Changes_When_Lowercased" | "CWL" => ch.is_some_and(|c| c.to_lowercase().next() != Some(c)),
        "Changes_When_Uppercased" | "CWU" => ch.is_some_and(|c| c.to_uppercase().next() != Some(c)),
        "Changes_When_Titlecased" | "CWT" => ch.is_some_and(char::is_lowercase),
        "Changes_When_Casefolded" | "CWCF" => ch.is_some_and(|c| c.to_lowercase().next() != Some(c)),
        "Changes_When_Casemapped" | "CWCM" => ch.is_some_and(|c| c.to_lowercase().next() != Some(c) || c.to_uppercase().next() != Some(c)),
        "ID_Start" | "IDS" => ch.is_some_and(char::is_alphabetic),
        "ID_Continue" | "IDC" => ch.is_some_and(char::is_alphanumeric) || cp == b'_' as u32 || in_cp_ranges(cp, MARK_RANGES),
        "Default_Ignorable_Code_Point" | "DI" => in_cp_ranges(cp, CF_RANGES) || (0x034F..=0x034F).contains(&cp) || (0x115F..=0x1160).contains(&cp) || (0x17B4..=0x17B5).contains(&cp) || (0x3164..=0x3164).contains(&cp) || (0xFFA0..=0xFFA0).contains(&cp),
        "Math" | "Sm" | "Math_Symbol" => matches!(cp, 0x2B | 0x3C..=0x3E | 0x5E | 0x7C | 0x7E | 0xAC | 0xB1 | 0xD7 | 0xF7 | 0x2016 | 0x2032..=0x2034 | 0x2044 | 0x2052 | 0x2061..=0x2064 | 0x2200..=0x22FF | 0x27C0..=0x27EF | 0x2980..=0x2AFF),
        "Sc" | "Currency_Symbol" => in_cp_ranges(cp, SC_RANGES),
        "Sk" | "Modifier_Symbol" => matches!(cp, 0x5E | 0x60 | 0xA8 | 0xAF | 0xB4 | 0xB8 | 0x02C2..=0x02C5 | 0x02D2..=0x02DF | 0x02E5..=0x02EB | 0x02ED | 0x02EF..=0x02FF | 0xFF3E | 0xFF40 | 0xFFE3),
        "So" | "Other_Symbol" => in_cp_ranges(cp, SYM_RANGES) && !in_cp_ranges(cp, SC_RANGES),
        "Pc" | "Connector_Punctuation" => in_cp_ranges(cp, PC_RANGES),
        "Pd" | "Dash_Punctuation" => in_cp_ranges(cp, DASH_RANGES),
        "Ps" | "Open_Punctuation" => in_cp_ranges(cp, PS_RANGES),
        "Pe" | "Close_Punctuation" => in_cp_ranges(cp, PE_RANGES),
        "Pi" | "Initial_Punctuation" => in_cp_ranges(cp, PI_RANGES),
        "Pf" | "Final_Punctuation" => in_cp_ranges(cp, PF_RANGES),
        "Po" | "Other_Punctuation" => {
            in_cp_ranges(cp, PUNCT_RANGES)
                && !in_cp_ranges(cp, PC_RANGES)
                && !in_cp_ranges(cp, DASH_RANGES)
                && !in_cp_ranges(cp, PS_RANGES)
                && !in_cp_ranges(cp, PE_RANGES)
                && !in_cp_ranges(cp, PI_RANGES)
                && !in_cp_ranges(cp, PF_RANGES)
        }
        "Lm" | "Modifier_Letter" => matches!(cp, 0x02B0..=0x02C1 | 0x02C6..=0x02D1 | 0x02E0..=0x02E4 | 0x02EC | 0x02EE | 0x0374 | 0x037A | 0x0559 | 0x0640 | 0x06E5..=0x06E6 | 0x07F4..=0x07F5 | 0x07FA | 0x0971 | 0x0E46 | 0x0EC6 | 0x17D7 | 0x1843 | 0x1C78..=0x1C7D | 0x1D2C..=0x1D6A | 0x1D78 | 0x1D9B..=0x1DBF | 0x2071 | 0x207F | 0x2090..=0x209C | 0x3005 | 0x3031..=0x3035 | 0x303B | 0x309D..=0x309E | 0x30FC..=0x30FE | 0xFF70 | 0xFF9E..=0xFF9F),
        "Lo" | "Other_Letter" => ch.is_some_and(|c| c.is_alphabetic() && !c.is_lowercase() && !c.is_uppercase()) && !in_cp_ranges(cp, TITLE_RANGES),
        "Mc" | "Spacing_Mark" => matches!(cp, 0x0903 | 0x093B | 0x093E..=0x0940 | 0x0949..=0x094C | 0x094E..=0x094F | 0x0982..=0x0983 | 0x09BE..=0x09C0 | 0x09C7..=0x09C8 | 0x09CB..=0x09CC | 0x09D7),
        "Me" | "Enclosing_Mark" => matches!(cp, 0x0488..=0x0489 | 0x1ABE | 0x20DD..=0x20E0 | 0x20E2..=0x20E4 | 0xA670..=0xA672),
        "Nl" | "Letter_Number" => matches!(cp, 0x16EE..=0x16F0 | 0x2160..=0x2182 | 0x2185..=0x2188 | 0x3007 | 0x3021..=0x3029 | 0x3038..=0x303A | 0xA6E6..=0xA6EF),
        "No" | "Other_Number" => ch.is_some_and(|c| c.is_numeric() && !c.is_ascii_digit()),
        "Deprecated" | "Dep" => in_cp_ranges(cp, DEPRECATED_RANGES),
        "Diacritic" | "Dia" => in_cp_ranges(cp, MARK_RANGES),
        "Extender" | "Ext" => in_cp_ranges(cp, EXTENDER_RANGES),
        "Ideographic" | "Ideo" | "Unified_Ideograph" | "UIdeo" => in_cp_ranges(cp, UNIFIED_IDEO_RANGES),
        "Pattern_Syntax" | "Pat_Syn" => in_cp_ranges(cp, PAT_SYN_RANGES),
        "Soft_Dotted" | "SD" => in_cp_ranges(cp, SOFT_DOTTED_RANGES),
        "Variation_Selector" | "VS" => in_cp_ranges(cp, VS_RANGES),
        "Emoji_Modifier" | "EMod" => in_cp_ranges(cp, EMOJI_MOD_RANGES),
        "Emoji_Component" | "EComp" => matches!(cp, 0x23 | 0x2A | 0x30..=0x39 | 0x200D | 0x20E3 | 0xFE0F | 0x1F1E6..=0x1F1FF | 0x1F3FB..=0x1F3FF | 0x1F9B0..=0x1F9B3 | 0xE0020..=0xE007F),
        "Emoji" | "Extended_Pictographic" | "ExtPict" | "Emoji_Presentation" | "EPres" => matches!(cp, 0x23 | 0x2A | 0x30..=0x39 | 0xA9 | 0xAE | 0x203C | 0x2049 | 0x2122 | 0x2139 | 0x2194..=0x21AA | 0x231A..=0x23FF | 0x24C2 | 0x25AA..=0x27BF | 0x2934..=0x2935 | 0x2B05..=0x2B55 | 0x3030 | 0x303D | 0x3297 | 0x3299 | 0x1F000..=0x1FAFF),
        "Emoji_Modifier_Base" | "EBase" => matches!(cp, 0x261D | 0x26F9 | 0x270A..=0x270D | 0x1F385 | 0x1F3C2..=0x1F3C4 | 0x1F3C7 | 0x1F3CA..=0x1F3CC | 0x1F442..=0x1F443 | 0x1F446..=0x1F450 | 0x1F466..=0x1F478 | 0x1F47C | 0x1F481..=0x1F483 | 0x1F485..=0x1F487 | 0x1F4AA | 0x1F574..=0x1F575 | 0x1F57A | 0x1F590 | 0x1F595..=0x1F596 | 0x1F645..=0x1F647 | 0x1F64B..=0x1F64F | 0x1F6A3 | 0x1F6B4..=0x1F6B6 | 0x1F6C0 | 0x1F6CC | 0x1F90C | 0x1F90F | 0x1F918..=0x1F91F | 0x1F926 | 0x1F930..=0x1F939 | 0x1F93C..=0x1F93E | 0x1F977 | 0x1F9B5..=0x1F9B6 | 0x1F9B8..=0x1F9B9 | 0x1F9BB | 0x1F9CD..=0x1F9CF | 0x1F9D1..=0x1F9DD),
        "Sentence_Terminal" | "STerm" => matches!(cp, 0x21 | 0x2E | 0x3F | 0x0589 | 0x061F | 0x06D4 | 0x0700..=0x0702 | 0x0964..=0x0965 | 0x104A..=0x104B | 0x166E | 0x1803 | 0x1809 | 0x203C..=0x203D | 0x2047..=0x2049 | 0x3002 | 0xFE52 | 0xFE56..=0xFE57 | 0xFF01 | 0xFF0E | 0xFF1F | 0xFF61),
        "Terminal_Punctuation" | "Term" => matches!(cp, 0x21 | 0x2C | 0x2E | 0x3A..=0x3B | 0x3F | 0x037E | 0x0387 | 0x0589 | 0x05C3 | 0x060C | 0x061B | 0x061F | 0x06D4 | 0x0964..=0x0965 | 0x203C..=0x203D | 0x2047..=0x2049 | 0x3001..=0x3002 | 0xFE50..=0xFE52 | 0xFE54..=0xFE57 | 0xFF01 | 0xFF0C | 0xFF0E | 0xFF1A..=0xFF1B | 0xFF1F | 0xFF61 | 0xFF64),
        _ => false,
    }
}

fn js_re_prop_match(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let name = sarg(vm, a, 0);
    let val = sarg(vm, a, 1);
    let cp_f = farg(vm, a, 2);
    let ok = if cp_f.is_finite() && cp_f >= 0.0 && cp_f <= 0x10FFFF as f64 {
        re_prop_match(&name, &val, cp_f as u32)
    } else {
        false
    };
    ret1(vm, a, Value::bool(ok))
}
