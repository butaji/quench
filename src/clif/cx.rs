//! One handler being printed: the Cranelift function under construction and the leaves of a Block
//! (registers, constants, immediates, cell fields, temporaries) as values of it.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use crate::hash::FastMap;

use cranelift_codegen::ir::{self, Block, InstBuilder, MemFlagsData, StackSlot, StackSlotData, StackSlotKind, Value, types};
use cranelift_frontend::{FunctionBuilder, Variable};
use crate::clif::code::{FuncId, Unit};

use crate::clif::form::Cold;
use crate::clif::live::{Liveness, Regs};

use crate::clif::host::Host;
use crate::op::model::Program;
use crate::clif::R;
use crate::block::{Atom, Ref};
use crate::value::{PAYLOAD_BITS, PAYLOAD_MASK, TAG_INT, TAG_MIN};

/// A word's kind on a path: an integer word (its tag is `TAG_INT`) or a float word (its bits are
/// below `FLOAT_BELOW`: every tag below `TAG_MIN`, the float's own).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Kind {
    Int,
    Float,
}

/// The bits of every float word are below this: a tag below `TAG_MIN` (value.rs).
pub const FLOAT_BELOW: u64 = TAG_MIN << PAYLOAD_BITS;

impl Kind {
    pub fn fact(self) -> Fact {
        match self {
            Kind::Int => Fact::INT,
            Kind::Float => Fact::Below(FLOAT_BELOW),
        }
    }
}

/// What a path knows of a register's word (region mode): its kind, or that it holds a table of
/// the shape at this address (a shape is a constant of the compile: its pointer's value).
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Debug)]
pub enum Reg {
    Kind(Kind),
    /// A tag other than a kind's (a table of no known shape, a function, a string).
    Tag(u64),
    Table(usize),
    /// A function the compile knows: the word itself (a method a site found, a constant).
    Func(u64),
}

impl Reg {
    /// What a register holding a word with fact `f` is known to hold.
    pub fn of_fact(f: Fact) -> Option<Reg> {
        match (f.kind(), f) {
            (Some(k), _) => Some(Reg::Kind(k)),
            (None, Fact::Tag(t)) => Some(Reg::Tag(t)),
            _ => None,
        }
    }
}

/// The registers' facts on a path, by register index.
pub type Env = BTreeMap<usize, Reg>;

/// The frame as a partially static structure (region mode): a register's word lives in its
/// Variable while the path holds it there, and memory is written only where something other
/// than the region's own code may read it: an exit, a call given a pointer into the frame, an
/// access the frame's pointer computes. `cached` registers' Variables hold their words; `dirty`
/// ones (all cached) differ from memory. Every other register's word is the one in memory.
#[derive(Clone, Default, PartialEq, Eq, Hash, Debug)]
pub struct Frame {
    pub cached: BTreeSet<usize>,
    pub dirty: BTreeSet<usize>,
    /// Cached registers held in their kind's machine representation (a float's f64, an int's
    /// i64 payload) in that Variable, not in their word Variable.
    pub raw: BTreeMap<usize, Kind>,
}

/// An arm's way into a join (`Cx::join_edge`): its block, its frame, and its value's parameter.
pub type Edge = (Block, Frame, Option<Value>);

/// Where a version of a cell starts: the kinds of its live registers and the frame's state.
pub type Entry = (Env, Frame);

/// The frame every version of the cell at `addr` holds (`Frame`): each register the region may write
/// that is still read there, by its code or after an exit, in its Variable and counted dirty. (A
/// revertible cell's Block, entered from its handler word alone, holds none: `region::build`.)
pub fn held(live: &Liveness, addr: u64) -> Frame {
    let alive = live.frame.get(&addr);
    let regs: BTreeSet<usize> = live.written.iter().filter(|&k| alive.is_none_or(|l| l.contains(k))).collect();
    Frame { cached: regs.clone(), dirty: regs, raw: BTreeMap::new() }
}

/// The facts a compare's taken branch proves (region mode): the fact of some words, and that a
/// table word is a table of a shape.
#[derive(Clone, Debug)]
pub struct Learn {
    pub words: Vec<Value>,
    pub fact: Option<Fact>,
    pub table: Option<(Value, usize)>,
}

/// The kinds of registers in `env` (its shapes and table facts cleared).
pub fn kinds_of(env: Env) -> Env {
    env.into_iter().filter(|(_, r)| !matches!(r, Reg::Table(_))).collect()
}

/// The kinds and shapes both of two paths agree on.
pub fn meet(a: &Env, b: &Env) -> Env {
    a.iter().filter(|(r, k)| b.get(r) == Some(k)).map(|(&r, &k)| (r, k)).collect()
}

/// What a path knows of a value's bits (region mode): an integer word, or unsigned bits below a bound.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Fact {
    /// The word's tag is this one (an integer's, a table's).
    Tag(u64),
    Below(u64),
}

impl Known {
    /// A write that may hit a register or a table's header: no kind, shape or register word stands.
    pub fn wrote(&mut self) {
        self.env.clear();
        self.shapes.clear();
        self.holds.clear();
    }

    /// A write that reaches no register: the registers' kinds and words stand, no table's shape.
    pub fn wrote_heap(&mut self) {
        self.env = kinds_of(std::mem::take(&mut self.env));
        self.shapes.clear();
    }

    /// A store into a table's `slots` or `arr` backing array, or its array's length, is disjoint
    /// from VM stack registers (`base[r]`), shapes and the backing arrays' addresses, so proven
    /// kinds, shapes, and held words stand.
    pub fn wrote_slot(&mut self) {}
}

/// The path state of a join: what both paths agree on, over `base`'s facts.
pub fn meet_known(a: &Known, b: &Known, base: Known) -> Known {
    let shapes = a.shapes.iter().filter(|(v, s)| b.shapes.get(v) == Some(s)).map(|(&v, &s)| (v, s)).collect();
    let holds = a.holds.iter().filter(|(r, v)| b.holds.get(r) == Some(v)).map(|(&r, &v)| (r, v)).collect();
    Known { env: meet(&a.env, &b.env), temps: meet_temps(&a.temps, &b.temps), shapes, holds, ..base }
}

impl Fact {
    pub const INT: Fact = Fact::Tag(TAG_INT);

    /// The kind of a word with this fact, if it has one.
    pub fn kind(self) -> Option<Kind> {
        match self {
            Fact::INT => Some(Kind::Int),
            Fact::Tag(_) => None,
            Fact::Below(b) if b <= FLOAT_BELOW => Some(Kind::Float),
            Fact::Below(_) => None,
        }
    }

    /// The fact of the word `bits`, a constant.
    pub fn of_bits(bits: u64) -> Option<Fact> {
        if bits >> PAYLOAD_BITS == TAG_INT {
            Some(Fact::INT)
        } else if bits < FLOAT_BELOW {
            Some(Fact::Below(bits + 1))
        } else {
            None
        }
    }
}

/// What a path knows of one word of a temporary: its fact and its constant bits (region mode).
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct WordFact {
    pub fact: Option<Fact>,
    pub konst: Option<i64>,
}

/// The temporaries' words on a path, by temporary number: (code, w0, w1).
pub type Temps = FastMap<i64, [WordFact; 3]>;

/// The temporaries whose words both of two paths know alike.
pub fn meet_temps(a: &Temps, b: &Temps) -> Temps {
    a.iter().filter(|(n, w)| b.get(n) == Some(w)).map(|(&n, &w)| (n, w)).collect()
}

/// The registers' kinds on a path, the facts of its values and the tags and guards they came from
/// (region mode only; a handler outside a region knows nothing).
#[derive(Clone, Default)]
pub struct Known {
    /// The kind each register holds, by index.
    pub env: Env,
    pub facts: FastMap<Value, Fact>,
    /// A tag (`ushr x 48`) and the words its bits are the AND of.
    pub tags: FastMap<Value, Vec<Value>>,
    /// A `band` and the words it ANDs.
    pub ands: FastMap<Value, Vec<Value>>,
    /// A compare's outcome, and what its taken branch proves.
    pub learn: FastMap<Value, Learn>,
    /// The table shapes the words hold on this path (region mode, cleared by writes that may
    /// change a table's shape: `Known::wrote`).
    pub shapes: FastMap<Value, usize>,
    /// The word each register holds on this path, while nothing wrote it (region mode).
    pub holds: BTreeMap<usize, Value>,
    /// A table word's shape address `tp + SHAPE` (`tp` a `band` of the table word), by the table
    /// word; the shape load, by the table word; and a table's slots: its field's address, its
    /// array, and the slot addresses built on it (a store to one changes no shape).
    pub shape_addr: FastMap<Value, Value>,
    pub shape_word: FastMap<Value, Value>,
    /// The address of a table's fields or array, its loaded base, and an item's address built on
    /// it: the table word, whether they are the fields (not the array), and the item's constant
    /// byte offset.
    pub slots_addr: FastMap<Value, (Value, bool)>,
    pub slots_base: FastMap<Value, (Value, bool)>,
    pub slot_addr: FastMap<Value, (Value, bool, Option<i64>)>,
    /// A select or `if` whose arms are continuations (region mode): a jump target chosen by a condition.
    pub choices: FastMap<Value, Choice>,
    /// What the path knows of each temporary's words: a temporary is a Variable, so its facts travel
    /// with it, not with the Value a read returns.
    pub temps: Temps,
    /// Which registers the frame's Variables hold (`Frame`).
    pub frame: Frame,
    /// The words whose fact a guard on this path tested: moving one into its kind's representation
    /// is that test's edge, not residue of a proven type.
    pub tested: crate::hash::FastSet<Value>,
    /// A word and its value in its kind's machine representation (`Frame::raw`): a float's f64,
    /// an int's i64 payload (sign-extended, as `as-int` gives it). Its consumers take that.
    pub unboxed: FastMap<Value, Value>,
    /// An int payload masked for boxing (`band i PAYLOAD_MASK`): the i64 it masks.
    pub masked: FastMap<Value, Value>,
    /// An unboxed int's payload shifted to the word's top (`ishl w 16` of `as-int`): the i64.
    pub lifted: FastMap<Value, Value>,
    /// The i64s that are payloads already (sign-extended from the payload's bits).
    pub payloads: crate::hash::FastSet<Value>,
    /// The words that point into the frame: `base` plus a constant byte offset, or `None` where the
    /// offset is not known.
    pub ptr: FastMap<Value, Option<i64>>,
}

/// One arm of a `Choice`: a constant continuation address, or a nested `Choice` (its value).
#[derive(Clone, Copy, Debug)]
pub enum Arm {
    Addr(u64),
    Choice(Value),
}

/// `cond ? then : other` on continuation addresses (region mode): a dispatch to the chosen one is a
/// branch to its version, not a tail call through the switch.
#[derive(Clone, Copy, Debug)]
pub struct Choice {
    pub cond: Value,
    pub then: Arm,
    pub other: Arm,
}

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
/// `versions` holds the cells' Blocks, a dispatch to one of them is a jump.
#[derive(Clone, Copy)]
pub struct Region<'a> {
    pub versions: &'a RefCell<Versions>,
    pub addr: u64,
    /// The cell's words when the region was asked for (`RegionCell::image`).
    pub image: &'a [u64],
    /// The function whose address is the handler word of each cell still in the region: the region.
    pub entry: FuncId,
    /// The registers live at each region cell's entry (`live.rs`).
    pub live: &'a Liveness,
    /// What the region's code still checks and stores (`Census`).
    pub census: &'a std::cell::Cell<Census>,
}

/// The interpretive residue a region's code keeps (typed Jones optimality: a residual of the
/// interpreter over a program should do only what the program's own code does): compares of a
/// word's tag, of a word against nil, of a table's shape, and stores of registers to the frame
/// inside the region's code. Stores where control leaves the region are the edge (`edge`), counted
/// apart and not in the total. Counted as the printer emits them; what Cranelift then removes as dead is not subtracted.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Census {
    pub tag: usize,
    pub nil: usize,
    pub shape: usize,
    pub store: usize,
    /// Representation moves on words of a proven kind (typed Jones optimality: a proven Float is
    /// an f64 and a proven Int an i64 in the residual): a float word moved to or from a float
    /// register, an integer word's payload taken out or its tag put back.
    pub rep: usize,
    /// Stores at exits (`Cx::flush_exit`): the edge, not residue.
    pub edge: usize,
}

impl Census {
    pub fn total(&self) -> usize {
        self.tag + self.nil + self.shape + self.store + self.rep
    }
}

impl std::ops::Add for Census {
    type Output = Census;
    fn add(self, o: Census) -> Census {
        Census { tag: self.tag + o.tag, nil: self.nil + o.nil, shape: self.shape + o.shape, store: self.store + o.store, rep: self.rep + o.rep, edge: self.edge + o.edge }
    }
}

impl std::ops::Sub for Census {
    type Output = Census;
    fn sub(self, o: Census) -> Census {
        Census { tag: self.tag - o.tag, nil: self.nil - o.nil, shape: self.shape - o.shape, store: self.store - o.store, rep: self.rep - o.rep, edge: self.edge - o.edge }
    }
}

impl Cx<'_, '_> {
    /// Counts one more of the residue `f` picks (region mode).
    pub fn count(&self, f: Class) {
        if let Some(r) = self.region {
            let mut c = r.census.get();
            *f(&mut c) += 1;
            r.census.set(c);
        }
    }

    /// Counts the check or move whose value is `v` where the region's live code reads it
    /// (`Versions::counted`): one only folded code took apart is not in the residual.
    pub fn count_at(&self, v: Value, f: Class) {
        if let Some(r) = self.region {
            r.versions.borrow_mut().counted.push((v, f));
        }
    }
}

/// A class of the census: the count a check or move adds to.
pub type Class = fn(&mut Census) -> &mut usize;

/// The versions of a region's cells: each cell's Block per facts it is entered with. The version
/// with no kinds is the cell's own Block, the one the region's switch enters.
#[derive(Default)]
pub struct Versions {
    pub blocks: FastMap<(u64, Entry), Block>,
    /// The versions made of each cell.
    pub made: FastMap<u64, usize>,
    /// The versions not printed yet: cell address, entry and Block.
    pub pending: Vec<(u64, Entry, Block)>,
    /// Each register's Variable, shared by every version of the region.
    pub regs: FastMap<usize, Variable>,
    /// Each register's Variable in its kind's representation (`Frame::raw`).
    pub raw: FastMap<(usize, Kind), Variable>,
    /// The checks and moves the census counts where live code reads their value (`Cx::count_at`).
    pub counted: Vec<(Value, Class)>,
    /// The kinds every path into each cell had, met over the paths: this print's, and the first
    /// print's that keys this one (a version keeps only kinds all its cell's paths agree on).
    pub arrived: FastMap<u64, Env>,
    pub outside: FastMap<u64, Env>,
    pub outside_made: crate::hash::FastSet<Block>,
    pub agreed: Option<FastMap<u64, Env>>,
}

/// Whether a cell of op `op` is specialized to a fact a write can revert (`Fact::Proto`,
/// `Fact::ProtoUnset`, vm/depend.rs): a revert rewrites the cell's handler word, so the cell is
/// entered through that word only, never by a jump to its Block.
pub fn revertible(op: &str) -> bool {
    matches!(op.rsplit_once(':'), Some((_, "Proto" | "ProtoUnset")))
}

/// The versions a cell may have: a dispatch past them enters the cell with no kinds assumed.
pub const MAX_VERSIONS: usize = 8;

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
    pub temps: FastMap<i64, Temp>,
    /// The machine values `let` names on the path being printed, innermost last.
    pub vars: Vec<(String, Value)>,
    /// The guards proved on the path being printed (a fact is checked once).
    pub proved: Vec<Ref>,
    pub module: &'a mut Unit,
    /// The cold handlers this one named, and the functions declared for the op so far.
    pub colds: Vec<Cold>,
    pub declared: &'a mut Vec<(String, FuncId)>,
    /// Direct references to host shim symbols declared in this function.
    pub shim_refs: FastMap<String, ir::FuncRef>,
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
    /// What the path knows (region mode).
    pub known: Known,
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
    /// The kinds the cell's version was entered with, the registers the path wrote since, and the
    /// lowest of those past which it may have written any: a register it did not write still has
    /// the kind it entered with (0 outside a region: nothing is kept).
    pub entry: Env,
    pub written: Regs,
    pub wrote_from: usize,
    /// The path is a cell's own, entered from outside the region (`Versions::outside`).
    pub outside: bool,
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
    /// What the path knows of the word `v`: a constant's bits, else its recorded fact (region mode).
    pub fn fact(&self, v: Value) -> Option<Fact> {
        self.region?;
        match self.constant(v) {
            Some(c) => Fact::of_bits(c as u64),
            None => self.known.facts.get(&v).copied(),
        }
    }

    /// The arm a select or choice operand `x` is: a constant address, or a recorded choice.
    fn arm_of(&self, x: Value) -> Option<Arm> {
        match self.constant(x) {
            Some(c) => Some(Arm::Addr(c as u64)),
            None => self.known.choices.contains_key(&x).then_some(Arm::Choice(x)),
        }
    }

    /// Records that the word `v` is `then` when `cond` holds, else `other` (region mode), when both
    /// arms are continuations.
    pub fn note_choice(&mut self, v: Value, cond: Value, then: Value, other: Value) {
        if self.region.is_none() {
            return;
        }
        if let (Some(then), Some(other)) = (self.arm_of(then), self.arm_of(other)) {
            self.note_choice_arms(v, cond, then, other);
        }
    }

    /// Records the word `v` as `cond ? then : other` over arms already known (region mode).
    pub fn note_choice_arms(&mut self, v: Value, cond: Value, then: Arm, other: Arm) {
        if self.region.is_some() {
            self.known.choices.insert(v, Choice { cond, then, other });
        }
    }

    /// The register index of `(r X [OFF])` when it is a constant (region mode).
    pub fn reg_index(&mut self, items: &[Ref]) -> Option<usize> {
        self.region?;
        let idx = self.field(items, false).ok()?;
        self.constant(idx).map(|c| c as usize)
    }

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

    /// Whether the path's shape facts and site reads apply: region mode. A revertible cell's Block
    /// runs only while its handler word is the region's (`enter_held`): no revert has made its
    /// site's answer stale.
    pub fn shapes_on(&self) -> bool {
        self.region.is_some()
    }

    /// The word of the cell's inline-cache site at the constant address `addr` (`width` bytes),
    /// as the cell's image holds it (`RegionCell::image`), when the site's first way caches a shape (not empty, not a dictionary entry).
    /// The site's words of a shape are fixed by it (a way's slot, the shape a key's addition
    /// makes), so a test or read on one stays right when the site changes: the run-time test
    /// then misses and takes the op's miss path. An empty site is left to the run time.
    pub fn site_word(&self, addr: Value, width: u64) -> Option<i64> {
        let r = self.region?;
        let at = self.constant(addr)? as u64;
        let site = r.addr + self.host.layout.site as u64 * WORD as u64;
        let end = site + self.host.layout.site_words as u64 * WORD as u64;
        if at < site || at + width > end {
            return None;
        }
        let first = site + self.host.konst("offset-of crate::vm::site::Site ways")? + self.host.konst("offset-of crate::vm::site::Way shape")?;
        let read = |at: u64, width: u64| -> Option<i64> {
            let bytes: Vec<u8> = r.image.iter().flat_map(|w| w.to_le_bytes()).collect();
            let from = usize::try_from(at.checked_sub(r.addr)?).ok()?;
            let b = bytes.get(from..from + width as usize)?;
            Some(match width {
                8 => u64::from_le_bytes(b.try_into().ok()?) as i64,
                _ => i64::from(u32::from_le_bytes(b.try_into().ok()?)),
            })
        };
        let (shape, dict) = (read(first, 8)? as u64, self.host.konst("crate::vm::site::DICT_ENTRY")?);
        if shape == 0 || shape == dict {
            return None;
        }
        let v = read(at, width)?;
        Some(v)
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

    /// Word `i` of the temporary `n` (0 code, 1 w0, 2 w1): its value, carrying the facts and the
    /// constant the path knows of it (region mode).
    pub fn temp_read(&mut self, n: i64, i: usize) -> Value {
        let t = self.temp(n);
        let var = [t.code, t.w0, t.w1][i];
        match self.known.temps.get(&n).map(|w| w[i]) {
            Some(WordFact { konst: Some(c), .. }) => self.iconst(c),
            Some(WordFact { fact, .. }) => {
                let v = self.b.use_var(var);
                if let Some(f) = fact {
                    self.known.facts.insert(v, f);
                }
                v
            }
            None => self.b.use_var(var),
        }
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
            Some(Atom::Int(off)) => match self.constant(v) {
                Some(c) => self.iconst(c.wrapping_add(off)),
                None => self.b.ins().iadd_imm_s(v, off),
            },
            _ => v,
        })
    }

    pub fn read_field(&mut self, offset: i32, bytes: u8, signed: bool) -> Value {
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
        if let Some(c) = self.constant(v) {
            return Ok(self.iconst((c as u64 | (TAG_INT << PAYLOAD_BITS)) as i64));
        }
        Ok(self.box_int(v))
    }

    /// A leaf `(KIND X ...)` as a value.
    pub fn leaf(&mut self, items: &[Ref]) -> R<Value> {
        let p = self.prog;
        Ok(match p.sym(items[0])? {
            "r" => {
                let index = self.reg_index(items);
                let v = match index {
                    Some(r) if let Some(Reg::Func(c)) = self.known.env.get(&r).copied() => self.iconst(c as i64),
                    Some(r) => self.reg_read(r),
                    None => {
                        self.flush();
                        let a = self.reg_addr(items)?;
                        self.load(a, 0)
                    }
                };
                self.path.reads.push((items.to_vec(), v));
                if let Some(r) = index {
                    self.read_known(r, v);
                }
                v
            }
            "p" => {
                let a = self.reg_addr(items)?;
                if self.region.is_some() {
                    let off = self.reg_index(items).map(|r| r as i64 * WORD);
                    self.known.ptr.insert(a, off);
                }
                a
            }
            "k" => self.fixed_word(self.konst_at),
            "i" => self.immediate(items)?,
            "n" => self.field(items, false)?,
            "z" => self.field(items, true)?,
            "s" => self.cell_addr(self.host.layout.site),
            "j" => self.fixed_word(self.host.layout.head),
            "t" => self.temp_read(p.int(items[1])?, 1),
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
                let n = p.int(items[1])?;
                let t = self.temp(n);
                self.b.def_var(t.code, code);
                self.b.def_var(t.w0, w0);
                self.b.def_var(t.w1, w1);
                if self.region.is_some() {
                    let words = [code, w0, w1].map(|v| WordFact { fact: self.fact(v), konst: self.constant(v) });
                    self.known.temps.insert(n, words);
                }
            }
            "r" => {
                let index = self.reg_index(items);
                self.path.wrote |= !self.path.replays(self.prog, w0);
                match index {
                    Some(r) => self.reg_write(r, w0),
                    None => {
                        self.flush();
                        let a = self.reg_addr(items)?;
                        self.store(w0, a, 0);
                        self.invalidate();
                        self.path.wrote_from = 0;
                        self.known.env.clear();
                        self.known.holds.clear();
                    }
                }
            }
            other => return Err(format!("{}: {other} is not a destination", self.op)),
        }
        Ok(())
    }
}

/// The frame's registers as Variables (region mode, `Frame`).
impl Cx<'_, '_> {
    /// The Variable of register `r`, declared on first use.
    fn reg_var(&mut self, r: usize) -> Variable {
        self.var_of(r, None)
    }

    /// Register `r`'s word Variable, or the one of its kind's representation, declared on first use.
    fn var_of(&mut self, r: usize, raw: Option<Kind>) -> Variable {
        let versions = self.region.map(|g| g.versions);
        let Some(versions) = versions else { unreachable!("a register Variable outside a region") };
        let found = {
            let v = versions.borrow();
            match raw {
                Some(k) => v.raw.get(&(r, k)).copied(),
                None => v.regs.get(&r).copied(),
            }
        };
        if let Some(v) = found {
            return v;
        }
        let v = self.b.declare_var(if raw == Some(Kind::Float) { types::F64 } else { types::I64 });
        let mut vs = versions.borrow_mut();
        match raw {
            Some(k) => vs.raw.insert((r, k), v),
            None => vs.regs.insert(r, v),
        };
        v
    }

    /// The word of `v` in its kind's representation (`Known::unboxed`): a float's bits (the same
    /// bits), an int payload's box (residue where live code reads it: `Cx::count_at`).
    pub fn boxed(&mut self, v: Value) -> Value {
        let (w, kind) = if self.b.func.dfg.value_type(v) == types::F64 {
            (self.b.ins().bitcast(types::I64, MemFlagsData::trusted(), v), Kind::Float)
        } else {
            let w = self.box_int(v);
            self.count_at(w, |c| &mut c.rep);
            self.known.payloads.insert(v);
            (w, Kind::Int)
        };
        self.known.unboxed.insert(w, v);
        self.known.facts.insert(w, kind.fact());
        w
    }

    /// The int word of payload `i`.
    fn box_int(&mut self, i: Value) -> Value {
        // The tag overwrites every bit outside the payload, even for a negative i64.
        const { assert!(TAG_INT << PAYLOAD_BITS == !PAYLOAD_MASK) };
        self.b.ins().bor_imm_s(i, (TAG_INT << PAYLOAD_BITS) as i64)
    }

    /// The payload `as-int` gives the word whose payload is `i` (sign-extended from the payload's bits).
    pub fn payload(&mut self, i: Value) -> Value {
        // Int values in the typed representation, and values returned by this method, are already
        // sign-extended payloads. Don't round-trip them through the shift pair again.
        if self.known.payloads.contains(&i) {
            return i;
        }
        let s = 64 - PAYLOAD_BITS as i64;
        let t = self.b.ins().ishl_imm_s(i, s);
        let p = self.b.ins().sshr_imm_s(t, s);
        self.known.payloads.insert(p);
        p
    }

    /// The word Variable's value of register `r`, moved there first when it is held raw.
    fn word_of(&mut self, r: usize) -> Value {
        if let Some(k) = self.known.frame.raw.remove(&r) {
            let rv = self.var_of(r, Some(k));
            let v = self.b.use_var(rv);
            let w = match k {
                Kind::Float => {
                    self.count(|c| &mut c.rep);
                    self.b.ins().bitcast(types::I64, MemFlagsData::trusted(), v)
                }
                Kind::Int => self.boxed(v),
            };
            let var = self.reg_var(r);
            self.b.def_var(var, w);
        }
        let var = self.reg_var(r);
        self.b.use_var(var)
    }

    /// Register `r` held raw as kind `k` (it is a proven one, cached).
    fn hold_raw(&mut self, r: usize, k: Kind) {
        if self.known.frame.raw.get(&r) == Some(&k) {
            return;
        }
        // A proven float in the frame is already an f64. Load it into the
        // destination register class directly, just as store_reg writes it.
        let v = if k == Kind::Float && self.known.frame.cached.insert(r) {
            self.b.ins().load(types::F64, mem_flags(), self.base, (r as i64 * WORD) as i32)
        } else {
            let w = if self.known.frame.raw.contains_key(&r) { self.word_of(r) } else { self.reg_read(r) };
            if let Some(&v) = self.known.unboxed.get(&w)
                && (self.b.func.dfg.value_type(v) == types::F64) == (k == Kind::Float)
            {
                v
            } else if let Some(bits) = self.constant(w) {
                let shift = 64 - PAYLOAD_BITS;
                match k {
                    Kind::Float => self.b.ins().f64const(f64::from_bits(bits as u64)),
                    Kind::Int => self.iconst((bits << shift) >> shift),
                }
            } else {
                self.count(|c| &mut c.rep);
                match k {
                    Kind::Float => self.b.ins().bitcast(types::F64, MemFlagsData::trusted(), w),
                    Kind::Int => self.payload(w),
                }
            }
        };
        let rv = self.var_of(r, Some(k));
        self.b.def_var(rv, v);
        self.known.frame.raw.insert(r, k);
    }

    /// The word of register `r`: its Variable's while the path holds it, else loaded once.
    /// What the path knows of register `r` is known of `v`, the word just read from it.
    pub fn read_known(&mut self, r: usize, v: Value) {
        match self.known.env.get(&r).copied() {
            Some(Reg::Kind(k)) => {
                self.known.facts.insert(v, k.fact());
            }
            Some(Reg::Tag(t)) => {
                self.known.facts.insert(v, Fact::Tag(t));
            }
            Some(Reg::Table(s)) => {
                self.known.shapes.insert(v, s);
            }
            Some(Reg::Func(_)) | None => {}
        }
        self.known.holds.insert(r, v);
    }

    pub fn reg_read(&mut self, r: usize) -> Value {
        if self.region.is_none() {
            let a = self.b.ins().iadd_imm_s(self.base, r as i64 * WORD);
            return self.load(a, 0);
        }
        if let Some(&k) = self.known.frame.raw.get(&r) {
            let rv = self.var_of(r, Some(k));
            let v = self.b.use_var(rv);
            // The same SSA payload may already have a word from a prior read.
            if let Some(&w) = self.known.holds.get(&r)
                && self.known.unboxed.get(&w) == Some(&v)
            {
                return w;
            }
            return self.boxed(v);
        }
        let var = self.reg_var(r);
        if self.known.frame.cached.contains(&r) {
            return self.b.use_var(var);
        }
        let v = self.load(self.base, (r as i64 * WORD) as i32);
        self.b.def_var(var, v);
        self.known.frame.cached.insert(r);
        v
    }

    /// Register `r` becomes `w`: its Variable's, memory written when something else may read it.
    pub fn reg_write(&mut self, r: usize, w: Value) {
        if self.region.is_none() {
            self.store(w, self.base, (r as i64 * WORD) as i32);
            return;
        }
        // A float is held as its f64; an int as its word, which its arithmetic reads directly
        // (`top`: the payload in the word's high bits).
        match self.known.unboxed.get(&w).copied().filter(|&v| self.b.func.dfg.value_type(v) == types::F64) {
            Some(v) => {
                let rv = self.var_of(r, Some(Kind::Float));
                self.b.def_var(rv, v);
                self.known.frame.raw.insert(r, Kind::Float);
            }
            None => {
                let var = self.reg_var(r);
                self.b.def_var(var, w);
                self.known.frame.raw.remove(&r);
            }
        }
        self.path.written.insert(r);
        self.known.frame.cached.insert(r);
        self.known.frame.dirty.insert(r);
        let func = self.constant(w).filter(|&c| (c as u64) >> PAYLOAD_BITS == crate::value::TAG_FUNC).map(|c| Reg::Func(c as u64));
        let reg = func.or_else(|| self.known.shapes.get(&w).map(|&s| Reg::Table(s))).or_else(|| self.fact(w).and_then(Reg::of_fact));
        self.known.env.remove(&r);
        if let Some(reg) = reg {
            self.known.env.insert(r, reg);
        }
        self.known.holds.insert(r, w);
    }

    /// Writes the registers memory is behind on, inside the region's code (a call or an access
    /// given the frame reads it): residue the census counts.
    pub fn flush(&mut self) {
        self.write_back(|c| &mut c.store);
    }

    /// Writes the registers memory is behind on where control leaves the region: the edge, whose
    /// stores are the frame's materialization for the code that runs next.
    pub fn flush_exit(&mut self) {
        self.write_back(|c| &mut c.edge);
    }

    /// Writes back the dirty registers of `regs`, counted as `kind`.
    pub fn write_regs(&mut self, regs: &[usize], kind: Class) {
        for r in regs {
            if self.known.frame.dirty.remove(r) {
                self.store_reg(*r);
                self.count(kind);
            }
        }
    }

    fn write_back(&mut self, kind: Class) {
        if self.region.is_none() {
            return;
        }
        for r in std::mem::take(&mut self.known.frame.dirty) {
            self.store_reg(r);
            self.count(kind);
        }
    }

    /// Stores register `r`'s Variable to its frame word: a float as its own f64 (its bits are the
    /// word), an int as its payload's box.
    fn store_reg(&mut self, r: usize) {
        let at = (r as i64 * WORD) as i32;
        if let Some(&k) = self.known.frame.raw.get(&r) {
            let rv = self.var_of(r, Some(k));
            let v = self.b.use_var(rv);
            match k {
                Kind::Float => {
                    self.b.ins().store(mem_flags(), v, self.base, at);
                }
                // The box is the store's: the frame word it materializes, counted with it.
                Kind::Int => {
                    let w = self.box_int(v);
                    self.store(w, self.base, at);
                }
            }
        } else {
            let var = self.reg_var(r);
            let w = self.b.use_var(var);
            self.store(w, self.base, at);
        }
    }

    /// Memory may have changed under the Variables (after a flush): registers are read again.
    pub fn invalidate(&mut self) {
        debug_assert!(self.known.frame.dirty.is_empty(), "invalidating unflushed registers");
        self.known.frame.cached.clear();
        self.known.frame.raw.clear();
    }

    /// Where the word `v` points into the frame: `Some(Some(off))` at `base + off`, `Some(None)`
    /// somewhere in it, `None` not into it.
    pub fn frame_ptr(&self, v: Value) -> Option<Option<i64>> {
        self.region?;
        if v == self.base {
            return Some(Some(0));
        }
        self.known.ptr.get(&v).copied()
    }

    /// An arm's end before a join: a jump to a block filled once every arm is printed (`join_frames`),
    /// which first loads what the join holds and this arm does not. `arg` is the arm's value.
    pub fn join_edge(&mut self, join: Block, arg: Option<Value>) -> Edge {
        if self.region.is_none() {
            let args: Vec<ir::BlockArg> = arg.into_iter().map(Into::into).collect();
            self.b.ins().jump(join, &args);
            return (join, Frame::default(), None);
        }
        let fix = self.b.create_block();
        let param = arg.map(|a| {
            let ty = self.b.func.dfg.value_type(a);
            self.b.append_block_param(fix, ty)
        });
        let args: Vec<ir::BlockArg> = arg.into_iter().map(Into::into).collect();
        self.b.ins().jump(fix, &args);
        (fix, self.known.frame.clone(), param)
    }

    /// Fills the arms' blocks of a join (`to_join`) and returns the frame the join holds: every
    /// register some arm made dirty (loaded on the arms that had not read it), and the ones all
    /// arms hold.
    pub fn join_frames(&mut self, join: Block, arms: &[Edge]) -> Frame {
        if self.region.is_none() || arms.is_empty() {
            return self.known.frame.clone();
        }
        let dirty: BTreeSet<usize> = arms.iter().flat_map(|a| a.1.dirty.iter().copied()).collect();
        let mut cached: BTreeSet<usize> = arms[0].1.cached.clone();
        for a in &arms[1..] {
            cached = cached.intersection(&a.1.cached).copied().collect();
        }
        cached.extend(dirty.iter().copied());
        let raw: BTreeMap<usize, Kind> = arms[0].1.raw.iter().filter(|(r, k)| arms[1..].iter().all(|a| a.1.raw.get(r) == Some(k))).map(|(&r, &k)| (r, k)).collect();
        for (fix, frame, param) in arms {
            self.b.switch_to_block(*fix);
            self.known.frame = frame.clone();
            // A raw register the join does not hold raw goes back to its word.
            for r in frame.raw.keys().copied().filter(|r| !raw.contains_key(r)).collect::<Vec<_>>() {
                if cached.contains(&r) {
                    self.word_of(r);
                }
            }
            for &r in cached.difference(&frame.cached) {
                let var = self.reg_var(r);
                let v = self.load(self.base, (r as i64 * WORD) as i32);
                self.b.def_var(var, v);
            }
            let args: Vec<ir::BlockArg> = param.iter().map(|&p| p.into()).collect();
            self.b.ins().jump(join, &args);
        }
        Frame { cached, dirty, raw }
    }

    /// Brings the path's raw registers to `raw` (a version's): to their kind's representation the
    /// ones it holds as words, back to words the others (`Fix`).
    pub fn fit_raw(&mut self, raw: &BTreeMap<usize, Kind>, held: &BTreeSet<usize>) {
        let off: Vec<usize> = self.known.frame.raw.iter().filter(|(r, k)| raw.get(r) != Some(k)).map(|(&r, _)| r).collect();
        for r in off {
            if held.contains(&r) {
                self.word_of(r);
            } else {
                // Not held past the jump: nothing reads it there (its write-back is done).
                self.known.frame.raw.remove(&r);
                self.known.frame.cached.remove(&r);
            }
        }
        for (&r, &k) in raw {
            self.hold_raw(r, k);
        }
    }
}
