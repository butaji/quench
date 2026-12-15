use super::*;

impl<'a> Compiler<'a> {
    /// Records the comments and goal of the program being compiled as its script facts.
    fn record_script_facts(&mut self, program: &Program<'_>, module_goal: bool) {
        self.script.source_comments = program
            .comments
            .iter()
            .map(|comment| comment.span)
            .collect();
        self.script.module_goal = module_goal;
    }

    pub(super) fn program(
        mut self,
        program: &Program<'_>,
        module_goal: bool,
        inherited_strict: bool,
    ) -> Result<(Self, ModuleParts), Vec<Diagnostic>> {
        self.record_script_facts(program, module_goal);
        let module_parts = self.module_parts(program, module_goal);
        let use_strict = program
            .directives
            .iter()
            .any(|directive| directive.directive == "use strict");
        self.root_strict = module_goal || inherited_strict || use_strict;
        let async_module = module_goal && has_top_level_await(&program.body);
        self.reserve_early_errors(program);
        let (lexical, immutable) = self.global_declaration_atoms(program, module_goal);
        let options = self.root_options(program, async_module);
        self.compile_function(
            None,
            &[],
            FunctionBody::Statements(&program.body),
            &capture_scope::ScopeChain::new(Vec::new()),
            None,
            options,
        );
        self.install_global_declarations(
            program,
            lexical,
            immutable,
            inherited_strict || use_strict,
        );
        if !self.errors.is_empty() {
            return Err(self.errors);
        }
        Ok((self, module_parts))
    }

    /// The residual program of the functions `program` emitted.
    pub(super) fn finish(
        mut self,
        module: ModuleParts,
    ) -> Result<ResidualProgram, Vec<Diagnostic>> {
        let lowered = self.lower_program(module);
        Ok(self.assemble_program(lowered))
    }

    /// Lowers the functions `lowered_here` selects and settles the dispatch of the rest.
    pub(super) fn lower_program_functions(
        &mut self,
        functions: &mut [Option<BcFunction>],
        undefined_constant: u32,
        lowered_here: &impl Fn(usize) -> bool,
    ) {
        for (id, function) in functions.iter_mut().enumerate() {
            let Some(function) = function else { continue };
            if lowered_here(id) {
                let solved = self.lower_function(function, undefined_constant);
                function.register_roots = liveness::register_roots_from(
                    function,
                    self.sites.method_sites.as_slice(),
                    self.sites.field_sites.as_slice(),
                    self.sites.superinstructions.as_slice(),
                    solved,
                );
            } else {
                self.settle_dispatch_only(function);
            }
            function.shrink_to_fit();
        }
    }

    /// Adds the replayable functions' calls to `replays`, which holds the early ones.
    pub(super) fn add_replayable_calls(
        &mut self,
        mut replays: crate::dense_map::DenseMap<replay::FunctionReplay>,
        dynamic: &crate::bitset::BitSet,
        reachable: &crate::bitset::BitSet,
        functions: &[Option<BcFunction>],
        layout_inputs: &[capture_layout::LayoutInputs],
    ) -> crate::dense_map::DenseMap<replay::FunctionReplay> {
        if self.replays.replayable_source {
            for (id, (entry, call)) in std::mem::take(&mut self.replays.replay_calls) {
                if dynamic.contains(id as usize) || reachable.contains(id as usize) {
                    continue;
                }
                let Some(function) = functions[id as usize].as_ref() else {
                    continue;
                };
                replays.insert(
                    id,
                    replay::FunctionReplay {
                        entry,
                        call,
                        layout: layout_inputs[id as usize].clone(),
                        arguments_slot: function.arguments_slot,
                        rewrite: replay::Rewrite::Loaded(replay::RewriteStart {
                            field_sites: 0,
                            superinstructions: 0,
                        }),
                    },
                );
            }
        }
        replays
    }

    pub(super) fn atom(&mut self, text: &str) -> Atom {
        self.atoms.intern(text)
    }

    /// The atom marking a captured binding of `source` with `kind` (`None` for a catch
    /// parameter's), recorded so the capture scope finds it without spelling it again.
    pub(super) fn capture_marker(
        &mut self,
        kind: Option<crate::bytecode::LexicalBindingKind>,
        source: Atom,
    ) -> Atom {
        if let Some(marker) = self.names.capture_markers.get(&(kind, source)) {
            return *marker;
        }
        let prefix = kind.map_or(CATCH_CAPTURE_PREFIX, |kind| kind.capture_prefix());
        let marker = self.atom(&format!("{prefix}{}", &self.atoms[source.index()]));
        self.names.capture_markers.insert((kind, source), marker);
        marker
    }

    pub(super) fn private_name_atom(&mut self, span: Span) -> Atom {
        self.private_name_references += 1;
        let name = match self.private_name_ids.get(&(span.start, span.end)) {
            Some(id) => {
                let label = self.private_name_label(span, *id);
                let identity = format!("\0quench:private:{}:{id}:{label}", self.source);
                if let Some(override_name) = self.names.private_name_overrides.get(id) {
                    override_name.clone()
                } else {
                    identity
                }
            }
            None => {
                self.reject(span, "OXC did not resolve a private name identity");
                "\0quench:private:unresolved".to_owned()
            }
        };
        self.atom(&name)
    }

    pub(super) fn private_name_is_overridden(&self, atom: Atom) -> bool {
        self.names
            .private_name_overrides
            .values()
            .any(|name| self.atoms.find(name) == Some(atom))
    }

    pub(super) fn source_span(&self, span: Span) -> Option<crate::bytecode::SourceSpan> {
        self.text.get(span.start as usize..span.end as usize)?;
        Some(crate::bytecode::SourceSpan {
            start: span.start,
            end: span.end,
        })
    }

    pub(super) fn private_name_label(&self, span: Span, id: u32) -> String {
        if let Some(label) = self.names.private_name_labels.get(&(span.start, span.end)) {
            return label.clone();
        }
        let label = |span: Span| {
            let source = self.text.get(span.start as usize..span.end as usize)?;
            let source = source.strip_prefix('#').unwrap_or(source);
            (!source.is_empty()).then(|| source.to_owned())
        };
        label(span)
            .or_else(|| {
                self.private_name_ids
                    .iter()
                    .find_map(|((start, end), candidate)| {
                        (*candidate == id)
                            .then(|| label(Span::new(*start, *end)))
                            .flatten()
                    })
            })
            .unwrap_or_default()
    }

    pub(super) fn reserve_auto_accessor_name(&mut self, span: Span) {
        let id = self
            .private_name_ids
            .values()
            .copied()
            .max()
            .map_or(0, |current| current + 1);
        self.private_name_ids.insert((span.start, span.end), id);
        // Auto-accessor storage has an identity but no source-visible private
        // identifier. Direct eval must not project it into its lexical names.
        self.names
            .private_name_labels
            .insert((span.start, span.end), String::new());
    }

    pub(super) fn private_name_text(&mut self, span: Span) -> String {
        let atom = self.private_name_atom(span);
        self.atoms[atom.index()].to_string()
    }

    pub(super) fn constant(&mut self, value: Constant) -> u32 {
        if let Some(index) = self
            .sites
            .constant_index
            .get(ConstantKey::from(&value), &self.constants)
        {
            // A replay finds every constant; one at its cursor was added here at load.
            if index as usize == self.constants.len() {
                self.constants.push(value);
            }
            return index;
        }
        let index = self.constants.len() as u32;
        self.sites
            .constant_index
            .insert(ConstantKey::from(&value), index);
        self.constants.push(value);
        index
    }

    pub(super) fn regexp_literal_site(
        &mut self,
        pattern_constant: u32,
        flags_constant: u32,
        receiver: bool,
    ) -> u32 {
        let index = self.sites.regexp_literal_sites.len() as u32;
        self.sites
            .regexp_literal_sites
            .push(crate::bytecode::RegExpLiteralSite {
                pattern_constant,
                flags_constant,
                receiver,
            });
        index
    }

    pub(super) fn constant_run(&mut self, values: Vec<Constant>) -> u32 {
        let start = self.constants.len() as u32;
        for value in values {
            let index = self.constants.len() as u32;
            // A replay's index already holds every constant, so it is only read.
            if self
                .sites
                .constant_index
                .get(ConstantKey::from(&value), &self.constants)
                .is_none()
            {
                self.sites
                    .constant_index
                    .insert(ConstantKey::from(&value), index);
            }
            self.constants.push(value);
        }
        start
    }

    pub(super) fn cache_site(&mut self) -> u16 {
        if self.sites.cache_sites < crate::bytecode::UNIQUE_CACHE_SITES {
            self.sites.cache_sites += 1;
            return self.sites.cache_sites - 1;
        }
        // Past the unique sites the program spans the whole site space: the name-shared
        // sites and the shared uncached one.
        self.sites.cache_sites = crate::bytecode::SHARED_UNCACHED_SITE + 1;
        crate::bytecode::SHARED_UNCACHED_SITE
    }

    /// The site a named load or store of `atom` shares past the unique sites
    /// (`NAME_SHARED_CACHE_SITES`): the load gives one on first use, and a replay reads the
    /// load's, so a replayed function makes the record its load made. A load that used them
    /// all keeps the shared uncached site.
    pub(super) fn name_shared_cache_site(&mut self, access: NamedAccess, atom: Atom) -> u16 {
        const SHARED: u16 = crate::bytecode::SHARED_UNCACHED_SITE;
        match &mut self.sites.name_shared_sites {
            NameSharedSites::Replay(sites) => sites.get(&(access, atom.raw())).copied().unwrap_or(SHARED),
            NameSharedSites::Chunk(load, chunks) => load
                .get(&(access, atom.raw()))
                .copied()
                .unwrap_or_else(|| chunks.site(access, atom)),
            NameSharedSites::Load { sites, next } => {
                if let Some(&site) = sites.get(&(access, atom.raw())) {
                    return site;
                }
                if *next == SHARED {
                    return SHARED;
                }
                let site = *next;
                *next += 1;
                sites.insert((access, atom.raw()), site);
                site
            }
        }
    }

    /// The cache site instruction `op` keeps for `site`: a named field load or store emitted
    /// with the shared uncached site takes its name's shared one instead.
    pub(super) fn emitted_cache_site(
        &mut self,
        op: Op,
        base: Register,
        site: Register,
        imm: u32,
    ) -> Register {
        if site != Register::from_raw(crate::bytecode::SHARED_UNCACHED_SITE) {
            return site;
        }
        let access =
            if op.traits().has(Traits::FIELD_LEAF) && base != Register::from_raw(crate::bytecode::FieldBase::NESTED) {
                NamedAccess::Load
            } else if op
                .traits()
                .has(Traits::SLOPPY_STORE.union(Traits::STRICT_STORE))
            {
                NamedAccess::Store
            } else {
                return site;
            };
        Register::from_raw(self.name_shared_cache_site(access, Atom::from_raw(imm)))
    }

    pub(super) fn template_site(&mut self) -> u32 {
        let site = self.sites.template_sites;
        self.sites.template_sites = site
            .checked_add(1)
            .expect("template-site address space exhausted");
        site
    }

    pub(super) fn flatten_method_sites(
        sites: Vec<MethodSiteSpec>,
    ) -> (Vec<MethodSite>, Vec<Register>) {
        let argument_capacity = sites.iter().map(|site| site.2.len()).sum();
        let mut arguments = Vec::with_capacity(argument_capacity);
        let metadata = sites
            .into_iter()
            .map(|(atom, cache, values, receiver_path)| {
                let argument_start = arguments.len() as u32;
                let argument_count = values.len() as u16;
                arguments.extend(values);
                MethodSite {
                    atom,
                    cache_site: cache,
                    argument_start,
                    argument_count,
                    receiver_path: receiver_path.into(),
                }
            })
            .collect();
        (metadata, arguments)
    }
    pub(super) fn reject(&mut self, span: Span, message: impl Into<String>) {
        self.errors.push(Diagnostic {
            kind: DiagnosticKind::Compilation,
            source: self.source.into(),
            message: message.into(),
            span,
        });
    }
    pub(super) fn reject_syntax(&mut self, span: Span, message: impl Into<String>) {
        self.errors.push(Diagnostic {
            kind: DiagnosticKind::Syntax,
            source: self.source.into(),
            message: message.into(),
            span,
        });
    }
}
