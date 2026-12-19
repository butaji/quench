//! Shapes (hidden classes): the layout of a table's string-keyed fields. A shape is a node of a
//! transition tree: its keys are its parent's plus one, each key's slot is its position, so a slot
//! found in a shape stays valid in all its descendants. Shapes and their keys are permanent: an
//! inline cache compares shape pointers, which therefore never alias a newer shape.
//!
//! A shape's keys are a prefix of a key list shared along the tree's first branch, so a lookup is a
//! scan of one contiguous array of interned pointers.
//!
//! A shape is also the type of its fields: the kind each slot holds in every table of the shape
//! (`Shape::kinds`), fixed when the shape is made. A store of another kind moves the table to the
//! shape that widens that slot (`Shapes::widen`), so code that relies on a shape's kinds stays right
//! for every table that has the shape, and needs no check of the words it loads.

use super::str::Str;
use crate::value::{TAG_INT, TAG_MIN, Value};

pub struct Shape {
    keys: *const Vec<*mut Str>,
    len: u32,
    /// The dictionary shape: string keys live in the table's hash part, nothing is cached.
    pub dict: bool,
    transitions: Vec<(*mut Str, *const Shape)>,
    /// The kind of each slot (`KIND_*`), fixed for life.
    pub kinds: [u64; MAX_FIELDS],
    /// The shapes that widen a slot of this one to `KIND_ANY`, by slot.
    widened: Vec<(u32, *const Shape)>,
}

/// A slot's kind: every table of the shape holds an integer there, or a float, or any word.
pub const KIND_INT: u64 = 1;
pub const KIND_FLOAT: u64 = 2;
pub const KIND_ANY: u64 = 3;

/// The kind of the word `v`.
#[inline(always)]
pub fn kind_of(v: Value) -> u64 {
    match v.tag() {
        TAG_INT => KIND_INT,
        t if t < TAG_MIN => KIND_FLOAT,
        _ => KIND_ANY,
    }
}

/// Fields a shaped table holds before it becomes a dictionary.
pub const MAX_FIELDS: usize = 64;
/// No slot: the key is not in the shape.
pub const NO_SLOT: u32 = u32::MAX;

impl Shape {
    /// The keys of shape `s`, in slot order.
    ///
    /// # Safety
    /// `s` must point to a live shape made by `Shapes`, which are permanent.
    #[inline]
    pub unsafe fn keys<'a>(s: *const Shape) -> &'a [*mut Str] {
        // SAFETY: shapes and key lists are permanent (`Shapes`); `len` never exceeds the list.
        unsafe { &(&*(*s).keys)[..(*s).len as usize] }
    }
    /// The slot of `key`, or `NO_SLOT`.
    ///
    /// # Safety
    /// `s` must point to a live shape made by `Shapes`.
    #[inline]
    pub unsafe fn find(s: *const Shape, key: *mut Str) -> u32 {
        // SAFETY: `s` is a live shape, per this function's contract.
        unsafe { Self::keys(s) }.iter().position(|&k| k == key).map_or(NO_SLOT, |i| i as u32)
    }
    /// The number of keys of shape `s`.
    ///
    /// # Safety
    /// `s` must point to a live shape made by `Shapes`.
    #[inline]
    pub unsafe fn len(s: *const Shape) -> usize {
        // SAFETY: permanent.
        unsafe { (*s).len as usize }
    }
    /// Whether slot `i` of shape `s` may hold `v`.
    ///
    /// # Safety
    /// `s` must point to a live shape made by `Shapes`, and `i` be below its length.
    #[inline(always)]
    pub unsafe fn fits(s: *const Shape, i: usize, v: Value) -> bool {
        // SAFETY: permanent; `i` below `MAX_FIELDS`.
        let k = unsafe { (*s).kinds[i] };
        k == KIND_ANY || k == kind_of(v)
    }
}

/// The arena of shapes: the root (no fields), the dictionary shape and every transition made.
pub struct Shapes {
    pub root: *const Shape,
    pub dict: *const Shape,
    /// The receiver shape of strings in inline caches: strings index through their metatable.
    pub string: *const Shape,
    all: Vec<*mut Shape>,
    lists: Vec<*mut Vec<*mut Str>>,
}

impl Default for Shapes {
    fn default() -> Shapes {
        Shapes::new()
    }
}

impl Shapes {
    pub fn new() -> Shapes {
        let mut s = Shapes { root: std::ptr::null(), dict: std::ptr::null(), string: std::ptr::null(), all: Vec::new(), lists: Vec::new() };
        let empty = s.list(Vec::new());
        s.root = s.make(empty, 0, false, [KIND_ANY; MAX_FIELDS]);
        s.dict = s.make(empty, 0, true, [KIND_ANY; MAX_FIELDS]);
        s.string = s.make(empty, 0, false, [KIND_ANY; MAX_FIELDS]);
        s
    }
    fn list(&mut self, v: Vec<*mut Str>) -> *mut Vec<*mut Str> {
        let p = Box::into_raw(Box::new(v));
        self.lists.push(p);
        p
    }
    fn make(&mut self, keys: *const Vec<*mut Str>, len: u32, dict: bool, kinds: [u64; MAX_FIELDS]) -> *const Shape {
        let p = Box::into_raw(Box::new(Shape { keys, len, dict, transitions: Vec::new(), kinds, widened: Vec::new() }));
        self.all.push(p);
        p
    }
    /// The existing child of `s` adding `key`, if any.
    ///
    /// # Safety
    /// `s` must point to a live shape made by `Shapes`.
    #[inline]
    pub unsafe fn existing(s: *const Shape, key: *mut Str) -> Option<*const Shape> {
        // SAFETY: permanent.
        unsafe { (*s).transitions.iter().find(|t| t.0 == key).map(|t| t.1) }
    }
    /// The shape a table of shape `s` takes to hold `v` in slot `i`: `s`, or the one widening slot
    /// `i` (made now if new).
    ///
    /// # Safety
    /// `s` must point to a live, non-dictionary shape made by `Shapes`, and `i` be below its length.
    pub unsafe fn fit(&mut self, s: *const Shape, i: usize, v: Value) -> *const Shape {
        // SAFETY: as this function's contract; shapes are permanent.
        unsafe {
            if Shape::fits(s, i, v) {
                return s;
            }
            if let Some(&(_, w)) = (*s).widened.iter().find(|w| w.0 as usize == i) {
                return w;
            }
            let mut kinds = (*s).kinds;
            kinds[i] = KIND_ANY;
            let w = self.make((*s).keys, (*s).len, false, kinds);
            (*(s as *mut Shape)).widened.push((i as u32, w));
            w
        }
    }
    /// The child of `s` adding `key` (made now if new, its slot of the kind of `v`), widened to
    /// hold `v` there; `key` becomes fixed.
    ///
    /// # Safety
    /// `s` must point to a live shape made by `Shapes`, and `key` to a live string.
    pub unsafe fn child(&mut self, s: *const Shape, key: *mut Str, v: Value) -> *const Shape {
        // SAFETY: `s` is a live shape, per this function's contract.
        if let Some(c) = unsafe { Self::existing(s, key) } {
            // SAFETY: the child's new slot is the parent's length.
            return unsafe { self.fit(c, Shape::len(s), v) };
        }
        // SAFETY: shapes, lists and shape keys are permanent and owned by the arena.
        unsafe {
            (*key).fixed = true;
            let (list, len) = ((*s).keys as *mut Vec<*mut Str>, (*s).len);
            let keys = if (*list).len() == len as usize {
                (*list).push(key);
                list
            } else {
                let mut v = Shape::keys(s).to_vec();
                v.push(key);
                self.list(v)
            };
            let mut kinds = (*s).kinds;
            kinds[len as usize] = kind_of(v);
            let c = self.make(keys, len + 1, false, kinds);
            (*(s as *mut Shape)).transitions.push((key, c));
            c
        }
    }
}

impl Drop for Shapes {
    fn drop(&mut self) {
        // SAFETY: each was made by `Box::into_raw` here and is freed once.
        unsafe {
            self.all.iter().for_each(|&p| drop(Box::from_raw(p)));
            self.lists.iter().for_each(|&p| drop(Box::from_raw(p)));
        }
    }
}
