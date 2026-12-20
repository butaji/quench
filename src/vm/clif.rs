//! Dev-time handler override (feature `clif`): the op handlers `crate::clif` compiled from the Blocks
//! on disk replace the release ones, every op and every variant, so a chain that enters compiled
//! code stays in it: cells hold the compiled handlers themselves. Compiled and interpreter handlers
//! share one convention (`rust-preserve-none`: `vm`, `pc`, `base` in r12, r13, r14), so a cell's
//! word is a handler of either kind and a dispatch is one tail jump to it, with no bridge.

use crate::hash::FastMap;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use crate::block::Ref;
use crate::clif::region::{Code, RegionCell};
use crate::clif::{Field, Host, Layout, Program};

use super::Vm;
use super::code::{A_BYTE, B_HALF, C_HALF, D_HALF, HEAD, I, SITE, SITE_WORDS, jumps, words};
use super::frame::Ci;
use super::ops::{callees, specialized};
use super::run::Status;
use super::site::Fact;
use crate::op::{COUNT, NAMES, Op};
use crate::value::Value;

/// The compiled handler of each op (by opcode), then of each variant (at `COUNT + slot(op, fact)`;
/// 0 where the op has none).
static BODIES: OnceLock<Vec<usize>> = OnceLock::new();

/// Whether functions get tier-up stubs: the handlers are compiled and regions may be made. Set by
/// `install` (dev) and by `adopt` of a run that allows machine code (the default; `--no-jit` is off).
static TIERED: AtomicBool = AtomicBool::new(false);

/// What regions are printed from: the host and the program the handlers were compiled from. Set by
/// `install`; otherwise the compiling thread builds its own from the op Blocks this binary carries,
/// unfolding each op when a region first needs it (`Unfold`).
struct Source {
    host: Host,
    prog: Program,
}

/// Each handler's name by its address (`names`), for the cells a region prints.
static BY_ADDR: OnceLock<FastMap<usize, String>> = OnceLock::new();

thread_local! {
    /// Set on the compiling thread: the functions of the VM its source build runs are not regions
    /// to make.
    static COMPILING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// The handler word of a tier-up stub (`ql_tier_n`, in the one convention); 0 while functions get
/// none.
static TIER_STUB: AtomicUsize = AtomicUsize::new(0);

/// The source `install` compiled the handlers from.
static SOURCE: OnceLock<Source> = OnceLock::new();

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

/// Installs the compiled handlers (`bodies` in `handler_list()`'s order). Call before the first
/// `Vm::new`.
fn set_compiled(bodies: impl Iterator<Item = usize>) -> Result<(), String> {
    BODIES.set(table(bodies)).map_err(|_| "handlers already installed".to_string())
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
    /// The machine code of each function's placed region, by the function's code: owned by the
    /// function, freed when it is (`forget`).
    code: Words<Code>,
    next_job: u64,
}

/// A map keyed by addresses.
type Words<V> = FastMap<usize, V>;

/// A region to compile off the running thread: its function, the job's number, its cells.
struct Job {
    func: usize,
    id: u64,
    cells: Vec<RegionCell>,
}

/// The compiling thread's queue, started with the first job.
static QUEUE: OnceLock<Mutex<std::sync::mpsc::Sender<Job>>> = OnceLock::new();

/// The jobs sent to the compiling thread and not yet placed or dropped.
static PENDING: AtomicUsize = AtomicUsize::new(0);

/// Waits until the compiling thread has placed or dropped every region asked for so far: what runs
/// next runs on them, as a run's later iterations would.
pub fn settle() {
    while PENDING.load(Ordering::Acquire) > 0 {
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

/// The compiling thread's source when `install` set none: the op Blocks this binary carries, as
/// `qx` unfolded them when it built the binary (`ops_unfolded.rs`). Read once, at the first region.
static SHARED_SOURCE: OnceLock<Result<Source, String>> = OnceLock::new();

/// The compiling thread: takes the next job off the queue, compiles its region and places it.
fn compile_worker(jobs: std::sync::mpsc::Receiver<Job>) {
    crate::image::alloc::system_thread();
    COMPILING.set(true);
    loop {
        let Ok(job) = jobs.recv() else { break };
        let src = SOURCE.get().or_else(|| SHARED_SOURCE.get_or_init(read_source).as_ref().ok());
        let code = src.and_then(|s| crate::clif::region::compile_region(&s.host, &s.prog, &job.cells).ok());
        let mut guard = TIERS.lock().unwrap_or_else(|e| e.into_inner());
        // A job whose function was freed or asked again since is dropped, and its code with it.
        if let Some(t) = guard.as_mut()
            && t.jobs.get(&job.func).is_some_and(|j| j.0 == job.id)
            && let Some((_, words)) = t.jobs.remove(&job.func)
        {
            place(t, job.func, code, &words);
        }
        drop(guard);
        PENDING.fetch_sub(1, Ordering::AcqRel);
    }
}

include!("ops_unfolded.rs");

/// The op program with each op's Block replaced by its unfolding (`UNFOLDED`).
fn read_source() -> Result<Source, String> {
    let mut prog = crate::clif::read(&[super::ops::SOURCE.as_bytes().to_vec()])?;
    let file = crate::qc::reader::read_all(&mut prog.b, UNFOLDED.as_bytes())?;
    for f in prog.b.items(file.payload()).to_vec() {
        let (name, body) = match *prog.list(f)? {
            [name, body] => (prog.sym(name)?.to_string(), body),
            _ => return Err(format!("unfolded: a form is (OP BODY), got {}", prog.text(f))),
        };
        let op = prog.ops.iter_mut().find(|(o, _)| *o == name).ok_or_else(|| format!("unfolded: no op {name}"))?;
        op.1 = body;
    }
    Ok(Source { host: host(), prog })
}

/// The forms of `ops_unfolded.rs`: each op of the op files `sources`, its prim uses unfolded by
/// `unfold` (the text of `qc/unfold-prims.qc`), as `(OP BODY)`. `qx gen` writes them.
pub fn unfolded_text(sources: &[Vec<u8>], unfold: &str) -> Result<String, String> {
    let prog = unfolded(sources, unfold)?;
    Ok(prog.ops.iter().map(|&(ref name, r)| format!("({name} {})\n", prog.text(r))).collect())
}

/// Sends `job` to the compiling thread, which starts with the first job.
fn submit(job: Job) {
    PENDING.fetch_add(1, Ordering::AcqRel);
    let queue = QUEUE.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<Job>();
        // One compiling thread: a compile's working memory is paid once, not once per core.
        std::thread::Builder::new()
            .name("ql-regions".into())
            .stack_size(16 << 20)
            .spawn(move || compile_worker(rx))
            .expect("a region compiling thread");
        Mutex::new(tx)
    });
    // A closed queue (its thread gone) leaves the function as it is.
    if queue.lock().unwrap_or_else(|e| e.into_inner()).send(job).is_err() {
        PENDING.fetch_sub(1, Ordering::AcqRel);
    }
}

static TIERS: Mutex<Option<Tiers>> = Mutex::new(None);

/// The tier-up stub: counts the entry, then runs the handler the cell held.
extern "rust-preserve-none" fn ql_tier_n(vm: &mut Vm, pc: *const u64, base: *mut Value) -> Status {
    let h = ql_tier_up(vm, pc);
    // SAFETY: `ql_tier_up` returns a handler of the interpreter's convention for the cell `pc`.
    let h = unsafe { std::mem::transmute::<usize, super::run::Handler>(h) };
    become h(vm, pc, base)
}

/// Runs the handlers with tier-up stubs: hot functions become regions, entered by the cells' words
/// like any handler. Call before the first `Vm::new`, when no compiled handlers are installed.
/// The same on every architecture: the handlers and regions use the `preserve_none` convention
/// (vendor/VENDOR.md), implemented for x86-64 and aarch64.
pub fn tier_native() -> bool {
    if BODIES.get().is_some() {
        return false;
    }
    TIER_STUB.store(ql_tier_n as super::run::Handler as usize, Ordering::Relaxed);
    TIERED.store(true, Ordering::Relaxed);
    true
}

/// The tier-up side of a stub cell: counts the entry at the stub cell `pc` and returns the handler
/// the cell replaced. At `HOT` the function's cells go to the compiling thread and its stubs come
/// out, so it runs at the interpreter's pace until that thread places its region.
fn ql_tier_up(_vm: &mut Vm, pc: *const u64) -> usize {
    let at = pc as usize;
    let (saved, func) = {
        let mut guard = TIERS.lock().unwrap_or_else(|e| e.into_inner());
        let t = guard.get_or_insert_with(Tiers::default);
        let stub = t.stubs.get_mut(&at).expect("a tier-up stub's cell");
        stub.count = stub.count.saturating_add(1);
        if stub.count < HOT {
            return stub.saved;
        }
        (stub.saved, stub.func)
    };
    let mut guard = TIERS.lock().unwrap_or_else(|e| e.into_inner());
    let t = guard.get_or_insert_with(Tiers::default);
    match snapshot(t, func, BY_ADDR.get_or_init(names)) {
        Some((cells, words)) => {
            unstub(t, func);
            let id = t.next_job;
            t.next_job += 1;
            t.jobs.insert(func, (id, words));
            submit(Job { func, id, cells });
            saved
        }
        None => {
            place(t, func, None, &[]);
            saved
        }
    }
}

/// The cells of the function at `func` as a region prints them, and each one's handler word.
fn snapshot(t: &Tiers, func: usize, names: &FastMap<usize, String>) -> Option<(Vec<RegionCell>, Vec<usize>)> {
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
            Some(RegionCell { addr, op: names.get(&word)?.clone(), words: n, image })
        })
        .collect::<Option<Vec<_>>>()?;
    Some((cells, words))
}

/// Puts back the handler words of the stub cells of the function at `func`.
fn unstub(t: &mut Tiers, func: usize) {
    let Some(f) = t.funcs.get(&func) else { return };
    for a in &f.stubs {
        if let Some(s) = t.stubs.remove(a) {
            // SAFETY: a cell of the function's code, alive with its `Fun`; its first word.
            unsafe { *(*a as *mut u64) = s.saved as u64 };
        }
    }
}

/// Each installed handler's name by its address.
fn names() -> FastMap<usize, String> {
    let bodies = BODIES.get().cloned().unwrap_or_else(release_table);
    handler_list().into_iter().map(|(i, name, _)| (bodies[i], name)).collect()
}

/// The interpreter's own handlers as `table` lays them out.
fn release_table() -> Vec<usize> {
    let ops = super::run::HANDLERS.iter().map(|&h| h as usize);
    let vars = variants().into_iter().map(|(op, f)| specialized(op, f).map_or(0, |h| h as usize));
    table(ops.chain(vars))
}

/// Points the cells of the function at `func` at its region's `code`, or, when there is none,
/// leaves them their handlers (a stub cell gets its handler back); its record goes. The compiling
/// thread places while the program runs: a cell's word becomes the entry only if it is still the
/// word the region printed (`printed`), in one compare-and-swap. A word the running thread changed
/// meanwhile stays: a revert, since the region enters a revertible cell only through its word, and
/// a variant, which runs faster than the region's Block printed without its fact. The code is kept
/// by the function if any cell took its entry, and dropped (freed) otherwise.
fn place(t: &mut Tiers, func: usize, code: Option<Code>, printed: &[usize]) {
    let Some(f) = t.funcs.remove(&func) else { return };
    let entry = code.as_ref().map(Code::entry);
    let cells = f.starts.iter().take(f.starts.len() - 1).map(|w| func + *w as usize * size_of::<u64>());
    let mut placed = false;
    for (i, addr) in cells.enumerate() {
        if let Some(s) = t.stubs.remove(&addr) {
            // SAFETY: a cell of the function's code, alive with its `Fun`; its first word.
            unsafe { *(addr as *mut u64) = s.saved as u64 };
            continue;
        }
        let (Some(e), Some(&w)) = (entry, printed.get(i)) else { continue };
        if !code.as_ref().is_some_and(|c| c.enters_at(addr)) {
            continue;
        }
        // SAFETY: as above; an aligned word the running thread writes only whole.
        let word = unsafe { AtomicU64::from_ptr(addr as *mut u64) };
        placed |= word.compare_exchange(w as u64, e as u64, Ordering::Release, Ordering::Relaxed).is_ok();
    }
    if let Some(code) = code.filter(|_| placed) {
        t.code.insert(func, code);
    }
}

/// If cell `c` holds a tier-up stub, makes `h` the handler its stub runs and returns true.
///
/// # Safety
/// `c` is a live translated cell.
pub unsafe fn restub(c: *mut u64, h: u64) -> bool {
    // SAFETY: as this function's contract.
    if unsafe { *c } as usize != TIER_STUB.load(Ordering::Relaxed) {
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

/// Every (op, fact) with a variant handler, in a fixed order.
fn variants() -> Vec<(Op, Fact)> {
    let ops = (0..COUNT).filter_map(|i| Op::from_u8(i as u8));
    ops.flat_map(|op| Fact::ALL.into_iter().filter(move |&f| specialized(op, f).is_some()).map(move |f| (op, f))).collect()
}

/// The handler word of `op`'s cell: the compiled one, else `release`.
#[inline]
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

/// The host's description for the printer: the primitives' functions at their addresses in this
/// process, which the image's code calls.
fn host() -> Host {
    let half = size_of::<u16>();
    Host {
        handlers: handlers(),
        callees: callees::table(),
        consts: callees::consts(),
        layout: Layout {
            head: HEAD,
            site: SITE,
            site_words: SITE_WORDS,
            a: field(A_BYTE, 1),
            b: field(B_HALF * half, half as u8),
            c: field(C_HALF * half, half as u8),
            d: field(D_HALF * half, half as u8),
            vm_ci: std::mem::offset_of!(Vm, ci) as i32,
            ci_pc: std::mem::offset_of!(Ci, pc) as i32,
            ci_base: std::mem::offset_of!(Ci, base) as i32,
            vm_floor: std::mem::offset_of!(Vm, floor) as i32,
        },
        done: Status::Done as i64,
        error: Status::Error as i64,
    }
}

/// Compiles the Blocks in `sources` and installs their handlers: every op and variant, or none.
/// Call before the first `Vm::new`: cells translated earlier keep the handlers they got. Returns
/// the number of handlers.
pub fn install(sources: &[Vec<u8>]) -> Result<usize, String> {
    let (host, prog) = (host(), unfolded(sources, &crate::qc::algebra::source(UNFOLD)?)?);
    // The handlers' code lives in the code arena for the process's life.
    let bodies = crate::clif::compile(&host, &prog)?;
    let n = bodies.len();
    set_compiled(bodies.into_iter())?;
    SOURCE.set(Source { host, prog }).map_err(|_| "handlers already installed")?;
    TIERED.store(true, Ordering::Relaxed);
    TIER_STUB.store(ql_tier_n as super::run::Handler as usize, Ordering::Relaxed);
    Ok(n)
}

/// Stops marking functions for background region compilation while keeping the
/// installed handlers. Call before creating the VMs that should run without tier-up.
pub fn disable_tiers() {
    TIERED.store(false, Ordering::Relaxed);
}

/// Marks a function's entry cell and each loop header (a jump's target at or before the jump) with a
/// tier-up stub, at translation: the cell's handler word moves to the side table and the stub's
/// goes in its place. Runs once the handlers are installed; nothing is compiled until the function
/// is hot (`ql_tier_up`).
pub fn mark_function(code: &mut [u64], starts: &[u32]) {
    if !TIERED.load(Ordering::Relaxed) || COMPILING.get() {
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
    let stub = TIER_STUB.load(Ordering::Relaxed);
    let mut guard = TIERS.lock().unwrap_or_else(|e| e.into_inner());
    let t = guard.get_or_insert_with(Tiers::default);
    for &h in &heads {
        let slot = &mut code[(h - base) / size_of::<u64>()];
        t.stubs.insert(h, Stub { saved: *slot as usize, count: 0, func: base });
        *slot = stub as u64;
    }
    t.funcs.insert(base, Func { starts: starts.to_vec().into_boxed_slice(), stubs: heads });
}

/// Retires the tier-up record of freed code `code` (its Fun is dropped): its stubs, its function
/// and the machine code of its region, which is freed with it.
pub fn forget(code: &[u64]) {
    let base = code.as_ptr() as usize;
    let mut guard = TIERS.lock().unwrap_or_else(|e| e.into_inner());
    let Some(t) = guard.as_mut() else { return };
    if let Some(f) = t.funcs.remove(&base) {
        for a in &f.stubs {
            t.stubs.remove(a);
        }
    }
    t.jobs.remove(&base);
    let region = t.code.remove(&base);
    drop(guard);
    drop(region);
}

/// The code image of the Blocks in `sources` for the address `base` (`crate::clif::emit`), calling the
/// primitives at their addresses in this process.
pub fn emit(sources: &[Vec<u8>], base: usize) -> Result<Vec<u8>, String> {
    crate::clif::emit(&host(), &unfolded(sources, &crate::qc::algebra::source(UNFOLD)?)?, base)
}

/// Installs the handlers and trampolines of the image mapped at `base`. Call before the first
/// `Vm::new`. `tiers`: functions get tier-up stubs, so hot ones are compiled into regions at run
/// time (`--no-jit` runs without them, and nothing generates machine code).
///
/// # Safety
/// `base` holds an image `emit` made for it, mapped writable (its shim calls are written here).
pub unsafe fn adopt(base: usize, tiers: bool) -> Result<usize, String> {
    let n = handlers().len();
    // The primitives this process has, sorted by name: the image's shim calls are written with them.
    let prims = callees::table();
    // SAFETY: the caller maps an image at `base`, writable and executable.
    let offsets = unsafe {
        crate::clif::link_shims(base, n, |shim| {
            let name = shim.strip_prefix("ql_prim_")?;
            prims.binary_search_by_key(&name, |c| c.name).ok().map(|i| prims[i].addr)
        })?
    };
    set_compiled(offsets.into_iter().map(|at| base + at))?;
    TIERED.store(tiers, Ordering::Relaxed);
    if tiers {
        TIER_STUB.store(ql_tier_n as super::run::Handler as usize, Ordering::Relaxed);
    }
    Ok(n)
}

pub use crate::qc::algebra::UNFOLD;

/// The program of `sources` with each op's prim uses unfolded into their bodies, by the unfolding
/// `unfold` (QuenchCode, the text of `UNFOLD`).
fn unfolded(sources: &[Vec<u8>], unfold: &str) -> Result<Program, String> {
    let (mut prog, mut u) = Unfold::new(sources, unfold)?;
    let ops: Vec<String> = prog.ops.iter().map(|(o, _)| o.clone()).collect();
    u.ensure(&mut prog, ops.iter().map(String::as_str))?;
    Ok(prog)
}

/// The unfolding of a program's ops, op by op: the VM that runs it, with the definitions loaded
/// (pinned), and the ops unfolded so far.
struct Unfold {
    vm: Vm,
    defs: Value,
    done: crate::hash::FastSet<String>,
}

impl Unfold {
    /// The program of `sources`, its ops as read, and their unfolding by `unfold` (QuenchCode, the
    /// text of `UNFOLD`).
    fn new(sources: &[Vec<u8>], unfold: &str) -> Result<(Program, Unfold), String> {
        let (prog, forms) = crate::clif::read_with_forms(sources)?;
        let mut vm = Vm::new();
        crate::qc::primitives::register(&mut vm);
        crate::qc::mix::load_source(&mut vm, unfold, UNFOLD)?;
        let base = vm.blocks.base();
        for r in forms {
            let form = vm.blocks.copy(&prog.b, r);
            vm.blocks.push(form);
        }
        let forms = vm.blocks.close(base);
        vm.adopt_syms();
        let forms = vm.block_value(forms);
        let defs = crate::qc::mix::call(&mut vm, "defs-of", &[forms]).map_err(|e| format!("unfold: the definitions: {e}"))?;
        vm.root_forever(defs);
        Ok((prog, Unfold { vm, defs, done: Default::default() }))
    }

    /// Unfolds the prim uses of each of `ops` in `prog` not unfolded yet.
    fn ensure<'a>(&mut self, prog: &mut Program, ops: impl Iterator<Item = &'a str>) -> Result<(), String> {
        for op in ops {
            if self.done.contains(op) {
                continue;
            }
            let i = prog.ops.iter().position(|(o, _)| o == op).ok_or_else(|| format!("no Block for {op}"))?;
            let b = to_value(&mut self.vm, prog, prog.ops[i].1);
            let r = crate::qc::mix::call(&mut self.vm, "unfold-op", &[self.defs, b]).map_err(|e| format!("unfold: {op}: {e}"))?;
            prog.ops[i].1 = to_block(&mut self.vm, prog, r).map_err(|e| format!("unfold: {op}: {e}"))?;
            self.done.insert(op.to_string());
        }
        Ok(())
    }
}

/// Copy the op into the unfolding VM, whose Block references are store-local.
fn to_value(vm: &mut Vm, prog: &Program, r: Ref) -> Value {
    let copied = vm.blocks.copy(&prog.b, r);
    vm.adopt_syms();
    vm.block_value(copied)
}

/// QuenchCode data (tables, or Blocks of the VM's store) back as a Block of the program's store.
fn to_block(vm: &mut Vm, prog: &mut Program, v: Value) -> Result<Ref, String> {
    if let Some(crate::vm::arith::N::I(i)) = crate::vm::arith::number(v) {
        return Ok(prog.b.int(i));
    }
    if let Some(s) = vm.str_bytes(v) {
        return Ok(prog.b.symbol(s));
    }
    if v.is(crate::value::TAG_BLOCK) {
        return Ok(prog.b.copy(&vm.blocks, Ref::node(v.payload() as u32)));
    }
    if v.is(crate::value::TAG_TABLE) {
        let items = vm.items(v).into_iter().map(|i| to_block(vm, prog, i)).collect::<Result<Vec<_>, _>>()?;
        return Ok(prog.b.node_of(&items));
    }
    Err(format!("unfold: not Block data: {}", crate::qc::mix::shown(vm, v)))
}

#[test]
fn unfold_transports_blocks_nested_in_tables() {
    use crate::block::Atom;
    let mut vm = Vm::new();
    let mut prog = crate::clif::read(&[]).unwrap();
    let sym = prog.b.symbol(b"leaf");
    let wide = prog.b.int(1 << 50);
    let leaf = prog.b.node_of(&[sym, wide]);
    let value = to_value(&mut vm, &prog, leaf);
    assert!(value.is(crate::value::TAG_BLOCK));
    let head = vm.string(b"mixed");
    let table = crate::qc::mix::list(&mut vm, &[head, value]);
    let root = to_block(&mut vm, &mut prog, table).unwrap();
    let [head, child] = prog.b.list(root).unwrap() else { panic!("outer list") };
    assert_eq!(prog.b.sym(*head), Some("mixed"));
    let [sym, wide] = prog.b.list(*child).unwrap() else { panic!("inner list") };
    assert_eq!(prog.b.sym(*sym), Some("leaf"));
    assert_eq!(prog.b.atom(*wide), Atom::Int(1 << 50));
}
