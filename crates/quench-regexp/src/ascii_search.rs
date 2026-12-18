//! Searches of an ASCII subject's bytes, for a caller that holds them and needs no `Subject`.

use super::{backtrack, LiteralFinder, Match, Regex};
use std::ops::Range;

impl Regex {
    /// `backtracking_find` of an ASCII subject's bytes, for a caller that holds them and needs
    /// no `Subject`: `None` when the pattern did not compile to the backtracking matcher.
    pub fn find_ascii(
        &self,
        bytes: &[u8],
        start: usize,
        sticky: bool,
        captures: bool,
    ) -> Option<Option<Match>> {
        Some(
            self.ascii_found(bytes, start, sticky, captures)
                .map(|found| self.offset_match(found, captures)),
        )
    }

    /// Whether a non-sticky search from any position in any subject matches at that position:
    /// some path through the pattern matches empty unconditionally, so a caller that reads
    /// only where a match starts needs no search.
    #[inline]
    pub fn matches_at_every_start(&self) -> bool {
        self.complete().empty_everywhere
    }

    /// The range `find_ascii` finds, for a caller that observes no captures.
    pub fn find_range_ascii(
        &self,
        bytes: &[u8],
        start: usize,
        sticky: bool,
    ) -> Option<Option<Range<usize>>> {
        Some(
            self.ascii_found(bytes, start, sticky, false)
                .map(|found| found.start..found.end),
        )
    }

    /// The ranges of every match of a scan over an ASCII subject's `bytes`, passed to `found`
    /// in order (each search starts where the one before ended, one unit on from an empty
    /// match), in one run of the matcher's workspace.
    pub fn find_all_ranges_ascii(&self, bytes: &[u8], mut found: impl FnMut(Range<usize>)) {
        let complete = self.complete();
        if let Some(finder) = self.literal_run_finder() {
            // Every match is the run's own bytes, none overlapping the one before.
            let length = finder.needle().len();
            finder
                .find_iter(bytes)
                .for_each(|at| found(at..at + length));
        } else if let Some(begin) = self.ascii_begin(bytes, 0, false) {
            complete
                .bounds
                .as_ref()
                .unwrap_or(&complete.backtracking)
                .find_all_bounds(bytes, begin, found);
        }
    }

    /// The one search of an ASCII subject's `bytes` from `start` that `find_ascii` and
    /// `find_range_ascii` read: a pattern that is one literal run is one search for it
    /// (`LiteralRun`); otherwise the search begins where `ascii_begin` finds it may, and runs
    /// the captureless bounds program where nothing reads captures. `None` where no match
    /// starts.
    fn ascii_found(
        &self,
        bytes: &[u8],
        start: usize,
        sticky: bool,
        captures: bool,
    ) -> Option<backtrack::Found> {
        let complete = self.complete();
        if let Some(finder) = self.literal_run_finder().filter(|_| !sticky) {
            let at = finder.find(bytes.get(start..)?)?;
            return Some(backtrack::Found {
                start: start + at,
                end: start + at + finder.needle().len(),
                captures: Vec::new(),
            });
        }
        let begin = self.ascii_begin(bytes, start, sticky)?;
        let backtracking = &complete.backtracking;
        if sticky && backtracking.refuses_start(bytes, start) {
            return None;
        }
        let program = if captures {
            backtracking
        } else {
            complete.bounds.as_ref().unwrap_or(backtracking)
        };
        program.find(bytes, begin, sticky, captures)
    }

    /// Where the backtracking program begins a search of an ASCII subject's `bytes` from
    /// `start`: `None` where the search finds nothing (the rest is shorter than any match, or
    /// lacks the literal every match consumes; a sticky search tries the one start instead,
    /// and a program that begins with the literal scans for it itself,
    /// `Program::searches_prefix`), else `Some(begin)`. The first hit of that literal is found
    /// once, and no match starts before the hit less the literal's reach
    /// (`CompleteMatcher::literal_reach`), so a search from `begin` finds the leftmost match a
    /// search from `start` does.
    fn ascii_begin(&self, bytes: &[u8], start: usize, sticky: bool) -> Option<usize> {
        // `required_bytes` holds no literal the program's own prefix search finds
        // (`CompleteMatcher::lower`), so a held one is the only scan of the subject for it.
        self.begin_at(bytes, start, sticky, self.complete().required_bytes.as_ref())
    }

    /// Where the backtracking program begins a search of a Latin-1 subject's `bytes` from
    /// `start`, by the rule of `ascii_begin`, with the literal's Latin-1 finder. A literal
    /// unit past Latin-1 occurs in no such subject, so the search finds nothing.
    pub(super) fn latin1_begin(&self, bytes: &[u8], start: usize, sticky: bool) -> Option<usize> {
        let complete = self.complete();
        let literal = complete.required_latin1();
        if literal.is_none() && !complete.required_literal.is_empty() {
            return None;
        }
        self.begin_at(bytes, start, sticky, literal)
    }

    /// The begin of a search of `bytes` from `start` for the literal `literal` (`None` where
    /// there is none to scan for), as `ascii_begin` and `latin1_begin` define it.
    fn begin_at(
        &self,
        bytes: &[u8],
        start: usize,
        sticky: bool,
        literal: Option<&LiteralFinder>,
    ) -> Option<usize> {
        let complete = self.complete();
        if start > bytes.len() || bytes.len() - start < complete.min_length {
            return None;
        }
        let Some(literal) = literal.filter(|_| !sticky) else {
            return Some(start);
        };
        let hit = literal.find(&bytes[start..])?;
        Some(start + hit.saturating_sub(complete.literal_reach.unwrap_or(hit)))
    }
}
