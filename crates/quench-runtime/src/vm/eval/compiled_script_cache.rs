//! Script evaluation: compiled script cache.

use super::*;

impl Vm {
    /// Compiles a host wrapper `prefix + body + suffix` around a library module's text: the
    /// program's positions start at the wrapper origin and it retains the body itself (static
    /// embedded text, or text the host derived from it), not a wrapped copy.
    pub(super) fn prepare_embedding_library_body(
        &mut self,
        prefix: &str,
        body: crate::bytecode::SourceText,
        suffix: &str,
        name: &str,
    ) -> Result<crate::PreparedScript, JsError> {
        let wrapped = [prefix, &body, suffix].concat();
        let origin = crate::api::wrapper_origin(prefix)
            .ok_or_else(|| JsError("host wrapper origin exceeds compiler positions".into()))?;
        let base = u32::try_from(prefix.len())
            .map_err(|_| JsError("host wrapper prefix exceeds compiler positions".into()))?;
        self.prepare_embedding_specialized_script_retaining(
            &wrapped,
            name,
            Some(origin),
            Some((body, base)),
            true,
            false,
            None,
        )
    }

    /// `prepare_embedding_library_body`, or the native program compiled ahead of time for it.
    pub(crate) fn prepare_embedding_library_body_kept(
        &mut self,
        prefix: &str,
        body: crate::bytecode::SourceText,
        suffix: &str,
        name: &str,
    ) -> Result<crate::PreparedScript, JsError> {
        #[cfg(feature = "native-execution")]
        if let Some(native) = self
            .resolve_native_program(name, &[self.specialization_part(), prefix, &*body, suffix])
            .map_err(|error| JsError::validation(error.to_string()))?
        {
            return self.prepare_native_script(native);
        }
        self.prepare_embedding_library_body(prefix, body, suffix, name)
    }

    /// Names this VM's specialization in a native program's key: a program compiled under the
    /// other is not this VM's.
    pub fn specialization_part(&self) -> &'static str {
        if self.specialized {
            "specialized"
        } else {
            "unspecialized"
        }
    }

    /// `program`'s compact form, when every atom it names is found again by its text.
    pub(super) fn encode_compact_program(
        &self,
        program: &crate::ResidualProgram,
    ) -> Option<Vec<u8>> {
        let (bytes, atoms) = program.encode_compact();
        atoms
            .iter()
            .all(|&raw| {
                let atom = Atom::from_raw(raw);
                let name = &program.atoms[atom.index()];
                let hash = Self::atom_hash_str(name);
                self.find_atom(hash, |found| self.atom_units_equal_str(found, name)) == Some(atom)
            })
            .then_some(bytes)
    }

    /// A program `encode_compact_program` encoded, with this VM's atom ids and `text` as its
    /// source, which must be what it compiled from `name` after a `base`-byte prefix, with
    /// `specialized` as its specialization.
    pub(in crate::vm) fn decode_cached_program(
        &mut self,
        bytes: crate::KeptBytes,
        text: crate::bytecode::SourceText,
        base: usize,
        name: &str,
        specialized: bool,
    ) -> Result<crate::ResidualProgram, String> {
        let read = bytes.clone();
        let mut program = crate::ResidualProgram::decode_compact(
            bytes,
            &mut |name| self.intern_atom(name).raw(),
            text,
        )?;
        // The decode read the body to check and decode it; the program reads the bytes again
        // only for a function's record on its first call. A run that loads many modules
        // before its first release had kept every decoded body resident (undici npm scenario:
        // 4.2 MB of compile-cache pages at its 30 MB peak).
        (self.execution.host_statics.kept_bytes_read)((*read).as_ref());
        let source_matches = program
            .source
            .as_ref()
            .is_some_and(|source| source.base as usize == base);
        if program.source_name != name || !source_matches || program.specialized != specialized {
            return Err("cached program does not match its body".into());
        }
        program.atoms = crate::bytecode::AtomTable::shared(
            self.atom.sequence.clone(),
            self.atom.sequence.len(),
        );
        // The bytes are this process's compiler output, which runs unvalidated when compiled in
        // place; the decoder checked their structure and every atom is now one of this VM's.
        Ok(program)
    }

    /// The script `source` decoded for this VM from `entry`, its kept form (`append_kept_source`),
    /// with its origin.
    pub(super) fn decode_kept_script(
        &mut self,
        entry: crate::KeptBytes,
        source: &str,
        name: &str,
        origin: Option<(u32, u32)>,
    ) -> Option<crate::PreparedScript> {
        let (bytes, text) =
            crate::bytecode::split_kept_source(entry, source.len()).unwrap_or_else(|entry| {
                (
                    entry,
                    crate::bytecode::SourceText::Shared(std::sync::Arc::from(source)),
                )
            });
        // Checking the kept text's checksum read every page of it, and the run reads it again
        // only for a function's source text or a lazily compiled body: Air kept four sources'
        // pages (1.5 MB of compile-cache pages) resident at its peak.
        if let crate::bytecode::SourceText::Kept(kept) = &text {
            (self.execution.host_statics.kept_bytes_read)(kept.as_bytes());
        }
        let specialized = self.specialized;
        let mut kept = self
            .decode_cached_program(bytes, text, 0, name, specialized)
            .ok()?;
        if let (Some(source), Some((line_offset, column_offset))) = (&mut kept.source, origin) {
            source.line_offset = line_offset;
            source.column_offset = column_offset;
        }
        Some(crate::PreparedScript {
            program: Rc::new(kept),
            #[cfg(feature = "native-execution")]
            native: None,
        })
    }

    pub(crate) fn prepare_embedding_specialized_script(
        &mut self,
        source: &str,
        name: &str,
        origin: Option<(u32, u32)>,
    ) -> Result<crate::PreparedScript, JsError> {
        self.prepare_embedding_specialized_script_retaining(
            source, name, origin, None, false, false, None,
        )
    }

    /// `retained` names static text the program keeps in place of its compiled source, and
    /// the compiled byte offset where that text starts. `provided` is the caller's shared text
    /// of `source`, which the program keeps when it compiled exactly it (`kept_or_provided`).
    ///
    /// A rejected compile returns the SyntaxError it always threw, tagged with its
    /// `CompileFailureKind`: `Syntax` when the first diagnostic is a syntax error, else
    /// `Unsupported`. A stack exhaustion is not tagged.
    pub(in crate::vm) fn prepare_embedding_specialized_script_retaining(
        &mut self,
        source: &str,
        name: &str,
        origin: Option<(u32, u32)>,
        retained: Option<(crate::bytecode::SourceText, u32)>,
        keep_records: bool,
        typescript: bool,
        provided: Option<crate::bytecode::SourceText>,
    ) -> Result<crate::PreparedScript, JsError> {
        let program = self.embedding_program()?;
        // A script compiled from its own text (a package's module, an application's entry) goes
        // through the host's compile cache, keyed by its name, its text and what else shapes
        // its program: its origin and whether its functions keep their records.
        let options = crate::compile::HostScriptOptions {
            origin,
            keep_records,
            typescript,
        };
        let cache_key = retained.is_none().then(|| options.cache_goal());
        let goal = cache_key.as_deref();
        if let Some(prepared) = self.cached_embedding_script(&program, name, source, goal)? {
            return Ok(prepared);
        }
        let (compiled, scratch) =
            self.compile_embedding_script(&program, source, name, options, goal, provided)?;
        let residual = self.intern_program_atoms(with_embedding_text(compiled, origin, retained));
        self.finish_embedding_script(residual, source, name, options, goal, scratch)
    }

    /// The script `source` as native execution holds it under `goal`. The embedding must be
    /// able to compile source otherwise.
    fn cached_embedding_script(
        &mut self,
        program: &crate::ResidualProgram,
        name: &str,
        source: &str,
        goal: Option<&str>,
    ) -> Result<Option<crate::PreparedScript>, JsError> {
        #[cfg(feature = "native-execution")]
        if let Some(goal) = goal {
            let parts = [self.specialization_part(), goal, source];
            if let Some(native) = self
                .resolve_native_program(name, &parts)
                .map_err(|error| JsError::validation(error.to_string()))?
            {
                return self.prepare_native_script(native).map(Some);
            }
        }
        self.require_source_compilation(program)?;
        Ok(None)
    }

    /// Compiles host script `source` for `program`'s embedding, with the scratch phase of a
    /// compilation the host may keep (`goal`): its parse, analysis, code generation and encoding
    /// run from the scratch arena, whose pages go back as one span once the program is kept.
    fn compile_embedding_script(
        &mut self,
        program: &crate::ResidualProgram,
        source: &str,
        name: &str,
        options: crate::compile::HostScriptOptions,
        goal: Option<&str>,
        provided: Option<crate::bytecode::SourceText>,
    ) -> Result<(crate::ResidualProgram, Option<crate::compile::ScratchPhase>), JsError> {
        let scratch = goal.is_some().then(crate::compile::ScratchPhase::begin).flatten();
        // A program keeping only static text cannot compile its functions again from it. One
        // that runs from its kept form encodes each record its load releases.
        let released = if goal.is_some() {
            crate::compile::ReleasedRecords::Encoded
        } else {
            crate::compile::ReleasedRecords::Dropped
        };
        let compiled = crate::Engine::specialize_host_script_provided(
            source, name, &*self, options, released, true, provided,
        );
        let residual =
            compiled.map_err(|diagnostics| self.embedding_compile_error(program, &diagnostics))?;
        Ok((residual, scratch))
    }

    /// The error a rejected host-script compile throws: a stack exhaustion, or the SyntaxError
    /// of its first diagnostic, tagged with its kind.
    fn embedding_compile_error(
        &mut self,
        program: &crate::ResidualProgram,
        diagnostics: &[crate::compile::Diagnostic],
    ) -> JsError {
        if diagnostics
            .iter()
            .any(crate::compile::Diagnostic::is_stack_exhausted)
        {
            return self.stack_exhaustion_error();
        }
        let message = diagnostics.first().map_or_else(
            || "invalid host script".to_owned(),
            |diagnostic| diagnostic.syntax_message().to_owned(),
        );
        // The message above comes from the first diagnostic, so its kind classifies the failure.
        let kind = match diagnostics.first() {
            Some(diagnostic) if diagnostic.is_syntax_error() => CompileFailureKind::Syntax,
            _ => CompileFailureKind::Unsupported,
        };
        self.syntax_error_result(program, &message)
            .expect_err("specialized host-script syntax errors must throw")
            .with_compile_failure(kind)
    }

    /// The compiled `residual` of a host script encoded with its source, as the program that
    /// runs from that compact form; `None` when it cannot be encoded.
    fn keep_compiled_embedding_script(
        &mut self,
        residual: &crate::ResidualProgram,
        source: &str,
        name: &str,
        origin: Option<(u32, u32)>,
    ) -> Option<crate::PreparedScript> {
        let mut bytes = self.encode_compact_program(residual)?;
        crate::bytecode::append_kept_source(&mut bytes, source);
        // The program runs from its compact form: its records decode on first call from these
        // bytes (V8-v7 MemoryFirst max RSS of a cold entry, static x86_64, 5 pairs,
        // 2026-10-24: NavierStokes 4708 -> 4172 KiB, RayTrace 3332 -> 3016, Crypto 3480 ->
        // 3292, RegExp 6228 -> 6028). Settling the records instead kept every recursive
        // function in its unlowered tier (fib(32) 8x slower, all tiers).
        self.decode_kept_script(Rc::new(bytes) as crate::KeptBytes, source, name, origin)
    }

    /// Prepares the script that runs from the compiled `residual` of a host script: tiny scripts
    /// run directly without paying ~250 KiB of binary codec text/rodata pages, while larger
    /// scripts keep compact encoded bodies.
    fn finish_embedding_script(
        &mut self,
        mut residual: crate::ResidualProgram,
        source: &str,
        name: &str,
        options: crate::compile::HostScriptOptions,
        goal: Option<&str>,
        scratch: Option<crate::compile::ScratchPhase>,
    ) -> Result<crate::PreparedScript, JsError> {
        if goal.is_some() && is_tiny_host_script(source, &residual) {
            drop(scratch);
            return Ok(prepared_residual(residual));
        }
        // Encoded before its records are released: encoding reads every record.
        if goal.is_some()
            && let Some(kept) =
                self.keep_compiled_embedding_script(&residual, source, name, options.origin)
        {
            drop(residual);
            drop(scratch);
            return Ok(kept);
        }
        settle_compiled_records(&mut residual);
        drop(scratch);
        Ok(prepared_residual(residual))
    }

    pub(in crate::vm) fn store_prepared_script(
        &mut self,
        prepared: &crate::PreparedScript,
    ) -> Result<Option<ProgramId>, JsError> {
        let Some(id) = self.store_dynamic_program_shared(prepared.program.clone()) else {
            return Ok(None);
        };
        #[cfg(feature = "native-execution")]
        if let Some(code) = &prepared.native {
            self.attach_native_js(id, code)
                .map_err(JsError::validation)?;
        }
        Ok(Some(id))
    }

    #[quench_macros::test_visible]
    pub(crate) fn compile_embedding_host_script(
        &mut self,
        source: &str,
        name: &str,
        origin: (u32, u32),
    ) -> Result<crate::CompiledScript, JsError> {
        let prepared = self.prepare_embedding_specialized_script(source, name, Some(origin))?;
        self.register_embedding_compiled_script(prepared)
    }

    /// Makes the compiled Script of `prepared` the state its handle names.
    pub(super) fn register_embedding_compiled_script(
        &mut self,
        prepared: crate::PreparedScript,
    ) -> Result<crate::CompiledScript, JsError> {
        let context = self.embedding_program()?;
        let Some(source) = self.store_prepared_script(&prepared)? else {
            return Err(self.expected_error(&context, Expected::DynamicProgramStoreIsFull));
        };
        let state = Rc::new(crate::api::CompiledScriptState {
            program: prepared.program,
            source,
        });
        self.programs.register_owned_script(&state);
        Ok(crate::CompiledScript { state })
    }

    #[quench_macros::test_visible]
    pub(crate) fn compiled_script_is_current(&self, script: &crate::CompiledScript) -> bool {
        script.state.program.atoms.belongs_to(&self.atom.sequence)
            && self.programs.owns_script(&script.state)
    }

    pub(crate) fn prepared_script_is_current(&self, prepared: &crate::PreparedScript) -> bool {
        prepared.program.atoms.belongs_to(&self.atom.sequence)
    }
}

/// `residual` with its source placed at the host wrapper's origin and, when static text is
/// retained, that text in place of its compiled source.
fn with_embedding_text(
    mut residual: crate::ResidualProgram,
    origin: Option<(u32, u32)>,
    retained: Option<(crate::bytecode::SourceText, u32)>,
) -> crate::ResidualProgram {
    if let (Some(source), Some((line_offset, column_offset))) = (&mut residual.source, origin) {
        source.line_offset = line_offset;
        source.column_offset = column_offset;
    }
    if let (Some(source), Some((text, base))) = (&mut residual.source, retained) {
        source.text = text;
        source.base = base;
    }
    residual
}

/// Releases the replayable records of a settled program, unless profiling retains them.
fn settle_compiled_records(residual: &mut crate::ResidualProgram) {
    // Its final source is settled, so a function compiles again from it on first call.
    residual.release_replayable_records();
}

const COMPACT_KEEP_MIN_SOURCE_BYTES: usize = 4 * 1024;
const COMPACT_KEEP_MIN_FUNCTIONS: usize = 2;

fn is_tiny_host_script(source: &str, residual: &crate::ResidualProgram) -> bool {
    source.len() < COMPACT_KEEP_MIN_SOURCE_BYTES
        && residual.functions.len() <= COMPACT_KEEP_MIN_FUNCTIONS
}

fn prepared_residual(residual: crate::ResidualProgram) -> crate::PreparedScript {
    crate::PreparedScript {
        program: Rc::new(residual),
        #[cfg(feature = "native-execution")]
        native: None,
    }
}
