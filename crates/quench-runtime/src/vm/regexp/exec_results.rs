//! RegExp builtins: exec results.

use super::*;

impl Vm {
    /// The matcher of `regexp` when `RegExpExec(regexp, …)` resolves to the builtin exec:
    /// a RegExp of this realm with the intrinsic prototype, no own `exec`, and the native
    /// `exec` data property on that prototype. While no guest code runs, that resolution
    /// cannot change. A proof for the RegExp's shape while the prototype's cell holds names the
    /// slot to read (`RegExpExecProof`).
    pub(super) fn regexp_builtin_exec_matcher(
        &self,
        regexp: Value,
    ) -> Option<Rc<quench_regexp::Regex>> {
        let Some(Cell::RegExp { meta, .. }) = self.heap.get(regexp) else {
            return None;
        };
        let matcher = Self::regexp_matcher(meta).ok()?;
        self.regexp_exec_is_builtin(regexp).then_some(matcher)
    }

    /// `result` of a call whose searches ran a matcher, or the stack RangeError V8 raises where
    /// one of them ran out of backtracking stack (`take_backtrack_exhausted`).
    #[inline(always)]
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
                if !vm.is_object_like(receiver) {
                    return Err(
                        vm.type_error(p, "RegExp.prototype.test called on non-object".into())
                    );
                }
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
        let (regex, owner, flags) = match self.heap.get(this) {
            Some(Cell::RegExp { meta, .. }) => (
                Self::regexp_matcher(meta)?,
                meta.legacy_constructor,
                meta.flags,
            ),
            _ => {
                return Err(
                    self.type_error(p, "RegExp method called on incompatible receiver".into())
                );
            }
        };
        let exec = steady::exec_start(flags, last_index);
        let steady = self
            .regexp_last_index_slot(this)
            .map(|slot| steady::SteadyMatch {
                slot,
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
        let (regex, flags) = match self.heap.get(this) {
            Some(Cell::RegExp { meta, .. }) => (Self::regexp_matcher(meta)?, meta.flags),
            _ => {
                return Err(
                    self.type_error(p, "RegExp method called on incompatible receiver".into())
                );
            }
        };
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
    #[inline(always)]
    pub(super) fn regexp_search(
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
        // An ASCII rope not yet flat is searched through a reused buffer and stays a rope:
        // the match is ranges, which the caller reads out by the same units.
        if let Some(Some(found)) = regexp_search_ascii_rope(regex, input, exec, steady) {
            return found;
        }
        // Any other rope is searched through a copy that leaves it a rope (`unkept_flat`).
        let unkept = input.unkept_flat();
        let input = &unkept;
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
        let mut matches = if sticky {
            regex.find_sticky_in_subject(&subject, start)
        } else {
            regex.find_in_subject(&subject, start)
        };
        matches.next()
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
                    vm.type_error(p, "RegExp method called on incompatible receiver".into())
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
        let array = crate::heap::ArrayObject::new(Self::empty_object(self.array_proto), values);
        let result = self.alloc_exec_result(array, index, input_value, groups)?;
        if has_indices {
            let indices = self.regexp_indices_array(&matched, &named)?;
            let indices_atom = self.intern_atom("indices");
            self.set_property(result, indices_atom, indices)?;
        }
        self.record_regexp_legacy_match(owner, input, matched);
        Ok(result)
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
        let run = self.heap.young_elements(len);
        let element = |index: usize| self.group_value(matched, units, whole, index);
        // A young run where the nursery has one, as an array literal's: most results die
        // young. The result array record is made before any collection (`regexp_exec_result`).
        let values = match run {
            // SAFETY: the run is the nursery's alone, and string records and the groups
            // object take no collection before the caller makes the array record.
            Some(run) => unsafe { crate::heap::ArrayElements::young(run, len, element) },
            None => crate::heap::ArrayElements::from_fn(len, element),
        };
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

    /// Gives a fresh exec `result` array its `index`, `input` and `groups` properties: from
    /// the realm's recorded layout when there is one, else by ordinary property creation,
    /// whose resulting layout is then recorded.
    pub(super) fn initialize_regexp_result(
        &mut self,
        result: Value,
        index: Value,
        input: Value,
        groups: Value,
    ) -> Result<(), JsError> {
        let globals = self.realm.globals;
        let template = self
            .realm
            .intrinsics
            .regexp_intrinsics
            .get(&globals)
            .and_then(|intrinsics| intrinsics.result_template);
        if let Some(template) = template {
            self.initialize_result_from_template(result, template, [index, input, groups]);
            return Ok(());
        }
        self.initialize_result_by_properties(result, [index, input, groups])
    }

    /// Stores `values` (`index`, `input`, `groups`) into the fresh `result` in the shape the
    /// template's anchor has.
    fn initialize_result_from_template(
        &mut self,
        result: Value,
        template: RegExpResultTemplate,
        values: [Value; 3],
    ) {
        let [index, input, groups] = values;
        let shape = self
            .object_data(template.anchor)
            .expect("RegExp result template anchor is an object")
            .shape();
        let mut properties = [Value::UNDEFINED; REGEXP_RESULT_PROPERTY_COUNT];
        properties[template.index_slot] = index;
        properties[template.input_slot] = input;
        properties[template.groups_slot] = groups;
        self.heap
            .initialize_object_properties(result, shape, &properties);
    }

    /// Creates the `index`, `input` and `groups` properties of `result` by ordinary property
    /// creation, and records the layout they take as the realm's result template when it has
    /// the result property count.
    fn initialize_result_by_properties(
        &mut self,
        result: Value,
        values: [Value; 3],
    ) -> Result<(), JsError> {
        let [index, input, groups] = values;
        let atoms = [
            self.intern_atom("index"),
            self.intern_atom("input"),
            self.intern_atom("groups"),
        ];
        for (atom, value) in atoms.into_iter().zip([index, input, groups]) {
            self.set_property(result, atom, value)?;
        }
        let slots = atoms.map(|atom| self.object_property_slot(result, PropertyKey::string(atom)));
        let [
            Some((shape, index_slot)),
            Some((_, input_slot)),
            Some((_, groups_slot)),
        ] = slots
        else {
            return Ok(());
        };
        if self.shapes[shape as usize].storage_len() != REGEXP_RESULT_PROPERTY_COUNT {
            return Ok(());
        }
        self.record_result_template(result, shape, [index_slot, input_slot, groups_slot]);
        Ok(())
    }

    /// Makes an anchor object of `result`'s prototype and `shape`, and records it with the
    /// `index`, `input` and `groups` slots as the realm's result template.
    fn record_result_template(&mut self, result: Value, shape: u32, slots: [usize; 3]) {
        let globals = self.realm.globals;
        let [index_slot, input_slot, groups_slot] = slots;
        let proto = self
            .object_data(result)
            .expect("RegExp result is an array")
            .proto();
        let anchor = self.heap.alloc_object_with_properties(
            proto,
            shape,
            &[Value::UNDEFINED; REGEXP_RESULT_PROPERTY_COUNT],
        );
        if let Some(intrinsics) = self.realm.intrinsics.regexp_intrinsics.get_mut(&globals) {
            intrinsics.result_template = Some(RegExpResultTemplate {
                anchor,
                index_slot,
                input_slot,
                groups_slot,
            });
        }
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

    pub(super) fn regexp_indices_array(
        &mut self,
        matched: &quench_regexp::Match,
        named: &[(String, Option<Range<usize>>)],
    ) -> Result<Value, JsError> {
        let entries = std::iter::once(Some(matched.range.clone()))
            .chain(matched.captures.iter().cloned())
            .map(|range| self.regexp_index_pair(range))
            .collect::<Vec<_>>();
        let indices = self.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.array_proto),
            entries,
        ));
        let groups = if !named.is_empty() {
            let groups = self.heap.alloc_object(Self::empty_object(Value::NULL));
            for (name, range) in named {
                let atom = self.intern_atom(name);
                let pair = self.regexp_index_pair(range.clone());
                self.set_property(groups, atom, pair)?;
            }
            groups
        } else {
            Value::UNDEFINED
        };
        let groups_atom = self.intern_atom("groups");
        self.set_property(indices, groups_atom, groups)?;
        Ok(indices)
    }

    pub(super) fn regexp_index_pair(&mut self, range: Option<Range<usize>>) -> Value {
        let Some(range) = range else {
            return Value::UNDEFINED;
        };
        let pair = [
            Value::number(range.start as f64),
            Value::number(range.end as f64),
        ];
        self.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.array_proto),
            pair,
        ))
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
