
use std::cell::Cell;

use super::image::{Span, View};
use super::mem::{Fault, Mem, STATE_WORDS, W};
use super::sys::items;
use super::{LAYOUT, Value, lift, show_w, source};
use crate::clif::{code, print};

thread_local! {
    static MEM: Cell<*const Mem> = const { Cell::new(std::ptr::null()) };
    static TABLE: Cell<u64> = const { Cell::new(0) };
    static OPS: std::cell::RefCell<Vec<u16>> = const { std::cell::RefCell::new(Vec::new()) };
    static APPLY1: Cell<usize> = const { Cell::new(0) };
    static CODE_NEXT: Cell<usize> = const { Cell::new(0) };
    static REST: Cell<Option<Span>> = const { Cell::new(None) };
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

fn fault_text(code: u64, w: W) -> String {
    match code & 15 {
        1 => format!("expected an int, got {}", show_w(w)),
        2 => format!("expected a float, got {}", show_w(w)),
        3 => format!("expected a heap block, got {}", show_w(w)),
        4 => "block index out of range".into(),
        5 => "division by zero".into(),
        6 => format!("expected a pair, got {}", show_w(w)),
        7 => format!("cannot apply {} to {} operands", show_w(w), code >> 4),
        8 => format!("unbound {}", show_w(datum(w.0))),
        9 => "the heap reserve is spent".into(),
        _ => "fault".into(),
    }
}

extern "C" fn kq_fault(code: u64, w: u64) {
    die(&fault_text(code, W(w)))
}

extern "C" fn kq_unbox64(w: u64) -> i64 {
    mem().int(W(w)).unwrap_or_else(|| die(&fault_text(1, W(w))))
}

extern "C" fn kq_box64(i: i64) -> u64 {
    mem().set_st(super::mem::S_QUIET, W::uint(1));
    let w = retry(|m| m.mk_int(i)).0;
    mem().set_st(super::mem::S_QUIET, W::uint(0));
    w
}

fn datum(a: u64) -> W {
    W(unsafe { *(a as *const u64) })
}

extern "C" fn kq_alloc(bytes: u64) -> u64 {
    retry(|m| m.alloc(super::mem::K_BLOCK, bytes as usize / 8 - 1)).payload()
}

fn retry(f: impl Fn(&Mem) -> Result<W, Fault>) -> W {
    loop {
        match f(mem()) {
            Ok(w) => return w,
            Err(Fault::Error(e)) => die(&e),
            Err(Fault::Refill(bytes)) => {
                let refill = mem().st(super::mem::S_REFILL);
                let apply: extern "C" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(APPLY1.get()) };
                apply(refill.0, W::uint(bytes).0);
                if mem().st(super::mem::S_IN_REFILL).payload() != 0 {
                    die(&fault_text(9, W::NIL));
                }
            }
        }
    }
}

fn op(name: u64, args: &[u64]) -> u64 {
    let i = match OPS.with(|o| o.borrow()[((name - TABLE.get()) / 8 - 1) as usize]) { 0 => die(&format!("unknown op {}", show_w(datum(name)))), k => k as usize - 1 };
    let f = super::ops::OPS[i].2;
    let args: &[W] = unsafe { std::slice::from_raw_parts(args.as_ptr().cast(), super::ops::OPS[i].1) };
    retry(|m| f(m, args)).0
}

extern "C" fn kq_op(name: u64, a: u64, b: u64, c: u64) -> u64 {
    op(name, &[a, b, c])
}

fn shims() -> Vec<(String, usize)> {
    let fns: &[(&str, usize)] = &[
        ("kq_fault", kq_fault as *const () as usize),
        ("kq_unbox64", kq_unbox64 as *const () as usize),
        ("kq_box64", kq_box64 as *const () as usize),
        ("kq_alloc", kq_alloc as *const () as usize),
        ("kq_op0", kq_op as *const () as usize),
        ("kq_op1", kq_op as *const () as usize),
        ("kq_op2", kq_op as *const () as usize),
        ("kq_op3", kq_op as *const () as usize),
    ];
    fns.iter().map(|&(n, a)| (n.to_string(), a)).collect()
}

fn layout_defines() -> Result<String, String> {
    let mut out = String::new();
    for bind in super::read::read_all(LAYOUT.as_bytes())? {
        let Value::Pair(p) = &bind else { return Err(format!("layout: {}", super::write(&bind))) };
        let Value::Pair(v) = &p.1 else { return Err(format!("layout: {}", super::write(&bind))) };
        out.push_str(&format!("(define ({}) {})\n", super::write(&p.0), super::write(&v.0)));
    }
    Ok(out)
}

fn lowering() -> Result<String, String> {
    Ok(format!("(let ((expand {}\n)) (expand (quote ({}\n{}\n))))", source("qc/kernel/surface.qc")?, layout_defines()?, super::files("printer")?.iter().map(|f| source(f)).collect::<Result<String, _>>()?))
}

struct Lowered { data: Vec<Value>, codes: Vec<(usize, String)>, syms: std::collections::HashMap<String, usize>, unit: Value, exports: Vec<Value> }

fn lower_for(src: &[u8], state: u64, table: u64, world: &Value) -> Result<Lowered, String> {
    let whole = if let Value::Pair(_) = world { std::str::from_utf8(src).map_err(|e| e.to_string())?.to_string() } else { whole_program(src)? };
    let whole = if let Value::Nil = world { whole } else { format!("(world {} {whole}\n)", super::write(world)) };
    let out = match lowerer()? {
        Some(image) => lower_native(&image, &whole, state, table)?,
        None => super::run_source(format!("(let ((lower {})) (lower (quote {whole}\n) {state} {table} \"\"))", super::text(&super::run_source(lowering()?.as_bytes())?)).as_bytes())?,
    };
    decode(&out)
}

fn whole_program(src: &[u8]) -> Result<String, String> {
    let program = std::str::from_utf8(src).map_err(|e| e.to_string())?;
    let whole = super::prelude()?.iter().fold(program.to_string(), |body, part| format!("(let ({part})\n{body}\n)"));
    let code = super::read::read_all(whole.as_bytes())?;
    let [whole] = code.as_slice() else { return Err("a program is one expression".into()) };
    Ok(super::write(whole))
}

/// Names a host image by its source and the lowerer that prints it.
pub fn host_key(src: &str) -> Result<u64, String> {
    Ok(std::hash::BuildHasher::hash_one(&super::Fixed::default(), (src, lowerer()?)))
}

/// The lowerer image of the current printer, printed by the newest lowerer this quench made
/// before (the walker prints only the first), so a printer edit relowers what it changed.
fn lowerer() -> Result<Option<std::path::PathBuf>, String> {
    thread_local! { static MAKING: std::cell::RefCell<Option<Option<std::path::PathBuf>>> = const { std::cell::RefCell::new(None) }; }
    if let Some(by) = MAKING.with_borrow(|m| m.clone()) { return Ok(by) }
    let expansion = lowering()?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let made_by = format!("qx-lower.{:08x}-", std::hash::BuildHasher::hash_one(&super::Fixed::default(), std::fs::metadata(&exe).and_then(|m| m.modified()).ok()) as u32);
    let path = exe.with_file_name(format!("{made_by}{:016x}.img", std::hash::BuildHasher::hash_one(&super::Fixed::default(), (&expansion, super::prelude()?))));
    if !path.exists() {
        let dir = std::fs::read_dir(exe.with_file_name("")).map_err(|e| e.to_string())?;
        let by = dir.flatten().filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(&made_by) && n.ends_with(".img")))
            .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok()).map(|e| e.path());
        let text = super::text(&super::run_source(expansion.as_bytes())?);
        let arg = |i: usize| format!("(%car {})", (0..i).fold("(%cdr (%sys-args))".to_string(), |a, _| format!("(%cdr {a})")));
        let program = format!("(let ((lower {text}) (room (heap-budget! 268435456))) (%sys-write {} (%sys-show (%cons (quote quote) (%cons (lower (%car (%sys-parse (%sys-read {}))) (%car (%sys-parse {})) (%car (%sys-parse {})) (%car (%sys-args))) (quote ()))))))", arg(3), arg(0), arg(1), arg(2));
        MAKING.set(Some(by));
        let made = image(program.as_bytes(), &Value::Nil);
        MAKING.set(None);
        let tmp = path.with_extension(format!("tmp-{}", std::process::id()));
        let (bytes, map, _) = made?; std::fs::write(&tmp, bytes).and_then(|()| std::fs::write(path.with_extension("img.map"), map)).and_then(|()| std::fs::rename(&tmp, &path)).map_err(|e| e.to_string())?;
    }
    Ok(Some(path))
}

fn lower_native(image: &std::path::Path, whole: &str, state: u64, table: u64) -> Result<Value, String> {
    let dir = std::env::temp_dir().join(format!("qx-lower-{}-{:?}", std::process::id(), std::thread::current().id()));
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let (input, output) = (dir.join("in.qc"), dir.join("out.qc"));
    std::fs::write(&input, whole).map_err(|e| e.to_string())?;
    let quench = std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("quench");
    let run = std::process::Command::new(quench).arg(image).arg(&input).arg(state.to_string()).arg(table.to_string()).arg(&output).output().map_err(|e| e.to_string())?;
    let text = std::fs::read(&output);
    let _ = std::fs::remove_dir_all(&dir);
    let text = text.map_err(|_| format!("clif: the lowerer failed ({}): {}{}", run.status, String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr)))?;
    let Some(Value::Pair(q)) = super::read::read_all(&text)?.pop() else { return Err("clif: the lowerer wrote nothing".into()) };
    items(&q.1).pop().ok_or_else(|| "clif: the lowerer wrote nothing".into())
}

fn decode(out: &Value) -> Result<Lowered, String> {
    let parts = items(out);
    if let Some(Value::Sym(s)) = parts.first() && s.as_ref() == "clif-error" {
        return Err(format!("clif: {}", super::text(out)));
    }
    let [data, codes, syms, unit, exports @ ..] = parts.as_slice() else { return Err(format!("clif: {}", super::text(out))) };
    let codes = items(codes).iter().map(|c| match c {
        Value::Pair(p) => match (&p.0, items(&p.1).as_slice()) { (Value::Int(i), [n]) => Ok((*i as usize, super::text(n))), _ => Err("clif: a code entry".to_string()) },
        _ => Err("clif: a code entry".to_string()),
    }).collect::<Result<_, _>>()?;
    let syms = items(syms).iter().map(|s| match items(s).as_slice() {
        [n, Value::Int(a)] => Ok((super::text(n), *a as usize)),
        _ => Err(format!("clif: a symbol entry {}", super::text(s))),
    }).collect::<Result<_, String>>()?;
    Ok(Lowered { data: items(data), codes, syms, unit: unit.clone(), exports: exports.first().map_or_else(Vec::new, items) })
}

pub fn lower(src: &[u8]) -> Result<String, String> {
    let m = Mem::new();
    Ok(super::write(&lower_for(src, m.state_addr(), m.static_next(), &Value::Nil)?.unit))
}

const CODE_BASE: u64 = 0x5000_0000_0000;
/// A host image (qx's own driver) lives at its own addresses, so the images it builds and runs map at CODE_BASE beside it.
/// A host builds the next host at the other of the two bases, so qx's driver image can print its successor.
const HOST_BASES: [u64; 2] = [0x6000_0000_0000, 0x6400_0000_0000];
const STATICS_AFTER: u64 = 0x0800_0000_0000;
const MAGIC: &[u8; 8] = b"QKNATIV2";
const ENTRIES: usize = 2;
/// Header bytes: magic, then table, code length, static length, entry count, ops fingerprint, code address, static address, runtime key.
const HEAD: usize = 72;
const PAGE: usize = crate::clif::code::PAGE;

/// A program in memory: its literal table and where its functions are.
struct Placed { table: W, ids: Vec<u16>, printed: Vec<(String, code::FuncId, Vec<String>)>, linked: code::Linked }

impl Placed {
    fn addr(&self, name: &str) -> Result<usize, String> {
        self.printed.iter().find(|(n, _, _)| n == name).map(|f| self.linked.addr(f.1)).ok_or_else(|| format!("clif: no {name}"))
    }
}

/// Puts the literals of LOW at the next static address and its code into ARENA.
fn place(m: &Mem, low: &Lowered, arena: &mut code::Arena, keep: Option<std::path::PathBuf>) -> Result<Placed, String> {
    let table = m.alloc_static(super::mem::K_BLOCK, low.data.len());
    let mut labels = std::collections::HashMap::new();
    for (i, v) in low.data.iter().enumerate() {
        let w = super::lower(m, v, &mut labels);
        super::mem::set(table, i + 1, w);
    }
    let ids = low.data.iter().map(|v| super::ops::find(&super::text(v)).map_or(0, |k| k as u16 + 1)).collect();
    let mut module = code::Unit::new(print::isa()?, shims(), keep);
    let printed = print::print(&low.unit, &mut module)?;
    let linked = module.link(arena, &low.syms)?;
    let placed = Placed { table, ids, printed, linked };
    for (i, name) in &low.codes {
        super::mem::set(table, i + 1, super::mem::header(super::mem::K_CLO, 1));
        super::mem::set(table, i + 2, W::uint(placed.addr(name)? as u64));
    }
    Ok(placed)
}

/// Prints LOWERED, a program linked to the running image whose table is the next static address, into the running process and returns what it evaluates to.
pub fn emit(m: &Mem, lowered: &Value) -> Result<W, String> {
    let low = decode(lowered)?;
    let mut arena = code::Arena::fixed(CODE_NEXT.get(), crate::clif::image::IMAGE_CAPACITY, 0).map_err(|e| e.to_string())?;
    let placed = place(m, &low, &mut arena, None)?;
    know_ops(placed.table.payload(), placed.ids.iter().copied());
    CODE_NEXT.set(arena.seal().map_err(|e| e.to_string())?);
    let main: extern "C" fn() -> u64 = unsafe { std::mem::transmute(placed.addr("main")?) };
    Ok(W(main()))
}

/// The op names a program's literal table holds, found by their place in it.
fn know_ops(table: u64, ids: impl ExactSizeIterator<Item = u16>) {
    OPS.with(|o| {
        let (mut o, first) = (o.borrow_mut(), ((table - TABLE.get()) / 8) as usize);
        o.truncate(first);
        o.resize(first, 0);
        o.extend(ids);
    });
}

/// WORLD is () for a closed program, `host` for a closed program that builds and runs images, `open` for a runtime that programs link to, or (IMPORTS CODE STATICS KEY) for a program linked to a runtime.
pub fn image(src: &[u8], world: &Value) -> Result<(Vec<u8>, String, String), String> {
    lowerer()?;
    let host = matches!(world, Value::Sym(s) if &**s == "host");
    let base = if !host { CODE_BASE } else if HOST.get() == HOST_BASES[0] { HOST_BASES[1] } else { HOST_BASES[0] };
    let m = Mem::at(base + STATICS_AFTER);
    let (imports, code_base, key) = match items(world).as_slice() {
        [imports, Value::Int(code), Value::Int(statics), Value::Int(key)] => { m.static_from(*statics as u64); (imports.clone(), *code as u64, *key as u64) }
        _ if host => (Value::Nil, base, 0),
        _ => (world.clone(), base, 0),
    };
    let at = m.static_next();
    let low = lower_for(src, m.state_addr(), at, &imports)?;
    let (mut map, mut rows, mut ids) = (String::new(), Vec::new(), Vec::new());
    let code = crate::clif::image::emit(code_base as usize, ENTRIES, |arena| {
        let placed = place(&m, &low, arena, Some(std::env::current_exe().map_err(|e| e.to_string())?.with_file_name("qx-fn")))?;
        let linked = &placed.linked;
        map = placed.printed.iter().map(|(n, f, lets)| format!("{:x} {n}\n", linked.addr(*f)) + &linked.runs[*f as usize].iter().map(|(at, op)| match op.split_once('#') { Some((op, k)) => format!("{at:x} {n} {op} {}\n", k.parse::<usize>().ok().and_then(|k| lets.get(k - 1)).map_or("", |s| s)), None => format!("{at:x} {n} {op}\n") }).collect::<String>()).collect();
        rows = low.exports.iter().map(|row| {
            let mut row = items(row);
            let addr = |s: String| low.syms.get(&s).map(|&a| Value::Int(a as i64)).ok_or_else(|| format!("clif: no address for {s}"));
            let label = super::text(&row[2]);
            match super::text(&row[1]).as_str() {
                "fn" => row.insert(2, super::list([addr(format!("fobj:{label}"))?, Value::Int(placed.addr(&label)? as i64)])),
                "value" | "pair" => row.insert(2, addr(format!("g:{label}"))?),
                _ => {}
            }
            Ok(super::list(row))
        }).collect::<Result<_, String>>()?;
        ids = placed.ids.clone();
        Ok((vec![placed.addr("main")?, placed.addr("kq.apply1")?], placed.linked.shims))
    })?;
    let first = if code_base == base { m.state_addr() + STATE_WORDS as u64 * 8 } else { at };
    let statics = m.statics_bytes(first);
    // Code and statics each start on a page boundary, so the loader maps them from the file.
    // The statics of a runtime start with placeholder words for the state that Mem keeps at the start of its region.
    let mut out = MAGIC.to_vec();
    let key = if key == 0 { std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(), (&code, &statics)) >> 16 } else { key };
    for n in [at, code.len() as u64, statics.len() as u64, low.data.len() as u64, ops_fingerprint(), code_base, first, key] {
        out.extend(n.to_le_bytes());
    }
    out.extend(ids.iter().flat_map(|k| k.to_le_bytes()));
    out.resize((HEAD + 2 * ids.len()).next_multiple_of(PAGE), 0);
    out.extend(code.iter());
    out.resize(out.len().next_multiple_of(PAGE), 0);
    if code_base == base { out.extend(std::iter::repeat_n(0u8, STATE_WORDS * 8)) }
    out.extend(statics);
    out.resize(out.len().next_multiple_of(PAGE), 0);
    let end = |n: u64| Value::Int(n.next_multiple_of(PAGE as u64) as i64);
    let links = if rows.is_empty() { String::new() } else { super::write(&super::list([super::list(rows), end(code_base + code.len() as u64), end(m.static_next()), Value::Int(key as i64)])) };
    Ok((out, map, links))
}

struct Done(Mem, u64);
unsafe impl Send for Done {}

const STACK_BYTES: usize = 1 << 32;

pub fn run_file(path: &str, args: Vec<String>) -> Result<Value, String> { run_image(Span::whole(path)?, args) }

pub fn run_image(image: Span, args: Vec<String>) -> Result<Value, String> {
    let run = std::thread::Builder::new()
        .stack_size(STACK_BYTES.min(super::mem::room() as usize))
        .spawn(move || {
            super::sys::set_args(&args);
            run_here(image)
        })
        .map_err(|e| e.to_string())?;
    let Done(m, w) = run.join().map_err(|_| "clif: the run panicked".to_string())??;
    let v = lift(W(w));
    drop(m);
    Ok(v)
}

pub fn ops_fingerprint() -> u64 { super::ops::OPS.iter().flat_map(|o| o.0.bytes()).fold(0, |h, b| h.wrapping_mul(31) ^ u64::from(b)) }

/// Maps an image over its addresses and links its shims. A runtime brings the memory it starts; a linked program joins the running one, and its key names the runtime it belongs to.
fn map_in(span: &Span, runtime: Option<&mut Mem>) -> Result<crate::clif::image::Executable, String> {
    let view = View::of(span)?;
    let img: &[u8] = &view;
    if img.len() < HEAD || !img.starts_with(MAGIC) {
        return Err("not a native image".into());
    }
    let word = |i: usize| u64::from_le_bytes(img[8 * i..8 * i + 8].try_into().expect("8 bytes"));
    let (table, code_len, statics_len, n) = (word(1), word(2), word(3), word(4));
    if word(5) != ops_fingerprint() {
        return Err("the image was built for another quench".into());
    }
    if runtime.is_none() && KEY.get() != word(8) || runtime.is_some() != [CODE_BASE, HOST_BASES[0], HOST_BASES[1]].contains(&word(6)) {
        return Err("the program was linked to another runtime".into());
    }
    let lead = if runtime.is_some() { STATE_WORDS * 8 } else { 0 };
    let layout = (|| {
        let ids = usize::try_from(n.checked_mul(2)?).ok()?;
        let code_at = (HEAD + ids).next_multiple_of(PAGE);
        let st_at = code_at.checked_add(usize::try_from(code_len).ok()?)?.next_multiple_of(PAGE);
        let end = st_at.checked_add(lead)?.checked_add(usize::try_from(statics_len).ok()?)?.next_multiple_of(PAGE);
        (end <= img.len()).then_some((ids, code_at, st_at, end))
    })();
    let Some((ids, code_at, st_at, end)) = layout else { return Err("not a native image".into()) };
    if runtime.is_some() {
        TABLE.set(table);
        KEY.set(word(8));
        let rest = Span { file: span.file.try_clone().map_err(|e| e.to_string())?, at: span.at + end as u64, len: span.len - end as u64 };
        REST.set((rest.len > 0).then_some(rest));
    }
    know_ops(table, img[HEAD..HEAD + ids].as_chunks::<2>().0.iter().map(|&c| u16::from_le_bytes(c)));
    CODE_NEXT.set((word(6) + code_len).next_multiple_of(PAGE as u64) as usize);
    let arena = crate::clif::image::map_image(&span.file, span.at + code_at as u64, word(6) as usize, code_len as usize)?;
    if let Some(m) = runtime {
        m.map_statics(&span.file, span.at + st_at as u64, statics_len as usize)?;
    } else {
        crate::clif::code::map_file(word(7) as usize, &span.file, span.at + st_at as u64, (statics_len as usize).next_multiple_of(PAGE), true).map_err(|e| e.to_string())?;
        mem().static_from((word(7) + statics_len).next_multiple_of(PAGE as u64));
    }
    let shims = shims();
    unsafe { crate::clif::image::link_shims(arena, ENTRIES, |n| shims.iter().find(|s| s.0 == n).map(|s| s.1)) }
}

fn run_here(span: Span) -> Result<Done, String> {
    let base = View::of(&span)?.get(48..56).map(|w| u64::from_le_bytes(w.try_into().expect("8 bytes"))).filter(|b| HOST_BASES.contains(b));
    HOST.set(base.unwrap_or(0));
    let mut m = Mem::at(base.unwrap_or(CODE_BASE) + STATICS_AFTER);
    let code = map_in(&span, Some(&mut m))?;
    APPLY1.set(code.entry(1));
    MEM.set(&m);
    let main: extern "C" fn() -> u64 = unsafe { std::mem::transmute(code.entry(0)) };
    let w = main();
    drop(code);
    MEM.set(std::ptr::null());
    Ok(Done(m, w))
}

/// Maps a program that was linked to the running image and returns what it evaluates to: the image file at PATH, or with no path the image that follows the running one, if there is one.
pub fn link(path: &str) -> Result<W, String> {
    let Some(span) = (if path.is_empty() { REST.take() } else { Some(Span::whole(path)?) }) else { return Ok(W::NIL) };
    let code = std::mem::ManuallyDrop::new(map_in(&span, None)?);
    let main: extern "C" fn() -> u64 = unsafe { std::mem::transmute(code.entry(0)) };
    Ok(W(main()))
}

const SEG_STACK: usize = 256 << 20;
const SEG_REGS: usize = 32 << 20;
const SEG_PAGE: usize = 64 << 10;
const SEG_ROOM: usize = 64 << 10;
const SEG_BYTES: usize = SEG_PAGE + SEG_REGS + SEG_PAGE + SEG_STACK;
// What a segment really touches: its top frame, its first roots page and the stack pages a body uses.
const SEG_TOUCH: u64 = super::mem::layout("SEG-TOUCH");

#[derive(Clone, Copy)]
enum Out { Run, Value(u64), Suspend(u64, u64) }
struct Seg { base: usize, sp: u64, parent_sp: u64, parent: (W, W), regs: (W, W), f: u64, out: Out, k: u64, gcs: u64, queued: bool, marks: Vec<Mark> }

thread_local! {
    static SEGS: std::cell::RefCell<Vec<Seg>> = const { std::cell::RefCell::new(Vec::new()) };
    static FREE: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    static CUR: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    static SWEPT: Cell<u64> = const { Cell::new(0) };
    static SUSP: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    static MARKS: std::cell::RefCell<Vec<Mark>> = const { std::cell::RefCell::new(Vec::new()) };
}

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
struct Mark { save: u64, top: W }

fn reader_slot() -> *mut u64 { mem().st(super::mem::S_REGS_LO).payload() as *mut u64 }

fn mark_close(m: &Mark) {
    unsafe { *reader_slot() = *(m.top.payload() as *const u64) };
    mem().set_st(super::mem::S_REGS_TOP, m.top);
}

extern "C" fn mark_body(f: u64) -> u64 {
    let r = apply1(f, W::NIL.0);
    mark_close(&MARKS.with(|m| m.borrow_mut().pop()).unwrap());
    r
}

pub fn seg_mark(v: W, f: W) -> W {
    let mut sp = 0u64;
    let top = mem().st(super::mem::S_REGS_TOP);
    unsafe { *(top.payload() as *mut u64) = *reader_slot(); *reader_slot() = v.0 };
    mem().set_st(super::mem::S_REGS_TOP, W::uint(top.payload() + 8));
    MARKS.with(|ms| ms.borrow_mut().push(Mark { save: &raw mut sp as u64, top }));
    W(unsafe { seg_switch(&raw mut sp, 0, f.0) })
}

#[cfg(target_arch = "x86_64")]
const SEG_FRAME: (usize, usize) = (64, 48);
#[cfg(target_arch = "aarch64")]
const SEG_FRAME: (usize, usize) = (160, 88);

fn seg_with<R>(id: usize, f: impl FnOnce(&mut Seg) -> R) -> R { SEGS.with(|s| f(&mut s.borrow_mut()[id])) }
fn seg_cur() -> usize { CUR.with(|c| *c.borrow().last().unwrap_or_else(|| die("shift outside reset"))) }
fn apply1(f: u64, x: u64) -> u64 {
    let apply: extern "C" fn(u64, u64) -> u64 = unsafe { std::mem::transmute(APPLY1.get()) };
    apply(f, x)
}

extern "C" fn seg_main() -> ! {
    let id = seg_cur();
    let r = apply1(seg_with(id, |s| s.f), W::NIL.0);
    seg_leave(id, Out::Value(r))
}

fn seg_leave(id: usize, out: Out) -> ! {
    let to = seg_with(id, |s| { s.out = out; s.parent_sp });
    let mut dead = 0u64;
    unsafe { seg_switch(&mut dead, to, 0) };
    die("a finished segment was resumed")
}

// A suspended segment (k != 0) whose continuation block was not marked by a collection after it suspended is dead: nothing can resume it.
fn seg_sweep() {
    let gcs = mem().st(super::mem::S_GCS).payload();
    if SWEPT.get() == gcs { return }
    SWEPT.set(gcs);
    let epoch = mem().st(super::mem::S_EPOCH).payload();
    let list = SUSP.with(|l| std::mem::take(&mut *l.borrow_mut()));
    let mut keep = Vec::with_capacity(list.len());
    SEGS.with(|s| {
        let mut s = s.borrow_mut();
        for id in list {
            let seg = &mut s[id];
            if seg.k == 0 { seg.queued = false; continue }
            if seg.gcs < gcs && super::mem::get(W(seg.k), 0).payload() >> super::mem::HDR_MARK_SHIFT != epoch {
                seg.k = 0;
                seg.queued = false;
                FREE.with(|f| f.borrow_mut().push(id));
            } else {
                keep.push(id);
            }
        }
    });
    SUSP.with(|l| *l.borrow_mut() = keep);
}

fn seg_new(f: u64) -> usize {
    if FREE.with(|f| f.borrow().is_empty()) { seg_sweep() }
    let id = FREE.with(|f| f.borrow_mut().pop()).unwrap_or_else(|| {
        mem().set_st(super::mem::S_SPENT, W::uint(mem().st(super::mem::S_SPENT).payload() + SEG_TOUCH));
        let p = unsafe { libc::mmap(std::ptr::null_mut(), SEG_BYTES, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0) };
        if p == libc::MAP_FAILED {
            let h = mem().st(super::mem::S_OVERFLOW);
            if mem().is(h, super::mem::K_CLO) { apply1(h.0, W::NIL.0); }
            die("cannot map a stack segment")
        }
        unsafe { libc::mprotect(p, SEG_PAGE, libc::PROT_NONE); libc::mprotect(p.cast::<u8>().add(SEG_PAGE + SEG_REGS).cast(), SEG_PAGE, libc::PROT_NONE) };
        let seg = Seg { base: p as usize, sp: 0, parent_sp: 0, parent: (W::NIL, W::NIL), regs: (W::NIL, W::NIL), f: 0, out: Out::Run, k: 0, gcs: 0, queued: false, marks: Vec::new() };
        SEGS.with(|s| { let mut s = s.borrow_mut(); s.push(seg); s.len() - 1 })
    });
    seg_init(id, f);
    id
}

// A frame below top that seg_switch enters by returning into seg_main.
fn seg_frame(top: u64) -> u64 {
    let sp = top - SEG_FRAME.0 as u64;
    unsafe { std::ptr::write_bytes(sp as *mut u8, 0, SEG_FRAME.0); *((sp + SEG_FRAME.1 as u64) as *mut u64) = seg_main as *const () as u64 };
    sp
}

fn seg_init(id: usize, f: u64) {
    seg_with(id, |s| {
        let sp = seg_frame(((s.base + SEG_BYTES) & !15) as u64);
        let r = (s.base + SEG_PAGE + 16) as u64;
        (s.sp, s.regs, s.f, s.out) = (sp as u64, (W::uint(r), W::uint(r + 8)), f, Out::Run);
        s.marks.clear();
    });
}

extern "C" fn seg_overflow(_: libc::c_int, info: *mut libc::siginfo_t, _: *mut libc::c_void) {
    let addr = unsafe { (*info).si_addr() } as usize;
    let id = CUR.with(|c| c.try_borrow().ok().and_then(|c| c.last().copied()));
    let h = mem().st(super::mem::S_OVERFLOW);
    let Some(id) = id.filter(|&i| SEGS.with(|s| s.try_borrow().is_ok_and(|s| (s[i].base..s[i].base + 2 * SEG_PAGE + SEG_REGS).contains(&addr)))) else { die("segmentation fault") };
    if !mem().is(h, super::mem::K_CLO) { die("stack overflow") }
    // With a mark open, the frames above it are gone: the handler runs just below the mark and its raise exits to it.
    // A mark too near the end of the stack or of the roots could not hold the handler: it is closed and the next one takes the error.
    let (lo, hi) = seg_with(id, |s| (s.base + 2 * SEG_PAGE + SEG_REGS, s.base + SEG_PAGE + SEG_REGS));
    let room = |m: &Mark| unsafe { *(m.save as *const u64) } as usize - lo >= SEG_ROOM && hi - m.top.payload() as usize >= SEG_ROOM / 8;
    if let Some((save, top)) = MARKS.with(|m| m.try_borrow_mut().ok().and_then(|mut m| { while m.last().is_some_and(|x| !room(x)) { mark_close(&m.pop().unwrap()) } m.last().map(|m| (m.save, m.top)) })) {
        mem().set_st(super::mem::S_REGS_TOP, W::uint(top.payload() + 8));
        let sp = seg_frame((unsafe { *(save as *const u64) } - 256) & !15);
        seg_with(id, |s| s.f = h.0);
        unsafe { seg_switch(&mut 0u64, sp, 0) };
    }
    seg_init(id, h.0);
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
    let mut dead = 0u64;
    unsafe { seg_switch(&mut dead, to, 0) };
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
    let (lo, top) = seg_with(id, |s| { s.parent = parent; s.regs });
    unsafe { *((lo.payload() - 16) as *mut u64) = parent.0.0; *((lo.payload() - 8) as *mut u64) = parent.1.0 };
    m.set_st(super::mem::S_REGS_LO, lo);
    m.set_st(super::mem::S_REGS_TOP, top);
    CUR.with(|c| c.borrow_mut().push(id));
    let (save, to) = seg_with(id, |s| { MARKS.with(|m| std::mem::swap(&mut *m.borrow_mut(), &mut s.marks)); (&mut s.parent_sp as *mut u64, s.sp) });
    unsafe { seg_switch(save, to, v) };
    seg_with(id, |s| MARKS.with(|m| std::mem::swap(&mut *m.borrow_mut(), &mut s.marks)));
    CUR.with(|c| c.borrow_mut().pop());
    m.set_st(super::mem::S_REGS_LO, parent.0);
    m.set_st(super::mem::S_REGS_TOP, parent.1);
    let out = seg_with(id, |s| { let o = s.out; s.out = Out::Run; o });
    if !matches!(out, Out::Suspend(..)) { FREE.with(|f| f.borrow_mut().push(id)) }
    match out {
        Out::Value(r) => r,
        Out::Suspend(g, k) => apply1(g, k),
        Out::Run => die("segment left without a value"),
    }
}

pub fn seg_run(f: W) -> W { seg_bind(seg_ask(), f) }

pub fn seg_ask() -> W { W(unsafe { *(mem().st(super::mem::S_REGS_LO).payload() as *const u64) }) }

pub fn seg_bind(v: W, f: W) -> W {
    seg_guard();
    let id = seg_new(f.0);
    unsafe { *(seg_with(id, |s| s.regs.0).payload() as *mut u64) = v.0 };
    W(seg_enter(id, 0))
}

// An exit gives g's value to the innermost mark of the running segment; with none it leaves the segment with it.
pub fn seg_exit(g: W) -> ! {
    let r = apply1(g.0, W::NIL.0);
    let Some(m) = MARKS.with(|m| m.borrow_mut().pop()) else { seg_leave(seg_cur(), Out::Value(r)) };
    mark_close(&m);
    unsafe { seg_switch(&mut 0u64, *(m.save as *const u64), r) };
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
    let (save, to, queued) = seg_with(id, |s| { s.regs = regs; s.out = Out::Suspend(g.0, k.0); s.k = k.0; s.gcs = gcs; (&mut s.sp as *mut u64, s.parent_sp, std::mem::replace(&mut s.queued, true)) });
    if !queued { SUSP.with(|l| l.borrow_mut().push(id)) }
    Ok(W(unsafe { seg_switch(save, to, 0) }))
}

pub fn seg_resume(k: W, v: W) -> W {
    let id = super::mem::get(k, 3).payload() as usize;
    if id >= SEGS.with(|s| s.borrow().len()) { die("a continuation was resumed twice") }
    seg_with(id, |s| s.k = 0);
    super::mem::set(k, 2, super::mem::get(k, 1));
    super::mem::set(k, 3, W::uint(u64::MAX >> 20));
    W(seg_enter(id, v.0))
}
