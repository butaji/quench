//! RegExp builtins: symbol replace.

use super::*;

impl Vm {
    pub(in crate::vm) fn regexp_symbol_replace(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(
            std::iter::once(receiver).chain(args.iter().copied()),
            |vm| {
                if !vm.is_object_like(receiver) {
                    return Err(vm.type_error(
                        p,
                        "RegExp.prototype[@@replace] receiver is not an object".into(),
                    ));
                }
                let input =
                    vm.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                // The protocol path reads the input's units throughout; a rope the program keeps
                // is read through a copy that leaves it a rope (`unkept_flat`), as the fast
                // path's is.
                let input = input.unkept_flat();
                let replacement = args.get(1).copied().unwrap_or(Value::UNDEFINED);
                let callable = vm.is_function(replacement);
                let template = if callable {
                    None
                } else {
                    Some(vm.coerce_js_string(p, replacement)?)
                };
                let input_value =
                    vm.string_value_from(args.first().copied().unwrap_or(Value::UNDEFINED), &input);
                vm.with_call_roots([input_value], |vm| {
                    if let Some((matcher, flags)) = vm.regexp_builtin_receiver_matcher(receiver) {
                        let replacement = match template.as_ref() {
                            Some(template) => FastReplacement::Template(template),
                            None => FastReplacement::Function(replacement),
                        };
                        return vm.regexp_symbol_replace_fast(
                            p,
                            receiver,
                            &input,
                            input_value,
                            replacement,
                            &matcher,
                            flags,
                            ReplaceResult::Value,
                        );
                    }
                    let flags = vm.regexp_flags_text(p, receiver)?;
                    let global = flags.host_string().contains('g');
                    let unicode =
                        flags.host_string().contains('u') || flags.host_string().contains('v');
                    let last_index_atom = vm.intern_atom("lastIndex");
                    if global {
                        vm.set_property_with_program_mode(
                            p,
                            receiver,
                            last_index_atom,
                            Value::number(0.0),
                            true,
                        )?;
                    }
                    // Results are the authoritative list. Scoped call roots trace its
                    // values until replacement finishes, including every abrupt exit.
                    let mut results = Vec::new();
                    loop {
                        let result = vm.regexp_exec_value(p, receiver, input_value)?;
                        if result.is_null() {
                            break;
                        }
                        results.push(result);
                        vm.active_call_roots.push(result);
                        if !global {
                            break;
                        }
                        let atom = vm.intern_atom("0");
                        let matched = vm.get_property(p, result, atom)?;
                        let matched = vm.coerce_js_string(p, matched)?;
                        if matched.units().is_empty() {
                            let index = vm.get_property(p, receiver, last_index_atom)?;
                            let index = vm.regexp_to_length_value(p, index)?;
                            let next = advance_string_index_units(input.units(), index, unicode);
                            vm.set_property_with_program_mode(
                                p,
                                receiver,
                                last_index_atom,
                                Value::number(next as f64),
                                true,
                            )?;
                        }
                    }
                    let mut output = super::super::wtf16::JsStringBuilder::default();
                    let mut next_source = 0;
                    for result in results {
                        vm.with_call_roots([result], |vm| {
                            let atom = vm.length_atom;
                            let length = vm.get_property(p, result, atom)?;
                            let length = vm.regexp_to_length_value(p, length)?;
                            let atom = vm.intern_atom("0");
                            let matched = vm.get_property(p, result, atom)?;
                            let matched = vm.coerce_js_string(p, matched)?;
                            let atom = vm.intern_atom("index");
                            let position = vm.get_property(p, result, atom)?;
                            let position = vm.to_primitive(p, position, "number")?;
                            let position =
                                crate::integer_conversion::to_integer_or_infinity(vm.to_number(p, position)?);
                            let position =
                                position.max(0.0).min(input.units().len() as f64) as usize;
                            let mut captures = Vec::new();
                            for index in 1..length {
                                let atom = vm.index_key_atom(index);
                                let capture = vm.get_property(p, result, atom)?;
                                let capture = if capture.is_undefined() {
                                    capture
                                } else {
                                    let string = vm.coerce_js_string(p, capture)?;
                                    vm.heap.alloc_string(string)
                                };
                                captures.push(capture);
                                vm.active_call_roots.push(capture);
                            }
                            let atom = vm.intern_atom("groups");
                            let groups = vm.get_property(p, result, atom)?;
                            let text = vm.with_call_roots([groups], |vm| {
                                if callable {
                                    let matched = vm.heap.alloc_string(matched.clone());
                                    let mut args = Vec::new();
                                    args.push(matched);
                                    args.extend(captures.iter().copied());
                                    args.push(Value::number(position as f64));
                                    args.push(input_value);
                                    if !groups.is_undefined() {
                                        args.push(groups);
                                    }
                                    let value =
                                        vm.call_value(p, replacement, Value::UNDEFINED, &args)?;
                                    vm.coerce_js_string(p, value)
                                } else {
                                    let groups =
                                        if groups.is_undefined() || vm.is_object_like(groups) {
                                            groups
                                        } else {
                                            vm.require_object_coercible(p, groups)?;
                                            vm.box_primitive_object(groups)?
                                        };
                                    vm.with_call_roots([groups], |vm| {
                                        vm.replacement_substitution(
                                            p,
                                            template
                                                .as_ref()
                                                .expect("template replacement owns its string"),
                                            &input,
                                            position,
                                            &matched,
                                            &captures,
                                            groups,
                                        )
                                    })
                                }
                            })?;
                            // Backward positions still run replacement effects; only
                            // the projection into the output is conditional.
                            if position >= next_source {
                                output.append_slice(&input, next_source..position);
                                output.append(&text);
                                next_source = position.saturating_add(matched.units().len());
                            }
                            Ok::<_, JsError>(())
                        })?;
                    }
                    if next_source < input.units().len() {
                        output.append_slice(&input, next_source..input.units().len());
                    }
                    let output = vm.string_build_result(p, output.finish())?;
                    Ok(vm.heap.alloc_string(output))
                })
            },
        )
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
            && !has_substitution(template) {
                return self.regexp_replace_with_literal(
                    p, receiver, input, input_value, &subject, template, matcher, flags, build,
                );
            }
        let matches = if flags.contains(RegExpFlags::GLOBAL) {
            self.regexp_global_matches(
                p,
                receiver,
                input,
                flags,
                |start| matcher.find_in_subject(&subject, start).next(),
                |found| found.range.clone(),
            )?
        } else {
            matcher
                .find_in_subject(&subject, 0)
                .next()
                .into_iter()
                .collect()
        };
        if let Some(last) = matches.last() {
            let owner = self.regexp_legacy_owner(receiver)?;
            self.record_regexp_legacy_match(owner, input.clone(), last.clone());
        }

        let mut output = super::super::wtf16::JsStringBuilder::default();
        let callee = match replacement {
            FastReplacement::Template(_) => Value::UNDEFINED,
            FastReplacement::Function(function) => function,
        };
        self.with_prepared_callback(callee, Value::UNDEFINED, |vm, prepared| -> Result<(), JsError> {
            string_replace::walk_matches(input.units().len(), matches, |found| found.range.clone(), |piece| -> Result<(), JsError> {
                let found = match piece {
                    Piece::Gap(gap) => {
                        output.append_slice(input, gap);
                        return Ok(());
                    }
                    Piece::Match(found) => found,
                };
                let position = found.range.start;
                let matched = JsString::from_unit_run(input.units().slice(found.range.clone()));
                let captures = found
                    .captures
                    .iter()
                    .map(|range| {
                        range.clone().map_or(Value::UNDEFINED, |range| {
                            vm.heap.alloc_string(JsString::from_unit_run(
                                input.units().slice(range),
                            ))
                        })
                    })
                    .collect::<Vec<_>>();
                let named = regexp_named_capture_ranges(&found);
                let groups = vm.regexp_groups_object(&named, input.units())?;
                let text = vm.with_call_roots(captures.iter().copied().chain([groups]), |vm| {
                    match replacement {
                        FastReplacement::Template(template) => vm.replacement_substitution(
                            p, template, input, position, &matched, &captures, groups,
                        ),
                        FastReplacement::Function(_) => {
                            let matched = vm.heap.alloc_string(matched.clone());
                            let mut args = Vec::with_capacity(captures.len() + 4);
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
                    }
                })?;
                output.append(&text);
                Ok(())
            })
        })?;
        let output = self.string_build_result(p, output.finish())?;
        Ok(self.heap.alloc_string(output))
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
