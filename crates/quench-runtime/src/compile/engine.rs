use super::source_parse::SourceRequest;
use super::*;

impl Engine {
    /// A host script's program. Where `first_call`, the host runs it from its kept form,
    /// which records the room its first-call chunks append in, so a classic script's
    /// functions may compile on first call (`ParsedProgramShape::FirstCallScript`).
    pub(crate) fn specialize_host_script(
        source: &str,
        name: &str,
        prefix: &dyn AtomPrefix,
        options: HostScriptOptions,
        released: ReleasedRecords,
        first_call: bool,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        Self::specialize_host_script_provided(
            source, name, prefix, options, released, first_call, None,
        )
    }

    /// `specialize_host_script` for a host text the caller holds in shared storage: `provided`
    /// is that storage, which the program keeps in place of a copy of `source` (`kept_or_provided`).
    pub(crate) fn specialize_host_script_provided(
        source: &str,
        name: &str,
        prefix: &dyn AtomPrefix,
        options: HostScriptOptions,
        released: ReleasedRecords,
        first_call: bool,
        provided: Option<crate::bytecode::SourceText>,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        // The routes of the Script, typescript and first-call forms; each one's shape and
        // released records are those its own helper gave.
        let (shape, released, source_type) = if options.typescript {
            let shape = if options.keep_records {
                ParsedProgramShape::KeptRecords
            } else {
                ParsedProgramShape::Any
            };
            (shape, released, SourceType::script().with_typescript(true))
        } else if options.keep_records {
            (
                ParsedProgramShape::KeptRecords,
                ReleasedRecords::Dropped,
                SourceType::script(),
            )
        } else if first_call {
            (
                ParsedProgramShape::FirstCallScript,
                released,
                SourceType::script(),
            )
        } else {
            (ParsedProgramShape::Any, released, SourceType::script())
        };
        Self::specialize_script_shaped(source, name, prefix, shape, released, source_type, provided)
    }

    pub fn specialize(source: &str, name: &str) -> Result<ResidualProgram, Vec<Diagnostic>> {
        Self::specialize_script(source, name, ParsedProgramShape::Any)
    }

    /// A classic script that will run from this process's program tables.
    /// Keep the source and room for first-call chunks. Validation sees the
    /// emitted stub, without compiling the body it represents.
    pub fn specialize_entry_script(
        source: &str,
        name: &str,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        Self::specialize_script(source, name, ParsedProgramShape::FirstCallScript)
    }

    fn specialize_script(
        source: &str,
        name: &str,
        shape: ParsedProgramShape<'_>,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        source_routes::enable();
        Self::specialize_with_program_shape(
            source,
            name,
            SpecializationMode::Enabled,
            &NoAtomPrefix,
            SourceType::script(),
            false,
            false,
            false,
            shape,
        )
    }

    /// Compile a host Script against the VM's atom prefix.
    pub(crate) fn specialize_script_with_atom_prefix(
        source: &str,
        name: &str,
        atom_prefix: &dyn AtomPrefix,
        released: ReleasedRecords,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        Self::specialize_script_shaped(
            source,
            name,
            atom_prefix,
            ParsedProgramShape::Any,
            released,
            SourceType::script(),
            None,
        )
    }

    pub(super) fn specialize_script_shaped(
        source: &str,
        name: &str,
        atom_prefix: &dyn AtomPrefix,
        shape: ParsedProgramShape<'_>,
        released: ReleasedRecords,
        source_type: SourceType,
        provided_text: Option<crate::bytecode::SourceText>,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        Self::specialize_request(&SourceRequest {
            source,
            name,
            mode: SpecializationMode::of(atom_prefix),
            atom_prefix,
            source_type,
            module_goal: false,
            capture_script_completion: true,
            inherited_strict: false,
            private_name_overrides: &[],
            annex_b_forbidden_names: &[],
            expected_shape: shape,
            released,
            provided_text,
        })
    }
    pub fn specialize_unspecialized(
        source: &str,
        name: &str,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        source_routes::enable();
        Self::specialize_with_mode(
            source,
            name,
            SpecializationMode::Disabled,
            &NoAtomPrefix,
            SourceType::script(),
            false,
            false,
            false,
        )
    }
    pub(crate) fn specialize_eval_with_context(
        source: &str,
        name: &str,
        atom_prefix: &dyn AtomPrefix,
        inherited_strict: bool,
        context: EvalContext,
        private_names: &[(String, String)],
        annex_b_forbidden_names: &[String],
        provided_text: Option<crate::bytecode::SourceText>,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        let normalized = early::normalize_hashbang(source);
        let (text, source_type, body_span) =
            eval_parts(&normalized, inherited_strict, private_names, &context);
        Self::specialize_request(&SourceRequest {
            source: &text,
            name,
            mode: SpecializationMode::of(atom_prefix),
            atom_prefix,
            source_type,
            module_goal: false,
            capture_script_completion: true,
            inherited_strict,
            private_name_overrides: private_names,
            annex_b_forbidden_names,
            expected_shape: ParsedProgramShape::Eval(context, body_span),
            released: ReleasedRecords::Dropped,
            provided_text: provided_text
                .filter(|_| matches!(normalized, std::borrow::Cow::Borrowed(_))),
        })
    }

    pub fn specialize_module_unspecialized(
        source: &str,
        name: &str,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        source_routes::enable();
        Self::specialize_module_with_mode(source, name, SpecializationMode::Disabled)
    }
    /// Compile a module against an existing program's canonical atom prefix, specializing
    /// exactly when the VM it extends does, as a run-time script does.
    pub(crate) fn specialize_module_with_atom_prefix(
        source: &str,
        name: &str,
        typescript: bool,
        atom_prefix: &dyn AtomPrefix,
        released: ReleasedRecords,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        Self::specialize_request(&SourceRequest {
            source,
            name,
            mode: SpecializationMode::of(atom_prefix),
            atom_prefix,
            source_type: SourceType::mjs().with_typescript(typescript),
            module_goal: true,
            capture_script_completion: false,
            inherited_strict: false,
            private_name_overrides: &[],
            annex_b_forbidden_names: &[],
            expected_shape: ParsedProgramShape::Any,
            released,
            provided_text: None,
        })
    }
    /// Compile a TypeScript module: the typed tree is the program, as for `.ts`/`.mts` files.
    pub fn specialize_typescript_module(
        source: &str,
        name: &str,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        source_routes::enable();
        Self::specialize_module_with_atom_prefix(
            source,
            name,
            true,
            &NoAtomPrefix,
            ReleasedRecords::Dropped,
        )
    }
    pub fn specialize_module(source: &str, name: &str) -> Result<ResidualProgram, Vec<Diagnostic>> {
        source_routes::enable();
        Self::specialize_module_with_mode(source, name, SpecializationMode::Enabled)
    }
    /// Compile a Function-constructor program's source through the same OXC script pipeline
    /// used by ordinary source.
    pub(crate) fn specialize_function_constructor(
        source: &DynamicFunctionSource,
        name: &str,
        atom_prefix: &dyn AtomPrefix,
        eager: bool,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        let expected_shape = ParsedProgramShape::DynamicFunction {
            parameter_list_end: source.parameter_list_end,
            eager,
        };
        Self::specialize_with_program_shape(
            &source.text,
            name,
            SpecializationMode::of(atom_prefix),
            atom_prefix,
            SourceType::script(),
            false,
            false,
            false,
            expected_shape,
        )
    }
    pub(super) fn specialize_module_with_mode(
        source: &str,
        name: &str,
        mode: SpecializationMode,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        Self::specialize_with_mode(
            source,
            name,
            mode,
            &NoAtomPrefix,
            SourceType::mjs(),
            true,
            false,
            false,
        )
    }
    pub(super) fn specialize_with_mode(
        source: &str,
        name: &str,
        mode: SpecializationMode,
        atom_prefix: &dyn AtomPrefix,
        source_type: SourceType,
        module_goal: bool,
        capture_script_completion: bool,
        inherited_strict: bool,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        Self::specialize_with_program_shape(
            source,
            name,
            mode,
            atom_prefix,
            source_type,
            module_goal,
            capture_script_completion,
            inherited_strict,
            ParsedProgramShape::Any,
        )
    }
    pub(super) fn specialize_with_program_shape(
        source: &str,
        name: &str,
        mode: SpecializationMode,
        atom_prefix: &dyn AtomPrefix,
        source_type: SourceType,
        module_goal: bool,
        capture_script_completion: bool,
        inherited_strict: bool,
        expected_shape: ParsedProgramShape<'_>,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        Self::specialize_request(&SourceRequest {
            source,
            name,
            mode,
            atom_prefix,
            source_type,
            module_goal,
            capture_script_completion,
            inherited_strict,
            private_name_overrides: &[],
            annex_b_forbidden_names: &[],
            expected_shape,
            released: ReleasedRecords::Dropped,
            provided_text: None,
        })
    }
    /// Without the source routes (`source_routes`) nothing compiles: the callers refused it first
    /// (`Vm::require_source_compilation`).
    pub(super) fn specialize_request(
        request: &SourceRequest<'_>,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        match source_routes::routes() {
            Some(routes) => (routes.specialize)(request),
            None => Err(vec![Diagnostic::unsupported(
                request.name,
                "native guest code required: source compilation is unavailable",
            )]),
        }
    }
}

/// A point in compilation where the code about to run differs from the code that ran, which
/// an embedding may act on (`set_compile_phase_boundary`), as a host returns read-only pages
/// the next phase does not touch.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompilePhase {
    /// A compilation has parsed its source; its semantic analysis starts.
    Analysis,
    /// A compilation has parsed and analysed its source; its code generation starts.
    CodeGeneration,
    /// A compiled program is complete and its encoding for the host's compile cache starts:
    /// the parser's and code generator's work is over, and the encoder's begins.
    Encoding,
    /// The code generator's thread starts a compile: the run has left its start, and the
    /// lowering's and code generator's code pages come in.
    NativeCodeBegin,
    /// The code generator's thread finished a compile: the lowering's and code generator's code
    /// pages it touched are no run's working set.
    NativeCodeDone,
}

/// What a compilation does at each `CompilePhase`, set once by the embedding.
pub(super) static COMPILE_PHASE_BOUNDARY: std::sync::OnceLock<fn(CompilePhase)> =
    std::sync::OnceLock::new();

/// Sets the action a compilation takes at each `CompilePhase`; the first call wins.
pub fn set_compile_phase_boundary(action: fn(CompilePhase)) {
    let _ = COMPILE_PHASE_BOUNDARY.set(action);
}

/// Notifies the embedding that compilation has reached `phase`.
pub fn compile_phase_boundary(phase: CompilePhase) {
    if let Some(action) = COMPILE_PHASE_BOUNDARY.get() {
        action(phase);
    }
}

/// The text an eval specializes, its source type, and the span of its body when the body is
/// wrapped in a function (`eval_body_span`).
fn eval_parts<'s>(
    normalized: &'s str,
    inherited_strict: bool,
    private_names: &[(String, String)],
    context: &EvalContext,
) -> (std::borrow::Cow<'s, str>, SourceType, Option<Span>) {
    let raw_source_len = normalized.len();
    let ordinary_private_context =
        context.home_atom.is_none() && context.in_function && !private_names.is_empty();
    let (text, source_type) = eval_text_and_type(
        normalized,
        inherited_strict,
        private_names,
        context,
        ordinary_private_context,
    );
    let body_span = (context.home_atom.is_some() || ordinary_private_context).then(|| {
        eval_body_span(
            text.as_ref(),
            raw_source_len,
            private_names,
            context.super_calls,
            ordinary_private_context,
        )
    });
    (text, source_type, body_span)
}
