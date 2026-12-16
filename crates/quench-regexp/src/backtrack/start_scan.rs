//! The start scan: the first position a match can begin at, found by the prefix, the inner literal, the lookahead or the start set.
use super::*;

impl Program {
    /// `next_start` of a program whose matches begin with a run of `run`'s units and then
    /// `literal` (`inner_literal`): the start of the run, from `from` on, before the first
    /// occurrence of the byte that has one.
    #[inline(always)]
    fn inner_literal_start(
        &self,
        bytes: &[u8],
        (run, literal): (UnitTest, u8),
        from: usize,
        last: usize,
    ) -> Option<usize> {
        let mut at = from;
        loop {
            let found = at + find_byte(literal, bytes.get(at..)?)?;
            let start = self.run_end::<true, _>(run, bytes, found, from);
            if start < found {
                return (start <= last).then_some(start);
            }
            at = found + 1;
        }
    }

    #[inline(always)]
    pub(super) fn next_start<T: Text + ?Sized>(
        &self,
        text: &T,
        from: usize,
        last: usize,
    ) -> Option<usize> {
        if from > last {
            return None;
        }
        // An anchored pattern starts at the subject's start or nowhere, whatever its prefix.
        if self.anchored {
            return (from == 0).then_some(0);
        }
        if let (Some(prefix), Some(bytes)) = (&self.prefix, text.bytes()) {
            return prefix.find(bytes, from, last);
        }
        if let (Some((run, literal)), Some(bytes)) = (self.inner_literal, text.bytes()) {
            return self.inner_literal_start(bytes, (run, literal), from, last);
        }
        if let (Some(lookahead), Some(bytes)) = (&self.lookahead, text.bytes()) {
            return self.lookahead_start(lookahead, bytes, from, last);
        }
        match &self.starts {
            None => Some(from),
            Some(starts) if let Some(bytes) = text.bytes() => {
                self.next_scanned_start(bytes, from, last)
            }
            Some(starts) => (from..=last).find(|position| starts.admits(text, *position)),
        }
    }

    /// `next_start` past the lookahead: each start the scan finds must also hold the units the
    /// match's next units can be. Once the scan keeps failing, the subject is dense in first
    /// units, so one bit-parallel pass over the rest tests every position at once.
    fn lookahead_start(
        &self,
        lookahead: &Lookahead,
        bytes: &[u8],
        mut from: usize,
        last: usize,
    ) -> Option<usize> {
        for _ in 0..LOOKAHEAD_SCAN_MISSES {
            let start = self.next_scanned_start(bytes, from, last)?;
            if lookahead.admits(bytes, start) {
                return Some(start);
            }
            from = start + 1;
            if from > last {
                return None;
            }
        }
        lookahead.find(bytes, from, last)
    }

    /// `next_start` in an ASCII subject's `bytes`, from the scan for `starts`' units.
    #[inline(always)]
    fn next_scanned_start(&self, bytes: &[u8], from: usize, last: usize) -> Option<usize> {
        match &self.starts {
            None => Some(from),
            Some(starts) => {
                // A start right here, as in a run of matches, needs no scan; a start at the
                // subject's start is found here or first in the scan.
                if bytes
                    .get(from)
                    .is_some_and(|unit| starts.units.table.contains(*unit))
                {
                    return Some(from);
                }
                // A one-position search, as a sticky one, has no further unit to scan for.
                if from == last {
                    let edge =
                        (starts.at_start && from == 0) || (starts.at_end && from == bytes.len());
                    return edge.then_some(from);
                }
                Self::scan_start_bytes(starts, self.scan, bytes, from, last)
            }
        }
    }

    /// `next_start` by a `memchr` scan of an ASCII subject for one to `START_SCAN_BYTES`
    /// start units, out of line so `run`, whose restarts call it, keeps its registers.
    #[inline(never)]
    fn scan_start_bytes(
        starts: &MatchStarts,
        scan: AsciiScan,
        bytes: &[u8],
        from: usize,
        last: usize,
    ) -> Option<usize> {
        // The positions admitted in order: the subject's start, a start byte, its end.
        if starts.at_start && from == 0 {
            return Some(0);
        }
        let found = bytes
            .get(from..)
            .and_then(|rest| scan.find(rest, |unit| starts.units.table.contains(unit)))
            .map(|offset| from + offset)
            .or_else(|| starts.at_end.then_some(bytes.len()))?;
        (found <= last).then_some(found)
    }
}
