//! The window a first-call chunk compiles in: where its function lies in the program's text,
//! and the text the chunk compiles for it (`ChunkText`).
use super::*;
use replay::ShiftSpans;

/// The length of the `({` a class method's chunk text is wrapped in, before its place.
const METHOD_WRAPPER_PREFIX: u32 = 2;

/// Where a first-call chunk's function lies (`ParsedProgramShape::FirstCallChunk`): at `start`
/// in the text of `source`.
#[derive(Clone, Copy)]
pub(in crate::compile) struct ChunkWindow<'a> {
    pub(super) source: &'a crate::bytecode::ProgramSource,
    pub(super) start: u32,
    /// Where the stub's function starts in the program's text.
    pub(super) function: u32,
    /// A nested stub's function start and the scopes it compiles against.
    pub(super) outer: Option<(u32, &'a std::rc::Rc<FirstCallScopes>)>,
    /// The run of a streamed body the chunk compiles.
    pub(super) run: Option<&'a crate::compile::statement_stream::StreamRun>,
    /// The load checked the function's body alone (`ProgramReplay::checked_at_load`), so its early
    /// errors are settled and the chunk's analysis skips their check.
    pub(super) checked: bool,
    /// The program's declared environment, which the chunk's function's declarations are read from
    /// (`declared`), and the end of the function's source range in the program's text.
    pub(super) program_declared: Option<&'a crate::bytecode::DeclaredTypes>,
    pub(super) end: u32,
}

impl<'a> ChunkWindow<'a> {
    /// Whether the chunk compiles the first run of a streamed body.
    pub(in crate::compile) fn first_run(&self) -> bool {
        self.run.is_some_and(|run| run.from.is_none())
    }

    /// Whether the load checked the function's body (`checked`).
    pub(in crate::compile) fn checked(&self) -> bool {
        self.checked
    }

    pub(in crate::compile) fn start(&self) -> u32 {
        self.start
    }

    /// The program's saved top-level type names, which the chunk's annotations resolve against.
    pub(in crate::compile) fn saved_names(
        &self,
    ) -> Option<std::rc::Rc<[crate::bytecode::SavedTypeName]>> {
        self.program_declared
            .and_then(|declared| declared.type_names.clone())
    }

    /// The declarations of the chunk's function and of what lies in it, at their places in the
    /// program's text (`DeclaredTypes::within`): a chunk compiles them as the program's load did.
    pub(in crate::compile) fn declared(&self) -> crate::bytecode::DeclaredTypes {
        self.program_declared
            .map_or_else(Default::default, |declared| {
                declared.within(self.function, self.end)
            })
    }

    /// Whether the chunk compiles a run of a streamed body.
    pub(in crate::compile) fn streamed(&self) -> bool {
        self.run.is_some()
    }

    /// Where in the chunk's text lazily parsed bodies begin: past the function's own start,
    /// whose body the chunk compiles now, or from the start in a streamed body's chunk.
    pub(in crate::compile) fn lazy_from(&self) -> u32 {
        if self.streamed() {
            0
        } else {
            self.function - self.start + 1
        }
    }

    /// Moves the positions of `program`, the function's text parsed alone, and of the facts
    /// its analysis found, to the function's place in the program's text.
    fn place(
        self,
        program: &mut Program<'_>,
        private_name_ids: &mut FxHashMap<(u32, u32), u32>,
        private_name_labels: &mut FxHashMap<(u32, u32), String>,
        prototype_unobservable: &mut Starts,
    ) {
        let delta = self.start;
        oxc_ast_visit::VisitMut::visit_program(&mut ShiftSpans(delta), program);
        for comment in program.comments.iter_mut() {
            ShiftSpans(delta).shift(&mut comment.span);
        }
        let shift = |(start, end): (u32, u32)| (start + delta, end + delta);
        *private_name_ids = std::mem::take(private_name_ids)
            .into_iter()
            .map(|(span, id)| (shift(span), id))
            .collect();
        *private_name_labels = std::mem::take(private_name_labels)
            .into_iter()
            .map(|(span, label)| (shift(span), label))
            .collect();
        *prototype_unobservable = std::mem::take(prototype_unobservable)
            .into_iter()
            .map(|SourceOffset(start)| SourceOffset(start + delta))
            .collect();
    }

    /// The compiler of the chunk, over the program's text, with `program` (the function's
    /// text parsed alone) and the facts its analysis found placed in it.
    #[allow(clippy::too_many_arguments)]
    pub(in crate::compile) fn compiler(
        self,
        name: &'a str,
        mode: SpecializationMode,
        atom_prefix: &'a dyn AtomPrefix,
        program: &mut Program<'_>,
        mut private_name_ids: FxHashMap<(u32, u32), u32>,
        private_name_labels: &mut FxHashMap<(u32, u32), String>,
        prototype_unobservable: &mut Starts,
    ) -> Compiler<'a> {
        self.place(
            program,
            &mut private_name_ids,
            private_name_labels,
            prototype_unobservable,
        );
        let mut compiler =
            Compiler::new(name, &self.source.text, mode, atom_prefix, private_name_ids);
        compiler.first_call.kept_source = Some(self.source);
        compiler.first_call.outer = self.outer.map(|(start, scopes)| (start, scopes.clone()));
        compiler.first_call.chunk_function = Some(self.function);
        compiler.lazy.stream_run = self.run;
        compiler
    }
}

/// A stub's function text as its chunk compiles it, with where the function starts in the
/// program's text. An arrow function, or an anonymous function expression, is no statement: it compiles
/// parenthesized, one character before its place, so the function itself starts where it did.
pub(in crate::compile) struct ChunkText<'a> {
    pub(super) text: std::borrow::Cow<'a, str>,
    pub(super) start: u32,
}

impl<'a> ChunkText<'a> {
    /// The chunk text of the stub at `span`; a class method's (`method`) compiles as an object
    /// literal's one method, two characters before its place.
    pub(in crate::compile) fn of(
        source: &'a crate::bytecode::ProgramSource,
        span: crate::bytecode::SourceSpan,
        method: bool,
    ) -> Option<Self> {
        let snippet = source.text.get(span.start as usize..span.end as usize)?;
        if method {
            let start = span.start.checked_sub(METHOD_WRAPPER_PREFIX)?;
            return Some(Self {
                text: std::borrow::Cow::Owned(format!("({{{snippet}}})")),
                start,
            });
        }
        let anonymous = !snippet.starts_with("function")
            || !snippet["function".len()..]
                .trim_start()
                .starts_with(|c: char| {
                    c == '_' || c == '$' || c.is_alphanumeric() || !c.is_ascii()
                });
        Some(if anonymous && span.start > 0 {
            Self {
                text: std::borrow::Cow::Owned(format!("({snippet})")),
                start: span.start - 1,
            }
        } else {
            Self {
                text: std::borrow::Cow::Borrowed(snippet),
                start: span.start,
            }
        })
    }
}

/// The text the chunk of a stub at `span` compiles: its function's text (`ChunkText::of`), or for
/// a streamed run's chunk the function's header alone, its body from the run on.
pub(super) fn chunk_text<'s>(
    source: &'s crate::bytecode::ProgramSource,
    span: crate::bytecode::SourceSpan,
    run: Option<&crate::compile::statement_stream::StreamRun>,
    method: bool,
) -> Option<ChunkText<'s>> {
    match run.and_then(|run| run.from) {
        // A later run's chunk holds the function's header alone, its body from the run on.
        Some((_, body)) => source
            .text
            .get(span.start as usize..body.open as usize)
            .map(|header| ChunkText {
                text: std::borrow::Cow::Owned(format!("{header}{{}}")),
                start: span.start,
            }),
        None => ChunkText::of(source, span, method),
    }
}

/// The window of stub `function`'s chunk, whose function lies at `span` and whose text starts at
/// `start` in `source`: the scopes the stub kept, the load's check and the program's declarations.
pub(super) fn first_call_window<'a>(
    program: &'a ResidualProgram,
    function: u32,
    span: crate::bytecode::SourceSpan,
    source: &'a crate::bytecode::ProgramSource,
    start: u32,
    run: Option<&'a crate::compile::statement_stream::StreamRun>,
) -> ChunkWindow<'a> {
    let stubs = &program.first_call_scopes;
    let outer = stubs
        .binary_search_by_key(&function, |(stub, _)| *stub)
        .ok()
        .map(|at| (span.start, &stubs[at].1));
    let checked = program
        .replay
        .as_deref()
        .is_some_and(|replay| replay.checked_at_load(span.start));
    ChunkWindow {
        source,
        start,
        function: span.start,
        outer,
        run,
        checked,
        program_declared: program.declared_types.as_deref(),
        end: span.end,
    }
}
