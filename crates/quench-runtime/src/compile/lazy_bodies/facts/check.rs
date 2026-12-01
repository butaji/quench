//! Checks the bodies the parser hands over: a check settles a body by its parse, or analyses it.
use super::*;

impl BodyFacts {
    /// Checks one function the parser hands over before releasing its body
    /// (`ParseOptions::lazy_body_check`), alone with the strictness it inherits and the
    /// bodies inside it whole, and adds its facts. The facts are gathered before code
    /// generation: an analysis per function between the records code generation keeps left
    /// the heap their holes (JetStream +2-3% max RSS).
    /// False where `stub` and the check needs the body's tree (`LazyBody::stub`).
    /// A TypeScript body is checked as its source is, before admission (which runs where it compiles,
    /// `lazy_bodies::parse`): where admission would rewrite or reject a construct in it, the body
    /// fails the check (`needs_admission`), and the program compiles eagerly, which reports the errors
    /// at load. Its declarations are collected where it compiles, with the program's type names
    /// (`reparse`), since the program's names are not known until its whole tree is parsed; a stub has
    /// no tree to check, so it is parsed whole.
    pub(in crate::compile) fn check(
        &mut self,
        body: oxc_parser::LazyBody<'_, '_>,
        global_script_calls: &[(String, String)],
    ) -> bool {
        if self.failed {
            return true;
        }
        if body.stub {
            return self.check_stub(&body);
        }
        self.check_parsed(&body, global_script_calls);
        true
    }

    /// The check of a body that is not a stub (`check`): a body the parse settles is not
    /// analysed, and any other is analysed by its semantic analysis.
    fn check_parsed(
        &mut self,
        body: &oxc_parser::LazyBody<'_, '_>,
        global_script_calls: &[(String, String)],
    ) {
        let oxc_parser::LazyBody {
            program,
            call_assignment_targets,
            in_function,
            early,
            ..
        } = *body;
        if self.admission_rejects(program) {
            return;
        }
        self.trace_early_stat(program, early.is_some());
        if let Some(early) = early
            && self.takes_parse_verdict()
            && self.checked_by_parse(program, call_assignment_targets, in_function, early, true)
        {
            return;
        }
        // Its early errors are OXC's alone: the program carries the strictness the body
        // inherits as a directive, which `early::program_early_errors` exists to supply where
        // OXC cannot see it (a whole program in inherited strict code).
        if crate::compile::stack::validate(program).is_err()
            || call_assignment_targets
                && crate::compile::annex_b_targets::invalid_target(program).is_some()
        {
            self.failed = true;
            return;
        }
        self.check_semantics(program, early, in_function, global_script_calls);
    }

    /// The check of a stub (`check`): it has no tree to check, so only the parse's verdict on a
    /// script body settles it.
    fn check_stub(&mut self, body: &oxc_parser::LazyBody<'_, '_>) -> bool {
        let oxc_parser::LazyBody {
            program,
            call_assignment_targets,
            in_function,
            early,
            functions_inside,
            ..
        } = *body;
        !program.source_type.is_typescript()
            && early.is_some_and(|early| {
                self.takes_parse_verdict()
                    && self.checked_by_parse(
                        program,
                        call_assignment_targets,
                        in_function,
                        early,
                        functions_inside,
                    )
            })
    }

    /// Fails a TypeScript body admission would rewrite or reject (`needs_admission`), and records
    /// a script body's streamable start. False where the body goes on to the check.
    fn admission_rejects(&mut self, program: &Program<'_>) -> bool {
        if program.source_type.is_typescript() {
            if crate::compile::typescript::needs_admission(program) {
                self.failed = true;
                return true;
            }
        } else {
            self.streamed
                .extend(crate::compile::statement_stream::streamable_start(program));
        }
        false
    }

    /// The semantic analysis of a body the parse did not settle: a body with a diagnostic fails
    /// the check, and a clean one's facts are added.
    fn check_semantics(
        &mut self,
        program: &Program<'_>,
        early: Option<&[&str]>,
        in_function: bool,
        global_script_calls: &[(String, String)],
    ) {
        let built = crate::compile::semantic_stats::builder(program)
            .with_check_syntax_error(true)
            .build(program);
        if verify_early() && early.is_some() && !built.diagnostics.is_empty() {
            eprintln!(
                "early-verify: parse sure but semantic reports at {}: {:?}",
                program.span.start,
                built
                    .diagnostics
                    .iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
            );
        }
        if !built.diagnostics.is_empty() {
            self.failed = true;
            return;
        }
        self.checked.push(program.span.start);
        let inner = self.compose_released(program, built.semantic.scoping());
        if verify_early()
            && let Some(early) = early
        {
            self.verify_free_names(program, early, built.semantic.scoping(), &inner);
        }
        self.record_native_requests(program, built.semantic.scoping(), global_script_calls);
        self.add_facts(&built.semantic, program, in_function, &inner);
    }
}
