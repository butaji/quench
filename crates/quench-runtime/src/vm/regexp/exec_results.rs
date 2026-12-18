//! RegExp builtins: exec results.

use super::*;

impl Vm {
    /// The matcher of `regexp` when `RegExpExec(regexp, …)` resolves to the builtin exec:
    /// a RegExp of this realm with the intrinsic prototype, no own `exec`, and the native
    /// `exec` data property on that prototype. While no guest code runs, that resolution
    /// cannot change. A proof for the RegExp's shape while the prototype's cell holds names the
    /// slot to read (`RegExpExecProof`).
    pub(super) fn regexp_builtin_exec_matcher(
        &mut self,
        regexp: Value,
    ) -> Option<Rc<quench_regexp::Regex>> {
        let Some(Cell::RegExp { meta, .. }) = self.heap.get(regexp) else {
            return None;
        };
        let matcher = Self::regexp_matcher(&mut self.regexp.matchers, meta).ok()?;
        self.regexp_exec_is_builtin(regexp).then_some(matcher)
    }

    /// `result` of a call whose searches ran a matcher, or the stack RangeError V8 raises where
    /// one of them ran out of backtracking stack (`take_backtrack_exhausted`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn regexp_search_outcome(
        &mut self,
        result: Result<Value, JsError>,
    ) -> Result<Value, JsError> {
        if quench_regexp::backtrack::take_backtrack_exhausted() {
            return Err(self.stack_exhaustion_error());
        }
        result
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn regexp_test(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(
            std::iter::once(receiver).chain(args.iter().copied()),
            |vm| {
                vm.require_object(p, receiver, Expected::RegExpPrototypeTestCalledOnNonObject)?;
                let input =
                    vm.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                // With the builtin exec, only the match and its effects are observable: the
                // result array it would build never escapes. The proof alone decides it.
                if vm.regexp_exec_is_builtin(receiver) {
                    return vm
                        .regexp_builtin_test(p, receiver, input)
                        .map(Value::boolean);
                }
                let input =
                    vm.string_value_from(args.first().copied().unwrap_or(Value::UNDEFINED), &input);
                let result = vm.regexp_exec_value(p, receiver, input)?;
                Ok(if result.is_null() {
                    Value::FALSE
                } else {
                    Value::TRUE
                })
            },
        )
    }

    /// The compiled matcher, flags and legacy owner of the RegExp `this`; any other receiver is an
    /// incompatible one.
    fn regexp_receiver_matcher(
        &mut self,
        p: &ResidualProgram,
        this: Value,
    ) -> Result<
        (
            Rc<quench_regexp::Regex>,
            RegExpFlags,
            crate::heap::RegExpLegacyOwner,
        ),
        JsError,
    > {
        match self.heap.get(this) {
            Some(Cell::RegExp { meta, .. }) => Ok((
                Self::regexp_matcher(&mut self.regexp.matchers, meta)?,
                meta.flags,
                meta.legacy_constructor,
            )),
            _ => Err(self.expected_error(p, Expected::RegExpMethodCalledOnIncompatibleReceiver)),
        }
    }

    /// `RegExp.prototype.test` through the builtin exec: `RegExpBuiltinExec`'s `lastIndex`
    /// reads and writes and its match, with no captures collected, since nothing reads them
    /// here. The legacy statics are left pending from the match's start, found again only if
    /// a static is read (`record_regexp_legacy_pending`), as the steady path leaves them.
    pub(super) fn regexp_builtin_test(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        input: JsString,
    ) -> Result<bool, JsError> {
        let last_index = self.regexp_last_index(p, this)?;
        let last_index = self.regexp_to_number_value(p, last_index)?;
        let (regex, flags, owner) = self.regexp_receiver_matcher(p, this)?;
        let exec = steady::exec_start(flags, last_index);
        let steady = self
            .regexp_last_index_slot(this)
            .map(|slot| steady::SteadyMatch {
                slot: slot.index(),
                prefiltered: false,
                captures: false,
            });
        let matched = self.regexp_search(&regex, &input, exec, steady);
        if let Some(stored) = steady::exec_finish(
            exec.stateful,
            matched.as_ref().map(|matched| matched.range.end),
        ) {
            self.store_regexp_last_index(p, this, Value::number(stored as f64))?;
        }
        let Some(matched) = matched else {
            return Ok(false);
        };
        self.record_regexp_legacy_pending(owner, input, regex, matched.range.start);
        Ok(true)
    }

    /// `RegExpBuiltinExec` steps 2–15 for the RegExp `this`: reads and updates `lastIndex`
    /// and matches `input`, leaving the result's construction to the caller.
    pub(super) fn regexp_builtin_match(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        input: &JsString,
    ) -> Result<Option<quench_regexp::Match>, JsError> {
        let last_index = self.regexp_last_index(p, this)?;
        let last_index = self.regexp_to_number_value(p, last_index)?;
        self.regexp_match_from(p, this, input, last_index, None)
    }

    /// `regexp_builtin_match` past its `lastIndex` read: the match from the `lastIndex` Number
    /// `last_index` where the flags make it stateful, storing the new `lastIndex` as
    /// `store_regexp_last_index` does, or as a steady call's facts allow (`SteadyMatch`).
    pub(super) fn regexp_match_from(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        input: &JsString,
        last_index: f64,
        steady: Option<steady::SteadyMatch>,
    ) -> Result<Option<quench_regexp::Match>, JsError> {
        let (regex, flags, _) = self.regexp_receiver_matcher(p, this)?;
        let exec = steady::exec_start(flags, last_index);
        let matched = self.regexp_search(&regex, input, exec, steady);
        // No match, excluded or failed, resets `lastIndex`.
        if let Some(stored) = steady::exec_finish(
            exec.stateful,
            matched.as_ref().map(|matched| matched.range.end),
        ) {
            let stored = Value::number(stored as f64);
            match steady {
                Some(steady) => self
                    .heap
                    .primitive_cell_property_set(this, steady.slot, stored),
                None => self.store_regexp_last_index(p, this, stored)?,
            }
        }
        Ok(matched)
    }

    /// `regexp_match_from`'s search from `exec`'s start of a regexp whose flags are `exec`'s:
    /// `None` where the prefilter excludes it (`Regex::excludes_search`), unless a steady
    /// call's already admitted it, else the matcher's match, without its captures where nothing
    /// reads them. A Unicode-mode start inside a surrogate pair is the pair's lead
    /// (RegExpBuiltinExec's inputIndex), where a sticky match may start and a search starts.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn regexp_search(
        &mut self,
        regex: &quench_regexp::Regex,
        input: &JsString,
        exec: steady::ExecStart,
        steady: Option<steady::SteadyMatch>,
    ) -> Option<quench_regexp::Match> {
        // An ASCII rope not yet flat is searched through a reused buffer and stays a rope:
        // the match is ranges, which the caller reads out by the same units.
        if let Some(Some(found)) = regexp_search_ascii_rope(regex, input, exec, steady) {
            return found;
        }
        self.regexp_search_units(regex, input, exec, steady)
    }

    /// `regexp_search` past the ASCII rope path: the prefilter, then the search over the input's units.
    #[inline]
    fn regexp_search_units(
        &mut self,
        regex: &quench_regexp::Regex,
        input: &JsString,
        exec: steady::ExecStart,
        steady: Option<steady::SteadyMatch>,
    ) -> Option<quench_regexp::Match> {
        let steady::ExecStart {
            stateful,
            sticky,
            start,
        } = exec;
        // Any other rope is searched through a copy that leaves it a rope (`unkept_flat`).
        let input = &input.unkept_flat();
        let units = input.units();
        if !steady.is_some_and(|steady| steady.prefiltered)
            && ((stateful && start > units.len())
                || regex.excludes_search(units.len(), start, sticky, || {
                    (start < units.len()).then(|| units.at(start))
                }))
        {
            return None;
        }
        if let Some(found) = Self::regexp_search_ascii(regex, input, start, sticky, steady) {
            return found;
        }
        let subject = self.regexp_subject(input, regex);
        if steady.is_some_and(|steady| !steady.captures) {
            return regex
                .find_range_in_subject(&subject, start, sticky)
                .map(quench_regexp::Match::native);
        }
        if sticky {
            regex.find_sticky_in_subject(&subject, start).next()
        } else {
            regex.find_in_subject(&subject, start).next()
        }
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn regexp_builtin_exec(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            if !matches!(vm.heap.get(this), Some(Cell::RegExp { .. })) {
                return Err(
                    vm.expected_error(p, Expected::RegExpMethodCalledOnIncompatibleReceiver)
                );
            }
            let input =
                vm.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
            let Some(matched) = vm.regexp_builtin_match(p, this, &input)? else {
                return Ok(Value::NULL);
            };
            vm.regexp_exec_result(
                this,
                args.first().copied().unwrap_or(Value::UNDEFINED),
                input,
                matched,
            )
        })
    }

    /// The array `RegExp.prototype.exec` returns for `matched` of regexp `this` over `input`,
    /// the string its `argument` converted to, which the caller roots with `this`; it records
    /// the match as the legacy RegExp statics' last.
    pub(super) fn regexp_exec_result(
        &mut self,
        this: Value,
        argument: Value,
        input: JsString,
        matched: quench_regexp::Match,
    ) -> Result<Value, JsError> {
        // The receiver's cell is read once: its flags say whether the result has indices,
        // and its legacy owner records the match.
        let (has_indices, owner) = match self.heap.get(this) {
            Some(Cell::RegExp { meta, .. }) => (
                meta.flags.contains(RegExpFlags::HAS_INDICES),
                meta.legacy_constructor,
            ),
            _ => return Err(JsError("RegExp instance unavailable after match".into())),
        };
        let named = regexp_named_capture_ranges(&matched);
        // A match or capture of the whole input is the input itself, as a pattern that
        // parses a whole line or URL returns: no copy of its text.
        let input_value = self.string_value_from(argument, &input);
        let (values, groups) = self.regexp_result_values(&matched, &named, &input, input_value)?;
        let index = Value::number(matched.range.start as f64);
        let (extras, arena) = self.heap.arenas_mut();
        let array = crate::heap::ArrayObject::new(Self::empty_object(self.proto.array), values, extras, arena);
        let result = self.alloc_exec_result(array, index, input_value, groups)?;
        if has_indices {
            self.set_regexp_indices(result, &matched, &named)?;
        }
        self.record_regexp_legacy_match(owner, input, matched);
        Ok(result)
    }

    /// Stores the `indices` of a `hasIndices` match on its exec result.
    fn set_regexp_indices(
        &mut self,
        result: Value,
        matched: &quench_regexp::Match,
        named: &[(String, Option<Range<usize>>)],
    ) -> Result<(), JsError> {
        let indices = self.regexp_indices_array(matched, named)?;
        let indices_atom = crate::vm::static_atoms::static_atom!("indices");
        self.set_property(result, indices_atom, indices)
    }

    /// The captured values and groups object of an exec result over `input`. The captures are
    /// copied out, so an input rope not yet flat is read through a reused buffer and stays a
    /// rope: flattening it gave every input a kept copy of its text (V8-v7 RegExp's check run,
    /// whose results are used: 16,661 input variants of 2-4 KB each, 2.3 MB at its peak).
    fn regexp_result_values(
        &mut self,
        matched: &quench_regexp::Match,
        named: &[(String, Option<Range<usize>>)],
        input: &JsString,
        input_value: Value,
    ) -> Result<(crate::heap::ArrayElements, Value), JsError> {
        match input.with_ascii_rope_bytes(|bytes| {
            self.regexp_result_captures(
                matched,
                named,
                super::super::wtf16::Units::Ascii(bytes),
                input_value,
            )
        }) {
            Some(captures) => captures,
            None => {
                let units = input.units();
                self.regexp_result_captures(matched, named, units, input_value)
            }
        }
    }

    /// The exec result array `array` becomes, with its `index`, `input` and `groups`
    /// properties: in the recorded layout when there is one, else by ordinary property creation.
    fn alloc_exec_result(
        &mut self,
        array: crate::heap::ArrayObject,
        index: Value,
        input_value: Value,
        groups: Value,
    ) -> Result<Value, JsError> {
        match self.regexp_result_layout() {
            // The recorded layout: the array is allocated with its properties, by the
            // same storage steps `initialize_regexp_result` takes on the published cell.
            Some((shape, properties)) => Ok(self.heap.alloc_array_with_properties(
                array,
                shape,
                &properties.values(index, input_value, groups),
            )),
            None => {
                let result = self.heap.alloc_array(array);
                self.initialize_regexp_result(result, index, input_value, groups)?;
                Ok(result)
            }
        }
    }

    /// An exec result's elements and groups object from the input's `units`. Each matched
    /// substring is copied out (`JsString::from_unit_run`): captures are short, and a copy
    /// measured cheaper than `JsString::substring`'s sharing (V8-v7 RegExp Score run,
    /// callgrind: 50 against 75 instructions a capture). The groups object is made before the
    /// result array: no guest code runs and no collection is taken between them, so the order
    /// is unobservable.
    pub(super) fn regexp_result_captures(
        &mut self,
        matched: &quench_regexp::Match,
        named: &[(String, Option<std::ops::Range<usize>>)],
        units: super::super::wtf16::Units<'_>,
        whole: Value,
    ) -> Result<(crate::heap::ArrayElements, Value), JsError> {
        let len = 1 + matched.captures.len();
        // The groups are built from the captures' values, so every value is made first: the
        // young run is then copied from them, as its arena is borrowed for the copy.
        let captured: Vec<Value> = (0..len)
            .map(|index| self.group_value(matched, units, whole, index))
            .collect();
        let values = crate::heap::ArrayElements::young(&mut self.heap.element_arena, len, |index| {
            captured[index]
        });
        let groups = self.regexp_groups_object(named, units)?;
        Ok((values, groups))
    }

    /// The value of group `index` of `matched` (0 is the whole match): `whole` where the group
    /// is the whole input, else a copy of its text, and `undefined` where it did not match.
    fn group_value(
        &mut self,
        matched: &quench_regexp::Match,
        units: super::super::wtf16::Units<'_>,
        whole: Value,
        index: usize,
    ) -> Value {
        let length = units.len();
        let range = match index.checked_sub(1) {
            None => Some(matched.range.clone()),
            Some(capture) => matched.captures[capture].clone(),
        };
        range.map_or(Value::UNDEFINED, |range| {
            if range.start == 0 && range.end == length {
                whole
            } else {
                match units {
                    super::super::wtf16::Units::Ascii(bytes) => {
                        self.heap.alloc_ascii_run(&bytes[range])
                    }
                    super::super::wtf16::Units::Latin1(_) | super::super::wtf16::Units::Wide(_) => {
                        self.heap
                            .alloc_string(JsString::from_unit_run(units.slice(range)))
                    }
                }
            }
        })
    }

    pub(in crate::vm) fn regexp_groups_object(
        &mut self,
        named: &[(String, Option<Range<usize>>)],
        input: super::super::wtf16::Units<'_>,
    ) -> Result<Value, JsError> {
        if named.is_empty() {
            return Ok(Value::UNDEFINED);
        }
        let groups = self.heap.alloc_object(Self::empty_object(Value::NULL));
        for (name, range) in named {
            let atom = self.intern_atom(name);
            let value = range.as_ref().map_or(Value::UNDEFINED, |range| {
                self.heap
                    .alloc_string(JsString::from_unit_run(input.slice(range.clone())))
            });
            self.set_property(groups, atom, value)?;
        }
        Ok(groups)
    }
}

/// `regexp_search` of an ASCII rope, searched through a reused buffer of its bytes. The
/// outer `Some` says the rope is ASCII; the inner value is what `regexp_search` returns, or
/// `None` where the search is left to the general path.
fn regexp_search_ascii_rope(
    regex: &quench_regexp::Regex,
    input: &JsString,
    exec: steady::ExecStart,
    steady: Option<steady::SteadyMatch>,
) -> Option<Option<Option<quench_regexp::Match>>> {
    let steady::ExecStart {
        stateful,
        sticky,
        start,
    } = exec;
    let prefiltered = steady.is_some_and(|steady| steady.prefiltered);
    input.with_ascii_rope_bytes(|bytes| {
        let length = bytes.len();
        if !prefiltered
            && ((stateful && start > length)
                || regex.excludes_search(length, start, sticky, || {
                    bytes.get(start).map(|byte| u16::from(*byte))
                }))
        {
            return Some(None);
        }
        ascii::ascii_search(regex, bytes, start, sticky, steady::captures_read(steady))
    })
}
