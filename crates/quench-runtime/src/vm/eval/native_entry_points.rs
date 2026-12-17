//! Script evaluation: native entry points.

use super::*;

impl Vm {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn require_source_compilation(
        &mut self,
        p: &ResidualProgram,
    ) -> Result<(), JsError> {
        if crate::compile::source_routes::routes().is_none() {
            // A binary whose program makes no code links no source frontend (`source_routes`):
            // code generation from strings is disallowed, as under Node's
            // `--disallow-code-generation-from-strings`.
            let message = "Code generation from strings disallowed for this context";
            let text = self.heap.alloc_string(JsString::from_text(message));
            let error = self
                .construct_error_native(p, Native::EvalError, &[text])
                .unwrap_or(Value::UNDEFINED);
            return Err(JsError::thrown(error, message.into()));
        }
        if self.execution.interprets() {
            Ok(())
        } else {
            self.record_native_execution_rejection();
            Err(self.expected_error(p, Expected::NativeGuestCodeRequiredSourceCompilationIsUnavailable))
        }
    }

    pub(in crate::vm) fn eval_script_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.in_native_env_realm(|vm| vm.eval_script_native_in_realm(p, args))
    }

    /// Runs `body` in the realm of the active native environment, when it has one, and
    /// switches back after.
    pub(super) fn in_native_env_realm(
        &mut self,
        body: impl FnOnce(&mut Self) -> Result<Value, JsError>,
    ) -> Result<Value, JsError> {
        let previous_global = self
            .active_native_env()
            .filter(|global| self.object_data(*global).is_some())
            .map(|global| self.switch_realm_global(global));
        let result = body(self);
        if let Some(previous_global) = previous_global {
            self.switch_realm_global(previous_global);
        }
        result
    }

    pub(in crate::vm) fn eval_script_native_in_realm(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        let source = self.to_string(p, source)?;
        let source_name = format!("<evalScript:{}>", self.programs.len());
        self.eval_script_source(p, &source, &source_name)
    }

    pub(in crate::vm) fn eval_native(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        self.in_native_env_realm(|vm| vm.eval_native_in_realm(p, args))
    }

    pub(super) fn eval_native_in_realm(
        &mut self,
        p: &ResidualProgram,
        args: &[Value],
    ) -> Result<Value, JsError> {
        let source = args.first().copied().unwrap_or(Value::UNDEFINED);
        let Some(source_text) = self
            .heap
            .unflattened_ascii_rope_js_string(source)
            .or_else(|| self.heap.string(source))
        else {
            return Ok(source);
        };
        self.require_source_compilation(p)?;
        if let Some(hash) = source_text.ascii_rope_text_hash() {
            return self.eval_ascii_rope(p, source, &source_text, hash);
        }
        // An ASCII rope compiles from a copy the string does not keep: its program keeps the
        // rope (`SourceText::Rope`), whose pieces other strings share.
        let unkept = source_text
            .is_unflattened_ascii_rope()
            .then(|| source_text.flat_unkept().into_owned());
        let unkept_text = unkept
            .as_ref()
            .and_then(crate::vm::wtf16::FlatUnits::ascii_str);
        if let Some(result) = self.regexp_literal_of_source(p, &source_text, unkept_text) {
            return result;
        }
        if let Some(units) = &unkept {
            // Hash the copy in hand: hashing the string would make the rope flat for good.
            self.heap
                .remember_string_hash(source, units.view().text_hash());
        }
        let cache_source = Some(eval_source::EvalSource::of(
            &self.heap,
            source,
            &source_text,
        ));
        self.eval_native_text(p, source, &source_text, unkept_text, cache_source)
    }

    fn eval_ascii_rope(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        source_text: &JsString,
        hash: crate::vm::wtf16::TextHash,
    ) -> Result<Value, JsError> {
        self.heap.remember_string_hash(source, hash);
        let cache_source = eval_source::EvalSource::of(&self.heap, source, source_text);
        if !self.eval.direct
            && !self.host.allows_natives_syntax()
            && let Some(program) = self.programs.cached_global_eval(&cache_source)
        {
            return self.run_global_eval_program(p, program);
        }
        let unkept = source_text.flat_unkept().into_owned();
        let unkept_text = unkept.ascii_str();
        if let Some(result) = self.regexp_literal_of_source(p, source_text, unkept_text) {
            return result;
        }
        self.eval_native_text(p, source, source_text, unkept_text, Some(cache_source))
    }

    /// The RegExp that the string `source_text` evaluates to when it is one regular expression
    /// literal; `None` otherwise.
    fn regexp_literal_of_source(
        &mut self,
        p: &ResidualProgram,
        source_text: &JsString,
        unkept_text: Option<&str>,
    ) -> Option<Result<Value, JsError>> {
        let literal = crate::Engine::eval_single_regexp_literal(
            unkept_text.unwrap_or_else(|| source_text.host_string()),
        )?;
        let text = source_text.host_string();
        let start = text[..literal.span.start].encode_utf16().count() + 1;
        let end = text[..literal.span.end].encode_utf16().count() - literal.flags.len() - 1;
        let units = source_text.units().wide();
        let pattern_units = &units[start..end];
        let flag_units = literal.flags.encode_utf16().collect::<Vec<_>>();
        if let (Ok(pattern), Ok(flags)) = (
            String::from_utf16(pattern_units),
            String::from_utf16(&flag_units),
        ) && let Ok(flags) = quench_regexp::RegExpFlags::parse(&flags)
            && quench_regexp::validate_property_escapes(&pattern, flags)
                .is_err_and(|error| error == quench_regexp::RegExpError::StackExhausted)
        {
            return Some(Err(self.stack_exhaustion_error()));
        }
        let pattern = self.heap.alloc_string(JsString::from_units(pattern_units));
        let flags = self.heap.alloc_string(JsString::from_units(&flag_units));
        Some(self.construct_regexp_native(p, &[pattern, flags], None))
    }

    /// Compiles and runs the eval of the text of `source_text`, the ASCII copy `unkept_text`
    /// when there is one, inheriting the strictness of its caller.
    fn eval_native_text(
        &mut self,
        p: &ResidualProgram,
        source: Value,
        source_text: &JsString,
        unkept_text: Option<&str>,
        cache_source: Option<eval_source::EvalSource>,
    ) -> Result<Value, JsError> {
        let host_text = unkept_text.unwrap_or_else(|| source_text.host_string());
        let text = if self.host.allows_natives_syntax() {
            strip_v8_optimization_intrinsics(host_text)
        } else {
            std::borrow::Cow::Borrowed(host_text)
        };
        let text = text.as_ref();
        let inherited_strict = self.eval.direct
            && (self.in_class_initializer(p)
                || self
                    .eval_caller_function(p)
                    .is_some_and(|function| function.strict));
        self.validate_eval_arguments_context(p, text)?;
        if only_trivia(text) {
            return Ok(Value::UNDEFINED);
        }
        let source_name = format!("<Eval:{}>", self.programs.len());
        self.eval_global_script_with_cache(
            p,
            text,
            inherited_strict,
            &source_name,
            cache_source,
            eval_source::shared_text(source, source_text, text),
        )
    }
}
