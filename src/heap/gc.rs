//! Mark and sweep. The VM marks its roots (`Vm::collect`) with `Marker::value`, `drain` traces
//! everything reachable, and `Heap::sweep` frees the rest.

use super::Heap;
use super::arena::Arena;
use super::func::{BigInt, Func, UpVal};
use super::str::Str;
use super::table::Table;
use crate::vm::depend::Dep;
use crate::value::{TAG_BIGINT, TAG_FUNC, TAG_STR, TAG_TABLE, Value};

/// The gray objects: marked, their references not yet traced.
#[derive(Default)]
pub struct Marker {
    gray: Vec<Value>,
}

impl Marker {
    #[inline]
    pub fn value(&mut self, v: Value) {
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
            self.gray.push(v);
        }
    }
    pub fn values(&mut self, vs: &[Value]) {
        vs.iter().for_each(|&v| self.value(v));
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
    /// Traces until nothing gray is left.
    pub fn drain(&mut self) {
        while let Some(v) = self.gray.pop() {
            // SAFETY: gray objects are live.
            unsafe {
                if v.is(TAG_TABLE) {
                    self.table(&*v.as_ptr::<Table>());
                } else {
                    let f = &*v.as_ptr::<Func>();
                    f.upvals().iter().for_each(|&u| self.upval(u));
                }
            }
        }
    }
    fn table(&mut self, t: &Table) {
        if !t.meta().is_null() {
            self.value(Value::ptr(TAG_TABLE, t.meta()));
        }
        self.values(t.arr());
        self.values(t.slots());
        for &(k, v) in t.hash().ents() {
            self.value(k);
            self.value(v);
        }
        for &d in t.watchers() {
            if let Dep::Rebind { target, key, generic } = d {
                self.value(Value::ptr(TAG_TABLE, target));
                self.value(Value::ptr(TAG_STR, key));
                self.value(generic);
            }
        }
    }
}

impl Heap {
    /// Frees every unmarked object, clears the marks and sets the next threshold.
    pub fn sweep(&mut self) {
        let a = &mut self.arena;
        self.strs.sweep(a);
        // SAFETY: the lists hold live objects; each freed object leaves its list.
        unsafe {
            self.tables.retain(|t| std::mem::take(&mut (*t).marked) || {
                (*t).die();
                Table::free(t, a);
                false
            });
            self.funcs.retain(|f| std::mem::take(&mut (*f).marked) || {
                a.free(f.cast(), Func::size((*f).nup()));
                false
            });
            self.upvals.retain(|u| keep(a, u, &mut (*u).marked));
            self.bigints.retain(|_, &mut b| keep(a, b, &mut (*b).marked));
        }
        self.threshold = (self.arena.bytes * super::GC_GROWTH).max(super::GC_MIN);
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
