//! Irreducible Rust native helpers for the JS runtime (`qc/es-prim.qc`, `qc/es-rt.qc`).
//! Pure algorithmic helpers (JSON, URI, Float16, byte packing, number parsing, float predicates,
//! small UTF-16 ops) live in `qc/es-prim.qc`; only host/OXC/CPU/bulk-slice ops remain here.

use std::borrow::Cow;
use std::cell::Cell;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::value::{TAG_FUNC, TAG_STR, TAG_TABLE, Value};
use crate::vm::{Args, N, NativeFn, Vm};

use super::re::{is_es_ws, js_re_parse, js_re_prop_match};

thread_local! {
    static TICK_REMAINING: Cell<u64> = const { Cell::new(u64::MAX) };
    static DEADLINE: Cell<Option<Instant>> = const { Cell::new(None) };
}

pub fn set_tick_budget(budget: u64) { TICK_REMAINING.with(|c| c.set(budget)); }
pub fn set_deadline_ms(ms: u64) {
    DEADLINE.with(|c| c.set((ms != 0).then(|| Instant::now() + Duration::from_millis(ms))));
}

macro_rules! unary_f64 {
    ($name:ident, |$x:ident| $body:expr) => {
        fn $name(vm: &mut Vm, a: Args) -> Result<usize, Value> {
            let $x = farg(vm, a, 0);
            ret1(vm, a, Value::float($body))
        }
    };
}
macro_rules! str_slice_op {
    ($name:ident, |$s:ident| $body:expr) => {
        fn $name(vm: &mut Vm, a: Args) -> Result<usize, Value> {
            let arg = vm.arg(a, 0);
            let bytes = {
                let $s = str_arg(vm, a, 0);
                let r: &str = $body;
                if r.len() == $s.len() { return ret1(vm, a, arg); }
                r.as_bytes().to_vec()
            };
            ret_str(vm, a, &bytes)
        }
    };
}

pub(crate) const NATIVES: &[(&str, NativeFn)] = &[
    ("js-parse", js_parse), ("js-tick", js_tick), ("js-date-now", js_date_now),
    ("js-f64-bits", js_f64_bits), ("js-bits-f64", js_bits_f64),
    ("js-f32-bits", js_f32_bits), ("js-bits-f32", js_bits_f32),
    ("js-fast-get", js_fast_get), ("js-fast-set", js_fast_set),
    ("js-parse-f64", js_parse_f64),
    ("js-num-to-str", js_num_to_str), ("js-f64-fixed", js_f64_fixed),
    ("js-f64-exp", js_f64_exp), ("js-f64-prec", js_f64_prec),
    ("js-math-expm1", js_math_expm1), ("js-math-log1p", js_math_log1p),
    ("js-math-cbrt", js_math_cbrt),
    ("js-str-len", js_str_len), ("js-str-char-code-at", js_str_char_code_at),
    ("js-str-eq", js_str_eq), ("js-str-cmp", js_str_cmp),
    ("js-str-from-char-code", js_str_from_char_code), ("js-str-from-code-point", js_str_from_code_point),
    ("js-str-from-char-code-arr", js_str_from_char_code_arr), ("js-str-from-code-point-arr", js_str_from_code_point_arr),
    ("js-str-index-of", js_str_index_of), ("js-str-last-index-of", js_str_last_index_of),
    ("js-str-slice", js_str_slice), ("js-str-to-lower", js_str_to_lower),
    ("js-str-to-upper", js_str_to_upper), ("js-str-normalize", js_str_normalize), ("js-str-trim", js_str_trim),
    ("js-str-trim-start", js_str_trim_start), ("js-str-trim-end", js_str_trim_end),
    ("js-str-replace-once", js_str_replace_once), ("js-str-replace-all", js_str_replace_all),
    ("js-str-split", js_str_split),
    ("js-re-parse", js_re_parse), ("js-re-prop-match", js_re_prop_match),
    ("js-re-match-prop-all", super::re::js_re_match_prop_all),
    ("js-re-exec-fast", super::re_fast_api::js_re_exec_fast),
    ("js-re-test-fast", super::re_fast_api::js_re_test_fast),
    ("js-re-replace-fast", super::re_fast_api::js_re_replace_fast),
    ("js-sab-new", super::sab::js_sab_new),
    ("js-sab-load", super::sab::js_sab_load),
    ("js-sab-store", super::sab::js_sab_store),
    ("js-sab-rmw", super::sab::js_sab_rmw),
    ("js-sab-wait", super::sab::js_sab_wait),
    ("js-sab-notify", super::sab::js_sab_notify),
    ("js-sab-wait-async", super::sab::js_sab_wait_async),
    ("js-sab-wait-poll", super::sab::js_sab_wait_poll),
    ("js-sab-bind", super::sab::js_sab_bind),
    ("js-tz-offset-sec", super::tz::js_tz_offset_sec),
    ("js-tz-possible-offsets", super::tz::js_tz_possible_offsets),
    ("js-tz-transition", super::tz::js_tz_transition),
    ("js-weak-table", js_weak_table),
    ("js-gc", js_gc),
];

pub fn open(vm: &mut Vm) {
    for &(name, f) in NATIVES { vm.register_native(name, f); }
}

// ---- uniform boundary helpers ----

#[inline] pub(super) fn str_arg<'a>(vm: &'a Vm, a: Args, i: usize) -> Cow<'a, str> {
    vm.str_bytes(vm.arg(a, i)).map(String::from_utf8_lossy).unwrap_or(Cow::Borrowed(""))
}
#[inline] pub(super) fn farg(vm: &Vm, a: Args, i: usize) -> f64 {
    match Vm::number(vm.arg(a, i)) { Some(N::I(n)) => n as f64, Some(N::F(f)) => f, None => f64::NAN }
}
#[inline] pub(super) fn ret1(vm: &mut Vm, a: Args, v: Value) -> Result<usize, Value> { Ok(vm.ret(a, &[v])) }
#[inline] fn ret_str(vm: &mut Vm, a: Args, b: &[u8]) -> Result<usize, Value> { let v = vm.string(b); ret1(vm, a, v) }
#[inline] fn ret_int(vm: &mut Vm, a: Args, n: i64) -> Result<usize, Value> { let v = vm.int(n); ret1(vm, a, v) }
#[inline] fn to_int_or_zero(f: f64) -> f64 { if f.is_nan() { 0.0 } else { f.trunc() } }

pub(super) fn js_err(vm: &mut Vm, kind: &str, msg: &str) -> Value {
    let prefix = format!("{kind}: ");
    let clean = msg.strip_prefix(&prefix).unwrap_or(msg);
    let (make, wrap) = (vm.get_global("es-make-error"), vm.get_global("es-err-wrap"));
    if make.is(TAG_FUNC) && wrap.is(TAG_FUNC) {
        let (kv, mv) = (vm.string(kind.as_bytes()), vm.string(clean.as_bytes()));
        if let Ok(r1) = vm.call(make, &[kv, mv]) && let Some(&obj) = r1.first()
            && let Ok(r2) = vm.call(wrap, &[obj]) && let Some(&boxed) = r2.first()
        {
            return boxed;
        }
    }
    vm.string(format!("{kind}: {clean}").as_bytes())
}
#[inline] pub(super) fn js_syntax_err(vm: &mut Vm, msg: &str) -> Value { js_err(vm, "SyntaxError", msg) }

// ---- host, OXC parser, tick budget & CPU bitcasts ----

/// Sentinel keys the ordinary-object fast paths compare against, cached per VM beside the
/// interned strings they are held by (each pinned at first use so a collection keeps them).
#[derive(Clone, Copy)]
pub(crate) struct JsFastKeys {
    tag: Value,
    kind_obj: Value,
    kind_arr: Value,
    kind_fn: Value,
    proto: Value,
    descs: Value,
    proxy_revoked: Value,
    ta_name: Value,
    length: Value,
    undef: Value,
    num_str: Value,
}

impl JsFastKeys {
    /// The same keys with every heap value passed through `f` (a VM copy renames pointers).
    pub(crate) fn renamed(&self, f: impl Fn(Value) -> Value) -> Self {
        JsFastKeys {
            tag: f(self.tag),
            kind_obj: f(self.kind_obj),
            kind_arr: f(self.kind_arr),
            kind_fn: f(self.kind_fn),
            proto: f(self.proto),
            descs: f(self.descs),
            proxy_revoked: f(self.proxy_revoked),
            ta_name: f(self.ta_name),
            length: f(self.length),
            undef: f(self.undef),
            num_str: f(self.num_str),
        }
    }
}

fn js_fast_keys(vm: &mut Vm) -> JsFastKeys {
    if let Some(k) = vm.host.js_fast_keys {
        return k;
    }
    let tag = vm.get_global("ES-TAG-KEY");
    let kind_obj = vm.get_global("ES-KIND-OBJ");
    let kind_arr = vm.get_global("ES-KIND-ARR");
    let kind_fn = vm.get_global("ES-KIND-FN");
    let proto = vm.get_global("ES-PROTO-KEY");
    let descs = vm.get_global("ES-DESCS-KEY");
    let proxy_revoked = vm.get_global("ES-PROXY-REVOKED");
    let undef = vm.get_global("ES-UNDEF");
    let num_str = vm.get_global("ES-NUM-STR");
    let ta_name = vm.string(b"[[TypedArrayName]]");
    let length = vm.string(b"length");
    let k = JsFastKeys { tag, kind_obj, kind_arr, kind_fn, proto, descs, proxy_revoked, ta_name, length, undef, num_str };
    for v in [tag, kind_obj, kind_arr, kind_fn, proto, descs, proxy_revoked, ta_name, length, undef, num_str] {
        vm.root_forever(v);
    }
    vm.host.js_fast_keys = Some(k);
    k
}

/// A JS property key for a table lookup: an interned string, or for a non-negative integral
/// number the cached decimal key; nil asks for the general `es-obj-get`/`set` path.
fn js_fast_key(vm: &mut Vm, keys: &JsFastKeys, k: Value) -> Value {
    if k.is(TAG_STR) {
        return k;
    }
    let n = if k.is_int() {
        let n = k.as_int();
        if !(0..65536).contains(&n) { return Value::NIL; }
        n
    } else if k.is_float() {
        let f = k.as_float();
        if !(f.is_finite() && f >= 0.0 && f < 65536.0 && f.fract() == 0.0) { return Value::NIL; }
        f as i64
    } else {
        return Value::NIL;
    };
    let slot = Value::int(n + 1);
    let hit = vm.get(keys.num_str, slot);
    if !hit.is_nil() {
        return hit;
    }
    let mut buf = [0u8; 24];
    let mut i = buf.len();
    let mut x = n;
    loop {
        i -= 1;
        buf[i] = b'0' + (x % 10) as u8;
        x /= 10;
        if x == 0 { break; }
    }
    let s = vm.string(&buf[i..]);
    let _ = vm.set(keys.num_str, slot, s);
    s
}

/// `(js-fast-get o k)`: an ordinary table's own or inherited data property for string key
/// `k`, ES-UNDEF when the chain ends, or nil to ask `es-obj-get` for an exotic case.
fn js_fast_get(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let o = vm.arg(a, 0);
    let raw_k = vm.arg(a, 1);
    if !o.is(TAG_TABLE) {
        return ret1(vm, a, Value::NIL);
    }
    let keys = js_fast_keys(vm);
    let k = js_fast_key(vm, &keys, raw_k);
    if k.is_nil() {
        return ret1(vm, a, Value::NIL);
    }
    let mut cur = o;
    loop {
        if cur.is_nil() {
            return ret1(vm, a, keys.undef);
        }
        if !cur.is(TAG_TABLE) {
            return ret1(vm, a, Value::NIL);
        }
        let tag = vm.get(cur, keys.tag);
        if tag != keys.kind_obj && tag != keys.kind_arr && tag != keys.kind_fn {
            return ret1(vm, a, Value::NIL);
        }
        if !vm.get(cur, keys.proxy_revoked).is_nil() || !vm.get(cur, keys.ta_name).is_nil() {
            return ret1(vm, a, Value::NIL);
        }
        if !vm.get(cur, keys.descs).is_nil() {
            return ret1(vm, a, Value::NIL);
        }
        let v = vm.get(cur, k);
        if !v.is_nil() {
            return ret1(vm, a, v);
        }
        cur = vm.get(cur, keys.proto);
    }
}

/// `(js-fast-set o k v)`: stores an existing own data property of an ordinary table, answering
/// #t; nil leaves the assignment to `es-obj-set-with` (new keys, accessors, arrays' length).
fn js_fast_set(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let o = vm.arg(a, 0);
    let raw_k = vm.arg(a, 1);
    let v = vm.arg(a, 2);
    if !o.is(TAG_TABLE) {
        return ret1(vm, a, Value::NIL);
    }
    let keys = js_fast_keys(vm);
    let k = js_fast_key(vm, &keys, raw_k);
    if k.is_nil() {
        return ret1(vm, a, Value::NIL);
    }
    let tag = vm.get(o, keys.tag);
    if tag != keys.kind_obj && tag != keys.kind_arr && tag != keys.kind_fn {
        return ret1(vm, a, Value::NIL);
    }
    if k == keys.length
        || !vm.get(o, keys.proxy_revoked).is_nil()
        || !vm.get(o, keys.ta_name).is_nil()
        || !vm.get(o, keys.descs).is_nil()
        || vm.get(o, k).is_nil()
    {
        return ret1(vm, a, Value::NIL);
    }
    let _ = vm.set(o, k, v);
    ret1(vm, a, Value::TRUE)
}

fn js_date_now(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_millis() as f64);
    ret1(vm, a, Value::float(ms))
}

fn js_parse(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let src = vm.str_bytes(vm.arg(a, 0)).unwrap_or(b"").to_vec();
    super::source_bytes_with_mode(vm, &src, "<eval>", vm.arg(a, 1) == Value::TRUE)
        .map_err(|msg| js_syntax_err(vm, &msg))
        .and_then(|ast| ret1(vm, a, ast))
}

fn js_weak_table(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let t = vm.weak_table();
    Ok(vm.ret(a, &[t]))
}

fn js_gc(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    vm.collect_now();
    Ok(vm.ret(a, &[Value::NIL]))
}

fn js_tick(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let (ok, check_time) = TICK_REMAINING.with(|c| match c.get() {
        u64::MAX => (true, false),
        0 => (false, false),
        r => { c.set(r - 1); (true, ((r - 1) & 0x3FF) == 0) }
    });
    if !ok { return Err(vm.string(b"RangeError: execution tick budget exceeded")); }
    if check_time && DEADLINE.with(|d| d.get().is_some_and(|dl| Instant::now() >= dl)) {
        return Err(vm.string(b"RangeError: execution timeout"));
    }
    ret1(vm, a, Value::NIL)
}

fn js_f64_bits(vm: &mut Vm, a: Args) -> Result<usize, Value> { ret_int(vm, a, farg(vm, a, 0).to_bits() as i64) }
fn js_bits_f64(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let bits = match Vm::number(vm.arg(a, 0)) { Some(N::I(n)) => n as u64, Some(N::F(f)) => f as i64 as u64, None => 0 };
    ret1(vm, a, Value::float(f64::from_bits(bits)))
}
fn js_f32_bits(vm: &mut Vm, a: Args) -> Result<usize, Value> { ret_int(vm, a, (farg(vm, a, 0) as f32).to_bits() as i64) }
fn js_bits_f32(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let bits = match Vm::number(vm.arg(a, 0)) { Some(N::I(n)) => n as u32, Some(N::F(f)) => f as i64 as u32, None => 0 };
    ret1(vm, a, Value::float(f32::from_bits(bits) as f64))
}
fn js_parse_f64(vm: &mut Vm, a: Args) -> Result<usize, Value> { ret1(vm, a, Value::float(str_arg(vm, a, 0).parse::<f64>().unwrap_or(f64::NAN))) }

// ---- exact decimal number formatting & libm ----

fn normalize_exp(raw: String) -> String {
    if let Some((m, e)) = raw.split_once('e') && let Ok(exp) = e.parse::<i32>() {
        return if exp >= 0 { format!("{m}e+{exp}") } else { format!("{m}e{exp}") };
    }
    raw
}

pub(super) fn format_js_num(f: f64) -> String {
    if f.is_nan() { "NaN".into() }
    else if f.is_infinite() { if f.is_sign_positive() { "Infinity" } else { "-Infinity" }.into() }
    else if f == 0.0 { "0".into() }
    else { dragonbox_ecma::Buffer::new().format(f).into() }
}

fn format_exp_str(x: f64, frac: Option<usize>) -> String {
    let x = if x == 0.0 { 0.0 } else { x };
    let Some(d) = frac else { return normalize_exp(format!("{x:e}")); };
    let sign = if x.is_sign_negative() { "-" } else { "" };
    if x == 0.0 {
        return if d == 0 { format!("{sign}0e+0") } else { format!("{sign}0.{}e+0", "0".repeat(d)) };
    }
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
                if !carry { break; }
                if *b == b'9' { *b = b'0'; } else { *b += 1; carry = false; }
            }
            if carry { digits.fill(b'0'); digits[0] = b'1'; exp += 1; }
        }
    } else if digits.len() < keep {
        digits.resize(keep, b'0');
    }
    let exp_fmt = if exp >= 0 { format!("e+{exp}") } else { format!("e{exp}") };
    if d == 0 { format!("{sign}{}{exp_fmt}", digits[0] as char) }
    else { format!("{sign}{}.{}{exp_fmt}", digits[0] as char, std::str::from_utf8(&digits[1..]).unwrap_or("")) }
}

fn js_num_to_str(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = match Vm::number(vm.arg(a, 0)) {
        Some(N::I(n)) if n.unsigned_abs() < (1u64 << 53) => n.to_string(),
        Some(N::I(n)) => format_js_num(n as f64),
        Some(N::F(f)) => format_js_num(f),
        None => "NaN".into(),
    };
    ret_str(vm, a, s.as_bytes())
}

fn js_f64_fixed(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let (n, d) = (farg(vm, a, 0), to_int_or_zero(farg(vm, a, 1)) as usize);
    let x = if n == 0.0 { 0.0 } else { n };
    let s = if x.is_nan() || x.is_infinite() || x.abs() >= 1e21 { format_js_num(x) } else { format!("{x:.d$}") };
    ret_str(vm, a, s.as_bytes())
}

fn js_f64_exp(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let n = farg(vm, a, 0);
    if n.is_nan() || n.is_infinite() { return ret_str(vm, a, format_js_num(n).as_bytes()); }
    let frac = (a.n >= 2 && vm.arg(a, 1) != Value::NIL)
        .then(|| to_int_or_zero(farg(vm, a, 1)))
        .filter(|&d| d >= 0.0)
        .map(|d| d as usize);
    ret_str(vm, a, format_exp_str(n, frac).as_bytes())
}

fn js_f64_prec(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let n = farg(vm, a, 0);
    if a.n < 2 || vm.arg(a, 1) == Value::NIL || n.is_nan() || n.is_infinite() {
        return ret_str(vm, a, format_js_num(n).as_bytes());
    }
    let (prec, x) = (to_int_or_zero(farg(vm, a, 1)) as i32, if n == 0.0 { 0.0 } else { n });
    let s = if x == 0.0 {
        if prec == 1 { "0".into() } else { format!("0.{}", "0".repeat((prec - 1) as usize)) }
    } else {
        let e = x.abs().log10().floor() as i32;
        if e < -6 || e >= prec { format_exp_str(x, Some((prec - 1) as usize)) }
        else if e == prec - 1 { format!("{x:.0}") }
        else { format!("{x:.*}", (prec - 1 - e).max(0) as usize) }
    };
    ret_str(vm, a, s.as_bytes())
}

unary_f64!(js_math_expm1, |x| x.exp_m1());
unary_f64!(js_math_log1p, |x| x.ln_1p());
unary_f64!(js_math_cbrt, |x| x.cbrt());

// ---- contiguous UTF-8/UTF-16 bulk string primitives ----

fn js_str_case_map(vm: &mut Vm, a: Args, upper: bool) -> Result<usize, Value> {
    let raw = raw_bytes(vm, a, 0).to_vec();
    let units = super::wtf8::decode_utf16(&raw);
    let mut out = Vec::with_capacity(raw.len());
    let mut seg = String::new();
    let flush = |seg: &mut String, out: &mut Vec<u8>| {
        if seg.is_empty() { return; }
        let mapped = if upper { seg.to_uppercase() } else { seg.to_lowercase() };
        out.extend_from_slice(mapped.as_bytes());
        seg.clear();
    };
    let mut i = 0;
    while i < units.len() {
        let u = units[i];
        if (0xD800..=0xDBFF).contains(&u) && i + 1 < units.len() && (0xDC00..=0xDFFF).contains(&units[i + 1]) {
            let cp = 0x10000 + (((u - 0xD800) as u32) << 10) + ((units[i + 1] - 0xDC00) as u32);
            if let Some(c) = char::from_u32(cp) { seg.push(c); }
            i += 2;
        } else if (0xD800..=0xDFFF).contains(&u) {
            flush(&mut seg, &mut out);
            super::wtf8::push_code_unit(&mut out, u);
            i += 1;
        } else {
            if let Some(c) = char::from_u32(u as u32) { seg.push(c); }
            i += 1;
        }
    }
    flush(&mut seg, &mut out);
    ret_str(vm, a, &out)
}
fn js_str_to_lower(vm: &mut Vm, a: Args) -> Result<usize, Value> { js_str_case_map(vm, a, false) }
fn js_str_to_upper(vm: &mut Vm, a: Args) -> Result<usize, Value> { js_str_case_map(vm, a, true) }
str_slice_op!(js_str_trim, |s| s.trim_matches(is_es_ws));
str_slice_op!(js_str_trim_start, |s| s.trim_start_matches(is_es_ws));
str_slice_op!(js_str_trim_end, |s| s.trim_end_matches(is_es_ws));

fn raw_bytes<'a>(vm: &'a Vm, a: Args, i: usize) -> &'a [u8] { vm.str_bytes(vm.arg(a, i)).unwrap_or(b"") }
fn js_str_len(vm: &mut Vm, a: Args) -> Result<usize, Value> { ret_int(vm, a, super::wtf8::count_utf16(raw_bytes(vm, a, 0)) as i64) }

/// JS string equality compares UTF-16 code units, not WTF-8 bytes: adjacent surrogate
/// halves and a merged scalar are the same string.
fn js_str_equal_bytes(a: &[u8], b: &[u8]) -> bool {
    if a == b { return true; }
    if a.is_ascii() || b.is_ascii() { return false; }
    super::wtf8::decode_utf16(a) == super::wtf8::decode_utf16(b)
}

fn js_str_eq(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let (x, y) = (raw_bytes(vm, a, 0), raw_bytes(vm, a, 1));
    ret1(vm, a, if js_str_equal_bytes(x, y) { Value::TRUE } else { Value::FALSE })
}

fn js_str_cmp(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let (x, y) = (raw_bytes(vm, a, 0), raw_bytes(vm, a, 1));
    let ord = if x.is_ascii() && y.is_ascii() { x.cmp(y) }
              else { super::wtf8::decode_utf16(x).cmp(&super::wtf8::decode_utf16(y)) };
    ret_int(vm, a, match ord { std::cmp::Ordering::Less => -1, std::cmp::Ordering::Equal => 0, std::cmp::Ordering::Greater => 1 })
}

fn js_str_char_code_at(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let raw = raw_bytes(vm, a, 0);
    let idx = to_int_or_zero(farg(vm, a, 1));
    if raw.is_ascii() {
        return if idx < 0.0 || idx >= raw.len() as f64 { ret1(vm, a, Value::float(f64::NAN)) }
               else { ret_int(vm, a, raw[idx as usize] as i64) };
    }
    let units = super::wtf8::decode_utf16(raw);
    if idx < 0.0 || idx >= units.len() as f64 { return ret1(vm, a, Value::float(f64::NAN)); }
    ret_int(vm, a, units[idx as usize] as i64)
}

fn js_str_from_char_code(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let mut out = Vec::with_capacity(a.n);
    for i in 0..a.n {
        let n = farg(vm, a, i);
        let u = if n.is_finite() { n.trunc().rem_euclid(65536.0) as u16 } else { 0 };
        super::wtf8::push_code_unit(&mut out, u);
    }
    ret_str(vm, a, &out)
}

fn js_str_from_arr(vm: &mut Vm, a: Args, cp: bool) -> Result<usize, Value> {
    let arr = vm.arg(a, 0);
    let len_k = vm.heap.str_value(b"length");
    let n = match Vm::number(vm.raw_get(arr, len_k)) {
        Some(N::I(i)) => i.max(0) as usize,
        Some(N::F(f)) => f.max(0.0) as usize,
        None => 0,
    };
    let mut out = Vec::with_capacity(n);
    for i in 0..n {
        let mut num_buf = [0u8; 20];
        let mut pos = 20;
        let mut x = i;
        if x == 0 {
            pos -= 1;
            num_buf[pos] = b'0';
        } else {
            while x > 0 {
                pos -= 1;
                num_buf[pos] = b'0' + (x % 10) as u8;
                x /= 10;
            }
        }
        let k = vm.heap.str_value(&num_buf[pos..]);
        let v = vm.raw_get(arr, k);
        let f = match Vm::number(v) { Some(N::I(k)) => k as f64, Some(N::F(x)) => x, None => f64::NAN };
        if cp {
            if !f.is_finite() || f.fract() != 0.0 || !(0.0..=0x10FFFF as f64).contains(&f) {
                return Err(js_err(vm, "RangeError", "Invalid code point"));
            }
            super::wtf8::push_code_point(&mut out, f as u32);
        } else {
            let u = if f.is_finite() { f.trunc().rem_euclid(65536.0) as u16 } else { 0 };
            super::wtf8::push_code_unit(&mut out, u);
        }
    }
    ret_str(vm, a, &out)
}

fn js_str_from_char_code_arr(vm: &mut Vm, a: Args) -> Result<usize, Value> { js_str_from_arr(vm, a, false) }
fn js_str_from_code_point_arr(vm: &mut Vm, a: Args) -> Result<usize, Value> { js_str_from_arr(vm, a, true) }

fn js_str_from_code_point(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let mut out = Vec::with_capacity(a.n);
    for i in 0..a.n {
        let n = farg(vm, a, i);
        if !n.is_finite() || n.fract() != 0.0 || !(0.0..=0x10FFFF as f64).contains(&n) {
            return Err(js_err(vm, "RangeError", "Invalid code point"));
        }
        super::wtf8::push_code_point(&mut out, n as u32);
    }
    ret_str(vm, a, &out)
}

fn clamp_u16_idx(f: f64, len: usize) -> usize {
    let t = to_int_or_zero(f);
    if t < 0.0 { (len as f64 + t).max(0.0) as usize } else { t.min(len as f64) as usize }
}

fn js_str_index_of(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = raw_bytes(vm, a, 0);
    let needle = raw_bytes(vm, a, 1);
    let hit = if s.is_ascii() && needle.is_ascii() {
        let pos = to_int_or_zero(farg(vm, a, 2)).max(0.0).min(s.len() as f64) as usize;
        if needle.is_empty() { Some(pos) }
        else { s[pos..].windows(needle.len()).position(|w| w == needle).map(|i| pos + i) }
    } else {
        let (u, n) = (super::wtf8::decode_utf16(s), super::wtf8::decode_utf16(needle));
        let pos = to_int_or_zero(farg(vm, a, 2)).max(0.0).min(u.len() as f64) as usize;
        if n.is_empty() { Some(pos) }
        else { (n.len() <= u.len()).then(|| (pos..=u.len() - n.len()).find(|&i| u[i..i + n.len()] == n[..])).flatten() }
    };
    ret_int(vm, a, hit.map_or(-1, |i| i as i64))
}

fn js_str_last_index_of(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let s = raw_bytes(vm, a, 0);
    let needle = raw_bytes(vm, a, 1);
    let hit = if s.is_ascii() && needle.is_ascii() {
        if needle.len() > s.len() { None }
        else {
            let pos = if a.n < 3 { s.len() } else {
                let p = farg(vm, a, 2);
                if p.is_nan() { s.len() } else { p.trunc().max(0.0).min(s.len() as f64) as usize }
            };
            let end = (pos + needle.len()).min(s.len());
            if needle.is_empty() { Some(end) }
            else { s[..end].windows(needle.len()).rposition(|w| w == needle) }
        }
    } else {
        let (u, n) = (super::wtf8::decode_utf16(s), super::wtf8::decode_utf16(needle));
        if n.len() > u.len() { None }
        else {
            let pos = if a.n < 3 { u.len() } else {
                let p = farg(vm, a, 2);
                if p.is_nan() { u.len() } else { p.trunc().max(0.0).min(u.len() as f64) as usize }
            };
            (0..=pos.min(u.len() - n.len())).rev().find(|&i| u[i..i + n.len()] == n[..])
        }
    };
    ret_int(vm, a, hit.map_or(-1, |i| i as i64))
}

fn js_str_slice(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let out: Vec<u8> = {
        let raw = raw_bytes(vm, a, 0);
        if raw.is_ascii() {
            let start = clamp_u16_idx(farg(vm, a, 1), raw.len());
            let end = if a.n < 3 { raw.len() } else { clamp_u16_idx(farg(vm, a, 2), raw.len()) };
            if start >= end { Vec::new() } else { raw[start..end].to_vec() }
        } else {
            let u = super::wtf8::decode_utf16(raw);
            let start = clamp_u16_idx(farg(vm, a, 1), u.len());
            let end = if a.n < 3 { u.len() } else { clamp_u16_idx(farg(vm, a, 2), u.len()) };
            if start >= end { Vec::new() } else { super::wtf8::encode_utf16(&u[start..end]) }
        }
    };
    ret_str(vm, a, &out)
}

fn replace_bytes(hay: &[u8], needle: &[u8], rep: &[u8], all: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(hay.len());
    if needle.is_empty() {
        let units = super::wtf8::decode_utf16(hay);
        for (i, &u) in units.iter().enumerate() {
            if all || i == 0 { out.extend_from_slice(rep); }
            super::wtf8::push_code_unit(&mut out, u);
        }
        if all { out.extend_from_slice(rep); }
        return out;
    }
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if &hay[i..i + needle.len()] == needle {
            out.extend_from_slice(rep);
            i += needle.len();
            if !all { break; }
        } else {
            out.push(hay[i]);
            i += 1;
        }
    }
    out.extend_from_slice(&hay[i..]);
    out
}

fn js_str_replace_once(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let out = replace_bytes(raw_bytes(vm, a, 0), raw_bytes(vm, a, 1), raw_bytes(vm, a, 2), false);
    ret_str(vm, a, &out)
}

fn js_str_replace_all(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let out = replace_bytes(raw_bytes(vm, a, 0), raw_bytes(vm, a, 1), raw_bytes(vm, a, 2), true);
    ret_str(vm, a, &out)
}

fn js_str_normalize(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    use unicode_normalization::UnicodeNormalization;
    let out = match (str_arg(vm, a, 0), str_arg(vm, a, 1)) {
        (s, f) if f == "NFD" => s.nfd().collect::<String>(),
        (s, f) if f == "NFKC" => s.nfkc().collect::<String>(),
        (s, f) if f == "NFKD" => s.nfkd().collect::<String>(),
        (s, _) => s.nfc().collect::<String>(),
    };
    ret_str(vm, a, out.as_bytes())
}

fn js_str_split(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let raw = raw_bytes(vm, a, 0).to_vec();
    let sep = raw_bytes(vm, a, 1).to_vec();
    let t = vm.table();
    let mut i = 1i64;
    if sep.is_empty() {
        for u in super::wtf8::decode_utf16(&raw) {
            let sv = vm.string(&super::wtf8::encode_utf16(&[u]));
            vm.set(t, Value::int(i), sv).ok();
            i += 1;
        }
    } else {
        let mut start = 0;
        let mut pos = 0;
        while pos + sep.len() <= raw.len() {
            if &raw[pos..pos + sep.len()] == sep.as_slice() {
                let sv = vm.string(&raw[start..pos]);
                vm.set(t, Value::int(i), sv).ok();
                i += 1;
                pos += sep.len();
                start = pos;
            } else {
                pos += 1;
            }
        }
        let sv = vm.string(&raw[start..]);
        vm.set(t, Value::int(i), sv).ok();
    }
    ret1(vm, a, t)
}
