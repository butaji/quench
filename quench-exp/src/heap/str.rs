//! Strings: immutable byte strings, interned (so equality is identity and a string's hash is
//! computed once), stored inline after a small header.

use std::alloc::{Layout, alloc, dealloc};
use std::ptr::null_mut;

#[repr(C)]
pub struct Str {
    pub marked: bool,
    /// Never collected: a shape key or a name the VM holds (`Names`).
    pub fixed: bool,
    pub hash: u32,
    pub len: u32,
}

impl Str {
    #[inline(always)]
    pub fn bytes<'a>(s: *const Str) -> &'a [u8] {
        // SAFETY: a live string has `len` bytes right after its header (`Interner::make`).
        unsafe { std::slice::from_raw_parts(s.cast::<u8>().add(size_of::<Str>()), (*s).len as usize) }
    }
    fn layout(len: usize) -> Layout {
        Layout::from_size_align(size_of::<Str>() + len, align_of::<Str>()).expect("string size")
    }
    /// Bytes a string of `len` bytes occupies.
    pub fn size(len: usize) -> usize {
        size_of::<Str>() + len
    }
}

/// Multiplier of the word hash (the 64-bit golden ratio).
pub const GOLDEN: u64 = 0x9E37_79B9_7F4A_7C15;
const WORD: usize = 8;
const HALF_BITS: u32 = 32;

pub fn hash_bytes(b: &[u8]) -> u32 {
    let mut h = (b.len() as u64).wrapping_mul(GOLDEN);
    let mut chunks = b.chunks_exact(WORD);
    for c in &mut chunks {
        h = (h ^ u64::from_le_bytes(c.try_into().unwrap())).wrapping_mul(GOLDEN).rotate_left(HALF_BITS - 1);
    }
    let mut tail = [0u8; WORD];
    tail[..chunks.remainder().len()].copy_from_slice(chunks.remainder());
    h = (h ^ u64::from_le_bytes(tail)).wrapping_mul(GOLDEN);
    (h ^ (h >> HALF_BITS)) as u32
}

/// The set of live strings: open addressing over a power-of-two array of pointers, null empty.
/// Rebuilt by the sweep, so it needs no tombstones.
pub struct Interner {
    slots: Vec<*mut Str>,
    count: usize,
}

/// Starting capacity of the interner (a power of two).
const INTERN_MIN: usize = 256;

impl Interner {
    pub fn new() -> Interner {
        Interner { slots: vec![null_mut(); INTERN_MIN], count: 0 }
    }
    /// The interned string of `b`, and whether it was made now.
    pub fn intern(&mut self, b: &[u8]) -> (*mut Str, bool) {
        let h = hash_bytes(b);
        let mask = self.slots.len() - 1;
        let mut i = h as usize & mask;
        loop {
            let s = self.slots[i];
            if s.is_null() {
                break;
            }
            // SAFETY: the interner holds only live strings.
            if unsafe { (*s).hash } == h && Str::bytes(s) == b {
                return (s, false);
            }
            i = (i + 1) & mask;
        }
        let s = Self::make(b, h);
        self.slots[i] = s;
        self.count += 1;
        if self.count * 2 > self.slots.len() {
            self.rehash(self.slots.len() * 2);
        }
        (s, true)
    }
    fn make(b: &[u8], hash: u32) -> *mut Str {
        // SAFETY: the layout has a nonzero size (the header).
        unsafe {
            let p = alloc(Str::layout(b.len())).cast::<Str>();
            assert!(!p.is_null(), "out of memory");
            p.write(Str { marked: false, fixed: false, hash, len: b.len() as u32 });
            std::ptr::copy_nonoverlapping(b.as_ptr(), p.cast::<u8>().add(size_of::<Str>()), b.len());
            p
        }
    }
    fn insert(slots: &mut [*mut Str], s: *mut Str) {
        let mask = slots.len() - 1;
        // SAFETY: `s` is live.
        let mut i = unsafe { (*s).hash } as usize & mask;
        while !slots[i].is_null() {
            i = (i + 1) & mask;
        }
        slots[i] = s;
    }
    fn rehash(&mut self, cap: usize) {
        let old = std::mem::replace(&mut self.slots, vec![null_mut(); cap]);
        for s in old.into_iter().filter(|s| !s.is_null()) {
            Self::insert(&mut self.slots, s);
        }
    }
    /// Frees the unmarked strings that are not fixed and clears the marks; returns the bytes
    /// still live.
    pub fn sweep(&mut self) -> usize {
        let mut live = Vec::with_capacity(self.count);
        for s in std::mem::take(&mut self.slots).into_iter().filter(|s| !s.is_null()) {
            // SAFETY: the interner holds only live strings; a freed one leaves the set.
            unsafe {
                if (*s).marked || (*s).fixed {
                    (*s).marked = false;
                    live.push(s);
                } else {
                    dealloc(s.cast(), Str::layout((*s).len as usize));
                }
            }
        }
        let cap = (live.len() * 4).next_power_of_two().max(INTERN_MIN);
        self.slots = vec![null_mut(); cap];
        self.count = live.len();
        let mut bytes = 0;
        for s in live {
            // SAFETY: live.
            bytes += Str::size(unsafe { (*s).len } as usize);
            Self::insert(&mut self.slots, s);
        }
        bytes
    }
}

impl Drop for Interner {
    fn drop(&mut self) {
        for &s in self.slots.iter().filter(|s| !s.is_null()) {
            // SAFETY: each string is freed once, here.
            unsafe { dealloc(s.cast(), Str::layout((*s).len as usize)) }
        }
    }
}
