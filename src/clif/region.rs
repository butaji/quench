//! Regions: the first Futamura projection of the handler set over one function's cells. The
//! function's cells are printed as one Cranelift function of the tail convention: its entry
//! switches on the pc to the cell's block, and each block is the cell's op Block with the cell
//! static (its pc a constant; its instruction fields and fixed words read at compile time). A
//! dispatch to another cell of the region is a jump; anything else is the tail call it always was.
//!
//! The cold handlers and `_full` copies of a region do not depend on their cell's address, so
//! one copy of each serves every cell of its op, in every region: they are compiled once, into
//! the module all regions share.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::sync::Mutex;

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{Block, InstBuilder, JumpTableData, TrapCode, types};
use cranelift_frontend::FunctionBuilder;
use cranelift_module::Module;

use crate::block::Ref;
use crate::clif::R;
use crate::clif::cx::{Cx, Env, Known, Path, Region, Versions, revertible};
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

/// What every region shares: the module their code lives in (for the process's lifetime, since
/// the cells that call it do), the cold functions defined in it, and the regions made.
struct Shared {
    jit: Jit,
    defined: HashSet<String>,
    regions: usize,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

/// A function still to print: a cold handler of a cell, with the cell's op and layout.
struct Work {
    name: String,
    body: Vec<Ref>,
    op: String,
    cell: Cell,
}

/// Prints the cells of one function as a region and returns the address of its entry (a handler
/// of the tail convention, taking any cell of the region as its pc). `cells` are the function's
/// cells in order. A failure leaves the shared module as it was for the cold functions already
/// defined, which nothing refers to unless their region finished.
pub fn compile_region(host: &Host, prog: &Program, cells: &[RegionCell]) -> R<usize> {
    let mut guard = SHARED.lock().map_err(|_| "the region module is poisoned".to_string())?;
    if guard.is_none() {
        *guard = Some(Shared { jit: Jit::new(None, host)?, defined: HashSet::new(), regions: 0 });
    }
    let shared = guard.as_mut().ok_or("no region module")?;
    let name = format!("region{}", shared.regions);
    shared.regions += 1;
    let entry = shared.jit.declare(&name)?;
    let mut declared: Declared = vec![(name.clone(), entry)];
    let mut work = build(&mut shared.jit, host, prog, cells, &mut declared)?;
    shared.jit.module.define_function(entry, &mut shared.jit.ctx).map_err(|e| format!("region: {e}"))?;
    shared.jit.module.clear_context(&mut shared.jit.ctx);
    while let Some(w) = work.pop() {
        if shared.defined.contains(&w.name) {
            continue;
        }
        let piece = Piece { op: &w.op, name: &w.name, body: &w.body, cell: &w.cell };
        let more = shared.jit.function(host, prog, piece, &mut declared)?;
        shared.defined.insert(w.name);
        work.extend(more.into_iter().map(|(name, body)| Work { name, body, op: w.op.clone(), cell: w.cell }));
    }
    shared.jit.module.finalize_definitions().map_err(|e| e.to_string())?;
    Ok(shared.jit.module.get_finalized_function(entry) as usize)
}

/// Prints the region's function into the module's context (the caller defines it): the switch,
/// then every version of every cell. A cell's first version is its own Block (no kinds assumed),
/// the one the switch enters; a dispatch with kinds makes the version of those kinds, printed
/// after the ones before it, until none is pending. Returns the cold handlers the cells named.
fn build(jit: &mut Jit, host: &Host, prog: &Program, cells: &[RegionCell], declared: &mut Declared) -> R<Vec<Work>> {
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
    let own: HashMap<u64, Block> = cells.iter().map(|c| (c.addr as u64, b.create_block())).collect();
    let trap = b.create_block();
    let slots = (last - first) / size_of::<u64>() + 1;
    let mut table = vec![trap; slots];
    for c in cells {
        table[(c.addr - first) / size_of::<u64>()] = own[&(c.addr as u64)];
    }
    // The function's first cell (a call's entry) is tested before the table, which bounds its
    // index itself.
    let (dispatch, calls): (Block, Vec<_>) = (b.create_block(), table.iter().map(|&t| b.func.dfg.block_call(t, &[])).collect());
    let default = b.func.dfg.block_call(trap, &[]);
    let jt = b.create_jump_table(JumpTableData::new(default, &calls));
    let at_first = b.ins().icmp_imm_s(IntCC::Equal, pc, first as i64);
    b.ins().brif(at_first, own[&(first as u64)], &[], dispatch, &[]);
    b.switch_to_block(dispatch);
    let off = b.ins().iadd_imm_s(pc, -(first as i64));
    let index = b.ins().ushr_imm_s(off, 3);
    let index = b.ins().ireduce(types::I32, index);
    b.ins().br_table(index, jt);
    b.switch_to_block(trap);
    b.ins().trap(TrapCode::unwrap_user(1));

    let versions = RefCell::new(Versions::default());
    {
        let mut v = versions.borrow_mut();
        for c in cells {
            let addr = c.addr as u64;
            v.blocks.insert((addr, Env::new()), own[&addr]);
            // A revertible cell has no versions: a jump to its Block would skip a revert (cx.rs).
            if !revertible(&c.op) {
                v.made.insert(addr, 1);
            }
            v.pending.push((addr, Env::new(), own[&addr]));
        }
    }
    let entry = declared[0].1;
    let by_addr: HashMap<u64, &RegionCell> = cells.iter().map(|c| (c.addr as u64, c)).collect();
    let mut work = Vec::new();
    let mut shim_refs = HashMap::new();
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
            temps: HashMap::new(),
            vars: Vec::new(),
            proved: Vec::new(),
            module: &mut jit.module,
            colds: Vec::new(),
            declared: &mut *declared,
            shim_refs: std::mem::take(&mut shim_refs),
            handler_sig: sig_ref,
            path: Path { restart: Some(body.clone()), ..Path::default() },
            tail: true,
            frozen_ways: false,
            fields: Vec::new(),
            region: Some(Region { versions: &versions, addr, image: &c.image, entry, live: &live }),
            known: Known { env: known, ..Known::default() },
        };
        let flow = cx.seq(&body, false)?;
        if !flow.ends {
            cx.dispatch_next();
        }
        let Cx { b: next, colds, shim_refs: refs, .. } = cx;
        b = next;
        shim_refs = refs;
        work.extend(colds.into_iter().map(|k| Work { name: k.name, body: k.body, op: c.op.clone(), cell: cl }));
    }
    b.seal_all_blocks();
    let target = jit.module.target_config();
    b.finalize(target);
    Ok(work)
}
