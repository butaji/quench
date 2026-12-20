//! Shapes (hidden classes): the layout of a table's string-keyed fields. A shape is a node of a
//! transition tree: its keys are its parent's plus one, each key's slot is its position, so a slot
//! found in a shape stays valid in all its descendants. Shapes and their keys are permanent: an
//! inline cache compares shape pointers, which therefore never alias a newer shape.
//!
//! A shape's keys are a prefix of a key list shared along the tree's first branch, so a lookup is a
//! scan of one contiguous array of interned pointers.
//!
//! A shape is also the type of its fields and items: the kind each slot holds in every table of the
//! shape (`Shape::kinds`), and the kind of every item of their array parts (`Shape::items`), fixed
//! when the shape is made. A store of another kind moves the table to the shape that holds it
//! (`Shapes::fit`, `Shapes::fit_item`), so code that relies on a shape's kinds stays right for every
//! table that has the shape, and needs no check of the words it loads.

use super::str::Str;
use crate::value::{TAG_MIN, Value};

pub struct Shape {
    keys: *const Vec<*mut Str>,
    len: u32,
    /// The dictionary shape: string keys live in the table's hash part, nothing is cached.
    pub(crate) dict: bool,
    transitions: Vec<(*mut Str, *const Shape)>,
    /// The kind of each slot (`KIND_*`), fixed for life.
    pub(crate) kinds: [u64; MAX_FIELDS],
    /// The kind of every array item (`KIND_NONE` while the tables have none), fixed for life.
    pub(crate) items: u64,
    /// The shapes that differ from this one in one kind: a slot's, or the items' (`ITEMS`).
    variants: Vec<(u32, u64, *const Shape)>,
}

/// A slot's or the items' kind: every table of the shape holds there a float, a word of one tag
/// (the kind is the tag: an integer, a table, a function, a string), or any word; `KIND_NONE`,
/// no item yet.
pub const KIND_NONE: u64 = 0;
pub const KIND_FLOAT: u64 = 2;
pub const KIND_ANY: u64 = 3;
pub const KIND_INT: u64 = crate::value::TAG_INT;
pub const KIND_TABLE: u64 = crate::value::TAG_TABLE;

/// The variant of a shape that differs in its items' kind (`Shape::variants`).
const ITEMS: u32 = u32::MAX;

/// The kind of the word `v`.
#[inline(always)]
pub fn kind_of(v: Value) -> u64 {
    match v.tag() {
        t if t < TAG_MIN => KIND_FLOAT,
        // Nil and booleans share a tag a later store rarely keeps; a big integer is any number.
        crate::value::TAG_CONST | crate::value::TAG_BIGINT => KIND_ANY,
        t => t,
    }
}

/// Fields a shaped table holds before it becomes a dictionary.
pub const MAX_FIELDS: usize = 64;
/// Distinct transition edges a non-root shape keeps before dynamic additions fall back to dictionary mode.
pub const MAX_TRANSITIONS: usize = 64;
/// Distinct first-property transitions the shared root shape keeps before dictionary mode fallback.
pub const MAX_ROOT_TRANSITIONS: usize = 1024;
/// No slot: the key is not in the shape.
pub const NO_SLOT: u32 = u32::MAX;

impl Shape {
    /// Whether this shape may still add a new transition edge before falling back to dictionary mode.
    #[inline]
    pub fn can_transition(&self) -> bool {
        let cap = if self.len == 0 { MAX_ROOT_TRANSITIONS } else { MAX_TRANSITIONS };
        self.transitions.len() < cap
    }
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
    /// Whether every item of a table of shape `s` may be `v`.
    ///
    /// # Safety
    /// `s` must point to a live shape made by `Shapes`.
    #[inline(always)]
    pub unsafe fn holds_item(s: *const Shape, v: Value) -> bool {
        // SAFETY: permanent.
        let k = unsafe { (*s).items };
        k == KIND_ANY || k == kind_of(v)
    }
}

/// The arena of shapes: the root (no fields), the dictionary shape and every transition made.
pub struct Shapes {
    pub(crate) root: *const Shape,
    pub(crate) dict: *const Shape,
    /// The receiver shape of strings in inline caches: strings index through their metatable.
    pub(crate) string: *const Shape,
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
        s.root = s.make(empty, 0, false, [KIND_ANY; MAX_FIELDS], KIND_NONE);
        s.dict = s.make(empty, 0, true, [KIND_ANY; MAX_FIELDS], KIND_NONE);
        s.string = s.make(empty, 0, false, [KIND_ANY; MAX_FIELDS], KIND_ANY);
        s
    }
    pub fn len(&self) -> usize {
        self.all.len()
    }
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
    fn list(&mut self, v: Vec<*mut Str>) -> *mut Vec<*mut Str> {
        let p = Box::into_raw(Box::new(v));
        self.lists.push(p);
        p
    }
    fn make(&mut self, keys: *const Vec<*mut Str>, len: u32, dict: bool, kinds: [u64; MAX_FIELDS], items: u64) -> *const Shape {
        let p = Box::into_raw(Box::new(Shape { keys, len, dict, transitions: Vec::new(), kinds, items, variants: Vec::new() }));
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
    #[inline]
    pub unsafe fn fit(&mut self, s: *const Shape, i: usize, v: Value) -> *const Shape {
        // SAFETY: as this function's contract.
        if unsafe { Shape::fits(s, i, v) } { s } else { unsafe { self.variant(s, i as u32, KIND_ANY) } }
    }
    /// The shape a table of shape `s` takes to hold `v` as an array item, its array part `empty`
    /// before: `s`, the one of `v`'s kind (no other item to hold), or the one of any items.
    ///
    /// # Safety
    /// `s` must point to a live shape made by `Shapes`.
    #[inline]
    pub unsafe fn fit_item(&mut self, s: *const Shape, empty: bool, v: Value) -> *const Shape {
        // SAFETY: as this function's contract.
        unsafe {
            if Shape::holds_item(s, v) {
                return s;
            }
            let k = if empty { kind_of(v) } else { KIND_ANY };
            self.variant(s, ITEMS, k)
        }
    }
    /// The shape of `s`'s keys and kinds, but items of kind `k`.
    ///
    /// # Safety
    /// `s` must point to a live shape made by `Shapes`.
    pub unsafe fn with_items(&mut self, s: *const Shape, k: u64) -> *const Shape {
        // SAFETY: as this function's contract.
        unsafe { if (*s).items == k { s } else { self.variant(s, ITEMS, k) } }
    }
    /// The shape of `s`'s keys and kinds, but kind `k` for slot `what` (or the items: `ITEMS`).
    ///
    /// # Safety
    /// `s` must point to a live shape made by `Shapes`; `what` is below its length or `ITEMS`.
    unsafe fn variant(&mut self, s: *const Shape, what: u32, k: u64) -> *const Shape {
        // SAFETY: as this function's contract; shapes are permanent.
        unsafe {
            if let Some(&(_, _, w)) = (*s).variants.iter().find(|w| w.0 == what && w.1 == k) {
                return w;
            }
            let (mut kinds, mut items) = ((*s).kinds, (*s).items);
            if what == ITEMS {
                items = k;
            } else {
                kinds[what as usize] = k;
            }
            let w = self.make((*s).keys, (*s).len, (*s).dict, kinds, items);
            (*(s as *mut Shape)).variants.push((what, k, w));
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
            let c = self.make(keys, len + 1, false, kinds, (*s).items);
            (*(s as *mut Shape)).transitions.push((key, c));
            c
        }
    }
}

impl Shapes {
    /// A copy of every shape, with the shapes and key lists renamed through `map`: each old shape
    /// and list gets its copy, recorded in `map`; a key is renamed by the string it maps to there.
    /// The copy's root, dictionary and string shapes are the renamed ones.
    pub(crate) fn duplicate(&self, map: &mut crate::hash::FastMap<usize, usize>) -> Shapes {
        let mut lists = Vec::with_capacity(self.lists.len());
        for &l in &self.lists {
            let p = Box::into_raw(Box::new(Vec::new()));
            map.insert(l as usize, p as usize);
            lists.push(p);
        }
        let mut all = Vec::with_capacity(self.all.len());
        for &s in &self.all {
            // SAFETY: a live shape of `self`, copied field by field below.
            let kinds = unsafe { (*s).kinds };
            let p = Box::into_raw(Box::new(Shape { keys: std::ptr::null(), len: 0, dict: false, transitions: Vec::new(), kinds, items: 0, variants: Vec::new() }));
            map.insert(s as usize, p as usize);
            all.push(p);
        }
        // SAFETY: every pointer copied here is a live object of `self` or its copy (`map`), each
        // written once and reached through `map`.
        unsafe {
            for &l in &self.lists {
                let keys = (*l).iter().map(|&k| map[&(k as usize)] as *mut Str).collect::<Vec<_>>();
                *(map[&(l as usize)] as *mut Vec<*mut Str>) = keys;
            }
            for &s in &self.all {
                let p = map[&(s as usize)] as *mut Shape;
                (*p).keys = map[&((*s).keys as usize)] as *const Vec<*mut Str>;
                (*p).len = (*s).len;
                (*p).dict = (*s).dict;
                (*p).items = (*s).items;
                (*p).transitions = (*s).transitions.iter().map(|&(k, c)| (map[&(k as usize)] as *mut Str, map[&(c as usize)] as *const Shape)).collect();
                (*p).variants = (*s).variants.iter().map(|&(w, k, c)| (w, k, map[&(c as usize)] as *const Shape)).collect();
            }
        }
        Shapes {
            root: map[&(self.root as usize)] as *const Shape,
            dict: map[&(self.dict as usize)] as *const Shape,
            string: map[&(self.string as usize)] as *const Shape,
            all,
            lists,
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
