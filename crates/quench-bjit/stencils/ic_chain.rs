//! Holes and continuations shared by dynamic and proved cache entries.

use crate::codes::SITE_OBJECT_AT;
use crate::staged::Step;
use crate::words::{Out, S, hole64, hop, word_at};

/// The first hole of an entry's own operands: the two before it are the row's frame operands.
pub(crate) const ENTRY_HOLES: u8 = 2;

/// Four site facts occupy every hole after the destination (`ReadFrame::bind`).
#[inline(always)]
pub(crate) fn packed_site_object(s: &S) -> u64 {
    word_at(s.frame, (hole64::<0>() >> SITE_OBJECT_AT) as usize)
}

/// The outcome of a chained row's staged step over its frame `s`: a value continues through `hit` (the row's delivery),
/// and a chained row's hit skips the site's other entries (TAKEN); a leave continues at the site's next entry where the
/// row is chained (NEXT), else leaves through EXIT0 with nothing written.
#[inline(always)]
pub(crate) fn finish_chained<const CHAINED: bool, T>(
    s: S,
    step: Step<T, ()>,
    hit: impl FnOnce(S, T) -> Out,
) -> Out {
    match step {
        Step::Value(word) => {
            let out = hit(s, word);
            if CHAINED { hop(out) } else { out }
        }
        _ if CHAINED => Out::Next(s),
        _ => Out::Exit(s),
    }
}
