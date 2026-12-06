//! RegExp builtins: symbol split.

use super::*;

/// The state of a `@@split` that runs the splitter's `exec` at each position: the splitter, the
/// input and where its pieces start (`p_index`).
struct ExecSplit<'a> {
    p: &'a ResidualProgram,
    splitter: Value,
    input: &'a JsString,
    input_value: Value,
    array: Value,
    limit: usize,
    unicode: bool,
    last_index_atom: Atom,
    length_atom: Atom,
    p_index: usize,
}

impl ExecSplit<'_> {
    /// Runs the split from position 0 to the end of the input, appending its pieces to the array.
    fn run(&mut self, vm: &mut Vm) -> Result<Value, JsError> {
        let size = self.input.units().len();
        let mut q = 0usize;
        while q < size {
            vm.set_property_with_program_mode(
                self.p,
                self.splitter,
                self.last_index_atom,
                Value::number(q as f64),
                true,
            )?;
            let result = vm.regexp_exec_value(self.p, self.splitter, self.input_value)?;
            if result.is_null() {
                q = advance_string_index_units(self.input.units(), q, self.unicode);
                continue;
            }
            let (next, full) = vm.with_call_roots([result], |vm| self.match_step(vm, result, q))?;
            if full {
                return Ok(self.array);
            }
            q = next;
        }
        vm.append_split_tail(self.input, self.p_index, self.array);
        Ok(self.array)
    }

    /// The step of a successful exec `result` at position `q`: the next position to try, and
    /// whether the limit was reached.
    fn match_step(
        &mut self,
        vm: &mut Vm,
        result: Value,
        q: usize,
    ) -> Result<(usize, bool), JsError> {
        let value = vm.get_property(self.p, self.splitter, self.last_index_atom)?;
        let end = vm
            .regexp_to_length_value(self.p, value)?
            .min(self.input.units().len());
        if end == self.p_index {
            return Ok((
                advance_string_index_units(self.input.units(), q, self.unicode),
                false,
            ));
        }
        let piece = vm.core.heap.alloc_string(JsString::from_unit_run(
            self.input.units().slice(self.p_index..q),
        ));
        if vm.append_fresh_array_element(self.array, piece) >= self.limit {
            return Ok((end, true));
        }
        self.p_index = end;
        self.append_captures(vm, result)
    }

    /// Appends the captures of the match `result`, stopping at the limit.
    fn append_captures(&mut self, vm: &mut Vm, result: Value) -> Result<(usize, bool), JsError> {
        let length = vm.get_property(self.p, result, self.length_atom)?;
        let captures = vm.regexp_to_length_value(self.p, length)?.saturating_sub(1);
        let end = self.p_index;
        for index in 1..=captures {
            let atom = vm.index_key_atom(index);
            let capture = vm.get_property(self.p, result, atom)?;
            if vm.append_fresh_array_element(self.array, capture) >= self.limit {
                return Ok((end, true));
            }
        }
        Ok((end, false))
    }
}

/// The state of a builtin split's walk over its matches: the search's subject, the last
/// match, and where the next piece starts.
struct SplitWalk {
    subject: Option<PreparedSubject>,
    last_match: Option<quench_regexp::Match>,
    p_index: usize,
}

impl Vm {
    #[quench_macros::test_visible]
    pub(in crate::vm) fn regexp_symbol_split(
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
                        "RegExp.prototype[@@split] receiver is not an object".into(),
                    ));
                }
                let input =
                    vm.coerce_js_string(p, args.first().copied().unwrap_or(Value::UNDEFINED))?;
                // An object limit's conversion runs guest code, which may change what the
                // splitter constructed before it would observe (`exec` on its prototype).
                let limit_arg = args.get(1).copied();
                let limit_runs_guest_code = limit_arg.is_some_and(|limit| vm.is_object_like(limit));
                if let Some((matcher, flags)) = (!limit_runs_guest_code)
                    .then(|| vm.regexp_unobservable_splitter(receiver, &input))
                    .flatten()
                {
                    return vm.regexp_split_unobservable(
                        p, receiver, &input, limit_arg, &matcher, flags,
                    );
                }
                vm.regexp_split_constructed(p, receiver, args, input)
            },
        )
    }

    /// `RegExp.prototype[@@split]` by the builtin split of an unobservable splitter, its limit
    /// read from `limit_arg`.
    fn regexp_split_unobservable(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        input: &JsString,
        limit_arg: Option<Value>,
        matcher: &quench_regexp::Regex,
        flags: RegExpFlags,
    ) -> Result<Value, JsError> {
        let limit = self.regexp_split_limit(p, limit_arg)?;
        let array = self.new_array(Vec::new());
        if limit == 0 {
            return Ok(array);
        }
        self.with_call_roots([array], |vm| {
            vm.regexp_split_builtin(receiver, matcher, input, array, limit, flags.unicode_mode())
        })
    }

    /// `RegExp.prototype[@@split]` with a splitter constructed through the species constructor,
    /// for an `input` of `receiver`'s `args`.
    fn regexp_split_constructed(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
        input: JsString,
    ) -> Result<Value, JsError> {
        let constructor = self.regexp_species_constructor(p, receiver)?;
        let (unicode, splitter) = self.construct_regexp_splitter(p, receiver, constructor)?;
        let array = self.new_array(Vec::new());
        let input_value =
            self.string_value_from(args.first().copied().unwrap_or(Value::UNDEFINED), &input);
        self.with_call_roots([splitter, array, input_value], |vm| {
            let limit = vm.regexp_split_limit(p, args.get(1).copied())?;
            if limit == 0 {
                return Ok(array);
            }
            if input.units().is_empty() {
                return vm.regexp_split_empty_input(p, splitter, input_value, array);
            }
            if let Some(matcher) = vm.regexp_builtin_exec_matcher(splitter) {
                return vm.regexp_split_builtin(splitter, &matcher, &input, array, limit, unicode);
            }
            let mut split = ExecSplit {
                p,
                splitter,
                input: &input,
                input_value,
                array,
                limit,
                unicode,
                last_index_atom: vm.intern_atom("lastIndex"),
                length_atom: vm.atom_state.length_atom,
                p_index: 0,
            };
            split.run(vm)
        })
    }

    /// `@@split` of an empty input: the input is the only piece, unless the splitter matches it.
    fn regexp_split_empty_input(
        &mut self,
        p: &ResidualProgram,
        splitter: Value,
        input_value: Value,
        array: Value,
    ) -> Result<Value, JsError> {
        if self.regexp_exec_value(p, splitter, input_value)?.is_null() {
            self.append_fresh_array_element(array, input_value);
        }
        Ok(array)
    }

    /// The splitter `@@split` constructs for `receiver` through `constructor`, with the `y` flag
    /// added when it lacks it, and whether `receiver`'s flags make it a Unicode split.
    fn construct_regexp_splitter(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        constructor: Value,
    ) -> Result<(bool, Value), JsError> {
        self.with_call_roots([constructor], |vm| {
            let mut flags = vm.regexp_flags_text(p, receiver)?;
            let unicode = flags.host_string().contains('u') || flags.host_string().contains('v');
            if !flags.host_string().contains('y') {
                flags.push_js_string(&JsString::from_str("y"));
            }
            let flags = vm.core.heap.alloc_string(flags);
            let splitter = vm.construct_value(p, constructor, &[receiver, flags])?;
            Ok::<_, JsError>((unicode, splitter))
        })
    }

    /// `RegExp.prototype[@@split]` steps 19–25 for a sticky `splitter` this call created,
    /// whose exec is the builtin (`regexp_builtin_exec_matcher`). Each failing sticky exec
    /// at `q` leaves no trace, and an unanchored search from `q` finds the first position
    /// whose sticky exec succeeds, with that exec's match; so one search replaces the run
    /// of per-position execs. Only the last successful exec's legacy static state is
    /// observable, and `splitter` itself never escapes.
    pub(super) fn regexp_split_builtin(
        &mut self,
        splitter: Value,
        matcher: &quench_regexp::Regex,
        input: &JsString,
        array: Value,
        limit: usize,
        unicode: bool,
    ) -> Result<Value, JsError> {
        let mut walk = SplitWalk {
            subject: None,
            last_match: None,
            p_index: 0,
        };
        if !self.walk_split_builtin(matcher, input, array, limit, unicode, &mut walk) {
            self.append_split_tail(input, walk.p_index, array);
        }
        self.finish_regexp_split_builtin(splitter, input, walk.last_match, array)
    }

    /// The matches of a builtin split, each appended with the piece before it, until the
    /// array holds `limit` elements (returns true) or the matches end (returns false).
    fn walk_split_builtin(
        &mut self,
        matcher: &quench_regexp::Regex,
        input: &JsString,
        array: Value,
        limit: usize,
        unicode: bool,
        walk: &mut SplitWalk,
    ) -> bool {
        let size = input.units().len();
        let mut q = 0usize;
        while q < size {
            let Some(matched) = self.regexp_split_find(matcher, input, &mut walk.subject, q) else {
                break;
            };
            // The spec's loop only tries sticky execs below `size`.
            if matched.range.start >= size {
                break;
            }
            q = matched.range.start;
            let end = matched.range.end.min(size);
            let captures = matched.captures.clone();
            walk.last_match = Some(matched);
            if end == walk.p_index {
                q = advance_string_index_units(input.units(), q, unicode);
                continue;
            }
            // At the limit the finish reads neither `p_index` nor `q` again.
            let piece = std::mem::replace(&mut walk.p_index, end)..q;
            if self.append_split_piece(input, array, limit, piece)
                || self.append_split_captures(input, array, limit, captures)
            {
                return true;
            }
            q = walk.p_index;
        }
        false
    }

    /// Appends the input's `range` to the array as a piece of a split, and whether the array
    /// then holds `limit` elements.
    fn append_split_piece(
        &mut self,
        input: &JsString,
        array: Value,
        limit: usize,
        range: Range<usize>,
    ) -> bool {
        let piece = self
            .heap
            .alloc_string(JsString::from_unit_run(input.units().slice(range)));
        self.append_fresh_array_element(array, piece) >= limit
    }

    /// Appends the rest of the input from `p_index`, the last piece of a split, to the array.
    fn append_split_tail(&mut self, input: &JsString, p_index: usize, array: Value) {
        let tail = self.core.heap.alloc_string(JsString::from_unit_run(
            input.units().slice(p_index..input.units().len()),
        ));
        self.append_fresh_array_element(array, tail);
    }

    /// Appends the captured substrings of a split match to the array, and whether the limit was
    /// reached.
    fn append_split_captures(
        &mut self,
        input: &JsString,
        array: Value,
        limit: usize,
        captures: Vec<Option<Range<usize>>>,
    ) -> bool {
        for capture in captures {
            let value = capture.map_or(Value::UNDEFINED, |range| {
                self.core
                    .heap
                    .alloc_string(JsString::from_unit_run(input.units().slice(range)))
            });
            if self.append_fresh_array_element(array, value) >= limit {
                return true;
            }
        }
        false
    }

    /// Leaves the legacy static state of the last successful exec in `regexp_split_builtin`.
    pub(super) fn finish_regexp_split_builtin(
        &mut self,
        splitter: Value,
        input: &JsString,
        last_match: Option<quench_regexp::Match>,
        array: Value,
    ) -> Result<Value, JsError> {
        if let Some(matched) = last_match {
            let owner = self.regexp_legacy_owner(splitter)?;
            self.record_regexp_legacy_match(owner, input.clone(), matched);
        }
        Ok(array)
    }

    /// The matcher and flags of the splitter `@@split` would construct for `receiver` over the
    /// non-empty `input`, when constructing it is unobservable and the splitter would behave
    /// as `receiver`'s own builtin matcher with `y`: the receiver's exec, flags and flag
    /// accessors are builtin (`regexp_builtin_receiver_matcher`), `SpeciesConstructor`
    /// resolves through the prototype's data `constructor` to this realm's `RegExp` and its
    /// builtin `@@species` getter, `IsRegExp` reads a data `@@match`, and the receiver's
    /// legacy owner is that constructor, the owner a splitter it constructs gets. The splitter
    /// never escapes, so the split runs with the receiver in its place
    /// (`regexp_split_builtin`). The caller takes it only for a limit whose conversion runs no
    /// guest code, since the spec constructs the splitter before converting the limit.
    pub(super) fn regexp_unobservable_splitter(
        &mut self,
        receiver: Value,
        input: &JsString,
    ) -> Option<(Rc<quench_regexp::Regex>, RegExpFlags)> {
        if input.units().is_empty() {
            return None;
        }
        let intrinsic = self.regexp_intrinsic_constructor();
        let owner = match self.core.heap.get(receiver) {
            Some(Cell::RegExp { meta, .. }) => meta.legacy_constructor,
            _ => return None,
        };
        if !matches!(owner, crate::heap::RegExpLegacyOwner::Enabled(constructor) if constructor == intrinsic)
        {
            return None;
        }
        let matched = self.regexp_builtin_receiver_matcher(receiver)?;
        let match_symbol = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::Match)?;
        self.regexp_proven_symbol_method(receiver, match_symbol)?;
        let constructor_is_intrinsic =
            self.splitter_constructor_is_intrinsic(receiver, intrinsic)?;
        let species = self
            .atom_state
            .well_known_symbols
            .get(WellKnownSymbol::Species)?;
        let species_is_builtin = self
            .property_attributes(intrinsic, PropertyKey::symbol(species))
            .and_then(|attributes| attributes.accessor.then_some(attributes.getter).flatten())
            .is_some_and(|getter| self.is_native_function(getter, Native::RegExpSpecies));
        (constructor_is_intrinsic && species_is_builtin).then_some(matched)
    }

    /// Whether `receiver` has no `constructor` of its own and its prototype's data `constructor`
    /// is `intrinsic`: the splitter a `@@split` would construct gets the intrinsic constructor.
    fn splitter_constructor_is_intrinsic(
        &mut self,
        receiver: Value,
        intrinsic: Value,
    ) -> Option<bool> {
        let constructor_atom = self.intern_atom("constructor");
        let constructor_key = PropertyKey::string(constructor_atom);
        let prototype = self.object_data(receiver)?.proto();
        Some(
            self.property_attributes(receiver, constructor_key)
                .is_none()
                && self
                    .property_attributes(prototype, constructor_key)
                    .is_some_and(|attributes| !attributes.accessor)
                && self.own_property(prototype, constructor_atom) == Some(intrinsic),
        )
    }

    pub(super) fn regexp_species_constructor(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots([receiver], |vm| {
            let constructor_atom = vm.intern_atom("constructor");
            let constructor = vm.get_property(p, receiver, constructor_atom)?;
            if constructor.is_undefined() {
                return Ok(vm.regexp_intrinsic_constructor());
            }
            if !vm.is_object_like(constructor) {
                return Err(vm.type_error(p, "RegExp constructor is not an object".into()));
            }
            vm.with_call_roots([constructor], |vm| {
                let species = vm.species_of(p, constructor)?;
                if species.is_undefined() || species.is_null() {
                    return Ok(vm.regexp_intrinsic_constructor());
                }
                if !vm.is_constructable(species) {
                    return Err(vm.type_error(p, "RegExp species is not a constructor".into()));
                }
                Ok(species)
            })
        })
    }

    pub(in crate::vm) fn regexp_split_limit(
        &mut self,
        p: &ResidualProgram,
        value: Option<Value>,
    ) -> Result<usize, JsError> {
        let Some(value) = value.filter(|value| !value.is_undefined()) else {
            return Ok(u32::MAX as usize);
        };
        self.with_call_roots([value], |vm| {
            let value = vm.to_primitive(p, value, "number")?;
            Ok(number_to_u32(vm.to_number(p, value)?) as usize)
        })
    }
}
