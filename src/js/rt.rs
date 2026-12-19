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
    if abs.fract() == 0.0 && abs < 1e21 {
        if abs < (i64::MAX as f64) {
            return format!("{}", f as i64);
        }
        return format!("{f:.0}");
    }
    // Use Rust's shortest round-trip Display, which matches ECMA-262 for most values.
    let s = format!("{f}");
    s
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
    let d = farg(vm, a, 1);
    let d = if d.is_nan() { 0 } else { d.trunc() as i64 };
    if !(0..=100).contains(&d) {
        return Err(js_err(vm, "RangeError", "toFixed() digits argument must be between 0 and 100"));
    }
    let s = if n.is_nan() || n.is_infinite() {
        format_js_num(n)
    } else {
        format!("{:.*}", d as usize, n)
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

fn decode_uri_bytes(s: &str) -> Result<String, &'static str> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err("URIError: URI malformed");
            }
            let h1 = (bytes[i + 1] as char).to_digit(16);
            let h2 = (bytes[i + 2] as char).to_digit(16);
            match (h1, h2) {
                (Some(a), Some(b)) => {
                    out.push(((a << 4) | b) as u8);
                    i += 3;
                }
                _ => return Err("URIError: URI malformed"),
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
    match decode_uri_bytes(&s) {
        Ok(out) => {
            let sv = vm.string(out.as_bytes());
            ret1(vm, a, sv)
        }
        Err(msg) => Err(js_err(vm, "URIError", msg)),
    }
}

fn js_decode_uri_component(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    js_decode_uri(vm, a)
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
                let mut ranges = Vec::with_capacity(cc.body.len());
                for el in &cc.body {
                    ranges.push(self.class_el(el));
                }
                let neg = self.b.int(i64::from(cc.negative));
                let rr = self.list(ranges);
                self.node("Class", &[neg, rr])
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
            _ => {
                let z = self.b.int(-1);
                let z2 = self.b.int(-1);
                self.node("Range", &[z, z2])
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
