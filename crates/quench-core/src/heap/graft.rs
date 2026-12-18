//! The library as words: a heap built from its term once, its blocks written into the image, and
//! grafted into a run's heap. A graft copies each block and relocates its references (tuples by
//! the arena's new base, symbols and byte strings and big integers through the tables), so a run
//! makes no tuple of the library by hand. `None` from `graft` means the words are not an image of
//! this build, and the caller converts the term instead.
//!
//! Layout, little-endian `u32` words: the strings (a count, then each length and its bytes packed),
//! the big integers (a count, then each as a low and high word), the blocks (a count of 64-bit
//! words, then each as a low and a high word), and the root (low and high word).

use super::Heap;
use crate::repr::word::{Boxed, Shape};
use crate::term::{Store, T};

const WORD_BYTES: usize = std::mem::size_of::<u32>();
const WIDE_BITS: u32 = 32;

impl Heap {
    /// The image words of the term `t`: a heap of its own is built from it, then written.
    #[must_use]
    pub fn image_of(store: &Store, t: T) -> Box<[u32]> {
        let mut heap = Heap::new();
        let root = heap.from_term(store, t);
        heap.image_words(root).into()
    }

    fn image_words(&self, root: Boxed) -> Vec<u32> {
        let mut out = vec![word_of(self.strings.len())];
        for s in &self.strings {
            out.push(word_of(s.len()));
            out.extend(s.chunks(WORD_BYTES).map(|c| u32::from_le_bytes(std::array::from_fn(|i| c.get(i).copied().unwrap_or(0)))));
        }
        out.push(word_of(self.bigs.len()));
        self.bigs.iter().for_each(|&v| wide(&mut out, v as u64));
        let blocks = self.arena.words();
        out.push(word_of(blocks.len()));
        blocks.iter().for_each(|w| wide(&mut out, w.to_bits()));
        wide(&mut out, root.to_bits());
        out
    }

    /// The word of the library image `bytes` (`image_of`, written as little-endian words) in this heap: its strings and big
    /// integers are interned here, and its blocks are grafted at the arena's end.
    pub fn graft(&mut self, bytes: &[u8]) -> Option<Boxed> {
        let mut r = Reader { bytes, at: 0 };
        let strings = r.strings()?;
        let strs: Vec<u32> = strings.iter().map(|s| self.intern_str(s)).collect();
        let bigs: Vec<Boxed> = (0..r.count()?).map(|_| r.wide().map(|v| self.big(v as i64))).collect::<Option<_>>()?;
        let blocks: Vec<Boxed> = (0..r.count()?).map(|_| r.wide().map(Boxed::from_bits)).collect::<Option<_>>()?;
        let root = Boxed::from_bits(r.wide()?);
        if r.at != bytes.len() {
            return None;
        }
        let base = u32::try_from(self.arena.words().len()).ok()?;
        let map = |w: Boxed| relocate(w, base, &strs, &bigs);
        self.arena.graft(&blocks, base, map)?;
        map(root)
    }
}

/// A reference of an image block, in this heap: `None` for a word the image cannot hold (a cell,
/// a closure or another object), which no library term makes.
fn relocate(w: Boxed, base: u32, strs: &[u32], bigs: &[Boxed]) -> Option<Boxed> {
    Some(match w.shape() {
        Shape::Tuple(i) => Boxed::tuple(i.checked_add(base)?),
        Shape::Sym(i) => Boxed::sym(*strs.get(i as usize)?),
        Shape::Str(i) => Boxed::string(*strs.get(i as usize)?),
        Shape::Big(k) => *bigs.get(k as usize)?,
        Shape::Int(_) | Shape::Double(_) | Shape::Bool(_) | Shape::Nil => w,
        Shape::Cell(_) | Shape::Func(_) | Shape::Other => return None,
    })
}

fn word_of(n: usize) -> u32 {
    u32::try_from(n).expect("image count")
}

fn wide(out: &mut Vec<u32>, v: u64) {
    out.push(word_of(usize::try_from(v & u64::from(u32::MAX)).expect("low half")));
    out.push(word_of(usize::try_from(v >> WIDE_BITS).expect("high half")));
}

/// A cursor over the image's bytes, read a word at a time; every read is checked.
struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        let body = self.bytes.get(self.at..self.at + n)?;
        self.at += n;
        Some(body)
    }

    fn next(&mut self) -> Option<u32> {
        let w: [u8; WORD_BYTES] = self.take(WORD_BYTES)?.try_into().ok()?;
        Some(u32::from_le_bytes(w))
    }

    fn count(&mut self) -> Option<usize> {
        usize::try_from(self.next()?).ok()
    }

    fn wide(&mut self) -> Option<u64> {
        let lo = u64::from(self.next()?);
        Some(u64::from(self.next()?) << WIDE_BITS | lo)
    }

    fn strings(&mut self) -> Option<Vec<Vec<u8>>> {
        let n = self.count()?;
        let mut out = Vec::with_capacity(n.min(self.bytes.len() / WORD_BYTES));
        for _ in 0..n {
            let len = self.count()?;
            let body = self.take(len.div_ceil(WORD_BYTES) * WORD_BYTES)?;
            out.push(body[..len].to_vec());
        }
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::read;
    use crate::term::Store;

    fn bytes_of(words: &[u32]) -> Vec<u8> {
        words.iter().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn a_grafted_term_reads_back_as_the_term() {
        let mut store = Store::new();
        let text = "(lib (1 9223372036854775807 2.5 \"bytes\" sym (nested (deep sym))) () \"bytes\")";
        let t = read::read(&mut store, text).expect("the term reads");
        let bytes = bytes_of(&Heap::image_of(&store, t));
        let mut heap = Heap::new();
        let word = heap.graft(&bytes).expect("the image grafts");
        let back = heap.to_term(word, &mut store);
        assert_eq!(read::print(&store, back), read::print(&store, t));
    }

    #[test]
    fn a_truncated_image_does_not_graft() {
        let mut store = Store::new();
        let t = read::read(&mut store, "(a (b c))").expect("the term reads");
        let bytes = bytes_of(&Heap::image_of(&store, t));
        let mut heap = Heap::new();
        assert!(heap.graft(&bytes[..bytes.len() - WORD_BYTES]).is_none());
        assert_eq!(heap.arena.words().len(), 0, "a refused graft leaves the arena as it was");
    }
}
