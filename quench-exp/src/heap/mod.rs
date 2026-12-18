//! The heap: non-moving objects, each kind in its own list, collected by mark and sweep
//! (`gc`). Values refer to objects by address (`value.rs`).

pub mod func;
pub mod gc;
pub mod hash;
pub mod shape;
pub mod str;
pub mod table;

use std::collections::HashMap;

use func::{BigInt, Func, UpVal};
use shape::Shapes;
use str::{Interner, Str};
use table::Table;

use crate::value::{TAG_BIGINT, TAG_FUNC, TAG_STR, TAG_TABLE, Value};

pub struct Heap {
    pub strs: Interner,
    pub shapes: Shapes,
    pub tables: Vec<*mut Table>,
    /// Dead tables kept for reuse, recycled by the sweep (no more than were live before it).
    pub spare_tables: Vec<*mut Table>,
    pub funcs: Vec<*mut Func>,
    pub upvals: Vec<*mut UpVal>,
    pub bigints: HashMap<i64, *mut BigInt>,
    /// Bytes allocated (an estimate kept by the allocators and recounted by each sweep).
    pub bytes: usize,
    /// A collection is due when `bytes` passes this.
    pub threshold: usize,
}

/// The heap size below which no collection runs.
pub const GC_MIN: usize = 1 << 20;
/// After a collection the next is due when the heap has grown by this factor of the live bytes.
pub const GC_GROWTH: usize = 2;

impl Heap {
    pub fn new() -> Heap {
        Heap {
            strs: Interner::new(),
            shapes: Shapes::new(),
            tables: Vec::new(),
            spare_tables: Vec::new(),
            funcs: Vec::new(),
            upvals: Vec::new(),
            bigints: HashMap::new(),
            bytes: 0,
            threshold: GC_MIN,
        }
    }
    #[inline]
    pub fn gc_due(&self) -> bool {
        self.bytes > self.threshold
    }
    pub fn str(&mut self, b: &[u8]) -> *mut Str {
        let (s, new) = self.strs.intern(b);
        if new {
            self.bytes += Str::size(b.len());
        }
        s
    }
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
    pub fn table(&mut self, narr: usize, nrec: usize) -> *mut Table {
        let t = match self.spare_tables.pop() {
            Some(t) => {
                // SAFETY: a recycled table is owned by the spare list alone.
                unsafe {
                    (*t).slots.reserve(nrec);
                    (*t).arr.reserve(narr);
                }
                t
            }
            None => Box::into_raw(Box::new(Table::new(&self.shapes, narr, nrec))),
        };
        // SAFETY: just made.
        self.bytes += unsafe { (*t).bytes() };
        self.tables.push(t);
        t
    }
    pub fn table_value(&mut self, narr: usize, nrec: usize) -> Value {
        Value::ptr(TAG_TABLE, self.table(narr, nrec))
    }
    pub fn func(&mut self, f: Func) -> Value {
        self.bytes += f.bytes();
        let p = Box::into_raw(Box::new(f));
        self.funcs.push(p);
        Value::ptr(TAG_FUNC, p)
    }
    pub fn upval(&mut self, slot: *mut Value) -> *mut UpVal {
        let p = Box::into_raw(Box::new(UpVal { marked: false, v: slot, closed: Value::NIL }));
        self.bytes += size_of::<UpVal>();
        self.upvals.push(p);
        p
    }
    /// The integer `i`: unboxed when it fits, else the interned big integer.
    #[inline]
    pub fn int(&mut self, i: i64) -> Value {
        if Value::int_fits(i) { Value::int(i) } else { self.bigint(i) }
    }
    #[cold]
    pub fn bigint(&mut self, i: i64) -> Value {
        let bytes = &mut self.bytes;
        let p = *self.bigints.entry(i).or_insert_with(|| {
            *bytes += size_of::<BigInt>();
            Box::into_raw(Box::new(BigInt { marked: false, v: i }))
        });
        Value::ptr(TAG_BIGINT, p)
    }
}

impl Drop for Heap {
    fn drop(&mut self) {
        // SAFETY: each object was made by `Box::into_raw` and is freed once, here.
        unsafe {
            self.tables.iter().chain(&self.spare_tables).for_each(|&p| drop(Box::from_raw(p)));
            self.funcs.iter().for_each(|&p| drop(Box::from_raw(p)));
            self.upvals.iter().for_each(|&p| drop(Box::from_raw(p)));
            self.bigints.values().for_each(|&p| drop(Box::from_raw(p)));
        }
    }
}
