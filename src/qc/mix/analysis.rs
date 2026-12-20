//! The binding-time analysis of an interpreter, computed once. bta is a pure function of mix's
//! sources, the interpreter's sources, its entry and its division, so the state it leaves for
//! specialization (the annotation it returns, and the globals `specialize` reads) is written once
//! as text: each table and each Block node by its id in discovery order, entries and items as
//! tokens. A VM installs the text in time linear in its size, with the tables and nodes it names
//! rebuilt as they were (shared ones shared, children before parents).

use std::fmt::Write;
use std::sync::Arc;

use super::lua_tests::Memo;
use super::project::annotate;
use crate::block::{Kind, Ref};
use crate::hash::FastMap;
use crate::heap::table::Table;
use crate::value::{TAG_BLOCK, TAG_TABLE, Value};
use crate::vm::{Roots, Vm};

/// The globals bta sets that specialization reads (mix-spec, mix-fold, mix-resolve): their values,
/// with the annotation, are the state.
const STATE: [&str; 3] = ["MEMO", "VARIANTS", "FNS"];

/// The analysis of `src` for `entry` and `division`, as state text: made by bta in `vm` when it is
/// not kept for these sources and mix's (in memory or beside the executable), else read back.
pub(super) fn analysis(vm: &mut Vm, name: &str, src: &str, entry: &str, division: &[bool]) -> Result<Arc<String>, String> {
    static MEMO_STATE: Memo<Result<Arc<String>, String>> = Memo::new();
    let key = format!("{}\n{src}\n{entry}\n{division:?}", super::MixSnapshot::read()?.text());
    MEMO_STATE.get(key.clone(), || {
        crate::qc::boot::cached_text(&format!("bta-{name}"), &key, || {
            vm.rooted(|vm, r| {
                let ann = annotate(vm, r, src, entry, division)?;
                write(vm, ann)
            })
        })
        .map(Arc::new)
    })
}

/// The state text of the annotation `ann` and the globals `STATE`. Its lines: the roots (the
/// annotation, then each global), then each string once (`$` and its escaped bytes), then each
/// table (`id` and its entries as key and value tokens), then each Block node (`n` and its id, then
/// its items).
pub(super) fn write(vm: &mut Vm, ann: Value) -> Result<String, String> {
    let mut roots = vec![ann];
    roots.extend(STATE.iter().map(|n| vm.get_global(n)));
    let mut w = Writer::default();
    let mut head = String::new();
    for v in roots {
        w.token(vm, v, &mut head)?;
        head.push(' ');
    }
    // Tables and nodes are named as they are met, so each loop visits its queue in id order.
    let mut body = String::new();
    let mut i = 0;
    while i < w.tables.len() {
        let t = w.tables[i];
        let _ = write!(body, "{i}");
        // SAFETY: a table value names a live table of `vm`, which nothing collects while it is written.
        let tab = unsafe { &*t.as_ptr::<Table>() };
        if !tab.meta().is_null() {
            return Err("the state holds a table with a metatable".into());
        }
        // Entries in key order, so the text does not depend on the table's iteration order.
        let mut entries = Vec::new();
        let mut k = Value::NIL;
        while let Some((nk, nv)) = tab.next(k).map_err(|_| "the state holds a broken table")? {
            entries.push((nk, nv));
            k = nk;
        }
        entries.sort_by_cached_key(|&(nk, _)| order_key(vm, nk));
        for (nk, nv) in entries {
            body.push(' ');
            w.token(vm, nk, &mut body)?;
            body.push(' ');
            w.token(vm, nv, &mut body)?;
        }
        body.push('\n');
        i += 1;
    }
    let mut j = 0;
    while j < w.nodes.len() {
        let items = vm.blocks.items(w.nodes[j]).to_vec();
        let _ = write!(body, "n{j}");
        for item in items {
            body.push(' ');
            w.item(vm, item, &mut body);
        }
        body.push('\n');
        j += 1;
    }
    let mut out = head;
    out.push('\n');
    for s in &w.strings {
        out.push('$');
        escape(s, &mut out);
        out.push('\n');
    }
    out.push_str(&body);
    Ok(out)
}

/// Installs the state `text` into `vm`: its globals set to the strings, tables and nodes it names,
/// and its annotation returned, rooted in `r`.
pub(super) fn install(vm: &mut Vm, r: &mut Roots, text: &str) -> Result<Value, String> {
    let (head, rest) = text.split_once('\n').ok_or("the state has no roots")?;
    let mut strings: Vec<Vec<u8>> = Vec::new();
    let mut nodes_lines = Vec::new();
    // Each table line with its number of entries (its spaces, less its id, in pairs).
    let mut table_lines: Vec<(&str, usize)> = Vec::new();
    for line in rest.lines() {
        match line.as_bytes().first() {
            Some(b'$') => strings.push(unescape(&line[1..])?),
            Some(b'n') => nodes_lines.push(line),
            _ => table_lines.push((line, line.bytes().filter(|&b| b == b' ').count() / 2)),
        }
    }
    let holder = vm.table_with(table_lines.len(), 0);
    let holder = r.push(vm, holder);
    let mut tabs = Vec::with_capacity(table_lines.len());
    for (i, &(_, pairs)) in table_lines.iter().enumerate() {
        let t = vm.table_with(0, pairs);
        vm.set(holder, Value::int(i as i64 + 1), t).map_err(|_| "the state's holder")?;
        tabs.push(t);
    }
    let strs = vm.table_with(strings.len(), 0);
    let strs = r.push(vm, strs);
    let mut str_vals = Vec::with_capacity(strings.len());
    for (i, s) in strings.iter().enumerate() {
        let v = vm.string(s);
        vm.set(strs, Value::int(i as i64 + 1), v).map_err(|_| "the state's strings")?;
        str_vals.push(v);
    }
    // Children have higher ids than their parents, so the nodes are made last to first.
    let mut nodes = vec![Ref::NIL; nodes_lines.len()];
    for line in nodes_lines.iter().rev() {
        let mut tokens = line.split(' ');
        let id = node_id(tokens.next().unwrap_or(""))?;
        let items = tokens.map(|t| item(vm, t, &strings, &nodes)).collect::<Result<Vec<_>, _>>()?;
        nodes[id] = vm.blocks.node_of(&items);
    }
    vm.adopt_syms();
    let st = Names { tabs: &tabs, strs: &str_vals, nodes: &nodes };
    let roots = head.split(' ').filter(|t| !t.is_empty()).map(|t| decode(vm, t, &st)).collect::<Result<Vec<_>, _>>()?;
    if roots.len() != STATE.len() + 1 {
        return Err("the state's roots do not match".into());
    }
    for (&(line, _), &t) in table_lines.iter().zip(&tabs) {
        let mut tokens = line.split(' ').skip(1);
        while let Some(k) = tokens.next() {
            let v = tokens.next().ok_or("a state entry has no value")?;
            let (k, v) = (decode(vm, k, &st)?, decode(vm, v, &st)?);
            vm.set(t, k, v).map_err(|_| "a state key is not a key")?;
        }
    }
    for (name, &v) in STATE.iter().zip(&roots[1..]) {
        vm.set_global(name, v);
    }
    Ok(roots[0])
}

/// A key's place in the state's canonical order: by kind, then by value (tables and nodes by
/// identity, which only orders them).
fn order_key(vm: &Vm, v: Value) -> (u8, Vec<u8>) {
    if v.is_nil() {
        (0, Vec::new())
    } else if v == Value::TRUE || v == Value::FALSE {
        (1, vec![u8::from(v == Value::TRUE)])
    } else if v.is_int() {
        (2, ((v.as_int() as u64) ^ (1 << 63)).to_be_bytes().to_vec())
    } else if v.is_float() {
        (3, v.as_float().to_bits().to_be_bytes().to_vec())
    } else if let Some(s) = vm.str_bytes(v) {
        (4, s.to_vec())
    } else {
        (5, (v.payload()).to_be_bytes().to_vec())
    }
}

/// Names tables and nodes by identity: each is numbered when first met and queued for its line.
#[derive(Default)]
struct Writer {
    table_ids: FastMap<usize, usize>,
    tables: Vec<Value>,
    node_ids: FastMap<u32, usize>,
    nodes: Vec<u32>,
    string_ids: FastMap<Vec<u8>, usize>,
    strings: Vec<Vec<u8>>,
}

impl Writer {
    /// A string's id: each distinct text is written once, in the state's string lines.
    fn string(&mut self, bytes: &[u8]) -> usize {
        if let Some(&id) = self.string_ids.get(bytes) {
            return id;
        }
        self.strings.push(bytes.to_vec());
        self.string_ids.insert(bytes.to_vec(), self.strings.len() - 1);
        self.strings.len() - 1
    }

    fn node(&mut self, n: u32) -> usize {
        let next = self.nodes.len();
        let id = *self.node_ids.entry(n).or_insert(next);
        if id == next {
            self.nodes.push(n);
        }
        id
    }

    fn token(&mut self, vm: &mut Vm, v: Value, out: &mut String) -> Result<(), String> {
        if v.is_nil() {
            out.push('_');
        } else if v == Value::TRUE {
            out.push('t');
        } else if v == Value::FALSE {
            out.push('f');
        } else if v.is_int() {
            let _ = write!(out, "i{}", v.as_int());
        } else if v.is_float() {
            let _ = write!(out, "d{:x}", v.as_float().to_bits());
        } else if v.is(TAG_TABLE) {
            let next = self.tables.len();
            let id = *self.table_ids.entry(v.as_ptr::<Table>() as usize).or_insert(next);
            if id == next {
                self.tables.push(v);
            }
            let _ = write!(out, "r{id}");
        } else if v.is(TAG_BLOCK) {
            let _ = write!(out, "b{}", self.node(v.payload() as u32));
        } else if let Some(s) = vm.str_bytes(v) {
            let _ = write!(out, "q{}", self.string(s));
        } else {
            return Err(format!("the state holds a value that is not data (tag {:#x})", v.tag()));
        }
        Ok(())
    }

    /// A node's item: a node is named, a symbol or string by its bytes, a number by its value.
    fn item(&mut self, vm: &Vm, r: Ref, out: &mut String) {
        match r.kind() {
            Kind::Node => {
                let _ = write!(out, "b{}", self.node(r.payload()));
            }
            Kind::Int => {
                let _ = write!(out, "i{}", r.int());
            }
            Kind::Wide => {
                let _ = write!(out, "i{}", vm.blocks.wide(r) as i64);
            }
            Kind::Float => {
                let _ = write!(out, "d{:x}", vm.blocks.wide(r));
            }
            Kind::Sym | Kind::Str => {
                let id = self.string(vm.blocks.syms.bytes(r.payload()));
                let _ = write!(out, "{}{id}", if r.kind() == Kind::Sym { 'y' } else { 'S' });
            }
            Kind::Const if r == Ref::TRUE => out.push('t'),
            Kind::Const if r == Ref::FALSE => out.push('f'),
            Kind::Const => out.push('_'),
        }
    }
}

/// A string's bytes, kept as ASCII: the separators of state text, `%` and every byte past ASCII are
/// written as `%` and two hex digits.
fn escape(bytes: &[u8], out: &mut String) {
    for &b in bytes {
        if !b.is_ascii() || matches!(b, b' ' | b'\n' | b'\r' | b'%') {
            let _ = write!(out, "%{b:02x}");
        } else {
            out.push(b as char);
        }
    }
}

fn unescape(s: &str) -> Result<Vec<u8>, String> {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            let hex = s.get(i + 1..i + 3).ok_or_else(|| bad(s))?;
            out.push(u8::from_str_radix(hex, 16).map_err(|_| bad(s))?);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    Ok(out)
}

fn bad(tok: &str) -> String {
    format!("a malformed state token `{tok}`")
}

fn node_id(tok: &str) -> Result<usize, String> {
    tok.strip_prefix('n').and_then(|n| n.parse().ok()).ok_or_else(|| bad(tok))
}

/// The names a state's tokens refer to: its tables, strings (as values) and nodes.
struct Names<'a> {
    tabs: &'a [Value],
    strs: &'a [Value],
    nodes: &'a [Ref],
}

/// A node item's store `Ref` in `vm`.
fn item(vm: &mut Vm, tok: &str, strings: &[Vec<u8>], nodes: &[Ref]) -> Result<Ref, String> {
    let (kind, rest) = tok.split_at(1);
    let text = |rest: &str| -> Result<&[u8], String> { strings.get(rest.parse::<usize>().map_err(|_| bad(tok))?).map(Vec::as_slice).ok_or_else(|| bad(tok)) };
    Ok(match kind {
        "_" => Ref::NIL,
        "t" => Ref::TRUE,
        "f" => Ref::FALSE,
        "i" => vm.blocks.int(rest.parse().map_err(|_| bad(tok))?),
        "d" => vm.blocks.float(f64::from_bits(u64::from_str_radix(rest, 16).map_err(|_| bad(tok))?)),
        "y" => vm.blocks.symbol(text(rest)?),
        "S" => vm.blocks.string(text(rest)?),
        "b" => *nodes.get(rest.parse::<usize>().map_err(|_| bad(tok))?).ok_or_else(|| bad(tok))?,
        _ => return Err(bad(tok)),
    })
}

/// The value a table token names.
fn decode(vm: &mut Vm, tok: &str, st: &Names) -> Result<Value, String> {
    let (kind, rest) = tok.split_at(1);
    let index = |rest: &str| rest.parse::<usize>().map_err(|_| bad(tok));
    Ok(match kind {
        "_" => Value::NIL,
        "t" => Value::TRUE,
        "f" => Value::FALSE,
        "i" => vm.int(rest.parse().map_err(|_| bad(tok))?),
        "d" => Value::float(f64::from_bits(u64::from_str_radix(rest, 16).map_err(|_| bad(tok))?)),
        "r" => *st.tabs.get(index(rest)?).ok_or_else(|| bad(tok))?,
        "q" => *st.strs.get(index(rest)?).ok_or_else(|| bad(tok))?,
        "b" => {
            let r = *st.nodes.get(index(rest)?).ok_or_else(|| bad(tok))?;
            vm.block_value(r)
        }
        _ => return Err(bad(tok)),
    })
}
