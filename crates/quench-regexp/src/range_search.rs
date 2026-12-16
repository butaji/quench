//! Range searches of a subject: a loop over a subject's matches that reads no captures.
use super::{literal_finder, Block, Expr, Lazy, LiteralFinder, Regex, Subject, ASCII_MAX};
use std::ops::Range;

/// A pattern that is its `required_literal` alone, in ASCII: literals in sequence, which
/// match where that byte run occurs and nowhere else, so one search of an ASCII subject's
/// bytes finds a match's range. The finder is built by the first range search.
pub(crate) struct LiteralRun {
    whole: bool,
    finder: Lazy<LiteralRunFinder>,
}

struct LiteralRunFinder;

impl Block for LiteralRunFinder {
    type Source = ();
    type Ready = LiteralFinder;
    type Ctx<'c> = &'c [u32];
    type Error = std::convert::Infallible;

    fn materialize((): &(), required: &[u32]) -> Result<LiteralFinder, Self::Error> {
        Ok(literal_finder(
            &required.iter().map(|unit| *unit as u8).collect::<Vec<_>>(),
        ))
    }
}

impl LiteralRun {
    /// The fact for `program`, whose required literal is `required` (empty for a
    /// case-insensitive pattern, whose literals match more than their own value).
    pub(crate) fn of(program: &Expr, required: &[u32]) -> Self {
        fn literals(expr: &Expr) -> bool {
            match expr {
                Expr::Literal(_) => true,
                Expr::Sequence(parts) => parts.iter().all(literals),
                _ => false,
            }
        }
        let whole = !required.is_empty()
            && required.iter().all(|unit| *unit <= u32::from(ASCII_MAX))
            && literals(program);
        Self {
            whole,
            finder: Lazy::default(),
        }
    }

    /// The finder of the run `required`, for a pattern that is that run.
    pub(crate) fn finder(&self, required: &[u32]) -> Option<&LiteralFinder> {
        self.whole.then(|| {
            let Ok(finder) = self.finder.demand(required);
            finder
        })
    }
}

impl Regex {
    /// The finder of the literal run this pattern is (`LiteralRun`), where it is one.
    pub(crate) fn literal_run_finder(&self) -> Option<&LiteralFinder> {
        let complete = self.complete();
        complete.literal_run.finder(&complete.required_literal)
    }

    /// A searcher of `subject`'s match ranges, as `find_range_in_subject` finds them, with
    /// the backend chosen once for every search of a loop over the subject's matches.
    pub fn range_searcher<'a>(&'a self, subject: &'a Subject) -> RangeSearcher<'a> {
        let backend = match subject.ascii() {
            Some(bytes) => RangeBackend::Ascii {
                bytes,
                literal: self.literal_run_finder(),
            },
            None => RangeBackend::General,
        };
        RangeSearcher {
            regex: self,
            subject,
            backend,
        }
    }
}

/// What `RangeSearcher::literal_matches` found: `count` matches of `length` units each, the
/// last starting at `last`.
pub struct LiteralMatches {
    pub length: usize,
    pub count: usize,
    pub last: Option<usize>,
}

/// `Regex::range_searcher`'s searcher.
pub struct RangeSearcher<'a> {
    regex: &'a Regex,
    subject: &'a Subject,
    backend: RangeBackend<'a>,
}

/// The backend that answers a range search: the steps `find_range_in_subject` takes for every
/// search, decided once.
enum RangeBackend<'a> {
    /// The subject's ASCII bytes, searched by `Regex::find_range_ascii`; `literal` is the
    /// finder of the literal run a pattern is (`LiteralRun`), where it is one.
    Ascii {
        bytes: &'a [u8],
        literal: Option<&'a LiteralFinder>,
    },
    General,
}

impl RangeSearcher<'_> {
    /// The matches of a search from the subject's start, when the pattern is a literal run
    /// (`LiteralRun`): its occurrences in order, none overlapping the one before. A one-byte
    /// run is counted without visiting each occurrence.
    pub fn literal_matches(&self) -> Option<LiteralMatches> {
        let RangeBackend::Ascii {
            bytes,
            literal: Some(finder),
        } = self.backend
        else {
            return None;
        };
        let (count, last) = match *finder.needle() {
            [byte] => (
                memchr::memchr_iter(byte, bytes).count(),
                memchr::memrchr(byte, bytes),
            ),
            _ => finder
                .find_iter(bytes)
                .fold((0, None), |(count, _), start| (count + 1, Some(start))),
        };
        Some(LiteralMatches {
            length: finder.needle().len(),
            count,
            last,
        })
    }

    /// `Regex::find_range_in_subject(subject, start)`.
    pub fn find(&self, start: usize) -> Option<Range<usize>> {
        let regex = self.regex;
        if start > self.subject.len() {
            return None;
        }
        match self.backend {
            RangeBackend::Ascii { bytes, .. } => {
                regex.find_range_ascii(bytes, start, false).flatten()
            }
            RangeBackend::General => regex.find_range_in_subject(self.subject, start, false),
        }
    }
}

#[cfg(test)]
#[path = "range_search_tests.rs"]
mod range_search_tests;
