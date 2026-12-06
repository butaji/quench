//! RegExp builtins: construction.

use super::*;

impl Vm {
    /// The compiled matcher for `source` and `flags`, shared by every RegExp created from them.
    /// Matching never re-enters JavaScript, so sharing the matcher's capture workspace is safe.
    pub(in crate::vm) fn cached_regexp_matcher(
        &mut self,
        source: &JsString,
        flags: &str,
        pattern: PatternValidity,
    ) -> Result<Rc<quench_regexp::Regex>, JsError> {
        if let Some(matcher) = self.string_state.regexp_matchers.find(source, flags) {
            return Ok(matcher);
        }
        let matcher = Rc::new(Self::compile_regexp(source, flags, pattern)?);
        self.string_state
            .regexp_matchers
            .insert(source, flags, Rc::clone(&matcher));
        Ok(matcher)
    }

    pub(super) fn require_regexp_constructor_receiver(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
    ) -> Result<(), JsError> {
        if self.same_value(receiver, self.regexp_intrinsic_constructor()) {
            Ok(())
        } else {
            Err(self.type_error(
                p,
                "RegExp legacy accessor called on incompatible receiver".into(),
            ))
        }
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn construct_regexp_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
        new_target: Option<Value>,
    ) -> Result<Value, JsError> {
        self.with_call_roots(args.iter().copied().chain(new_target), |vm| {
            let pattern_value = args.first().copied().unwrap_or(Value::UNDEFINED);
            let flags_value = args.get(1).copied().unwrap_or(Value::UNDEFINED);
            let pattern_is_regexp = vm.regexp_is_regexp(p, pattern_value)?;
            let flags_omitted = flags_value.is_undefined();
            if new_target.is_none() && flags_omitted && pattern_is_regexp {
                let constructor_atom = vm.intern_atom("constructor");
                let constructor = vm.get_property(p, pattern_value, constructor_atom)?;
                let intrinsic = vm.regexp_intrinsic_constructor();
                if vm.same_value(constructor, intrinsic) {
                    return Ok(pattern_value);
                }
            }
            let input =
                vm.regexp_constructor_input(p, pattern_value, flags_value, pattern_is_regexp)?;
            let prototype = vm.regexp_constructor_prototype(p, new_target)?;
            vm.call_stack.active_call_roots.push(prototype);
            let (pattern, flags) = vm.regexp_constructor_strings(p, input, flags_value)?;
            let legacy_constructor = vm.regexp_constructor_legacy_owner(new_target);
            vm.regexp_from_source(prototype, pattern, flags, legacy_constructor)
        })
    }

    /// The input a RegExp constructor reads from `pattern_value` and `flags_value`: the internal
    /// source of a RegExp pattern, else the source and flags values, read as the spec reads them.
    fn regexp_constructor_input(
        &mut self,
        p: &ResidualProgram,
        pattern_value: Value,
        flags_value: Value,
        pattern_is_regexp: bool,
    ) -> Result<RegExpConstructorInput, JsError> {
        let flags_omitted = flags_value.is_undefined();
        if let Some(Cell::RegExp { meta, .. }) = self.core.heap.get(pattern_value) {
            return Ok(RegExpConstructorInput::Internal {
                source: meta.source.clone(),
                original_flags: flags_omitted.then(|| meta.flags.text()),
            });
        }
        let source = if pattern_is_regexp {
            let source_atom = self.intern_atom("source");
            self.get_property(p, pattern_value, source_atom)?
        } else {
            pattern_value
        };
        self.call_stack.active_call_roots.push(source);
        let flags = if flags_omitted && pattern_is_regexp {
            let flags_atom = self.intern_atom("flags");
            self.get_property(p, pattern_value, flags_atom)?
        } else {
            flags_value
        };
        self.call_stack.active_call_roots.push(flags);
        Ok(RegExpConstructorInput::Observable { source, flags })
    }

    /// The prototype of the object a RegExp constructor makes: from `new_target`, else the
    /// realm's RegExp prototype.
    fn regexp_constructor_prototype(
        &mut self,
        p: &ResidualProgram,
        new_target: Option<Value>,
    ) -> Result<Value, JsError> {
        match new_target {
            Some(new_target) => self.regexp_prototype_from_new_target(p, new_target),
            None => Ok(self
                .realm
                .intrinsics
                .regexp_intrinsics
                .get(&self.core.realm.globals)
                .expect("RegExp intrinsics are installed for the active realm")
                .prototype),
        }
    }

    /// The pattern source and flags text a RegExp constructor compiles: the internal ones when
    /// the input has them, else converted from the observed values.
    fn regexp_constructor_strings(
        &mut self,
        p: &ResidualProgram,
        input: RegExpConstructorInput,
        flags_value: Value,
    ) -> Result<(JsString, String), JsError> {
        match input {
            RegExpConstructorInput::Internal {
                source,
                original_flags,
            } => {
                let flags = if let Some(flags) = original_flags {
                    flags
                } else {
                    self.to_string(p, flags_value)?
                };
                Ok((source, flags))
            }
            RegExpConstructorInput::Observable { source, flags } => {
                self.regexp_initialization_strings(p, source, flags)
            }
        }
    }

    /// The legacy statics owner of a RegExp a constructor makes: enabled for the intrinsic
    /// constructor, disabled for a subclass's.
    fn regexp_constructor_legacy_owner(
        &mut self,
        new_target: Option<Value>,
    ) -> crate::heap::RegExpLegacyOwner {
        let intrinsic = self.regexp_intrinsic_constructor();
        if new_target.is_none_or(|target| self.same_value(target, intrinsic)) {
            crate::heap::RegExpLegacyOwner::Enabled(intrinsic)
        } else {
            crate::heap::RegExpLegacyOwner::Disabled(intrinsic)
        }
    }

    pub(in crate::vm) fn regexp_create(
        &mut self,
        p: &ResidualProgram,
        pattern: Value,
        flags: Value,
    ) -> Result<Value, JsError> {
        let prototype = self
            .realm
            .intrinsics
            .regexp_intrinsics
            .get(&self.core.realm.globals)
            .expect("RegExp intrinsics are installed for the active realm")
            .prototype;
        let (source, flags) = self.regexp_initialization_strings(p, pattern, flags)?;
        self.regexp_from_source(
            prototype,
            source,
            flags,
            crate::heap::RegExpLegacyOwner::Enabled(self.regexp_intrinsic_constructor()),
        )
    }

    pub(super) fn regexp_initialization_strings(
        &mut self,
        p: &ResidualProgram,
        pattern: Value,
        flags: Value,
    ) -> Result<(JsString, String), JsError> {
        self.with_call_roots([pattern, flags], |vm| {
            let source = if pattern.is_undefined() {
                JsString::from_str("")
            } else {
                vm.coerce_js_string(p, pattern)?
            };
            let flags = if flags.is_undefined() {
                String::new()
            } else {
                vm.to_string(p, flags)?
            };
            Ok((source, flags))
        })
    }

    pub(in crate::vm) fn regexp_from_source(
        &mut self,
        prototype: Value,
        source: JsString,
        flags: String,
        legacy_constructor: crate::heap::RegExpLegacyOwner,
    ) -> Result<Value, JsError> {
        let matcher = self.cached_regexp_matcher(&source, &flags, PatternValidity::Unchecked)?;
        let flags = RegExpFlags::validated(&flags);
        self.regexp_from_matcher(prototype, source, flags, matcher, legacy_constructor)
    }

    pub(in crate::vm) fn regexp_from_matcher(
        &mut self,
        prototype: Value,
        source: JsString,
        flags: RegExpFlags,
        matcher: Rc<quench_regexp::Regex>,
        legacy_constructor: crate::heap::RegExpLegacyOwner,
    ) -> Result<Value, JsError> {
        let matcher = crate::heap::RegExpMatcher::compiled(matcher);
        let meta = Rc::new(crate::heap::RegExpMeta {
            source,
            flags,
            legacy_constructor,
            matcher,
        });
        self.regexp_from_meta(prototype, meta)
    }

    /// The header of a new RegExp object of `prototype` once one was recorded: another
    /// prototype's (another realm's) shares its shape.
    #[inline(always)]
    pub(super) fn regexp_object_header(
        &mut self,
        prototype: Value,
    ) -> Option<crate::heap::InlineObjectHeader> {
        let (derived_for, header) = self.string_state.regexp_object_header?;
        if derived_for == prototype {
            return Some(header);
        }
        let header = crate::heap::InlineObjectHeader::of(prototype, header.shape());
        self.string_state.regexp_object_header = Some((prototype, header));
        Some(header)
    }

    /// A new RegExp object of `prototype` with the record `meta`.
    pub(in crate::vm) fn regexp_from_meta(
        &mut self,
        prototype: Value,
        meta: Rc<crate::heap::RegExpMeta>,
    ) -> Result<Value, JsError> {
        // Every new RegExp object has the same header (`regexp_object_header`), so it is built
        // whole in one allocation: the shape its own `lastIndex` gives it, holding 0.
        const _: () = assert!(crate::value_vec::INLINE_PROPERTY_COUNT == 2);
        let last_index = [Value::number(0.0), Value::UNDEFINED];
        if let Some(header) = self.regexp_object_header(prototype)
            && let Some(object) = Object::from_inline_header(header, last_index)
        {
            return Ok(self.core.heap.alloc_regexp(object, meta));
        }
        let empty = Self::empty_object(prototype);
        let source = empty.shape();
        let object = self.core.heap.alloc_regexp(empty, meta);
        let last_index_atom = self.intern_atom("lastIndex");
        let attributes = PropertyAttributes {
            writable: true,
            enumerable: false,
            configurable: false,
            accessor: false,
            getter: None,
            setter: None,
        };
        self.set_property_with_attributes(object, last_index_atom, Value::number(0.0), attributes)?;
        if let Some(target) = self.object_data(object).map(Object::shape)
            && !self.shape_is_dictionary(source)
            && !self.shape_is_dictionary(target)
        {
            self.string_state.regexp_object_header = Some((
                prototype,
                crate::heap::InlineObjectHeader::of(prototype, target),
            ));
        }
        Ok(object)
    }

    #[quench_macros::test_visible]
    pub(in crate::vm) fn regexp_compile_native(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.with_call_roots(
            std::iter::once(receiver).chain(args.iter().copied()),
            |vm| {
                let Some(Cell::RegExp { .. }) = vm.core.heap.get(receiver) else {
                    return Err(vm.type_error(
                        p,
                        "RegExp.prototype.compile called on incompatible receiver".into(),
                    ));
                };
                if !vm.regexp_compile_enabled(receiver) {
                    return Err(vm.type_error(
                        p,
                        "RegExp.prototype.compile called on incompatible receiver".into(),
                    ));
                }
                let pattern = args.first().copied().unwrap_or(Value::UNDEFINED);
                let flags = args.get(1).copied().unwrap_or(Value::UNDEFINED);
                let (source, flags) = vm.regexp_compile_strings(p, pattern, flags)?;
                vm.regexp_store_compiled(p, receiver, source, flags)
            },
        )
    }

    /// Whether the RegExp `receiver` has the legacy statics enabled for this realm's RegExp
    /// constructor, which a `compile` needs.
    fn regexp_compile_enabled(&mut self, receiver: Value) -> bool {
        let owner = match self.core.heap.get(receiver) {
            Some(Cell::RegExp { meta, .. }) => match &meta.legacy_constructor {
                crate::heap::RegExpLegacyOwner::Enabled(owner) => *owner,
                _ => return false,
            },
            _ => return false,
        };
        let intrinsic = self.regexp_intrinsic_constructor();
        self.same_value(owner, intrinsic)
    }

    /// The source and flags text a `compile` stores: a RegExp pattern's own, or those of the
    /// pattern and flags values.
    fn regexp_compile_strings(
        &mut self,
        p: &ResidualProgram,
        pattern: Value,
        flags: Value,
    ) -> Result<(JsString, String), JsError> {
        if let Some(Cell::RegExp { meta, .. }) = self.core.heap.get(pattern) {
            if !flags.is_undefined() {
                return Err(self.type_error(
                    p,
                    "flags cannot be supplied when pattern is a RegExp".into(),
                ));
            }
            return Ok((meta.source.clone(), meta.flags.text()));
        }
        self.regexp_initialization_strings(p, pattern, flags)
    }

    /// Compiles `source` and `flags` for the RegExp `receiver` and stores them, with a zero
    /// `lastIndex`; a syntax error is the result of the call.
    fn regexp_store_compiled(
        &mut self,
        p: &ResidualProgram,
        receiver: Value,
        source: JsString,
        flags: String,
    ) -> Result<Value, JsError> {
        let matcher = match self.cached_regexp_matcher(&source, &flags, PatternValidity::Unchecked)
        {
            Ok(matcher) => matcher,
            Err(error) => {
                let message = error.to_string();
                let message = message.strip_prefix("SyntaxError: ").unwrap_or(&message);
                return self
                    .syntax_error_result(p, message)
                    .map(|_| Value::UNDEFINED);
            }
        };
        let Some(Cell::RegExp { meta, .. }) = self.core.heap.get_mut(receiver) else {
            unreachable!("RegExp receiver slot was validated before compilation")
        };
        // The record may be a literal site's, shared with its other objects.
        let meta = Rc::make_mut(meta);
        meta.source = source;
        meta.flags = RegExpFlags::validated(&flags);
        meta.matcher = crate::heap::RegExpMatcher::compiled(matcher);
        let last_index = self.intern_atom("lastIndex");
        self.set_property_with_program_mode(p, receiver, last_index, Value::number(0.0), true)?;
        Ok(receiver)
    }

    /// `meta`'s matcher, compiled now if it has none (`RegExpMatcher`): the pattern compiled
    /// when the record was first made, so it compiles again.
    pub(in crate::vm) fn regexp_matcher(
        meta: &crate::heap::RegExpMeta,
    ) -> Result<Rc<quench_regexp::Regex>, JsError> {
        if let Some(matcher) = meta.matcher.0.get() {
            return Ok(Rc::clone(matcher));
        }
        let matcher =
            match LAZY_MATCHERS.with_borrow(|matchers| matchers.find(&meta.source, meta.flags)) {
                Some(matcher) => matcher,
                None => {
                    let matcher = Rc::new(Self::compile_regexp(
                        &meta.source,
                        &meta.flags.text(),
                        PatternValidity::EarlyChecked,
                    )?);
                    LAZY_MATCHERS.with_borrow_mut(|matchers| {
                        matchers.insert(&meta.source, meta.flags, &matcher)
                    });
                    matcher
                }
            };
        Ok(Rc::clone(meta.matcher.0.get_or_init(|| matcher)))
    }

    /// The matchers of `program`'s RegExp literals, compiled as a VM compiles them (`compile_regexp`),
    /// for an ahead image's native searches (`aot_image::regexps`); a literal that does not compile has none.
    pub fn regexp_literal_matchers(program: &ResidualProgram) -> Vec<quench_regexp::Regex> {
        let text = |index: u32| match program.constants.get(index as usize)? {
            Constant::String(text) => Some(Rc::clone(text)),
            _ => None,
        };
        program
            .regexp_literal_sites
            .iter()
            .filter_map(|site| {
                let (source, flags) = (text(site.pattern_constant)?, text(site.flags_constant)?);
                Self::compile_regexp(
                    &JsString::from(&*source),
                    &flags,
                    PatternValidity::EarlyChecked,
                )
                .ok()
            })
            .collect()
    }

    pub(in crate::vm) fn compile_regexp(
        source: &JsString,
        flags: &str,
        pattern: PatternValidity,
    ) -> Result<quench_regexp::Regex, JsError> {
        quench_regexp::validate_flags(flags)
            .map_err(|error| JsError(format!("SyntaxError: {error}").into()))?;
        let parser_source =
            regexp_parser_source(source, flags.contains('u') || flags.contains('v'))?;
        // The matcher's compilation parses the pattern with the checks
        // `validate_property_escapes` would parse it for.
        if pattern == PatternValidity::Unchecked {
            crate::compile::regexp::validate_pattern_text(&parser_source, flags)
                .map_err(|error| JsError(format!("SyntaxError: {error}").into()))?;
        }
        let regex = catch_unwind(AssertUnwindSafe(|| {
            quench_regexp::Regex::with_flags(&parser_source, quench_regexp::Flags::from(flags))
        }))
        .map_err(|_| JsError("SyntaxError: invalid regular expression".into()))?
        .map_err(|error| {
            JsError(format!("SyntaxError: invalid regular expression: {error}").into())
        })?;
        Ok(regex)
    }
}
