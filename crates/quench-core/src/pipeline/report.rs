//! The `QUENCH_TRACE` reports on a specialized program: what each residual function
//! specializes, the loops and what is left generic in them, RSS by owner, and the call profile.

use std::sync::Mutex;

use rustc_hash::FxHashMap;

use crate::heap::Heap;
use crate::kernel::Machine;
use crate::read;
use crate::residual::{Program, definitions};
use crate::term::{Store, Sym, T};
use crate::trace;

/// How many profile rows are shown, and how much of a function's source.
const PROFILE_ROWS: usize = 20;
const SOURCE_CHARS: usize = 300;

/// For each residual function, the DSL global it specializes (or `lua`/`?` with its source):
/// the PE records `(name callee)` in `pe-state` slot 4; a callee is matched to a global by body.
pub(super) fn origins(m: &mut Machine) -> FxHashMap<Sym, String> {
    let bodies: FxHashMap<T, Sym> = m
        .globals
        .iter()
        .filter(|(_, v)| m.store.is(m.store.items(**v).and_then(|i| i.first().copied()).unwrap_or(m.store.nil), "closure"))
        .filter_map(|(&k, &v)| m.store.items(v).and_then(|i| i.get(2)).map(|&b| (b, k)))
        .collect();
    let load = crate::read::read(&mut m.store, "(load pe-state 4)").ok();
    let list = load.and_then(|l| crate::eval::eval(m, l).ok()).unwrap_or(m.store.nil);
    let entries = m.store.items(list).map(<[T]>::to_vec).unwrap_or_default();
    entries.into_iter().filter_map(|e| origin(m, &bodies, e)).collect()
}

fn origin(m: &Machine, bodies: &FxHashMap<T, Sym>, entry: T) -> Option<(Sym, String)> {
    let st = &m.store;
    let &[name, callee] = st.items(entry)? else { return None };
    let body = match st.items(callee) {
        Some(&[h, _, body, ..]) if st.is(h, "c") => Some(body),
        Some(&[h, v]) if st.is(h, "s") => st.items(v).and_then(|i| i.get(2).copied()),
        _ => None,
    };
    let text = match body.and_then(|b| bodies.get(&b)) {
        Some(&g) => st.name(g).to_owned(),
        None => {
            let src = body.map(|b| read::print(st, b)).unwrap_or_default();
            format!("lua/anon {}", &src[..src.len().min(SOURCE_CHARS / 3)])
        }
    };
    Some((st.as_sym(name)?, text))
}

/// `residual` and `loops` reports, right after specialization.
pub fn residual_reports(m: &mut Machine, code: T) {
    let (dump, loops) = (trace::on("residual"), trace::on("loops"));
    if !dump && !loops {
        return;
    }
    let from = origins(m);
    let defs = definitions(&m.store, code);
    for &(name, f) in &defs {
        let who = from.get(&name).map_or("?", String::as_str);
        if dump {
            eprintln!("{} <- {who}: {}", m.store.name(name), read::print(&m.store, f));
        }
        if loops {
            loop_report(&m.store, &from, name, who, f);
        }
    }
}

/// A residual function that calls itself is a loop: list the calls and generic rows in it.
fn loop_report(st: &Store, from: &FxHashMap<Sym, String>, name: Sym, who: &str, f: T) {
    let mut heads: FxHashMap<Sym, usize> = FxHashMap::default();
    count_heads(st, f, &mut heads);
    if !heads.contains_key(&name) {
        return;
    }
    let mut calls: Vec<String> = Vec::new();
    let mut rows: Vec<String> = Vec::new();
    for (&h, &n) in &heads {
        if h == name || is_form(st.name(h)) {
            continue;
        }
        match from.get(&h) {
            Some(o) => calls.push(format!("{}x {} <- {o}", n, st.name(h))),
            None if crate::kernel::lookup(st, h).is_some() => rows.push(format!("{} x{n}", st.name(h))),
            None => {}
        }
    }
    calls.sort();
    rows.sort();
    eprintln!("loop {} <- {who}\n  calls left: {}\n  rows: {}", st.name(name), calls.join("; "), rows.join(", "));
}

fn is_form(name: &str) -> bool {
    matches!(name, "let" | "if" | "fn" | "do" | "quote" | "reset" | "shift" | "list")
}

fn count_heads(st: &Store, t: T, heads: &mut FxHashMap<Sym, usize>) {
    let Some(items) = st.items(t) else { return };
    if let Some(h) = items.first().and_then(|&h| st.as_sym(h)) {
        *heads.entry(h).or_default() += 1;
    }
    for &i in items {
        count_heads(st, i, heads);
    }
}

/// What the process holds after one phase, by owner: counts of terms, heap objects and residual
/// functions, with the RSS at that point.
#[derive(Clone, Debug)]
pub struct OwnerRow {
    pub phase: String,
    pub rss_kb: u64,
    pub terms: usize,
    pub heap_objects: usize,
    pub residual_fns: usize,
}

/// The snapshots taken so far (`rss` trace), in phase order.
static OWNER_ROWS: Mutex<Vec<OwnerRow>> = Mutex::new(Vec::new());

/// The owner snapshots taken so far.
pub fn owner_rows() -> Vec<OwnerRow> {
    OWNER_ROWS.lock().map(|rows| rows.clone()).unwrap_or_default()
}

/// `rss` report after a phase: RSS, live terms, word heap objects, residual functions. Also kept
/// for the `--why rss` report.
pub fn owners(m: &Machine, heap: &Heap, program: &Program, phase: &str) {
    if !trace::on("rss") {
        return;
    }
    let census = heap.census();
    let row = OwnerRow {
        phase: phase.to_owned(),
        rss_kb: trace::rss_kb(),
        terms: m.store.live(),
        heap_objects: census.iter().map(|(_, n)| n).sum(),
        residual_fns: program.funcs.len(),
    };
    let kinds: Vec<String> = census.iter().map(|(k, n)| format!("{k} {n}")).collect();
    eprintln!(
        "rss after {phase}: {} KB  terms live {} (slots {})  heap: {}  residual fns {}",
        row.rss_kb,
        row.terms,
        m.store.len(),
        kinds.join(", "),
        row.residual_fns
    );
    if let Ok(mut rows) = OWNER_ROWS.lock() {
        rows.push(row);
    }
}

/// `profile` report: the most called residual functions with what they specialize.
/// Definitions are printed first and in order, so function `i` is definition `i` of `code`.
pub fn profile(m: &mut Machine, program: &Program, counts: &[u64], code: T) {
    let from = origins(m);
    let defs = definitions(&m.store, code);
    let mut order: Vec<usize> = (0..counts.len()).collect();
    order.sort_by_key(|&i| std::cmp::Reverse(counts[i]));
    for &i in order.iter().take(PROFILE_ROWS) {
        let who = defs.get(i).and_then(|(n, _)| from.get(n)).map_or("?", String::as_str);
        let label = super::label(program, i);
        eprintln!("{:>11} f#{i} <- {who}: {}", counts[i], &label[..label.len().min(SOURCE_CHARS)]);
    }
}
