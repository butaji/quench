//! The search driver: where a search from a position begins, its first match and the bounds of each.
use super::*;

impl Program {
    /// Whether a match can only start at the subject's start (`Starts::only_at_start`), so a
    /// search tries that one position and scans for nothing.
    /// Whether a search from `start` finds no match because of the anchor alone: an
    /// anchored pattern begins only at the subject's start, and only with one of its
    /// `anchored_first` units (`first`, the subject's unit there, `None` past its end), as
    /// `find` rejects before a run.
    pub(crate) fn anchor_excludes(&self, start: usize, first: Option<u32>) -> bool {
        self.anchored
            && (start != 0
                || self
                    .anchored_first
                    .as_ref()
                    .is_some_and(|units| first.is_none_or(|first| !units.contains(first))))
    }

    /// Whether no match starts at `start` of a subject of `length` units, whose unit there is
    /// `first` (`None` at its end): the pattern's start positions (`starts`) admit neither
    /// that unit nor an edge there, as `next_start` finds for a one-position search. Only an
    /// ASCII unit is decided, as it is one whole code point whichever units the program reads.
    pub(crate) fn start_excludes(&self, start: usize, length: usize, first: Option<u32>) -> bool {
        let Some(starts) = &self.starts else {
            return false;
        };
        if starts.at_start && start == 0 {
            return false;
        }
        match first {
            Some(unit) if unit < ASCII_UNITS => !starts.units.contains(unit),
            Some(_) => false,
            None => !(starts.at_end && start == length),
        }
    }

    pub(crate) fn anchored_at_start(&self) -> bool {
        self.anchored
    }

    /// Whether every ASCII search starts by finding `literal` as the program's prefix
    /// (`next_start`).
    pub(crate) fn searches_prefix(&self, literal: &[u8]) -> bool {
        matches!(&self.prefix, Some(Prefix::Exact(prefix)) if prefix.needle() == literal)
    }

    /// The first match at a position from `first`, trying only `first` when `sticky`, with
    /// its captures collected where `captures` asks for them.
    pub(crate) fn find<T: Text + ?Sized>(
        &self,
        text: &T,
        first: usize,
        sticky: bool,
        captures: bool,
    ) -> Option<Found> {
        self.search(text, first, sticky, |registers, spare| {
            if !captures || self.capture_count == 0 {
                return Vec::new();
            }
            let bounds = registers[..REGISTERS_PER_CAPTURE * self.capture_count]
                .as_chunks::<REGISTERS_PER_CAPTURE>()
                .0
                .iter()
                .map(|bounds| (bounds[0] != UNSET).then(|| bounds[0]..bounds[1]));
            let mut collected = std::mem::take(spare);
            collected.clear();
            collected.extend(bounds);
            collected
        })
    }

    /// `find`'s match bounds alone: its captures are never collected.
    pub(crate) fn find_bounds<T: Text + ?Sized>(
        &self,
        text: &T,
        first: usize,
        sticky: bool,
    ) -> Option<Range<usize>> {
        self.find(text, first, sticky, false)
            .map(|found| found.start..found.end)
    }

    /// Where a run of a search from `first` starts, once the start scan has found it: `None`
    /// where no run can match (`next_start`, and an anchored pattern's first units).
    #[inline(always)]
    pub(super) fn run_start<T: Text + ?Sized>(
        &self,
        text: &T,
        first: usize,
        sticky: bool,
    ) -> Option<(usize, Search)> {
        let search = Search {
            last: if sticky { first } else { text.len() },
        };
        let start = self.next_start(text, first, search.last)?;
        // An anchored search has the one start, which a first unit outside the anchored
        // pattern's first units fails before a run.
        if let Some(units) = &self.anchored_first {
            if start >= text.len() || !units.contains(text.unit(start)) {
                return None;
            }
        }
        Some((start, search))
    }

    /// `find`, with the captures of a match built from its registers by `captures`.
    #[inline(always)]
    fn search<T: Text + ?Sized>(
        &self,
        text: &T,
        first: usize,
        sticky: bool,
        captures: impl FnOnce(&[usize], &mut Vec<Option<Range<usize>>>) -> Vec<Option<Range<usize>>>,
    ) -> Option<Found> {
        if let (Some(length), Some(_)) = (self.literal_length, text.bytes()) {
            let last = if sticky { first } else { text.len() };
            return self.next_start(text, first, last).map(|start| Found {
                start,
                end: start + length,
                captures: Vec::new(),
            });
        }
        if let Some(found) = self
            .class_run_found(text, first, sticky)
            .or_else(|| self.anchored_run_found(text, first))
        {
            return found;
        }
        let (start, search) = self.run_start(text, first, sticky)?;
        self.run_in_workspace(text, start, search, captures)
    }

    /// The pc and position a run from the search start `start` (`next_start`) begins at:
    /// past the prefix the scan of an ASCII subject has matched there (`entry`).
    #[inline(always)]
    pub(super) fn entry<T: Text + ?Sized>(&self, text: &T, start: usize) -> (u32, usize) {
        match (self.entry, text.bytes()) {
            (Some(pc), Some(_)) => (pc, start + pc as usize),
            _ => (0, start),
        }
    }

    /// The first position from `from` through `last` where a match can start.
    /// Whether no match can start at `at` of an ASCII subject's `bytes`, by the start set's
    /// table alone: a sticky search's one start, refused before the search machinery (a
    /// tokenizer tries each token pattern at the same position, and most refuse it).
    #[inline(always)]
    pub(crate) fn refuses_start(&self, bytes: &[u8], at: usize) -> bool {
        match &self.starts {
            Some(starts) if !starts.at_start && !starts.at_end => bytes
                .get(at)
                .is_none_or(|unit| !starts.units.table.contains(*unit)),
            _ => false,
        }
    }

    /// The first position past a start whose run failed that a run may still match from: the
    /// next one, or past the units the run's leading atomic repeat took (`restart_skip`).
    #[inline(always)]
    pub(super) fn next_candidate<T: Text + ?Sized>(&self, text: &T, failed: usize) -> usize {
        match self.restart_skip {
            Some(test) => self.run_end::<false, _>(test, text, failed, text.len()) + 1,
            None => failed + 1,
        }
    }

    /// The next start a search moves on to once the run from `failed` failed: the first start
    /// past `next_candidate` that the start finders find, up to `last`.
    #[inline(always)]
    pub(super) fn next_after_failure<T: Text + ?Sized>(
        &self,
        text: &T,
        failed: usize,
        last: usize,
    ) -> Option<usize> {
        self.next_start(text, self.next_candidate(text, failed), last)
    }
}
