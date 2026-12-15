//! Required literals: the units every match consumes, and their search over code units.
use super::*;

/// The literal `required_literal` finds, and the most code points a match consumes before it.
#[derive(Default)]
pub(super) struct RequiredLiteral {
    pub(super) units: Box<[u32]>,
    pub(super) reach: Option<usize>,
}

/// The walk of a pattern's top-level literal runs: the run being read, the best run so far,
/// and the code points consumed so far (`consumed`, `None` once unbounded), with the count
/// at each run's first unit (`run_reach`, `best_reach`).
#[derive(Default)]
pub(super) struct LiteralWalk {
    pub(super) run: Vec<u32>,
    pub(super) run_reach: Option<usize>,
    pub(super) best: Vec<u32>,
    pub(super) best_reach: Option<usize>,
    pub(super) consumed: Option<usize>,
}

impl LiteralWalk {
    /// Reads `expr`: a literal extends the run, and any other part ends it and consumes what
    /// it may match. Sequences and captures are read through, as a match always enters them.
    pub(super) fn visit(&mut self, expr: &Expr) {
        match expr {
            Expr::Sequence(parts) => parts.iter().for_each(|part| self.visit(part)),
            Expr::Capture { body, .. } => self.visit(body),
            Expr::Literal(value) => {
                if self.run.is_empty() {
                    self.run_reach = self.consumed;
                }
                self.run.push(*value);
                self.consume(max_length(expr));
            }
            _ => {
                self.end_run();
                self.consume(max_length(expr));
            }
        }
    }

    /// Counts `width` more code points, `None` as unbounded.
    pub(super) fn consume(&mut self, width: Option<usize>) {
        self.consumed = self
            .consumed
            .zip(width)
            .and_then(|(total, width)| total.checked_add(width));
    }

    /// Ends the run being read, keeping it as the best run where it is longer than the best.
    pub(super) fn end_run(&mut self) {
        if self.run.len() > self.best.len() {
            std::mem::swap(&mut self.run, &mut self.best);
            self.best_reach = self.run_reach;
        }
        self.run.clear();
    }
}

/// The longest run of literal units every match consumes contiguously, with the reach of the
/// literal. Empty for case-insensitive patterns, whose literals match more than their own value.
pub(super) fn required_literal(program: &Expr, flags: RegExpFlags) -> RequiredLiteral {
    if flags.contains(RegExpFlags::IGNORE_CASE) {
        return RequiredLiteral::default();
    }
    let mut walk = LiteralWalk {
        consumed: Some(0),
        ..LiteralWalk::default()
    };
    walk.visit(program);
    walk.end_run();
    RequiredLiteral {
        units: walk.best.into(),
        reach: walk.best_reach,
    }
}

/// The native-endian bytes of `literal`'s code units, which a search of a UTF-16 text's bytes
/// looks for; `None` when it is empty or a unit lies past UTF-16.
pub(super) fn code_unit_bytes(literal: &[u32]) -> Option<Vec<u8>> {
    if literal.is_empty() {
        return None;
    }
    literal
        .iter()
        .map(|unit| u16::try_from(*unit).ok().map(u16::to_ne_bytes))
        .collect::<Option<Vec<_>>>()
        .map(|units| units.concat())
}

/// Whether the code units `needle` searches for (`code_unit_bytes`) occur in `input`: at an
/// occurrence in its bytes that starts on a unit boundary.
pub(super) fn contains_code_unit_bytes(input: &[u16], needle: &memchr::memmem::Finder<'_>) -> bool {
    // SAFETY: the bytes of initialized `u16` values, which any `u8` view may read.
    let haystack = unsafe {
        std::slice::from_raw_parts(input.as_ptr().cast::<u8>(), std::mem::size_of_val(input))
    };
    let unit = std::mem::size_of::<u16>();
    needle.find_iter(haystack).any(|offset| offset % unit == 0)
}

/// Whether `literal` occurs in `input`.
pub(super) fn contains_literal(input: &[Unit], literal: &[u32]) -> bool {
    input.windows(literal.len()).any(|window| {
        window
            .iter()
            .zip(literal)
            .all(|(unit, value)| unit.value == *value)
    })
}

/// The index of the decoded unit holding offset `start` (`units.len()` at the end): a
/// Unicode-mode start inside a surrogate pair is the pair's lead, as RegExpBuiltinExec
/// reads `lastIndex` as the character holding that element.
pub(super) fn first_unit_at(units: &[Unit], start: usize) -> usize {
    units.partition_point(|unit| unit.offset_end <= start)
}
