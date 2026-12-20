//! VM bindings for the compiled regex fast kernel (`src/js/re_fast.rs`):
//! `(js-re-exec-fast pat flags subj start)` and single-pass O(N) `(js-re-replace-fast pat flags subj rep)`.

use crate::heap::table::Grow;
use crate::value::{TAG_TABLE, Value};
use crate::vm::{Args, Vm};

use super::re_fast::{Prog, find_exec, find_test, with_prog};
use super::rt::{farg, ret1, str_arg};

fn decode_symbols(bytes: &[u8], unicode: bool) -> Vec<u32> {
    if bytes.is_ascii() {
        return bytes.iter().map(|&b| b as u32).collect();
    }
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        let b0 = bytes[i];
        if b0 < 0x80 {
            out.push(b0 as u32);
            i += 1;
        } else if b0 & 0xE0 == 0xC0 && i + 1 < bytes.len() && bytes[i + 1] & 0xC0 == 0x80 {
            out.push((((b0 & 0x1F) as u32) << 6) | ((bytes[i + 1] & 0x3F) as u32));
            i += 2;
        } else if b0 & 0xF0 == 0xE0 && i + 2 < bytes.len()
            && bytes[i + 1] & 0xC0 == 0x80 && bytes[i + 2] & 0xC0 == 0x80
        {
            out.push((((b0 & 0x0F) as u32) << 12)
                | (((bytes[i + 1] & 0x3F) as u32) << 6)
                | ((bytes[i + 2] & 0x3F) as u32));
            i += 3;
        } else if b0 & 0xF8 == 0xF0 && i + 3 < bytes.len()
            && bytes[i + 1] & 0xC0 == 0x80 && bytes[i + 2] & 0xC0 == 0x80
            && bytes[i + 3] & 0xC0 == 0x80
        {
            let cp = (((b0 & 0x07) as u32) << 18)
                | (((bytes[i + 1] & 0x3F) as u32) << 12)
                | (((bytes[i + 2] & 0x3F) as u32) << 6)
                | ((bytes[i + 3] & 0x3F) as u32);
            if unicode {
                out.push(cp);
            } else if let Some(sub) = cp.checked_sub(0x10000) {
                out.push(0xD800 + (sub >> 10));
                out.push(0xDC00 + (sub & 0x3FF));
            } else {
                out.push(cp);
            }
            i += 4;
        } else {
            out.push(0xFFFD);
            i += 1;
        }
    }
    out
}

fn encode_symbols(syms: &[u32], unicode: bool) -> Vec<u8> {
    let mut out = Vec::with_capacity(syms.len());
    for &c in syms {
        if unicode {
            super::wtf8::push_code_point(&mut out, c);
        } else {
            super::wtf8::push_code_unit(&mut out, c as u16);
        }
    }
    out
}

fn u16_to_sym(syms: &[u32], u16_off: usize, unicode: bool) -> Option<usize> {
    if !unicode {
        return (u16_off <= syms.len()).then_some(u16_off);
    }
    let mut acc = 0usize;
    for (i, &c) in syms.iter().enumerate() {
        let w = if c > 0xFFFF { 2 } else { 1 };
        if u16_off < acc + w { return Some(i); }
        acc += w;
    }
    (u16_off == acc).then_some(syms.len())
}

fn sym_to_u16(syms: &[u32], sym_off: usize, unicode: bool) -> usize {
    if !unicode {
        return sym_off;
    }
    syms[..sym_off.min(syms.len())].iter().map(|&c| if c > 0xFFFF { 2 } else { 1 }).sum()
}

fn pattern_str(vm: &Vm, a: Args) -> Option<String> {
    let b = vm.str_bytes(vm.arg(a, 0))?;
    std::str::from_utf8(b).ok().map(|s| s.to_owned())
}

/// `(js-re-test-fast pat flags subj start)`:
/// zero-alloc boolean test; returns `nil` if pattern needs `qc/es-re.qc` fallback.
pub(super) fn js_re_test_fast(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let Some(pat) = pattern_str(vm, a) else { return ret1(vm, a, Value::NIL); };
    let flags = str_arg(vm, a, 1);
    let unicode = flags.contains('u') || flags.contains('v');
    let subj = vm.str_bytes(vm.arg(a, 2)).unwrap_or(b"").to_vec();
    let start_u16 = farg(vm, a, 3).max(0.0) as usize;
    let syms = decode_symbols(&subj, unicode);
    let Some(byte_start) = u16_to_sym(&syms, start_u16, unicode) else {
        return ret1(vm, a, Value::FALSE);
    };
    let v = match with_prog(&pat, &flags, |p| find_test(p, &syms, byte_start)) {
        None => Value::NIL,
        Some(true) => Value::TRUE,
        Some(false) => Value::FALSE,
    };
    ret1(vm, a, v)
}

/// `(js-re-exec-fast pat flags subj start)`:
/// returns `nil` if pattern needs `qc/es-re.qc` fallback, `false` on no match,
/// or a 0-based JS array `[match0, cap1, ...]` with `.index` (UTF-16) and `.length`.
pub(super) fn js_re_exec_fast(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let Some(pat) = pattern_str(vm, a) else { return ret1(vm, a, Value::NIL); };
    let flags = str_arg(vm, a, 1).into_owned();
    let unicode = flags.contains('u') || flags.contains('v');
    let subj_s = vm.str_bytes(vm.arg(a, 2)).unwrap_or(b"").to_vec();
    let start_u16 = farg(vm, a, 3).max(0.0) as usize;
    let syms = decode_symbols(&subj_s, unicode);
    let Some(sym_start) = u16_to_sym(&syms, start_u16, unicode) else {
        return ret1(vm, a, Value::FALSE);
    };
    let matched = with_prog(&pat, &flags, |p| {
        let saves = find_exec(p, &syms, sym_start)?;
        let idx_u16 = sym_to_u16(&syms, saves[0] as usize, p.unicode);
        let caps: Vec<Option<Vec<u8>>> = (0..saves.len() / 2)
            .map(|i| {
                let (cs, ce) = (saves[i * 2], saves[i * 2 + 1]);
                (cs >= 0 && ce >= cs).then(|| encode_symbols(&syms[cs as usize..ce as usize], p.unicode))
            })
            .collect();
        Some((idx_u16, caps))
    });
    let Some(matched) = matched else {
        return ret1(vm, a, Value::NIL);
    };
    let Some((idx_u16, caps)) = matched else {
        return ret1(vm, a, Value::FALSE);
    };
    let n = caps.len();
    let tbl = vm.heap.table(0, n + 2);
    let tv = Value::ptr(TAG_TABLE, tbl);
    for (i, cap) in caps.iter().enumerate() {
        let v = cap.as_deref().map_or(Value::NIL, |b| vm.heap.str_value(b));
        let _ = vm.raw_set(tv, Value::int(i as i64), v, Grow::Follow);
    }
    let (k_idx, k_len) = (vm.heap.str_value(b"index"), vm.heap.str_value(b"length"));
    let _ = vm.raw_set(tv, k_idx, Value::int(idx_u16 as i64), Grow::Create);
    let _ = vm.raw_set(tv, k_len, Value::int(n as i64), Grow::Create);
    ret1(vm, a, tv)
}

fn push_capture(out: &mut Vec<u8>, syms: &[u32], saves: &[isize], idx: usize, unicode: bool) {
    let (cs, ce) = (saves[idx * 2], saves[idx * 2 + 1]);
    if cs >= 0 && ce >= cs {
        out.extend_from_slice(&encode_symbols(&syms[cs as usize..ce as usize], unicode));
    }
}

fn append_replacement(out: &mut Vec<u8>, rep: &[u8], syms: &[u32], saves: &[isize], unicode: bool) {
    let ncaps = saves.len() / 2 - 1;
    let mut i = 0;
    while i < rep.len() {
        if rep[i] != b'$' || i + 1 >= rep.len() {
            out.push(rep[i]);
            i += 1;
            continue;
        }
        let next = rep[i + 1];
        match next {
            b'$' => { out.push(b'$'); i += 2; }
            b'&' => { push_capture(out, syms, saves, 0, unicode); i += 2; }
            b'`' => {
                let ms = saves[0] as usize;
                out.extend_from_slice(&encode_symbols(&syms[..ms], unicode));
                i += 2;
            }
            b'\'' => {
                let me = saves[1] as usize;
                out.extend_from_slice(&encode_symbols(&syms[me..], unicode));
                i += 2;
            }
            b'0'..=b'9' => {
                let d1 = (next - b'0') as usize;
                let (idx, step) = if i + 2 < rep.len() && rep[i + 2].is_ascii_digit() {
                    let two = d1 * 10 + (rep[i + 2] - b'0') as usize;
                    if two >= 1 && two <= ncaps { (two, 3) } else { (d1, 2) }
                } else { (d1, 2) };
                if idx >= 1 && idx <= ncaps { push_capture(out, syms, saves, idx, unicode); i += step; }
                else { out.push(b'$'); i += 1; }
            }
            _ => { out.push(b'$'); i += 1; }
        }
    }
}

fn replace_all(prog: &Prog, syms: &[u32], rep: &[u8], global: bool) -> Option<Vec<u8>> {
    let mut pos = 0usize;
    let mut last = 0usize;
    let mut out: Option<Vec<u8>> = None;
    let has_dollar = rep.contains(&b'$');
    while pos <= syms.len() {
        let Some(saves) = find_exec(prog, syms, pos) else { break };
        let (ms, me) = (saves[0] as usize, saves[1] as usize);
        let buf = out.get_or_insert_with(|| Vec::with_capacity(syms.len()));
        buf.extend_from_slice(&encode_symbols(&syms[last..ms], prog.unicode));
        if has_dollar {
            append_replacement(buf, rep, syms, &saves, prog.unicode);
        } else {
            buf.extend_from_slice(rep);
        }
        last = me;
        if !global { break; }
        pos = if me == ms { me + 1 } else { me };
    }
    out.map(|mut buf| {
        buf.extend_from_slice(&encode_symbols(&syms[last..], prog.unicode));
        buf
    })
}

/// `(js-re-replace-fast pat flags subj rep)`:
/// returns `nil` if pattern needs `qc/es-re.qc` fallback, original `subj` on no match,
/// or the replaced string built in a single linear pass.
pub(super) fn js_re_replace_fast(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    let Some(pat) = pattern_str(vm, a) else { return ret1(vm, a, Value::NIL); };
    let flags = str_arg(vm, a, 1).into_owned();
    let unicode = flags.contains('u') || flags.contains('v');
    let global = flags.contains('g');
    let subj_b = vm.str_bytes(vm.arg(a, 2)).unwrap_or(b"").to_vec();
    let rep_b = vm.str_bytes(vm.arg(a, 3)).unwrap_or(b"").to_vec();
    let syms = decode_symbols(&subj_b, unicode);
    let Some(res) = with_prog(&pat, &flags, |p| replace_all(p, &syms, &rep_b, global)) else {
        return ret1(vm, a, Value::NIL);
    };
    let v = match res {
        None => vm.arg(a, 2),
        Some(out) => vm.heap.str_value(&out),
    };
    ret1(vm, a, v)
}
