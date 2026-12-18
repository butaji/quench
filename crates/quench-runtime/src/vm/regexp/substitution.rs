//! RegExp builtins: substitution.

use super::*;

/// The units a `$` substitution starts with: the `$` and the unit that selects it.
const DOLLAR_PREFIX_UNITS: usize = 2;
/// The digits of a two-digit `$nn` capture reference.
const TWO_DIGIT_CAPTURE: usize = 2;

/// What the `$` substitutions of a replacement template read.
struct Substitution<'a> {
    template: &'a JsString,
    input: &'a JsString,
    match_position: usize,
    matched: &'a JsString,
    captures: &'a [Value],
    groups: Value,
}

/// The `` $' `` substitution at `cursor`: appends the input after the matched text, and returns
/// the cursor past the `'`.
fn append_match_suffix(
    source: &Substitution<'_>,
    output: &mut super::super::wtf16::JsStringBuilder,
    cursor: usize,
) -> usize {
    let end = source
        .match_position
        .saturating_add(source.matched.units().len());
    output.append_slice(
        source.input,
        end.min(source.input.units().len())..source.input.units().len(),
    );
    cursor + DOLLAR_PREFIX_UNITS
}

/// The capture a `$n` or `$nn` reference selects, with the digits it consumed, if the
/// captures include it.
fn select_capture(first: usize, second: Option<usize>, captures: usize) -> Option<(usize, usize)> {
    match (first, second) {
        (0, Some(index)) if index > 0 && index <= captures => Some((index, TWO_DIGIT_CAPTURE)),
        (0, _) => None,
        (_, Some(index)) if index <= captures => Some((index, TWO_DIGIT_CAPTURE)),
        (_, _) if first <= captures => Some((first, 1)),
        _ => None,
    }
}

/// The value of a literal replacement whose only observer is its length, when nothing reads the
/// string or only its `.length` does: building it runs no guest code, so its length past the limit
/// raising is the one outcome left to decide. `None` when the string itself is read.
fn literal_length_only(
    build: ReplaceResult,
    input: &JsString,
    template: &JsString,
    ranges: &[Range<usize>],
) -> Option<Value> {
    if build == ReplaceResult::Value {
        return None;
    }
    string_replace::replaced_length(
        input.units().len(),
        ranges.iter().cloned(),
        template.units().len(),
    )
    .map(|length| build.value(length))
}

impl Vm {
    /// `regexp_symbol_replace_fast` for a template without `$`: GetSubstitution returns the
    /// template itself, so no match's captures are observable except the last one's, which
    /// the legacy statics record. A global replace therefore finds match ranges only and
    /// recaptures the last match, which a search from its start finds again.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn regexp_replace_with_literal(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        input_value: Value,
        subject: &quench_regexp::Subject,
        template: &JsString,
        matcher: &Rc<quench_regexp::Regex>,
        flags: RegExpFlags,
        build: ReplaceResult,
    ) -> Result<Value, JsError> {
        let (ranges, last) =
            self.literal_replacement_matches(p, receiver, input, subject, matcher, flags)?;
        // No match leaves the subject as it is: the same string value answers.
        let Some(last) = last else {
            return Ok(build.unchanged(input_value, input.units().len()));
        };
        let owner = self.regexp_legacy_owner(receiver)?;
        match last {
            Ok(found) => self.record_regexp_legacy_match(owner, input.clone(), found),
            Err(start) => {
                self.record_regexp_legacy_pending(owner, input.clone(), Rc::clone(matcher), start)
            }
        }
        self.literal_replacement_output(p, input, input_value, template, ranges, build)
    }

    /// The matches a literal replacement walks, and the last one for the legacy statics: a
    /// global replace finds every range, a non-global one only the first.
    /// Every range a global literal replacement walks, and the last match for the legacy statics.
    fn global_literal_matches(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        subject: &quench_regexp::Subject,
        matcher: &Rc<quench_regexp::Regex>,
        flags: RegExpFlags,
    ) -> Result<
        (
            Vec<Range<usize>>,
            Option<Result<quench_regexp::Match, usize>>,
        ),
        JsError,
    > {
        let searcher = matcher.range_searcher(subject);
        let ranges = self.regexp_global_matches(
            p,
            receiver,
            input,
            flags,
            |start| searcher.find(start),
            Range::clone,
        )?;
        // Only the last match's captures are observable, through the legacy statics,
        // which find it again from its start if they are read.
        let last = ranges.last().map(|range| Err(range.start));
        Ok((ranges, last))
    }

    fn literal_replacement_matches(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        subject: &quench_regexp::Subject,
        matcher: &Rc<quench_regexp::Regex>,
        flags: RegExpFlags,
    ) -> Result<
        (
            Vec<Range<usize>>,
            Option<Result<quench_regexp::Match, usize>>,
        ),
        JsError,
    > {
        if flags.contains(RegExpFlags::GLOBAL) {
            self.global_literal_matches(p, receiver, input, subject, matcher, flags)
        } else {
            // A literal replacement reads no capture, and the legacy statics re-find the match
            // only if a program reads them: the range searcher collects none.
            let found = matcher.range_searcher(subject).find(0);
            Ok((
                found.iter().cloned().collect(),
                found.map(|found| Err(found.start)),
            ))
        }
    }

    /// The replaced string of a literal replacement, or only its length when nothing reads
    /// the string, or only its `.length` does. A long result of a flat or pieces `subject` is a
    /// pieces string over the subject's text (`alloc_replaced_pieces`), not a copy.
    fn literal_replacement_output(
        &mut self,
        p: &ResidualProgram,
        input: &JsString,
        subject: Value,
        template: &JsString,
        ranges: Vec<Range<usize>>,
        build: ReplaceResult,
    ) -> Result<Value, JsError> {
        if let Some(length_only) = literal_length_only(build, input, template, &ranges) {
            return Ok(length_only);
        }
        if let Some(pieces) = self.heap.alloc_replaced_pieces(subject, template, &ranges) {
            return Ok(pieces);
        }
        let mut output = super::super::wtf16::JsStringBuilder::default();
        string_replace::walk_matches(
            input.units().len(),
            ranges,
            Range::clone,
            |piece| -> Result<(), JsError> {
                match piece {
                    Piece::Gap(gap) => output.append_slice(input, gap),
                    Piece::Match(_) => output.append(template),
                }
                Ok(())
            },
        )?;
        let output = self.string_build_result(p, output.finish())?;
        Ok(self.heap.alloc_string(output))
    }

    pub(in crate::vm) fn replacement_substitution(
        &mut self,
        p: &ResidualProgram,
        template: &JsString,
        input: &JsString,
        match_position: usize,
        matched: &JsString,
        captures: &[Value],
        groups: Value,
    ) -> Result<JsString, JsError> {
        let source = Substitution {
            template,
            input,
            match_position,
            matched,
            captures,
            groups,
        };
        let units = template.units();
        let mut output = super::super::wtf16::JsStringBuilder::default();
        let mut cursor = 0usize;
        while cursor < units.len() {
            if units.at(cursor) != u16::from(b'$') || cursor + 1 == units.len() {
                cursor = literal_matches::append_template_run(&mut output, template, cursor);
                continue;
            }
            cursor = self.substitute_at(p, &source, &mut output, cursor)?;
        }
        self.string_build_result(p, output.finish())
    }

    /// The `$` substitution at `cursor`, which has a unit after it: appends its text and
    /// returns the cursor past it.
    fn substitute_at(
        &mut self,
        p: &ResidualProgram,
        source: &Substitution<'_>,
        output: &mut super::super::wtf16::JsStringBuilder,
        cursor: usize,
    ) -> Result<usize, JsError> {
        let units = source.template.units();
        match units.at(cursor + 1) {
            unit if unit == u16::from(b'$') => {
                output.append_slice(source.template, cursor..cursor + 1);
                Ok(cursor + DOLLAR_PREFIX_UNITS)
            }
            unit if unit == u16::from(b'&') => {
                output.append(source.matched);
                Ok(cursor + DOLLAR_PREFIX_UNITS)
            }
            unit if unit == u16::from(b'`') => {
                output.append_slice(source.input, 0..source.match_position);
                Ok(cursor + DOLLAR_PREFIX_UNITS)
            }
            unit if unit == u16::from(b'\'') => Ok(append_match_suffix(source, output, cursor)),
            unit if (u16::from(b'0')..=u16::from(b'9')).contains(&unit) => {
                Ok(self.append_capture(source, output, cursor))
            }
            unit if unit == u16::from(b'<') && !source.groups.is_undefined() => {
                self.append_named_group(p, source, output, cursor)
            }
            _ => {
                output.append_slice(source.template, cursor..cursor + 1);
                Ok(cursor + 1)
            }
        }
    }

    /// The `$n` or `$nn` capture reference at `cursor`: appends the captured text if the
    /// captures include it, and returns the cursor past what it consumed.
    fn append_capture(
        &self,
        source: &Substitution<'_>,
        output: &mut super::super::wtf16::JsStringBuilder,
        cursor: usize,
    ) -> usize {
        let units = source.template.units();
        let first = usize::from(units.at(cursor + 1) - u16::from(b'0'));
        let second = units
            .get(cursor + DOLLAR_PREFIX_UNITS)
            .filter(|unit| (u16::from(b'0')..=u16::from(b'9')).contains(unit))
            .map(|unit| first * REPLACEMENT_CAPTURE_RADIX + usize::from(unit - u16::from(b'0')));
        let Some((capture, consumed)) = select_capture(first, second, source.captures.len()) else {
            output.append_slice(source.template, cursor..cursor + 1);
            return cursor + 1;
        };
        let value = source.captures[capture - 1];
        if !value.is_undefined() {
            // RegExp replacement has already converted every capture.
            let Some(value) = self.heap.string(value) else {
                unreachable!("replacement captures are strings or undefined");
            };
            output.append(&value);
        }
        cursor + consumed + 1
    }

    /// The `$<name>` group reference at `cursor`: appends the named group's text, and returns
    /// the cursor past the `>`, or past the `$` when the reference has no `>`.
    fn append_named_group(
        &mut self,
        p: &ResidualProgram,
        source: &Substitution<'_>,
        output: &mut super::super::wtf16::JsStringBuilder,
        cursor: usize,
    ) -> Result<usize, JsError> {
        let units = source.template.units();
        let Some(end) = units
            .slice(cursor + DOLLAR_PREFIX_UNITS..units.len())
            .iter()
            .position(|unit| unit == u16::from(b'>'))
            .map(|offset| cursor + DOLLAR_PREFIX_UNITS + offset)
        else {
            output.append_slice(source.template, cursor..cursor + 1);
            return Ok(cursor + 1);
        };
        let name = self.heap.alloc_string(JsString::from_unit_run(
            units.slice(cursor + DOLLAR_PREFIX_UNITS..end),
        ));
        let value = self.get_index(p, source.groups, name)?;
        if !value.is_undefined() {
            let value = self.coerce_js_string(p, value)?;
            output.append(&value);
        }
        Ok(end + 1)
    }
}
