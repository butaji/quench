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
use crate::hash::{FastMap, FastSet};
use std::sync::Mutex;

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{Block, InstBuilder, JumpTableData, TrapCode, types};
use cranelift_frontend::FunctionBuilder;
use cranelift_codegen::binemit::Reloc;
use cranelift_module::{FuncId, Module, ModuleReloc, ModuleRelocTarget};

use crate::block::Ref;
use crate::clif::R;
pub use crate::clif::cx::Census;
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
    defined: FastSet<String>,
    regions: usize,
}

static SHARED: Mutex<Option<Shared>> = Mutex::new(None);

/// What every region made so far still checks and stores (`Census`).
static CENSUS: Mutex<Census> = Mutex::new(Census { tag: 0, nil: 0, shape: 0, store: 0 });

/// The census of the regions made so far, as `vm::clif::settle` leaves them.
pub fn census() -> Census {
    *CENSUS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The address range reserved for region code (pages are committed as it fills).
const REGION_CODE: usize = 1 << 30;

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
        // One reserved range for all region code: the regions and cold handlers refer to each other
        // pc-relative (32-bit), so they must stay within 2 GB of each other.
        let arena = cranelift_jit::ArenaMemoryProvider::new_with_size(REGION_CODE).map_err(|e| format!("region code: {e}"))?;
        *guard = Some(Shared { jit: Jit::new(Some(Box::new(arena)), host)?, defined: FastSet::default(), regions: 0 });
    }
    let shared = guard.as_mut().ok_or("no region module")?;
    let made = compile_in(shared, host, prog, cells);
    if made.is_err() {
        // A failure can leave a function half printed in the context: the next region starts clean.
        shared.jit.module.clear_context(&mut shared.jit.ctx);
        shared.jit.fctx = cranelift_frontend::FunctionBuilderContext::new();
    }
    made
}

/// Prints and compiles one region into the shared module (`compile_region`).
fn compile_in(shared: &mut Shared, host: &Host, prog: &Program, cells: &[RegionCell]) -> R<usize> {
    let name = format!("region{}", shared.regions);
    shared.regions += 1;
    let entry = shared.jit.declare(&name)?;
    // Cells running the interpreter's handlers enter the region through a stub that moves the
    // arguments from their registers into the tail convention's; the region tests a cell's word
    // against the stub, the word it places.
    let gate = match host.bridge {
        Some(_) => Some(shared.jit.declare(&format!("{name}_in"))?),
        None => None,
    };
    let mut declared: Declared = vec![(name.clone(), entry)];
    shared.jit.module.clear_context(&mut shared.jit.ctx);
    shared.jit.fctx = cranelift_frontend::FunctionBuilderContext::new();
    let (mut work, made) = build(&mut shared.jit, host, prog, cells, &mut declared, gate.unwrap_or(entry))?;
    shared.jit.module.define_function(entry, &mut shared.jit.ctx).map_err(|e| format!("region: {e}"))?;
    shared.jit.module.clear_context(&mut shared.jit.ctx);
    if let Some(g) = gate {
        define_gate(&mut shared.jit.module, g, entry)?;
    }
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
    let mut all = CENSUS.lock().unwrap_or_else(|e| e.into_inner());
    *all = *all + made;
    Ok(shared.jit.module.get_finalized_function(gate.unwrap_or(entry)) as usize)
}

/// Defines `gate` as the region `entry`'s entry from a cell of the interpreter's handlers:
/// `mov rdi, r12; mov rsi, r13; mov rdx, r14; movabs rax, entry; jmp rax` (x86-64).
#[cfg(target_arch = "x86_64")]
fn define_gate(module: &mut cranelift_jit::JITModule, gate: FuncId, entry: FuncId) -> R<()> {
    const MOVES: [u8; 9] = [0x4c, 0x89, 0xe7, 0x4c, 0x89, 0xee, 0x4c, 0x89, 0xf2];
    let mut bytes = MOVES.to_vec();
    bytes.extend([0x48, 0xb8]);
    let at = bytes.len() as u32;
    bytes.extend([0; 8]);
    bytes.extend([0xff, 0xe0]);
    let reloc = ModuleReloc { offset: at, kind: Reloc::Abs8, name: ModuleRelocTarget::from(entry), addend: 0 };
    module.define_function_bytes(gate, 16, &bytes, &[reloc]).map_err(|e| format!("region gate: {e}"))?;
    Ok(())
}

/// Defines `gate` as the region `entry`'s entry from a cell of the interpreter's handlers:
/// moves `(vm, pc, base)` from `rust-preserve-none` (`x20..x22`) into Cranelift `tail` (`x2..x4`).
#[cfg(target_arch = "aarch64")]
fn define_gate(module: &mut cranelift_jit::JITModule, gate: FuncId, entry: FuncId) -> R<()> {
    const INSNS: [u32; 6] = [
        0xaa14_03e2, // mov x2, x20
        0xaa15_03e3, // mov x3, x21
        0xaa16_03e4, // mov x4, x22
        0x5800_0070, // ldr x16, .+12 (offset 12 + 12 = 24)
        0xd61f_0200, // br x16
        0xd503_201f, // nop (aligns literal to 8 bytes at offset 24)
    ];
    let mut bytes = Vec::with_capacity(32);
    for w in INSNS {
        bytes.extend_from_slice(&w.to_le_bytes());
    }
    let at = bytes.len() as u32;
    bytes.extend_from_slice(&[0u8; 8]);
    let reloc = ModuleReloc { offset: at, kind: Reloc::Abs8, name: ModuleRelocTarget::from(entry), addend: 0 };
    module.define_function_bytes(gate, 16, &bytes, &[reloc]).map_err(|e| format!("region gate: {e}"))?;
    Ok(())
}

/// Prints the region's function into the module's context (the caller defines it): the switch,
/// then every version of every cell. A cell's first version is its own Block (no kinds assumed),
/// the one the switch enters; a dispatch with kinds makes the version of those kinds, printed
/// after the ones before it, until none is pending. Returns the cold handlers the cells named.
fn build(jit: &mut Jit, host: &Host, prog: &Program, cells: &[RegionCell], declared: &mut Declared, entry: FuncId) -> R<(Vec<Work>, Census)> {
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
    let own: FastMap<u64, Block> = cells.iter().map(|c| (c.addr as u64, b.create_block())).collect();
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
    let census = std::cell::Cell::new(Census::default());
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
        let mut init_holds = std::collections::BTreeMap::new();
        let mut init_facts = FastMap::default();
        let mut init_shapes = FastMap::default();
        let params: Vec<cranelift_codegen::ir::Value> = b.block_params(block).to_vec();
        for ((&r, &reg), val) in known.iter().zip(params) {
            init_holds.insert(r, val);
            match reg {
                crate::clif::cx::Reg::Kind(k) => { init_facts.insert(val, k.fact()); }
                crate::clif::cx::Reg::Table(s) => { init_shapes.insert(val, s); }
            }
        }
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
            path: Path { restart: Some(body.clone()), ..Path::default() },
            tail: true,
            fields: Vec::new(),
            region: Some(Region { versions: &versions, addr, image: &c.image, entry, live: &live, census: &census }),
            known: Known { env: known, holds: init_holds, facts: init_facts, shapes: init_shapes, ..Known::default() },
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
    Ok((work, census.get()))
}
