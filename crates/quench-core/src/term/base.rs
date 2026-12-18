//! The mapped base of a store: the terms of a booted image, read in place from a read-only mapping.
//! A node is decoded from its record when it is read, and a list's items are a slice of the
//! mapping, so the base costs no heap memory. Records and index slots are little-endian `u32`s;
//! the item slices are read as `T`s directly, which is why `image` only makes a base on a
//! little-endian host.

use std::fs::File;
use std::os::unix::io::AsRawFd;

use super::{NodeRef, Sym, T, empty_slot};

/// The tags of a record's first word.
pub const TAG_INT: u32 = 0;
pub const TAG_F64: u32 = 1;
pub const TAG_SYM: u32 = 2;
pub const TAG_BYTES: u32 = 3;
pub const TAG_LIST: u32 = 4;
/// The tags, in order: a record tag at or past `TAG_COUNT` is malformed.
pub const TAG_COUNT: u32 = 5;

/// A word of the image, in bytes, and the words of a record: tag, then two payload words.
pub const WORD: usize = 4;
pub const RECORD_WORDS: usize = 3;
const RECORD_BYTES: usize = RECORD_WORDS * WORD;
/// A symbol name's table entry: its offset and length in the blob.
pub const NAME_BYTES: usize = 2 * WORD;
/// The byte offset of a record's second payload word.
const SECOND: usize = WORD + WORD;
/// The payload of a 64-bit number is its low word, then its high word.
const HALF_BITS: u32 = 32;

/// A read-only image of a file, unmapped when dropped. While the process dumps (`quench_alloc`),
/// the image is mapped at the dump's image window, so a restored snapshot finds it at the address
/// it has in the dump.
pub struct Map {
    ptr: *const u8,
    len: usize,
}

impl Map {
    /// The image of `file`, mapped read-only and privately.
    pub fn open(file: &File) -> std::io::Result<Self> {
        let len = usize::try_from(file.metadata()?.len()).map_err(|_| std::io::ErrorKind::InvalidData)?;
        if len == 0 {
            return Err(std::io::ErrorKind::InvalidData.into());
        }
        if let Some(at) = quench_alloc::dump_image(len) {
            return Self::open_at(file, len, at);
        }
        // SAFETY: a new mapping of `len` bytes of an open file; nothing else is mapped over it.
        let ptr = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_PRIVATE, file.as_raw_fd(), 0) };
        if ptr == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self { ptr: ptr.cast(), len })
    }

    /// The image of `file` mapped at `at`, the dump's image window (`quench_alloc::dump_image`).
    fn open_at(file: &File, len: usize, at: usize) -> std::io::Result<Self> {
        // SAFETY: a fixed mapping over the dump's image window, which nothing else maps.
        let ptr = unsafe { libc::mmap(at as *mut libc::c_void, len, libc::PROT_READ, libc::MAP_PRIVATE | libc::MAP_FIXED, file.as_raw_fd(), 0) };
        if ptr == libc::MAP_FAILED {
            return Err(std::io::Error::last_os_error());
        }
        Ok(Self { ptr: ptr.cast(), len })
    }

    /// The bytes of the mapping.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        // SAFETY: `ptr` maps `len` readable bytes for as long as `self` lives.
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

impl Drop for Map {
    fn drop(&mut self) {
        // SAFETY: the mapping made by `open` is unmapped once, here.
        unsafe {
            libc::munmap(self.ptr.cast_mut().cast(), self.len);
        }
    }
}

/// Where the sections of a base lie in its mapping, all as byte offsets. `records` holds `count`
/// records; `items` holds the list items; `blob` holds the byte strings; `index` holds `slots`
/// words (`T + 1`, 0 empty), a power of two.
#[derive(Clone, Copy, Debug)]
pub struct Layout {
    pub count: usize,
    pub nil: T,
    pub records: usize,
    pub items: usize,
    pub blob: usize,
    pub index: usize,
    pub slots: usize,
    /// The number of symbol names, whose table starts at `table`.
    pub names: usize,
    pub table: usize,
}

/// The terms of a mapped image.
pub struct Base {
    map: Map,
    layout: Layout,
}

impl Base {
    /// A base over `map`, whose sections `layout` places. The image is checked before this.
    #[must_use]
    pub fn new(map: Map, layout: Layout) -> Self {
        Self { map, layout }
    }

    /// The number of terms in the base.
    #[must_use]
    pub fn terms(&self) -> usize {
        self.layout.count
    }

    /// The bytes of the mapped image.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        self.map.bytes()
    }

    /// The number of symbol names in the base.
    #[must_use]
    pub fn names(&self) -> usize {
        self.layout.names
    }

    /// The name of symbol `k` of the base, read in place from the mapping.
    #[must_use]
    pub fn name(&self, k: usize) -> &str {
        let bytes = self.map.bytes();
        let at = self.layout.table + k * NAME_BYTES;
        let entry = &bytes[at..at + NAME_BYTES];
        let off = u32::from_le_bytes([entry[0], entry[1], entry[2], entry[3]]) as usize;
        let len = u32::from_le_bytes([entry[4], entry[5], entry[6], entry[7]]) as usize;
        let from = self.layout.blob + off;
        // SAFETY: the blob's names are written from `&str`s by `image::encode`, and the image is
        // read only when its header matches the digest, so each name is UTF-8 within the blob.
        unsafe { std::str::from_utf8_unchecked(&bytes[from..from + len]) }
    }

    #[must_use]
    pub fn nil(&self) -> T {
        self.layout.nil
    }

    /// The `i`th word of the mapping, at byte offset `at`.
    fn word(&self, at: usize) -> u32 {
        debug_assert!(at + WORD <= self.map.len, "a word of the image");
        // SAFETY: `image::load` checked that every record, item and name the layout places lies in
        // the mapping, and the image is read only on a little-endian host (see the module docs).
        u32::from_le(unsafe { self.map.ptr.add(at).cast::<u32>().read_unaligned() })
    }

    fn payload(&self, at: usize) -> u64 {
        u64::from(self.word(at)) | (u64::from(self.word(at + WORD)) << HALF_BITS)
    }

    /// The view of base term `i`.
    #[must_use]
    pub fn node(&self, i: usize) -> NodeRef<'_> {
        let at = self.layout.records + i * RECORD_BYTES;
        let (a, b) = (self.word(at + WORD), self.word(at + SECOND));
        match self.word(at) {
            TAG_INT => NodeRef::Int(self.payload(at + WORD) as i64),
            TAG_F64 => NodeRef::F64(self.payload(at + WORD)),
            TAG_SYM => NodeRef::Sym(Sym(a)),
            TAG_BYTES => {
                let from = self.layout.blob + a as usize;
                NodeRef::Bytes(&self.map.bytes()[from..from + b as usize])
            }
            _ => NodeRef::List(self.items_at(a as usize, b as usize)),
        }
    }

    /// The items at `off` (in words, from the items section) of length `len`.
    fn items_at(&self, off: usize, len: usize) -> &[T] {
        let at = self.layout.items + off * WORD;
        // SAFETY: `items` is 4-aligned in a page-aligned mapping, and the image was checked to hold
        // `off + len` words there, each a little-endian `T` (see the module docs).
        unsafe { std::slice::from_raw_parts(self.map.bytes().as_ptr().add(at).cast::<T>(), len) }
    }

    /// The term of `view` in the base, if the base holds it.
    #[must_use]
    pub fn find(&self, view: NodeRef) -> Option<T> {
        let slots = self.layout.slots;
        let mask = slots - 1;
        let mut slot = super::hash_view(view) as usize & mask;
        loop {
            let s = self.word(self.layout.index + slot * WORD);
            if s == 0 {
                return None;
            }
            if self.node((s - 1) as usize) == view {
                return Some(T(s - 1));
            }
            slot = (slot + 1) & mask;
        }
    }
}

/// The index words a base needs over `views`, built as the base's `find` reads them.
#[must_use]
pub fn index_for<'a>(terms: impl Iterator<Item = (usize, NodeRef<'a>)>, slots: usize) -> Vec<u32> {
    let mut index = vec![0u32; slots];
    for (i, view) in terms {
        let slot = empty_slot(&index, view);
        index[slot] = u32::try_from(i + 1).expect("term store overflow");
    }
    index
}
