//! Region arena: a bump allocator over chunks of `CHUNK_WORDS` words. A `Mark` records the
//! cursor; `reset` frees everything allocated after it at once and keeps the chunks for reuse.

pub const CHUNK_WORDS: usize = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot {
    pub chunk: u32,
    pub offset: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Mark {
    chunk: usize,
    offset: usize,
    in_use: usize,
}

#[derive(Debug)]
pub struct Arena {
    capacities: Vec<usize>,
    chunk: usize,
    offset: usize,
    in_use: usize,
}

impl Default for Arena {
    fn default() -> Self {
        Self::new()
    }
}

impl Arena {
    pub fn new() -> Self {
        Arena {
            capacities: vec![CHUNK_WORDS],
            chunk: 0,
            offset: 0,
            in_use: 0,
        }
    }

    pub fn alloc(&mut self, words: usize) -> Slot {
        if self.offset + words > self.capacities[self.chunk] {
            self.advance(words);
        }
        let slot = Slot {
            chunk: self.chunk as u32,
            offset: self.offset as u32,
        };
        self.offset += words;
        self.in_use += words;
        slot
    }

    pub fn mark(&self) -> Mark {
        Mark {
            chunk: self.chunk,
            offset: self.offset,
            in_use: self.in_use,
        }
    }

    pub fn reset(&mut self, mark: Mark) {
        self.chunk = mark.chunk;
        self.offset = mark.offset;
        self.in_use = mark.in_use;
    }

    pub fn words_in_use(&self) -> usize {
        self.in_use
    }

    /// Moves to the next chunk, creating it or growing a reused one to fit `words`.
    fn advance(&mut self, words: usize) {
        self.chunk += 1;
        self.offset = 0;
        if self.chunk == self.capacities.len() {
            self.capacities.push(CHUNK_WORDS);
        }
        self.capacities[self.chunk] = self.capacities[self.chunk].max(words);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn allocations_bump_within_a_chunk() {
        let mut arena = Arena::new();
        let a = arena.alloc(3);
        let b = arena.alloc(5);
        assert_eq!(a, Slot { chunk: 0, offset: 0 });
        assert_eq!(b, Slot { chunk: 0, offset: 3 });
        assert_eq!(arena.words_in_use(), 8);
    }

    #[test]
    fn a_full_chunk_moves_to_the_next() {
        let mut arena = Arena::new();
        arena.alloc(CHUNK_WORDS - 1);
        let next = arena.alloc(2);
        assert_eq!(next, Slot { chunk: 1, offset: 0 });
    }

    #[test]
    fn allocation_larger_than_a_chunk_gets_its_own_chunk() {
        let mut arena = Arena::new();
        let big = CHUNK_WORDS * 3;
        let slot = arena.alloc(big);
        assert_eq!(slot, Slot { chunk: 1, offset: 0 });
        let after = arena.alloc(1);
        assert_eq!(after, Slot { chunk: 2, offset: 0 });
        assert_eq!(arena.words_in_use(), big + 1);
    }

    #[test]
    fn reset_frees_everything_after_the_mark() {
        let mut arena = Arena::new();
        arena.alloc(10);
        let mark = arena.mark();
        arena.alloc(20);
        arena.alloc(CHUNK_WORDS);
        arena.reset(mark);
        assert_eq!(arena.words_in_use(), 10);
        assert_eq!(arena.alloc(1), Slot { chunk: 0, offset: 10 });
    }

    #[test]
    fn reset_keeps_chunks_for_reuse() {
        let mut arena = Arena::new();
        let mark = arena.mark();
        let first = arena.alloc(CHUNK_WORDS);
        let second = arena.alloc(CHUNK_WORDS);
        arena.reset(mark);
        assert_eq!(arena.alloc(CHUNK_WORDS), first);
        assert_eq!(arena.alloc(CHUNK_WORDS), second);
    }

    #[test]
    fn reset_to_the_start_returns_to_zero_words() {
        let mut arena = Arena::default();
        let mark = arena.mark();
        arena.alloc(7);
        arena.reset(mark);
        assert_eq!(arena.words_in_use(), 0);
    }

    #[test]
    fn oversized_reused_chunk_serves_a_larger_request() {
        let mut arena = Arena::new();
        let mark = arena.mark();
        arena.alloc(CHUNK_WORDS);
        arena.alloc(2 * CHUNK_WORDS);
        arena.reset(mark);
        arena.alloc(CHUNK_WORDS);
        let slot = arena.alloc(2 * CHUNK_WORDS);
        assert_eq!(slot, Slot { chunk: 1, offset: 0 });
    }
}
