//! VM bindings for the compiled regex fast kernel (`src/js/re_fast.rs`):
//! `(js-re-exec-fast pat flags subj start)` and single-pass O(N) `(js-re-replace-fast pat flags subj rep)`.

use crate::heap::table::Grow;
use crate::value::{TAG_TABLE, Value};
use crate::vm::{Args, Vm};

use super::re_fast::{Prog, byte_to_utf16, find_exec, find_test, utf16_to_byte, with_prog};
use super::rt::{farg, ret1, str_arg};

/// `(js-re-test-fast pat flags subj start)`:
/// zero-alloc boolean test; returns `nil` if pattern needs `qc/es-re.qc` fallback.
pub(super) fn js_re_test_fast(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    if std::str::from_utf8(vm.str_bytes(vm.arg(a, 0)).unwrap_or(b"")).is_err()
        || std::str::from_utf8(vm.str_bytes(vm.arg(a, 2)).unwrap_or(b"")).is_err()
    {
        return ret1(vm, a, Value::NIL);
    }
    let pat = str_arg(vm, a, 0);
    let flags = str_arg(vm, a, 1);
    let subj = str_arg(vm, a, 2);
    let start_u16 = farg(vm, a, 3).max(0.0) as usize;
    let Some(byte_start) = utf16_to_byte(&subj, start_u16) else {
        return ret1(vm, a, Value::FALSE);
    };
    let v = match with_prog(&pat, &flags, |p| find_test(p, subj.as_bytes(), byte_start)) {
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
    if std::str::from_utf8(vm.str_bytes(vm.arg(a, 0)).unwrap_or(b"")).is_err()
        || std::str::from_utf8(vm.str_bytes(vm.arg(a, 2)).unwrap_or(b"")).is_err()
    {
        return ret1(vm, a, Value::NIL);
    }
    let pat = str_arg(vm, a, 0);
    let flags = str_arg(vm, a, 1);
    let subj_s = str_arg(vm, a, 2);
    let start_u16 = farg(vm, a, 3).max(0.0) as usize;
    let Some(byte_start) = utf16_to_byte(&subj_s, start_u16) else {
        return ret1(vm, a, Value::FALSE);
    };
    let matched = with_prog(&pat, &flags, |p| {
        let saves = find_exec(p, subj_s.as_bytes(), byte_start)?;
        let idx_u16 = byte_to_utf16(&subj_s, saves[0] as usize);
        let caps: Vec<Option<Vec<u8>>> = (0..saves.len() / 2)
            .map(|i| {
                let (cs, ce) = (saves[i * 2], saves[i * 2 + 1]);
                (cs >= 0 && ce >= cs).then(|| subj_s.as_bytes()[cs as usize..ce as usize].to_vec())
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

fn push_capture(out: &mut Vec<u8>, s: &[u8], saves: &[isize], idx: usize) {
    let (cs, ce) = (saves[idx * 2], saves[idx * 2 + 1]);
    if cs >= 0 && ce >= cs {
        out.extend_from_slice(&s[cs as usize..ce as usize]);
    }
}

fn append_replacement(out: &mut Vec<u8>, rep: &[u8], s: &[u8], saves: &[isize]) {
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
            b'&' => { push_capture(out, s, saves, 0); i += 2; }
            b'`' => { out.extend_from_slice(&s[..saves[0] as usize]); i += 2; }
            b'\'' => { out.extend_from_slice(&s[saves[1] as usize..]); i += 2; }
            b'0'..=b'9' => {
                let d1 = (next - b'0') as usize;
                let (idx, step) = if i + 2 < rep.len() && rep[i + 2].is_ascii_digit() {
                    let two = d1 * 10 + (rep[i + 2] - b'0') as usize;
                    if two >= 1 && two <= ncaps { (two, 3) } else { (d1, 2) }
                } else { (d1, 2) };
                if idx >= 1 && idx <= ncaps { push_capture(out, s, saves, idx); i += step; }
                else { out.push(b'$'); i += 1; }
            }
            _ => { out.push(b'$'); i += 1; }
        }
    }
}

fn replace_all(prog: &Prog, s: &str, rep: &[u8], global: bool) -> Option<Vec<u8>> {
    let bytes = s.as_bytes();
    let mut pos = 0usize;
    let mut last = 0usize;
    let mut out: Option<Vec<u8>> = None;
    let has_dollar = rep.contains(&b'$');
    while pos <= bytes.len() {
        let Some(saves) = find_exec(prog, bytes, pos) else { break };
        let (ms, me) = (saves[0] as usize, saves[1] as usize);
        let buf = out.get_or_insert_with(|| Vec::with_capacity(bytes.len()));
        buf.extend_from_slice(&bytes[last..ms]);
        if has_dollar { append_replacement(buf, rep, bytes, &saves); } else { buf.extend_from_slice(rep); }
        last = me;
        if !global { break; }
        pos = if me == ms {
            s.get(pos..).and_then(|t| t.chars().next()).map_or(pos + 1, |c| pos + c.len_utf8())
        } else { me };
    }
    out.map(|mut buf| { buf.extend_from_slice(&bytes[last..]); buf })
}

/// `(js-re-replace-fast pat flags subj rep)`:
/// returns `nil` if pattern needs `qc/es-re.qc` fallback, original `subj` on no match,
/// or the replaced string built in a single linear pass.
pub(super) fn js_re_replace_fast(vm: &mut Vm, a: Args) -> Result<usize, Value> {
    if std::str::from_utf8(vm.str_bytes(vm.arg(a, 0)).unwrap_or(b"")).is_err()
        || std::str::from_utf8(vm.str_bytes(vm.arg(a, 2)).unwrap_or(b"")).is_err()
    {
        return ret1(vm, a, Value::NIL);
    }
    let pat = str_arg(vm, a, 0);
    let flags = str_arg(vm, a, 1);
    let global = flags.contains('g');
    let subj = str_arg(vm, a, 2);
    let rep = str_arg(vm, a, 3);
    let Some(res) = with_prog(&pat, &flags, |p| replace_all(p, &subj, rep.as_bytes(), global)) else {
        return ret1(vm, a, Value::NIL);
    };
    let v = match res {
        None => vm.arg(a, 2),
        Some(out) => vm.heap.str_value(&out),
    };
    ret1(vm, a, v)
}
