//! One handler being printed: the Cranelift function under construction and the leaves of a Block
//! (registers, constants, immediates, cell fields, temporaries) as values of it.

use std::collections::HashMap;

use cranelift_codegen::ir::{self, Block, InstBuilder, MemFlagsData, StackSlot, StackSlotData, StackSlotKind, Value, types};
use cranelift_frontend::{FunctionBuilder, Variable};
use cranelift_jit::JITModule;
use cranelift_module::FuncId;

use crate::clif::form::Cold;

use crate::clif::host::Host;
use crate::clif::model::Program;
use crate::clif::R;
use crate::block::{Atom, Ref};
use crate::value::{PAYLOAD_BITS, PAYLOAD_MASK, TAG_INT};

/// Bytes of a cell word and of a register: one machine word.
pub const WORD: i64 = 8;
/// The bytes of a primitive's coded result slot: two payload words.
pub const SLOT_BYTES: u32 = 16;
/// The slot's alignment as a power of two.
const SLOT_ALIGN_SHIFT: u8 = 3;
/// Where the second payload word sits in the slot.
pub const SLOT_W1: i32 = 8;
/// Shift from a register index to its byte offset.
pub const WORD_SHIFT: i64 = 3;

/// Cell words, registers and the stack slot are aligned and always mapped.
fn mem_flags() -> MemFlagsData {
    MemFlagsData::trusted()
}

/// The words a cell was translated with (its instruction, constant and jump target) never change:
/// their loads are pure, read where they are used.
fn fixed() -> MemFlagsData {
    mem_flags().with_readonly().with_can_move()
}

/// A temporary: the result code and the two payload words of the call that bound it.
#[derive(Clone, Copy)]
pub struct Temp {
    pub code: Variable,
    pub w0: Variable,
    pub w1: Variable,
}

/// Region mode (`region.rs`): the cells of one function printed together. Cell `addr` is the one
/// being printed, so its pc is a constant and its fixed words and fields are read at compile time;
/// `blocks` holds each cell's block, a dispatch to one of them is a jump.
#[derive(Clone, Copy)]
pub struct Region<'a> {
    pub blocks: &'a HashMap<u64, Block>,
    pub addr: u64,
}

pub struct Cx<'a, 'b> {
    pub b: FunctionBuilder<'b>,
    pub host: &'a Host,
    pub prog: &'a Program,
    pub op: &'a str,
    /// The cell: words, where its constant sits.
    pub words: usize,
    pub konst_at: usize,
    pub vm: Value,
    pub pc: Value,
    pub base: Value,
    /// The coded result slot, made at the first call that needs it (a handler without one has no
    /// frame).
    pub slot: Option<StackSlot>,
    pub temps: HashMap<i64, Temp>,
    /// The machine values `let` names on the path being printed, innermost last.
    pub vars: Vec<(String, Value)>,
    /// The guards proved on the path being printed (a fact is checked once).
    pub proved: Vec<Ref>,
    pub module: &'a mut JITModule,
    /// The cold handlers this one named, and the functions declared for the op so far.
    pub colds: Vec<Cold>,
    pub declared: &'a mut Vec<(String, FuncId)>,
    /// Direct references to host shim symbols declared in this function.
    pub shim_refs: HashMap<String, ir::FuncRef>,
    /// The handlers' signature, for a dispatch.
    pub handler_sig: ir::SigRef,
    /// The path being printed, for keeping a hot handler free of calls.
    pub path: Path,
    /// The Block being printed is the handler's last: falling off its end dispatches the next
    /// cell, so each arm that does dispatches itself rather than jumping to a shared join.
    pub tail: bool,
    /// The cell fields read in the entry block: (offset, signed, value).
    pub fields: Vec<(i32, bool, Value)>,
    /// Region mode: the cell is one of a region's (`None` for a handler of its own).
    pub region: Option<Region<'a>>,
}

/// What the path being printed has done, so a hot handler stays a leaf: a call off the path on
/// which every guard held, before anything was written, restarts the whole op in its `_full`
/// copy (a cold handler that may call), and the rest of the path is dead code.
#[derive(Clone, Default)]
pub struct Path {
    /// The Block of the op this hot handler restarts, None in a cold handler.
    pub restart: Option<Vec<Ref>>,
    /// The `_full` copy was named.
    pub named: bool,
    /// Code after a restart: unreachable.
    pub dead: bool,
    /// A register or memory word was written, or a call made: a restart would repeat it.
    pub wrote: bool,
    /// Failed guards on the path.
    pub failed: u32,
    /// The register leaves read on the path and the values read.
    pub reads: Vec<(Vec<Ref>, Value)>,
}

impl Path {
    /// A store of `v` to a register replays the same when `v` is the value of the one register
    /// leaf the path has read: run again, that read sees `v` whether or not it aliases the
    /// destination.
    fn replays(&self, prog: &Program, v: Value) -> bool {
        let Some((leaf, _)) = self.reads.iter().find(|(_, read)| *read == v) else { return false };
        let same = |l: &Vec<Ref>| l.len() == leaf.len() && l.iter().zip(leaf).all(|(&a, &b)| prog.b.same(a, b));
        self.reads.iter().all(|(l, _)| same(l))
    }
}

impl<'a, 'b> Cx<'a, 'b> {
    pub fn iconst(&mut self, n: i64) -> Value {
        self.b.ins().iconst(types::I64, n)
    }

    pub fn load(&mut self, addr: Value, offset: i32) -> Value {
        self.b.ins().load(types::I64, mem_flags(), addr, offset)
    }

    pub fn store(&mut self, v: Value, addr: Value, offset: i32) {
        self.b.ins().store(mem_flags(), v, addr, offset);
    }

    pub fn word_at(&mut self, cell_word: usize) -> Value {
        self.load(self.pc, (cell_word as i64 * WORD) as i32)
    }

    fn fixed_word(&mut self, cell_word: usize) -> Value {
        if let Some(r) = self.region {
            // SAFETY: the cell is in the function's threaded code, final and alive as long as its `Fun`.
            let v = unsafe { *((r.addr as usize + cell_word * size_of::<u64>()) as *const u64) };
            return self.iconst(v as i64);
        }
        self.b.ins().load(types::I64, fixed(), self.pc, (cell_word as i64 * WORD) as i32)
    }

    pub fn cell_addr(&mut self, cell_word: usize) -> Value {
        match self.region {
            Some(r) => self.iconst((r.addr + cell_word as u64 * WORD as u64) as i64),
            None => self.b.ins().iadd_imm_s(self.pc, cell_word as i64 * WORD),
        }
    }

    pub fn slot_addr(&mut self) -> Value {
        let data = StackSlotData::new(StackSlotKind::ExplicitSlot, SLOT_BYTES, SLOT_ALIGN_SHIFT);
        let slot = *self.slot.get_or_insert_with(|| self.b.create_sized_stack_slot(data));
        self.b.ins().stack_addr(types::I64, slot, 0)
    }

    /// The temporary `n`, its variables declared on first use.
    pub fn temp(&mut self, n: i64) -> Temp {
        if let Some(t) = self.temps.get(&n) {
            return *t;
        }
        let t = Temp { code: self.b.declare_var(types::I64), w0: self.b.declare_var(types::I64), w1: self.b.declare_var(types::I64) };
        self.temps.insert(n, t);
        t
    }

    /// `i.F()` of a field leaf `(_ F [OFF])`, as an index (unsigned) or signed.
    fn field(&mut self, items: &[Ref], signed: bool) -> R<Value> {
        let p = self.prog;
        let name = p.sym(items[1])?;
        let f = self.host.field(name).ok_or_else(|| format!("{}: no cell field {name}", self.op))?;
        let (offset, bytes) = (f.offset, f.bytes);
        // Read once in the entry block, which dominates every use (`uload` is not merged).
        let entry = self.b.func.layout.entry_block().is_none_or(|e| self.b.current_block() == Some(e));
        let read = self.fields.iter().find(|&&(o, s, _)| o == offset && s == signed).map(|f| f.2);
        let v = match read {
            Some(v) => v,
            None => {
                let v = self.read_field(offset, bytes, signed);
                if entry {
                    self.fields.push((offset, signed, v));
                }
                v
            }
        };
        Ok(match items.get(2).map(|&o| p.b.atom(o)) {
            Some(Atom::Int(off)) => self.b.ins().iadd_imm_s(v, off),
            _ => v,
        })
    }

    fn read_field(&mut self, offset: i32, bytes: u8, signed: bool) -> Value {
        if let Some(r) = self.region {
            let at = (r.addr as i64 + offset as i64) as usize;
            // SAFETY: as `fixed_word`; the field lies inside the cell.
            let v = unsafe {
                match (bytes, signed) {
                    (1, false) => *(at as *const u8) as i64,
                    (1, true) => *(at as *const i8) as i64,
                    (_, false) => (at as *const u16).read_unaligned() as i64,
                    (_, true) => (at as *const i16).read_unaligned() as i64,
                }
            };
            return self.iconst(v);
        }
        let flags = fixed();
        match (bytes, signed) {
            (1, false) => self.b.ins().uload8(types::I64, flags, self.pc, offset),
            (1, true) => self.b.ins().sload8(types::I64, flags, self.pc, offset),
            (_, false) => self.b.ins().uload16(types::I64, flags, self.pc, offset),
            (_, true) => self.b.ins().sload16(types::I64, flags, self.pc, offset),
        }
    }

    /// The address of register `(r X [OFF])`: base + 8 * index.
    fn reg_addr(&mut self, items: &[Ref]) -> R<Value> {
        let idx = self.field(items, false)?;
        let bytes = self.b.ins().ishl_imm_s(idx, WORD_SHIFT);
        Ok(self.b.ins().iadd(self.base, bytes))
    }

    /// The Value of the immediate `(i X)`: the integer tag over the payload bits of the signed field.
    fn immediate(&mut self, items: &[Ref]) -> R<Value> {
        let v = self.field(items, true)?;
        let payload = self.b.ins().band_imm_s(v, PAYLOAD_MASK as i64);
        Ok(self.b.ins().bor_imm_s(payload, (TAG_INT << PAYLOAD_BITS) as i64))
    }

    /// A leaf `(KIND X ...)` as a value.
    pub fn leaf(&mut self, items: &[Ref]) -> R<Value> {
        let p = self.prog;
        Ok(match p.sym(items[0])? {
            "r" => {
                let a = self.reg_addr(items)?;
                let v = self.load(a, 0);
                self.path.reads.push((items.to_vec(), v));
                v
            }
            "p" => self.reg_addr(items)?,
            "k" => self.fixed_word(self.konst_at),
            "i" => self.immediate(items)?,
            "n" => self.field(items, false)?,
            "z" => self.field(items, true)?,
            "s" => self.cell_addr(self.host.layout.site),
            "j" => self.fixed_word(self.host.layout.head),
            "t" => {
                let t = self.temp(p.int(items[1])?);
                self.b.use_var(t.w0)
            }
            other => return Err(format!("{}: unknown leaf {other}", self.op)),
        })
    }

    /// An atom: `vm`, `base`, `next`, an integer or a Rust path with a known value.
    pub fn atom(&mut self, a: Ref) -> R<Value> {
        let p = self.prog;
        match (p.b.atom(a), p.b.sym(a)) {
            (_, Some("vm")) => Ok(self.vm),
            (_, Some("base")) => Ok(self.base),
            (_, Some("cell")) => Ok(self.pc),
            (_, Some("next")) => Ok(self.cell_addr(self.words)),
            (_, Some(s)) => match self.host.konst(s) {
                Some(v) => Ok(self.iconst(v as i64)),
                None => Err(format!("{}: unknown operand {s}", self.op)),
            },
            (Atom::Int(n), _) => Ok(self.iconst(n)),
            _ => Err(format!("{}: unknown operand {}", self.op, p.text(a))),
        }
    }

    /// The store of `v` to a destination leaf: a temporary or a register.
    pub fn store_dst(&mut self, dst: Ref, code: Value, w0: Value, w1: Value) -> R<()> {
        let p = self.prog;
        let items = p.list(dst)?;
        match p.sym(items[0])? {
            "t" => {
                let t = self.temp(p.int(items[1])?);
                self.b.def_var(t.code, code);
                self.b.def_var(t.w0, w0);
                self.b.def_var(t.w1, w1);
            }
            "r" => {
                let a = self.reg_addr(items)?;
                self.store(w0, a, 0);
                self.path.wrote |= !self.path.replays(self.prog, w0);
            }
            other => return Err(format!("{}: {other} is not a destination", self.op)),
        }
        Ok(())
    }
}
