//! `find`, `match`, `gmatch` and `gsub`: the library side of the pattern matcher. The matcher
//! itself is `pattern`; here its positions become Lua values.
//!
//! `gmatch` returns a table with a `__call` metamethod instead of a function, since natives have
//! no upvalues: the table holds the iteration state (subject, pattern, position, last match) at
//! keys 1 to 4. Calling it steps the iteration.

use super::args::{LibResult, check_bytes, int_opt};
use super::pattern::{self, Capture, Match};
use super::string::{bytes_of, check_string, start_pos};
use super::{arg_error, lib_error, set_field_fn};
use crate::value::{TAG_FUNC, TAG_STR, TAG_TABLE, Value};
use crate::vm::{Args, N, Vm, type_name};

/// The characters that make a pattern more than plain text for `find`.
const SPECIALS: &[u8] = b"^$*+?.([%-";
/// The escape that starts a `gsub` template item.
const ESCAPE: u8 = b'%';
/// The keys of a `gmatch` iterator's state.
const STATE_SUBJECT: i64 = 1;
const STATE_PATTERN: i64 = 2;
const STATE_POS: i64 = 3;
const STATE_LAST: i64 = 4;
/// `gmatch` keeps no match end before the first one.
const NO_MATCH: i64 = -1;

/// A value a match yields: an integer (a position capture) or text.
pub enum Piece {
    Int(i64),
    Text(Vec<u8>),
}

/// The pieces of a match: its captures, or the whole match when there are none and
/// `whole_if_none`.
pub fn pieces(src: &[u8], m: &Match, whole_if_none: bool) -> Vec<Piece> {
    let caps = m.captures();
    if caps.is_empty() {
        return if whole_if_none { vec![Piece::Text(src[m.start..m.end].to_vec())] } else { Vec::new() };
    }
    caps.iter()
        .map(|c| match *c {
            Capture::Span { start, end } => Piece::Text(src[start..end].to_vec()),
            Capture::Position(p) => Piece::Int(p as i64 + 1),
        })
        .collect()
}

/// The Lua values of pieces.
pub fn values(vm: &mut Vm, pieces: &[Piece]) -> Vec<Value> {
    pieces
        .iter()
        .map(|p| match p {
            Piece::Int(i) => vm.int(*i),
            Piece::Text(t) => vm.string(t),
        })
        .collect()
}

/// The matcher's error, as a Lua error.
fn pattern_error<T>(vm: &mut Vm, r: Result<T, String>) -> LibResult<T> {
    r.map_err(|m| lib_error(vm, &m))
}

fn no_specials(pat: &[u8]) -> bool {
    !pat.iter().any(|c| SPECIALS.contains(c))
}

/// The first occurrence of `pat` in `src` at or after `init`, as a literal search.
fn plain_find(src: &[u8], pat: &[u8], init: usize) -> Option<usize> {
    if pat.is_empty() {
        return Some(init);
    }
    src[init..].windows(pat.len()).position(|w| w == pat).map(|p| p + init)
}

pub fn find(vm: &mut Vm, a: Args) -> LibResult<usize> {
    search(vm, a, "find", true)
}

pub fn matched(vm: &mut Vm, a: Args) -> LibResult<usize> {
    search(vm, a, "match", false)
}

/// `find` (`is_find`) and `match`: the first match from `init`, with its positions and captures.
fn search(vm: &mut Vm, a: Args, fname: &str, is_find: bool) -> LibResult<usize> {
    let s = check_string(vm, a, 0, fname)?;
    let p = check_string(vm, a, 1, fname)?;
    let len = bytes_of(vm, s).len();
    let init = start_pos(int_opt(vm, a, 2, fname, 1)?, len) - 1;
    if init as usize > len {
        return Ok(vm.ret(a, &[Value::NIL]));
    }
    let plain = is_find && vm.arg(a, 3).truthy();
    let found = {
        let src = bytes_of(vm, s);
        let pat = bytes_of(vm, p);
        if is_find && (plain || no_specials(pat)) {
            Ok(plain_find(src, pat, init as usize).map(|at| (at, at + pat.len(), Vec::new())))
        } else {
            pattern::find(src, pat, init as usize).map(|hit| hit.map(|m| (m.start, m.end, pieces(src, &m, !is_find))))
        }
    };
    let Some((start, end, caps)) = pattern_error(vm, found)? else {
        return Ok(vm.ret(a, &[Value::NIL]));
    };
    let mut out = Vec::new();
    if is_find {
        out.push(vm.int(start as i64 + 1));
        out.push(vm.int(end as i64));
    }
    out.extend(values(vm, &caps));
    Ok(vm.ret(a, &out))
}

pub fn gmatch(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let s = check_string(vm, a, 0, "string.gmatch")?;
    let p = check_string(vm, a, 1, "string.gmatch")?;
    let len = bytes_of(vm, s).len();
    let init = start_pos(int_opt(vm, a, 2, "string.gmatch", 1)?, len) - 1;
    let pos = if init as usize > len { len + 1 } else { init as usize };
    let state = vm.table();
    let meta = vm.table();
    set_field_fn(vm, meta, "__call", gmatch_step);
    for (key, v) in [(STATE_SUBJECT, s), (STATE_PATTERN, p)] {
        set_state(vm, state, key, v)?;
    }
    set_state_int(vm, state, STATE_POS, pos as i64)?;
    set_state_int(vm, state, STATE_LAST, NO_MATCH)?;
    vm.set_metatable(state, meta);
    Ok(vm.ret(a, &[state]))
}

fn set_state(vm: &mut Vm, state: Value, key: i64, v: Value) -> LibResult<()> {
    let k = vm.int(key);
    vm.set(state, k, v)
}

fn set_state_int(vm: &mut Vm, state: Value, key: i64, v: i64) -> LibResult<()> {
    let val = vm.int(v);
    set_state(vm, state, key, val)
}

fn state_int(vm: &mut Vm, state: Value, key: i64) -> i64 {
    let k = vm.int(key);
    match Vm::number(vm.get(state, k)) {
        Some(N::I(i)) => i,
        _ => 0,
    }
}

fn state_value(vm: &mut Vm, state: Value, key: i64) -> Value {
    let k = vm.int(key);
    vm.get(state, k)
}

/// One step of a `gmatch` iterator, called with the iterator table as its first argument.
fn gmatch_step(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let state = vm.arg(a, 0);
    let subject = state_value(vm, state, STATE_SUBJECT);
    let pattern = state_value(vm, state, STATE_PATTERN);
    let mut pos = state_int(vm, state, STATE_POS) as usize;
    let last = state_int(vm, state, STATE_LAST);
    let found = {
        let src = bytes_of(vm, subject);
        let pat = bytes_of(vm, pattern);
        let mut hit = Ok(None);
        while pos <= src.len() {
            match pattern::match_here(src, pat, pos) {
                Ok(Some(m)) if m.end as i64 != last => {
                    hit = Ok(Some((m.end, pieces(src, &m, true))));
                    break;
                }
                Ok(_) => pos += 1,
                Err(e) => {
                    hit = Err(e);
                    break;
                }
            }
        }
        hit
    };
    let Some((end, caps)) = pattern_error(vm, found)? else {
        return Ok(vm.ret(a, &[]));
    };
    set_state_int(vm, state, STATE_POS, end as i64)?;
    set_state_int(vm, state, STATE_LAST, end as i64)?;
    let out = values(vm, &caps);
    Ok(vm.ret(a, &out))
}

/// The replacement of `gsub`: a template string, a table indexed by the first capture, or a
/// function called with the captures.
enum Repl {
    Text(Vec<u8>),
    Table(Value),
    Func(Value),
}

fn repl_of(vm: &mut Vm, a: Args) -> LibResult<Repl> {
    let v = vm.arg(a, 2);
    if Vm::number(v).is_some() || v.is(TAG_STR) {
        return Ok(Repl::Text(check_bytes(vm, a, 2, "string.gsub")?));
    }
    if v.is(TAG_TABLE) {
        return Ok(Repl::Table(v));
    }
    if v.is(TAG_FUNC) {
        return Ok(Repl::Func(v));
    }
    let msg = format!("string/function/table expected, got {}", type_name(v));
    Err(arg_error(vm, 2, "string.gsub", &msg))
}

pub fn gsub(vm: &mut Vm, a: Args) -> LibResult<usize> {
    let src = check_bytes(vm, a, 0, "string.gsub")?;
    let pat = check_bytes(vm, a, 1, "string.gsub")?;
    let repl = repl_of(vm, a)?;
    let max = int_opt(vm, a, 3, "string.gsub", src.len() as i64 + 1)?;
    let (anchored, body) = match pat.split_first() {
        Some((&b'^', rest)) => (true, rest),
        _ => (false, &pat[..]),
    };
    let mut out = Vec::with_capacity(src.len());
    let (mut at, mut count, mut last) = (0usize, 0i64, None);
    while count < max {
        match pattern_error(vm, pattern::match_here(&src, body, at))? {
            Some(m) if Some(m.end) != last => {
                count += 1;
                replace(vm, &mut out, &src, &m, &repl)?;
                at = m.end;
                last = Some(m.end);
            }
            _ if at < src.len() => {
                out.push(src[at]);
                at += 1;
            }
            _ => break,
        }
        if anchored {
            break;
        }
    }
    out.extend_from_slice(&src[at..]);
    let v = vm.string(&out);
    let n = vm.int(count);
    Ok(vm.ret(a, &[v, n]))
}

/// Appends the replacement for one match to `out`.
fn replace(vm: &mut Vm, out: &mut Vec<u8>, src: &[u8], m: &Match, repl: &Repl) -> LibResult<()> {
    match repl {
        Repl::Text(t) => {
            let r = add_template(out, src, m, t);
            pattern_error(vm, r)
        }
        Repl::Table(t) => {
            let key = values(vm, &pieces(src, m, true)[..1]).remove(0);
            let v = vm.index_value(*t, key)?;
            add_value(vm, out, src, m, v)
        }
        Repl::Func(f) => {
            let args = values(vm, &pieces(src, m, true));
            let v = vm.call(*f, &args)?.into_iter().next().unwrap_or(Value::NIL);
            add_value(vm, out, src, m, v)
        }
    }
}

/// A table or function's result: false or nil keeps the match, a string or number replaces it.
fn add_value(vm: &mut Vm, out: &mut Vec<u8>, src: &[u8], m: &Match, v: Value) -> LibResult<()> {
    if !v.truthy() {
        out.extend_from_slice(&src[m.start..m.end]);
    } else if let Some(text) = vm.str_bytes(v) {
        out.extend_from_slice(text);
    } else if Vm::number(v).is_some() {
        vm.raw_tostring(v, out);
    } else {
        let msg = format!("invalid replacement value (a {})", type_name(v));
        return Err(lib_error(vm, &msg));
    }
    Ok(())
}

/// A template string: `%0` is the whole match, `%1`..`%9` the captures, `%%` a percent sign.
fn add_template(out: &mut Vec<u8>, src: &[u8], m: &Match, t: &[u8]) -> Result<(), String> {
    let mut i = 0;
    while i < t.len() {
        let c = t[i];
        i += 1;
        if c != ESCAPE {
            out.push(c);
            continue;
        }
        let d = t.get(i).copied();
        i += 1;
        match d {
            Some(ESCAPE) => out.push(ESCAPE),
            Some(b'0') => out.extend_from_slice(&src[m.start..m.end]),
            Some(d @ b'1'..=b'9') => push_capture(out, src, m, usize::from(d - b'1'))?,
            _ => return Err("invalid use of '%' in replacement string".to_string()),
        }
    }
    Ok(())
}

fn push_capture(out: &mut Vec<u8>, src: &[u8], m: &Match, index: usize) -> Result<(), String> {
    match pieces(src, m, true).get(index) {
        Some(Piece::Text(t)) => out.extend_from_slice(t),
        Some(Piece::Int(i)) => out.extend_from_slice(i.to_string().as_bytes()),
        None => return Err(format!("invalid capture index %{}", index + 1)),
    }
    Ok(())
}
