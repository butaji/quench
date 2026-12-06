//! What the checks of the lazily parsed bodies leave for the compilation.
use oxc_allocator::Allocator;
use oxc_ast::ast::{Program, Statement};
use oxc_span::SourceType;
use crate::compile::SourceOffset;
use rustc_hash::FxHashSet;
use std::cell::RefCell;

mod check;
mod parse;
mod released;
mod verify;

use parse::deep_or_misplaced_target;
pub(in crate::compile) use parse::{parse_collecting, parse_free_names};
use released::{Released, ReleasedInside};
use verify::verify_early;

/// What the whole program's analysis would have found inside its lazily parsed bodies, with
/// every position an offset into the program's text.
#[derive(Default)]
pub(in crate::compile) struct BodyFacts {
    /// Private names, numbered from 0 in source order; a compilation numbers them on from
    /// the program's (`private_name_ids`).
    pub(in crate::compile) private_name_ids: rustc_hash::FxHashMap<(u32, u32), u32>,
    pub(in crate::compile) private_name_labels: rustc_hash::FxHashMap<(u32, u32), String>,
    /// Function expressions whose `prototype` no program text observes (`call_only`), unless
    /// `call_only_deferred`.
    pub(in crate::compile) prototype_unobservable: FxHashSet<SourceOffset>,
    /// The functions may compile on first call: their call-only facts wait for the
    /// compilation that reads them (`call_only::deferred`), unless their load compiles them.
    pub(in crate::compile) call_only_deferred: bool,
    /// Every body is checked alone by its semantic analysis, whatever its parse's verdict
    /// (`LazyBody::early`) says. A module compiles without an analysis of its own first
    /// (`Vm::collect_static_module_programs`), so its compilation's checks are what rule out
    /// its early errors.
    pub(in crate::compile) checks_every_body: bool,
    /// Arrow functions' bodies may be taken (`first_call::Stubs::arrows`).
    arrows: bool,
    /// The bodies the skim takes where it decides them (`parse_collecting`), a body it declines
    /// parsing whole and checked, unless `arrows` (a direct eval's, unchecked).
    skim: bool,
    /// The skimmed bodies a script may stream (`statement_stream`), which only a check finds: a
    /// body of `STREAM_MIN_BODY` bytes or more is declined by the skim.
    streams: bool,
    /// The functions whose call-only facts are found, by source range.
    pub(in crate::compile) call_only_found: Vec<(u32, u32)>,
    next_private_id: u32,
    /// Some body failed an early check alone.
    pub(in crate::compile) failed: bool,
    /// Each body's free names (`first_call::free_names`).
    pub(in crate::compile) free_names: crate::compile::first_call::FreeNames,
    /// The bodies checked whose free names do not bound what they reach by name.
    unbounded: FxHashSet<SourceOffset>,
    /// The functions whose bodies the semantic analysis of `check` found free of early errors, by
    /// start. A first-call chunk of one takes that verdict instead of checking its text again
    /// (`ProgramReplay::checked_bodies`).
    pub(in crate::compile) checked: Vec<u32>,
    /// The functions whose bodies compile as a stream of statement runs (`statement_stream`).
    pub(in crate::compile) streamed: FxHashSet<SourceOffset>,
    /// The functions checked without their tree whose bodies may stream, which their
    /// compilation finds by reading their statements first (`statement_stream`).
    pub(in crate::compile) stream_candidates: FxHashSet<SourceOffset>,
    pub(in crate::compile) native_source_requests:
        Option<(bool, Vec<crate::compile::NativeSourceKey>)>,
}

impl BodyFacts {
    /// No facts yet, for a source compiled as `stubbing` says: its call-only facts deferred where
    /// its functions compile on first call, its arrow functions' bodies taken, its bodies skimmed.
    /// `checks_every_body`: each body is checked alone, not by its parse's verdict.
    pub(in crate::compile) fn deferring(
        stubbing: crate::compile::program_shape::Stubbing,
        checks_every_body: bool,
    ) -> Self {
        // A direct eval's streamed roots are none (its source is not replayable), so only a
        // script's large bodies are declined.
        let streams = stubbing.skim && !stubbing.arrows;
        Self {
            call_only_deferred: stubbing.functions,
            checks_every_body,
            arrows: stubbing.arrows,
            skim: stubbing.skim,
            streams,
            ..Self::default()
        }
    }

    /// Whether a body's parse verdict stands for its check (`checked_by_parse`): not where every
    /// body is checked (`checks_every_body`), nor under `QUENCH_DEV=early-verify`.
    fn takes_parse_verdict(&self) -> bool {
        !self.checks_every_body && !verify_early()
    }

    /// Records the native source requests of a body whose scoping is `scoping`, when the
    /// program collects them.
    fn record_native_requests(
        &mut self,
        program: &Program<'_>,
        scoping: &oxc_semantic::Scoping,
        global_script_calls: &[(String, String)],
    ) {
        if let Some((specialized, requests)) = &mut self.native_source_requests {
            requests.extend(crate::compile::Engine::native_source_requests(
                program,
                scoping,
                *specialized,
                global_script_calls,
            ));
        }
    }

    /// Takes a function whose body the parser skimmed (`ParseOptions::lazy_body_skim`, given where
    /// the functions compile on first call, `parse_collecting`): valid, with its free names. A
    /// function about to be called where it is made, or whose names it cannot bound inside a
    /// function, is declined and its body parses whole. A script's large body is declined too
    /// (`streams`): it may stream, which only its check finds. A skimmed body has no facts of
    /// its own: it is not checked (its first-call chunk checks its text), and its call-only facts
    /// and streams are found where it compiles.
    pub(in crate::compile) fn skim(
        &mut self,
        body: oxc_parser::SkimmedBody<'_>,
        text: &str,
    ) -> bool {
        if self.native_source_requests.is_some() {
            return false;
        }
        let names = crate::compile::first_call::skimmed_free_names(&body);
        if self.declines_skim(&body, names.is_none(), text) {
            return false;
        }
        if let Some(names) = names {
            self.free_names
                .insert(SourceOffset(body.start), names, Some(body.end));
        }
        true
    }

    /// Whether the skim declines `body`, whose free names are unknown where `names_unknown`.
    fn declines_skim(
        &self,
        body: &oxc_parser::SkimmedBody<'_>,
        names_unknown: bool,
        text: &str,
    ) -> bool {
        self.failed
            || body.arrow && !self.arrows
            || body.in_function && names_unknown
            || self.streams
                && body.end.wrapping_sub(body.start)
                    >= crate::compile::statement_stream::STREAM_MIN_BODY
            || crate::compile::call_only::invoked_where_made(text, body.end)
    }

    /// Whether the body of the function at `start`, released and checked alone, bounds what it
    /// reaches by name with its free names.
    fn bounds_names(&self, start: SourceOffset) -> bool {
        self.free_names.contains_key(&start) && !self.unbounded.contains(&start)
    }

    /// Takes the parse's verdict on a body it found no early error could lie in
    /// (`LazyBody::early`) where its facts need no analysis: no private name, and call-only
    /// facts waiting for its compilation or none to find, no function lying inside
    /// (`LazyBody::functions_inside`). Then its free names are the parse's, and no semantic
    /// analysis runs. False where the full check must run.
    fn checked_by_parse(
        &mut self,
        program: &Program<'_>,
        call_assignment_targets: bool,
        in_function: bool,
        early: &[&str],
        functions_inside: bool,
    ) -> bool {
        // A private name makes the parse unsure: its facts need the analysis.
        if !self.parse_can_settle(functions_inside) {
            return false;
        }
        let free_names = parse_free_names(program, early, &|start| self.bounds_names(start));
        if functions_inside
            && crate::compile::call_only::compiles_at_load(
                program,
                in_function && free_names.is_none(),
                false,
            )
        {
            return false;
        }
        // No walk over the body runs here but the call assignment target check, so only that
        // needs the depth bound; the compilation that parses it again validates its depth
        // (`reparse`), as V8 reports a body too deep where it compiles it.
        if call_assignment_targets && deep_or_misplaced_target(program) {
            self.failed = true;
            return true;
        }
        if !functions_inside {
            self.record_function_free_body(program);
        }
        self.record_parsed_free_names(program, free_names);
        true
    }

    /// Whether the parse's verdict may settle a body: no native source request is pending, and no
    /// function lies inside it unless its call-only facts wait for a compilation.
    fn parse_can_settle(&self, functions_inside: bool) -> bool {
        self.native_source_requests.is_none() && (self.call_only_deferred || !functions_inside)
    }

    /// The facts of a body with no function inside it, found where it is parsed: its call-only
    /// facts, and the functions it may stream.
    fn record_function_free_body(&mut self, program: &Program<'_>) {
        // No function inside: no call-only facts to find, at load or where it compiles.
        self.call_only_found
            .push((program.span.start, program.span.end));
        // A typed body does not stream: its compilation parses it again with the program's names
        // (`reparse`), which the stream's own compilation does not.
        if !program.source_type.is_typescript() {
            self.stream_candidates.extend(
                crate::compile::statement_stream::streaming_function(program)
                    .map(|function| SourceOffset(function.span.start)),
            );
        }
    }

    /// Records a parsed body's free names, or that its own names leave it unbounded.
    fn record_parsed_free_names(
        &mut self,
        program: &Program<'_>,
        free_names: Option<(SourceOffset, Box<[Box<str>]>)>,
    ) {
        match free_names {
            Some((start, names)) => {
                self.free_names.insert(
                    start,
                    names,
                    crate::compile::first_call::alone_body_end(program),
                );
            }
            None => {
                if let Some(start) = crate::compile::first_call::alone_start(program) {
                    self.unbounded.insert(start);
                }
            }
        }
    }

    /// What the bodies released inside `program` (`ParseOptions::lazy_nested_bodies`), each
    /// checked as the parser released it, reach outside themselves: `program`'s analysis sees
    /// each with its directives only.
    fn compose_released(
        &self,
        program: &oxc_ast::ast::Program<'_>,
        scoping: &oxc_semantic::Scoping,
    ) -> Released {
        let mut found = ReleasedInside {
            facts: self,
            inside: Vec::new(),
        };
        oxc_ast_visit::Visit::visit_program(&mut found, program);
        let mut released = Released {
            bounded: true,
            reached: FxHashSet::default(),
            free: Vec::new(),
        };
        for (start, scope) in found.inside {
            let Some(names) = self
                .free_names
                .get(&start)
                .filter(|_| !self.unbounded.contains(&start))
            else {
                released.bounded = false;
                continue;
            };
            let around = scope.and_then(|scope| scoping.scope_parent_id(scope));
            for name in names.iter() {
                released.reached.insert(name.clone());
                if around
                    .is_none_or(|around| scoping.find_binding(around, (&**name).into()).is_none())
                {
                    released.free.push(name.clone());
                }
            }
        }
        released
    }

    /// Adds the facts of a checked body: its private names, its free names, and its
    /// call-only facts unless they wait for a compilation that may never come.
    fn add_facts(
        &mut self,
        semantic: &oxc_semantic::Semantic<'_>,
        program: &oxc_ast::ast::Program<'_>,
        in_function: bool,
        inner: &Released,
    ) {
        let first_id = self.next_private_id;
        self.record_private_names(semantic);
        let free_names = self.checked_free_names(semantic, program, inner);
        if free_names.is_none()
            && let Some(start) = crate::compile::first_call::alone_start(program)
        {
            self.unbounded.insert(start);
        }
        let private_added = self.next_private_id != first_id;
        if !self.call_only_deferred
            || crate::compile::call_only::compiles_at_load(
                program,
                in_function && free_names.is_none(),
                private_added,
            )
        {
            self.record_call_only(semantic, program, inner);
        }
        if let Some((start, names)) = free_names {
            self.free_names.insert(
                start,
                names,
                crate::compile::first_call::alone_body_end(program),
            );
        }
    }

    /// A checked body's free names, where the bodies released inside it bound what they reach.
    fn checked_free_names(
        &self,
        semantic: &oxc_semantic::Semantic<'_>,
        program: &oxc_ast::ast::Program<'_>,
        inner: &Released,
    ) -> Option<(SourceOffset, Box<[Box<str>]>)> {
        inner
            .bounded
            .then(|| {
                crate::compile::first_call::free_names(
                    program,
                    semantic.scoping(),
                    &inner.free,
                    &|start| self.bounds_names(start),
                )
            })
            .flatten()
    }

    /// Records a checked body's private names, numbered on from the ones already recorded.
    fn record_private_names(&mut self, semantic: &oxc_semantic::Semantic<'_>) {
        let first_id = self.next_private_id;
        for (span, id) in crate::compile::private_name_ids(semantic) {
            self.private_name_ids.insert(span, first_id + id);
            self.next_private_id = self.next_private_id.max(first_id + id + 1);
        }
        self.private_name_labels
            .extend(crate::compile::private_name_labels(semantic));
    }

    /// Records a checked body's call-only facts: the functions its released bodies do not observe
    /// the prototype of, and the body itself.
    fn record_call_only(
        &mut self,
        semantic: &oxc_semantic::Semantic<'_>,
        program: &oxc_ast::ast::Program<'_>,
        inner: &Released,
    ) {
        // A binding a released body reaches may be used there in any way.
        if inner.bounded {
            self.prototype_unobservable.extend(
                crate::compile::call_only::prototype_unobservable_functions(
                    semantic,
                    program,
                    &inner.reached,
                ),
            );
        }
        self.call_only_found
            .push((program.span.start, program.span.end));
    }
}
