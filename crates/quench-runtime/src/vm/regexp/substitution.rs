//! RegExp builtins: substitution.

use super::*;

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
        input: &JsString, input_value: Value,
        subject: &quench_regexp::Subject,
        template: &JsString,
        matcher: &Rc<quench_regexp::Regex>,
        flags: RegExpFlags,
        build: ReplaceResult,
    ) -> Result<Value, JsError> {
        let (ranges, last) = if flags.contains(RegExpFlags::GLOBAL) {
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
            (ranges, last)
        } else {
            // A literal replacement reads no capture, and the legacy statics re-find the match
            // only if a program reads them: the range searcher collects none.
            let found = matcher.range_searcher(subject).find(0);
            (found.iter().cloned().collect(), found.map(|found| Err(found.start)))
        };
        // No match leaves the subject as it is: the same string value answers.
        let Some(last) = last else {
            return Ok(build.unchanged(input_value, input.units().len()));
        };
        let owner = self.regexp_legacy_owner(receiver)?;
        match last {
            Ok(found) => self.record_regexp_legacy_match(owner, input.clone(), found),
            Err(start) => self.record_regexp_legacy_pending(owner, input.clone(), Rc::clone(matcher), start),
        }
        // Only a length is observable when nothing reads the string, or only its `.length`
        // does: building it runs no guest code, so its length past the limit raising is the
        // one outcome left to decide.
        if build != ReplaceResult::Value
            && let Some(length) = result_length(input.units().len(), &ranges, template.units().len())
        {
            return Ok(build.value(length));
        }
        let mut output = super::super::wtf16::JsStringBuilder::default();
        string_replace::walk_matches(input.units().len(), ranges, Range::clone, |piece| -> Result<(), JsError> {
            match piece {
                Piece::Gap(gap) => output.append_slice(input, gap),
                Piece::Match(_) => output.append(template),
            }
            Ok(())
        })?;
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
        let units = template.units();
        let mut output = super::super::wtf16::JsStringBuilder::default();
        let mut cursor = 0usize;
        while cursor < units.len() {
            if units.at(cursor) != u16::from(b'$') || cursor + 1 == units.len() {
                cursor = literal_matches::append_template_run(&mut output, template, cursor);
                continue;
            }
            match units.at(cursor + 1) {
                unit if unit == u16::from(b'$') => {
                    output.append_slice(template, cursor..cursor + 1);
                    cursor += 2;
                }
                unit if unit == u16::from(b'&') => {
                    output.append(matched);
                    cursor += 2;
                }
                unit if unit == u16::from(b'`') => {
                    output.append_slice(input, 0..match_position);
                    cursor += 2;
                }
                unit if unit == u16::from(b'\'') => {
                    let end = match_position.saturating_add(matched.units().len());
                    output.append_slice(input, end.min(input.units().len())..input.units().len());
                    cursor += 2;
                }
                unit if (u16::from(b'0')..=u16::from(b'9')).contains(&unit) => {
                    let first = usize::from(units.at(cursor + 1) - u16::from(b'0'));
                    let second = units
                        .get(cursor + 2)
                        .filter(|unit| (u16::from(b'0')..=u16::from(b'9')).contains(unit))
                        .map(|unit| {
                            first * REPLACEMENT_CAPTURE_RADIX + usize::from(unit - u16::from(b'0'))
                        });
                    let selected = match (first, second) {
                        (0, Some(index)) if index > 0 && index <= captures.len() => {
                            Some((index, 2))
                        }
                        (0, _) => None,
                        (_, Some(index)) if index <= captures.len() => Some((index, 2)),
                        (_, _) if first <= captures.len() => Some((first, 1)),
                        _ => None,
                    };
                    if let Some((capture, consumed)) = selected {
                        let value = captures[capture - 1];
                        if !value.is_undefined() {
                            // RegExp replacement has already converted every capture.
                            let Some(value) = self.heap.string(value) else {
                                unreachable!("replacement captures are strings or undefined");
                            };
                            output.append(value);
                        }
                        cursor += consumed + 1;
                    } else {
                        output.append_slice(template, cursor..cursor + 1);
                        cursor += 1;
                    }
                }
                unit if unit == u16::from(b'<') && !groups.is_undefined() => {
                    let Some(end) = units
                        .slice(cursor + 2..units.len())
                        .iter()
                        .position(|unit| unit == u16::from(b'>'))
                        .map(|offset| cursor + 2 + offset)
                    else {
                        output.append_slice(template, cursor..cursor + 1);
                        cursor += 1;
                        continue;
                    };
                    let name = self.heap.alloc_string(JsString::from_unit_run(
                        units.slice(cursor + 2..end),
                    ));
                    let value = self.get_index(p, groups, name)?;
                    if !value.is_undefined() {
                        let value = self.coerce_js_string(p, value)?;
                        output.append(&value);
                    }
                    cursor = end + 1;
                }
                _ => {
                    output.append_slice(template, cursor..cursor + 1);
                    cursor += 1;
                }
            }
        }
        self.string_build_result(p, output.finish())
    }
}
