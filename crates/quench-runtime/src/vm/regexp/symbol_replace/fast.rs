//! RegExp builtins: the fast symbol replace, its matches and the text each match replaces.

use super::*;

impl Vm {
    /// The matches a fast replace walks: every global match, or the first one.
    pub(super) fn fast_replacement_matches(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        subject: &PreparedSubject,
        matcher: &Rc<quench_regexp::Regex>,
        flags: RegExpFlags,
    ) -> Result<Vec<quench_regexp::Match>, JsError> {
        if flags.contains(RegExpFlags::GLOBAL) {
            self.regexp_global_matches(
                p,
                receiver,
                input,
                flags,
                |start| matcher.find_in_subject(subject, start).next(),
                |found| found.range.clone(),
            )
        } else {
            Ok(matcher
                .find_in_subject(subject, 0)
                .next()
                .into_iter()
                .collect())
        }
    }

    /// The string a fast replace builds from its matches: the gaps copied, each match
    /// replaced by its template substitution or the replacer's result.
    pub(super) fn fast_replacement_string(
        &mut self,
        p: &ResidualProgram,
        input: &JsString,
        input_value: Value,
        replacement: FastReplacement<'_>,
        matches: Vec<quench_regexp::Match>,
    ) -> Result<Value, JsError> {
        let callee = match replacement {
            FastReplacement::Template(_) => Value::UNDEFINED,
            FastReplacement::Function(function) => function,
        };
        let output = self.with_prepared_callback(callee, Value::UNDEFINED, |vm, prepared| {
            vm.fast_replacement_pieces(p, prepared, input, input_value, replacement, matches)
        })?;
        let output = self.string_build_result(p, output.finish())?;
        Ok(self.core.heap.alloc_string(output))
    }

    /// The gaps of the input and the replacement text of each match, appended in order.
    fn fast_replacement_pieces(
        &mut self,
        p: &ResidualProgram,
        prepared: &mut PreparedCallback,
        input: &JsString,
        input_value: Value,
        replacement: FastReplacement<'_>,
        matches: Vec<quench_regexp::Match>,
    ) -> Result<super::super::wtf16::JsStringBuilder, JsError> {
        let mut output = super::super::wtf16::JsStringBuilder::default();
        string_replace::walk_matches(
            input.units().len(),
            matches,
            |found| found.range.clone(),
            |piece| -> Result<(), JsError> {
                let found = match piece {
                    Piece::Gap(gap) => {
                        output.append_slice(input, gap);
                        return Ok(());
                    }
                    Piece::Match(found) => found,
                };
                let text =
                    self.fast_match_text(p, prepared, input, input_value, replacement, &found)?;
                output.append(&text);
                Ok(())
            },
        )?;
        Ok(output)
    }

    /// Records the last match of a fast replace as the legacy statics of `receiver`.
    pub(super) fn record_fast_last_match(
        &mut self,
        receiver: Value,
        input: &JsString,
        matches: &[quench_regexp::Match],
    ) -> Result<(), JsError> {
        let Some(last) = matches.last() else {
            return Ok(());
        };
        let owner = self.regexp_legacy_owner(receiver)?;
        self.record_regexp_legacy_match(owner, input.clone(), last.clone());
        Ok(())
    }

    /// The captured texts of a fast-replace match, `undefined` for a capture that did not match.
    pub(super) fn fast_captures(
        &mut self,
        input: &JsString,
        found: &quench_regexp::Match,
    ) -> Vec<Value> {
        found
            .captures
            .iter()
            .map(|range| {
                range.clone().map_or(Value::UNDEFINED, |range| {
                    self.core
                        .heap
                        .alloc_string(JsString::from_unit_run(input.units().slice(range)))
                })
            })
            .collect()
    }

    /// The replacement text of one fast-replace match.
    pub(super) fn fast_match_text(
        &mut self,
        p: &ResidualProgram,
        prepared: &mut PreparedCallback,
        input: &JsString,
        input_value: Value,
        replacement: FastReplacement<'_>,
        found: &quench_regexp::Match,
    ) -> Result<JsString, JsError> {
        let position = found.range.start;
        let matched = JsString::from_unit_run(input.units().slice(found.range.clone()));
        let captures = self.fast_captures(input, found);
        let named = regexp_named_capture_ranges(found);
        let groups = self.regexp_groups_object(&named, input.units())?;
        self.with_call_roots(
            captures.iter().copied().chain([groups]),
            |vm| match replacement {
                FastReplacement::Template(template) => vm.replacement_substitution(
                    p, template, input, position, &matched, &captures, groups,
                ),
                FastReplacement::Function(_) => {
                    let matched = vm.core.heap.alloc_string(matched.clone());
                    let mut args =
                        Vec::with_capacity(captures.len() + REPLACER_ARGUMENTS_BESIDE_CAPTURES);
                    args.push(matched);
                    args.extend(captures.iter().copied());
                    args.push(Value::number(position as f64));
                    args.push(input_value);
                    if !groups.is_undefined() {
                        args.push(groups);
                    }
                    let value = vm.call_prepared(p, prepared, &args)?;
                    vm.coerce_js_string(p, value)
                }
            },
        )
    }
}
