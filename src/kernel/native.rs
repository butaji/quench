
use std::cell::Cell;

use super::image::Span;
use super::mem::{layout, Fault, Mem, W};
use super::{items, show, write};
use crate::clif::{code, print};

thread_local! {
    static MEM: Cell<*const Mem> = const { Cell::new(std::ptr::null()) };
    static TABLE: Cell<u64> = const { Cell::new(0) };
    static APPLY1: Cell<usize> = const { Cell::new(0) };
    static CODE_NEXT: Cell<usize> = const { Cell::new(0) };
    static REST: Cell<Option<Span>> = const { Cell::new(None) };
    static KEY: Cell<u64> = const { Cell::new(0) };
    static START: Cell<u64> = const { Cell::new(0) };
    /// The compilers beside this program: where to ask each, the file of its answers and where the next one starts.
    static HELPERS: std::cell::RefCell<Vec<(std::process::ChildStdin, std::fs::File, u64, Beside)>> = const { std::cell::RefCell::new(Vec::new()) };
    /// In a compiler beside a program: where the addresses of its code and of its literals end.
    static ENDS: Cell<(usize, u64)> = const { Cell::new((usize::MAX, u64::MAX)) };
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

extern "C" fn kq_unbox64(w: u64) -> i64 {
    mem().int(W(w)).unwrap_or_else(|| die(&fault_text(const { layout("F-INT") }, W(w))))
}

extern "C" fn kq_box64(i: i64) -> u64 {
    let quiet = mem().st(super::mem::S_QUIET);
    mem().set_st(super::mem::S_QUIET, W::uint(1));
    let w = retry(|m| m.mk_int(i)).0;
    mem().set_st(super::mem::S_QUIET, quiet);
    w
}

/// A box that is a function's result or a loop's next argument: what lives on is among the roots, so this one may collect.
/// The second half of a result, which a finalizer could overwrite, is held there too.
extern "C" fn kq_box_last(i: i64) -> u64 {
    let (top, slot) = (mem().st(super::mem::S_REGS_TOP), super::mem::S_SECOND);
    unsafe { *(top.payload() as *mut u64) = mem().st(slot).0 };
    mem().set_st(super::mem::S_REGS_TOP, W::uint(top.payload() + 8));
    let w = retry(|m| m.mk_int(i));
    mem().set_st(slot, W(unsafe { *(top.payload() as *const u64) }));
    mem().set_st(super::mem::S_REGS_TOP, top);
    w.0
}

fn datum(a: u64) -> W {
    W(unsafe { *(a as *const u64) })
}

/// Compiled code comes here only when BYTES do not fit, so the refill is first.
extern "C" fn kq_alloc(bytes: u64) -> u64 {
    if mem().st(super::mem::S_REFILL).is_ptr() && mem().st(super::mem::S_IN_REFILL).payload() == 0 { refill(bytes) }
    retry(|m| m.alloc(super::mem::K_BLOCK, bytes as usize / 8 - 1)).payload()
}

fn retry(f: impl Fn(&Mem) -> Result<W, Fault>) -> W {
    loop {
        match f(mem()) {
            Ok(w) => return w,
            Err(Fault::Error(e)) => die(&e),
            Err(Fault::Refill(bytes)) => refill(bytes),
        }
    }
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

const SHIMS: [(&str, *const ()); 11] = {
    macro_rules! shims { ($($name:ident: $f:ident),*) => { [$((stringify!($name), $f as *const ())),*] } }
    shims!(kq_fault: kq_fault, kq_unbox64: kq_unbox64, kq_box64: kq_box64, kq_box_last: kq_box_last, kq_alloc: kq_alloc,
        kq_op0: kq_op, kq_op1: kq_op, kq_op2: kq_op, kq_op3: kq_op, kq_seg_suspend: kq_seg_suspend, kq_seg_resume: seg_resume)
};

/// What the lowerer gives, as words of the scratch memory it was read into.
struct Lowered { data: Vec<W>, codes: Vec<(usize, String)>, syms: std::collections::HashMap<String, usize>, unit: W, exports: Vec<W> }

/// Lowers SRC, a whole program when WORLD is a list of imports, with BY: the path of a lowerer image, or the lowering function's term to walk. The result lives in the returned memory.
fn lower_for(src: &[u8], state: u64, table: u64, world: W, by: W) -> Result<(Mem, Lowered), String> {
    let whole = if super::pair(world) { std::str::from_utf8(src).map_err(|e| e.to_string())?.to_string() } else { whole_program(src)? };
    let whole = if world == W::NIL { whole } else { format!("(world {} {whole}\n)", write(world)) };
    let text = match super::name(by) {
        Some(image) => lower_native(image.as_ref(), &whole, state, table)?,
        None => format!("(quote {})", super::run_source(format!("(let ((lower {})) (lower (quote {whole}\n) {state} {table} \"\"))", write(by)).as_bytes(), write)?),
    };
    let m = Mem::new();
    let Some(out) = super::read(&m, text.as_bytes())?.last().map(|&q| super::car(super::cdr(q))) else { return Err("clif: the lowerer wrote nothing".into()) };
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
    let quench = std::env::current_exe().map_err(|e| e.to_string()).map(|exe| if exe.ends_with("qx") { exe.with_file_name("quench") } else { exe })?;
    let run = std::process::Command::new(quench).arg(image).arg(&input).arg(state.to_string()).arg(table.to_string()).arg(&output).output().map_err(|e| e.to_string())?;
    let text = std::fs::read(&output);
    let _ = std::fs::remove_dir_all(&dir);
    let text = text.map_err(|_| format!("clif: the lowerer failed ({}): {}{}", run.status, String::from_utf8_lossy(&run.stdout), String::from_utf8_lossy(&run.stderr)))?;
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
const STATICS_AFTER: u64 = 0x0800_0000_0000;
/// The addresses of each compiler beside a program. All code stays where one call reaches the runtime's.
const CODE_APART: usize = 1 << 29;
const STATICS_APART: u64 = 1 << 26;
const MAGIC: &[u8; 8] = b"QKNATIV4";
/// Header bytes: magic, then table, code length, static length, ops fingerprint, code address, static address, runtime key, heap length, line marks length, and the function to start with, 0 for the main entry, or the length of an answer of `emit`.
const HEAD: usize = 88;
const PAGE: usize = crate::clif::code::PAGE;

/// A program in memory: where its functions are.
struct Placed { printed: Vec<(String, code::FuncId, Vec<String>)>, linked: code::Linked }

impl Placed {
    fn addr(&self, name: &str) -> Result<usize, String> {
        self.printed.iter().find(|(n, _, _)| n == name).map(|f| self.linked.addr(f.1)).ok_or_else(|| format!("clif: no {name}"))
    }
}

/// Puts the literals of LOW, its own texts with their hashes, where (%op-number OP) stands for the place of OP in OPS, at the next static address and its code into ARENA.
fn place(m: &Mem, low: &Lowered, arena: &mut code::Arena, keep: Option<std::path::PathBuf>, mapped: bool) -> Result<Placed, String> {
    let table = m.alloc_static(super::mem::K_BLOCK, low.data.len());
    let mut seen = std::collections::HashMap::new();
    for (i, &v) in low.data.iter().enumerate() {
        let op = super::pair(v) && super::name(super::car(v)) == Some("%op-number");
        let w = if op { let name = show(super::car(super::cdr(v))); W::uint(super::ops::find(&name).ok_or_else(|| format!("unknown op {name}"))? as u64) } else { super::copy(m, v, &mut seen) };
        super::mem::set(table, i + 1, w);
    }
    for w in m.texts(table.payload()) { super::ops::hash(m, w); }
    let mut module = code::Unit::new(print::isa()?, SHIMS.map(|(n, f)| (n, f as usize)), keep, mapped);
    let printed = print::print(low.unit, &mut module)?;
    let linked = module.link(arena, &low.syms)?;
    let placed = Placed { printed, linked };
    for (i, name) in &low.codes {
        super::mem::set(table, i + 1, super::mem::header(super::mem::K_CLO, 1));
        super::mem::set(table, i + 2, W(placed.addr(name)? as u64));
    }
    Ok(placed)
}

/// Prints LOWERED, a program linked to the running image whose table is the next static address, as an image on stdout for the program that asked for it. A page that is no image refuses.
pub fn emit(m: &Mem, lowered: W) -> Result<W, String> {
    use std::io::Write;
    let (at, code_at) = (m.static_next(), CODE_NEXT.get());
    let code = decode(lowered).and_then(|low| crate::clif::image::emit(code_at, |arena| {
        let placed = place(m, &low, arena, None, false)?;
        Ok([placed.addr("main")?; crate::clif::image::ENTRIES])
    })).and_then(|code| if code_at + code.len() > ENDS.get().0 || m.static_next() > ENDS.get().1 { Err("no addresses left".into()) } else { Ok(code) });
    let mut out = vec![0; PAGE];
    if let Ok(code) = &code {
        out = file([at, code.len() as u64, m.static_next() - at, OPS_FINGERPRINT, code_at as u64, at, KEY.get(), 0, 0, 0], code, [(at, (m.static_next() - at) as usize), (0, 0), (0, 0)]);
        let len = out.len() as u64;
        out[HEAD - 8..HEAD].copy_from_slice(&len.to_le_bytes());
        CODE_NEXT.set((code_at + code.len()).next_multiple_of(PAGE));
    }
    m.static_from(m.static_next().next_multiple_of(PAGE as u64));
    std::io::stdout().write_all(&out).and_then(|()| std::io::stdout().flush()).map(|()| super::sys::yes(code.is_ok())).map_err(|e| e.to_string())
}

/// Gives this process, the I-th compiler beside a program, addresses that no other one uses.
pub fn apart(m: &Mem, i: usize) {
    let (code, literals) = (CODE_BASE as usize + i * CODE_APART, CODE_BASE + STATICS_AFTER + i as u64 * STATICS_APART);
    CODE_NEXT.set(CODE_NEXT.get().max(code));
    m.static_from(m.static_next().max(literals));
    ENDS.set((code + CODE_APART, literals + STATICS_APART));
}

/// The process of a compiler. It ends with the program, for which it works: nothing runs what it would still make.
struct Beside(std::process::Child);
impl Drop for Beside { fn drop(&mut self) { let _ = self.0.kill(); } }

/// Starts this quench again with WORDS and I: the I-th compiler beside the program, when a processor is left for it. It reads what `ask` writes, and the images it prints follow each other in a file in memory.
pub fn beside(i: usize, words: W) -> std::io::Result<()> {
    use std::process::{Command, Stdio};
    if i > 0 && i + 1 >= std::thread::available_parallelism()?.get() { return Err(std::io::ErrorKind::QuotaExceeded.into()) }
    let file = code::unnamed()?;
    let mut child = Command::new(std::env::current_exe()?).args(items(words).into_iter().map(show)).arg(i.to_string()).stdin(Stdio::piped()).stdout(file.try_clone()?).stderr(Stdio::null()).spawn()?;
    HELPERS.with_borrow_mut(|h| h.extend(child.stdin.take().map(|to| (to, file, 0, Beside(child)))));
    Ok(())
}

pub fn ask(i: usize, text: &[u8]) -> bool {
    use std::io::Write;
    HELPERS.with_borrow_mut(|h| h.get_mut(i).is_some_and(|h| h.0.write_all(&[&text.len().to_le_bytes(), text].concat()).is_ok()))
}

/// The next answer of the I-th compiler: 0 when it is not there yet, 1 when it refuses or has died, or 2 for code that `link` can take now as the image that follows.
pub fn told(i: usize) -> std::io::Result<u64> {
    HELPERS.with_borrow_mut(|h| {
        let Some((_, file, at, child)) = h.get_mut(i) else { return Ok(1) };
        let len = file.metadata()?.len() - *at;
        if len < PAGE as u64 { std::thread::yield_now(); return Ok(u64::from(child.0.try_wait()?.is_some())) }
        let mut span = Span { file: file.try_clone()?, at: *at, len };
        let head = head(&span).ok();
        let len = head.map_or(PAGE as u64, |h| h[10]);
        if span.len < len { return Ok(0) }
        (span.len, *at) = (len, *at + len);
        REST.set(Some(span));
        Ok(1 + u64::from(head.is_some()))
    })
}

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
pub fn image(src: &[u8], world: W, by: W) -> Result<(Vec<u8>, String, String), String> {
    let host = super::name(world) == Some("host");
    let base = if !host { CODE_BASE } else if HOST.get() == HOST_BASES[0] { HOST_BASES[1] } else { HOST_BASES[0] };
    let m = Mem::at(base + STATICS_AFTER);
    let (imports, code_base, key) = match items(world).into_iter().map(|w| (w, super::int(w))).collect::<Vec<_>>()[..] {
        [(imports, _), (_, Some(code)), (_, Some(statics)), (_, Some(key)), (texts, _)] => { items(texts).into_iter().for_each(|t| { super::ops::keep(&m, super::car(t), super::cdr(t)); }); m.static_from(statics as u64); (imports, code as u64, key as u64) }
        _ if host => (W::NIL, base, 0),
        _ => (world, base, 0),
    };
    let at = m.static_next();
    let (_scratch, low) = lower_for(src, m.state_addr(), at, imports, by)?;
    let (mut map, mut rows) = (String::new(), Vec::new());
    let code = crate::clif::image::emit(code_base as usize, |arena| {
        let placed = place(&m, &low, arena, std::env::current_exe().ok().filter(|exe| exe.ends_with("qx")).map(|exe| exe.with_file_name("qx-fn")), true)?;
        let linked = &placed.linked;
        let mut printed: Vec<_> = placed.printed.iter().collect();
        printed.sort_by_key(|f| linked.addr(f.1));
        map = printed.into_iter().map(|(n, f, lets)| format!("{:x} {n}\n", linked.addr(*f)) + &linked.runs[*f as usize].iter().map(|(at, op)| match op.split_once('#') { Some((op, k)) => format!("{at:x} {n} {op} {}\n", k.parse::<usize>().ok().and_then(|k| lets.get(k - 1)).map_or("", |s| s)), None => format!("{at:x} {n} {op}\n") }).collect::<String>()).collect();
        rows = low.exports.iter().map(|&row| {
            let row = items(row);
            let addr = |s: String| low.syms.get(&s).ok_or_else(|| format!("clif: no address for {s}"));
            let label = show(row[2]);
            let mut texts: Vec<String> = row.iter().map(|&w| write(w)).collect();
            match show(row[1]).as_str() {
                "fn" => texts.insert(2, format!("({} {})", addr(format!("fobj:{label}"))?, placed.addr(&label)?)),
                "stub" => texts.insert(2, placed.addr(&label)?.to_string()),
                "value" | "pair" => texts.insert(2, addr(format!("g:{label}"))?.to_string()),
                _ => {}
            }
            Ok(format!("({})", texts.join(" ")))
        }).collect::<Result<Vec<String>, String>>()?;
        Ok([placed.addr("main")?, placed.addr("kq.apply1")?])
    })?;
    let texts = m.texts(at).into_iter().map(|w| format!("({} . {})", super::write_text(super::mem::str_bytes(w)), w.payload())).collect::<Vec<_>>().join(" ");
    let made = if code_base == base { m.made() } else { [(at, (m.static_next() - at) as usize), (0, 0), (0, 0)] };
    let key = if key == 0 { std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(), (&code, bytes_of(made[0]))) >> 16 } else { key };
    let head = |made: [(u64, usize); 3], start: u64| [at, code.len() as u64, made[0].1 as u64, OPS_FINGERPRINT, code_base, made[0].0, key, made[1].1 as u64, made[2].1 as u64, start];
    let mut out = file(head(made, 0), &code, made);
    let end = |n: u64| n.next_multiple_of(PAGE as u64) as i64;
    let links = if rows.is_empty() { String::new() } else { format!("(({}) {} {} {} ({texts}))", rows.join(" "), end(code_base + code.len() as u64), end(m.static_next()), key as i64) };
    drop(m);
    if super::name(world).is_some() && !host {
        let path = std::env::temp_dir().join(format!("qx-ready-{}-{:?}.img", std::process::id(), std::thread::current().id()));
        std::fs::write(&path, &out).map_err(|e| e.to_string())?;
        let ready = Span::whole(&path.to_string_lossy()).and_then(|span| run_with(Vec::new(), move || run_here(span, |w| w.0)));
        let _ = std::fs::remove_file(&path);
        let Done(start, m, _code) = ready?;
        // What main kept in its frame is dead now: no collection of a run may read it.
        m.set_st(super::mem::S_REGS_TOP, W::uint(m.st(super::mem::S_REGS_LO).payload() + 8));
        let made = m.made();
        out = file(head(made, start), &code, made);
    }
    Ok((out, map, links))
}

fn bytes_of((at, n): (u64, usize)) -> &'static [u8] { if n == 0 { &[] } else { unsafe { std::slice::from_raw_parts(at as *const u8, n) } } }

/// What a program evaluated to, with the memory and the code it needs.
struct Done(u64, Mem, crate::clif::image::Executable);
unsafe impl Send for Done {}

const STACK_BYTES: usize = 1 << 32;

pub fn run_file(path: &str, args: Vec<String>, say: fn(W) -> Result<String, String>) -> Result<String, String> { run_image(Span::whole(path)?, args, say) }

/// Runs IMAGE and gives its value as SAY makes it a text.
pub fn run_image(image: Span, args: Vec<String>, say: fn(W) -> Result<String, String>) -> Result<String, String> {
    let done = run_with(args, move || run_here(image, value))?;
    say(W(done.0))
}

/// Runs IMAGE as this process's one program: like run_image, but on this thread, because starting another takes longer than starting a program.
pub fn run_alone(image: Span, args: Vec<String>, say: fn(W) -> Result<String, String>) -> Result<String, String> {
    struct Call(Option<(Span, fn(W) -> Result<String, String>)>, Result<String, String>);
    extern "C" fn body(call: &mut Call) { if let Some((image, say)) = call.0.take() { call.1 = run_here(image, value).and_then(|done| say(W(done.0))) } }
    let bytes = STACK_BYTES.min(super::mem::room() as usize) & !(SEG_PAGE - 1);
    let low = unsafe { libc::mmap(std::ptr::null_mut(), bytes, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0) };
    if low == libc::MAP_FAILED || unsafe { libc::mprotect(low, SEG_PAGE, libc::PROT_NONE) } != 0 { return Err(std::io::Error::last_os_error().to_string()) }
    super::sys::set_args(args);
    let mut call = Call(Some((image, say)), Err(String::new()));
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
fn head(span: &Span) -> Result<[u64; HEAD / 8], String> {
    let b = span.read(0, HEAD).ok().filter(|b| b.starts_with(MAGIC)).ok_or("not a native image")?;
    Ok(std::array::from_fn(|i| u64::from_le_bytes(b.as_chunks().0[i])))
}

/// Maps an image over its addresses and tells it where the host is. A runtime brings the memory it starts; a linked program joins the running one, and its key names the runtime it belongs to.
fn map_in(span: &Span, head: [u64; HEAD / 8], runtime: Option<&mut Mem>) -> Result<crate::clif::image::Executable, String> {
    let word = |i: usize| head[i];
    let (table, code_len, statics_len) = (word(1), word(2), word(3));
    if word(4) != OPS_FINGERPRINT {
        return Err("the image was built for another quench".into());
    }
    if runtime.is_none() && KEY.get() != word(7) || runtime.is_some() != [CODE_BASE, HOST_BASES[0], HOST_BASES[1]].contains(&word(5)) {
        return Err("the program was linked to another runtime".into());
    }
    let layout = (|| {
        let code_at = HEAD.next_multiple_of(PAGE);
        let st_at = code_at.checked_add(usize::try_from(code_len).ok()?)?.next_multiple_of(PAGE);
        let end = [statics_len, word(8), word(9)].into_iter().try_fold(st_at, |at, n| at.checked_add(usize::try_from(n).ok()?)?.checked_next_multiple_of(PAGE))?;
        (end as u64 <= span.len).then_some((code_at, st_at, end))
    })();
    let Some((code_at, st_at, end)) = layout else { return Err("not a native image".into()) };
    if runtime.is_some() {
        TABLE.set(table);
        KEY.set(word(7));
        let rest = Span { file: span.file.try_clone().map_err(|e| e.to_string())?, at: span.at + end as u64, len: span.len - end as u64 };
        REST.set((rest.len > 0).then_some(rest));
    }
    CODE_NEXT.set((word(5) + code_len).next_multiple_of(PAGE as u64) as usize);
    let arena = code::Arena::file(word(5) as usize, &span.file, span.at + code_at as u64, code_len as usize).map_err(|e| e.to_string())?;
    if let Some(m) = runtime {
        m.map_made(&span.file, span.at + st_at as u64, [statics_len as usize, word(8) as usize, word(9) as usize])?;
        START.set(word(10));
    } else {
        crate::clif::code::map_file(word(6) as usize, &span.file, span.at + st_at as u64, (statics_len as usize).next_multiple_of(PAGE), true).map_err(|e| e.to_string())?;
        mem().static_from((word(6) + statics_len).next_multiple_of(PAGE as u64));
    }
    unsafe { crate::clif::image::start(arena, SHIMS.into_iter().map(|s| s.1 as usize)) }
}

#[inline(never)]
fn run_here(span: Span, finish: fn(W) -> u64) -> Result<Done, String> {
    let head = head(&span)?;
    let base = Some(head[5]).filter(|b| HOST_BASES.contains(b));
    HOST.set(base.unwrap_or(0));
    let mut m = Mem::reserved(base.unwrap_or(CODE_BASE) + STATICS_AFTER);
    let code = map_in(&span, head, Some(&mut m))?;
    APPLY1.set(code.entry(1));
    MEM.set(&m);
    let main: extern "C" fn() -> u64 = unsafe { std::mem::transmute(code.entry(0)) };
    let w = finish(W(match START.get() { 0 => main(), start => start }));
    MEM.set(std::ptr::null());
    Ok(Done(w, m, code))
}

/// Maps a program that was linked to the running image and returns what it evaluates to: the image file at PATH, or with no path the image that follows the running one, if there is one.
pub fn link(path: &str) -> Result<W, String> {
    let Some(span) = (if path.is_empty() { REST.take() } else { Some(Span::whole(path)?) }) else { return Ok(W::NIL) };
    let code = std::mem::ManuallyDrop::new(map_in(&span, head(&span)?, None)?);
    let main: extern "C" fn() -> u64 = unsafe { std::mem::transmute(code.entry(0)) };
    Ok(W(main()))
}

// A program's stack and its roots together stay under 75 MB, however deep it calls.
const SEG_STACK: usize = 56 << 20;
const SEG_REGS: usize = 10 << 20;
const SEG_PAGE: usize = 64 << 10;
const SEG_ROOM: usize = 64 << 10;
const SEG_BYTES: usize = SEG_PAGE + SEG_REGS + SEG_PAGE + SEG_STACK;
// What a segment really touches: its top frame, its first roots page and the stack pages a body uses.
const SEG_TOUCH: u64 = super::mem::layout("SEG-TOUCH");

struct Seg { base: usize, sp: u64, parent_sp: u64, parent: (W, W), regs: (W, W), f: u64, out: Option<(u64, u64)>, k: u64, gcs: u64, queued: bool, marks: Vec<Mark> }

// All segment state of this thread in one record, reached without a borrow: a QC call made while
// it is in use may switch segments, so no access lives across apply1 or seg_switch.
struct Segs { all: Vec<Seg>, free: Vec<usize>, cur: Vec<usize>, swept: u64, susp: Vec<usize>, marks: Vec<Mark>, room: Option<usize> }
thread_local! { static SEGS: std::cell::UnsafeCell<Segs> = const { std::cell::UnsafeCell::new(Segs { all: Vec::new(), free: Vec::new(), cur: Vec::new(), swept: 0, susp: Vec::new(), marks: Vec::new(), room: None }) }; }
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
struct Mark { save: u64, top: W }

fn reader_slot() -> *mut u64 { mem().st(super::mem::S_REGS_LO).payload() as *mut u64 }

fn mark_close(m: &Mark) {
    unsafe { *reader_slot() = *(m.top.payload() as *const u64) };
    mem().set_st(super::mem::S_REGS_TOP, m.top);
}

extern "C" fn mark_body(f: u64) -> u64 {
    let r = apply1(f, W::NIL.0);
    let m = segs().marks.pop().unwrap();
    mark_close(&m);
    r
}

pub fn seg_mark(v: W, f: W) -> W {
    let mut sp = 0u64;
    let top = mem().st(super::mem::S_REGS_TOP);
    unsafe { *(top.payload() as *mut u64) = *reader_slot(); *reader_slot() = v.0 };
    mem().set_st(super::mem::S_REGS_TOP, W::uint(top.payload() + 8));
    segs().marks.push(Mark { save: &raw mut sp as u64, top });
    W(unsafe { seg_switch(&raw mut sp, 0, f.0) })
}

#[cfg(target_arch = "x86_64")]
const SEG_FRAME: (usize, usize) = (64, 48);
#[cfg(target_arch = "aarch64")]
const SEG_FRAME: (usize, usize) = (160, 88);

fn seg_with<R>(id: usize, f: impl FnOnce(&mut Seg) -> R) -> R { f(&mut segs().all[id]) }
fn seg_cur() -> usize { *segs().cur.last().unwrap_or_else(|| die("shift outside reset")) }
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
        if dead { if seg.k != 0 { seg.k = 0; free.push(id) } seg.queued = false }
        !dead
    });
}

// A segment counts as allocated from its start until it ends by itself, so dropped ones bring the next collection nearer whether they were new or used again.
fn seg_spent(change: impl FnOnce(u64, u64) -> u64) { mem().set_st(super::mem::S_SPENT, W::uint(change(mem().st(super::mem::S_SPENT).payload(), SEG_TOUCH))) }

fn seg_new(f: u64) -> usize {
    seg_spent(u64::saturating_add);
    if segs().free.is_empty() { seg_sweep() }
    let id = segs().free.pop().unwrap_or_else(|| {
        let p = unsafe { libc::mmap(std::ptr::null_mut(), SEG_BYTES, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0) };
        if p == libc::MAP_FAILED {
            let h = mem().st(super::mem::S_OVERFLOW);
            if mem().is(h, super::mem::K_CLO) { apply1(h.0, W::NIL.0); }
            die("cannot map a stack segment")
        }
        unsafe { libc::mprotect(p, SEG_PAGE, libc::PROT_NONE); libc::mprotect(p.cast::<u8>().add(SEG_PAGE + SEG_REGS).cast(), SEG_PAGE, libc::PROT_NONE) };
        let seg = Seg { base: p as usize, sp: 0, parent_sp: 0, parent: (W::NIL, W::NIL), regs: (W::NIL, W::NIL), f: 0, out: None, k: 0, gcs: 0, queued: false, marks: Vec::new() };
        segs().all.push(seg);
        segs().all.len() - 1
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
        (s.sp, s.regs, s.f, s.out) = (sp as u64, (W::uint(r), W::uint(r + 8)), f, None);
        s.marks.clear();
    });
}

/// Opens the upper three quarters of the guard below a stack for a collection, or closes them again.
fn room_open(stack: Option<usize>) {
    let (at, prot) = match (stack, segs().room) { (Some(at), _) => (at, libc::PROT_READ | libc::PROT_WRITE), (None, Some(at)) => (at, libc::PROT_NONE), _ => return };
    unsafe { libc::mprotect((at + SEG_PAGE / 4) as *mut libc::c_void, SEG_PAGE / 4 * 3, prot) };
    segs().room = stack;
}

extern "C" fn seg_overflow(_: libc::c_int, info: *mut libc::siginfo_t, _: *mut libc::c_void) {
    let addr = unsafe { (*info).si_addr() } as usize;
    let id = segs().cur.last().copied();
    let h = mem().st(super::mem::S_OVERFLOW);
    let Some(id) = id.filter(|&i| (segs().all[i].base..segs().all[i].base + 2 * SEG_PAGE + SEG_REGS).contains(&addr)) else { die("segmentation fault") };
    if !mem().is(h, super::mem::K_CLO) { die("stack overflow") }
    // A collection that began at the end of the stack finishes in the guard's room: no handler ever sees a heap in the middle of one.
    let stack = seg_with(id, |s| s.base + SEG_PAGE + SEG_REGS);
    if mem().st(super::mem::S_IN_REFILL).payload() == 1 && segs().room.is_none() && addr >= stack + SEG_PAGE / 4 { return room_open(Some(stack)) }
    room_open(None);
    // With a mark open, the frames above it are gone: the handler runs just below the mark and its raise exits to it.
    // A mark too near the end of the stack or of the roots could not hold the handler: it is closed and the next one takes the error.
    // So is a mark whose own switch overflowed before it saved its stack pointer (still 0).
    let (lo, hi) = seg_with(id, |s| (s.base + 2 * SEG_PAGE + SEG_REGS, s.base + SEG_PAGE + SEG_REGS));
    let room = |m: &Mark| (unsafe { *(m.save as *const u64) } as usize).checked_sub(lo).is_some_and(|n| n >= SEG_ROOM) && hi - m.top.payload() as usize >= SEG_ROOM / 8;
    while segs().marks.last().is_some_and(|x| !room(x)) { let m = segs().marks.pop().unwrap(); mark_close(&m) }
    if let Some(&Mark { save, top }) = segs().marks.last() {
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
    let (lo, top) = seg_with(id, |s| { s.parent = parent; s.regs });
    unsafe { *((lo.payload() - 16) as *mut u64) = parent.0.0; *((lo.payload() - 8) as *mut u64) = parent.1.0 };
    m.set_st(super::mem::S_REGS_LO, lo);
    m.set_st(super::mem::S_REGS_TOP, top);
    let st = segs();
    st.cur.push(id);
    std::mem::swap(&mut st.marks, &mut st.all[id].marks);
    let (save, to) = (&raw mut st.all[id].parent_sp, st.all[id].sp);
    let r = unsafe { seg_switch(save, to, v) };
    let st = segs();
    std::mem::swap(&mut st.marks, &mut st.all[id].marks);
    st.cur.pop();
    m.set_st(super::mem::S_REGS_LO, parent.0);
    m.set_st(super::mem::S_REGS_TOP, parent.1);
    match seg_with(id, |s| s.out.take()) {
        Some((g, k)) => apply1(g, k),
        None => { segs().free.push(id); seg_spent(u64::saturating_sub); r }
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
    let Some(m) = segs().marks.pop() else { seg_leave(seg_cur(), r) };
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
