//! Shapes (hidden classes): the layout of a table's string-keyed fields. A shape is a node of a
//! transition tree: its keys are its parent's plus one, each key's slot is its position, so a slot
//! found in a shape stays valid in all its descendants. Shapes and their keys are permanent: an
//! inline cache compares shape pointers, which therefore never alias a newer shape.
//!
//! A shape's keys are a prefix of a key list shared along the tree's first branch, so a lookup is a
//! scan of one contiguous array of interned pointers.

use super::str::Str;

pub struct Shape {
    keys: *const Vec<*mut Str>,
    len: u32,
    /// The dictionary shape: string keys live in the table's hash part, nothing is cached.
    pub dict: bool,
    transitions: Vec<(*mut Str, *const Shape)>,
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
        s.root = s.make(empty, 0, false);
        s.dict = s.make(empty, 0, true);
        s.string = s.make(empty, 0, false);
        s
    }
    fn list(&mut self, v: Vec<*mut Str>) -> *mut Vec<*mut Str> {
        let p = Box::into_raw(Box::new(v));
        self.lists.push(p);
        p
    }
    fn make(&mut self, keys: *const Vec<*mut Str>, len: u32, dict: bool) -> *const Shape {
        let p = Box::into_raw(Box::new(Shape { keys, len, dict, transitions: Vec::new() }));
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
    /// The child of `s` adding `key` (made now if new); `key` becomes fixed.
    ///
    /// # Safety
    /// `s` must point to a live shape made by `Shapes`, and `key` to a live string.
    pub unsafe fn child(&mut self, s: *const Shape, key: *mut Str) -> *const Shape {
        // SAFETY: `s` is a live shape, per this function's contract.
        if let Some(c) = unsafe { Self::existing(s, key) } {
            return c;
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
            let c = self.make(keys, len + 1, false);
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
