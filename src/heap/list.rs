//! The heap's objects of one kind, for the sweep: fixed-size chunks of pointers, so the list
//! grows without copying and without a doubling's slack (8 bytes an object, as Lua's intrusive
//! `next` link costs).

use super::gc::prefetch;

/// Pointers a chunk holds.
const CHUNK_LEN: usize = 1 << 10;
/// Objects ahead of the sweep's cursor that it prefetches.
const AHEAD: usize = 8;

pub struct ObjList<T> {
    chunks: Vec<Box<[*mut T; CHUNK_LEN]>>,
    len: usize,
}

impl<T> Default for ObjList<T> {
    fn default() -> ObjList<T> {
        ObjList::new()
    }
}

impl<T> ObjList<T> {
    pub fn new() -> ObjList<T> {
        ObjList { chunks: Vec::new(), len: 0 }
    }
    #[inline]
    pub fn push(&mut self, p: *mut T) {
        let (c, i) = (self.len / CHUNK_LEN, self.len % CHUNK_LEN);
        if c == self.chunks.len() {
            self.chunks.push(Box::new([std::ptr::null_mut(); CHUNK_LEN]));
        }
        self.chunks[c][i] = p;
        self.len += 1;
    }
    pub fn iter(&self) -> impl Iterator<Item = *mut T> + '_ {
        self.chunks.iter().flat_map(|c| c.iter().copied()).take(self.len)
    }
    /// Keeps the objects `keep` says to, in order; frees the chunks left empty.
    #[inline]
    pub fn retain(&mut self, mut keep: impl FnMut(*mut T) -> bool) {
        let mut kept = 0;
        for i in 0..self.len {
            // The objects a few ahead are fetched while this one is judged: the sweep reads each
            // one's header, cold after the mark.
            if i + AHEAD < self.len {
                prefetch(self.chunks[(i + AHEAD) / CHUNK_LEN][(i + AHEAD) % CHUNK_LEN].cast());
            }
            let p = self.chunks[i / CHUNK_LEN][i % CHUNK_LEN];
            if keep(p) {
                self.chunks[kept / CHUNK_LEN][kept % CHUNK_LEN] = p;
                kept += 1;
            }
        }
        self.len = kept;
        self.chunks.truncate(kept.div_ceil(CHUNK_LEN));
    }
}
