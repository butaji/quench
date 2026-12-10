use super::*;

impl<'a> Compiler<'a> {
    /// The captured scopes of `scopes`, innermost first. A scope's names are resolved once per
    /// enclosing chain and shared by every function closing over it.
    /// Completes the name bindings of every function a dynamic name lookup may consult
    /// (`capture_layout::dynamic_name_scopes`), of every function private member access
    /// resolves through, and of the root; the rest keep their direct bindings, as no lookup
    /// reaches their captured names.
    pub(super) fn resolve_name_bindings(
        &mut self,
        functions: &mut [Option<BcFunction>],
        reachable: &crate::bitset::BitSet,
    ) {
        for (id, function) in functions.iter_mut().enumerate() {
            let Some(function) = function else { continue };
            let Some(deferred) = self.names.deferred_name_bindings.remove(&(id as u32)) else {
                continue;
            };
            if id != crate::vm::ROOT_FUNCTION_ID as usize
                && !reachable.contains(id)
                && !deferred.names_private_members
            {
                continue;
            }
            let captured = self.captured_names(deferred.scopes.levels());
            let mut hidden: Vec<Atom> = deferred
                .function_scope
                .into_iter()
                .filter(|atom| captured.as_ref().is_some_and(|names| names.contains(*atom)))
                .collect();
            hidden.sort_unstable();
            function.name_bindings =
                crate::bytecode::NameBindings::new(deferred.direct, hidden, captured);
        }
    }

    pub(super) fn captured_names(
        &mut self,
        scopes: &[std::rc::Rc<capture_scope::CaptureScope>],
    ) -> Option<std::rc::Rc<crate::bytecode::CapturedNames>> {
        if scopes
            .len()
            .checked_sub(1)
            .is_some_and(|deepest| u16::try_from(deepest).is_err())
        {
            self.reject(
                Span::default(),
                "eval capture depth exceeds residual encoding",
            );
            return None;
        }
        let mut outer: Option<std::rc::Rc<crate::bytecode::CapturedNames>> = None;
        for scope in scopes.iter().rev() {
            outer = Some(self.captured_level(scope, outer));
        }
        outer
    }

    /// The captured names of one scope level over `outer`, shared through `captured_name_scopes`.
    fn captured_level(
        &mut self,
        scope: &std::rc::Rc<capture_scope::CaptureScope>,
        outer: Option<std::rc::Rc<crate::bytecode::CapturedNames>>,
    ) -> std::rc::Rc<crate::bytecode::CapturedNames> {
        let key = (
            std::rc::Rc::as_ptr(scope) as usize,
            outer
                .as_ref()
                .map(|outer| std::rc::Rc::as_ptr(outer) as usize),
        );
        if let Some((_, level)) = self.captured_name_scopes.get(&key) {
            return level.clone();
        }
        let bindings = self.captured_scope_bindings(scope);
        let level = std::rc::Rc::new(crate::bytecode::CapturedNames::new(bindings, outer));
        // The scope and the outer chain stay alive with the key, so neither
        // address is reused while it names this entry.
        self.captured_name_scopes
            .insert(key, (scope.clone(), level.clone()));
        level
    }

    /// One captured scope's bindings, sorted by atom. Lexical markers own mutability and
    /// declaration conflicts, so ordinary captures are added only for names they leave.
    pub(super) fn captured_scope_bindings(
        &mut self,
        scope: &capture_scope::CaptureScope,
    ) -> Vec<crate::bytecode::EvalBinding> {
        let mut visible = crate::bitset::BitSet::default();
        let mut bindings = self.lexical_capture_bindings(scope, &mut visible);
        for (atom, slot) in scope.iter() {
            if self.atoms[atom as usize].contains('\0') || !visible.insert_growing(atom as usize) {
                continue;
            }
            bindings.push(crate::bytecode::EvalBinding {
                atom,
                location: capture_location(slot),
                with_depth: 0,
                kind: LexicalBindingKind::Mutable,
                declaration: crate::bytecode::EvalBindingDeclaration::Variable,
            });
        }
        crate::bytecode::EvalBinding::sort_by_atom(&mut bindings);
        bindings
    }

    /// The bindings of the scope's lexical markers, each recorded in `visible` by its atom.
    fn lexical_capture_bindings(
        &mut self,
        scope: &capture_scope::CaptureScope,
        visible: &mut crate::bitset::BitSet,
    ) -> Vec<crate::bytecode::EvalBinding> {
        let mut bindings = Vec::new();
        for (marker, slot) in scope.iter() {
            // Only a capture-prefixed name is copied: most scope entries are not captures.
            let Some((kind, name)) = LexicalBindingKind::ALL.into_iter().find_map(|kind| {
                self.atoms[marker as usize]
                    .strip_prefix(kind.capture_prefix())
                    .map(|name| (kind, name.to_owned()))
            }) else {
                continue;
            };
            let atom = self.atom(&name);
            if !visible.insert_growing(atom as usize) {
                continue;
            }
            let catch_marker = format!("{CATCH_CAPTURE_PREFIX}{name}");
            bindings.push(crate::bytecode::EvalBinding {
                atom,
                location: capture_location(slot),
                with_depth: 0,
                kind,
                declaration: self.lexical_declaration(scope, &catch_marker),
            });
        }
        bindings
    }

    /// A captured lexical binding declared by a catch parameter when its catch marker is in scope.
    pub(super) fn lexical_declaration(
        &self,
        scope: &capture_scope::CaptureScope,
        catch_marker: &str,
    ) -> crate::bytecode::EvalBindingDeclaration {
        if self
            .atoms
            .find(catch_marker)
            .is_some_and(|marker| scope.contains_key(&marker))
        {
            crate::bytecode::EvalBindingDeclaration::CatchParameter
        } else {
            crate::bytecode::EvalBindingDeclaration::Lexical
        }
    }

    pub(super) fn annex_b_collisions(&self, body: &[Statement<'_>]) -> early::AnnexBCollisions {
        early::annex_b_lexical_collisions(body, &self.script.eval_annex_b_collisions)
    }

    pub(super) fn new(
        source: &'a str,
        text: &'a str,
        mode: SpecializationMode,
        atom_prefix: &'a dyn AtomPrefix,
        private_name_ids: FxHashMap<(u32, u32), u32>,
    ) -> Self {
        let atoms = CompilerAtoms::new(atom_prefix, source.len() / SOURCE_BYTES_PER_ATOM_HINT);
        Self {
            source,
            text,
            type_names: None,
            checked_parameters: typescript::checked_parameters(text),
            mode,
            root_strict: false,
            eval_context: None,
            root_lexical_atoms: std::borrow::Cow::Borrowed(&[]),
            atoms,
            private_name_ids,
            sites: Default::default(),
            lazy: Default::default(),
            replays: Default::default(),
            names: Default::default(),
            private_name_references: 0,
            captured_name_scopes: FxHashMap::default(),
            prototype_unobservable: FxHashSet::default(),
            script: Default::default(),
            constants: SiteTable::default(),
            functions: replay::FunctionTable::default(),
            errors: vec![],
            #[cfg(feature = "verify-replay")]
            free_names: FxHashMap::default(),
            deferred_rewrite_code: 0,
            kept_rewrites: Vec::new(),
            scratch: CompileScratch::default(),
            source_type: oxc_span::SourceType::default(),
            first_call: first_call::Stubs::default(),
        }
    }

    /// The next index of every table and counter.
    pub(super) fn cursors(&self) -> replay::TableCursors {
        replay::TableCursors {
            functions: self.functions.len() as u32,
            constants: self.constants.len() as u32,
            cache_sites: self.sites.cache_sites,
            template_sites: self.sites.template_sites,
            method_sites: self.sites.method_sites.len() as u32,
            field_sites: self.sites.field_sites.len() as u32,
            object_sites: self.sites.object_sites.len() as u32,
            regexp_literal_sites: self.sites.regexp_literal_sites.len() as u32,
            literal_templates: self.sites.literal_templates.len() as u32,
        }
    }

    /// Moves a replay to `cursors`, where the load stood at the same point.
    pub(super) fn seek(&mut self, cursors: replay::TableCursors) {
        self.functions.seek(cursors.functions);
        self.constants.skip_to(cursors.constants as usize);
        self.sites.cache_sites = cursors.cache_sites;
        self.sites.template_sites = cursors.template_sites;
        self.sites
            .method_sites
            .skip_to(cursors.method_sites as usize);
        self.sites.field_sites.skip_to(cursors.field_sites as usize);
        self.sites
            .object_sites
            .skip_to(cursors.object_sites as usize);
        self.sites
            .regexp_literal_sites
            .skip_to(cursors.regexp_literal_sites as usize);
        self.sites
            .literal_templates
            .skip_to(cursors.literal_templates as usize);
    }

    /// In a replay, the id of a function nested in the replayed one, past whose compilation
    /// the replay moves: the load compiled it, and it keeps that record.
    pub(super) fn skip_replayed_child(&mut self) -> Option<u32> {
        let (target, exits) = self.replays.replay_target?;
        let id = self.functions.len() as u32;
        if id == target {
            return None;
        }
        self.seek(exits[id as usize]);
        Some(id)
    }

    /// Notes where the tables stand once function `id` and those nested in it are compiled.
    pub(super) fn record_function_exit(&mut self, id: u32) {
        if self.replays.replay_target.is_some() {
            return;
        }
        let facts = self
            .functions
            .get(id)
            .map(|function| capture_layout::FunctionFacts::of(function, &self.atoms))
            .expect("a function's record exists once it is compiled");
        let cursors = self.cursors();
        self.replays.function_exits.set(id, cursors);
        self.replays.function_facts.set(id, facts);
    }

    /// Notes a function expression called where it is made: `(function () {})()`, an arrow
    /// likewise, or either through `.call` or `.apply`; or one marked as about to run by
    /// parentheses, as engines read `(function () {})`. A replay of it would only compile it
    /// again a moment after its load did.
    pub(super) fn note_invoked_callee(&mut self, callee: &Expression<'_>) {
        let callee = match callee.without_parentheses() {
            Expression::StaticMemberExpression(member)
                if matches!(member.property.name.as_str(), "call" | "apply") =>
            {
                member.object.without_parentheses()
            }
            callee => callee,
        };
        match callee {
            Expression::FunctionExpression(function) => {
                self.names.invoked_functions.insert(function.span.start);
            }
            Expression::ArrowFunctionExpression(arrow) => {
                self.names.invoked_functions.insert(arrow.span.start);
            }
            _ => {}
        }
    }

    /// Keeps how function `id` was compiled from `entry`, unless it resolved private names:
    /// their identities are numbered over the whole program, which a replay does not see.
    pub(super) fn record_replay_call(
        &mut self,
        id: u32,
        entry: replay::TableCursors,
        private_names: (u64, usize),
        call: replay::ReplayCall,
    ) {
        let invoked = self
            .functions
            .get(id)
            .and_then(|function| function.source_span)
            .is_some_and(|span| self.names.invoked_functions.remove(&span.start));
        if self.replays.replay_target.is_none()
            && self.replays.replayable_source
            && !invoked
            && !self.encloses_nested_stub(id, self.replays.function_exits.at(id).functions)
            && private_names == (self.private_name_references, self.private_name_ids.len())
        {
            self.replays.replay_calls.insert(id, (entry, call));
            self.finish_early(id);
        }
    }

    /// Finishes replayable function `id` as soon as it is compiled and releases its record,
    /// so a program's records never all exist beside its tree. Only a function that, with
    /// every function nested in it, resolves names statically, inside no function that may
    /// give it binding sites: its layout then depends on nothing compiled after it.
    /// Adds a function that finished early to the load encoding, when one is kept.
    pub(super) fn add_load_encoding(&mut self, id: u32, function: &BcFunction) {
        if let Some(encoding) = &mut self.replays.load_encoding {
            let tables = LoadTables {
                atoms: &self.atoms,
                functions: &self.functions,
                superinstructions: self.sites.superinstructions.as_slice(),
            };
            encoding.add(id, function, &tables);
        }
    }

    /// Whether the function `id` may not finish early: the bindings around it are dynamic, or
    /// its code has a dynamic access, a `with`, or binding sites.
    pub(super) fn early_finish_blocked(&self, id: u32) -> bool {
        if !self.replays.replayable_source || self.names.dynamic_binding_scopes != 0 {
            return true;
        }
        let exit = self.replays.function_exits.at(id).functions as usize;
        self.replays
            .function_facts
            .range(id, exit as u32)
            .iter()
            .any(|facts| facts.dynamic_access || facts.contains_with || facts.binding_sites)
    }

    /// The capture layout of the function `id` finished early, whose code is `function` and whose
    /// span ends at `exit`.
    pub(super) fn early_capture_layout(
        &self,
        id: u32,
        function: &crate::bytecode::Function,
        exit: usize,
    ) -> capture_layout::LayoutInputs {
        let captured = capture_layout::captured_by(
            id as usize,
            self.replays.function_facts.as_slice(),
            id as usize + 1..exit,
        );
        capture_layout::LayoutInputs {
            captured: capture_layout::complete_captured(
                captured,
                capture_layout::mapped_arguments(function),
            ),
            dynamic_descendant: false,
            split_root: false,
            declared_captures: Vec::new(),
        }
    }

    pub(super) fn finish_early(&mut self, id: u32) {
        #[cfg(feature = "profile-aggregate")]
        if crate::vm::switches::profile_retain_bytecode() {
            // A function-level profile needs each replayable function's instruction records.
            return;
        }
        if self.early_finish_blocked(id) {
            return;
        }
        let exit = self.replays.function_exits.at(id).functions as usize;
        let Some(mut function) = self.functions.take(id) else {
            return;
        };
        let (entry, call) = self.replays.take_call(id);
        let layout = self.early_capture_layout(id, &function, exit);
        let arguments_slot = function.arguments_slot;
        capture_layout::apply_function(&mut function, id as usize, &layout, &self.atoms);
        let rewrite = self.start_early_rewrite(id, &mut function);
        self.settle_early(&rewrite, &mut function);
        self.add_load_encoding(id, &function);
        self.replays.early_replays.insert(
            id,
            replay::FunctionReplay {
                entry,
                call,
                layout,
                arguments_slot,
                rewrite,
            },
        );
        // Name bindings are resolved only for functions a dynamic lookup reaches.
        self.names.deferred_name_bindings.remove(&id);
        self.functions.release(id, function);
        // Its rewrites and the `undefined` constant may have added sites: a replay of the
        // function making it skips past them too.
        *self.replays.function_exits.at_mut(id) = self.cursors();
    }
}

/// The location of a binding captured in the innermost frame at `slot`.
fn capture_location(slot: u16) -> crate::bytecode::EvalBindingLocation {
    crate::bytecode::EvalBindingLocation::Capture { depth: 0, slot }
}
