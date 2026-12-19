//! Table prims: string keys through an inline-cache site, integer keys through the array part,
//! constructors and `#`, and their runtime fallbacks.

use crate::heap::shape::NO_SLOT;
use crate::heap::str::Str;
use crate::heap::table::Table;
use crate::proto::slot;
use crate::value::{TAG_BLOCK, TAG_STR, TAG_TABLE, Value};
use crate::vm::site::{DICT_ENTRY, Site, Way};
use crate::vm::{Name, Vm};

// The site's two ways (vm/site.rs): the hot prims check way 0 (and the dictionary entry it may
// hold); the `*_alt` prims check way 1, which the op's cold handler tries before the runtime.

/// Whether table `tp`'s shape is way `w`'s.
#[inline(always)]
fn of_shape(tp: *const Table, w: *const Way) -> bool {
    // SAFETY: a live table; `w` a way of a live site.
    unsafe { (*tp).shape() == (*w).shape }
}

/// The own field of table `tp` (shape way `w`'s): its slot's value when set; else the metatable
/// decides (nil without one).
#[inline(always)]
fn own_get(tp: *const Table, w: *const Way) -> Option<Value> {
    // SAFETY: a table of the way's shape has its slot (`NO_SLOT`: none, and then no metatable
    // answers).
    unsafe {
        let slot = (*w).slot;
        if slot != NO_SLOT {
            let v = (*tp).slot(slot as usize);
            if !v.is_nil() {
                return Some(v);
            }
        }
        (*tp).meta().is_null().then_some(Value::NIL)
    }
}

/// The cached answer of `t.k` at a site `s` when `t` has it in its own fields (way 0), or a
/// dictionary entry (way 0 holds it); an inherited answer runs in the `Fact::Proto` variant.
#[inline(always)]
pub(crate) fn field_get(t: Value, s: *const Site) -> Option<Value> {
    if !t.is(TAG_TABLE) {
        return None;
    }
    let tp = t.as_ptr::<Table>();
    // SAFETY: `s` is a live site.
    let w = unsafe { &raw const (*s).ways[0] };
    if of_shape(tp, w) {
        return own_get(tp, w);
    }
    // SAFETY: a table value references a live table.
    dict_entry(unsafe { &*tp }, s).map(|e| e.1)
}

/// `field_get` for way 1: the cold handler's second try.
#[inline(always)]
pub(crate) fn field_get_alt(t: Value, s: *const Site) -> Option<Value> {
    if !t.is(TAG_TABLE) {
        return None;
    }
    let tp = t.as_ptr::<Table>();
    // SAFETY: `s` is a live site.
    let w = unsafe { &raw const (*s).ways[1] };
    if of_shape(tp, w) { own_get(tp, w) } else { None }
}

/// Way 1 hit at site `s`: it becomes way 0 (the monomorphic entry the hot prims check first).
pub(crate) fn promote(s: *mut Site) {
    // SAFETY: `s` is a live site of the running function.
    unsafe { (*s).promote() };
}

/// Whether table `tp`'s metatable has the shape and `__index` way `w` was filled with.
#[inline(always)]
fn meta_matches(tp: *const Table, w: *const Way) -> bool {
    // SAFETY: a live table; `mslot` is a slot of `mshape`.
    unsafe {
        let m = (*tp).meta();
        !m.is_null() && (*m).shape() == (*w).mshape && (*m).slot((*w).mslot as usize) == (*w).holder
    }
}

/// The inherited answer of way `w` for table `tp` of its shape: only the receiver is checked (its
/// shape, its metatable's shape and `__index`); the answer is a dependency (the cell reverts).
#[inline(always)]
fn inherited(tp: *const Table, w: *const Way) -> Option<Value> {
    // SAFETY: `w` is a way of a live site.
    meta_matches(tp, w).then(|| unsafe { (*w).value })
}

/// The inherited answer of `t.k` at a cell's site `s` (filled with the key absent from `t`'s
/// shape), way 0: the `Fact::Proto` variant's handler.
#[inline(always)]
pub(crate) fn proto_get(t: Value, s: *const Site) -> Option<Value> {
    if !t.is(TAG_TABLE) {
        return None;
    }
    let tp = t.as_ptr::<Table>();
    // SAFETY: `s` is a live site.
    let w = unsafe { &raw const (*s).ways[0] };
    if of_shape(tp, w) { inherited(tp, w) } else { None }
}

/// `proto_get` for way 1.
#[inline(always)]
pub(crate) fn proto_get_alt(t: Value, s: *const Site) -> Option<Value> {
    if !t.is(TAG_TABLE) {
        return None;
    }
    let tp = t.as_ptr::<Table>();
    // SAFETY: `s` is a live site.
    let w = unsafe { &raw const (*s).ways[1] };
    if of_shape(tp, w) { inherited(tp, w) } else { None }
}

/// `t.k` at a cell's site `s` filled with the key's slot in way `w`'s shape unset: the slot when
/// it is set, else the inherited answer.
#[inline(always)]
fn slot_or_proto(tp: *const Table, w: *const Way) -> Option<Value> {
    // SAFETY: a receiver of the way's shape has the slot.
    let v = unsafe { (*tp).slot((*w).slot as usize) };
    if !v.is_nil() { Some(v) } else { inherited(tp, w) }
}

/// `slot_or_proto` for way 0: the `Fact::ProtoUnset` variant's handler.
#[inline(always)]
pub(crate) fn slot_or_proto_get(t: Value, s: *const Site) -> Option<Value> {
    if !t.is(TAG_TABLE) {
        return None;
    }
    let tp = t.as_ptr::<Table>();
    // SAFETY: `s` is a live site.
    let w = unsafe { &raw const (*s).ways[0] };
    if of_shape(tp, w) { slot_or_proto(tp, w) } else { None }
}

/// `slot_or_proto` for way 1.
#[inline(always)]
pub(crate) fn slot_or_proto_get_alt(t: Value, s: *const Site) -> Option<Value> {
    if !t.is(TAG_TABLE) {
        return None;
    }
    let tp = t.as_ptr::<Table>();
    // SAFETY: `s` is a live site.
    let w = unsafe { &raw const (*s).ways[1] };
    if of_shape(tp, w) { slot_or_proto(tp, w) } else { None }
}

/// The hash entry way 0 of site `s` caches for table `t`, while it still holds the key with a
/// non-nil value.
#[inline(always)]
fn dict_entry(t: &Table, s: *const Site) -> Option<&(Value, Value)> {
    // SAFETY: `s` is a live site.
    unsafe {
        let w = &(*s).ways[0];
        if w.shape != DICT_ENTRY {
            return None;
        }
        let e = t.hash().ents().get(w.slot as usize)?;
        (e.0 == w.holder && !e.1.is_nil()).then_some(e)
    }
}

/// Stores `t.k = v` through site `s` if the cache covers it; returns whether it did.
#[inline(always)]
pub(crate) fn field_set(vm: &mut Vm, t: Value, s: *const Site, v: Value) -> bool {
    if !t.is(TAG_TABLE) {
        return false;
    }
    // SAFETY: as `cached_get`; a transition's slot is the next one.
    unsafe {
        let tp = &mut *t.as_ptr::<Table>();
        if tp.watched() {
            return false;
        }
        let w = &(*s).ways[0];
        if tp.shape() != w.shape {
            if v.is_nil() || dict_entry(tp, s).is_none() {
                return false;
            }
            tp.set_entry(w.slot as usize, v);
            return true;
        }
        let meta_ok = tp.meta().is_null() || (*tp.meta()).shape() == w.mshape;
        if (*s).next.is_null() {
            let i = w.slot as usize;
            if !meta_ok && tp.slot(i).is_nil() {
                return false;
            }
            tp.set_slot(i, v);
        } else {
            // Growing the slots buffer is the slow path's (a call the fast path does not make).
            if !meta_ok || !tp.has_slot_room() {
                return false;
            }
            tp.push_slot(&mut vm.heap.arena, v);
            tp.set_shape((*s).next);
        }
        true
    }
}

/// The raw value of the string key `k` in table `t` (nil when absent): `Table::get_str`.
#[inline(always)]
pub(crate) fn str_get(t: Value, k: Value) -> Value {
    // SAFETY: a table value references a live table; a string value references a live string.
    unsafe { (*t.as_ptr::<Table>()).get_str(k.as_ptr()) }
}

/// `t[i]` for a table `t` and a string or integer key `i` in its array part, without a runtime
/// lookup: a nil answer is nil when `t` has no metatable (no `__index` applies), else a miss.
#[inline(always)]
pub(crate) fn index_get(t: Value, i: Value) -> Option<Value> {
    if !t.is(TAG_TABLE) {
        return None;
    }
    let v = if i.is(TAG_STR) {
        str_get(t, i)
    } else if i.is_int() {
        // SAFETY: a table value references a live table.
        *unsafe { (*t.as_ptr::<Table>()).arr() }.get((i.as_int() as usize).wrapping_sub(1))?
    } else {
        return None;
    };
    if !v.is_nil() {
        return Some(v);
    }
    // SAFETY: a table value references a live table.
    unsafe { (*t.as_ptr::<Table>()).meta().is_null() }.then_some(Value::NIL)
}

/// `t[i] = v` for an integer `i` straight into a table without a metatable.
#[inline(always)]
pub(crate) fn index_set(t: Value, i: Value, v: Value) -> bool {
    if !(t.is(TAG_TABLE) && i.is_int() && !v.is_nil()) {
        return false;
    }
    // SAFETY: a table value references a live table.
    let tp = unsafe { &mut *t.as_ptr::<Table>() };
    if !tp.meta().is_null() {
        return false;
    }
    let at = (i.as_int() as usize).wrapping_sub(1);
    if tp.set_arr(at, v) {
        return true;
    }
    // The append with room (the hash part and growth are the slow path's).
    at == tp.arr().len() && tp.try_push_item(v)
}


/// The string a string constant references.
#[inline(always)]
pub(crate) fn str_of(k: Value) -> *mut Str {
    k.as_ptr::<Str>()
}

/// `#t` for a table without a metatable (its border).
#[inline(always)]
pub(crate) fn len_raw(v: Value) -> Option<Value> {
    if !v.is(TAG_TABLE) {
        return None;
    }
    // SAFETY: a table value references a live table.
    let tp = unsafe { &*v.as_ptr::<Table>() };
    tp.meta().is_null().then(|| Value::int(tp.len() as i64))
}

impl Vm {
    #[inline(always)]
    pub(crate) fn globals_value(&self) -> Value {
        Value::ptr(TAG_TABLE, self.globals)
    }

    /// A new table with room for `narr` array items and `nrec` fields.
    pub(crate) fn new_table(&mut self, narr: usize, nrec: usize) -> Value {
        self.heap.table_value(narr, nrec)
    }

    /// Allocates a 4-slot JS instance with metatable `mts[ctor]`, calling `jf-fn-mt` on cold miss.
    pub(crate) fn js_alloc(&mut self, ctor: Value, mts: Value) -> Result<Value, ()> {
        let mut mt = if mts.is(TAG_TABLE) { self.raw_get(mts, ctor) } else { Value::NIL };
        if !mt.is(TAG_TABLE) {
            let f = self.get_global("jf-fn-mt");
            if f.is_nil() {
                self.err = self.error_at("js-alloc: missing jf-fn-mt");
                return Err(());
            }
            mt = self.call_mm(f, &[ctor])?;
        }
        let t = self.heap.table(0, 4);
        if mt.is(TAG_TABLE) {
            // SAFETY: `t` and `mt` are live tables.
            unsafe { (*t).set_meta(mt.as_ptr::<Table>()) };
        }
        Ok(Value::ptr(TAG_TABLE, t))
    }

    /// R[a][first+j] = R[a+j] for j in 1 ..= n (n = 0: up to `mtop`).
    pub(crate) fn set_list(&mut self, base: *mut Value, a: usize, n: usize, first: usize) {
        // SAFETY: `mtop` ends the values when n = 0; R[a] holds the table its constructor made.
        unsafe {
            let n = if n == 0 { self.mtop.offset_from(base.add(a + 1)) as usize } else { n };
            let tp = &mut *(*base.add(a)).as_ptr::<Table>();
            for j in 1..=n {
                tp.set_int(&mut self.heap, (first + j) as i64, *base.add(a + j));
            }
        }
    }

    /// `#v` with every fallback: strings, `__len`, errors.
    #[cold]
    pub(crate) fn len(&mut self, v: Value) -> Result<Value, ()> {
        if v.is(TAG_STR) {
            // SAFETY: a string value references a live string.
            return Ok(Value::int(i64::from(unsafe { (*v.as_ptr::<Str>()).len })));
        }
        if v.is(TAG_BLOCK) {
            return Ok(Value::int(self.block_len(v) as i64));
        }
        let h = self.metamethod(v, Name::Len);
        if !h.is_nil() {
            return self.call_mm(h, &[v, v]);
        }
        if v.is(TAG_TABLE) {
            // SAFETY: as above.
            return Ok(Value::int(unsafe { (*v.as_ptr::<Table>()).len() } as i64));
        }
        self.err = self.error_at(&format!("attempt to get length of a {} value{}", self.type_of(v), self.varinfo(slot::OBJECT)));
        Err(())
    }

    /// R[b] .. ... .. R[c].
    pub(crate) fn concat_regs(&mut self, base: *mut Value, b: usize, c: usize) -> Result<Value, ()> {
        // SAFETY: registers b..=c of the frame.
        let vs = unsafe { std::slice::from_raw_parts(base.add(b), c + 1 - b) };
        self.concat(vs)
    }
}
