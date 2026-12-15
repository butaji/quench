//! A finite grammar for a pure text conversion. Each input range selects
//! a column of four-bit successors. Both the concrete scanner and Emit
//! read the same transitions. No table addresses survive specialization.
use crate::staged::optic::Lens;
use crate::staged::{Concrete, Stage, region::Region, sealed, value_encoding::ValueLayout};

/// The cursor and grammar state precede any consumer payload.
const SCAN_WORDS: usize = 2;
const BYTE_VALUES: usize = 1 << u8::BITS;
const BITS: u64 = 4;
const MASK: u64 = (1 << BITS) - 1;
const REJECT: u64 = MASK;
const TRAILING: u64 = REJECT - 1;

/// State zero skips leading space. TRAILING accepts only trailing space.
/// Unspecified transitions reject. Later columns refine earlier ranges.
#[derive(Debug)]
pub struct Grammar {
    columns: &'static [(u8, u8, u64)],
    accepting: u64,
    lookup: [u8; BYTE_VALUES],
}

impl Grammar {
    pub const END: u64 = TRAILING;

    /// Compile the ordered range overrides once for known bytes. Dynamic
    /// bytes use the same declarations as immediate operands in the row.
    pub const fn new(accepting: u64, columns: &'static [(u8, u8, u64)]) -> Self {
        assert!(columns.len() <= u8::MAX as usize);
        let mut lookup = [u8::MAX; BYTE_VALUES];
        let mut i = 0;
        while i < columns.len() {
            let (low, high, _) = columns[i];
            let mut byte = low as usize;
            while byte <= high as usize {
                lookup[byte] = i as u8;
                byte += 1;
            }
            i += 1;
        }
        Self {
            columns,
            accepting,
            lookup,
        }
    }

    pub const fn column(edges: &[(u64, u64)]) -> u64 {
        let mut word = u64::MAX;
        let mut at = 0;
        while at < edges.len() {
            let (from, to) = edges[at];
            assert!(from < REJECT && to < REJECT);
            let shift = from * BITS;
            word = (word & !(MASK << shift)) | (to << shift);
            at += 1;
        }
        word
    }

    #[inline]
    fn step<S: Stage>(&self, s: &mut S, state: S::Word, byte: S::Word) -> S::Word {
        let mut column = s.constant(u64::MAX);
        for &(low, high, edges) in self.columns {
            let matches = if low == high {
                s.eq_imm(byte, u64::from(low))
            } else {
                let relative = s.add_imm(byte, u64::from(low).wrapping_neg());
                let width = s.constant(u64::from(high - low) + 1);
                s.ult(relative, width)
            };
            let transitions = s.constant(edges);
            column = s.select(matches, transitions, column);
        }
        Self::advance(s, state, column)
    }

    #[inline]
    fn advance<S: Stage>(s: &mut S, state: S::Word, column: S::Word) -> S::Word {
        let shift = s.mul_imm(state, BITS);
        let next = s.shr(column, shift);
        s.and_imm(next, MASK)
    }

    /// The significant bytes of a conversion, or the first source token
    /// when its caller has already found a numeral start.
    pub fn scan<'a>(&self, bytes: &'a [u8], delimiter: Option<&[u8]>) -> Option<&'a [u8]> {
        self.scan_with(bytes, delimiter, |_, _| {})
    }

    /// Observe each significant byte with its destination state. Rejecting
    /// a token also discards any partial payload built by the caller.
    pub fn scan_with<'a>(
        &self,
        bytes: &'a [u8],
        delimiter: Option<&[u8]>,
        mut accepted: impl FnMut(u64, u8),
    ) -> Option<&'a [u8]> {
        let mut stage = Concrete::new();
        let (mut state, mut start, mut end) = (0, 0, 0);
        for (i, &byte) in bytes.iter().enumerate() {
            let index = self.lookup[usize::from(byte)];
            let column = self
                .columns
                .get(usize::from(index))
                .map_or(u64::MAX, |c| c.2);
            let next = Self::advance(&mut stage, state, column);
            if delimiter.is_some_and(|stop| next >= TRAILING || bytes[i..].starts_with(stop)) {
                break;
            }
            if next == REJECT {
                return None;
            }
            state = next;
            if state == 0 {
                start = i + 1;
            } else if state != TRAILING {
                accepted(state, byte);
                end = i + 1;
            }
        }
        (self.accepting & (1 << state) != 0).then(|| &bytes[start..end])
    }

    /// An absent word has no readable header. A present empty string
    /// has a header but no readable payload.
    fn length<S: Stage>(s: &mut S, text: S::Word) -> S::Word {
        let present = s.ugt_imm(text, ValueLayout::UNDEFINED_WORD as u64);
        s.choose(
            present,
            |s| {
                let header = sealed::Place::word(0, sealed::Held::Word).field_lens().get(s, text);
                s.and_imm(header, !ValueLayout::STRING_NON_ASCII)
            },
            |s| s.constant(0),
        )
    }

    fn member<S: Stage>(s: &mut S, states: u64, state: S::Word) -> S::Cond {
        let accepting = s.constant(states);
        let shifted = s.shr(accepting, state);
        let bit = s.and_imm(shifted, 1u64);
        s.ne_imm(bit, 0u64)
    }

    pub fn recognizes<S: Stage>(&self, s: &mut S, text: S::Word) -> S::Cond {
        let length = Self::length(s, text);
        let nonempty = s.ne_imm(length, 0u64);
        let state = s.choose(
            nonempty,
            |s| self.consume::<_, SCAN_WORDS>(s, text, length, |_, _, _, _| {})[1],
            |s| s.constant(REJECT),
        );
        Self::member(s, self.accepting, state)
    }

    /// Carry only the words demanded by the consumer. The two fixed
    /// positions are the cursor and DFA state. Empty input is handled
    /// by the caller before the first load.
    fn consume<S: Stage, const N: usize>(
        &self,
        s: &mut S,
        text: S::Word,
        length: S::Word,
        fold: impl FnMut(&mut S, S::Word, S::Word, &mut [S::Word; N]),
    ) -> [S::Word; N] {
        let bytes = s.add_imm(text, ValueLayout::STRING_LENGTH_BYTES as u64);
        self.consume_bytes(s, bytes, length, fold)
    }

    fn consume_bytes<S: Stage, const N: usize>(
        &self,
        s: &mut S,
        text: S::Word,
        length: S::Word,
        mut fold: impl FnMut(&mut S, S::Word, S::Word, &mut [S::Word; N]),
    ) -> [S::Word; N] {
        let zero = s.constant(0);
        s.loop_words([zero; N], |s, mut words| {
            let address = s.add(text, words[0]);
            let byte = s.load_u8(
                Region::Fields.readonly(),
                address,
                0,
            );
            let next = self.step(s, words[1], byte);
            fold(s, next, byte, &mut words);
            words[0] = s.add_imm(words[0], 1u64);
            words[1] = next;
            let more = s.ult(words[0], length);
            let valid = s.ne_imm(next, REJECT);
            (s.all(more, valid), words)
        })
    }
}

mod integer;
mod floating;
pub use integer::{NumberGrammar, NumberOr};
