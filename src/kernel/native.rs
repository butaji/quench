
use std::cell::Cell;
use std::fs::File;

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
    static KEY: Cell<u64> = const { Cell::new(0) };
    static ROOTS: Cell<usize> = const { Cell::new(0) };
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

extern "C" fn kq_unbound(name: u64) {
    die(&format!("unbound {}", show_w(datum(name))))
}

extern "C" fn kq_unbox64(w: u64) -> i64 {
    mem().int(W(w)).unwrap_or_else(|| die(&format!("expected an int, got {}", show_w(W(w)))))
}

extern "C" fn kq_box64(i: i64) -> u64 {
    mem().set_st(super::mem::S_QUIET, W::uint(1));
    let w = retry(&[], |m| m.mk_int(i)).0;
    mem().set_st(super::mem::S_QUIET, W::uint(0));
    w
}

fn datum(a: u64) -> W {
    W(unsafe { *(a as *const u64) })
}

extern "C" fn kq_alloc(bytes: u64) -> u64 {
    retry(&[], |m| m.alloc(super::mem::K_BLOCK, bytes as usize / 8 - 1)).payload()
}

fn retry(args: &[W], f: impl Fn(&Mem) -> Result<W, Fault>) -> W {
    loop {
        match f(mem()) {
            Ok(w) => return w,
            Err(Fault::Error(e)) => die(&e),
            Err(Fault::Refill(bytes)) => {
                let refill = mem().st(super::mem::S_REFILL);
                let top = mem().st(super::mem::S_REGS_TOP);
                for (i, a) in args.iter().enumerate() { unsafe { *((top.payload() as *mut u64).add(i)) = a.0 } }
                mem().set_st(super::mem::S_REGS_TOP, W::ptr(top.payload() + 8 * args.len() as u64));
                apply1(refill.0, W::uint(bytes).0);
                mem().set_st(super::mem::S_REGS_TOP, top);
                if mem().st(super::mem::S_IN_REFILL).payload() != 0 {
                    die("the heap reserve is spent");
                }
            }
        }
    }
}

fn op(name: u64, args: &[u64]) -> u64 {
    let i = match OPS.with(|o| o.borrow()[((name - TABLE.get()) / 8 - 1) as usize]) { 0 => die(&format!("unknown op {}", show_w(datum(name)))), k => k as usize - 1 };
    let f = super::ops::OPS[i].2;
    let args: &[W] = unsafe { std::slice::from_raw_parts(args.as_ptr().cast(), super::ops::OPS[i].1) };
    retry(args, |m| f(m, args)).0
}

extern "C" fn kq_op(name: u64, a: u64, b: u64, c: u64) -> u64 {
    op(name, &[a, b, c])
}

fn shims() -> Vec<(String, usize)> {
    let fns: &[(&str, usize)] = &[
        ("kq_unbound", kq_unbound as *const () as usize),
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
    let expansion = format!("(let ((expand {}\n)) (expand (quote ({}\n{}\n))))", source("qc/kernel/surface.qc")?, layout_defines()?, super::files("printer")?.iter().map(|f| source(f)).collect::<Result<String, _>>()?);
    Ok(super::write(&super::run_source(expansion.as_bytes())?))
}

struct Lowered { data: Vec<Value>, codes: Vec<(usize, String)>, syms: std::collections::HashMap<String, usize>, unit: Value, exports: Vec<Value> }

fn lower_for(src: &[u8], state: u64, table: u64, world: &Value) -> Result<Lowered, String> {
    let whole = if let Value::Pair(_) = world { std::str::from_utf8(src).map_err(|e| e.to_string())?.to_string() } else { whole_program(src)? };
    let whole = if let Value::Nil = world { whole } else { format!("(world {} {whole}\n)", super::write(world)) };
    let out = match lowerer()? {
        Some(image) => lower_native(&image, &whole, state, table)?,
        None => super::run_source(format!("(let ((lower {})) (lower (quote {whole}\n) {state} {table}))", lowering()?).as_bytes())?,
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

fn lowerer() -> Result<Option<std::path::PathBuf>, String> {
    thread_local! { static MAKING: Cell<bool> = const { Cell::new(false) }; }
    if MAKING.get() { return Ok(None) }
    let text = lowering()?;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let key = std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(), (&text, super::prelude()?, std::fs::metadata(&exe).and_then(|m| m.modified()).ok()));
    let path = exe.with_file_name(format!("qx-lower.{key:016x}.img"));
    if !path.exists() {
        let arg = |i: usize| format!("(%car {})", (0..i).fold("(%cdr (%sys-args))".to_string(), |a, _| format!("(%cdr {a})")));
        let program = format!(
            "(let ((lower {text})) (%sys-write {} (%sys-show (%cons (quote quote) (%cons (lower (%car (%sys-parse (%sys-read {}))) (%car (%sys-parse {})) (%car (%sys-parse {}))) (quote ()))))))",
            arg(3), arg(0), arg(1), arg(2)
        );
        MAKING.set(true);
        let made = image(program.as_bytes(), &Value::Nil);
        MAKING.set(false);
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
    let run = std::process::Command::new(quench)
        .arg(image).arg(&input).arg(state.to_string()).arg(table.to_string()).arg(&output)
        .output().map_err(|e| e.to_string())?;
    let text = std::fs::read(&output);
    let _ = std::fs::remove_dir_all(&dir);
    let text = text.map_err(|_| format!("clif: the lowerer failed ({}): {}{}", run.status, String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr)))?;
    match super::read::read_all(&text)?.pop() {
        Some(Value::Pair(q)) => items(&q.1).pop().ok_or_else(|| "clif: the lowerer wrote nothing".into()),
        _ => Err("clif: the lowerer wrote nothing".into()),
    }
}

fn decode(out: &Value) -> Result<Lowered, String> {
    let parts = items(out);
    if let Some(Value::Sym(s)) = parts.first() && s.as_str() == "clif-error" {
        return Err(format!("clif: {}", super::show(out)));
    }
    let [data, codes, syms, unit, exports @ ..] = parts.as_slice() else { return Err(format!("clif: {}", super::show(out))) };
    let codes = items(codes).iter().map(|c| match c {
        Value::Pair(p) => match (&p.0, items(&p.1).as_slice()) { (Value::Int(i), [n]) => Ok((*i as usize, super::text(n))), _ => Err("clif: a code entry".to_string()) },
        _ => Err("clif: a code entry".to_string()),
    }).collect::<Result<_, _>>()?;
    let syms = items(syms).iter().map(|s| match items(s).as_slice() {
        [n, Value::Int(a)] => Ok((super::text(n), *a as usize)),
        _ => Err(format!("clif: a symbol entry {}", super::show(s))),
    }).collect::<Result<_, String>>()?;
    let funcs = items(unit).into_iter().map(|f| match f {
        Value::Sym(text) => super::read::read_all(text.as_bytes())?.pop().ok_or_else(|| "clif: an empty function".to_string()),
        f => Ok(f),
    });
    let unit = funcs.rev().try_fold(Value::Nil, |tail, f| Ok::<_, String>(Value::Pair(std::rc::Rc::new((f?, tail)))))?;
    Ok(Lowered { data: items(data), codes, syms, unit, exports: exports.first().map_or_else(Vec::new, items) })
}

pub fn lower(src: &[u8]) -> Result<String, String> {
    let m = Mem::new();
    Ok(super::write(&lower_for(src, m.state_addr(), m.static_next(), &Value::Nil)?.unit))
}

const CODE_BASE: u64 = 0x5000_0000_0000;
const STATICS_BASE: u64 = 0x5800_0000_0000;
const MAGIC: &[u8; 8] = b"QKNATIV2";
const ENTRIES: usize = 2;
/// Header bytes: magic, then table, code length, static length, entry count, ops fingerprint, code address, static address, runtime key.
const HEAD: usize = 72;
const PAGE: usize = crate::clif::code::PAGE;

fn literals(m: &mut Mem, low: &Lowered, at: u64) -> W {
    let table = m.alloc_static(super::mem::K_BLOCK, low.data.len());
    assert_eq!(table.payload(), at, "the static table is the first literal after the lowering");
    let mut labels = std::collections::HashMap::new();
    for (i, v) in low.data.iter().enumerate() {
        let w = super::lower(m, v, &mut labels);
        super::mem::set(table, i + 1, w);
    }
    table
}

/// WORLD is () for a closed program, `open` for a runtime that programs link to, or (IMPORTS CODE STATICS KEY) for a program linked to a runtime.
pub fn image(src: &[u8], world: &Value) -> Result<(Vec<u8>, String, String), String> {
    lowerer()?;
    let mut m = Mem::at(STATICS_BASE);
    let (imports, code_base, key) = match items(world).as_slice() {
        [imports, Value::Int(code), Value::Int(statics), Value::Int(key)] => { m.static_from(*statics as u64); (imports.clone(), *code as u64, *key as u64) }
        _ => (world.clone(), CODE_BASE, 0),
    };
    let at = m.static_next();
    let low = lower_for(src, m.state_addr(), at, &imports)?;
    let table = literals(&mut m, &low, at);
    let mut closures = Vec::new();
    let (mut map, mut rows) = (String::new(), Vec::new());
    let code = crate::clif::image::emit(code_base as usize, ENTRIES, |arena| {
        let mut module = code::Unit::new(print::isa()?, shims());
        let printed = print::print(&low.unit, &mut module)?;
        let id = |name: &str| printed.iter().find(|(n, _)| n == name).map(|f| f.1).ok_or_else(|| format!("clif: no {name}"));
        let entries = [id("main")?, id("kq.apply1")?];
        let codes = low.codes.iter().map(|(i, n)| Ok((*i, id(n)?))).collect::<Result<Vec<_>, String>>()?;
        let linked = module.link(arena, &low.syms)?;
        map = printed.iter().map(|(n, f)| format!("{:x} {n}\n", linked.addr(*f)) + &linked.runs[*f as usize].iter().map(|&(at, op)| format!("{at:x} {n} {}\n", linked.ops[op as usize])).collect::<String>()).collect();
        rows = low.exports.iter().map(|row| {
            let mut row = items(row);
            let addr = |s: String| low.syms.get(&s).map(|&a| Value::Int(a as i64)).ok_or_else(|| format!("clif: no address for {s}"));
            let label = super::text(&row[2]);
            match super::text(&row[1]).as_str() {
                "fn" => row.insert(2, super::list([addr(format!("fobj:{label}"))?, Value::Int(linked.addr(id(&label)?) as i64)])),
                "value" => row.insert(2, addr(format!("g:{label}"))?),
                _ => {}
            }
            Ok(super::list(row))
        }).collect::<Result<_, String>>()?;
        closures = codes.into_iter().map(|(i, f)| (i, linked.addr(f))).collect();
        Ok((entries.iter().map(|&f| linked.addr(f)).collect(), linked.shims, linked.roots))
    })?;
    for (i, addr) in closures {
        super::mem::set(table, i + 1, super::mem::header(super::mem::K_CLO, 1));
        super::mem::set(table, i + 2, W::uint(addr as u64));
    }
    let ids: Vec<u16> = low.data.iter().map(|v| super::ops::find(&super::text(v)).map_or(0, |k| k as u16 + 1)).collect();
    let first = if code_base == CODE_BASE { m.state_addr() + STATE_WORDS as u64 * 8 } else { at };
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
    if code_base == CODE_BASE { out.extend(std::iter::repeat_n(0u8, STATE_WORDS * 8)) }
    out.extend(statics);
    out.resize(out.len().next_multiple_of(PAGE), 0);
    let end = |n: u64| Value::Int(n.next_multiple_of(PAGE as u64) as i64);
    let links = if rows.is_empty() { String::new() } else { super::write(&super::list([super::list(rows), end(code_base + code.len() as u64), end(m.static_next()), Value::Int(key as i64)])) };
    Ok((out, map, links))
}

struct Done(Mem, u64);
unsafe impl Send for Done {}

const STACK_BYTES: usize = 1 << 32;

pub fn run_file(path: &str, args: Vec<String>) -> Result<Value, String> {
    let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    IMAGE.lock().map_err(|e| e.to_string())?.replace_range(.., path);
    run_image(Span { file, at: 0, len }, args)
}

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

fn ops_fingerprint() -> u64 { super::ops::OPS.iter().flat_map(|o| o.0.bytes()).fold(0, |h, b| h.wrapping_mul(31) ^ u64::from(b)) }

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
    if runtime.is_none() && KEY.get() != word(8) || runtime.is_some() != (word(6) == CODE_BASE) {
        return Err("the program was linked to another runtime".into());
    }
    let lead = if runtime.is_some() { STATE_WORDS * 8 } else { 0 };
    let layout = (|| {
        let ids = usize::try_from(n.checked_mul(2)?).ok()?;
        let code_at = (HEAD + ids).next_multiple_of(PAGE);
        let st_at = code_at.checked_add(usize::try_from(code_len).ok()?)?.next_multiple_of(PAGE);
        let end = st_at.checked_add(lead)?.checked_add(usize::try_from(statics_len).ok()?)?.next_multiple_of(PAGE);
        (end == img.len()).then_some((ids, code_at, st_at))
    })();
    let Some((ids, code_at, st_at)) = layout else { return Err("not a native image".into()) };
    if runtime.is_some() { TABLE.set(table); KEY.set(word(8)); }
    OPS.with(|o| {
        let (mut o, first) = (o.borrow_mut(), ((table - TABLE.get()) / 8) as usize);
        if runtime.is_some() { o.clear() }
        let mut all = vec![0u16; first + n as usize];
        all[..o.len()].copy_from_slice(&o);
        all[first..].iter_mut().zip(img[HEAD..HEAD + ids].as_chunks::<2>().0).for_each(|(k, &c)| *k = u16::from_le_bytes(c));
        *o = all;
    });
    let arena = crate::clif::image::map_image(&span.file, span.at + code_at as u64, word(6) as usize, code_len as usize)?;
    if let Some(m) = runtime {
        m.map_statics(&span.file, span.at + st_at as u64, statics_len as usize)?;
    } else {
        crate::clif::code::map_file(word(7) as usize, &span.file, span.at + st_at as u64, (statics_len as usize).next_multiple_of(PAGE), true).map_err(|e| e.to_string())?;
    }
    let shims = shims();
    unsafe { crate::clif::image::link_shims(arena, ENTRIES, |n| shims.iter().find(|s| s.0 == n).map(|s| s.1)) }
}

fn run_here(span: Span) -> Result<Done, String> {
    let mut m = Mem::at(STATICS_BASE);
    let code = map_in(&span, Some(&mut m))?;
    APPLY1.set(code.entry(1));
    ROOTS.set(code.roots);
    MEM.set(&m);
    seg_guard();
    let w = unsafe { enter(code.entry(0), 0, 0, 0) };
    drop(code);
    MEM.set(std::ptr::null());
    Ok(Done(m, w))
}

/// Maps a program that was linked to the running image and returns what it evaluates to.
pub fn link(path: &str) -> Result<W, String> {
    let file = File::open(path).map_err(|e| format!("{path}: {e}"))?;
    let len = file.metadata().map_err(|e| e.to_string())?.len();
    let code = std::mem::ManuallyDrop::new(map_in(&Span { file, at: 0, len }, None)?);
    let main: extern "C" fn() -> u64 = unsafe { std::mem::transmute(code.entry(0)) };
    Ok(W(main()))
}

const SEG_STACK: usize = 64 << 20;
const SEG_REGS: usize = 32 << 20;
const SEG_PAGE: usize = 64 << 10;
const SEG_BYTES: usize = SEG_PAGE + SEG_REGS + SEG_PAGE + SEG_STACK;
// What a segment really touches: its top frame, its first roots page and the stack pages a body uses.
const SEG_TOUCH: u64 = 32 << 10;

#[derive(Clone, Copy)]
enum Out { Run, Value(u64), Exit(u64), Suspend(u64, u64) }
struct Seg { base: usize, sp: u64, parent_sp: u64, parent: (W, W), regs: (W, W), f: u64, out: Out, k: u64, gcs: u64, queued: bool }

thread_local! {
    static SEGS: std::cell::RefCell<Vec<Seg>> = const { std::cell::RefCell::new(Vec::new()) };
    static FREE: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    static CUR: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
    static SWEPT: Cell<u64> = const { Cell::new(0) };
    static SUSP: std::cell::RefCell<Vec<usize>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
unsafe extern "C" fn seg_switch(save: *mut u64, to: u64, v: u64) -> u64 {
    core::arch::naked_asm!(
        "push rbp", "push rbx", "push r12", "push r13", "push r14", "push r15",
        "mov [rdi], rsp", "mov rsp, rsi",
        "pop r15", "pop r14", "pop r13", "pop r12", "pop rbx", "pop rbp",
        "mov rax, rdx", "ret")
}

#[cfg(target_arch = "aarch64")]
#[unsafe(naked)]
unsafe extern "C" fn seg_switch(save: *mut u64, to: u64, v: u64) -> u64 {
    core::arch::naked_asm!(
        "sub sp, sp, #160", "stp x19, x20, [sp, #0]", "stp x21, x22, [sp, #16]", "stp x23, x24, [sp, #32]", "stp x25, x26, [sp, #48]",
        "stp x27, x28, [sp, #64]", "stp x29, x30, [sp, #80]", "stp d8, d9, [sp, #96]", "stp d10, d11, [sp, #112]", "stp d12, d13, [sp, #128]", "stp d14, d15, [sp, #144]",
        "mov x9, sp", "str x9, [x0]", "mov sp, x1",
        "ldp x19, x20, [sp, #0]", "ldp x21, x22, [sp, #16]", "ldp x23, x24, [sp, #32]", "ldp x25, x26, [sp, #48]",
        "ldp x27, x28, [sp, #64]", "ldp x29, x30, [sp, #80]", "ldp d8, d9, [sp, #96]", "ldp d10, d11, [sp, #112]", "ldp d12, d13, [sp, #128]", "ldp d14, d15, [sp, #144]",
        "add sp, sp, #160", "mov x0, x2", "ret")
}

#[cfg(target_arch = "x86_64")]
const SEG_FRAME: (usize, usize, u64) = (64, 48, 40);
#[cfg(target_arch = "aarch64")]
const SEG_FRAME: (usize, usize, u64) = (160, 88, 80);

fn seg_with<R>(id: usize, f: impl FnOnce(&mut Seg) -> R) -> R { SEGS.with(|s| f(&mut s.borrow_mut()[id])) }
fn seg_cur() -> usize { CUR.with(|c| *c.borrow().last().unwrap_or_else(|| die("shift outside reset"))) }
fn apply1(f: u64, x: u64) -> u64 {
    unsafe { enter(APPLY1.get(), f, x, frame()) }
}

unsafe fn enter(code: usize, f: u64, x: u64, frame: u64) -> u64 {
    let r;
    #[cfg(target_arch = "x86_64")]
    unsafe { core::arch::asm!("push rbp", "push rbp", "mov rbp, {b}", "call {c}", "pop rbp", "pop rbp", c = in(reg) code, b = in(reg) frame, in("rdi") f, in("rsi") x, lateout("rax") r, out("r15") _, clobber_abi("C")) };
    #[cfg(target_arch = "aarch64")]
    unsafe { core::arch::asm!("stp x29, x30, [sp, #-16]!", "mov x29, {b}", "blr {c}", "ldp x29, x30, [sp], #16", c = in(reg) code, b = in(reg) frame, inlateout("x0") f => r, in("x1") x, out("x21") _, clobber_abi("C")) };
    r
}

#[inline(always)]
fn frame() -> u64 {
    let at;
    #[cfg(target_arch = "x86_64")]
    unsafe { core::arch::asm!("mov {}, rbp", out(reg) at) };
    #[cfg(target_arch = "aarch64")]
    unsafe { core::arch::asm!("mov {}, x29", out(reg) at) };
    at
}

fn frame_roots(mut frame: u64, found: &mut impl FnMut(u64)) {
    let table = ROOTS.get() as *const u32;
    if table.is_null() { return }
    let calls = unsafe { std::slice::from_raw_parts(table.add(1).cast::<[u32; 2]>(), *table as usize) };
    while frame != 0 {
        let (up, ret) = unsafe { (*(frame as *const u64), *((frame + 8) as *const u64)) };
        if let Some(call) = u32::try_from(ret.wrapping_sub(CODE_BASE)).ok().and_then(|r| calls.binary_search_by_key(&r, |c| c[0]).ok()) {
            let map = unsafe { calls.as_ptr_range().end.cast::<u32>().add(calls[call][1] as usize) };
            for i in 0..unsafe { *map } * 32 {
                if unsafe { *map.add(1 + i as usize / 32) } >> (i % 32) & 1 == 1 { found(unsafe { *((up - 8 * u64::from(i)) as *const u64) }) }
            }
        }
        frame = up;
    }
}

pub fn roots(at: u64) -> u64 {
    let mut end = at;
    let mut push = |w| unsafe { *(end as *mut u64) = w; end += 8 };
    frame_roots(frame(), &mut push);
    CUR.with(|c| for &id in c.borrow().iter() { frame_roots(seg_with(id, |s| unsafe { *((s.parent_sp + SEG_FRAME.2) as *const u64) }), &mut push) });
    end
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
        let seg = Seg { base: p as usize, sp: 0, parent_sp: 0, parent: (W::NIL, W::NIL), regs: (W::NIL, W::NIL), f: 0, out: Out::Run, k: 0, gcs: 0, queued: false };
        SEGS.with(|s| { let mut s = s.borrow_mut(); s.push(seg); s.len() - 1 })
    });
    seg_init(id, f);
    id
}

fn seg_init(id: usize, f: u64) {
    seg_with(id, |s| {
        let top = (s.base + SEG_BYTES) & !15;
        let sp = top - SEG_FRAME.0;
        unsafe { std::ptr::write_bytes(sp as *mut u8, 0, SEG_FRAME.0); *((sp + SEG_FRAME.1) as *mut u64) = seg_main as *const () as u64 };
        let r = (s.base + SEG_PAGE + 16) as u64;
        (s.sp, s.regs, s.f, s.out) = (sp as u64, (W::uint(r), W::ptr(r + 8)), f, Out::Run);
    });
}

static IMAGE: std::sync::Mutex<String> = std::sync::Mutex::new(String::new());

fn fault_pc(ctx: *mut libc::c_void) -> u64 {
    let c = ctx.cast::<libc::ucontext_t>();
    #[cfg(all(target_os = "linux", target_arch = "x86_64"))]
    unsafe { (*c).uc_mcontext.gregs[libc::REG_RIP as usize] as u64 }
    #[cfg(all(target_os = "linux", target_arch = "aarch64"))]
    unsafe { (*c).uc_mcontext.pc }
    #[cfg(all(target_os = "macos", target_arch = "x86_64"))]
    unsafe { (*(*c).uc_mcontext).__ss.__rip }
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    unsafe { (*(*c).uc_mcontext).__ss.__pc }
}

fn wrong_value(pc: u64) -> ! {
    let map = IMAGE.try_lock().ok().and_then(|i| std::fs::read_to_string(format!("{i}.map")).ok()).unwrap_or_default();
    let at = map.lines().filter_map(|l| l.split_once(' ').and_then(|(a, f)| Some((u64::from_str_radix(a, 16).ok()?, f)))).filter(|x| x.0 <= pc).max_by_key(|x| x.0);
    die(&format!("wrong value in {}", at.map_or_else(|| format!("{pc:#x}"), |x| x.1.to_string())))
}

extern "C" fn seg_overflow(_: libc::c_int, info: *mut libc::siginfo_t, ctx: *mut libc::c_void) {
    let addr = unsafe { (*info).si_addr() } as usize;
    let id = CUR.with(|c| c.try_borrow().ok().and_then(|c| c.last().copied()));
    let h = mem().st(super::mem::S_OVERFLOW);
    let Some(id) = id.filter(|&i| SEGS.with(|s| s.try_borrow().is_ok_and(|s| (s[i].base..s[i].base + 2 * SEG_PAGE + SEG_REGS).contains(&addr)))) else { wrong_value(fault_pc(ctx)) };
    if !mem().is(h, super::mem::K_CLO) { die("stack overflow") }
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
        libc::sigaction(libc::SIGILL, &sa, std::ptr::null_mut());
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
    let (save, to) = seg_with(id, |s| (&mut s.parent_sp as *mut u64, s.sp));
    unsafe { seg_switch(save, to, v) };
    CUR.with(|c| c.borrow_mut().pop());
    m.set_st(super::mem::S_REGS_LO, parent.0);
    m.set_st(super::mem::S_REGS_TOP, parent.1);
    let out = seg_with(id, |s| { let o = s.out; s.out = Out::Run; o });
    if !matches!(out, Out::Suspend(..)) { FREE.with(|f| f.borrow_mut().push(id)) }
    match out {
        Out::Value(r) => r,
        Out::Exit(g) => apply1(g, W::NIL.0),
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

pub fn seg_exit(g: W) -> ! { seg_leave(seg_cur(), Out::Exit(g.0)) }

pub fn seg_suspend(m: &Mem, g: W) -> Result<W, Fault> {
    let id = seg_cur();
    let regs = (m.st(super::mem::S_REGS_LO), m.st(super::mem::S_REGS_TOP));
    let mut live: Vec<u64> = (regs.0.payload()..regs.1.payload()).step_by(8).map(|p| unsafe { *(p as *const u64) }).collect();
    frame_roots(frame(), &mut |w| live.push(w));
    let k = m.alloc(super::mem::K_BLOCK, 3 + live.len())?;
    super::mem::set(k, 1, regs.0);
    super::mem::set(k, 2, regs.1);
    super::mem::set(k, 3, W::uint(id as u64));
    for (i, w) in live.into_iter().enumerate() { super::mem::set(k, 4 + i, W(w)) }
    let gcs = m.st(super::mem::S_GCS).payload();
    let (save, to, queued) = seg_with(id, |s| { s.regs = regs; s.out = Out::Suspend(g.0, k.0); s.k = k.0; s.gcs = gcs; (&mut s.sp as *mut u64, s.parent_sp, std::mem::replace(&mut s.queued, true)) });
    if !queued { SUSP.with(|l| l.borrow_mut().push(id)) }
    Ok(W(unsafe { seg_switch(save, to, 0) }))
}

pub fn seg_resume(k: W, v: W) -> W {
    let id = super::mem::get(k, 3).payload() as usize;
    if id >= SEGS.with(|s| s.borrow().len()) { die("a continuation was resumed twice") }
    seg_with(id, |s| s.k = 0);
    let (lo, n) = (super::mem::get(k, 1).payload(), ((super::mem::get(k, 2).payload() - super::mem::get(k, 1).payload()) / 8) as usize);
    for i in 0..n { unsafe { *((lo as *mut u64).add(i)) = super::mem::get(k, 4 + i).0 } }
    super::mem::set(k, 3, W::uint(u64::MAX >> 20));
    W(seg_enter(id, v.0))
}
