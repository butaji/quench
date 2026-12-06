//! RegExp builtins: symbol replace.

use super::*;

mod fast;

/// The arguments a replacer function gets beside its captures: the matched text, the
/// position, the input and the groups, the last only when there are groups.
const REPLACER_ARGUMENTS_BESIDE_CAPTURES: usize = 4;

/// The replacer of a protocol replace: a callable, or the template string it substitutes.
struct ProtocolReplacer<'a> {
    callable: bool,
    replacement: Value,
    template: Option<&'a JsString>,
}

/// One match of a protocol replace, read from its exec result.
struct ProtocolMatch {
    matched: JsString,
    position: usize,
    captures: Vec<Value>,
    groups: Value,
}

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn regexp_symbol_replace(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(
            std::iter::once(receiver).chain(args.iter().copied()),
            |vm| vm.regexp_symbol_replace_args(p, receiver, args),
        )
    }

    fn regexp_symbol_replace_args(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if !self.is_object_like(receiver) {
            return Err(self.type_error(
                p,
                "RegExp.prototype[@@replace] receiver is not an object".into(),
            ));
        }
        let input = self.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
        // The protocol path reads the input's units throughout; a rope the program keeps
        // is read through a copy that leaves it a rope (`unkept_flat`), as the fast
        // path's is.
        let input = input.unkept_flat();
        let replacement = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        let callable = self.is_function(replacement);
        let template = if callable {
            None
        } else {
            Some(self.coerce_js_string(p, replacement)?)
        };
        let input_value =
            self.string_value_from(args.first().copied().unwrap_or(Value::UNDEFINED), &input);
        self.with_call_roots([input_value], |vm| {
            let replacer = ProtocolReplacer {
                callable,
                replacement,
                template: template.as_ref(),
            };
            vm.symbol_replace_dispatch(p, receiver, &input, input_value, &replacer)
        })
    }

    /// The fast replace for a builtin receiver, else the protocol replace.
    fn symbol_replace_dispatch(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        input_value: Value,
        replacer: &ProtocolReplacer<'_>,
    ) -> Result<Value, JsError> {
        if let Some((matcher, flags)) = self.regexp_builtin_receiver_matcher(receiver) {
            let replacement = match replacer.template {
                Some(template) => FastReplacement::Template(template),
                None => FastReplacement::Function(replacer.replacement),
            };
            return self.regexp_symbol_replace_fast(
                p,
                receiver,
                input,
                input_value,
                replacement,
                &matcher,
                flags,
                ReplaceResult::Value,
            );
        }
        self.regexp_symbol_replace_protocol(p, receiver, input, input_value, replacer)
    }

    /// `RegExp.prototype[@@replace]` through the protocol: exec, the match's properties and
    /// the replacer are read as the spec reads them.
    fn regexp_symbol_replace_protocol(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        input_value: Value,
        replacer: &ProtocolReplacer<'_>,
    ) -> Result<Value, JsError> {
        let flags = self.regexp_flags_text(p, receiver)?;
        let global = flags.host_string().contains('g');
        let unicode = flags.host_string().contains('u') || flags.host_string().contains('v');
        let last_index_atom = self.intern_atom("lastIndex");
        if global {
            self.set_property_with_program_mode(
                p,
                receiver,
                last_index_atom,
                Value::number(0.0),
                true,
            )?;
        }
        let results = self.collect_protocol_results(
            p,
            receiver,
            input,
            input_value,
            (global, unicode),
            last_index_atom,
        )?;
        self.protocol_output(p, replacer, input, input_value, results)
    }

    /// The string a protocol replace builds from its results, the gaps between them copied.
    fn protocol_output(
        &mut self,
        p: &ResidualProgram,
        replacer: &ProtocolReplacer<'_>,
        input: &JsString,
        input_value: Value,
        results: Vec<Value>,
    ) -> Result<Value, JsError> {
        let mut output = super::super::wtf16::JsStringBuilder::default();
        let mut next_source = 0;
        for result in results {
            self.with_call_roots([result], |vm| {
                vm.apply_protocol_result(
                    p,
                    replacer,
                    input,
                    input_value,
                    result,
                    &mut output,
                    &mut next_source,
                )
            })?;
        }
        if next_source < input.units().len() {
            output.append_slice(input, next_source..input.units().len());
        }
        let output = self.string_build_result(p, output.finish())?;
        Ok(self.heap.alloc_string(output))
    }

    /// The exec results of a protocol replace, collected in order. Results are the
    /// authoritative list. Scoped call roots trace its values until replacement finishes,
    /// including every abrupt exit.
    fn collect_protocol_results(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        input_value: Value,
        (global, unicode): (bool, bool),
        last_index_atom: Atom,
    ) -> Result<Vec<Value>, JsError> {
        let mut results = Vec::new();
        loop {
            let result = self.regexp_exec_value(p, receiver, input_value)?;
            if result.is_null() {
                break;
            }
            results.push(result);
            self.active_call_roots.push(result);
            if !global {
                break;
            }
            let matched = self.protocol_matched_text(p, result)?;
            if matched.units().is_empty() {
                let index = self.get_property(p, receiver, last_index_atom)?;
                let index = self.regexp_to_length_value(p, index)?;
                let next = advance_string_index_units(input.units(), index, unicode);
                self.set_property_with_program_mode(
                    p,
                    receiver,
                    last_index_atom,
                    Value::number(next as f64),
                    true,
                )?;
            }
        }
        Ok(results)
    }

    /// Appends one protocol result's replacement to `output`, the text since `next_source`
    /// before it.
    fn apply_protocol_result(
        &mut self,
        p: &ResidualProgram,
        replacer: &ProtocolReplacer<'_>,
        input: &JsString,
        input_value: Value,
        result: Value,
        output: &mut super::super::wtf16::JsStringBuilder,
        next_source: &mut usize,
    ) -> Result<(), JsError> {
        let found = self.protocol_match(p, result, input.units().len())?;
        let text = self.protocol_replacement_text(p, replacer, input, input_value, &found)?;
        // Backward positions still run replacement effects; only
        // the projection into the output is conditional.
        if found.position >= *next_source {
            output.append_slice(input, *next_source..found.position);
            output.append(&text);
            *next_source = found.position.saturating_add(found.matched.units().len());
        }
        Ok(())
    }

    /// The matched text, position, captures and groups of one exec result, read in the
    /// order the spec reads them; the captures are rooted as they are read.
    fn protocol_match(
        &mut self,
        p: &ResidualProgram,
        result: Value,
        input_length: usize,
    ) -> Result<ProtocolMatch, JsError> {
        let atom = self.length_atom;
        let length = self.get_property(p, result, atom)?;
        let length = self.regexp_to_length_value(p, length)?;
        let matched = self.protocol_matched_text(p, result)?;
        let atom = self.intern_atom("index");
        let position = self.get_property(p, result, atom)?;
        let position = self.to_primitive(p, position, "number")?;
        let position =
            crate::integer_conversion::to_integer_or_infinity(self.to_number(p, position)?);
        let position = position.max(0.0).min(input_length as f64) as usize;
        let captures = self.protocol_captures(p, result, length)?;
        let atom = self.intern_atom("groups");
        let groups = self.get_property(p, result, atom)?;
        Ok(ProtocolMatch {
            matched,
            position,
            captures,
            groups,
        })
    }

    /// The matched text of an exec result: its `"0"` property as a string.
    fn protocol_matched_text(
        &mut self,
        p: &ResidualProgram,
        result: Value,
    ) -> Result<JsString, JsError> {
        let atom = self.intern_atom("0");
        let matched = self.get_property(p, result, atom)?;
        self.coerce_js_string(p, matched)
    }

    /// The captures `1..length` of an exec result, each rooted as it is read.
    fn protocol_captures(
        &mut self,
        p: &ResidualProgram,
        result: Value,
        length: usize,
    ) -> Result<Vec<Value>, JsError> {
        let mut captures = Vec::new();
        for index in 1..length {
            let atom = self.index_key_atom(index);
            let capture = self.get_property(p, result, atom)?;
            let capture = if capture.is_undefined() {
                capture
            } else {
                let string = self.coerce_js_string(p, capture)?;
                self.heap.alloc_string(string)
            };
            captures.push(capture);
            self.active_call_roots.push(capture);
        }
        Ok(captures)
    }

    /// The replacement text of one protocol match: the replacer's result for a callable, or
    /// the template substituted for the match.
    fn protocol_replacement_text(
        &mut self,
        p: &ResidualProgram,
        replacer: &ProtocolReplacer<'_>,
        input: &JsString,
        input_value: Value,
        found: &ProtocolMatch,
    ) -> Result<JsString, JsError> {
        let groups = found.groups;
        self.with_call_roots([groups], |vm| {
            if replacer.callable {
                vm.call_replacer(p, replacer.replacement, input_value, found)
            } else {
                let groups = vm.substitution_groups(p, groups)?;
                vm.with_call_roots([groups], |vm| {
                    vm.replacement_substitution(
                        p,
                        replacer
                            .template
                            .expect("template replacement owns its string"),
                        input,
                        found.position,
                        &found.matched,
                        &found.captures,
                        groups,
                    )
                })
            }
        })
    }

    /// The replacer function's result, as a string, for one protocol match.
    fn call_replacer(
        &mut self,
        p: &ResidualProgram,
        replacement: Value,
        input_value: Value,
        found: &ProtocolMatch,
    ) -> Result<JsString, JsError> {
        let groups = found.groups;
        let matched = self.heap.alloc_string(found.matched.clone());
        let mut args = Vec::new();
        args.push(matched);
        args.extend(found.captures.iter().copied());
        args.push(Value::number(found.position as f64));
        args.push(input_value);
        if !groups.is_undefined() {
            args.push(groups);
        }
        let value = self.call_value(p, replacement, Value::UNDEFINED, &args)?;
        self.coerce_js_string(p, value)
    }

    /// The groups a template substitution reads: undefined, or an object (a primitive is boxed).
    fn substitution_groups(
        &mut self,
        p: &ResidualProgram,
        groups: Value,
    ) -> Result<Value, JsError> {
        if groups.is_undefined() || self.is_object_like(groups) {
            Ok(groups)
        } else {
            self.require_object_coercible(p, groups)?;
            self.box_primitive_object(groups)
        }
    }

    /// `RegExp.prototype[@@replace]` for a receiver whose exec, flags and lastIndex are its
    /// builtins (`regexp_builtin_receiver_matcher`). The spec runs every exec before computing
    /// any replacement; with the builtin exec those execs run no guest code, so matching
    /// collects the results directly. A replacer then observes the same state: lastIndex
    /// reset by the final failed exec of a global match, and the last match's legacy statics.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn regexp_symbol_replace_fast(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        input_value: Value,
        replacement: FastReplacement<'_>,
        matcher: &Rc<quench_regexp::Regex>,
        flags: RegExpFlags,
        build: ReplaceResult,
    ) -> Result<Value, JsError> {
        // Matching, slicing and substitution all read the input; a rope the program keeps
        // (V8-v7 RegExp's input variants) would otherwise keep a flat copy of its text for its
        // life once replaced: 837 KiB of RegExp's 4.3 MB malloc peak (massif, 2026-10-22).
        let input = &input.unkept_flat();
        let subject = self.regexp_subject(input, matcher);
        if let FastReplacement::Template(template) = replacement
            && !has_substitution(template)
        {
            return self.regexp_replace_with_literal(
                p,
                receiver,
                input,
                input_value,
                &subject,
                template,
                matcher,
                flags,
                build,
            );
        }
        let matches =
            self.fast_replacement_matches(p, receiver, input, &subject, matcher, flags)?;
        if let Some(last) = matches.last() {
            let owner = self.regexp_legacy_owner(receiver)?;
            self.record_regexp_legacy_match(owner, input.clone(), last.clone());
        }
        self.fast_replacement_string(p, input, input_value, replacement, matches)
    }

    /// Every match of a global builtin exec loop from index 0, as RegExpBuiltinExec leaves
    /// them: lastIndex 0 before and after, sticky matches contiguous, and an empty
    /// match advancing the search by one string index.
    pub(super) fn regexp_global_matches<T>(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        flags: RegExpFlags,
        mut find: impl FnMut(usize) -> Option<T>,
        range: impl Fn(&T) -> Range<usize>,
    ) -> Result<Vec<T>, JsError> {
        self.store_regexp_last_index(p, receiver, Value::number(0.0))?;
        let sticky = flags.contains(RegExpFlags::STICKY);
        let unicode = flags.unicode_mode();
        let mut matches = Vec::new();
        let mut search_start = 0;
        while let Some(found) = find(search_start) {
            let found_range = range(&found);
            if sticky && found_range.start != search_start {
                break;
            }
            search_start = if found_range.is_empty() {
                advance_string_index_units(input.units(), found_range.end, unicode)
            } else {
                found_range.end
            };
            matches.push(found);
        }
        // The exec loop leaves lastIndex 0 after its failing match, the value stored above:
        // the matcher runs no guest code, and lastIndex is an own data property (a
        // non-writable one made that store throw), so a second store observes nothing.
        Ok(matches)
    }
}
