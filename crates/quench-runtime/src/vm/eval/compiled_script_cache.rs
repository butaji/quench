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

    /// `prepare_embedding_library_body` through the host's compile cache
    /// (`Host::kept_compiled_program`): a kept program that decodes for this VM is used as is;
    /// otherwise the body compiles and its compact form is offered to the host.
    pub(crate) fn prepare_embedding_library_body_kept(
        &mut self,
        prefix: &str,
        body: crate::bytecode::SourceText,
        suffix: &str,
        name: &str,
    ) -> Result<crate::PreparedScript, JsError> {
        let parts = [self.specialization_part(), prefix, &*body, suffix];
        #[cfg(feature = "native-execution")]
        if let Some(native) = self
            .resolve_native_program(name, &parts)
            .map_err(|error| JsError::validation(error.to_string()))?
        {
            return self.prepare_native_script(native);
        }
        if let Some(bytes) = self.host.kept_compiled_program(name, &parts)
            && let Ok(program) = self.decode_cached_program(
                bytes,
                body.clone(),
                prefix.len(),
                name,
                self.specialized,
            )
        {
            return Ok(crate::PreparedScript {
                program: Rc::new(program),
                #[cfg(feature = "native-execution")]
                native: None,
            });
        }
        let prepared = self.prepare_embedding_library_body(prefix, body.clone(), suffix, name)?;
        if let Some(bytes) = self.encode_cached_program(&prepared.program) {
            self.host.keep_compiled_program(name, &parts, &bytes);
        }
        Ok(prepared)
    }

    /// `program`'s compile-cache form, when every atom it names is found again by its text:
    /// a VM atom whose UTF-16 has no lossless host spelling cannot be cached by name.
    /// Names this VM's specialization in a compile-cache key: a program compiled under the
    /// other does not decode here (`decode_cached_program`). Without it, processes that run
    /// a module under each specialization replaced each other's entry, and each compiled it
    /// again (typescript.js, 9 MB of source, about 3 s per process).
    pub fn specialization_part(&self) -> &'static str {
        if self.specialized {
            "specialized"
        } else {
            "unspecialized"
        }
    }

    /// What a compilation keeps of the records its load releases: their compile-cache
    /// encoding when its program is `cached` and the host keeps compiled programs, which
    /// `encode_cached_program` then copies.
    pub(in crate::vm) fn released_records(&self, cached: bool) -> crate::compile::ReleasedRecords {
        if cached && self.host.keeps_compiled_programs() {
            crate::compile::ReleasedRecords::Encoded
        } else {
            crate::compile::ReleasedRecords::Dropped
        }
    }

    pub(in crate::vm) fn encode_cached_program(
        &self,
        program: &crate::ResidualProgram,
    ) -> Option<Vec<u8>> {
        // The compilation is over either way (`CompilePhase::Encoding`); a host that keeps no
        // programs is offered none, so nothing is encoded (async-fs, cold: 43 encodings,
        // 2.4% of its instructions).
        crate::compile::compile_phase_boundary(crate::compile::CompilePhase::Encoding);
        if !self.host.keeps_compiled_programs() {
            return None;
        }
        self.encode_compact_program(program)
    }

    /// `program`'s compact form, when every atom it names is found again by its text.
    pub(super) fn encode_compact_program(
        &self,
        program: &crate::ResidualProgram,
    ) -> Option<Vec<u8>> {
        let (bytes, atoms) = program.encode_compact();
        atoms
            .iter()
            .all(|&atom| {
                let name = &program.atoms[atom as usize];
                let hash = Self::atom_hash_str(name);
                self.find_atom(hash, |found| self.atom_units_equal_str(found, name)) == Some(atom)
            })
            .then_some(bytes)
    }

    /// A program `encode_cached_program` encoded, with this VM's atom ids and `text` as its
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
            &mut |name| self.intern_atom(name),
            text,
        )?;
        // The decode read the body to check and decode it; the program reads the bytes again
        // only for a function's record on its first call. A run that loads many modules
        // before its first release had kept every decoded body resident (undici npm scenario:
        // 4.2 MB of compile-cache pages at its 30 MB peak).
        (self.host_statics.kept_bytes_read)((*read).as_ref());
        let source_matches = program
            .source
            .as_ref()
            .is_some_and(|source| source.base as usize == base);
        if program.source_name != name || !source_matches || program.specialized != specialized {
            return Err("cached program does not match its body".into());
        }
        program.atoms = crate::bytecode::AtomTable::shared(
            self.atom_sequence.clone(),
            self.atom_sequence.len(),
        );
        // The bytes are this build's compiler output (the host keys them by build, and their
        // checksum held), which runs unvalidated when compiled in place; the decoder checked
        // their structure and every atom is now one of this VM's.
        self.host.cached_program_decoded();
        Ok(program)
    }

    /// The script `source` as the host's compile cache keeps it under `goal`, decoded for this
    /// VM with its origin, when the cache holds it.
    pub(super) fn kept_script(
        &mut self,
        source: &str,
        name: &str,
        goal: &str,
        origin: Option<(u32, u32)>,
    ) -> Option<crate::PreparedScript> {
        let entry = self
            .host
            .kept_compiled_program(name, &[self.specialization_part(), goal, source])?;
        self.decode_kept_script(entry, source, name, origin)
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
            (self.host_statics.kept_bytes_read)(kept.as_bytes());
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
        #[cfg(feature = "native-execution")]
        if let Some(goal) = &cache_key {
            let parts = [self.specialization_part(), goal, source];
            if let Some(native) = self
                .resolve_native_program(name, &parts)
                .map_err(|error| JsError::validation(error.to_string()))?
            {
                return self.prepare_native_script(native);
            }
        }
        self.require_source_compilation(&program)?;
        if let Some(goal) = &cache_key
            && let Some(kept) = self.kept_script(source, name, goal, origin)
        {
            return Ok(kept);
        }
        // A compilation the host may keep runs from its kept form after it (`kept_script`
        // below), so its parse, analysis, code generation and encoding are scratch: their large
        // blocks come from the scratch arena, whose pages go back as one span once the program
        // is kept, instead of leaving holes among the run's long-lived tables in the thread's
        // malloc arena.
        let scratch = cache_key.is_some().then(ScratchPhase::begin);
        // A program keeping only static text cannot compile its functions again from it. One
        // that runs from its kept form encodes each record its load releases.
        let released = if cache_key.is_some() {
            crate::compile::ReleasedRecords::Encoded
        } else {
            crate::compile::ReleasedRecords::Dropped
        };
        let compiled = crate::Engine::specialize_host_script_provided(
            source, name, &*self, options, released, true, provided,
        );
        let mut residual = compiled.map_err(|diagnostics| {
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
            self.syntax_error_result(&program, &message)
                .expect_err("specialized host-script syntax errors must throw")
                .with_compile_failure(kind)
        })?;
        if let (Some(source), Some((line_offset, column_offset))) = (&mut residual.source, origin) {
            source.line_offset = line_offset;
            source.column_offset = column_offset;
        }
        if let (Some(source), Some((text, base))) = (&mut residual.source, retained) {
            source.text = text;
            source.base = base;
        }
        let mut residual = self.intern_program_atoms(residual);
        // Kept before its records are released: encoding reads every record. Every distinct
        // text a user runs adds an entry; a store that fails (a full disk) keeps the cache
        // as it was, and costs only the compilation it would have saved.
        crate::compile::compile_phase_boundary(crate::compile::CompilePhase::Encoding);
        if let Some(goal) = &cache_key
            && let Some(mut bytes) = self.encode_compact_program(&residual)
        {
            crate::bytecode::append_kept_source(&mut bytes, source);
            let mode = self.specialization_part();
            if self.host.keeps_compiled_programs() {
                self.host
                    .keep_compiled_program(name, &[mode, goal, source], &bytes);
            }
            // The program then runs from its kept form, as every later run of the text does,
            // whether or not the host could keep it: one execution path for an entry, never one
            // for a writable cache and another without (a run with no cache had kept every
            // recursive function in its unlowered tier, fib(32) 8x slower, all tiers). Its
            // records decode on first call from the host's mapped entry, which the host can
            // page out, or from these bytes where the host kept none (V8-v7 MemoryFirst max
            // RSS of a cold entry, static x86_64, 5 pairs, 2026-10-24: NavierStokes 4708 ->
            // 4172 KiB, RayTrace 3332 -> 3016, Crypto 3480 -> 3292, RegExp 6228 -> 6028; a
            // whole cold typescript-eslint run's CPU unchanged).
            let kept = self.kept_script(source, name, goal, origin).or_else(|| {
                self.decode_kept_script(Rc::new(bytes) as crate::KeptBytes, source, name, origin)
            });
            if let Some(kept) = kept {
                drop(residual);
                drop(scratch);
                return Ok(kept);
            }
        }
        // Its final source is settled, so a function compiles again from it on first call.
        #[cfg(feature = "profile-aggregate")]
        let retain_profile_records = crate::vm::switches::profile_retain_bytecode();
        #[cfg(not(feature = "profile-aggregate"))]
        let retain_profile_records = false;
        if !retain_profile_records {
            residual.release_replayable_records();
        }
        drop(scratch);
        Ok(crate::PreparedScript {
            program: Rc::new(residual),
            #[cfg(feature = "native-execution")]
            native: None,
        })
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
            return Err(self.type_error(&context, "dynamic program store is full".into()));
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
        script.state.program.atoms.belongs_to(&self.atom_sequence)
            && self.programs.owns_script(&script.state)
    }

    pub(crate) fn prepared_script_is_current(&self, prepared: &crate::PreparedScript) -> bool {
        prepared.program.atoms.belongs_to(&self.atom_sequence)
    }
}
