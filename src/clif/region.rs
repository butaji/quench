//! Regions: the first Futamura projection of the handler set over one function's cells. The
//! function's cells are printed as one Cranelift function of the handler convention: its entry
//! switches on the pc to the cell's block, and each block is the cell's op Block with the cell
//! static (its pc a constant; its instruction fields and fixed words read at compile time). A
//! dispatch to another cell of the region is a jump; anything else is the tail call it always was.
//!
//! A region and the cold handlers it names are compiled into one block of the code arena, owned by
//! the function whose cells the region runs: freeing the function frees the block (`Code`).

use std::cell::RefCell;
use crate::hash::{FastMap, FastSet};
use std::sync::atomic::{AtomicUsize, Ordering};

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{Block, InstBuilder, JumpTableData, TrapCode, types};
use cranelift_frontend::FunctionBuilder;
use crate::block::Ref;
use crate::clif::R;
use crate::clif::code::{self, FuncId};
pub use crate::clif::cx::Census;
use crate::clif::cx::{Cx, Env, Frame, Known, Path, Region, Versions, held, revertible};
use crate::clif::host::Host;
use crate::clif::live::analyze;
use crate::clif::jit::{Cell, Declared, HANDLER_PARAMS, Jit, Piece, cell, handler_sig};
use crate::clif::model::Program;

/// One cell of a function: its op's Block (the handler's name), its address and its words.
pub struct RegionCell {
    pub addr: usize,
    pub op: String,
    pub words: usize,
    /// The cell's words when the region was asked for: its site is read from here, since the
    /// running program refills sites while the region compiles.
    pub image: Box<[u64]>,
}

/// The machine code of one region: its entry, and the block of the code arena that holds the region
/// and every cold handler it names. The code belongs to the function whose cells it runs (the owner
/// keeps the `Code` while the function lives, `vm::clif`); dropping it frees the block.
pub struct Code {
    entry: usize,
    /// The cells the region is entered at (`build`): the others keep their handlers.
    entries: FastSet<usize>,
    block: code::Block,
}

impl Code {
    /// The region's entry: a handler of the handler convention, taking an entry cell as its pc.
    pub fn entry(&self) -> usize {
        self.entry
    }

    /// Whether the cell at `addr` enters the region.
    pub fn enters_at(&self, addr: usize) -> bool {
        self.entries.contains(&addr)
    }
}

impl Drop for Code {
    fn drop(&mut self) {
        LIVE.fetch_sub(self.block.len, Ordering::Relaxed);
        code::free(self.block);
    }
}

/// The bytes of machine code the regions made so far hold now, and in all (`code_bytes`).
static LIVE: AtomicUsize = AtomicUsize::new(0);
static MADE: AtomicUsize = AtomicUsize::new(0);

/// The machine code bytes held by the regions that are alive (what the heap accounts for them).
pub fn code_bytes() -> usize {
    LIVE.load(Ordering::Relaxed)
}

/// What every region made so far still checks and stores (`Census`).
static CENSUS: std::sync::Mutex<Census> = std::sync::Mutex::new(Census { tag: 0, nil: 0, shape: 0, store: 0, rep: 0, edge: 0 });

/// The census of the regions made so far, as `vm::clif::settle` leaves them.
pub fn census() -> Census {
    *CENSUS.lock().unwrap_or_else(|e| e.into_inner())
}

/// A function still to print: a cold handler of a cell, with the cell's op and layout.
struct Work {
    name: String,
    body: Vec<Ref>,
    op: String,
    cell: Cell,
}

/// Prints the cells of one function as a region and returns its code, owned by the caller (the
/// function's record in `vm::clif`). The region and the cold handlers it names are compiled into a
/// unit of their own, so freeing the code frees exactly what the region needs. `cells` are the
/// function's cells in order.
pub fn compile_region(host: &Host, prog: &Program, cells: &[RegionCell]) -> R<Code> {
    let mut jit = Jit::new(host)?;
    let (entry, entries) = compile_in(&mut jit, host, prog, cells)?;
    // The compile's own state (contexts, the function builder's buffers) goes with this call; the
    // unit's functions are linked into one block of the code arena, which the `Code` owns.
    let Jit { module, .. } = jit;
    let linked = module.link(&mut code::global())?;
    LIVE.fetch_add(linked.block.len, Ordering::Relaxed);
    MADE.fetch_add(linked.block.len, Ordering::Relaxed);
    Ok(Code { entry: linked.addr(entry), entries, block: linked.block })
}

/// Prints and compiles one region into `jit`: returns the region's entry and its entry cells.
fn compile_in(jit: &mut Jit, host: &Host, prog: &Program, cells: &[RegionCell]) -> R<(FuncId, FastSet<usize>)> {
    let name = "region0".to_string();
    let entry = jit.declare(&name)?;
    let mut declared: Declared = vec![(name.clone(), entry)];
    jit.ctx.clear();
    jit.fctx = cranelift_frontend::FunctionBuilderContext::new();
    // A print learns what the paths into each cell agree on, and keys the next one by it, until
    // they agree on what they key.
    let mut agreed = None;
    let (mut work, made, entries) = loop {
        let mut d = declared.clone();
        let (work, made, entries, mut arrived, outside) = build(jit, host, prog, cells, &mut d, entry, agreed.clone())?;
        // What the paths inside agree on keys a cell; an entry's own paths, knowing nothing, only
        // where no path inside reaches it.
        for (c, e) in outside {
            arrived.entry(c).or_insert(e);
        }
        // Met with what was agreed before: the keys only shrink, so the prints end.
        let met: FastMap<u64, Env> = match &agreed {
            Some(a) => {
                let mut met = a.clone();
                for (c, e) in arrived {
                    let m = met.get(&c).map_or_else(|| e.clone(), |p| crate::clif::cx::meet(p, &e));
                    met.insert(c, m);
                }
                met
            }
            None => arrived,
        };
        if agreed.as_ref() == Some(&met) {
            declared = d;
            break (work, made, entries);
        }
        agreed = Some(met);
        jit.ctx.clear();
        jit.fctx = cranelift_frontend::FunctionBuilderContext::new();
    };
    jit.module.define(entry, &mut jit.ctx).map_err(|e| format!("region: {e}"))?;
    jit.ctx.clear();
    // Each cold handler is printed once per region: the cells of the region share it.
    let mut defined = FastSet::default();
    while let Some(w) = work.pop() {
        if defined.contains(&w.name) {
            continue;
        }
        let piece = Piece { op: &w.op, name: &w.name, body: &w.body, cell: &w.cell };
        let more = jit.function(host, prog, piece, &mut declared)?;
        defined.insert(w.name);
        work.extend(more.into_iter().map(|(name, body)| Work { name, body, op: w.op.clone(), cell: w.cell }));
    }
    let mut all = CENSUS.lock().unwrap_or_else(|e| e.into_inner());
    *all = *all + made;
    Ok((entry, entries))
}

/// Prints the region's function into the context (the caller defines it): the switch,
/// then every version of every cell. A cell's first version is its own Block (no kinds assumed),
/// the one the switch enters; a dispatch with kinds makes the version of those kinds, printed
/// after the ones before it, until none is pending. Returns the cold handlers the cells named.
fn build(jit: &mut Jit, host: &Host, prog: &Program, cells: &[RegionCell], declared: &mut Declared, entry: FuncId, agreed: Option<FastMap<u64, Env>>) -> R<(Vec<Work>, Census, FastSet<usize>, FastMap<u64, Env>, FastMap<u64, Env>)> {
    let live = analyze(host, prog, cells)?;
    jit.ctx.func.signature = handler_sig(&jit.module, HANDLER_PARAMS);
    let mut b = FunctionBuilder::new(&mut jit.ctx.func, &mut jit.fctx);
    let sig_ref = b.import_signature(handler_sig(&jit.module, HANDLER_PARAMS));
    let head = b.create_block();
    b.append_block_params_for_function_params(head);
    b.switch_to_block(head);
    let [vm, pc, base] = b.block_params(head)[..] else { return Err("handler parameters".into()) };

    // The entry: a jump table over the words from the first cell to the last, by the pc's word
    // index; a pc outside the table, or not a cell's start, traps.
    let first = cells.iter().map(|c| c.addr).min().ok_or("a region without cells")?;
    let last = cells.iter().map(|c| c.addr).max().ok_or("a region without cells")?;
    // The cells entered from outside: the first (a call's), the loop heads
    // (`Liveness::entries`), and a revertible cell (entered only through its word). Any other cell
    // keeps its handler, and its own Block is printed only if a dispatch of the region needs it.
    let entries: FastSet<usize> = cells.iter().filter(|c| c.addr == first || revertible(&c.op) || live.entries.contains(&(c.addr as u64))).map(|c| c.addr).collect();
    let own: FastMap<u64, Block> = cells.iter().filter(|c| entries.contains(&c.addr)).map(|c| (c.addr as u64, b.create_block())).collect();
    let trap = b.create_block();
    let slots = (last - first) / size_of::<u64>() + 1;
    let mut table = vec![trap; slots];
    let versions = RefCell::new(Versions { agreed, ..Versions::default() });
    // A cell entered from outside reads the registers its Block holds (`cx::held`) from memory.
    let mut enter: FastMap<u64, Block> = FastMap::default();
    let mut loads = Vec::new();
    for c in cells.iter().filter(|c| entries.contains(&c.addr)) {
        let addr = c.addr as u64;
        let frame = own_frame(&live, c);
        let to = if frame.cached.is_empty() {
            own[&addr]
        } else {
            let e = b.create_block();
            loads.push((e, frame, own[&addr]));
            e
        };
        enter.insert(addr, to);
        table[(c.addr - first) / size_of::<u64>()] = to;
    }
    // The function's first cell (a call's entry) is tested before the table, which bounds its
    // index itself.
    let (dispatch, calls): (Block, Vec<_>) = (b.create_block(), table.iter().map(|&t| b.func.dfg.block_call(t, &[])).collect());
    let default = b.func.dfg.block_call(trap, &[]);
    let jt = b.create_jump_table(JumpTableData::new(default, &calls));
    let at_first = b.ins().icmp_imm_s(IntCC::Equal, pc, first as i64);
    b.ins().brif(at_first, enter[&(first as u64)], &[], dispatch, &[]);
    b.switch_to_block(dispatch);
    let off = b.ins().iadd_imm_s(pc, -(first as i64));
    let index = b.ins().ushr_imm_s(off, 3);
    let index = b.ins().ireduce(types::I32, index);
    b.ins().br_table(index, jt);
    b.switch_to_block(trap);
    b.ins().trap(TrapCode::unwrap_user(1));
    for (e, frame, to) in loads {
        b.switch_to_block(e);
        for &r in &frame.cached {
            let var = *versions.borrow_mut().regs.entry(r).or_insert_with(|| b.declare_var(types::I64));
            let w = b.ins().load(types::I64, cranelift_codegen::ir::MemFlagsData::trusted(), base, (r * size_of::<u64>()) as i32);
            b.def_var(var, w);
        }
        b.ins().jump(to, &[]);
    }

    let census = std::cell::Cell::new(Census::default());
    {
        let mut v = versions.borrow_mut();
        for c in cells {
            let addr = c.addr as u64;
            // A revertible cell has no versions: a jump to its Block would skip a revert (cx.rs).
            // A cell whose site no run has filled is no cell of the region: a path to it leaves
            // for its handler, which fills the site (`unfilled`).
            let Some(&block) = own.get(&addr) else {
                if !unfilled(host, prog, c) {
                    v.made.insert(addr, 0);
                }
                continue;
            };
            v.blocks.insert((addr, (Env::new(), own_frame(&live, c))), block);
            if !revertible(&c.op) {
                v.made.insert(addr, 1);
            }
            v.pending.push((addr, (Env::new(), own_frame(&live, c)), block));
        }
    }
    let by_addr: FastMap<u64, &RegionCell> = cells.iter().map(|c| (c.addr as u64, c)).collect();
    let mut work = Vec::new();
    let mut shim_refs = FastMap::default();
    loop {
        let Some((addr, known, block)) = versions.borrow_mut().pending.pop() else { break };
        let c = by_addr[&addr];
        let body = vec![prog.op(&c.op).ok_or_else(|| format!("no Block for {}", c.op))?];
        let cl = cell(host, prog, body[0]);
        if cl.words != c.words {
            return Err(format!("{}: a cell of {} words, the Blocks lay out {}", c.op, c.words, cl.words));
        }
        b.switch_to_block(block);
        let static_pc = b.ins().iconst(types::I64, addr as i64);
        let mut cx = Cx {
            b,
            host,
            prog,
            op: &c.op,
            words: c.words,
            konst_at: cl.konst_at,
            vm,
            pc: static_pc,
            base,
            slot: None,
            temps: FastMap::default(),
            vars: Vec::new(),
            proved: Vec::new(),
            module: &mut jit.module,
            colds: Vec::new(),
            declared: &mut *declared,
            shim_refs: std::mem::take(&mut shim_refs),
            handler_sig: sig_ref,
            path: Path { restart: Some(body.clone()), entry: known.0.clone(), wrote_from: usize::MAX, ..Path::default() },
            tail: true,
            fields: Vec::new(),
            region: Some(Region { versions: &versions, addr, image: &c.image, entry, live: &live, census: &census }),
            known: Known { env: known.0, frame: known.1, ..Known::default() },
        };
        let entered = own.get(&addr) == Some(&block);
        cx.path.outside = entered || versions.borrow().outside_made.contains(&block);
        // The first print learns what the paths from the function's first cell bring a loop head:
        // a loop entered there knowing nothing leaves for the handler.
        let probe = entered && c.addr != first && !revertible(&c.op) && versions.borrow().agreed.is_none();
        let edge = entered && (cx.enter_proved(addr, &body)? || probe && cx.leave_full(&body)?);
        if !edge {
            let flow = cx.seq(&body, false)?;
            if !flow.ends {
                cx.dispatch_next();
            }
        }
        let Cx { b: next, colds, shim_refs: refs, .. } = cx;
        b = next;
        shim_refs = refs;
        work.extend(colds.into_iter().map(|k| Work { name: k.name, body: k.body, op: c.op.clone(), cell: cl }));
    }
    b.seal_all_blocks();
    // A check or move is residue where live code reads its value (`Cx::count_at`).
    let read = live_values(b.func);
    let mut c = census.get();
    for (v, f) in &versions.borrow().counted {
        if read.contains(v) {
            *f(&mut c) += 1;
        }
    }
    census.set(c);
    let target = jit.module.target_config();
    b.finalize(target);
    let mut v = versions.borrow_mut();
    let (arrived, outside) = (std::mem::take(&mut v.arrived), std::mem::take(&mut v.outside));
    drop(v);
    Ok((work, census.get(), entries, arrived, outside))
}

/// A cell of a cached op whose site's first way is empty: no run has reached it, so nothing is known
/// of the tables it meets. The region leaves for its handler there rather than print the site's
/// generic probe.
fn unfilled(host: &Host, prog: &Program, c: &RegionCell) -> bool {
    let Some(body) = prog.op(&c.op) else { return false };
    let mut sites = false;
    prog.leaves(body, &mut |k, _| sites |= k == "s");
    let ways = host.konst("offset-of crate::vm::site::Site ways").zip(host.konst("offset-of crate::vm::site::Way shape"));
    let Some((ways, shape)) = ways.filter(|_| sites) else { return false };
    let at = host.layout.site + (ways + shape) as usize / size_of::<u64>();
    c.image.get(at) == Some(&0)
}

/// The values the function's effects need: what its stores, calls, branches and traps read,
/// and, back through the computations, what those read.
fn live_values(func: &cranelift_codegen::ir::Function) -> FastSet<cranelift_codegen::ir::Value> {
    let dfg = &func.dfg;
    let effect = |i| {
        let op = dfg.insts[i].opcode();
        op.is_branch() || op.is_terminator() || op.is_call() || op.is_return() || op.can_store() || op.can_trap() || op.other_side_effects() || dfg.inst_results(i).is_empty()
    };
    let mut live = FastSet::default();
    let mut work: Vec<_> = func.layout.blocks().flat_map(|bl| func.layout.block_insts(bl)).filter(|&i| effect(i)).collect();
    while let Some(i) = work.pop() {
        for v in dfg.inst_values(i) {
            let v = dfg.resolve_aliases(v);
            if live.insert(v) && let cranelift_codegen::ir::ValueDef::Result(d, _) = dfg.value_def(v) {
                work.push(d);
            }
        }
    }
    live
}

/// The frame a cell's own Block holds (`cx::held`): none for a revertible cell, entered from its
/// handler word alone with memory up to date.
fn own_frame(live: &crate::clif::live::Liveness, c: &RegionCell) -> Frame {
    if revertible(&c.op) { Frame::default() } else { held(live, c.addr as u64) }
}
