//! Mark and sweep. The VM marks its roots (`Vm::collect`) with `Marker::value`, `drain` traces
//! everything reachable, and `Heap::sweep` frees the rest. A closure reaches its prototype (`Fun`),
//! which reaches its constants and nested prototypes.

use super::Heap;
use super::arena::Arena;
use super::func::{BigInt, Func, UpVal};
use super::str::Str;
use super::table::Table;
use crate::vm::depend::Dep;
use crate::vm::fun::Fun;
use crate::value::{TAG_BIGINT, TAG_FUNC, TAG_STR, TAG_TABLE, Value};

/// The gray objects: marked, their references not yet traced.
#[derive(Default)]
pub struct Marker {
    gray: Vec<Value>,
    /// Marked prototypes whose constants and nested prototypes are not yet traced.
    funs: Vec<*const Fun>,
    /// Marked weak-key tables whose hash entries are resolved by the ephemeron fixpoint loop.
    weak: Vec<*const Table>,
}

/// Whether `v` is live after marking (non-heap immediates are always live).
///
/// # Safety
/// Every heap pointer in `v` must be a live object whose mark bit is valid.
#[inline]
unsafe fn is_marked(v: Value) -> bool {
    // SAFETY: as the contract.
    unsafe {
        match v.tag() {
            TAG_STR => (*v.as_ptr::<Str>()).marked,
            TAG_BIGINT => (*v.as_ptr::<BigInt>()).marked,
            TAG_TABLE => (*v.as_ptr::<Table>()).marked,
            TAG_FUNC => (*v.as_ptr::<Func>()).marked,
            _ => true,
        }
    }
}

impl Marker {
    pub(crate) fn new(gray: Vec<Value>, funs: Vec<*const Fun>, weak: Vec<*const Table>) -> Self {
        Marker { gray, funs, weak }
    }
    /// Builds a marker from raw GC worklists.
    ///
    /// # Safety
    /// Every `Value`, `Fun`, and `Table` pointer must be live with valid mark bits for the full
    /// duration of any call to `drain`.
    pub unsafe fn new_unchecked(gray: Vec<Value>, funs: Vec<*const Fun>, weak: Vec<*const Table>) -> Self {
        Self::new(gray, funs, weak)
    }
    pub fn into_parts(self) -> (Vec<Value>, Vec<*const Fun>, Vec<*const Table>) {
        (self.gray, self.funs, self.weak)
    }
    #[inline]
    pub(crate) fn value(&mut self, v: Value) {
        // SAFETY: all in-crate callers pass live Values from the heap being marked.
        unsafe { self.value_unchecked(v) }
    }
    /// Adds a raw Value to this marker and marks it immediately.
    ///
    /// # Safety
    /// Every heap pointer in `v` must point to a live object of the matching tag with a valid mark
    /// bit. It must remain live until `drain` completes.
    pub unsafe fn value_unchecked(&mut self, v: Value) {
        // SAFETY: a value's heap reference is a live object of its tag's kind.
        unsafe {
            match v.tag() {
                TAG_STR => (*v.as_ptr::<Str>()).marked = true,
                TAG_BIGINT => (*v.as_ptr::<BigInt>()).marked = true,
                TAG_TABLE => self.object(&mut (*v.as_ptr::<Table>()).marked, v),
                TAG_FUNC => self.object(&mut (*v.as_ptr::<Func>()).marked, v),
                _ => {}
            }
        }
    }
    fn object(&mut self, marked: &mut bool, v: Value) {
        if !*marked {
            *marked = true;
            prefetch(v.as_ptr::<u8>());
            self.gray.push(v);
        }
    }
    pub(crate) fn values(&mut self, vs: &[Value]) {
        // SAFETY: in-crate roots and table contents are live in the active heap.
        unsafe { self.values_unchecked(vs) }
    }
    /// Adds raw Values to this marker.
    ///
    /// # Safety
    /// Every heap pointer in `vs` must point to a live object of the matching tag with a valid
    /// mark bit, and remain live until `drain` completes.
    pub unsafe fn values_unchecked(&mut self, vs: &[Value]) {
        vs.iter().for_each(|&v| unsafe { self.value_unchecked(v) });
    }
    /// Marks upvalue `u` and the value it refers to.
    ///
    /// # Safety
    /// `u` must point to a live upvalue whose variable is live.
    pub unsafe fn upval(&mut self, u: *mut UpVal) {
        // SAFETY: a live upvalue; its variable is live.
        unsafe {
            (*u).marked = true;
            self.value(*(*u).v);
        }
    }
    /// Marks prototype `f` (null for a native) and, the first time, queues it for `drain` to trace.
    fn fun(&mut self, f: *const Fun) {
        if f.is_null() {
            return;
        }
        // SAFETY: a closure's prototype is live: it is freed only when unmarked, and the sweep
        // clears the marks of the live ones.
        let m = unsafe { &mut *f.cast_mut() };
        if !m.marked {
            m.marked = true;
            self.funs.push(f);
        }
    }
    /// Traces until nothing gray is left, resolving ephemeron (`weak_keys`) tables.
    /// Each weak entry is visited once: an entry whose key is not marked yet waits in
    /// `pending` by key address; when that key is later marked and drained, its values
    /// are marked. This is linear in live weak entries even for long key/value chains.
    #[inline]
    pub fn drain(&mut self) {
        let mut pending: crate::hash::FastMap<u64, Vec<Value>> = Default::default();
        let mut weak_i = 0usize;
        loop {
            while !self.funs.is_empty() || !self.gray.is_empty() {
                if let Some(f) = self.funs.pop() {
                    // SAFETY: a marked prototype is live.
                    let f = unsafe { &*f };
                    self.values(&f.consts);
                    f.protos.iter().for_each(|&p| self.fun(p));
                } else if let Some(v) = self.gray.pop() {
                    if let Some(vals) = pending.remove(&v.payload()) {
                        for val in vals {
                            self.value(val);
                        }
                    }
                    // SAFETY: gray objects are live.
                    unsafe {
                        if v.is(TAG_TABLE) {
                            self.table(&*v.as_ptr::<Table>());
                        } else {
                            let f = &*v.as_ptr::<Func>();
                            self.fun(f.fun);
                            f.upvals().iter().for_each(|&u| self.upval(u));
                        }
                    }
                }
            }
            if weak_i < self.weak.len() {
                // SAFETY: weak tables in `self.weak` are marked and live.
                let t = unsafe { &*self.weak[weak_i] };
                weak_i += 1;
                for &(k, v) in t.hash().ents() {
                    if k.is_nil() || v.is_nil() {
                        continue;
                    }
                    // SAFETY: entries of a live weak table hold live-or-unmarked objects.
                    if unsafe { is_marked(k) } {
                        self.value(v);
                    } else {
                        pending.entry(k.payload()).or_default().push(v);
                    }
                }
                continue;
            }
            break;
        }
        self.weak.clear();
    }
    fn table(&mut self, t: &Table) {
        if !t.meta().is_null() {
            self.value(Value::ptr(TAG_TABLE, t.meta()));
        }
        self.values(t.arr());
        self.values(t.slots());
        if t.weak_keys {
            self.weak.push(t as *const Table);
        } else {
            for &(k, v) in t.hash().ents() {
                self.value(k);
                self.value(v);
            }
        }
        for &d in t.watchers() {
            if let Dep::Rebind { target, key, generic, slot } = d {
                self.value(Value::ptr(TAG_TABLE, target));
                self.value(Value::ptr(TAG_STR, key));
                self.value(generic);
                self.value(slot);
            }
        }
    }
}

/// Asks the cache to fetch the line at `p` (a hint: no effect on the program).
#[inline(always)]
pub fn prefetch(p: *const u8) {
    #[cfg(target_arch = "x86_64")]
    // SAFETY: a prefetch never faults, whatever the address.
    unsafe {
        std::arch::x86_64::_mm_prefetch::<{ std::arch::x86_64::_MM_HINT_T0 }>(p.cast());
    }
    #[cfg(not(target_arch = "x86_64"))]
    let _ = p;
}

impl Heap {
    /// Frees every unmarked object, clears the marks and sets the next threshold.
    pub fn sweep(&mut self) {
        let a = &mut self.arena;
        // The code of the prototypes about to be freed, by address: no table may keep a dependent
        // in it once it is freed. Tables are swept before the prototypes for this reason.
        // SAFETY: the marks are as `Marker` left them; the prototypes are live.
        let mut dead: Vec<(usize, usize)> = self.funs.iter().filter(|&&f| unsafe { !(*f).marked }).map(|&f| unsafe { (*f).code_range() }).collect();
        dead.sort_unstable();
        // Ephemeron sweep: clear weak-table entries whose keys are unmarked before any object is freed,
        // then compact the cleared slots out of the hash part.
        // SAFETY: marks are finalized and no object has been freed yet.
        unsafe {
            self.tables.iter().for_each(|t| {
                if (*t).marked && (*t).weak_keys && (*t).retain_weak_entries(|k| is_marked(k)) {
                    (*t).compact_hash(a);
                }
            });
        }
        self.strs.sweep(a);
        let finalizers = &mut self.finalizers;
        // SAFETY: the lists hold live objects; each freed object leaves its list.
        unsafe {
            self.tables.retain(|t| {
                if std::mem::take(&mut (*t).marked) {
                    if !dead.is_empty() {
                        (*t).forget_code(&dead);
                    }
                    return true;
                }
                finalizers.remove(&(t as usize));
                (*t).die(&mut self.shapes);
                Table::free(t, a);
                false
            });
            self.funs.retain(|&f| std::mem::take(&mut (*f).marked) || {
                drop(Box::from_raw(f));
                false
            });
            self.funcs.retain(|f| std::mem::take(&mut (*f).marked) || {
                a.free(f.cast(), Func::size((*f).nup()));
                false
            });
            self.upvals.retain(|u| keep(a, u, &mut (*u).marked));
            self.bigints.retain(|_, &mut b| keep(a, b, &mut (*b).marked));
        }
        // Sublinear (sqrt) growth: ~2x on small heaps, tight overhead on large heaps (V8 rule).
        let live = self.accounted();
        let grow = (live.isqrt().saturating_mul(2048)).clamp(live / 8, live).max(super::GC_MIN);
        self.threshold = live.saturating_add(grow);
    }
}

/// Keeps a marked object (clearing its mark) or frees it.
///
/// # Safety
/// `p` is a live object made by `Arena::boxed`, `marked` its mark.
unsafe fn keep<T>(a: &mut Arena, p: *mut T, marked: &mut bool) -> bool {
    std::mem::take(marked) || {
        // SAFETY: as the contract.
        unsafe { a.unbox(p) };
        false
    }
}
