//! RegExp builtins: symbol match.

use super::*;

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn regexp_symbol_search(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(
            std::iter::once(receiver).chain(args.iter().copied()),
            |vm| {
                if !vm.is_object_like(receiver) {
                    return Err(
                        vm.type_error(p, "RegExp.prototype[@@search] called on non-object".into())
                    );
                }
                let input =
                    vm.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                let atom = vm.intern_atom("lastIndex");
                let previous = vm.get_property(p, receiver, atom)?;
                vm.with_call_roots([previous], |vm| {
                    if !vm.same_value(previous, Value::number(0.0)) {
                        vm.set_property_with_program_mode(
                            p,
                            receiver,
                            atom,
                            Value::number(0.0),
                            true,
                        )?;
                    }
                    let input = vm.string_value_from(
                        args.first().copied().unwrap_or(Value::UNDEFINED),
                        &input,
                    );
                    let result = vm.regexp_exec_value(p, receiver, input)?;
                    vm.with_call_roots([result], |vm| {
                        vm.search_restore_index(p, receiver, atom, previous, result)
                    })
                })
            },
        )
    }

    /// The index a search reports for `result` once `lastIndex` is restored to `previous`:
    /// the not-found index for a null result, else the result's `index`.
    fn search_restore_index(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        atom: Atom,
        previous: Value,
        result: Value,
    ) -> Result<Value, JsError> {
        let current = self.get_property(p, receiver, atom)?;
        if !self.same_value(current, previous) {
            self.set_property_with_program_mode(p, receiver, atom, previous, true)?;
        }
        if result.is_null() {
            return Ok(Value::number(REGEXP_SEARCH_NOT_FOUND_INDEX));
        }
        let atom = self.intern_atom("index");
        self.get_property(p, result, atom)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn regexp_symbol_match_all(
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
                        "RegExp.prototype[@@matchAll] receiver is not an object".into(),
                    ));
                }
                let argument = args.first().copied().unwrap_or(Value::UNDEFINED);
                let text = vm.coerce_js_string(p, argument)?;
                // Each step matches this value, made once, rather than a copy of its text.
                let input = vm.string_value_from(argument, &text);
                vm.with_call_roots([input], |vm| {
                    let constructor = vm.regexp_species_constructor(p, receiver)?;
                    let (flags, matcher) = vm.match_all_matcher(p, receiver, constructor)?;
                    vm.with_call_roots([matcher], |vm| {
                        vm.match_all_iterator(p, receiver, matcher, input, &flags)
                    })
                })
            },
        )
    }

    /// The flags of a `matchAll` and the matcher `constructor` builds for `receiver` with them.
    fn match_all_matcher(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        constructor: Value,
    ) -> Result<(JsString, Value), JsError> {
        self.with_call_roots([constructor], |vm| {
            let flags = vm.regexp_flags_text(p, receiver)?;
            let value = vm.heap.alloc_string(flags.clone());
            let matcher = vm.construct_value(p, constructor, &[receiver, value])?;
            Ok::<_, JsError>((flags, matcher))
        })
    }

    /// The String Iterator a `matchAll` returns, after `lastIndex` of its matcher is set from
    /// the receiver's.
    fn match_all_iterator(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        matcher: Value,
        input: Value,
        flags: &JsString,
    ) -> Result<Value, JsError> {
        let atom = self.intern_atom("lastIndex");
        let value = self.get_property(p, receiver, atom)?;
        let index = self.regexp_to_length_value(p, value)?;
        self.set_property_with_program_mode(p, matcher, atom, Value::number(index as f64), true)?;
        let flags = flags.host_string();
        Ok(self.heap.alloc_iterator(IteratorRecord {
            object: Self::empty_object(self.regexp_string_iterator_proto),
            source: matcher,
            kind: IteratorKind::RegExpStringMatchAll,
            index: 0,
            done: false,
            ext: crate::heap::IteratorExt {
                helper: Some(Box::new(IteratorHelper::RegExpStringMatchAll {
                    input,
                    global: flags.contains('g'),
                    unicode: flags.contains('u') || flags.contains('v'),
                })),
                ..Default::default()
            },
        }))
    }

    pub(in crate::vm) fn regexp_to_length_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<usize, JsError> {
        Ok(crate::units::to_length(
            self.regexp_to_number_value(p, value)?,
        ))
    }

    /// `ToNumber(ToPrimitive(value))` of a RegExp's `lastIndex`, the Number that `exec_start`
    /// (RegExpBuiltinExec's `ToLength`) and `regexp_to_length_value` read.
    pub(in crate::vm) fn regexp_to_number_value(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<f64, JsError> {
        // A number is its own primitive and number, so its conversion runs no guest code.
        if let Some(number) = value.as_number() {
            return Ok(number);
        }
        self.with_call_roots([value], |vm| {
            let value = vm.to_primitive(p, value, "number")?;
            vm.to_number(p, value)
        })
    }

    pub(in crate::vm) fn regexp_is_regexp(
        &mut self,
        p: &ResidualProgram,
        value: Value,
    ) -> Result<bool, JsError> {
        if !self.is_object_like(value) {
            return Ok(false);
        }
        let symbol = self
            .well_known_symbols
            .get(WellKnownSymbol::Match)
            .ok_or_else(|| self.type_error(p, "RegExp match symbol is unavailable".into()))?;
        let matcher = self.get_index(p, value, symbol)?;
        if !matcher.is_undefined() {
            return Ok(self.truthy(matcher));
        }
        Ok(matches!(self.heap.get(value), Some(Cell::RegExp { .. })))
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn regexp_symbol_match(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(
            std::iter::once(receiver).chain(args.iter().copied()),
            |vm| {
                if !vm.is_object_like(receiver) {
                    return Err(
                        vm.type_error(p, "RegExp.prototype[@@match] called on non-object".into())
                    );
                }
                let input =
                    vm.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                let argument = args.first().copied().unwrap_or(Value::UNDEFINED);
                if let Some((matcher, flags)) = vm.regexp_builtin_receiver_matcher(receiver) {
                    return vm.regexp_symbol_match_builtin(
                        p, receiver, argument, input, &matcher, flags,
                    );
                }
                let flags = vm.regexp_flags_text(p, receiver)?;
                if !flags.host_string().contains('g') {
                    let input = vm.string_value_from(argument, &input);
                    return vm.regexp_exec_value(p, receiver, input);
                }
                vm.regexp_match_global(p, receiver, argument, &input, &flags)
            },
        )
    }

    /// The global `@@match` protocol: lastIndex is reset to 0, then every exec's matched text
    /// is collected into an array (an empty match advances lastIndex), until exec fails.
    fn regexp_match_global(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        argument: Value,
        input: &JsString,
        flags: &JsString,
    ) -> Result<Value, JsError> {
        let unicode = flags.host_string().contains('u') || flags.host_string().contains('v');
        let last_index = self.intern_atom("lastIndex");
        self.set_property_with_program_mode(p, receiver, last_index, Value::number(0.0), true)?;
        let array = self.new_array(Vec::new());
        let input_value = self.string_value_from(argument, input);
        self.with_call_roots([array, input_value], |vm| {
            loop {
                let result = vm.regexp_exec_value(p, receiver, input_value)?;
                if result.is_null() {
                    let Some(elements) = vm.heap.array_elements(array) else {
                        unreachable!("match owns its fresh result array");
                    };
                    return Ok(if elements.is_empty() {
                        Value::NULL
                    } else {
                        array
                    });
                }
                let empty =
                    vm.with_call_roots([result], |vm| vm.push_match_text(p, result, array))?;
                if empty {
                    vm.advance_empty_match(p, receiver, input, unicode, last_index)?;
                }
            }
        })
    }

    /// Appends the matched text of a global match's `result` to `array`, and whether it is
    /// empty.
    fn push_match_text(
        &mut self,
        p: &ResidualProgram,
        result: Value,
        array: Value,
    ) -> Result<bool, JsError> {
        let zero = self.intern_atom("0");
        let value = self.get_property(p, result, zero)?;
        let matched = self.coerce_js_string(p, value)?;
        let empty = matched.units().is_empty();
        let matched = self.heap.alloc_string(matched);
        self.append_fresh_array_element(array, matched);
        Ok(empty)
    }

    /// Moves `lastIndex` past an empty match, so the next exec does not find it again.
    fn advance_empty_match(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        unicode: bool,
        last_index: Atom,
    ) -> Result<(), JsError> {
        let value = self.get_property(p, receiver, last_index)?;
        let index = self.regexp_to_length_value(p, value)?;
        let next = advance_string_index_units(input.units(), index, unicode);
        self.set_property_with_program_mode(
            p,
            receiver,
            last_index,
            Value::number(next as f64),
            true,
        )
    }

    /// `@@match` of a RegExp whose exec, flags and lastIndex are builtin
    /// (`regexp_builtin_receiver_matcher`): a non-global match is that exec, which reads
    /// nothing observable; a global one `regexp_symbol_match_global_fast`.
    pub(in crate::vm) fn regexp_symbol_match_builtin(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        argument: Value,
        input: JsString,
        matcher: &Rc<quench_regexp::Regex>,
        flags: RegExpFlags,
    ) -> Result<Value, JsError> {
        if flags.contains(RegExpFlags::GLOBAL) {
            return self.regexp_symbol_match_global_fast(p, receiver, &input, matcher, flags);
        }
        match self.regexp_builtin_match(p, receiver, &input)? {
            Some(matched) => self.regexp_exec_result(receiver, argument, input, matched),
            None => Ok(Value::NULL),
        }
    }

    /// Global `RegExp.prototype[@@match]` for a receiver whose exec, flags and lastIndex are
    /// its builtins (`regexp_builtin_receiver_matcher`): those execs run no guest code, so the
    /// matches are collected directly. lastIndex ends at zero and the legacy statics hold
    /// the last match, as the spec's exec loop leaves them.
    pub(super) fn regexp_symbol_match_global_fast(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        matcher: &Rc<quench_regexp::Regex>,
        flags: RegExpFlags,
    ) -> Result<Value, JsError> {
        let subject = self.regexp_subject(input, matcher);
        // Only the last match's captures are observable (the legacy statics), so every match
        // is found as its range alone; the statics find the last again from its start if read.
        let searcher = matcher.range_searcher(&subject);
        if !flags.contains(RegExpFlags::STICKY)
            && let Some(found) = searcher.literal_matches()
        {
            return self.regexp_literal_matches(p, receiver, input, matcher, found);
        }
        let ranges = self.regexp_global_matches(
            p,
            receiver,
            input,
            flags,
            |start| searcher.find(start),
            Range::clone,
        )?;
        self.regexp_global_match_array(receiver, input, matcher, ranges)
    }

    /// The array of the matched substrings of `ranges`, with the legacy statics holding the last of them.
    fn regexp_global_match_array(
        &mut self,
        receiver: Value,
        input: &JsString,
        matcher: &Rc<quench_regexp::Regex>,
        ranges: Vec<Range<usize>>,
    ) -> Result<Value, JsError> {
        let Some(last) = ranges.last() else {
            return Ok(Value::NULL);
        };
        let owner = self.regexp_legacy_owner(receiver)?;
        self.record_regexp_legacy_pending(owner, input.clone(), Rc::clone(matcher), last.start);
        let units = input.units();
        let matched = ranges
            .into_iter()
            .map(|range| self.heap.alloc_unit_run(units.slice(range)))
            .collect();
        Ok(self.new_array(matched))
    }

    pub(in crate::vm) fn regexp_exec_value(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots([receiver, input], |vm| {
            let exec = vm.intern_atom("exec");
            let method = vm.get_property(p, receiver, exec)?;
            if vm.is_function(method) {
                let result = vm.call_value(p, method, receiver, &[input])?;
                return if result.is_null() || vm.is_object_like(result) {
                    Ok(result)
                } else {
                    Err(vm.type_error(p, "RegExp exec result is not an object".into()))
                };
            }
            if matches!(vm.heap.get(receiver), Some(Cell::RegExp { .. })) {
                return vm.regexp_builtin_exec(p, receiver, &[input]);
            }
            Err(vm.type_error(p, "RegExp exec is not callable".into()))
        })
    }
}
