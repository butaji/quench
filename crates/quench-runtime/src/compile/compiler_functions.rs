use super::*;

impl<'a> Compiler<'a> {
    /// A function declaration or expression, compiled from its syntax and `context`, which
    /// is all a replay of it needs besides the program.
    pub(super) fn compile_plain_function(
        &mut self,
        function: &oxc_ast::ast::Function<'_>,
        mut context: replay::PlainFunctionContext,
    ) -> u32 {
        self.take_outer(function.span.start, |scopes, strict| {
            (context.scopes, context.inherited_strict, context.with_depth) = (scopes, strict, 0)
        });
        // A released body holds its stand-in wherever the function is compiled, and a node
        // may be compiled more than once (the right operand of `??`); the function parsed
        // again holds its own statements.
        if let Some(body) = &function.body
            && lazy_bodies::is_stand_in(body)
        {
            return self.compile_released_function(function, body.span.start, context);
        }
        context.scopes = self.recorded_scopes(context.scopes);
        let entry = self.cursors();
        let private_names = (self.private_name_references, self.private_name_ids.len());
        let params = FunctionCompiler::params_from_formals(&function.params, self);
        // A named function expression binds its name in its own scope; a body that cannot
        // observe the binding needs none, and runs without a frame where nothing else needs
        // one (`CallPlan::registers_only`).
        let name_binding = self.expression_name_binding(function, context.expression);
        let id = self.compile_function(
            plain_function_name(function, &context),
            &params,
            FunctionBody::Statements(plain_body_statements(function)),
            &context.scopes,
            Some(context.parent),
            self.plain_function_options(function, &context, name_binding),
        );
        #[cfg(feature = "verify-replay")]
        self.verify_predicted_captures(id, function.span.start, &context.scopes);
        self.record_plain_function(id, entry, private_names, context);
        id
    }

    /// The scopes a replayable source's functions record their captures through.
    fn recorded_scopes(&self, scopes: capture_scope::ScopeChain) -> capture_scope::ScopeChain {
        if self.replays.replayable_source {
            scopes.recording()
        } else {
            scopes
        }
    }

    /// Records a plain function's replay call once its code is compiled.
    fn record_plain_function(
        &mut self,
        id: u32,
        entry: replay::TableCursors,
        private_names: (u64, usize),
        mut context: replay::PlainFunctionContext,
    ) {
        context.scopes = context.scopes.into_memo();
        self.record_replay_call(id, entry, private_names, replay::ReplayCall::Plain(context));
    }

    /// The name a named function expression binds in its own scope, when its body can observe
    /// the binding. A body that cannot observe it needs none, and runs without a frame where
    /// nothing else needs one (`CallPlan::registers_only`).
    pub(super) fn expression_name_binding(
        &mut self,
        function: &oxc_ast::ast::Function<'_>,
        expression: bool,
    ) -> Option<Atom> {
        let body = function
            .body
            .as_ref()
            .map_or(&[][..], |body| body.statements.as_slice());
        if !expression {
            return None;
        }
        function
            .id
            .as_ref()
            .filter(|id| early::function_may_reference(&function.params, body, id.name.as_str()))
            .map(|id| self.atom(id.name.as_str()))
    }

    /// The compilation options of a plain function declaration or expression.
    pub(super) fn plain_function_options<'f>(
        &self,
        function: &'f oxc_ast::ast::Function<'_>,
        context: &replay::PlainFunctionContext,
        name_binding: Option<Atom>,
    ) -> FunctionOptions<'f> {
        FunctionOptions {
            source_span: self.source_span(function.span),
            defaults: Some(&function.params),
            name_binding,
            async_function: function.r#async,
            generator: function.generator,
            with_depth: context.with_depth,
            strict: Self::function_is_strict(context.inherited_strict, function),
            prototype_unobservable: context.prototype_unobservable,
            ..FunctionOptions::default()
        }
    }

    /// A function whose body was parsed lazily, compiled from its source parsed again alone
    /// (`lazy_bodies`). A body that fails an early check alone fails the compilation, which
    /// then compiles the program eagerly; until then its stand-in compiles in its place.
    pub(super) fn compile_lazy_function(
        &mut self,
        function: &oxc_ast::ast::Function<'_>,
        context: replay::PlainFunctionContext,
    ) -> u32 {
        if self.replays.replay_target.is_none()
            && (self.lazy.streamed.contains(&function.span.start)
                || self.lazy.stream_candidates.contains(&function.span.start)
                    && self.body_streams(function, &context))
            && let Some(id) = self.compile_streamed_function(function, &context)
        {
            return id;
        }
        let snippet = &self.text[function.span.start as usize..function.span.end as usize];
        let (text, offset) = lazy_bodies::text_alone(
            (self.leading_doc(function.span.start), snippet),
            replay::plain_function_wrapper(&context),
            context.inherited_strict,
            self.source_type,
        );
        let mut allocator = self
            .lazy
            .lazy_arenas
            .pop()
            .unwrap_or_else(|| lazy_bodies::arena(&text));
        let id = self.compile_parsed_again(&allocator, &text, offset, function, context);
        lazy_bodies::release_after(&mut allocator);
        self.lazy.lazy_arenas.push(allocator);
        id
    }

    /// `compile_lazy_function` of a function whose body streams (`statement_stream`): its
    /// text with an empty body parsed again, and its body compiled from its text a run of
    /// statements at a time; None where the text with an empty body does not parse alone.
    /// Whether the body of `function`, a stream candidate checked without its tree, streams.
    /// The run a chunk compiles of a streamed function after its first: the function at
    /// `span`, compiled with its header alone, takes its body from where the run starts.
    pub(super) fn later_run(
        &self,
        parent: Option<u32>,
        span: Option<crate::bytecode::SourceSpan>,
    ) -> Option<statement_stream::StreamedBody> {
        let run = self.lazy.stream_run?;
        let (from, body) = run.from?;
        (parent.is_some() && span?.start == run.start).then(|| {
            run.found.set(Some((body, None)));
            statement_stream::StreamedBody {
                start: from,
                end: body.close,
                strict: body.strict,
                one_run: true,
            }
        })
    }

    /// Where the run after the one a chunk compiled starts, if any.
    pub(super) fn found_next_run(&self, next: Option<u32>) {
        if let Some(run) = self.lazy.stream_run
            && let Some((body, _)) = run.found.get()
        {
            run.found.set(Some((body, next)));
        }
    }

    pub(super) fn body_streams(
        &self,
        function: &oxc_ast::ast::Function<'_>,
        context: &replay::PlainFunctionContext,
    ) -> bool {
        let Some(body) = function.body.as_ref().map(|body| body.span) else {
            return false;
        };
        statement_stream::body_streams(
            self.text,
            self.source_type,
            statement_stream::StreamedBody {
                start: body.start + 1,
                end: body.end - 1,
                strict: context.inherited_strict,
                one_run: false,
            },
        )
    }

    pub(super) fn compile_streamed_function(
        &mut self,
        function: &oxc_ast::ast::Function<'_>,
        context: &replay::PlainFunctionContext,
    ) -> Option<u32> {
        let body = function.body.as_ref()?.span;
        let strict = context.inherited_strict;
        let header = format!(
            "{}{{}}",
            &self.text[function.span.start as usize..body.start as usize]
        );
        let (text, offset) = lazy_bodies::text_alone(
            (self.leading_doc(function.span.start), &header),
            replay::plain_function_wrapper(context),
            strict,
            self.source_type,
        );
        let allocator = Allocator::default();
        let mut reparsed = lazy_bodies::reparse(
            &allocator,
            &text,
            offset,
            function.span.start.wrapping_sub(offset),
            self.source_type,
            lazy_bodies::Nesting::Recorded(&FxHashSet::default()),
            self.body_type_names(),
        )
        .ok()?;
        let again = reparsed
            .function_mut()
            .filter(|again| again.span.start == function.span.start)?;
        again.span.end = function.span.end;
        again.body.as_mut()?.span = body;
        self.stream_body(function.span.start, body, strict);
        let again = reparsed.function().expect("checked above");
        Some(self.compile_plain_function(again, context.clone()))
    }

    /// Streams the body `body` of the function starting at `start`. Its run is the stream's one
    /// run when the stream's own run is that function's whole body (`stream_run`).
    pub(super) fn stream_body(&mut self, start: u32, body: Span, strict: bool) {
        let one_run = self
            .lazy
            .stream_run
            .is_some_and(|run| run.start == start && run.from.is_none());
        if one_run && let Some(run) = self.lazy.stream_run {
            run.found.set(Some((
                statement_stream::StreamedRun {
                    open: body.start,
                    close: body.end - 1,
                    strict,
                },
                None,
            )));
        }
        self.lazy.body_stream = Some(statement_stream::StreamedBody {
            start: body.start + 1,
            end: body.end - 1,
            strict,
            one_run,
        });
    }

    /// `compile_lazy_function`, with `text` (the function's source at `offset`, wrapped)
    /// parsed in `allocator`.
    pub(super) fn compile_parsed_again(
        &mut self,
        allocator: &Allocator,
        text: &str,
        offset: u32,
        function: &oxc_ast::ast::Function<'_>,
        context: replay::PlainFunctionContext,
    ) -> u32 {
        let (source_type, saved_names, nesting) = self.reparse_nesting();
        let Some(mut reparsed) = (match lazy_bodies::reparse(
            allocator,
            text,
            offset,
            function.span.start.wrapping_sub(offset),
            source_type,
            nesting,
            saved_names,
        ) {
            Ok(reparsed)
                if reparsed
                    .function()
                    .is_some_and(|again| again.span == function.span) =>
            {
                Some(reparsed)
            }
            Ok(_) | Err(lazy_bodies::ReparseFailure::Diagnostics) => None,
            Err(lazy_bodies::ReparseFailure::StackExhausted) => {
                self.errors.push(Diagnostic::stack_exhausted(self.source));
                return self.compile_plain_function(function, context);
            }
        }) else {
            self.reject(function.span, LAZY_FUNCTION_BODY_NOT_ALONE);
            return self.compile_plain_function(function, context);
        };
        let names = self.admit_body_declarations(&mut reparsed.declared);
        let again = reparsed.function().expect("checked above");
        self.with_type_names(names, |this| this.compile_plain_function(again, context))
    }

    /// Admits a lazily parsed body's declarations, which were admitted with the program's names:
    /// they join the program's declared environment at their positions, and the names they were
    /// admitted with are those the body's annotations resolve against.
    pub(super) fn admit_body_declarations(
        &mut self,
        declared: &mut crate::bytecode::DeclaredTypes,
    ) -> Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>> {
        let names = declared.type_names.clone();
        self.script.declared_types.append(std::mem::take(declared));
        #[cfg(test)]
        REPARSED_BODIES.with(|count| count.set(count.get() + 1));
        names
    }

    /// The source type, type names and nesting a lazily parsed body is parsed again with: the
    /// nesting is a replay's recorded starts, or a load's free names.
    pub(super) fn reparse_nesting(
        &mut self,
    ) -> (
        SourceType,
        Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>>,
        lazy_bodies::Nesting<'_>,
    ) {
        let source_type = self.source_type;
        let saved_names = self.body_type_names();
        let nesting = if self.replays.replay_target.is_some() {
            lazy_bodies::Nesting::Recorded(&self.lazy.lazy_bodies)
        } else {
            lazy_bodies::Nesting::Parse(&mut self.first_call.free_names, self.first_call.direct)
        };
        (source_type, saved_names, nesting)
    }

    /// Runs `compile` with `names` as the type names its annotations resolve against (`type_names`):
    /// a lazily parsed body's or a first-call chunk's, whose program's names are in view only through
    /// the names saved with it.
    pub(super) fn with_type_names<T>(
        &mut self,
        names: Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>>,
        compile: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let outer = std::mem::replace(&mut self.type_names, names);
        let result = compile(self);
        self.type_names = outer;
        result
    }

    /// The type names a body parsed again here resolves against: the names in effect where it lies, else
    /// the program's saved ones.
    pub(super) fn body_type_names(&self) -> Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>> {
        self.type_names
            .clone()
            .or_else(|| self.script.declared_types.type_names.clone())
    }

    /// The JSDoc comment that types the function starting at `start` from outside its text
    /// (`DeclaredTypes::leading_doc`), or nothing.
    pub(super) fn leading_doc(&self, start: u32) -> &str {
        self.script
            .declared_types
            .leading_doc(start)
            .and_then(|(from, to)| self.text.get(from as usize..to as usize))
            .unwrap_or("")
    }

    /// The names a function's formal annotations resolve against (`typescript::declared_parameters`).
    pub(super) fn formal_type_names(&self) -> Option<typescript::TypeNames<'static>> {
        self.type_names
            .as_ref()
            .map(|saved| typescript::TypeNames::from_saved(Some(saved.clone())))
    }
}

/// The statements of a plain function's body, none for a function without one.
fn plain_body_statements<'f>(function: &'f oxc_ast::ast::Function<'_>) -> &'f [Statement<'f>] {
    function
        .body
        .as_ref()
        .map_or(&[][..], |body| body.statements.as_slice())
}

/// A plain function's own name, or `default` for an anonymous default export.
fn plain_function_name<'f>(
    function: &'f oxc_ast::ast::Function<'_>,
    context: &replay::PlainFunctionContext,
) -> Option<&'f str> {
    function
        .id
        .as_ref()
        .map(|id| id.name.as_str())
        .or_else(|| context.default_export.then_some("default"))
}
