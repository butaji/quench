//! The heap: non-moving objects carved from one arena (`arena`), each kind in its own list,
//! collected by mark and sweep (`gc`). Values refer to objects by address (`value.rs`). The loaded
//! prototypes (`Fun`) are the heap's too, boxed, and live while something reaches them.
//! Every store into a heap object goes through its typed methods here (`Table::set*`, `Func::set_upval`,
//! `UpVal::close`), never through a raw pointer taken outside this module; the handlers' raw stores
//! are the `store-*` words of `qc/ops/prims.qc`, so a write barrier goes in those and these.

pub mod arena;
pub mod func;
pub mod gc;
pub mod handle;
pub mod hash;
pub mod list;
pub mod shape;
pub mod str;
pub mod table;

use crate::hash::FastMap;

use arena::Arena;
use func::{BigInt, Func, UpVal};
use list::ObjList;
use shape::Shapes;
use str::{Interner, Str};
use table::Table;

use crate::value::{TAG_BIGINT, TAG_FUNC, TAG_STR, TAG_TABLE, Value};
use crate::vm::NativeFn;
use crate::proto::Proto;
use crate::vm::fun::Fun;

pub struct Heap {
    /// Every object's memory; its byte count is the heap's size.
    pub(crate) arena: Arena,
    pub(crate) strs: Interner,
    pub(crate) shapes: Shapes,
    pub(crate) tables: ObjList<Table>,
    pub(crate) funcs: ObjList<Func>,
    pub(crate) upvals: ObjList<UpVal>,
    pub(crate) bigints: FastMap<i64, *mut BigInt>,
    /// Every loaded prototype, nested ones too: each is freed by the sweep once unmarked.
    pub(crate) funs: Vec<*mut Fun>,
    /// Heap allocations so far (new strings, tables, functions, upvalues, big integers).
    pub(crate) allocs: u64,
    /// A collection is due when the arena's bytes pass this.
    pub(crate) threshold: usize,
    /// Reusable GC marking worklists: cleared and kept across collections for 0-alloc marking.
    pub(crate) mark_gray: Vec<Value>,
    pub(crate) mark_funs: Vec<*const Fun>,
    /// Reusable weak-table worklist for ephemeron fixpoint marking.
    pub(crate) mark_weak: Vec<*const Table>,
    /// Hard memory ceiling in bytes (`0` = unlimited).
    pub(crate) heap_limit: usize,
    /// Finalizers attached to tables, dropped when their table is swept.
    pub(crate) finalizers: FastMap<usize, std::sync::Arc<dyn std::any::Any + Send + Sync>>,
}

/// The heap size below which no collection runs.
pub const GC_MIN: usize = 1 << 19;
/// After a collection the next is due when the heap has grown by this factor of the live bytes.
pub const GC_GROWTH: usize = 2;

impl Default for Heap {
    fn default() -> Heap {
        Heap::new()
    }
}

impl Heap {
    pub fn new() -> Heap {
        Heap {
            arena: Arena::new(),
            strs: Interner::new(),
            shapes: Shapes::new(),
            tables: ObjList::new(),
            funcs: ObjList::new(),
            upvals: ObjList::new(),
            bigints: FastMap::default(),
            funs: Vec::new(),
            allocs: 0,
            threshold: GC_MIN,
            mark_gray: Vec::new(),
            mark_funs: Vec::new(),
            mark_weak: Vec::new(),
            heap_limit: 0,
            finalizers: FastMap::default(),
        }
    }
    pub fn set_heap_limit(&mut self, bytes: usize) {
        self.heap_limit = bytes;
    }
    #[inline]
    pub fn over_limit(&self) -> bool {
        self.heap_limit > 0 && self.accounted() > self.heap_limit
    }
    pub(crate) fn take_marker(&mut self) -> gc::Marker {
        gc::Marker::new(
            std::mem::take(&mut self.mark_gray),
            std::mem::take(&mut self.mark_funs),
            std::mem::take(&mut self.mark_weak),
        )
    }
    pub(crate) fn put_marker(&mut self, m: gc::Marker) {
        let (gray, funs, weak) = m.into_parts();
        self.mark_gray = gray;
        self.mark_funs = funs;
        self.mark_weak = weak;
    }
    /// Makes a collection due at the next safe point (a phase's working data just died).
    pub fn collect_soon(&mut self) {
        self.threshold = 0;
    }
    /// The bytes the heap accounts for: its objects, and the machine code of the regions alive (which
    /// their owning prototypes free, `vm::clif`).
    #[inline]
    pub fn accounted(&self) -> usize {
        #[cfg(feature = "clif")]
        return self.arena.bytes + crate::clif::region::code_bytes();
        #[cfg(not(feature = "clif"))]
        return self.arena.bytes;
    }
    #[inline]
    pub fn str(&mut self, b: &[u8]) -> *mut Str {
        let (s, new) = self.strs.intern(&mut self.arena, b);
        self.allocs += new as u64;
        s
    }
    #[inline]
    pub fn str_value(&mut self, b: &[u8]) -> Value {
        Value::ptr(TAG_STR, self.str(b))
    }
    /// A string the VM holds forever (a name).
    pub fn fixed_str(&mut self, b: &[u8]) -> *mut Str {
        let s = self.str(b);
        // SAFETY: just interned, live.
        unsafe { (*s).fixed = true };
        s
    }
    #[inline]
    pub fn table(&mut self, narr: usize, nrec: usize) -> *mut Table {
        let t = Table::make(self, narr, nrec);
        self.allocs += 1;
        self.tables.push(t);
        t
    }
    /// A copy of live table `src` (`Table::duplicate`).
    ///
    /// # Safety
    /// `src` is a live table of this heap.
    pub unsafe fn table_copy(&mut self, src: *const Table) -> *mut Table {
        // SAFETY: as the contract.
        let t = unsafe { Table::duplicate(self, src) };
        self.allocs += 1;
        self.tables.push(t);
        t
    }
    #[inline]
    pub fn table_value(&mut self, narr: usize, nrec: usize) -> Value {
        Value::ptr(TAG_TABLE, self.table(narr, nrec))
    }
    /// A function with room for `nup` upvalues, all null until the caller places them (before
    /// anything can collect).
    pub(crate) fn func(&mut self, fun: *const Fun, native: Option<NativeFn>, nup: usize) -> *mut Func {
        let p = self.arena.alloc(Func::size(nup)).cast::<Func>();
        self.allocs += 1;
        // SAFETY: a fresh block sized for the header and `nup` upvalues.
        unsafe {
            p.write(Func::header(fun, native, nup));
            (*p).upvals_mut().fill(std::ptr::null_mut());
        }
        self.funcs.push(p);
        p
    }
    pub(crate) fn func_value(&mut self, fun: *const Fun, native: Option<NativeFn>, nup: usize) -> Value {
        Value::ptr(TAG_FUNC, self.func(fun, native, nup))
    }
    /// Loads prototype `p` and its nested ones; the heap owns the made `Fun`s.
    pub(crate) fn load_fun(&mut self, p: Box<Proto>) -> *mut Fun {
        Fun::load(p, &mut self.funs)
    }
    pub(crate) fn upval(&mut self, slot: *mut Value) -> *mut UpVal {
        let p = self.arena.boxed(UpVal { marked: false, v: slot, closed: Value::NIL });
        self.allocs += 1;
        self.upvals.push(p);
        p
    }
    /// A closed upvalue holding `v` (its variable is its own field).
    pub(crate) fn upval_closed(&mut self, v: Value) -> *mut UpVal {
        let p = self.upval(std::ptr::null_mut());
        // SAFETY: just made; its variable is its own field.
        unsafe {
            (*p).closed = v;
            (*p).v = &raw mut (*p).closed;
        }
        p
    }
    /// The integer `i`: unboxed when it fits, else the interned big integer.
    #[inline]
    pub fn int(&mut self, i: i64) -> Value {
        if Value::int_fits(i) { Value::int(i) } else { self.bigint(i) }
    }
    #[cold]
    pub fn bigint(&mut self, i: i64) -> Value {
        let arena = &mut self.arena;
        let allocs = &mut self.allocs;
        let p = *self.bigints.entry(i).or_insert_with(|| {
            *allocs += 1;
            arena.boxed(BigInt { marked: false, v: i })
        });
        Value::ptr(TAG_BIGINT, p)
    }
}

impl Drop for Heap {
    fn drop(&mut self) {
        let a = &mut self.arena;
        // SAFETY: each object is freed once, here.
        unsafe {
            self.tables.iter().for_each(|p| Table::free(p, a));
            self.funcs.iter().for_each(|p| a.free(p.cast(), Func::size((*p).nup())));
            self.upvals.iter().for_each(|p| a.unbox(p));
            self.bigints.values().for_each(|&p| a.unbox(p));
            self.funs.iter().for_each(|&f| drop(Box::from_raw(f)));
        }
        self.strs.free_all(a);
    }
}
