//! Tables: an array part for the keys 1..n, shaped string-keyed fields (slots laid out by the
//! table's `Shape`), and a hash part for every other key. A table becomes a dictionary (string
//! keys in the hash part, the dictionary shape) past `MAX_FIELDS` fields, or when a string key is
//! added by a dynamic store that no existing transition covers.
//!
//! Invariants: string keys are all in the slots (shaped) or all in the hash part (dictionary); the
//! hash part never holds the integer key `arr.len() + 1`, and the array part never ends in nil, so
//! `arr.len()` is a border (`#t`).

use super::hash::Hash;
use super::shape::{MAX_FIELDS, NO_SLOT, Shape, Shapes};
use super::str::Str;
use crate::value::{TAG_INT, TAG_STR, Value};
use crate::vm::depend::Dep;

#[repr(C)]
pub struct Table {
    pub marked: bool,
    /// Some inline cache depends on this table's string keys or metatable (`watchers`).
    pub watched: bool,
    pub shape: *const Shape,
    pub meta: *mut Table,
    pub slots: Vec<Value>,
    pub arr: Vec<Value>,
    pub hash: Hash,
    /// What relies on this table's string keys or metatable (`vm/depend.rs`).
    pub watchers: Vec<Dep>,
}

/// The largest buffer (in values) a recycled table keeps; a bigger one is freed so a dead big
/// table does not pin its memory.
const KEEP_VALUES: usize = 16;

fn reuse(v: &mut Vec<Value>) {
    if v.capacity() > KEEP_VALUES {
        *v = Vec::new();
    } else {
        v.clear();
    }
}

/// How a new string key may extend the shape: a store whose key is a constant of the code
/// (`Create`) builds the transition tree; a dynamic store only follows it.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Grow {
    Create,
    Follow,
}

impl Table {
    pub fn new(shapes: &Shapes, narr: usize, nrec: usize) -> Table {
        Table {
            marked: false,
            watched: false,
            shape: shapes.root,
            meta: std::ptr::null_mut(),
            slots: Vec::with_capacity(nrec),
            arr: Vec::with_capacity(narr),
            hash: Hash::default(),
            watchers: Vec::new(),
        }
    }
    /// Makes a dead table new again for reuse (`Heap::table`), keeping its small buffers.
    pub fn recycle(&mut self, shapes: &Shapes) {
        // A dead holder is never written again: its rebinds stay (their targets may be dead too).
        self.watched = false;
        std::mem::take(&mut self.watchers).into_iter().filter(|d| matches!(d, Dep::Site(_))).for_each(Dep::invalidate);
        self.shape = shapes.root;
        self.meta = std::ptr::null_mut();
        reuse(&mut self.slots);
        reuse(&mut self.arr);
        self.hash = Hash::default();
    }
    pub fn bytes(&self) -> usize {
        size_of::<Table>() + (self.slots.capacity() + self.arr.capacity()) * size_of::<Value>() + self.hash.bytes()
    }
    /// Invalidates the inline caches that depend on this table's string keys or metatable.
    #[inline]
    pub fn touch(&mut self) {
        if self.watched {
            self.watched = false;
            std::mem::take(&mut self.watchers).into_iter().for_each(Dep::invalidate);
        }
    }
    pub fn watch(&mut self, d: Dep) {
        if !self.watchers.contains(&d) {
            self.watchers.push(d);
        }
        self.watched = true;
    }
    /// Overwrites the existing string key `k` in place (no shape change); absent keys stay absent.
    pub fn replace_str(&mut self, k: *mut Str, v: Value) {
        self.touch();
        // SAFETY: shapes are permanent.
        if unsafe { (*self.shape).dict } {
            if let Some(e) = self.hash.find(Value::ptr(TAG_STR, k)) {
                self.hash.ents[e].1 = v;
            }
        } else {
            let s = Shape::find(self.shape, k);
            if s != NO_SLOT {
                self.slots[s as usize] = v;
            }
        }
    }

    #[inline]
    pub fn get_int(&self, i: i64) -> Value {
        match self.arr.get((i as usize).wrapping_sub(1)) {
            Some(&v) => v,
            None if self.hash.is_empty() => Value::NIL,
            None => self.hash.get(Value::int(i)),
        }
    }
    #[inline]
    pub fn get_str(&self, k: *mut Str) -> Value {
        // SAFETY: a table's shape is live (permanent).
        if unsafe { (*self.shape).dict } {
            return self.hash.get(Value::ptr(TAG_STR, k));
        }
        match Shape::find(self.shape, k) {
            NO_SLOT => Value::NIL,
            // SAFETY: a shaped table has a slot for each key of its shape.
            s => unsafe { *self.slots.get_unchecked(s as usize) },
        }
    }
    /// Raw get of a normalized key.
    #[inline]
    pub fn get(&self, k: Value) -> Value {
        match k.tag() {
            TAG_INT => self.get_int(k.as_int()),
            TAG_STR => self.get_str(k.as_ptr()),
            _ => self.hash.get(k),
        }
    }

    /// `self[i] = v`; returns the bytes the table grew by.
    pub fn set_int(&mut self, i: i64, v: Value) -> usize {
        let n = self.arr.len();
        let at = (i as usize).wrapping_sub(1);
        if at < n {
            self.arr[at] = v;
            if v.is_nil() && at + 1 == n {
                while self.arr.last().is_some_and(|x| x.is_nil()) {
                    self.arr.pop();
                }
            }
            0
        } else if at == n && !v.is_nil() {
            self.push(v)
        } else if Value::int_fits(i) {
            self.hash.set(Value::int(i), v)
        } else {
            unreachable!("big integer keys are stored by `set`")
        }
    }
    fn push(&mut self, v: Value) -> usize {
        let cap = self.arr.capacity();
        self.arr.push(v);
        while !self.hash.is_empty() {
            let k = Value::int(self.arr.len() as i64 + 1);
            let Some(e) = self.hash.find(k) else { break };
            let moved = std::mem::replace(&mut self.hash.ents[e].1, Value::NIL);
            if moved.is_nil() {
                break;
            }
            self.arr.push(moved);
        }
        (self.arr.capacity() - cap) * size_of::<Value>()
    }
    /// `self[k] = v` for a string key; returns the bytes the table grew by.
    pub fn set_str(&mut self, shapes: &mut Shapes, k: *mut Str, v: Value, grow: Grow) -> usize {
        self.touch();
        // SAFETY: shapes are permanent.
        if unsafe { (*self.shape).dict } {
            return self.hash.set(Value::ptr(TAG_STR, k), v);
        }
        let slot = Shape::find(self.shape, k);
        if slot != NO_SLOT {
            self.slots[slot as usize] = v;
            return 0;
        }
        if v.is_nil() {
            return 0;
        }
        let next = match grow {
            Grow::Create if Shape::len(self.shape) < MAX_FIELDS => Some(shapes.child(self.shape, k)),
            _ => Shapes::existing(self.shape, k),
        };
        match next {
            Some(s) => {
                let cap = self.slots.capacity();
                self.slots.push(v);
                self.shape = s;
                (self.slots.capacity() - cap) * size_of::<Value>()
            }
            None => self.to_dict(shapes) + self.hash.set(Value::ptr(TAG_STR, k), v),
        }
    }
    fn to_dict(&mut self, shapes: &Shapes) -> usize {
        let before = self.hash.bytes();
        let keys = Shape::keys(self.shape);
        let slots = std::mem::take(&mut self.slots);
        for (&k, v) in keys.iter().zip(slots) {
            self.hash.set(Value::ptr(TAG_STR, k), v);
        }
        self.shape = shapes.dict;
        self.hash.bytes().saturating_sub(before)
    }
    /// Raw set of a normalized, non-nil, non-NaN key.
    pub fn set(&mut self, shapes: &mut Shapes, k: Value, v: Value, grow: Grow) -> usize {
        match k.tag() {
            TAG_INT => self.set_int(k.as_int(), v),
            TAG_STR => self.set_str(shapes, k.as_ptr(), v, grow),
            _ => self.hash.set(k, v),
        }
    }
    pub fn set_meta(&mut self, m: *mut Table) {
        self.touch();
        self.meta = m;
    }

    /// `#t`: the array part's border.
    #[inline]
    pub fn len(&self) -> usize {
        self.arr.len()
    }

    /// The entry after normalized key `k` (nil: the first) in iteration order (array, slots,
    /// hash); `Err` when `k` is not a key of the table.
    pub fn next(&self, k: Value) -> Result<Option<(Value, Value)>, ()> {
        let from = self.position(k)?;
        let n = self.arr.len();
        for i in from..n {
            if !self.arr[i].is_nil() {
                return Ok(Some((Value::int(i as i64 + 1), self.arr[i])));
            }
        }
        let keys = Shape::keys(self.shape);
        for i in from.saturating_sub(n)..self.slots.len() {
            if !self.slots[i].is_nil() {
                return Ok(Some((Value::ptr(TAG_STR, keys[i]), self.slots[i])));
            }
        }
        Ok(self.hash.next_from(from.saturating_sub(n + self.slots.len())))
    }
    /// The iteration position just after key `k`.
    fn position(&self, k: Value) -> Result<usize, ()> {
        let (n, f) = (self.arr.len(), self.slots.len());
        if k.is_nil() {
            return Ok(0);
        }
        if k.is_int() && (k.as_int() as usize).wrapping_sub(1) < n {
            return Ok(k.as_int() as usize);
        }
        // SAFETY: shapes are permanent.
        if k.is(TAG_STR) && !unsafe { (*self.shape).dict } {
            let s = Shape::find(self.shape, k.as_ptr());
            return if s == NO_SLOT { Err(()) } else { Ok(n + s as usize + 1) };
        }
        self.hash.find(k).map(|i| n + f + i + 1).ok_or(())
    }
}
