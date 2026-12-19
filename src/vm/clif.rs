//! Dev-time handler override (feature `clif`): the op handlers `crate::clif` compiled from the Blocks
//! on disk replace the release ones, every op and every variant, so a chain that enters compiled
//! code stays in it: cells hold the compiled handlers themselves, which dispatch to each other in
//! Cranelift's tail convention. One entry gate of a few instructions moves `execute`'s arguments
//! (`vm`, `pc`, `base` in r12, r13, r14 for `rust-preserve-none`) into that convention.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::block::{Atom, Ref};
use crate::clif::region::RegionCell;
use crate::clif::{Field, Host, HostShim, Layout, Program, TRAMPOLINES};

use super::Vm;
use super::code::{A_BYTE, B_HALF, C_HALF, HEAD, I, SITE, SITE_WORDS, jumps, words};
use super::frame::Ci;
use super::ops::{shims, specialized};
use super::run::Status;
use super::site::Fact;
use super::wire::{Shape, Shim};
use crate::op::{COUNT, NAMES, Op};
use crate::value::Value;

/// A symbol resolver: a symbol's address in the loaded binary, if it has one.
type Resolver<'a> = Option<&'a dyn Fn(&str) -> Option<usize>>;

/// The compiled handler of each op (by opcode), then of each variant (at `COUNT + slot(op, fact)`;
/// 0 where the op has none).
static BODIES: OnceLock<Vec<usize>> = OnceLock::new();

/// The entry trampoline and the stub and tier-up trampolines' addresses, installed with `BODIES`:
/// compiled into the image (`adopt`), or by `install`.
static TRAMPS: OnceLock<(EnterFn, usize, usize)> = OnceLock::new();

/// Whether functions get tier-up stubs: the handlers are compiled and regions may be made. Set by
/// `install` (dev) and by `adopt` of a run that allows machine code (the default; `--no-jit` is off).
static TIERED: AtomicBool = AtomicBool::new(false);

/// What regions are printed from: the host and the program the handlers were compiled from, and
/// each compiled handler's name by its address. Built by `install`, or on the first tier-up
/// (`source`) from the op Blocks this binary carries.
struct Source {
    host: Host,
    prog: Program,
    names: HashMap<usize, String>,
}

/// The source regions are printed from, built once: by `install`, or on the first tier-up. Its
/// unfolding runs a VM of its own, so the build runs with tiering off (that VM's functions are not
/// regions to make).
static SOURCE: OnceLock<Result<Source, String>> = OnceLock::new();

/// The op Blocks this binary carries (`qc_ops!`'s source), and the unfolding of their prims, which
/// regions are printed from when no dev session installed them.
const UNFOLD_TEXT: &str = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/qc/unfold-prims.qc"));

fn slot(op: Op, fact: Fact) -> usize {
    op as usize * Fact::ALL.len() + fact as usize
}

/// Each handler in the host's order: its table slot, its name (`Op`, or `Op:Fact` for a variant)
/// and its cell's words.
fn handler_list() -> Vec<(usize, String, usize)> {
    let ops = (0..COUNT).map(|i| (i, NAMES[i].to_string(), words(Op::from_u8(i as u8).expect("an op"))));
    let vars = variants().into_iter().map(|(op, f)| (COUNT + slot(op, f), format!("{}:{f:?}", NAMES[op as usize]), words(op)));
    ops.chain(vars).collect()
}

/// The handler table from the compiled handlers in `handler_list()`'s order.
fn table(compiled: impl Iterator<Item = usize>) -> Vec<usize> {
    let mut t = vec![0; COUNT * (1 + Fact::ALL.len())];
    handler_list().into_iter().zip(compiled).for_each(|((i, _, _), w)| t[i] = w);
    t
}

/// Installs the compiled handlers (`bodies` in `handler_list()`'s order) and the trampolines
/// `[enter, stub, tier]`. Call before the first `Vm::new`.
fn set_compiled(bodies: impl Iterator<Item = usize>, [enter, stub, tier]: [usize; TRAMPOLINES]) -> Result<(), String> {
    BODIES.set(table(bodies)).map_err(|_| "handlers already installed")?;
    // SAFETY: `enter` is `ql_enter_c`, compiled with the C ABI `(I64, I64, I64) -> I8`.
    let enter: EnterFn = unsafe { std::mem::transmute::<usize, EnterFn>(enter) };
    TRAMPS.set((enter, stub, tier)).map_err(|_| "handlers already installed".to_string())
}

/// The installed trampolines (`set_compiled`'s).
fn tramps() -> &'static (EnterFn, usize, usize) {
    TRAMPS.get().expect("the trampolines of the installed handlers")
}

/// The entries a tier-up stub counts before its function is compiled into a region.
const HOT: u32 = 1000;

/// A tier-up stub: the handler word its cell held, its entry count, and its function (the address of
/// the function's code).
struct Stub {
    saved: usize,
    count: u32,
    func: usize,
}

/// A function with stubs: its cells' word offsets, and the addresses of its stubs.
struct Func {
    starts: Box<[u32]>,
    stubs: Vec<usize>,
}

/// The tier-up side table: each stub's cell by its address, and each function by its code's.
#[derive(Default)]
struct Tiers {
    stubs: Words<Stub>,
    funcs: Words<Func>,
    /// The functions whose regions compile: the job's number and each cell's handler word then.
    jobs: Words<(u64, Vec<usize>)>,
    next_job: u64,
}

/// A map keyed by addresses.
type Words<V> = HashMap<usize, V, std::hash::BuildHasherDefault<crate::hash::WordHasher>>;

/// A region to compile off the running thread: its function, the job's number, its cells.
struct Job {
    func: usize,
    id: u64,
    cells: Vec<RegionCell>,
}

/// The compiled regions not placed yet: function, job number, entry (None: it did not print).
static DONE: Mutex<Vec<(usize, u64, Option<usize>)>> = Mutex::new(Vec::new());

/// Whether `DONE` may hold a region: a stub of a compiling function looks no further until then.
static ANY_DONE: AtomicBool = AtomicBool::new(false);

/// The compiling thread's queue, started with the first job.
static QUEUE: OnceLock<Mutex<std::sync::mpsc::Sender<Job>>> = OnceLock::new();

/// Sends `job` to the compiling thread.
fn submit(job: Job) {
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        std::thread::Builder::new()
            .name("ql-regions".into())
            .stack_size(64 << 20)
            .spawn(move || {
                crate::image::alloc::side_thread();
                for job in rx {
                    let entry = SOURCE
                        .get()
                        .and_then(|s| s.as_ref().ok())
                        .and_then(|src| crate::clif::region::compile_region(&src.host, &src.prog, &job.cells).ok());
                    DONE.lock().unwrap_or_else(|e| e.into_inner()).push((job.func, job.id, entry));
                    ANY_DONE.store(true, Ordering::Release);
                }
            })
            .expect("the region compiling thread");
        Mutex::new(tx)
    });
    // A closed queue (its thread gone) leaves the function as it is.
    let _ = queue.lock().unwrap_or_else(|e| e.into_inner()).send(job);
}

static TIERS: Mutex<Option<Tiers>> = Mutex::new(None);

pub type EnterFn = extern "C" fn(&mut Vm, *const u64, *mut Value) -> Status;

/// The C side of `ql_stub_c`.
extern "C" fn ql_stub_translate(vm: &mut Vm, pc: *const u64) -> *const u64 {
    // SAFETY: `ql_stub_c` runs only as a stub cell's handler, for the call being made.
    unsafe { super::fun::translated(vm, pc) }
}

/// The C side of `ql_tier_c`: counts the entry at the stub cell `pc` and returns the handler to
/// run: the one the cell replaced while its function is cold or its region compiles, the region's
/// once placed. At `HOT` the function's cells go to the compiling thread; a later entry places the
/// region it finished.
extern "C" fn ql_tier_up(_vm: &mut Vm, pc: *const u64) -> usize {
    let at = pc as usize;
    let (saved, func) = {
        let mut guard = TIERS.lock().unwrap_or_else(|e| e.into_inner());
        let t = guard.get_or_insert_with(Tiers::default);
        let stub = t.stubs.get_mut(&at).expect("a tier-up stub's cell");
        stub.count = stub.count.saturating_add(1);
        if stub.count < HOT {
            return stub.saved;
        }
        let (saved, func) = (stub.saved, stub.func);
        if t.jobs.contains_key(&func) {
            if !ANY_DONE.load(Ordering::Acquire) {
                return saved;
            }
            return finished(t, func).unwrap_or(saved);
        }
        (saved, func)
    };
    // Built outside the tables' lock: building it drops Funs, which retire their records.
    let src = source();
    let mut guard = TIERS.lock().unwrap_or_else(|e| e.into_inner());
    let t = guard.get_or_insert_with(Tiers::default);
    match src.and_then(|src| snapshot(t, func, src)) {
        Some((cells, words)) => {
            let id = t.next_job;
            t.next_job += 1;
            t.jobs.insert(func, (id, words));
            submit(Job { func, id, cells });
            saved
        }
        None => place(t, func, None, &[]).unwrap_or(saved),
    }
}

/// The cells of the function at `func` as a region prints them, and each one's handler word.
fn snapshot(t: &Tiers, func: usize, src: &Source) -> Option<(Vec<RegionCell>, Vec<usize>)> {
    let f = t.funcs.get(&func)?;
    let mut words = Vec::new();
    let cells = f
        .starts
        .windows(2)
        .map(|w| {
            let addr = func + w[0] as usize * size_of::<u64>();
            let n = (w[1] - w[0]) as usize;
            // SAFETY: a cell of the function's code, which lives as long as its `Fun`.
            let image: Box<[u64]> = unsafe { std::slice::from_raw_parts(addr as *const u64, n) }.into();
            let word = t.stubs.get(&addr).map_or(image[0] as usize, |s| s.saved);
            words.push(word);
            Some(RegionCell { addr, op: src.names.get(&word)?.clone(), words: n, image })
        })
        .collect::<Option<Vec<_>>>()?;
    Some((cells, words))
}

/// The region of `func` its job finished, placed (`place`) with the handler words its cells were
/// printed with.
fn finished(t: &mut Tiers, func: usize) -> Option<usize> {
    let id = t.jobs.get(&func)?.0;
    let entry = {
        let mut done = DONE.lock().unwrap_or_else(|e| e.into_inner());
        let i = done.iter().position(|&(f, j, _)| f == func && j == id)?;
        let entry = done.swap_remove(i).2;
        if done.is_empty() {
            ANY_DONE.store(false, Ordering::Relaxed);
        }
        entry
    };
    let (_, words) = t.jobs.remove(&func)?;
    place(t, func, entry, &words)
}

/// The source regions are printed from, built on the first tier-up unless `install` set it.
fn source() -> Option<&'static Source> {
    SOURCE
        .get_or_init(|| {
            let tiered = TIERED.swap(false, Ordering::Relaxed);
            let built = build_source();
            TIERED.store(tiered, Ordering::Relaxed);
            built
        })
        .as_ref()
        .ok()
}

fn build_source() -> Result<Source, String> {
    let prog = unfolded(&[super::ops::SOURCE.as_bytes().to_vec()], UNFOLD_TEXT)?;
    Ok(Source::new(host(None)?, prog))
}

impl Source {
    fn new(host: Host, prog: Program) -> Source {
        Source { host, prog, names: names() }
    }
}

/// Each installed handler's name by its address.
fn names() -> HashMap<usize, String> {
    let Some(bodies) = BODIES.get() else { return HashMap::new() };
    handler_list().into_iter().map(|(i, name, _)| (bodies[i], name)).collect()
}

/// Points the cells of the function at `func` at its region `entry`, or, when it did not print,
/// puts the cells' handlers back; its stubs and record go. A cell whose handler word changed since
/// the region printed it (`printed`: each cell's word then) keeps the new word: the region enters
/// a revertible cell only through its word, and a cell it jumps to was printed generic or with a
/// fact the change only adds to (an inline cache's variant). Returns the entry.
fn place(t: &mut Tiers, func: usize, entry: Option<usize>, printed: &[usize]) -> Option<usize> {
    let f = t.funcs.remove(&func)?;
    let cells = f.starts.iter().take(f.starts.len() - 1).map(|w| func + *w as usize * size_of::<u64>());
    for (i, addr) in cells.enumerate() {
        let word = t.stubs.remove(&addr).map_or_else(
            // SAFETY: a cell of the function's code, alive with its `Fun`.
            || unsafe { *(addr as *const u64) } as usize,
            |s| s.saved,
        );
        let to = match entry {
            Some(e) if printed.get(i) == Some(&word) => e,
            _ => word,
        };
        // SAFETY: as above; a cell's first word.
        unsafe { *(addr as *mut u64) = to as u64 };
    }
    entry
}

/// If cell `c` holds a tier-up stub, makes `h` the handler its stub runs and returns true.
///
/// # Safety
/// `c` is a live translated cell.
pub unsafe fn restub(c: *mut u64, h: u64) -> bool {
    // SAFETY: as this function's contract.
    if TRAMPS.get().is_none_or(|t| unsafe { *c } as usize != t.2) {
        return false;
    }
    let mut guard = TIERS.lock().unwrap_or_else(|e| e.into_inner());
    match guard.as_mut().and_then(|t| t.stubs.get_mut(&(c as usize))) {
        Some(stub) => {
            stub.saved = h as usize;
            true
        }
        None => false,
    }
}

/// The handler word of a function's stub cell: `ql_stub_c` once compiled handlers run, else `release`.
pub fn stub_word(release: usize) -> usize {
    if BODIES.get().is_some() { tramps().1 } else { release }
}

/// The compiled entry trampoline once compiled handlers are installed.
pub fn enter_fn() -> Option<EnterFn> {
    BODIES.get().map(|_| tramps().0)
}

/// Every (op, fact) with a variant handler, in a fixed order.
fn variants() -> Vec<(Op, Fact)> {
    let ops = (0..COUNT).filter_map(|i| Op::from_u8(i as u8));
    ops.flat_map(|op| Fact::ALL.into_iter().filter(move |&f| specialized(op, f).is_some()).map(move |f| (op, f))).collect()
}

/// The handler word of `op`'s cell: the compiled one, else `release`.
pub fn handler_word(op: usize, release: usize) -> usize {
    BODIES.get().map_or(release, |b| b[op])
}

/// The handler word of `op`'s variant for `fact`: the compiled one, else `release`.
pub fn variant_word(op: Op, fact: Fact, release: usize) -> usize {
    BODIES.get().map_or(release, |b| b[COUNT + slot(op, fact)])
}

fn field(offset: usize, bytes: u8) -> Field {
    Field { offset: offset as i32, bytes }
}

/// Each handler's name (`Op` or `Op:Fact`) and its cell's words: the ops, then the variants.
fn handlers() -> Vec<(String, usize)> {
    handler_list().into_iter().map(|(_, name, w)| (name, w)).collect()
}

/// The host's description for the printer. With a `resolve` over a binary's symbols (the
/// bootstrap's), the shims are the addresses it has them at; without, this process's.
fn host(resolve: Resolver<'_>) -> Result<Host, String> {
    let at = |symbol: &str, here: usize| match resolve {
        None => Ok(here),
        Some(r) => r(symbol).ok_or_else(|| format!("the binary has no symbol {symbol}")),
    };
    let shims = shims::table().into_iter().map(|s: Shim| Ok(HostShim { name: s.name, addr: at(s.symbol, s.addr)?, nargs: s.nargs, coded: s.shape == Shape::Coded })).collect::<Result<Vec<_>, String>>()?;
    let callback = |name: &'static str, addr: usize| at(name, addr).map(|a| (name, a));
    let half = size_of::<u16>();
    Ok(Host {
        handlers: handlers(),
        shims,
        callbacks: [callback("ql_stub_translate", ql_stub_translate as *const () as usize)?, callback("ql_tier_up", ql_tier_up as *const () as usize)?],
        consts: shims::consts(),
        layout: Layout {
            head: HEAD,
            site: SITE,
            site_words: SITE_WORDS,
            a: field(A_BYTE, 1),
            b: field(B_HALF * half, half as u8),
            c: field(C_HALF * half, half as u8),
            vm_ci: std::mem::offset_of!(Vm, ci) as i32,
            ci_pc: std::mem::offset_of!(Ci, pc) as i32,
        },
        done: Status::Done as i64,
        error: Status::Error as i64,
    })
}

/// Compiles the Blocks in `sources` and installs their handlers: every op and variant, or none.
/// Call before the first `Vm::new`: cells translated earlier keep the handlers they got. Returns
/// the number of handlers.
pub fn install(sources: &[Vec<u8>]) -> Result<usize, String> {
    let (host, prog) = (host(None)?, unfolded(sources, &crate::qc::algebra::source(UNFOLD)?)?);
    let image = crate::clif::compile(&host, &prog)?;
    let n = image.bodies.len();
    set_compiled(image.bodies.iter().copied(), image.trampolines)?;
    SOURCE.set(Ok(Source::new(host, prog))).map_err(|_| "handlers already installed")?;
    TIERED.store(true, Ordering::Relaxed);
    std::mem::forget(image);
    Ok(n)
}

/// Marks a function's entry cell and each loop header (a jump's target at or before the jump) with a
/// tier-up stub, at translation: the cell's handler word moves to the side table and the stub's
/// goes in its place. Runs once the handlers are installed; nothing is compiled until the function
/// is hot (`ql_tier_up`).
pub fn mark_function(code: &mut [u64], starts: &[u32]) {
    if !TIERED.load(Ordering::Relaxed) {
        return;
    }
    let base = code.as_ptr() as usize;
    let mut heads = vec![base];
    for w in starts.windows(2) {
        let at = w[0] as usize;
        let cell = I(code[at..].as_ptr());
        let op = Op::from_u8(cell.ins().code()).expect("a translated cell's op");
        if jumps(op) && cell.target() as usize <= base + at * size_of::<u64>() {
            heads.push(cell.target() as usize);
        }
    }
    heads.sort_unstable();
    heads.dedup();
    let stub = tramps().2;
    let mut guard = TIERS.lock().unwrap_or_else(|e| e.into_inner());
    let t = guard.get_or_insert_with(Tiers::default);
    for &h in &heads {
        let slot = &mut code[(h - base) / size_of::<u64>()];
        t.stubs.insert(h, Stub { saved: *slot as usize, count: 0, func: base });
        *slot = stub as u64;
    }
    t.funcs.insert(base, Func { starts: starts.to_vec().into_boxed_slice(), stubs: heads });
}

/// Retires the tier-up record of freed code `code` (its Fun is dropped): its stubs and its function.
pub fn forget(code: &[u64]) {
    let base = code.as_ptr() as usize;
    let mut guard = TIERS.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(t) = guard.as_mut() && let Some(f) = t.funcs.remove(&base) {
        for a in &f.stubs {
            t.stubs.remove(a);
        }
        t.jobs.remove(&base);
    }
}

/// The code image of the Blocks in `sources` for the address `base` (`crate::clif::emit`), calling the
/// shims at the addresses `resolve` finds in the binary the image will run in.
pub fn emit(sources: &[Vec<u8>], base: usize, resolve: Resolver<'_>) -> Result<Vec<u8>, String> {
    crate::clif::emit(&host(resolve)?, &unfolded(sources, &crate::qc::algebra::source(UNFOLD)?)?, base)
}

/// Installs the handlers and trampolines of the image mapped at `base`. Call before the first
/// `Vm::new`. `tiers`: functions get tier-up stubs, so hot ones are compiled into regions at run
/// time (`--no-jit` runs without them, and nothing generates machine code).
///
/// # Safety
/// `base` holds an image `emit` made for it, mapped executable.
pub unsafe fn adopt(base: usize, tiers: bool) -> Result<usize, String> {
    let n = handlers().len();
    // SAFETY: the caller maps an image at `base`.
    let (offsets, tramps) = unsafe { crate::clif::image_offsets(base, n)? };
    set_compiled(offsets.into_iter().map(|at| base + at), tramps.map(|at| base + at))?;
    TIERED.store(tiers, Ordering::Relaxed);
    Ok(n)
}

pub use crate::qc::algebra::UNFOLD;

/// The program of `sources` with each op's prim uses unfolded into their bodies, by the unfolding
/// `unfold` (QuenchCode, the text of `UNFOLD`).
fn unfolded(sources: &[Vec<u8>], unfold: &str) -> Result<Program, String> {
    let mut prog = crate::clif::read(sources)?;
    let mut vm = Vm::new();
    crate::qc::primitives::register(&mut vm);
    crate::qc::mix::load_source(&mut vm, unfold, UNFOLD)?;
    let mut forms = Vec::new();
    for src in sources {
        let text = std::str::from_utf8(src).map_err(|e| e.to_string())?;
        let d = crate::qc::mix::data(&mut vm, text)?;
        forms.extend(vm.items(d));
    }
    let forms = crate::qc::mix::list(&mut vm, &forms);
    let defs = crate::qc::mix::call(&mut vm, "defs-of", &[forms]).map_err(|e| format!("unfold: the definitions: {e}"))?;
    vm.with_roots(&[defs], |vm| {
        for i in 0..prog.ops.len() {
            let b = to_value(vm, &prog, prog.ops[i].1);
            let r = crate::qc::mix::call(vm, "unfold-op", &[defs, b]).map_err(|e| format!("unfold: {}: {e}", prog.ops[i].0))?;
            prog.ops[i].1 = to_block(vm, &mut prog, r)?;
            if std::env::var_os("QX_UNFOLD_DUMP").is_some() {
                eprintln!("{}: {}", prog.ops[i].0, prog.text(prog.ops[i].1));
            }
        }
        Ok::<(), String>(())
    })?;
    Ok(prog)
}

/// A Block of the program's store as QuenchCode data: a list an array table, a symbol a string.
fn to_value(vm: &mut Vm, prog: &Program, r: Ref) -> Value {
    match (prog.b.atom(r), prog.b.list(r)) {
        (_, Some(items)) => {
            let vs: Vec<Value> = items.iter().map(|&i| to_value(vm, prog, i)).collect();
            crate::qc::mix::list(vm, &vs)
        }
        (Atom::Sym(s), _) => vm.string(s),
        (Atom::Int(n), _) => Value::int(n),
        _ => Value::NIL,
    }
}

/// QuenchCode data (tables, or Blocks of the VM's store) back as a Block of the program's store.
fn to_block(vm: &mut Vm, prog: &mut Program, v: Value) -> Result<Ref, String> {
    if v.is_int() {
        return Ok(prog.b.int(v.as_int()));
    }
    if let Some(b) = vm.str_bytes(v) {
        let b = b.to_vec();
        return Ok(prog.b.symbol(&b));
    }
    if v.is(crate::value::TAG_TABLE) || v.is(crate::value::TAG_BLOCK) {
        let items = vm.items(v).into_iter().map(|i| to_block(vm, prog, i)).collect::<Result<Vec<_>, _>>()?;
        return Ok(prog.b.node_of(&items));
    }
    Err(format!("unfold: not Block data: {}", crate::qc::mix::shown(vm, v)))
}
