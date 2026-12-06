//! String builtins: regexp dispatch.

use super::*;

impl Vm {
    /// `GetMethod(value, symbol)` for the RegExp protocol methods a string method consults,
    /// read from its proven slot when `value` is an ordinary RegExp
    /// (`Vm::regexp_proven_symbol_method`).
    pub(super) fn string_protocol_method(
        &mut self,
        p: &ResidualProgram,
        value: Value,
        symbol: Value,
    ) -> Result<Value, JsError> {
        if let Some(method) = self.regexp_proven_symbol_method(value, symbol) {
            return Ok(method);
        }
        self.get_index(p, value, symbol)
    }

    /// String.prototype.split: the in-place body (`split_in_place`) first, which takes a flat
    /// string at a flat string separator with no limit; any other call runs the general steps
    /// (the protocol lookups, ToUint32 of the limit, `staged::string_split::runs`).
    #[quench_macros::test_visible]
    pub(in crate::vm) fn string_split_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        if self.job_queue.declined_fast.take() != Some(Native::StringSplit)
            && let Some(parts) = self.split_in_place(Native::StringSplit, this, args)
        {
            return Ok(parts);
        }
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            vm.string_split_general(p, this, args)
        })
    }

    /// The general steps of String.prototype.split: the `@@split` protocol of the separator, else
    /// the cut of the coerced input at the coerced separator.
    fn string_split_general(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.require_object_coercible(p, this)?;
        let separator = args.first().copied().unwrap_or(Value::UNDEFINED);
        let limit = args.get(1).copied();
        if let Some(delegated) = self.split_by_protocol(p, this, separator, limit)? {
            return Ok(delegated);
        }
        let input = self.coerce_js_string(p, this)?;
        let limit = self.regexp_split_limit(p, limit)?;
        let separator_string = self.coerce_js_string(p, separator)?;
        Ok(self.split_units_to_array(input, separator, &separator_string, limit))
    }

    /// The array of the pieces of `input` cut at `separator_string`; an undefined separator keeps
    /// the whole input as its one piece, and no piece at all for a zero limit.
    fn split_units_to_array(
        &mut self,
        input: JsString,
        separator: Value,
        separator_string: &JsString,
        limit: usize,
    ) -> Value {
        // Gathered first (`SplitParts`), so the array's backing is made once at its length.
        let mut parts = super::super::wtf16::split::SplitParts::<Value>::new();
        if separator.is_undefined() {
            if limit != 0 {
                parts.push(self.core.heap.alloc_string(input));
            }
        } else {
            crate::staged::string_split::runs(
                input.units(),
                separator_string.units(),
                limit,
                |run| parts.push(self.split_piece(run)),
            );
        }
        let values = crate::heap::ArrayElements::from_slice(&parts);
        self.core.heap.alloc_array(crate::heap::ArrayObject::new(
            Self::empty_object(self.prototypes.array_proto),
            values,
        ))
    }

    /// The `@@split` protocol of `separator`: its method's result when the separator is an object
    /// with one, `None` for a primitive or a separator without the method (the general steps run).
    pub(super) fn split_by_protocol(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        separator: Value,
        limit: Option<Value>,
    ) -> Result<Option<Value>, JsError> {
        if !self.is_object_like(separator) {
            return Ok(None);
        }
        let symbol = self
            .well_known_symbols
            .get(WellKnownSymbol::Split)
            .ok_or_else(|| self.type_error(p, "RegExp split symbol is unavailable".into()))?;
        let method = self.string_protocol_method(p, separator, symbol)?;
        if method.is_undefined() || method.is_null() {
            return Ok(None);
        }
        if !self.is_function(method) {
            return Err(self.type_error(p, "String split method is not callable".into()));
        }
        self.call_protocol_method(
            p,
            method,
            separator,
            &[this, limit.unwrap_or(Value::UNDEFINED)],
        )
        .map(Some)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn string_match_or_search_native(
        &mut self,
        p: &ResidualProgram,
        native: Native,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let name = match native {
            Native::StringMatch => "match",
            Native::StringSearch => "search",
            _ => unreachable!("match/search dispatch owns only its two methods"),
        };
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            vm.require_object_coercible(p, this)?;
            let pattern = args.first().copied().unwrap_or(Value::UNDEFINED);
            let symbol = vm
                .well_known_symbols
                .named(name)
                .ok_or_else(|| vm.type_error(p, "RegExp method symbol is unavailable".into()))?;
            if vm.is_object_like(pattern) {
                let method = vm.string_protocol_method(p, pattern, symbol)?;
                if !method.is_undefined() && !method.is_null() {
                    if !vm.is_function(method) {
                        return Err(vm.type_error(p, "RegExp method is not callable".into()));
                    }
                    return vm.call_protocol_method(p, method, pattern, &[this]);
                }
            }
            vm.string_regexp_fallback(p, this, pattern, symbol, Value::UNDEFINED)
        })
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn string_match_all_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            vm.require_object_coercible(p, this)?;
            let pattern = args.first().copied().unwrap_or(Value::UNDEFINED);
            let symbol = vm
                .well_known_symbols
                .get(WellKnownSymbol::MatchAll)
                .ok_or_else(|| vm.type_error(p, "RegExp matchAll symbol is unavailable".into()))?;
            if vm.is_object_like(pattern) {
                if vm.regexp_is_regexp(p, pattern)? {
                    let atom = vm.intern_atom("flags");
                    let flags = vm.get_property(p, pattern, atom)?;
                    vm.require_object_coercible(p, flags)?;
                    let flags = vm.coerce_js_string(p, flags)?;
                    if !flags.host_string().contains(MATCH_ALL_FLAGS) {
                        return Err(vm.type_error(
                            p,
                            "String.prototype.matchAll requires a global RegExp".into(),
                        ));
                    }
                }
                let method = vm.string_protocol_method(p, pattern, symbol)?;
                if !method.is_undefined() && !method.is_null() {
                    if !vm.is_function(method) {
                        return Err(vm.type_error(p, "@@matchAll is not callable".into()));
                    }
                    return vm.call_protocol_method(p, method, pattern, &[this]);
                }
            }
            let flags = vm.core.heap.alloc_string(MATCH_ALL_FLAGS.into());
            vm.string_regexp_fallback(p, this, pattern, symbol, flags)
        })
    }

    pub(super) fn string_regexp_fallback(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        pattern: Value,
        symbol: Value,
        flags: Value,
    ) -> Result<Value, JsError> {
        self.with_call_roots([receiver, pattern, flags], |vm| {
            let input = vm.coerce_js_string(p, receiver)?;
            let input = vm.core.heap.alloc_string(input);
            vm.with_call_roots([input], |vm| {
                let matcher = vm.regexp_create(p, pattern, flags)?;
                vm.with_call_roots([matcher], |vm| {
                    let method = vm.get_index(p, matcher, symbol)?;
                    if !vm.is_function(method) {
                        return Err(vm.type_error(p, "RegExp method is not callable".into()));
                    }
                    vm.call_value(p, method, matcher, &[input])
                })
            })
        })
    }

    /// String.prototype.replace and replaceAll: the in-place string-pattern body
    /// (`replace_string_pattern`) first, which borrows the operands; a pattern that is not a flat
    /// string, a function replacement or a rope takes the general steps below.
    #[quench_macros::test_visible]
    pub(in crate::vm) fn string_replace_native(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        replace_all: bool,
    ) -> Result<Value, JsError> {
        let native = if replace_all {
            Native::StringReplaceAll
        } else {
            Native::StringReplace
        };
        if self.job_queue.declined_fast.take() != Some(native)
            && let Some(replaced) = self.replace_string_pattern(p, native, this, args)
        {
            return replaced;
        }
        self.with_call_roots(std::iter::once(this).chain(args.iter().copied()), |vm| {
            vm.string_replace_general(p, this, args, replace_all)
        })
    }

    /// The general steps of String.prototype.replace and replaceAll: the `@@replace` protocol of
    /// the pattern, else the replacement of the coerced search in the coerced input.
    fn string_replace_general(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        args: &[Value],
        replace_all: bool,
    ) -> Result<Value, JsError> {
        self.require_object_coercible(p, this)?;
        let search_value = args.first().copied().unwrap_or(Value::UNDEFINED);
        let replacement_value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
        if let Some(delegated) =
            self.replace_by_protocol(p, this, search_value, replacement_value, replace_all)?
        {
            return Ok(delegated);
        }
        let input = self.coerce_js_string(p, this)?;
        let search = self.coerce_js_string(p, search_value)?;
        let replacement = if self.is_function(replacement_value) {
            StringReplacement::Callable(replacement_value)
        } else {
            StringReplacement::Template(self.coerce_js_string(p, replacement_value)?)
        };
        // A template replacement is the string-pattern core's (`Vm::replace_units`), the one
        // body every caller shares; it answers `None` when nothing matches.
        let method = match replacement {
            StringReplacement::Template(template) => {
                let replaced = self.replace_units(p, &input, &search, &template, replace_all)?;
                return Ok(replaced.unwrap_or_else(|| self.core.heap.alloc_string(input)));
            }
            StringReplacement::Callable(method) => method,
        };
        self.replace_with_callback(p, &input, &search, method, replace_all)
    }

    /// The `@@replace` protocol of `search_value`: its method's result when it is an object with
    /// one, `None` for a primitive or a pattern without the method. `replaceAll` first requires
    /// a RegExp pattern to be global.
    pub(super) fn replace_by_protocol(
        &mut self,
        p: &ResidualProgram,
        this: Value,
        search_value: Value,
        replacement_value: Value,
        replace_all: bool,
    ) -> Result<Option<Value>, JsError> {
        if !self.is_object_like(search_value) {
            return Ok(None);
        }
        if replace_all && self.regexp_is_regexp(p, search_value)? {
            self.require_global_regexp(p, search_value)?;
        }
        let symbol = self
            .well_known_symbols
            .get(WellKnownSymbol::Replace)
            .ok_or_else(|| self.type_error(p, "RegExp replace symbol is unavailable".into()))?;
        let method = self.string_protocol_method(p, search_value, symbol)?;
        if method.is_undefined() || method.is_null() {
            return Ok(None);
        }
        if !self.is_function(method) {
            return Err(self.type_error(p, "String replace method is not callable".into()));
        }
        self.call_protocol_method(p, method, search_value, &[this, replacement_value])
            .map(Some)
    }

    /// `replaceAll`'s check of a RegExp pattern: its `flags` must hold `g`.
    pub(super) fn require_global_regexp(
        &mut self,
        p: &ResidualProgram,
        regexp: Value,
    ) -> Result<(), JsError> {
        let atom = self.intern_atom("flags");
        let flags = self.get_property(p, regexp, atom)?;
        self.require_object_coercible(p, flags)?;
        let flags = self.coerce_js_string(p, flags)?;
        if flags.host_string().contains(MATCH_ALL_FLAGS) {
            return Ok(());
        }
        Err(self.type_error(
            p,
            "String.prototype.replaceAll requires a global RegExp".into(),
        ))
    }

    /// The replacement of each match of `search` in `input` by `method`'s result (coerced to a
    /// string): every match for `replaceAll`, else the first. The matches are those of
    /// `string_replace::match_starts`, found in the immutable `input` and `search`, which the
    /// callbacks cannot change. A pattern with no match answers `input` itself, unchanged.
    pub(super) fn replace_with_callback(
        &mut self,
        p: &ResidualProgram,
        input: &JsString,
        search: &JsString,
        method: Value,
        replace_all: bool,
    ) -> Result<Value, JsError> {
        let mut starts = string_replace::match_starts(input.units(), search.units(), replace_all);
        let Some(first) = starts.next() else {
            return Ok(self.core.heap.alloc_string(input.clone()));
        };
        let callback_inputs = [
            self.core.heap.alloc_string(search.clone()),
            self.core.heap.alloc_string(input.clone()),
        ];
        self.with_call_roots(callback_inputs, |vm| {
            let matches = std::iter::once(first).chain(starts);
            vm.replace_matches_by_callback(p, input, search, matches, method, callback_inputs)
        })
    }

    /// The output of `replace_with_callback`: each gap of `input` copied, each of `matches`
    /// replaced by `method`'s result for the rooted `[matched, whole]` and the match index.
    fn replace_matches_by_callback(
        &mut self,
        p: &ResidualProgram,
        input: &JsString,
        search: &JsString,
        matches: impl Iterator<Item = usize>,
        method: Value,
        [matched, whole]: [Value; 2],
    ) -> Result<Value, JsError> {
        let search_length = search.units().len();
        let mut output = super::super::wtf16::JsStringBuilder::default();
        string_replace::walk_matches(
            input.units().len(),
            matches,
            |&index| index..index + search_length,
            |piece| -> Result<(), JsError> {
                match piece {
                    Piece::Gap(gap) => {
                        output.append_slice(input, gap);
                        Ok(())
                    }
                    Piece::Match(index) => {
                        let value = self.call_value(
                            p,
                            method,
                            Value::UNDEFINED,
                            &[matched, Value::number(index as f64), whole],
                        )?;
                        let text = self.coerce_js_string(p, value)?;
                        output.append(&text);
                        Ok(())
                    }
                }
            },
        )?;
        let output = self.string_build_result(p, output.finish())?;
        Ok(self.core.heap.alloc_string(output))
    }
}
