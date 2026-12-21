//! Tables: an array part for the keys 1..n, shaped string-keyed fields (slots laid out by the
//! table's `Shape`), and a hash part for every other key. A table becomes a dictionary (string
//! keys in the hash part, the dictionary shape) past `MAX_FIELDS` fields, or when a string key is
//! added by a dynamic store that no existing transition covers.
//!
//! Layout: a 64-byte header, then an inline region sized at creation for the constructor's fields
//! and items, so a table built by its constructor is one arena block. The slots and the array
//! part start in the inline region and move out of it, to a buffer of their own, only to grow.
//! The slot count is the shape's length, so the header stores capacities, not lengths, for slots.
//!
//! Invariants: string keys are all in the slots (shaped) or all in the hash part (dictionary); the
//! hash part never holds the integer key `arr_len + 1`, and the array part never ends in nil, so
//! `arr_len` is a border (`#t`).

use super::Heap;
use super::arena::Arena;
use super::hash::Hash;
use super::shape::{MAX_FIELDS, NO_SLOT, Shape, Shapes};
use super::str::Str;
use crate::value::{TAG_INT, TAG_STR, Value};
use crate::vm::depend::Dep;

/// Byte offsets of the header fields the generated handlers read or store (`qc/ops/prims.qc`).
pub mod layout {
    use super::Table;
    pub const SHAPE: usize = std::mem::offset_of!(Table, shape);
    pub const META: usize = std::mem::offset_of!(Table, meta);
    pub const SLOTS: usize = std::mem::offset_of!(Table, slots);
    pub const ARR: usize = std::mem::offset_of!(Table, arr);
    pub const ARR_LEN: usize = std::mem::offset_of!(Table, arr_len);
    pub const SLOT_CAP: usize = std::mem::offset_of!(Table, slot_cap);
    pub const ARR_CAP: usize = std::mem::offset_of!(Table, arr_cap);
    pub const HASH: usize = std::mem::offset_of!(Table, hash);
    pub const WATCHERS: usize = std::mem::offset_of!(Table, watchers);
}

/// The error of `Table::next`: the key is not in the table.
#[derive(Debug)]
pub struct NotAKey;

#[repr(C)]
pub struct Table {
    pub(crate) marked: bool,
    /// When true, GC treats hash-part entries as ephemerons: a value is retained only if its key
    /// is reachable, and entries with dead keys are cleared during sweep.
    pub(crate) weak_keys: bool,
    /// Values in the inline region after the header.
    inline: u16,
    slot_cap: u32,
    shape: *const Shape,
    meta: *mut Table,
    slots: *mut Value,
    arr: *mut Value,
    arr_len: u32,
    arr_cap: u32,
    hash: Hash,
    /// What relies on this table's string keys or metatable (`vm/depend.rs`); null when nothing.
    watchers: *mut Vec<Dep>,
}

/// The largest inline region (the `inline` field's range); a bigger constructor's parts start
/// in buffers of their own.
const INLINE_MAX: usize = u16::MAX as usize;
/// The capacity a part's first buffer of its own holds at least.
const GROW_MIN: usize = 4;
/// A buffer of its own grows by this factor.
const GROWTH: usize = 2;

/// How a new string key may extend the shape: a store whose key is a constant of the code
/// (`Create`) builds the transition tree; a dynamic store only follows it.
// A word, not a byte, as `vm::arith::Arith` is: a shim's parameter (src/clif/call.rs).
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u64)]
pub enum Grow {
    Create,
    Follow,
}

fn block_size(inline: usize) -> usize {
    size_of::<Table>() + inline * size_of::<Value>()
}

/// A buffer of `n` values (dangling, never read, when empty).
fn values(arena: &mut Arena, n: usize) -> *mut Value {
    if n == 0 { std::ptr::NonNull::dangling().as_ptr() } else { arena.alloc(n * size_of::<Value>()).cast() }
}

impl Table {
    /// A new table with room for `narr` array items and `nrec` fields: inline when they fit.
    #[inline]
    pub fn make(heap: &mut Heap, narr: usize, nrec: usize) -> *mut Table {
        let n = narr + nrec;
        let inline = if n <= INLINE_MAX { n } else { 0 };
        let t = heap.arena.alloc(block_size(inline)).cast::<Table>();
        // SAFETY: a fresh block sized for the header and `inline` values.
        unsafe {
            let region = t.add(1).cast::<Value>();
            let (slots, arr) = if inline == n {
                (region, region.add(nrec))
            } else {
                (values(&mut heap.arena, nrec), values(&mut heap.arena, narr))
            };
            t.write(Table {
                marked: false,
                weak_keys: false,
                inline: inline as u16,
                slot_cap: nrec as u32,
                shape: heap.shapes.root,
                meta: std::ptr::null_mut(),
                slots,
                arr,
                arr_len: 0,
                arr_cap: narr as u32,
                hash: Hash::EMPTY,
                watchers: std::ptr::null_mut(),
            });
        }
        t
    }
    /// A new table with the keys and values of `src` (its shape shared, no metatable): one
    /// block sized for its fields and items, the hash part copied entry for entry.
    ///
    /// # Safety
    /// `src` must be a live table of `heap`.
    pub unsafe fn duplicate(heap: &mut Heap, src: *const Table) -> *mut Table {
        // SAFETY: as the contract; the new table is a distinct block.
        unsafe {
            let s = &*src;
            let (slots, arr) = (s.slots(), s.arr());
            let t = Table::make(heap, arr.len(), slots.len());
            let tp = &mut *t;
            std::ptr::copy_nonoverlapping(slots.as_ptr(), tp.slots, slots.len());
            std::ptr::copy_nonoverlapping(arr.as_ptr(), tp.arr, arr.len());
            tp.shape = s.shape;
            tp.arr_len = s.arr_len;
            tp.hash = s.hash.duplicate(&mut heap.arena);
            t
        }
    }
    /// Renames the pointers of `t`, a `duplicate` of the live table `src` whose values, metatable
    /// and shape are another heap's: each through `rename` (a value's new value) and `ptr` (an old
    /// address's new one). The copy keeps no watchers: its dependents are the source's.
    ///
    /// # Safety
    /// `t` is a `duplicate` of `src`, not yet renamed, and every pointer of `src` is renamed by
    /// `rename`/`ptr`.
    pub(crate) unsafe fn rename(t: *mut Table, src: &Table, rename: &dyn Fn(Value) -> Value, ptr: &dyn Fn(usize) -> usize) {
        // SAFETY: as the contract: `t`'s buffers hold the shape's fields and `arr_len` items.
        unsafe {
            let tp = &mut *t;
            for i in 0..Shape::len(src.shape) {
                *tp.slots.add(i) = rename(*tp.slots.add(i));
            }
            for i in 0..tp.arr_len as usize {
                *tp.arr.add(i) = rename(*tp.arr.add(i));
            }
            for (k, v) in tp.hash.ents_mut() {
                *k = rename(*k);
                *v = rename(*v);
            }
            tp.hash.reseat();
            tp.shape = ptr(src.shape as usize) as *const Shape;
            tp.meta = if src.meta.is_null() { std::ptr::null_mut() } else { ptr(src.meta as usize) as *mut Table };
            tp.weak_keys = src.weak_keys;
        }
    }
    /// Frees `t` and its buffers (its dependents are not told: the sweep tells them first).
    ///
    /// # Safety
    /// `t` is a dead table of `arena`, unreachable and not used again.
    pub unsafe fn free(t: *mut Table, arena: &mut Arena) {
        // SAFETY: as the contract; a watcher list is a box of the table's.
        unsafe {
            let tp = &mut *t;
            drop(tp.take_watchers());
            tp.free_values(arena, tp.slots, tp.slot_cap as usize);
            tp.free_values(arena, tp.arr, tp.arr_cap as usize);
            std::mem::replace(&mut tp.hash, Hash::EMPTY).free(arena);
            arena.free(t.cast(), block_size(tp.inline as usize));
        }
    }
    /// Frees a part's buffer of `cap` values unless it is (in) the inline region.
    fn free_values(&self, arena: &mut Arena, p: *mut Value, cap: usize) {
        let region = (self as *const Table).wrapping_add(1).cast::<Value>().cast_mut();
        if cap > 0 && !(region <= p && p < region.wrapping_add(self.inline as usize)) {
            // SAFETY: a part's own buffer, allocated with its capacity.
            unsafe { arena.free(p.cast(), cap * size_of::<Value>()) }
        }
    }
    /// Moves a part's `len` values from `p` (capacity `cap`) to a buffer of its own of at least
    /// `need` values: the new buffer and its capacity.
    fn regrow(&self, arena: &mut Arena, p: *mut Value, len: usize, cap: usize, need: usize) -> (*mut Value, usize) {
        let cap2 = need.max(cap * GROWTH).max(GROW_MIN);
        let q = values(arena, cap2);
        // SAFETY: `p` holds `len` values; `q` has room for `cap2` >= `len`.
        unsafe { std::ptr::copy_nonoverlapping(p, q, len) };
        self.free_values(arena, p, cap);
        (q, cap2)
    }

    /// The field slots (as many as the shape has keys; none in a dictionary).
    #[inline(always)]
    pub fn slots(&self) -> &[Value] {
        // SAFETY: the slots buffer holds the shape's length of initialized values.
        unsafe { std::slice::from_raw_parts(self.slots, Shape::len(self.shape)) }
    }
    /// The shape of the fields (permanent): a dictionary's is the dictionary shape.
    #[inline(always)]
    pub fn shape(&self) -> *const Shape {
        self.shape
    }
    /// The metatable (null when none).
    #[inline(always)]
    pub fn meta(&self) -> *mut Table {
        self.meta
    }
    /// The hash part.
    #[inline(always)]
    pub(crate) fn hash(&self) -> &Hash {
        &self.hash
    }
    /// Field slot `i`.
    ///
    /// # Safety
    /// `i` is a slot of the table's shape.
    #[inline(always)]
    pub unsafe fn slot(&self, i: usize) -> Value {
        // SAFETY: as the contract.
        unsafe { *self.slots.add(i) }
    }
    /// Makes the fields' shape `shape` (a permanent shape of the table's transitions or dictionary).
    #[inline(always)]
    pub(crate) fn set_shape(&mut self, shape: *const Shape) {
        self.shape = shape;
    }
    /// Appends a field's value: the shape becomes one with a key more (the caller sets it).
    #[inline]
    pub(crate) fn push_slot(&mut self, arena: &mut Arena, v: Value) {
        // SAFETY: a table's shape is permanent and live.
        let len = unsafe { Shape::len(self.shape) };
        if len == self.slot_cap as usize {
            let (p, cap) = self.regrow(arena, self.slots, len, len, len + 1);
            (self.slots, self.slot_cap) = (p, cap as u32);
        }
        // SAFETY: below the capacity.
        unsafe { self.slots.add(len).write(v) };
    }
    /// The array part.
    #[inline(always)]
    pub fn arr(&self) -> &[Value] {
        // SAFETY: the array buffer holds `arr_len` initialized values.
        unsafe { std::slice::from_raw_parts(self.arr, self.arr_len as usize) }
    }
    /// Stores `v` at array item `at` (0-based) when the array part has one; whether it did. The
    /// table takes the shape whose items may be `v`, unless `v` is nil past the last item, which
    /// the caller then drops from the array part.
    #[inline(always)]
    fn set_arr(&mut self, shapes: &mut Shapes, at: usize, v: Value) -> bool {
        let n = self.arr_len as usize;
        if at >= n {
            return false;
        }
        if !(v.is_nil() && at + 1 == n) {
            // SAFETY: a table's shape is permanent and live.
            self.shape = unsafe { shapes.fit_item(self.shape, false, v) };
        }
        // SAFETY: below the array part's length.
        unsafe { *self.arr.add(at) = v };
        true
    }

    /// Clears hash-part entries whose key is dead according to `keep` (ephemeron sweep).
    /// Returns whether any entry was cleared.
    pub fn retain_weak_entries(&mut self, mut keep: impl FnMut(Value) -> bool) -> bool {
        let mut removed = false;
        for ent in self.hash.ents_mut() {
            if !ent.0.is_nil() && !ent.1.is_nil() && !keep(ent.0) {
                ent.1 = Value::NIL;
                removed = true;
            }
        }
        removed
    }
    /// Rebuilds the hash part without cleared weak entries, shrinking its capacity.
    pub fn compact_hash(&mut self, arena: &mut Arena) {
        if !self.hash.is_empty() {
            self.hash.rehash(arena);
        }
    }

    #[inline(always)]
    pub fn watched(&self) -> bool {
        !self.watchers.is_null()
    }
    /// The dependents, taken off the table (none when unwatched).
    #[inline]
    fn take_watchers(&mut self) -> Vec<Dep> {
        if !self.watched() {
            return Vec::new();
        }
        // SAFETY: a watcher list is a box of this table's.
        *unsafe { Box::from_raw(std::mem::replace(&mut self.watchers, std::ptr::null_mut())) }
    }
    /// The dependents (empty when unwatched).
    #[inline]
    pub(crate) fn watchers(&self) -> &[Dep] {
        // SAFETY: a watcher list is a live box of this table's.
        if self.watched() { unsafe { &*self.watchers } } else { &[] }
    }
    /// Invalidates what relies on this table's string keys or metatable.
    #[inline]
    pub(crate) fn touch(&mut self, shapes: &mut Shapes) {
        if self.watched() {
            self.take_watchers().into_iter().for_each(|d| d.invalidate(shapes));
        }
    }
    /// Invalidates broad dependencies and dependencies on this string slot, preserving unrelated
    /// slot-specific watchers.
    #[inline]
    fn touch_str(&mut self, shapes: &mut Shapes, key: *mut Str) {
        if !self.watched() {
            return;
        }
        let field = Value::ptr(TAG_STR, key);
        if self.watchers().iter().all(|d| d.reads(field)) {
            return self.touch(shapes);
        }
        // Detach the affected readers before rebinding. A rebind may write back to this
        // holder and must still see the other readers, without borrowing the list twice.
        // SAFETY: the watched table owns the live list and retains at least one reader.
        let watchers = unsafe { &mut *self.watchers };
        let retired: Vec<_> = watchers.extract_if(.., |d| d.reads(field)).collect();
        retired.into_iter().for_each(|d| d.invalidate(shapes));
    }
    /// Tells a dead table's cache sites; its rebinds stay (their targets may be dead too, and a
    /// dead holder is never written again).
    #[inline]
    pub(crate) fn die(&mut self, _shapes: &mut Shapes) {
        self.take_watchers().into_iter().for_each(Dep::invalidate_site);
    }
    /// Drops the dependents that point into the code of prototypes being freed (`dead`: sorted
    /// address ranges, see `Dep::in_code`): their cells never run again.
    pub(crate) fn forget_code(&mut self, dead: &[(usize, usize)]) {
        if self.watched() {
            // SAFETY: a watcher list is a live box of this table's.
            unsafe { (*self.watchers).retain(|d| !d.in_code(dead)) };
        }
    }
    pub(crate) fn watch(&mut self, d: Dep) {
        if !self.watched() {
            self.watchers = Box::into_raw(Box::default());
        }
        // SAFETY: the list is live (just made or kept).
        let ws = unsafe { &mut *self.watchers };
        if !ws.contains(&d) {
            ws.push(d);
        }
    }
    /// Overwrites the existing string key `k` in place; absent keys stay absent.
    ///
    /// # Safety
    /// `k` must be a live string, and `self`'s shape must be live (permanent).
    pub unsafe fn replace_str(&mut self, shapes: &mut Shapes, k: *mut Str, v: Value) {
        self.touch_str(shapes, k);
        // SAFETY: shapes are permanent.
        if unsafe { (*self.shape).dict } {
            if let Some(e) = self.hash.find(Value::ptr(TAG_STR, k)) {
                self.hash.ents_mut()[e].1 = v;
            }
        } else {
            // SAFETY: the key and shape are live.
            unsafe { self.overwrite_slot(shapes, k, v) };
        }
    }

    /// A memo can be rebound from a typed value to nil. Its shape must admit the new
    /// value just as for any other write to an existing field.
    /// # Safety
    /// The key and the table's non-dictionary shape must be live.
    #[inline]
    unsafe fn overwrite_slot(&mut self, shapes: &mut Shapes, k: *mut Str, v: Value) -> bool {
        // SAFETY: the key and shape are live.
        let slot = unsafe { Shape::find(self.shape, k) };
        if slot == NO_SLOT {
            return false;
        }
        // SAFETY: widening preserves the index of this existing slot.
        unsafe {
            self.shape = shapes.fit(self.shape, slot as usize, v);
            debug_assert!(Shape::fits(self.shape, slot as usize, v));
            *self.slots.add(slot as usize) = v;
        }
        true
    }

    #[inline]
    pub(crate) fn get_int(&self, i: i64) -> Value {
        match self.arr().get((i as usize).wrapping_sub(1)) {
            Some(&v) => v,
            None if self.hash.is_empty() => Value::NIL,
            None => self.hash.get(Value::int(i)),
        }
    }
    /// Raw get of the string key `k` (nil when absent).
    ///
    /// # Safety
    /// `k` must be a live string.
    #[inline]
    pub(crate) unsafe fn get_str(&self, k: *mut Str) -> Value {
        // SAFETY: a table's shape is live (permanent).
        if unsafe { (*self.shape).dict } {
            return self.hash.get(Value::ptr(TAG_STR, k));
        }
        // SAFETY: a table's shape is permanent and live.
        match unsafe { Shape::find(self.shape, k) } {
            NO_SLOT => Value::NIL,
            // SAFETY: a shaped table has a slot for each key of its shape.
            s => unsafe { *self.slots.add(s as usize) },
        }
    }
    /// Raw get of a normalized key.
    #[inline]
    pub(crate) fn get(&self, k: Value) -> Value {
        match k.tag() {
            TAG_INT => self.get_int(k.as_int()),
            // SAFETY: a string value references a live string.
            TAG_STR => unsafe { self.get_str(k.as_ptr()) },
            _ => self.hash.get(k),
        }
    }

    /// `self[i] = v`.
    pub(crate) fn set_int(&mut self, heap: &mut Heap, i: i64, v: Value) {
        let n = self.arr_len as usize;
        let at = (i as usize).wrapping_sub(1);
        if self.set_arr(&mut heap.shapes, at, v) {
            if v.is_nil() && at + 1 == n {
                let kept = self.arr().iter().rposition(|x| !x.is_nil()).map_or(0, |j| j + 1);
                self.arr_len = kept as u32;
            }
        } else if at == n && !v.is_nil() {
            self.push(heap, v);
        } else if Value::int_fits(i) {
            self.hash.set(&mut heap.arena, Value::int(i), v);
        } else {
            unreachable!("big integer keys are stored by `set`")
        }
    }
    /// Appends `v` to the array part, then moves the keys that follow it out of the hash part.
    fn push(&mut self, heap: &mut Heap, v: Value) {
        self.push_item(heap, v);
        while !self.hash.is_empty() {
            let k = Value::int(i64::from(self.arr_len) + 1);
            let Some(e) = self.hash.find(k) else { break };
            let moved = std::mem::replace(&mut self.hash.ents_mut()[e].1, Value::NIL);
            if moved.is_nil() {
                break;
            }
            self.push_item(heap, moved);
        }
    }
    /// Appends the item `v`: the table takes the shape whose items may be `v`.
    fn push_item(&mut self, heap: &mut Heap, v: Value) {
        // SAFETY: a table's shape is permanent and live.
        self.shape = unsafe { heap.shapes.fit_item(self.shape, self.arr_len == 0, v) };
        let arena = &mut heap.arena;
        let len = self.arr_len as usize;
        if len == self.arr_cap as usize {
            let (p, cap) = self.regrow(arena, self.arr, len, len, len + 1);
            (self.arr, self.arr_cap) = (p, cap as u32);
        }
        // SAFETY: below the capacity.
        unsafe { self.arr.add(len).write(v) };
        self.arr_len += 1;
    }
    /// `self[k] = v` for a string key.
    ///
    /// # Safety
    /// `k` must be a live string.
    pub unsafe fn set_str(&mut self, heap: &mut Heap, k: *mut Str, v: Value, grow: Grow) {
        self.touch_str(&mut heap.shapes, k);
        // SAFETY: shapes are permanent.
        if unsafe { (*self.shape).dict } {
            return self.hash.set(&mut heap.arena, Value::ptr(TAG_STR, k), v);
        }
        // SAFETY: the key is live and the shape is not a dictionary.
        if unsafe { self.overwrite_slot(&mut heap.shapes, k, v) } || v.is_nil() {
            return;
        }
        // SAFETY: a table's shape and the key `k` are live, permanent pointers.
        let len = unsafe { Shape::len(self.shape) };
        let next = match grow {
            Grow::Create if len < MAX_FIELDS => match unsafe { super::shape::Shapes::existing(self.shape, k) } {
                Some(c) => Some(unsafe { heap.shapes.fit(c, len, v) }),
                None if unsafe { (*self.shape).can_transition() } => Some(unsafe { heap.shapes.child(self.shape, k, v) }),
                None => None,
            },
            // SAFETY: the child's new slot is the parent's length.
            _ => unsafe { super::shape::Shapes::existing(self.shape, k) }.map(|c| unsafe { heap.shapes.fit(c, len, v) }),
        };
        match next {
            Some(s) => {
                self.push_slot(&mut heap.arena, v);
                self.set_shape(s);
            }
            None => {
                self.make_dict(heap);
                self.hash.set(&mut heap.arena, Value::ptr(TAG_STR, k), v);
            }
        }
    }
    fn make_dict(&mut self, heap: &mut Heap) {
        // SAFETY: a table's shape is permanent and live.
        for (i, &k) in unsafe { Shape::keys(self.shape) }.iter().enumerate() {
            // SAFETY: a slot of the shape.
            let v = unsafe { *self.slots.add(i) };
            self.hash.set(&mut heap.arena, Value::ptr(TAG_STR, k), v);
        }
        self.free_values(&mut heap.arena, self.slots, self.slot_cap as usize);
        (self.slots, self.slot_cap) = (values(&mut heap.arena, 0), 0);
        // SAFETY: shapes are permanent; the dictionary keeps the array part and its items' kind.
        self.shape = unsafe { heap.shapes.with_items(heap.shapes.dict, (*self.shape).items) };
    }
    /// Raw set of a normalized, non-nil, non-NaN key.
    #[inline]
    pub(crate) fn set(&mut self, heap: &mut Heap, k: Value, v: Value, grow: Grow) {
        match k.tag() {
            TAG_INT => self.set_int(heap, k.as_int(), v),
            // SAFETY: a string value references a live string.
            TAG_STR => unsafe { self.set_str(heap, k.as_ptr(), v, grow) },
            _ => self.hash.set(&mut heap.arena, k, v),
        }
    }
    #[inline]
    pub(crate) fn set_meta(&mut self, shapes: &mut Shapes, m: *mut Table) {
        self.touch(shapes);
        self.meta = m;
    }

    /// `#t`: the array part's border.
    #[inline]
    pub fn len(&self) -> usize {
        self.arr_len as usize
    }
    /// Whether the array part has no border (`#t` is zero).
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The entry after normalized key `k` (nil: the first) in iteration order (array, slots,
    /// hash); `Err` when `k` is not a key of the table.
    pub(crate) fn next(&self, k: Value) -> Result<Option<(Value, Value)>, NotAKey> {
        let from = self.position(k)?;
        let (arr, slots) = (self.arr(), self.slots());
        if let Some(i) = (from..arr.len()).find(|&i| !arr[i].is_nil()) {
            return Ok(Some((Value::int(i as i64 + 1), arr[i])));
        }
        // SAFETY: a table's shape is permanent and live.
        let keys = unsafe { Shape::keys(self.shape) };
        if let Some(i) = (from.saturating_sub(arr.len())..slots.len()).find(|&i| !slots[i].is_nil()) {
            return Ok(Some((Value::ptr(TAG_STR, keys[i]), slots[i])));
        }
        Ok(self.hash.next_from(from.saturating_sub(arr.len() + slots.len())))
    }
    /// The iteration position just after key `k`.
    fn position(&self, k: Value) -> Result<usize, NotAKey> {
        let (n, f) = (self.len(), self.slots().len());
        if k.is_nil() {
            return Ok(0);
        }
        if k.is_int() && (k.as_int() as usize).wrapping_sub(1) < n {
            return Ok(k.as_int() as usize);
        }
        // SAFETY: shapes are permanent.
        if k.is(TAG_STR) && !unsafe { (*self.shape).dict } {
            // SAFETY: a table's shape is permanent and live.
            let s = unsafe { Shape::find(self.shape, k.as_ptr()) };
            return if s == NO_SLOT { Err(NotAKey) } else { Ok(n + s as usize + 1) };
        }
        self.hash.find(k).map(|i| n + f + i + 1).ok_or(NotAKey)
    }
}
