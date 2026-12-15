//! The `Regex` operations: matching, searching and the captures of a subject.
use super::*;

impl Regex {
    pub fn capture_count(&self) -> usize {
        self.capture_names.len()
    }

    pub fn with_flags(source: &str, flags: RegExpFlags) -> Result<Self, RegExpError> {
        let allocator = oxc::allocator::Allocator::default();
        let flags_text = flags.to_source_string();
        let control_source = normalize_control_letter_escapes(source);
        let backslash_quantifier_source = normalize_escaped_backslash_quantifiers(&control_source);
        let normalized_source = normalize_new_unicode_scripts(&backslash_quantifier_source);
        let parsed = LiteralParser::new(
            &allocator,
            &normalized_source,
            Some(&flags_text),
            Options::default(),
        )
        .parse()
        .map_err(|error| error.to_string())?;
        stack::validate(&parsed)?;
        if contains_invalid_string_property(&parsed.body, flags) {
            return Err(RegExpError::Syntax("invalid regular expression property of strings".into()));
        }
        let names = capture_names(&parsed.body);
        let has_named_groups = names.iter().any(|name| !name.is_empty());
        // The `regex` crate's automata were a second backend here; since the compiled
        // backtracking matcher (`backtrack::Program`) they cost more than they saved (V8-v7
        // RegExp, static x86_64, 2026-10-18: max RSS 9544 -> 8660 KiB and Score 869 -> 971
        // without them; up to 5 MiB more on the npm top 300), so they were removed.
        let complete = lowered_cell(&parsed, &normalized_source, &names, flags);
        Ok(Self {
            complete,
            source: normalized_source.as_ref().into(),
            flags,
            unicode: flags.unicode_mode(),
            capture_names: names,
            has_named_groups,
        })
    }

    /// The native plans of the pattern's programs for an ahead image, by their key
    /// (`backtrack::native::AheadKey`): the search program's, and the capture-free bounds program's
    /// where it has one; a program whose code would name a live address has none (`Program::ahead_plan`).
    pub fn ahead_plans(&self) -> Vec<(backtrack::native::AheadKey, backtrack::native::NativePlan)> {
        let complete = self.complete();
        let key = |bounds| (self.source.clone(), self.flags.0, bounds);
        std::iter::once((false, &complete.backtracking))
            .chain(complete.bounds.as_ref().map(|bounds| (true, bounds)))
            .filter_map(|(bounds, program)| program.ahead_plan().map(|plan| (key(bounds), plan)))
            .collect()
    }

    /// The repository matcher, lowered from the kept source on first use.
    /// Whether a search from `start` of a subject of `length` code units whose unit at
    /// `start` is `first()` (`None` past its end) finds no match, decided before the subject
    /// is prepared: too few units remain for the shortest match, or the pattern's start
    /// anchor rules the position out (`backtrack::Program::anchor_excludes`), or a `sticky`
    /// search's one position admits no match start (`backtrack::Program::start_excludes`).
    /// Code units are pattern units only outside Unicode mode, so the anchor applies only
    /// there. The
    /// complete matcher's facts are lowered once per pattern on first use, even for a
    /// pattern the automata backend matches.
    pub fn excludes_search(
        &self,
        length: usize,
        start: usize,
        sticky: bool,
        first: impl FnOnce() -> Option<u16>,
    ) -> bool {
        let complete = self.complete();
        if length.saturating_sub(start) < complete.min_length {
            return true;
        }
        let program = &complete.backtracking;
        let first = first().map(u32::from);
        (!self.unicode && program.anchor_excludes(start, first))
            || (sticky && program.start_excludes(start, length, first))
    }

    /// Whether every search of a subject, ASCII (`ascii`) or not, reads its text as it is,
    /// never decoding it into the units a subject keeps once decoded (`Subject::decoded`):
    /// the backtracking program runs over ASCII bytes, and outside Unicode mode over code
    /// units too. A caller can then prepare such a subject for one search alone.
    pub fn searches_undecoded(&self, ascii: bool) -> bool {
        ascii || !self.unicode
    }

    #[inline]
    pub(super) fn complete(&self) -> &CompleteMatcher {
        self.complete.get_or_init(|| {
            self.with_parsed_source(|parsed| {
                CompleteMatcher::lower(parsed, &self.source, &self.capture_names, self.flags)
            })
        })
    }

    pub(super) fn with_parsed_source<R>(&self, lower: impl FnOnce(&ast::Pattern<'_>) -> R) -> R {
        let allocator = oxc::allocator::Allocator::default();
        let flags_text = self.flags.to_source_string();
        let parsed = LiteralParser::new(
            &allocator,
            &self.source,
            Some(&flags_text),
            Options::default(),
        )
        .parse()
        .expect("a constructed pattern parses again");
        lower(&parsed)
    }

    #[inline]
    pub(super) fn names_for_match(&self) -> Vec<String> {
        if self.has_named_groups {
            self.capture_names.clone()
        } else {
            Vec::new()
        }
    }

    pub fn find_from(&self, text: &str, start: usize) -> Matches {
        if start > text.len() {
            return Matches { item: None };
        }
        let units = units_from_str(text, self.unicode);
        Matches {
            item: self.find_units(&units, first_unit_at(&units, start), false),
        }
    }

    /// Matches against a subject whose ASCII bytes were prepared once, so repeated matches
    /// over the same text do not rescan and recopy it.
    pub fn find_in_subject(&self, subject: &Subject, start: usize) -> Matches {
        Matches {
            item: self.subject_find(subject, start, false, true),
        }
    }

    /// The match that starts exactly at `start`, as a sticky (`y`) search requires, or in
    /// Unicode mode at the lead of the surrogate pair `start` lies inside
    /// (`first_unit_at`). Only that position is tried, so a failing sticky match costs no
    /// scan of the rest of the text.
    pub fn find_sticky_in_subject(&self, subject: &Subject, start: usize) -> Matches {
        Matches {
            item: self.subject_find(subject, start, true, true),
        }
    }

    /// The range of the next match in `subject` (only at `start` when `sticky`), for callers
    /// that observe no captures: the VM collects none.
    pub fn find_range_in_subject(
        &self,
        subject: &Subject,
        start: usize,
        sticky: bool,
    ) -> Option<Range<usize>> {
        self.subject_find(subject, start, sticky, false)
            .map(|matched| matched.range)
    }

    /// The match the VM finds in `subject` from `start` (only at `start` when `sticky`),
    /// with its captures where `captures` asks for them.
    pub(super) fn subject_find(
        &self,
        subject: &Subject,
        start: usize,
        sticky: bool,
        captures: bool,
    ) -> Option<Match> {
        if start > subject.len() {
            return None;
        }
        if let Some(bytes) = subject.ascii() {
            return self.find_ascii(bytes, start, sticky, captures).flatten();
        }
        let complete = self.complete();
        if subject.len().saturating_sub(start) < complete.min_length {
            return None;
        }
        if let (false, Some(units)) = (self.unicode, subject.wide()) {
            // Outside unicode mode a code unit is a pattern unit: no decoding, and
            // positions are offsets.
            if complete.prefilter_rejects(sticky, |complete| {
                complete.required_wide().is_some_and(|literal| {
                    contains_code_unit_bytes(&units[start..], literal.as_ref())
                })
            }) {
                return None;
            }
            return complete
                .backtracking
                .find(units, start, sticky, captures)
                .map(|found| self.offset_match(found, captures));
        }
        let units = subject.decoded(self.unicode);
        self.find_units(units, first_unit_at(units, start), sticky)
    }

    /// The match `found` over a subject whose positions are its offsets, with its group
    /// names where its `captures` were collected.
    pub(super) fn offset_match(&self, found: backtrack::Found, captures: bool) -> Match {
        let named = if captures {
            self.names_for_match()
        } else {
            Vec::new()
        };
        Match {
            range: found.start..found.end,
            captures: found.captures,
            named,
        }
    }

    pub fn find_from_utf16(&self, input: &[u16], start: usize) -> Matches {
        if start > input.len() {
            return Matches { item: None };
        }
        let units = units_from_utf16(input, self.unicode);
        Matches {
            item: self.find_units(&units, first_unit_at(&units, start), false),
        }
    }

    /// The match `golden_check` compares with the recorded answers.
    #[cfg(test)]
    pub(super) fn golden_find(&self, input: &[Unit], first: usize) -> Option<Match> {
        self.find_units(input, first, false)
    }

    /// The VM's match over decoded units from unit `first` (only there when `sticky`), its
    /// positions and captures in UTF-16 offsets.
    pub(super) fn find_units(&self, input: &[Unit], first: usize, sticky: bool) -> Option<Match> {
        let complete = self.complete();
        if complete.prefilter_rejects(sticky, |complete| {
            contains_literal(&input[first.min(input.len())..], &complete.required_literal)
        }) {
            return None;
        }
        let found = complete.backtracking.find(input, first, sticky, true)?;
        Some(self.unit_match(input, found.start, found.end, found.captures))
    }

    /// The match from unit `position` to unit `end` of `input`, with captures in units, in
    /// UTF-16 offsets.
    pub(super) fn unit_match(
        &self,
        input: &[Unit],
        position: usize,
        end: usize,
        captures: Vec<Option<Range<usize>>>,
    ) -> Match {
        let start = unit_match_start(input, position);
        let end = unit_match_end(input, end, start);
        let captures = captures
            .into_iter()
            .map(|capture| capture.map(|range| capture_offsets(input, range, end)))
            .collect();
        Match {
            range: start..end,
            captures,
            named: self.names_for_match(),
        }
    }
}

/// The byte offset where the unit at `position` starts; 0 past an empty input's end, else the
/// last unit's end.
fn unit_match_start(input: &[Unit], position: usize) -> usize {
    match input.get(position) {
        Some(unit) => unit.offset_start,
        None => input.last().map_or(0, |unit| unit.offset_end),
    }
}

/// The byte offset where a match ending before the unit at `end` ends: the end of the unit before
/// it, `start` where there is none.
fn unit_match_end(input: &[Unit], end: usize, start: usize) -> usize {
    match input.get(end) {
        Some(_) if end > 0 => input[end - 1].offset_end,
        Some(unit) => unit.offset_start,
        None => input.last().map_or(start, |unit| unit.offset_end),
    }
}

/// A capture's byte range from its unit range, where a unit past the input's end takes the
/// `match_end` of the whole match.
fn capture_offsets(input: &[Unit], range: Range<usize>, match_end: usize) -> Range<usize> {
    let start = match input.get(range.start) {
        Some(unit) => unit.offset_start,
        None => input.last().map_or(match_end, |unit| unit.offset_end),
    };
    let end = match range.end {
        0 => start,
        last => match input.get(last - 1) {
            Some(unit) => unit.offset_end,
            None => input.last().map_or(start, |unit| unit.offset_end),
        },
    };
    start..end
}

/// The names of the capture groups of `body`, in order: an empty name for each unnamed group.
fn capture_names(body: &ast::Disjunction<'_>) -> Vec<String> {
    let mut names = Vec::new();
    collect_names(body, &mut names);
    names
}

/// The compiled matcher of `parsed`, held in a cell that is set once, here.
fn lowered_cell(
    parsed: &ast::Pattern<'_>,
    source: &std::borrow::Cow<'_, str>,
    names: &Vec<String>,
    flags: RegExpFlags,
) -> OnceCell<CompleteMatcher> {
    let complete = OnceCell::new();
    let _ = complete.set(CompleteMatcher::lower(parsed, source, names, flags));
    complete
}
