// Only the printer uses what reads a lowered program and writes an image.
#![cfg_attr(not(feature = "printer"), allow(dead_code))]

use std::cell::Cell;

use super::image::{Projection, Span};
use super::mem::{layout, Fault, Mem, W};
use super::{items, show, write};
use crate::clif::pages::{self, PAGE};
#[cfg(feature = "printer")]
use crate::clif::uses;
#[cfg(feature = "printer")]
use crate::clif::{code, print};

thread_local! {
    static MEM: Cell<*const Mem> = const { Cell::new(std::ptr::null()) };
    static TABLE: Cell<u64> = const { Cell::new(0) };
    static APPLY1: Cell<usize> = const { Cell::new(0) };
    static REST: Cell<Option<Rest>> = const { Cell::new(None) };
    static KEY: Cell<u64> = const { Cell::new(0) };
    static HOST: Cell<u64> = const { Cell::new(0) };
}

pub fn bind(m: *const Mem, apply1: usize) -> (*const Mem, usize) { (MEM.replace(m), APPLY1.replace(apply1)) }

fn mem() -> &'static Mem {
    unsafe { &*MEM.get() }
}

fn die(msg: &str) -> ! {
    use std::io::Write;
    print!("error: {msg}");
    let _ = std::io::stdout().flush();
    std::process::exit(1)
}

pub fn fault_text(code: u64, w: W) -> String {
    match code & 15 {
        c if c == const { layout("F-INT") } => format!("expected an int, got {}", show(w)),
        c if c == const { layout("F-FLOAT") } => format!("expected a float, got {}", show(w)),
        c if c == const { layout("F-BLOCK") } => format!("expected a heap block, got {}", show(w)),
        c if c == const { layout("F-INDEX") } => "block index out of range".into(),
        c if c == const { layout("F-DIV") } => "division by zero".into(),
        c if c == const { layout("F-PAIR") } => format!("expected a pair, got {}", show(w)),
        c if c == const { layout("F-FN") } => format!("cannot apply {} to {} operands", show(w), code >> 4),
        c if c == const { layout("F-UNBOUND") } => format!("unbound {}", show(datum(w.0))),
        c if c == const { layout("F-SPENT") } => "the heap reserve is spent".into(),
        _ => "fault".into(),
    }
}

extern "C" fn kq_fault(code: u64, w: u64) {
    die(&fault_text(code, W(w)))
}

fn datum(a: u64) -> W { W(unsafe { *(a as *const u64) }) }

/// Compiled code comes here only when BYTES do not fit, so the refill is first.
extern "C" fn kq_alloc(bytes: u64) -> u64 {
    if mem().st(super::mem::S_REFILL).is_ptr() && mem().st(super::mem::S_IN_REFILL).payload() == 0 { refill(bytes) }
    let (kind, size) = (super::mem::K_BLOCK, bytes as usize / 8 - 1);
    mem().fits(kind, size).unwrap_or_else(|| retry(|m| m.alloc(kind, size))).payload()
}

#[inline(always)]
fn retry(f: impl Fn(&Mem) -> Result<W, Fault>) -> W {
    loop { match f(mem()) { Ok(w) => return w, Err(e) => if let Some(w) = roomed(e) { return w } } }
}

/// Makes the room that an op found missing, and places there the text it had finished.
#[cold]
#[inline(never)]
fn roomed(e: Fault) -> Option<W> {
    let (made, bytes) = match e { Fault::Error(e) => die(&e), Fault::Refill(n) => (mem().made.take(), n) };
    refill(bytes);
    made.map(|b| retry(|m| m.alloc_str(&b)))
}

fn refill(bytes: u64) {
    apply1(mem().st(super::mem::S_REFILL).0, W::uint(bytes).0);
    room_open(None);
    if mem().st(super::mem::S_IN_REFILL).payload() != 0 { die(&fault_text(const { layout("F-SPENT") }, W::NIL)) }
}

fn op(slot: u64, args: &[u64]) -> u64 {
    let i = datum(slot).payload() as usize;
    let f = super::ops::OPS[i].1;
    let args: &[W] = unsafe { std::slice::from_raw_parts(args.as_ptr().cast(), super::ops::ARITY[i]) };
    retry(|m| f(m, args)).0
}

extern "C" fn kq_op(slot: u64, a: u64, b: u64, c: u64) -> u64 { op(slot, &[a, b, c]) }
extern "C" fn kq_seg_suspend(g: u64) -> u64 { retry(|m| seg_suspend(m, W(g))).0 }

const SHIMS: [(&str, *const ()); 8] = {
    macro_rules! shims { ($($name:ident: $f:expr),*) => { [$((stringify!($name), $f as *const ())),*] } }
    shims!(kq_fault: kq_fault, kq_alloc: kq_alloc,
        kq_op1: kq_op, kq_op2: kq_op, kq_op3: kq_op, kq_seg_suspend: kq_seg_suspend, kq_seg_resume: seg_resume, kq_fetch: 0)
};

/// What the lowerer gives, as words of the scratch memory it was read into.
struct Lowered { data: Vec<W>, codes: Vec<(usize, String)>, syms: std::collections::HashMap<String, usize>, unit: W, exports: Vec<W> }

#[cfg(feature = "printer")]
impl Lowered {
    /// The same with its literals in another order: those of the smallest RANK first. What one symbol names stays together: a slot and those behind it that no symbol names. The collector reads the slots before the first function as one range that starts with the links to another, so none leaves its part.
    fn ranked(&self, table: u64, rank: impl Fn(std::ops::Range<usize>) -> usize) -> Lowered {
        // A symbol of a place that is no slot stays as it is.
        let slot = |at: usize| ((at & !1).wrapping_sub(table as usize) / 8).wrapping_sub(1);
        let here = |at: usize| slot(at) < self.data.len();
        let parts = [2, self.codes.iter().map(|c| c.0).min().unwrap_or(self.data.len())];
        let mut starts: Vec<usize> = self.syms.values().filter(|&&at| here(at)).map(|&at| slot(at)).chain([0]).chain(parts).filter(|&i| i < self.data.len()).collect();
        starts.sort_unstable();
        starts.dedup();
        let mut groups: Vec<std::ops::Range<usize>> = starts.iter().zip(starts[1..].iter().chain([&self.data.len()])).map(|(&a, &b)| a..b).collect();
        groups.sort_by_cached_key(|g| (parts.iter().filter(|&&p| p <= g.start).count(), rank(g.clone())));
        let order: Vec<usize> = groups.into_iter().flatten().collect();
        let mut to = vec![0; order.len()];
        for (new, &old) in order.iter().enumerate() { to[old] = new }
        Lowered {
            data: order.iter().map(|&i| self.data[i]).collect(),
            codes: self.codes.iter().map(|(i, name)| (to[*i], name.clone())).collect(),
            syms: self.syms.iter().map(|(name, &at)| (name.clone(), if here(at) { at - slot(at) * 8 + to[slot(at)] * 8 } else { at })).collect(),
            unit: self.unit,
            exports: self.exports.clone(),
        }
    }
}

/// Lowers SRC, a whole program when WORLD is a list of imports, with BY: the path of a lowerer image (run by the quench kept beside it, if there is one), or the lowering function's term to walk. The result lives in the returned memory.
fn lower_for(src: &[u8], state: u64, table: u64, world: W, by: W) -> Result<(Mem, Lowered), String> {
    let whole = if super::pair(world) { std::str::from_utf8(src).map_err(|e| e.to_string())?.to_string() } else { whole_program(src)? };
    let whole = if world == W::NIL { whole } else { format!("(world {} {whole}\n)", write(world)) };
    let text = match super::name(by) {
        Some(image) => lower_native(image.as_ref(), &whole, state, table)?,
        None => format!("(quote {})", super::run_source(format!("(let ((lower {})) (lower (quote {whole}\n) {state} {table} \"\"))", write(by)).as_bytes(), write)?),
    };
    let m = Mem::new();
    m.open_whole();
    let Some(out) = super::read::read_into(&m, true, false, text.as_bytes())?.last().map(|&q| super::car(super::cdr(q))) else { return Err("clif: the lowerer wrote nothing".into()) };
    let low = decode(out)?;
    Ok((m, low))
}

fn whole_program(src: &[u8]) -> Result<String, String> {
    let m = Mem::new();
    let [whole] = super::read(&m, super::whole(src)?.as_bytes())?[..] else { return Err("a program is one expression".into()) };
    Ok(write(whole))
}

fn lower_native(image: &std::path::Path, whole: &str, state: u64, table: u64) -> Result<String, String> {
    let dir = std::env::temp_dir().join(format!("qx-lower-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (input, output) = (dir.join("in.qc"), dir.join("out.qc"));
    std::fs::write(&input, whole).map_err(|e| e.to_string())?;
    let quench = Some(image.with_extension("quench")).filter(|own| own.exists()).or_else(|| std::env::current_exe().ok().filter(|exe| exe.ends_with("qx")).map(|exe| exe.with_file_name("quench"))).map_or_else(|| own_exe().map(Into::into), Ok)?;
    let run = std::process::Command::new(quench).arg(image).arg(&input).arg(state.to_string()).arg(table.to_string()).arg(&output).output().map_err(|e| e.to_string())?;
    let text = std::fs::read(&output);
    if text.is_ok() { let _ = std::fs::remove_dir_all(&dir); }
    let text = text.map_err(|_| format!("clif: the lowerer failed on {} ({}): {}{}", input.display(), run.status, String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr)))?;
    String::from_utf8(text).map_err(|e| e.to_string())
}

fn decode(out: W) -> Result<Lowered, String> {
    let parts = items(out);
    let &[data, codes, syms, unit, ref exports @ ..] = parts.as_slice() else { return Err(format!("clif: {}", show(out))) };
    if super::name(data) == Some("clif-error") { return Err(format!("clif: {}", show(out))) }
    let codes = items(codes).into_iter().map(|c| match (super::int(super::car(c)), &items(super::cdr(c))[..]) {
        (Some(i), &[n]) => Ok((i as usize, show(n))),
        _ => Err("clif: a code entry".to_string()),
    }).collect::<Result<_, _>>()?;
    let syms = items(syms).into_iter().map(|s| match &items(s)[..] {
        &[n, a] if let Some(a) = super::int(a) => Ok((show(n), a as usize)),
        _ => Err(format!("clif: a symbol entry {}", show(s))),
    }).collect::<Result<_, String>>()?;
    Ok(Lowered { data: items(data), codes, syms, unit, exports: exports.first().map_or_else(Vec::new, |&e| items(e)) })
}

pub fn lower(src: &[u8], by: W) -> Result<String, String> {
    let m = Mem::new();
    Ok(write(lower_for(src, m.state_addr(), m.static_next(), W::NIL, by)?.1.unit))
}

const CODE_BASE: u64 = super::mem::layout("CODE-BASE");
/// A host image (qx's own driver) lives at its own addresses, so the images it builds and runs map at CODE_BASE beside it.
/// A host builds the next host at the other of the two bases, so qx's driver image can print its successor.
const HOST_BASES: [u64; 2] = [0x6000_0000_0000, 0x6400_0000_0000];
const RUNTIME_BASES: [u64; 3] = [CODE_BASE, HOST_BASES[0], HOST_BASES[1]];
const STATICS_AFTER: u64 = 0x0800_0000_0000;
const MAGIC: &[u8; 8] = b"QKNATIV4";
/// Header bytes: magic, then table, code length, static length, ops fingerprint, code address, static address, runtime key, heap length, line marks length, and the function to start with, 0 for the main entry.
const HEAD: usize = 88;

/// A program in memory: where its functions are.
#[cfg(feature = "printer")]
struct Placed { printed: Vec<(String, code::FuncId, Vec<String>)>, linked: code::Linked }

#[cfg(feature = "printer")]
impl Placed {
    fn addr(&self, name: &str) -> Result<usize, String> {
        self.printed.iter().find(|(n, _, _)| n == name).map(|f| self.linked.addr(f.1)).ok_or_else(|| format!("clif: no {name}"))
    }
}

/// Puts the literals of LOW, its own texts with their hashes, where (%op-number OP) stands for the place of OP in OPS, at the next static address and its code into ARENA.
#[cfg(feature = "printer")]
fn place(m: &Mem, low: &Lowered, arena: &mut pages::Arena, keep: Option<std::path::PathBuf>, mapped: bool, order: &[String]) -> Result<Placed, String> {
    let table = m.alloc_static(super::mem::K_BLOCK, low.data.len());
    let mut seen = std::collections::HashMap::new();
    for (i, &v) in low.data.iter().enumerate() {
        let op = super::pair(v) && super::name(super::car(v)) == Some("%op-number");
        let w = if op { let name = show(super::car(super::cdr(v))); W::uint(super::ops::find(&name).ok_or_else(|| format!("unknown op {name}"))? as u64) } else { super::copy(m, v, &mut seen) };
        super::mem::set(table, i + 1, w);
    }
    for w in m.texts(table.payload()) { super::ops::hash(m, w); }
    let mut module = code::Unit::new([print::isa("false")?, print::isa("true")?], SHIMS.map(|(n, f)| (n, f as usize)), keep, mapped);
    let mut printed = print::print(low.unit, &mut module)?;
    let linked = module.link(arena, &low.syms, order)?;
    printed.sort_by_key(|f| linked.addr(f.1));
    let placed = Placed { printed, linked };
    for (i, name) in &low.codes {
        super::mem::set(table, i + 1, super::mem::header(super::mem::K_CLO, 1));
        super::mem::set(table, i + 2, W(placed.addr(name)? as u64));
    }
    Ok(placed)
}

/// Prints LOWERED, a program linked to the running image whose table is the next static address, into the running process and returns where its code starts.
#[cfg(feature = "printer")]
pub fn emit(m: &Mem, lowered: W) -> Result<W, String> {
    let low = decode(lowered)?;
    let mut arena = pages::Arena::fixed(m.st(super::mem::S_CODE).payload() as usize, crate::clif::image::IMAGE_CAPACITY).map_err(|e| e.to_string())?;
    let placed = place(m, &low, &mut arena, None, false, &[])?;
    m.set_st(super::mem::S_CODE, W::uint(arena.seal().map_err(|e| e.to_string())? as u64));
    placed.addr("main").map(|main| W::uint(main as u64))
}

/// Without the printer a runtime only runs what is printed already: the one that `quench aot` puts under a program.
#[cfg(not(feature = "printer"))]
pub fn emit(_: &Mem, _: W) -> Result<W, String> { Err("this runtime has no printer".into()) }
#[cfg(not(feature = "printer"))]
pub fn image(_: &[u8], _: W, _: W, _: Vec<String>) -> Result<(Vec<u8>, String, String), String> { Err("this runtime has no printer".into()) }

/// An image file. Each part starts on a page boundary, so the loader maps it from the file.
fn file(head: [u64; 10], code: &[u8], made: [(u64, usize); 3]) -> Vec<u8> {
    let mut out = MAGIC.to_vec();
    out.extend(head.iter().flat_map(|n| n.to_le_bytes()));
    for part in [code].into_iter().chain(made.map(bytes_of)) {
        out.resize(out.len().next_multiple_of(PAGE), 0);
        out.extend(part);
    }
    out.resize(out.len().next_multiple_of(PAGE), 0);
    out
}

/// BY lowers SRC, as `lower_for` takes it. WORLD is () for a closed program, `host` for a closed program that builds and runs images, `open` or `typed` for a runtime that programs link to, whose image holds what its definitions made, or (IMPORTS CODE STATICS KEY TEXTS) for a program linked to a runtime, whose texts it uses as its own.
#[cfg(feature = "printer")]
pub fn image(src: &[u8], world: W, by: W, first: Vec<String>) -> Result<(Vec<u8>, String, String), String> {
    let host = super::name(world) == Some("host");
    let base = if !host { CODE_BASE } else if HOST.get() == HOST_BASES[0] { HOST_BASES[1] } else { HOST_BASES[0] };
    let memory = || {
        let m = Mem::at(base + STATICS_AFTER);
        let place = match items(world).into_iter().map(|w| (w, super::int(w))).collect::<Vec<_>>()[..] {
            [(imports, _), (_, Some(code)), (_, Some(statics)), (_, Some(key)), (texts, _)] => { for t in items(texts) { if let Some(at) = super::int(super::car(super::cdr(t))) { m.keep_str(show(super::car(t)).as_bytes(), W::ptr(at as u64)) } } m.static_from(statics as u64); (imports, code as u64, key as u64) }
            _ if host => (W::NIL, base, 0),
            _ => (world, base, 0),
        };
        (m, place)
    };
    let (m, (imports, code_base, key)) = memory();
    let (at, state) = (m.static_next(), m.state_addr());
    drop(m);
    let (_scratch, low) = lower_for(src, state, at, imports, by)?;
    // The image before anything ran, of LOW with the functions of ORDER first.
    let printed = |low: &Lowered, order: &[String]| -> Result<Bare, String> {
        let (m, _) = memory();
        let (mut map, mut rows, mut fns) = (String::new(), Vec::new(), Vec::new());
        let code = crate::clif::image::emit(code_base as usize, |arena| {
            let placed = place(&m, low, arena, std::env::current_exe().ok().filter(|exe| (code_base == base || imports != W::NIL) && exe.ends_with("qx")).map(|exe| exe.with_file_name("qx-fn")), true, order)?;
            let linked = &placed.linked;
            fns = placed.printed.iter().map(|(n, f, _)| (linked.addr(*f), n.clone())).collect();
            map = placed.printed.iter().map(|(n, f, lets)| format!("{:x} {n}\n", linked.addr(*f)) + &linked.runs[*f as usize].iter().map(|(at, op)| match op.split_once('#') { Some((op, k)) => format!("{at:x} {n} {op} {}\n", k.parse::<usize>().ok().and_then(|k| lets.get(k - 1)).map_or("", |s| s)), None => format!("{at:x} {n} {op}\n") }).collect::<String>()).collect();
            rows = low.exports.iter().map(|&row| {
                let row = items(row);
                let addr = |s: String| low.syms.get(&s).ok_or_else(|| format!("clif: no address for {s}"));
                let label = show(row[2]);
                let mut texts: Vec<String> = row.iter().map(|&w| write(w)).collect();
                match show(row[1]).as_str() {
                    "fn" => texts.insert(2, format!("({} {})", addr(format!("fobj:{label}"))?, placed.addr(&label)?)),
                    "helper" => texts.insert(2, placed.addr(&label)?.to_string()),
                    "value" | "pair" => texts.insert(2, addr(format!("g:{label}"))?.to_string()),
                    _ => {}
                }
                Ok(format!("({})", texts.join(" ")))
            }).collect::<Result<Vec<String>, String>>()?;
            Ok([placed.addr("main")?, placed.addr("kq.apply1")?])
        })?;
        let texts = m.texts(at).into_iter().map(|w| format!("({} {})", super::write_text(super::mem::str_bytes(w)), w.payload())).collect::<Vec<_>>().join(" ");
        m.set_st(super::mem::S_CODE, W::uint((code_base + code.len() as u64).next_multiple_of(PAGE as u64)));
        let made = if code_base == base { m.made() } else { [(at, (m.static_next() - at) as usize), (0, 0), (0, 0)] };
        let key = if key == 0 { std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(), (&code, bytes_of(made[0]))) >> 16 } else { key };
        let end = |n: u64| n.next_multiple_of(PAGE as u64) as i64;
        let links = if rows.is_empty() { String::new() } else { format!("(({}) {} {} {} ({texts}))", rows.join(" "), end(code_base + code.len() as u64), end(m.static_next()), key as i64) };
        // Where each literal is: its slot and, if it is an object that lies here, that object.
        let literals = (0..low.data.len()).map(|i| {
            let (own, w) = (at + 8 * (i as u64 + 1), super::mem::get(W::ptr(at), i + 1));
            let there = w.is_ptr() && (at..m.static_next()).contains(&w.payload());
            [own..own + 8, if there { w.payload()..w.payload() + 8 * (super::mem::size_of(w) as u64 + 1) } else { 0..0 }]
        }).collect();
        let file = file(head_of(at, &code, code_base, key, made, 0), &code, made);
        Ok(Bare { file, code, key, fns, literals, map, links })
    };
    let bare = printed(&low, &[])?;
    if host || super::name(world).is_none() { return Ok((bare.file, bare.map, bare.links)) }
    let path = std::env::temp_dir().join(format!("qx-ready-{}-{:?}.img", std::process::id(), std::thread::current().id()));
    // What BARE makes before a program starts, packed with the words that first runs USED first.
    let started = |bare: &Bare, used: Vec<Vec<u8>>| -> Result<Vec<u8>, String> {
        std::fs::write(&path, &bare.file).map_err(|e| e.to_string())?;
        let Done(start, m, _code) = Span::whole(&path.to_string_lossy()).and_then(|span| run_with(Vec::new(), move || run_here(span, |m, _| m.used(&used), |w| w.0)))?;
        let made = at_rest(&m);
        Ok(file(head_of(at, &bare.code, code_base, bare.key, made, start), &bare.code, made))
    };
    let made = started(&bare, Vec::new()).and_then(|whole| {
        if first.is_empty() || uses::NOTES == 0 { return Ok((whole, bare)) }
        std::fs::write(&path, &whole).map_err(|e| e.to_string())?;
        let runs: Vec<Uses> = first.into_iter().enumerate().map(|(i, f)| used_by(&path.to_string_lossy(), f, i, &bare.fns)).collect::<Result<Vec<_>, _>>()?.into_iter().map(|run| run()).collect::<Result<_, _>>()?;
        // What more of the runs call comes first, then what is called earlier.
        let mut calls = std::collections::HashMap::new();
        for n in runs.iter().flat_map(|r| &r.called) { *calls.entry(n.clone()).or_insert(0usize) += 1; }
        let mut seen = std::collections::HashSet::new();
        let mut order: Vec<String> = runs.iter().flat_map(|r| &r.called).filter(|n| seen.insert(*n)).cloned().collect();
        order.sort_by_key(|n| std::cmp::Reverse(calls[n]));
        let low = low.ranked(at, |slots| runs.iter().filter(|r| !slots.clone().flat_map(|i| &bare.literals[i]).any(|l| r.literal(l))).count());
        let near = printed(&low, &order)?;
        Ok((started(&near, runs.into_iter().map(|r| r.heap).collect())?, near))
    });
    let _ = std::fs::remove_file(&path);
    made.map(|(out, bare)| (out, bare.map, bare.links))
}

/// An image before anything ran, and where its functions are.
#[cfg(feature = "printer")]
struct Bare { file: Vec<u8>, code: Vec<u8>, key: u64, fns: Vec<(usize, String)>, literals: Vec<[std::ops::Range<u64>; 2]>, map: String, links: String }

/// What a run used: a bit for each word of the heap and of the literals, and the functions called, in the order they start.
#[cfg(feature = "printer")]
struct Uses { heap: Vec<u8>, literals: Vec<u8>, statics: u64, called: Vec<String> }

#[cfg(feature = "printer")]
impl Uses {
    fn literal(&self, at: &std::ops::Range<u64>) -> bool { at.clone().step_by(8).any(|a| { let i = (a - self.statics) as usize / 8; self.literals[i / 8] >> (i % 8) & 1 != 0 }) }
}

#[cfg(feature = "printer")]
fn head_of(table: u64, code: &[u8], code_base: u64, key: u64, made: [(u64, usize); 3], start: u64) -> [u64; 10] {
    [table, code.len() as u64, made[0].1 as u64, OPS_FINGERPRINT, code_base, made[0].0, key, made[1].1 as u64, made[2].1 as u64, start]
}

/// Starts a run of the program FIRST by the image at PATH, whose functions are FNS, and gives what waits for its end and tells what it used.
/// The run is a process of its own and what it says is dropped. Of every two runs one names the program by its place in the file system and one from the folder it runs in, one of three has an option and one gets it from the environment.
#[cfg(feature = "printer")]
fn used_by<'a>(path: &str, first: String, turn: usize, fns: &'a [(usize, String)]) -> Result<impl FnOnce() -> Result<Uses, String> + use<'a>, String> {
    let span = Span::whole(path)?;
    let h = head(&span)?;
    let (len, literals, statics) = ((h[8] as usize).div_ceil(64), (h[2] as usize).div_ceil(64), h[6]);
    let last = || std::io::Error::last_os_error().to_string();
    let notes = unsafe { libc::mmap(std::ptr::null_mut(), uses::NOTES, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_SHARED | libc::MAP_ANONYMOUS, -1, 0) };
    if notes == libc::MAP_FAILED || len > uses::LITERALS || literals > uses::CALLS - uses::LITERALS { return Err(last()) }
    let none = std::fs::File::options().write(true).open("/dev/null").map_err(|e| e.to_string())?;
    let mut entries: Vec<usize> = fns.iter().map(|f| f.0).collect();
    entries.sort_unstable();
    entries.dedup();
    let run = match unsafe { libc::fork() } {
        -1 => return Err(last()),
        0 => unsafe {
            for fd in [1, 2] { libc::dup2(std::os::fd::AsRawFd::as_raw_fd(&none), fd); }
            uses::note_at(notes as usize, entries);
            // The settings that the one who builds has for Node are not those of a run: a program reads them where they lie.
            unsafe extern "C" { static environ: *const *mut libc::c_char; }
            for at in (0..).map(|i| *environ.add(i)).take_while(|at| !at.is_null()) {
                let text = std::ffi::CStr::from_ptr(at).to_bytes();
                if text.starts_with(b"NODE_") { std::ptr::write_bytes(at, 0, text.len()) }
            }
            let first = std::path::Path::new(&first);
            let here = std::env::current_dir().ok();
            let near = here.as_ref().and_then(|dir| first.strip_prefix(dir).ok()).filter(|_| turn % 2 == 1);
            let mut args = vec![if near.is_some() { "./quench" } else { "quench" }.into(), near.unwrap_or(first).to_string_lossy().into_owned()];
            if turn % 3 == 2 { args.insert(1, "--max-old-space-size=4096".into()) }
            if turn % 3 == 1 { std::env::set_var("NODE_OPTIONS", "--max-old-space-size=4096") }
            let ran = run_alone_after(|m, head| {
                let [(literals, _), (heap, _), _] = m.made();
                seg_guard();
                uses::watch([(heap as usize, (head[8] as usize).next_multiple_of(PAGE)), (literals as usize, (head[2] as usize).next_multiple_of(PAGE))], (head[5] as usize, head[2] as usize), seg_overflow);
            }, span, args, |w| Ok(show(w)));
            libc::_exit(ran.is_err().into())
        },
        run => run,
    };
    Ok(move || {
        let mut status = 0;
        unsafe { libc::waitpid(run, &mut status, 0) };
        let bits = |at: usize, len| bytes_of(((notes as usize + at) as u64, len)).to_vec();
        let (heap, literals) = (bits(0, len), bits(uses::LITERALS, literals));
        let named: std::collections::HashMap<usize, &String> = fns.iter().map(|(at, n)| (*at, n)).collect();
        let called = unsafe { std::slice::from_raw_parts((notes as usize + uses::CALLS) as *const usize, fns.len()) }.iter().filter_map(|at| named.get(at).map(|n| (*n).clone())).collect();
        unsafe { libc::munmap(notes, uses::NOTES) };
        if status == 0 { Ok(Uses { heap, literals, statics, called }) } else { Err(format!("the first run ended with {status}")) }
    })
}

/// What the program that filled M made, once it has ended: the image's next run starts from it.
fn at_rest(m: &Mem) -> [(u64, usize); 3] {
    // The log of changed old objects is not in the file, so a program's first collection visits everything.
    m.set_st(super::mem::S_MINORS, W::uint(0));
    // Nothing runs here, so no root is held: the state still has the top of the deepest call that allocated last.
    m.set_st(super::mem::S_REGS_TOP, W::uint(m.st(super::mem::S_REGS_LO).payload() + 8));
    m.set_st(super::mem::S_START, W::uint(m.st(super::mem::S_CURSOR).payload().next_multiple_of(1 << super::mem::LINE_SHIFT)));
    m.made()
}

/// The runtime IMAGE again, holding what it holds after it ran with ARGS, which gives what its programs start with. Its code and its statics stay in their places, so a program linked to it fits both.
pub fn again(image: Span, args: Vec<String>) -> Result<Vec<u8>, String> {
    let was = head(&image)?;
    let (code_at, _, _) = parts_of(&was, image.len).ok_or("not a native image")?;
    let code = image.read(code_at as usize, was[2] as usize).map_err(|e| e.to_string())?;
    let Done(start, m, _code) = run_with(args, move || run_here(image, |_, _| (), value))?;
    let made = at_rest(&m);
    if made[0].1.next_multiple_of(PAGE) != (was[3] as usize).next_multiple_of(PAGE) { return Err("the runtime made statics where its programs have theirs".into()) }
    let mut now: [u64; HEAD / 8 - 1] = std::array::from_fn(|i| was[i + 1]);
    (now[2], now[7], now[8], now[9]) = (made[0].1 as u64, made[1].1 as u64, made[2].1 as u64, start);
    Ok(file(now, &code, made))
}

fn bytes_of((at, n): (u64, usize)) -> &'static [u8] { if n == 0 { &[] } else { unsafe { std::slice::from_raw_parts(at as *const u8, n) } } }

/// What a program evaluated to, with the memory and the code it needs.
struct Done(u64, Mem, crate::clif::image::Executable);
unsafe impl Send for Done {}

const STACK_BYTES: usize = 1 << 32;

pub fn run_file(path: &str, args: Vec<String>, say: fn(W) -> Result<String, String>) -> Result<String, String> { run_image(Span::whole(path)?, args, say) }

/// What starts this program again, also when a build has put another file at its path.
pub fn own_exe() -> Result<String, String> { if cfg!(target_os = "linux") { Ok("/proc/self/exe".into()) } else { std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).map_err(|e| e.to_string()) } }

/// Runs IMAGE and gives its value as SAY makes it a text.
pub fn run_image(image: Span, args: Vec<String>, say: fn(W) -> Result<String, String>) -> Result<String, String> {
    let done = run_with(args, move || run_here(image, |_, _| (), value))?;
    say(W(done.0))
}

/// Runs IMAGE as this process's one program: like run_image, but on this thread, because starting another takes longer than starting a program.
pub fn run_alone(image: Span, args: Vec<String>, say: fn(W) -> Result<String, String>) -> Result<String, String> { run_alone_after(|_, _| (), image, args, say) }

fn run_alone_after<B: FnOnce(&Mem, &[u64; HEAD / 8])>(before: B, image: Span, args: Vec<String>, say: fn(W) -> Result<String, String>) -> Result<String, String> {
    struct Call<B>(Option<(B, Span, fn(W) -> Result<String, String>)>, Result<String, String>);
    extern "C" fn body<B: FnOnce(&Mem, &[u64; HEAD / 8])>(call: &mut Call<B>) { if let Some((before, image, say)) = call.0.take() { call.1 = run_here(image, before, value).and_then(|done| say(W(done.0))) } }
    let bytes = STACK_BYTES.min(super::mem::room() as usize) & !(SEG_PAGE - 1);
    let low = unsafe { libc::mmap(std::ptr::null_mut(), bytes, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0) };
    if low == libc::MAP_FAILED || unsafe { libc::mprotect(low, SEG_PAGE, libc::PROT_NONE) } != 0 { return Err(std::io::Error::last_os_error().to_string()) }
    super::sys::set_args(args);
    let mut call = Call(Some((before, image, say)), Err(String::new()));
    unsafe { on_stack(low as u64 + bytes as u64, body, &mut call) };
    call.1
}

/// Calls BODY with CALL on the stack that ends at TOP.
#[unsafe(naked)]
unsafe extern "C" fn on_stack<T>(top: u64, body: extern "C" fn(&mut T), call: &mut T) {
    #[cfg(target_arch = "x86_64")]
    core::arch::naked_asm!("push rbp", "mov rbp, rsp", "mov rsp, rdi", "mov rdi, rdx", "call rsi", "mov rsp, rbp", "pop rbp", "ret");
    #[cfg(target_arch = "aarch64")]
    core::arch::naked_asm!("stp x29, x30, [sp, #-16]!", "mov x29, sp", "mov sp, x0", "mov x0, x2", "blr x1", "mov sp, x29", "ldp x29, x30, [sp], #16", "ret");
}

fn value(w: W) -> u64 { if is_fn(w) { apply1(w.0, W::NIL.0) } else { w.0 } }

fn is_fn(w: W) -> bool { w.is_ptr() && super::mem::kind_of(w) == super::mem::K_CLO }

fn run_with(args: Vec<String>, run: impl FnOnce() -> Result<Done, String> + Send + 'static) -> Result<Done, String> {
    let run = std::thread::Builder::new()
        .stack_size(STACK_BYTES.min(super::mem::room() as usize))
        .spawn(move || { super::sys::set_args(args); run() })
        .map_err(|e| e.to_string())?;
    run.join().map_err(|_| "clif: the run panicked".to_string())?
}

pub const OPS_FINGERPRINT: u64 = {
    const fn fold(mut h: u64, name: &str) -> u64 { let mut i = 0; while i < name.len() { h = h.wrapping_mul(31) ^ name.as_bytes()[i] as u64; i += 1 } h }
    // Frozen values and generated instructions both depend on the VM layout.
    let (mut h, mut i) = (fold(u64::from_le_bytes(*MAGIC), super::mem::LAYOUT), 0);
    while i < super::ops::OPS.len() + SHIMS.len() { h = fold(h, if i < super::ops::OPS.len() { super::ops::OPS[i].0 } else { SHIMS[i - super::ops::OPS.len()].0 }); i += 1 }
    fold(fold(h, super::LAYOUT), include_str!("../../qc/kernel/ops.qc"))
};

/// The header words of an image.
#[inline(always)]
fn head(span: &Span) -> Result<[u64; HEAD / 8], String> {
    span.words().ok().filter(|b: &[u64; HEAD / 8]| b[0] == u64::from_le_bytes(*MAGIC)).ok_or_else(|| "not a native image".into())
}

/// Where the code and the statics of an image of LEN bytes start, and where it ends.
#[inline(always)]
fn parts_of(head: &[u64; HEAD / 8], len: u64) -> Option<(u64, u64, u64)> {
    if [head[2], head[3], head[8], head[9]].iter().any(|&n| n > len) { return None }
    let pages = |n: u64| n.next_multiple_of(PAGE as u64);
    let code_at = pages(HEAD as u64);
    let st_at = code_at + pages(head[2]);
    let end = st_at + pages(head[3]) + pages(head[8]) + pages(head[9]);
    (end <= len).then_some((code_at, st_at, end))
}

/// What follows an image in its file. The file stays open as long as the program runs: `run_here` holds it.
#[derive(Clone, Copy)]
struct Rest { fd: std::os::fd::RawFd, at: u64, len: u64, following: Projection }

impl Rest {
    /// What is left of SPAN from AT on, if anything is there.
    fn of(span: &Span, at: u64) -> Option<Rest> { (at < span.len).then(|| Rest { fd: std::os::fd::AsRawFd::as_raw_fd(&span.file), at: span.at + at, len: span.len - at, following: span.following }) }
    fn span(self) -> std::mem::ManuallyDrop<Span> { std::mem::ManuallyDrop::new(Span { file: unsafe { std::os::fd::FromRawFd::from_raw_fd(self.fd) }, at: self.at, len: self.len, following: self.following }) }
}

/// Maps an image over its addresses and tells it where the host is. A runtime brings the memory it starts; a linked program joins the running one, and its key names the runtime it belongs to and, added to it, the STEP that was proved: 1 a program (P1), 2 the runtime's compiler (P2).
fn map_in(span: &Span, head: &[u64; HEAD / 8], runtime: Option<&mut Mem>, step: u64) -> Result<crate::clif::image::Executable, String> {
    let word = |i: usize| head[i];
    let (table, code_len, statics_len) = (word(1), word(2), word(3));
    if word(4) != OPS_FINGERPRINT {
        return Err("the image was built for another quench".into());
    }
    if runtime.is_none() && (KEY.get() + step != head[7] || RUNTIME_BASES.contains(&head[5])) { return Err(OTHER_RUNTIME.into()) }
    let Some((code_at, st_at, end)) = parts_of(head, span.len) else { return Err("not a native image".into()) };
    if runtime.is_some() {
        TABLE.set(table);
        KEY.set(head[7]);
        REST.set(Rest::of(span, end));
    }
    let arena = pages::Arena::file(head[5] as usize, &span.file, span.at + code_at, code_len as usize).map_err(|e| e.to_string())?;
    if let Some(m) = runtime {
        m.map_made(&span.file, span.at + st_at, [statics_len as usize, head[8] as usize, head[9] as usize])?;
    } else {
        mem().set_st(super::mem::S_CODE, W::uint((head[5] + code_len).next_multiple_of(PAGE as u64)));
        crate::clif::pages::map_file(head[6] as usize, &span.file, span.at + st_at, (statics_len as usize).next_multiple_of(PAGE), true).map_err(|e| e.to_string())?;
        mem().static_from((head[6] + statics_len).next_multiple_of(PAGE as u64));
    }
    unsafe { crate::clif::image::start(arena, SHIMS[..SHIMS.len() - 1].iter().map(|s| s.1 as usize)) }
}

const OTHER_RUNTIME: &str = "the program was linked to another runtime";

/// Runs the image of SPAN, after BEFORE has seen its memory and its head. What qx counts is what runs under this name.
#[inline(never)]
fn run_here(span: Span, before: impl FnOnce(&Mem, &[u64; HEAD / 8]), finish: fn(W) -> u64) -> Result<Done, String> {
    let head = head(&span)?;
    if !RUNTIME_BASES.contains(&head[5]) { return Err(OTHER_RUNTIME.into()) }
    HOST.set(head[5]);
    let mut m = Mem::reserved(head[5] + STATICS_AFTER);
    let code = map_in(&span, &head, Some(&mut m), 0)?;
    APPLY1.set(code.entry(1));
    MEM.set(&m);
    before(&m, &head);
    let w = finish(match head[10] { 0 => enter(code.entry(0)), start => W(start) });
    MEM.set(std::ptr::null());
    Ok(Done(w, m, code))
}

/// Maps a program that was linked to the running image and returns what it evaluates to: the image file at PATH, or the image that follows the running one (no path) or follows that (`+`), if there is one. A pack's image is mapped at most once.
pub fn link(path: &str) -> Result<W, String> {
    match (path, REST.get()) {
        ("" | "+", None) => Ok(W::NIL),
        ("", Some(rest)) => { let span = rest.span(); linked(&span, span.following) },
        ("+", Some(rest)) => {
            let first = rest.span();
            let (_, _, end) = parts_of(&head(&first)?, first.len).ok_or("not a native image")?;
            Rest::of(&first, end).map_or(Ok(W::NIL), |next| linked(&next.span(), Projection::Compiler))
        }
        _ => linked(&Span::whole(path)?, Projection::Program),
    }
}

fn linked(span: &Span, step: Projection) -> Result<W, String> {
    let code = std::mem::ManuallyDrop::new(map_in(span, &head(span)?, None, step as u64)?);
    Ok(enter(code.entry(0)))
}

/// Runs the code of a program from its entry on.
pub fn enter(main: usize) -> W { W(unsafe { std::mem::transmute::<usize, extern "C" fn() -> u64>(main) }()) }

// A program's stack and its roots together stay under 75 MB, however deep it calls.
const SEG_STACK: usize = 56 << 20;
const SEG_REGS: usize = 8 << 20;
const SEG_PAGE: usize = 64 << 10;
const SEG_ROOM: usize = 64 << 10;
const SEG_BYTES: usize = SEG_PAGE + SEG_REGS + SEG_PAGE + SEG_STACK;
// What a segment really touches: its top frame, its first roots page and the stack pages a body uses.
const SEG_TOUCH: u64 = super::mem::layout("SEG-TOUCH");

struct Seg { base: usize, sp: u64, parent_sp: u64, parent: (W, W), regs: (W, W), f: u64, out: Option<(u64, u64)>, k: u64, gcs: u64, queued: bool, marks: *const Mark, under: Option<usize> }

// All segment state of this thread in one record, reached without a borrow: a QC call made while
// it is in use may switch segments, so no access lives across apply1 or seg_switch.
// FREE and CUR are chains through `under`, and MARKS one through the frames that made the marks, so a run allocates no list for them.
struct Segs { all: Vec<Seg>, free: Option<usize>, cur: Option<usize>, swept: u64, susp: Vec<usize>, marks: *const Mark, room: Option<usize>, tight: u64 }
thread_local! { static SEGS: std::cell::UnsafeCell<Segs> = const { std::cell::UnsafeCell::new(Segs { all: Vec::new(), free: None, cur: None, swept: 0, susp: Vec::new(), marks: std::ptr::null(), room: None, tight: 0 }) }; }
#[allow(clippy::mut_from_ref)]
fn segs() -> &'static mut Segs { SEGS.with(|s| unsafe { &mut *s.get() }) }

#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
unsafe extern "C" fn seg_switch(save: *mut u64, to: u64, v: u64) -> u64 {
    core::arch::naked_asm!(
        "push rbp", "push rbx", "push r12", "push r13", "push r14", "push r15",
        "mov [rdi], rsp", "test rsi, rsi", "jz 3f", "mov rsp, rsi",
        "2:", "pop r15", "pop r14", "pop r13", "pop r12", "pop rbx", "pop rbp",
        "mov rax, rdx", "ret",
        "3:", "sub rsp, 8", "mov rdi, rdx", "call {body}", "add rsp, 8", "mov rdx, rax", "jmp 2b", body = sym mark_body)
}

#[cfg(target_arch = "aarch64")]
#[unsafe(naked)]
unsafe extern "C" fn seg_switch(save: *mut u64, to: u64, v: u64) -> u64 {
    core::arch::naked_asm!(
        "sub sp, sp, #160", "stp x19, x20, [sp, #0]", "stp x21, x22, [sp, #16]", "stp x23, x24, [sp, #32]", "stp x25, x26, [sp, #48]",
        "stp x27, x28, [sp, #64]", "stp x29, x30, [sp, #80]", "stp d8, d9, [sp, #96]", "stp d10, d11, [sp, #112]", "stp d12, d13, [sp, #128]", "stp d14, d15, [sp, #144]",
        "mov x9, sp", "str x9, [x0]", "cbz x1, 3f", "mov sp, x1",
        "2:", "ldp x19, x20, [sp, #0]", "ldp x21, x22, [sp, #16]", "ldp x23, x24, [sp, #32]", "ldp x25, x26, [sp, #48]",
        "ldp x27, x28, [sp, #64]", "ldp x29, x30, [sp, #80]", "ldp d8, d9, [sp, #96]", "ldp d10, d11, [sp, #112]", "ldp d12, d13, [sp, #128]", "ldp d14, d15, [sp, #144]",
        "add sp, sp, #160", "mov x0, x2", "ret",
        "3:", "mov x0, x2", "bl {body}", "mov x2, x0", "b 2b", body = sym mark_body)
}

// A mark: where an open %seg-mark saved its stack pointer, and its roots top, whose slot holds the reader value
// it replaced (a root, so a collection keeps it current). MARKS holds the running segment's marks; seg_enter
// swaps them with the entered segment's own.
struct Mark { sp: u64, top: W, under: *const Mark }

fn mark_last() -> Option<&'static Mark> { unsafe { segs().marks.as_ref() } }

fn mark_pop() -> Option<&'static Mark> { mark_last().inspect(|m| segs().marks = m.under) }

fn reader_slot() -> *mut u64 { mem().st(super::mem::S_REGS_LO).payload() as *mut u64 }

fn mark_close(m: &Mark) {
    unsafe { *reader_slot() = *(m.top.payload() as *const u64) };
    mem().set_st(super::mem::S_REGS_TOP, m.top);
}

extern "C" fn mark_body(f: u64) -> u64 {
    let r = apply1(f, W::NIL.0);
    mark_close(mark_pop().unwrap());
    r
}

pub fn seg_mark(v: W, f: W) -> W {
    let top = mem().st(super::mem::S_REGS_TOP);
    unsafe { *(top.payload() as *mut u64) = *reader_slot(); *reader_slot() = v.0 };
    mem().set_st(super::mem::S_REGS_TOP, W::uint(top.payload() + 8));
    let mut mark = Mark { sp: 0, top, under: segs().marks };
    segs().marks = &raw const mark;
    W(unsafe { seg_switch(&raw mut mark.sp, 0, f.0) })
}

#[cfg(target_arch = "x86_64")]
const SEG_FRAME: (usize, usize) = (64, 48);
#[cfg(target_arch = "aarch64")]
const SEG_FRAME: (usize, usize) = (160, 88);

fn seg_with<R>(id: usize, f: impl FnOnce(&mut Seg) -> R) -> R { f(&mut segs().all[id]) }
fn seg_cur() -> usize { segs().cur.unwrap_or_else(|| die("shift outside reset")) }
fn apply1(f: u64, x: u64) -> u64 {
    let apply: extern "C" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(APPLY1.get()) };
    apply(f, x)
}

extern "C" fn seg_main() -> ! {
    let id = seg_cur();
    let r = apply1(seg_with(id, |s| s.f), W::NIL.0);
    seg_leave(id, r)
}

fn seg_leave(id: usize, r: u64) -> ! {
    unsafe { seg_switch(&mut 0u64, seg_with(id, |s| s.parent_sp), r) };
    die("a finished segment was resumed")
}

// A suspended segment (k != 0) whose continuation block was not marked by a collection after it suspended is dead: nothing can resume it.
fn seg_sweep() {
    let gcs = mem().st(super::mem::S_GCS).payload();
    let st = segs();
    if st.swept == gcs { return }
    st.swept = gcs;
    let epoch = mem().st(super::mem::S_EPOCH).payload();
    let Segs { all, free, susp, .. } = st;
    susp.retain(|&id| {
        let seg = &mut all[id];
        let dead = seg.k == 0 || (seg.gcs < gcs && super::mem::get(W(seg.k), 0).payload() >> super::mem::HDR_MARK_SHIFT != epoch);
        if dead { if seg.k != 0 { seg.k = 0; seg.under = free.replace(id) } seg.queued = false }
        !dead
    });
}

// A segment counts as allocated from its start until it ends by itself, so dropped ones bring the next collection nearer whether they were new or used again.
fn seg_spent(change: impl FnOnce(u64, u64) -> u64) { mem().set_st(super::mem::S_SPENT, W::uint(change(mem().st(super::mem::S_SPENT).payload(), SEG_TOUCH))) }

// With no address space left for a stack, everything is collected once: the stacks of dead continuations are used again.
#[inline(always)]
fn seg_new(f: u64) -> Result<usize, Fault> {
    seg_spent(u64::saturating_add);
    let st = segs();
    if st.free.is_none() && !st.susp.is_empty() { seg_sweep() }
    let id = if let Some(id) = st.free { st.free = st.all[id].under; seg_with(id, |s| { seg_init(s, f); s.marks = std::ptr::null() }); id } else {
        // Linux gives a process 65,530 mappings and a segment takes 4: past 16,000 segments the rest are for malloc and for the error itself.
        let p = if st.all.len() >= 16_000 { libc::MAP_FAILED } else { unsafe { libc::mmap(std::ptr::null_mut(), SEG_BYTES, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0) } };
        if p == libc::MAP_FAILED {
            let next = mem().st(super::mem::S_GCS).payload() + 1;
            if st.tight < next {
                st.tight = next + 1;
                mem().set_st(super::mem::S_MINORS, W::uint(0));
                mem().set_st(super::mem::S_SPENT, mem().st(super::mem::S_BUDGET));
                return Err(Fault::Refill(SEG_TOUCH));
            }
            let h = mem().st(super::mem::S_OVERFLOW);
            if mem().is(h, super::mem::K_CLO) { apply1(h.0, W::NIL.0); }
            die("cannot map a stack segment")
        }
        unsafe { libc::mprotect(p, SEG_PAGE, libc::PROT_NONE); libc::mprotect(p.cast::<u8>().add(SEG_PAGE + SEG_REGS).cast(), SEG_PAGE, libc::PROT_NONE) };
        let mut seg = Seg { base: p as usize, sp: 0, parent_sp: 0, parent: (W::NIL, W::NIL), regs: (W::NIL, W::NIL), f: 0, out: None, k: 0, gcs: 0, queued: false, marks: std::ptr::null(), under: None };
        seg_init(&mut seg, f);
        st.all.push(seg);
        st.all.len() - 1
    };
    Ok(id)
}

// A frame below top that seg_switch enters by returning into seg_main.
fn seg_frame(top: u64) -> u64 {
    let sp = top - SEG_FRAME.0 as u64;
    unsafe { std::ptr::write_bytes(sp as *mut u8, 0, SEG_FRAME.0); *((sp + SEG_FRAME.1 as u64) as *mut u64) = seg_main as *const () as u64 };
    sp
}

fn seg_init(s: &mut Seg, f: u64) {
    let sp = seg_frame(((s.base + SEG_BYTES) & !15) as u64);
    let r = (s.base + SEG_PAGE + 16) as u64;
    (s.sp, s.regs, s.f, s.out) = (sp as u64, (W::uint(r), W::uint(r + 8)), f, None);
}

/// Opens the upper three quarters of the guard below a stack for a collection, or closes them again.
fn room_open(stack: Option<usize>) {
    let (at, prot) = match (stack, segs().room) { (Some(at), _) => (at, libc::PROT_READ | libc::PROT_WRITE), (None, Some(at)) => (at, libc::PROT_NONE), _ => return };
    unsafe { libc::mprotect((at + SEG_PAGE / 4) as *mut libc::c_void, SEG_PAGE / 4 * 3, prot) };
    segs().room = stack;
}

extern "C" fn seg_overflow(_: libc::c_int, info: *mut libc::siginfo_t, _: *mut libc::c_void) {
    let addr = unsafe { (*info).si_addr() } as usize;
    let id = segs().cur;
    let h = mem().st(super::mem::S_OVERFLOW);
    let Some(id) = id.filter(|&i| (segs().all[i].base..segs().all[i].base + 2 * SEG_PAGE + SEG_REGS).contains(&addr)) else { die(&format!("segmentation fault at {addr:x}")) };
    if !mem().is(h, super::mem::K_CLO) { die("stack overflow") }
    // A collection that began at the end of the stack finishes in the guard's room: no handler ever sees a heap in the middle of one.
    let stack = seg_with(id, |s| s.base + SEG_PAGE + SEG_REGS);
    if mem().st(super::mem::S_IN_REFILL).payload() == 1 && segs().room.is_none() && addr >= stack + SEG_PAGE / 4 { return room_open(Some(stack)) }
    room_open(None);
    // With a mark open, the frames above it are gone: the handler runs just below the mark and its raise exits to it.
    // A mark too near the end of the stack or of the roots could not hold the handler: it is closed and the next one takes the error.
    // So is a mark whose own switch overflowed before it saved its stack pointer (still 0).
    let (lo, hi) = seg_with(id, |s| (s.base + 2 * SEG_PAGE + SEG_REGS, s.base + SEG_PAGE + SEG_REGS));
    let room = |m: &Mark| (m.sp as usize).checked_sub(lo).is_some_and(|n| n >= SEG_ROOM) && hi - m.top.payload() as usize >= SEG_ROOM / 8;
    while let Some(m) = mark_last().filter(|m| !room(m)) { mark_pop(); mark_close(m) }
    if let Some(&Mark { sp, top, .. }) = mark_last() {
        mem().set_st(super::mem::S_REGS_TOP, W::uint(top.payload() + 8));
        let sp = seg_frame((sp - 256) & !15);
        seg_with(id, |s| s.f = h.0);
        unsafe { seg_switch(&mut 0u64, sp, 0) };
    }
    // The segment's own `marks` are its parent's while it runs: they stay.
    seg_with(id, |s| seg_init(s, h.0));
    // The overflowed body is gone: give back the pages it touched. The top frame seg_init wrote and the
    // parent chain at the start of the roots range must stay.
    let (base, top, to) = seg_with(id, |s| (s.base, s.regs.1, s.sp));
    unsafe {
        let stack = base + 2 * SEG_PAGE + SEG_REGS;
        libc::madvise(stack as *mut libc::c_void, base + SEG_BYTES - SEG_PAGE - stack, libc::MADV_DONTNEED);
        let roots = base + SEG_PAGE + 4096;
        libc::madvise(roots as *mut libc::c_void, base + SEG_PAGE + SEG_REGS - roots, libc::MADV_DONTNEED);
    }
    mem().set_st(super::mem::S_REGS_TOP, top);
    unsafe { seg_switch(&mut 0u64, to, 0) };
}

fn seg_guard() {
    thread_local! { static ON: Cell<bool> = const { Cell::new(false) }; }
    if ON.replace(true) { return }
    unsafe {
        let alt = libc::mmap(std::ptr::null_mut(), 1 << 16, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS, -1, 0);
        libc::sigaltstack(&libc::stack_t { ss_sp: alt, ss_flags: 0, ss_size: 1 << 16 }, std::ptr::null_mut());
        let mut sa: libc::sigaction = std::mem::zeroed();
        sa.sa_sigaction = seg_overflow as *const () as usize;
        sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_NODEFER;
        libc::sigaction(libc::SIGSEGV, &sa, std::ptr::null_mut());
    }
}

fn seg_enter(id: usize, v: u64) -> u64 {
    let m = mem();
    let parent = (m.st(super::mem::S_REGS_LO), m.st(super::mem::S_REGS_TOP));
    let st = segs();
    let s = &mut st.all[id];
    s.parent = parent;
    let (lo, top) = s.regs;
    unsafe { *((lo.payload() - 16) as *mut u64) = parent.0.0; *((lo.payload() - 8) as *mut u64) = parent.1.0 };
    m.set_st(super::mem::S_REGS_LO, W(lo.payload()));
    m.set_st(super::mem::S_REGS_TOP, top);
    s.under = st.cur.replace(id);
    std::mem::swap(&mut st.marks, &mut s.marks);
    let (save, to) = (&raw mut s.parent_sp, s.sp);
    let r = unsafe { seg_switch(save, to, v) };
    let st = segs();
    std::mem::swap(&mut st.marks, &mut st.all[id].marks);
    st.cur = st.all[id].under;
    m.set_st(super::mem::S_REGS_LO, parent.0);
    m.set_st(super::mem::S_REGS_TOP, parent.1);
    match seg_with(id, |s| s.out.take()) {
        Some((g, k)) => apply1(g, k),
        None => { let st = segs(); st.all[id].under = st.free.replace(id); seg_spent(u64::saturating_sub); r }
    }
}

pub fn seg_run(f: W) -> Result<W, Fault> { seg_bind(seg_ask(), f) }

pub fn seg_ask() -> W { W(unsafe { *(mem().st(super::mem::S_REGS_LO).payload() as *const u64) }) }

pub fn seg_bind(v: W, f: W) -> Result<W, Fault> {
    seg_guard();
    let id = seg_new(f.0)?;
    unsafe { *(seg_with(id, |s| s.regs.0).payload() as *mut u64) = v.0 };
    Ok(W(seg_enter(id, 0)))
}

// An exit gives g's value to the innermost mark of the running segment; with none it leaves the segment with it.
pub fn seg_exit(g: W) -> ! {
    let r = apply1(g.0, W::NIL.0);
    let Some(m) = mark_pop() else { seg_leave(seg_cur(), r) };
    mark_close(m);
    unsafe { seg_switch(&mut 0u64, m.sp, r) };
    unreachable!()
}

pub fn seg_suspend(m: &Mem, g: W) -> Result<W, Fault> {
    let id = seg_cur();
    let regs = (m.st(super::mem::S_REGS_LO), m.st(super::mem::S_REGS_TOP));
    let k = m.alloc(super::mem::K_KONT, 3)?;
    super::mem::set(k, 1, regs.0);
    super::mem::set(k, 2, regs.1);
    super::mem::set(k, 3, W::uint(id as u64));
    let gcs = m.st(super::mem::S_GCS).payload();
    let (save, to, queued) = seg_with(id, |s| { s.regs = regs; s.out = Some((g.0, k.0)); s.k = k.0; s.gcs = gcs; (&mut s.sp as *mut u64, s.parent_sp, std::mem::replace(&mut s.queued, true)) });
    if !queued { segs().susp.push(id) }
    Ok(W(unsafe { seg_switch(save, to, 0) }))
}

pub extern "C" fn seg_resume(k: W, v: W) -> W {
    let id = super::mem::get(k, 3).payload() as usize;
    if id >= segs().all.len() { die("a continuation was resumed twice") }
    seg_with(id, |s| s.k = 0);
    super::mem::set(k, 2, super::mem::get(k, 1));
    super::mem::set(k, 3, W::uint(u64::MAX >> 20));
    W(seg_enter(id, v.0))
}
