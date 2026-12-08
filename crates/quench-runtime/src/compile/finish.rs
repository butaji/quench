//! The end of a program's compile (`Compiler::finish`): its functions are laid out and lowered,
//! then the residual program is assembled from its tables, each sized by the first-call room.

use super::*;
use crate::bytecode::append_vec::AppendVec;
use crate::dense_map::DenseMap;

/// The functions a program's load released, by id: each is kept as its header and replay state.
pub(super) type ReleasedFunctions = DenseMap<Box<function_table::ReleasedFunction>>;

/// A program's functions once they are laid out and lowered, ready to become its tables.
pub(super) struct LoweredProgram {
    functions: Vec<Option<BcFunction>>,
    released: ReleasedFunctions,
    replays: DenseMap<replay::FunctionReplay>,
    closure_reads: Option<std::rc::Rc<crate::bytecode::ClosureReads>>,
    module: ModuleParts,
    lower_at_load: bool,
}

/// Whether function `id` is lowered at load (`lowers_at_load`): every one when lowering is
/// eager, and the root, which runs as soon as the program does.
fn lowered_here(lower_at_load: bool, id: usize) -> bool {
    lower_at_load || id == crate::vm::ROOT_FUNCTION_ID as usize
}

/// The site tables of a residual program, each sized by its first-call room.
struct SiteTables {
    constants: AppendVec<Constant>,
    method_sites: AppendVec<MethodSite>,
    method_arguments: AppendVec<Register>,
    field_sites: AppendVec<FieldSite>,
    object_sites: AppendVec<ObjectSite>,
    regexp_literal_sites: AppendVec<crate::bytecode::RegExpLiteralSite>,
    literal_templates: AppendVec<Box<[crate::bytecode::LiteralStep]>>,
    superinstructions: AppendVec<Superinstruction>,
    site_counts: crate::bytecode::SiteCount,
}

impl<T: Clone> SiteTable<'_, T> {
    /// The table's entries, in a table with `headroom` to grow into (`AppendVec::with_headroom`).
    fn into_headroom(self, headroom: usize) -> AppendVec<T> {
        AppendVec::with_headroom(self.into_vec(), headroom)
    }
}

impl Compiler<'_> {
    /// Lays out and lowers the program's functions: the released ones stay as their headers,
    /// and the rest take their capture layouts, replays and lowered code.
    pub(super) fn lower_program(&mut self, mut module: ModuleParts) -> LoweredProgram {
        let (mut functions, mut released) = self.take_functions();
        let (closure_reads, replays) = self.lay_out_program(&module, &mut functions, &mut released);
        self.script.declared_types.apply_parameters(&mut functions);
        // Lowering adds no table entries, so a record waits for it until its first read
        // (`ResidualProgram::function`), which most of a bundle's functions never have; the
        // header's dispatch class is settled here. The root, which runs as soon as the program
        // does, lowers here, and every record does under `verify-replay`, as each replay it
        // compares with is lowered.
        let undefined_constant = self.constant(Constant::Undefined);
        let lower_at_load = lowers_at_load();
        self.lower_program_functions(&mut functions, undefined_constant, &|id: usize| {
            lowered_here(lower_at_load, id)
        });
        #[cfg(feature = "profile-memory")]
        self.report_lowered_functions(&functions, &released, lower_at_load, undefined_constant);
        // Built by pushes, so each may hold doubling slack the program would keep for good.
        module.requests.shrink_to_fit();
        module.imports.shrink_to_fit();
        LoweredProgram {
            functions,
            released,
            replays,
            closure_reads,
            module,
            lower_at_load,
        }
    }

    /// Lays the program's facts out over its functions: their closure reads, name bindings and
    /// capture layouts, and the replays they join.
    fn lay_out_program(
        &mut self,
        module: &ModuleParts,
        functions: &mut [Option<BcFunction>],
        released: &mut ReleasedFunctions,
    ) -> (
        Option<std::rc::Rc<crate::bytecode::ClosureReads>>,
        DenseMap<replay::FunctionReplay>,
    ) {
        let facts = std::mem::take(&mut self.replays.function_facts).into_vec();
        let dynamic = capture_layout::dynamic_name_resolution(&facts);
        let reachable = capture_layout::dynamic_name_scopes(&facts, &dynamic);
        // A replay compiles one function and records no facts; it keeps no program. A class
        // constructor runs its instance initializer on its own environment
        // (`Vm::initialize_this_binding`); a released constructor's link is not at hand.
        // A private name is found by walking the environment chain from the activation that
        // uses it (`Vm::private_home`), and no capture records that walk, so a program that names
        // any private member reads each closure's whole chain.
        let names_private_members = self.private_name_references != 0;
        let closure_reads = closure_reads_of(
            &facts,
            functions,
            released,
            &reachable,
            names_private_members,
        );
        self.resolve_name_bindings(functions, &reachable);
        let mut layout_inputs = capture_layout::inputs(&facts, &dynamic, |id| {
            functions[id]
                .as_ref()
                .and_then(capture_layout::mapped_arguments)
        });
        self.split_root_layout(&mut layout_inputs, functions, module);
        let replays =
            self.lay_out_functions(functions, released, &dynamic, &reachable, &layout_inputs);
        (closure_reads, replays)
    }

    /// The residual program of the lowered functions, with its tables sized by the first-call
    /// room. The program is checked as it is assembled.
    pub(super) fn assemble_program(&mut self, mut lowered: LoweredProgram) -> ResidualProgram {
        let room = std::mem::take(&mut self.first_call.room);
        let atoms = self.atoms.table();
        let sites = self.site_tables(&room);
        let nested = std::mem::take(&mut self.first_call.nested);
        let program = ResidualProgram {
            specialized: self.mode == SpecializationMode::Enabled,
            kind: self.program_kind(),
            declared_types: self.program_declared_types(),
            source_name: self.source.to_owned(),
            source: Some(self.program_source()),
            functions: self.function_slots(&mut lowered, &room),
            template_sites: self.sites.template_sites,
            replay: self.program_replay(&atoms, lowered.replays, &lowered.released),
            rewrite_ranges: self.rewrite_ranges(&room),
            first_call_scopes: AppendVec::with_headroom(nested, room.nested_stubs()),
            module_requests: lowered.module.requests,
            module_imports: lowered.module.imports,
            module_link_plan: lowered.module.link_plan,
            closure_reads: lowered.closure_reads,
            constants: sites.constants,
            method_sites: sites.method_sites,
            method_arguments: sites.method_arguments,
            field_sites: sites.field_sites,
            object_sites: sites.object_sites,
            regexp_literal_sites: sites.regexp_literal_sites,
            literal_templates: sites.literal_templates,
            superinstructions: sites.superinstructions,
            cache_sites: sites.site_counts,
            encoded_records: None,
            validated: Default::default(),
            undefined_constant: Default::default(),
            wasm_lazy: None,
            load_encoding: crate::bytecode::LoadRecords::new(self.replays.load_encoding.take()),
            atoms,
        };
        Self::check_footprint(&program);
        program
    }

    /// The site tables of the program, each with the headroom its first-call room reserves: the
    /// methods' flattened into their sites and arguments.
    fn site_tables(&mut self, room: &first_call::ChunkRoom) -> SiteTables {
        let code = self.deferred_rewrite_code + room.code();
        let (method_sites, method_arguments) =
            Self::flatten_method_sites(std::mem::take(&mut self.sites.method_sites).into_vec());
        SiteTables {
            constants: std::mem::take(&mut self.constants).into_headroom(room.constants()),
            method_sites: AppendVec::with_headroom(method_sites, room.method_sites()),
            method_arguments: AppendVec::with_headroom(method_arguments, room.method_arguments()),
            field_sites: std::mem::take(&mut self.sites.field_sites)
                .into_headroom(code / FIELD_SITE_WINDOW + room.field_sites() + 1),
            object_sites: std::mem::take(&mut self.sites.object_sites)
                .into_headroom(room.object_sites()),
            regexp_literal_sites: std::mem::take(&mut self.sites.regexp_literal_sites)
                .into_headroom(room.regexp_literal_sites()),
            literal_templates: std::mem::take(&mut self.sites.literal_templates)
                .into_headroom(room.literal_templates()),
            superinstructions: std::mem::take(&mut self.sites.superinstructions)
                .into_headroom(code / SUPERINSTRUCTION_WINDOW + 1),
            site_counts: crate::bytecode::SiteCount::with_capacity(
                self.sites.cache_sites,
                room.cache_capacity(self.sites.cache_sites),
            ),
        }
    }

    /// The program's rewrites: those still pending, and those it keeps.
    fn rewrite_ranges(&mut self, room: &first_call::ChunkRoom) -> replay::RewriteRanges {
        replay::RewriteRanges::new(
            self.rewrites_pend(room),
            std::mem::take(&mut self.kept_rewrites),
        )
    }

    /// The program's functions as its compiled records, with the released ones apart.
    fn take_functions(&mut self) -> (Vec<Option<BcFunction>>, ReleasedFunctions) {
        // A function finished during the load has only its header left; the passes below
        // finish the others.
        let mut released = ReleasedFunctions::default();
        let functions = std::mem::take(&mut self.functions)
            .into_entries()
            .into_iter()
            .enumerate()
            .map(|(id, entry)| match entry {
                replay::FunctionEntry::Compiled(function) => Some(*function),
                replay::FunctionEntry::Released(function) => {
                    released.insert(id as u32, function);
                    None
                }
                replay::FunctionEntry::Reserved => unreachable!("function {id} was never compiled"),
            })
            .collect();
        (functions, released)
    }

    /// Splits the root's environment around the bindings the program keeps apart: a module's
    /// that its link plan addresses, and a script's global declarations.
    fn split_root_layout(
        &self,
        layout_inputs: &mut [capture_layout::LayoutInputs],
        functions: &[Option<BcFunction>],
        module: &ModuleParts,
    ) {
        if self.script.module_goal {
            self.split_module_root(layout_inputs, functions, module);
        } else {
            self.split_script_root(layout_inputs, functions);
        }
    }

    /// A module body splits around the bindings its link plan addresses; one without a plan
    /// keeps every binding in its environment.
    fn split_module_root(
        &self,
        layout_inputs: &mut [capture_layout::LayoutInputs],
        functions: &[Option<BcFunction>],
        module: &ModuleParts,
    ) {
        if let (Some(plan), Some(inputs), Some(Some(root))) = (
            &module.link_plan,
            layout_inputs.first_mut(),
            functions.first(),
        ) {
            inputs.split_root = true;
            inputs.captured.extend(
                root.module_environment_slots(plan, &module.imports, |atom| {
                    self.atoms.get(atom as usize)
                }),
            );
            inputs.captured.sort_unstable();
            inputs.captured.dedup();
        }
    }

    /// A Script's or eval's root splits around its global declarations; without dynamic name
    /// resolution nothing else names its block bindings.
    fn split_script_root(
        &self,
        layout_inputs: &mut [capture_layout::LayoutInputs],
        functions: &[Option<BcFunction>],
    ) {
        if let (Some(inputs), Some(Some(root))) = (layout_inputs.first_mut(), functions.first())
            && !inputs.dynamic_descendant
            && !root.has_dynamic_scope_access()
            && root.binding_sites.is_empty()
        {
            inputs.split_root = true;
            inputs
                .captured
                .extend(root.global_declaration_slots(self.eval_context.is_some()));
            inputs.captured.sort_unstable();
            inputs.captured.dedup();
        }
    }

    /// Lays out the functions: the replayable calls join the early ones, each function takes
    /// its capture layout, and each replayable record is rewritten or released.
    fn lay_out_functions(
        &mut self,
        functions: &mut [Option<BcFunction>],
        released: &mut ReleasedFunctions,
        dynamic: &crate::bitset::BitSet,
        reachable: &crate::bitset::BitSet,
        layout_inputs: &[capture_layout::LayoutInputs],
    ) -> DenseMap<replay::FunctionReplay> {
        // A replayable function resolves every name statically and no dynamic lookup reaches
        // its bindings, so nothing outside its own compilation and layout decides its code.
        let early_replays = std::mem::take(&mut self.replays.early_replays);
        let mut replays =
            self.add_replayable_calls(early_replays, dynamic, reachable, functions, layout_inputs);
        for (id, function) in functions.iter_mut().enumerate() {
            if let Some(function) = function {
                capture_layout::apply_function(function, id, &layout_inputs[id], &self.atoms);
            }
        }
        for (id, slot) in functions.iter_mut().enumerate() {
            let replay = replays
                .get_mut(&(id as u32))
                .filter(|_| !released.contains_key(&(id as u32)));
            if let Some(function) = self.rewrite_replayable(id, slot, replay) {
                released.insert(id as u32, function);
            }
        }
        #[cfg(feature = "profile-memory")]
        if crate::trace::Channel::Memory.on() && released.is_empty() {
            let records: Vec<BcFunction> = functions.iter().flatten().cloned().collect();
            capture_profile::report(&records);
        }
        replays
    }

    /// The program's function slots: each record lowered at load keeps its lowered code, the
    /// rest settle their dispatch, and a released function keeps its header.
    fn function_slots(
        &mut self,
        lowered: &mut LoweredProgram,
        room: &first_call::ChunkRoom,
    ) -> AppendVec<FunctionSlot> {
        let released = &lowered.released;
        let lower_at_load = lowered.lower_at_load;
        let encoded = self.replays.encoded;
        // Collected into a table of its own size: an in-place collect would keep the records'
        // larger allocation.
        let mut slots = Vec::with_capacity(lowered.functions.len());
        slots.extend(
            std::mem::take(&mut lowered.functions)
                .into_iter()
                .enumerate()
                .map(|(id, function)| match function {
                    Some(function) if lowered_here(lower_at_load, id) => {
                        FunctionSlot::compiled(function)
                    }
                    Some(function) => self.first_call.templates.unlowered(id, function, encoded),
                    None => FunctionSlot::released(released[&(id as u32)].header),
                }),
        );
        AppendVec::with_headroom(slots, room.functions())
    }

    /// The program's replay, when its functions can compile again from source: its atom index,
    /// its replayable calls, and the tables the load left.
    fn program_replay(
        &mut self,
        atoms: &crate::bytecode::AtomTable,
        replays: DenseMap<replay::FunctionReplay>,
        #[cfg_attr(not(feature = "verify-replay"), allow(unused_variables))]
        released: &ReleasedFunctions,
    ) -> Option<std::rc::Rc<replay::ProgramReplay>> {
        self.first_call.keep_replay(replays.is_empty()).then(|| {
            std::rc::Rc::new(replay::ProgramReplay {
                source_type: self.source_type,
                root_strict: self.root_strict,
                module_goal: self.script.module_goal,
                lazy_bodies: lazy_bodies::sorted(std::mem::take(&mut self.lazy.lazy_compiled)),
                checked_bodies: lazy_bodies::sorted(std::mem::take(&mut self.lazy.checked_bodies)),
                specialized: self.mode == SpecializationMode::Enabled,
                atoms: replay::ProgramAtomIndex::new(self.atoms.interned(), atoms),
                exits: std::mem::take(&mut self.replays.function_exits)
                    .into_vec()
                    .into(),
                direct_stubs: self.first_call.direct,
                chunk_name_sites: replay::ChunkNameSites::new(
                    match &self.sites.name_shared_sites {
                        NameSharedSites::Load { next, .. } => *next,
                        _ => crate::bytecode::SHARED_UNCACHED_SITE,
                    },
                ),
                name_shared_sites: self.replay_name_shared_sites(),
                functions: replays,
                #[cfg(feature = "verify-replay")]
                released: released
                    .iter()
                    .map(|(id, function)| (id, function.record.clone()))
                    .collect(),
                views: replay::ReplayViews::default(),
            })
        })
    }

    /// The name-sharing sites the replay keeps: the load's own, taken, or those a replay or
    /// chunk shares.
    fn replay_name_shared_sites(&mut self) -> NameSharedSiteMap {
        match &mut self.sites.name_shared_sites {
            NameSharedSites::Load { sites, .. } => std::mem::take(sites),
            NameSharedSites::Replay(sites) | NameSharedSites::Chunk(sites, _) => (*sites).clone(),
        }
    }

    /// The program's kind: a module, an eval, or a script. Eval code is code compiled for an
    /// eval; a host script that only captures its completion value keeps Script declaration
    /// semantics.
    fn program_kind(&self) -> crate::bytecode::ProgramKind {
        if self.script.module_goal {
            crate::bytecode::ProgramKind::Module
        } else if self.eval_context.is_some() {
            crate::bytecode::ProgramKind::Eval
        } else {
            crate::bytecode::ProgramKind::Script
        }
    }

    /// The TypeScript declared environment, its tables shrunk to their entries; none for
    /// JavaScript.
    fn program_declared_types(&mut self) -> Option<Box<crate::bytecode::DeclaredTypes>> {
        let mut declared_types = std::mem::take(&mut self.script.declared_types);
        declared_types.declared.shrink_to_fit();
        declared_types.enum_constants.shrink_to_fit();
        (!declared_types.is_empty()).then(|| Box::new(declared_types))
    }

    /// The program's source: the text a first-call chunk kept, or the text it was compiled from.
    fn program_source(&mut self) -> crate::bytecode::ProgramSource {
        self.first_call
            .kept_source
            .cloned()
            .unwrap_or_else(|| crate::bytecode::ProgramSource {
                text: source_text::kept_or_provided(
                    self.text,
                    self.eval_context.is_some(),
                    self.script.provided_text.take(),
                ),
                typescript: self.source_type.is_typescript(),
                base: 0,
                line_offset: 0,
                column_offset: 0,
                call_sites: Default::default(),
                layout: Default::default(),
            })
    }

    /// Reports the lowered functions and the sites they use to the memory trace.
    #[cfg(feature = "profile-memory")]
    fn report_lowered_functions(
        &self,
        functions: &[Option<BcFunction>],
        released: &ReleasedFunctions,
        lower_at_load: bool,
        undefined_constant: u32,
    ) {
        if crate::trace::Channel::Memory.on() && released.is_empty() {
            let records = self.report_records(functions, lower_at_load, undefined_constant);
            register_profile::report(
                &records,
                self.sites.method_sites.as_slice(),
                self.sites.field_sites.as_slice(),
                self.sites.superinstructions.as_slice(),
            );
        }
    }

    /// The functions the memory trace reports, each lowered for it when it lowers at load only.
    #[cfg(feature = "profile-memory")]
    fn report_records(
        &self,
        functions: &[Option<BcFunction>],
        lower_at_load: bool,
        undefined_constant: u32,
    ) -> Vec<BcFunction> {
        functions
            .iter()
            .enumerate()
            .filter_map(|(id, function)| Some((id, function.clone()?)))
            .map(|(id, mut function)| {
                if !lowered_here(lower_at_load, id) {
                    lower_settled(
                        &mut function,
                        &LoweringTables {
                            object_sites: self.sites.object_sites.as_slice(),
                            methods: self.method_arguments(),
                            field_sites: self.sites.field_sites.as_slice(),
                            superinstructions: self.sites.superinstructions.as_slice(),
                            specialized: self.mode == SpecializationMode::Enabled,
                            undefined_constant,
                        },
                        |atom| self.atoms.get(atom),
                        &mut CompileScratch::default(),
                    );
                }
                function
            })
            .collect()
    }

    /// Checks the assembled program and reports its footprint, under the profiling features.
    #[cfg(any(feature = "profile-aggregate", feature = "profile-memory"))]
    fn check_footprint(program: &ResidualProgram) {
        #[cfg(feature = "profile-aggregate")]
        debug_assert!(crate::profile::instruction_word_domains_fit(program));
        #[cfg(feature = "profile-memory")]
        if crate::trace::Channel::Memory.on() {
            program_profile::ProgramFootprint::report(program);
        }
    }

    #[cfg(not(any(feature = "profile-aggregate", feature = "profile-memory")))]
    fn check_footprint(_program: &ResidualProgram) {}
}
