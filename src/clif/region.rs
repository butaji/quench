//! Regions: the first Futamura projection of the handler set over one function's cells. The
//! function's cells are printed as one Cranelift function of the tail convention: its entry
//! switches on the pc to the cell's block, and each block is the cell's op Block with the cell
//! static (its pc a constant; its instruction fields and fixed words read at compile time). A
//! dispatch to another cell of the region is a jump; anything else is the tail call it always was.
//!
//! A region and the cold handlers it names are compiled into a module of their own, owned by the
//! function whose cells the region runs: freeing the function frees the code (`Code`).

use std::cell::RefCell;
use crate::hash::{FastMap, FastSet};
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};

use cranelift_codegen::ir::condcodes::IntCC;
use cranelift_codegen::ir::{Block, InstBuilder, JumpTableData, TrapCode, types};
use cranelift_frontend::FunctionBuilder;
use cranelift_codegen::binemit::Reloc;
use cranelift_jit::{ArenaMemoryProvider, BranchProtection, JITMemoryKind, JITMemoryProvider, JITModule};
use cranelift_module::{FuncId, Module, ModuleReloc, ModuleRelocTarget, ModuleResult};

use crate::block::Ref;
use crate::clif::R;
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

/// The machine code of one region: its entry, and the module whose memory holds the region and
/// every cold handler it names. The code belongs to the function whose cells it runs (the owner
/// keeps the `Code` while the function lives, `vm::clif`); dropping it frees the memory.
pub struct Code {
    entry: usize,
    module: Option<JITModule>,
}

impl Code {
    /// The region's entry: a handler of the tail convention, taking any cell of the region as its pc.
    pub fn entry(&self) -> usize {
        self.entry
    }
}

impl Drop for Code {
    fn drop(&mut self) {
        if let Some(module) = self.module.take() {
            // SAFETY: the owner drops the code only when no cell of the region is reachable: its
            // function is freed, or its region was never placed in any cell.
            unsafe { module.free_memory() };
        }
    }
}

/// The bytes of machine code the regions made so far hold now, and in all (`code_bytes`).
static LIVE: AtomicUsize = AtomicUsize::new(0);
static MADE: AtomicUsize = AtomicUsize::new(0);

/// The machine code bytes held by the regions that are alive (what the heap accounts for them).
pub fn code_bytes() -> usize {
    LIVE.load(Ordering::Relaxed)
}

/// The machine code bytes all regions have made, freed or not.
pub fn code_bytes_made() -> usize {
    MADE.load(Ordering::Relaxed)
}

/// What every region made so far still checks and stores (`Census`).
static CENSUS: std::sync::Mutex<Census> = std::sync::Mutex::new(Census { tag: 0, nil: 0, shape: 0, store: 0, edge: 0 });

/// The census of the regions made so far, as `vm::clif::settle` leaves them.
pub fn census() -> Census {
    *CENSUS.lock().unwrap_or_else(|e| e.into_inner())
}

/// The address range reserved for one region's code (pages are committed as the code fills it).
const REGION_CODE: usize = 1 << 26;

/// A region's memory provider: the arena of `REGION_CODE` bytes, counting what it hands out. The
/// bytes are live while the provider is: a compile that fails drops it, and they go with it.
struct Counted {
    arena: ArenaMemoryProvider,
    bytes: usize,
}

impl Drop for Counted {
    fn drop(&mut self) {
        LIVE.fetch_sub(self.bytes, Ordering::Relaxed);
    }
}

impl JITMemoryProvider for Counted {
    fn allocate(&mut self, size: usize, align: u64, kind: JITMemoryKind) -> io::Result<*mut u8> {
        let p = self.arena.allocate(size, align, kind)?;
        self.bytes += size;
        LIVE.fetch_add(size, Ordering::Relaxed);
        MADE.fetch_add(size, Ordering::Relaxed);
        Ok(p)
    }

    unsafe fn free_memory(&mut self) {
        // SAFETY: as the trait's contract; the arena is freed by its owner only.
        unsafe { self.arena.free_memory() }
    }

    fn finalize(&mut self, branch_protection: BranchProtection) -> ModuleResult<()> {
        self.arena.finalize(branch_protection)
    }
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
/// module of their own, so freeing the code frees exactly what the region needs. `cells` are the
/// function's cells in order.
pub fn compile_region(host: &Host, prog: &Program, cells: &[RegionCell]) -> R<Code> {
    let arena = ArenaMemoryProvider::new_with_size(REGION_CODE).map_err(|e| format!("region code: {e}"))?;
    let mut jit = Jit::new(Some(Box::new(Counted { arena, bytes: 0 })), host)?;
    let entry = compile_in(&mut jit, host, prog, cells)?;
    // The compile's own state (contexts, the function builder's buffers) goes with this call; the
    // module keeps the declarations its code's relocations name.
    let Jit { module, .. } = jit;
    Ok(Code { entry, module: Some(module) })
}

/// Prints and compiles one region into `jit`: returns the region's entry.
fn compile_in(jit: &mut Jit, host: &Host, prog: &Program, cells: &[RegionCell]) -> R<usize> {
    let name = "region0".to_string();
    let entry = jit.declare(&name)?;
    // Cells running the interpreter's handlers enter the region through a stub that moves the
    // arguments from their registers into the tail convention's; the region tests a cell's word
    // against the stub, the word it places.
    let gate = match host.bridge {
        Some(_) => Some(jit.declare(&format!("{name}_in"))?),
        None => None,
    };
    let mut declared: Declared = vec![(name.clone(), entry)];
    jit.module.clear_context(&mut jit.ctx);
    jit.fctx = cranelift_frontend::FunctionBuilderContext::new();
    let (mut work, made) = build(jit, host, prog, cells, &mut declared, gate.unwrap_or(entry))?;
    jit.module.define_function(entry, &mut jit.ctx).map_err(|e| format!("region: {e}"))?;
    jit.module.clear_context(&mut jit.ctx);
    if let Some(g) = gate {
        define_gate(&mut jit.module, g, entry)?;
    }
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
    jit.module.finalize_definitions().map_err(|e| e.to_string())?;
    let mut all = CENSUS.lock().unwrap_or_else(|e| e.into_inner());
    *all = *all + made;
    Ok(jit.module.get_finalized_function(gate.unwrap_or(entry)) as usize)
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
    let versions = RefCell::new(Versions::default());
    // A cell entered from outside reads the registers its Block holds (`cx::held`) from memory.
    let mut enter: FastMap<u64, Block> = FastMap::default();
    let mut loads = Vec::new();
    for c in cells {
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
            v.blocks.insert((addr, (Env::new(), own_frame(&live, c))), own[&addr]);
            // A revertible cell has no versions: a jump to its Block would skip a revert (cx.rs).
            if !revertible(&c.op) {
                v.made.insert(addr, 1);
            }
            v.pending.push((addr, (Env::new(), own_frame(&live, c)), own[&addr]));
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
            path: Path { restart: Some(body.clone()), ..Path::default() },
            tail: true,
            fields: Vec::new(),
            region: Some(Region { versions: &versions, addr, image: &c.image, entry, live: &live, census: &census }),
            known: Known { env: known.0, frame: known.1, ..Known::default() },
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

/// The frame a cell's own Block holds (`cx::held`): none for a revertible cell, entered from its
/// handler word alone with memory up to date.
fn own_frame(live: &crate::clif::live::Liveness, c: &RegionCell) -> Frame {
    if revertible(&c.op) { Frame::default() } else { held(live, c.addr as u64) }
}
