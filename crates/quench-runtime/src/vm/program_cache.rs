//! Program installation and the per-program cache layout: site ranges, the active program and its constants.

use super::*;

/// A program string constant's text as written, the key under which equal constants share a
/// cell (`Vm::materialize_program_constants`).
#[derive(PartialEq, Eq, Hash)]
pub(in crate::vm) enum StringConstantKey<'a> {
    Text(&'a str),
    Units(&'a [u16]),
}

impl Vm {
    pub(crate) fn store_module_program(&mut self, program: ResidualProgram) -> Option<ProgramId> {
        let program = self.intern_program_atoms(program);
        self.store_module_program_shared(Rc::new(program))
    }

    pub fn store_module_program_shared(
        &mut self,
        program: Rc<ResidualProgram>,
    ) -> Option<ProgramId> {
        let id = self.program_state.programs.insert_module_shared(program)?;
        let residual = self.program_state.programs.get(id)?;
        self.append_program_cache_layout(id, &residual);
        self.materialize_program_constants(id, &residual);
        Some(id)
    }

    pub(crate) fn store_dynamic_program(&mut self, program: ResidualProgram) -> Option<ProgramId> {
        let program = self.intern_program_atoms(program);
        self.store_dynamic_program_shared(Rc::new(program))
    }

    pub(in crate::vm) fn store_dynamic_program_shared(
        &mut self,
        program: Rc<ResidualProgram>,
    ) -> Option<ProgramId> {
        crate::vm::engine_types::AheadImages::record(&program);
        let footprint = crate::compile::program_profile::ProgramFootprint::of(&program).total();
        self.core.heap.charge_reclaimable_program(footprint);
        let id = self
            .programs
            .insert_reclaimable_shared(program, footprint)?;
        let residual = self.program_state.programs.get(id)?;
        self.append_program_cache_layout(id, &residual);
        self.materialize_program_constants(id, &residual);
        Some(id)
    }

    /// Primes every looping function of an installed `program` to expand on first entry.
    pub(in crate::vm) fn append_program_cache_layout(
        &mut self,
        id: ProgramId,
        program: &ResidualProgram,
    ) {
        program.prime_loop_decoding();
        self.append_cache_layout(id, program.cache_site_counts());
    }

    /// Lays out the cache tables of program `id`, with `sites` of each kind, after those of
    /// the programs before it.
    pub(crate) fn append_cache_layout(
        &mut self,
        id: ProgramId,
        sites: crate::bytecode::CacheSiteCounts,
    ) {
        debug_assert_eq!(
            id.raw() as usize,
            self.program_state.program_cache_layouts.len()
        );
        self.program_state.programs.bump_context_epoch();
        if let Some(layout) = self
            .program_state
            .free_cache_layouts
            .get_mut(&sites)
            .and_then(Vec::pop)
        {
            self.empty_cache_ranges(layout);
            self.program_state.program_cache_layouts.push(layout);
            return;
        }
        self.program_state
            .program_cache_layouts
            .push(ProgramCacheLayout {
                sites,
                shared_uncached_field: ProgramCacheLayout::shared_uncached_field(
                    self.field_state.field_caches.len(),
                    sites.fields,
                ),
                field_base: self.field_state.field_caches.len(),
                method_base: self.field_state.method_caches.len(),
                object_base: self.shape_state.object_shapes.len(),
            });
        let fields = usize::from(sites.fields);
        self.field_state.field_caches.extend_empty(fields);
        self.field_caches_moved();
        self.field_state
            .megamorphic_field_indices
            .extend_empty(fields);
        self.field_state.field_add_indices.extend_empty(fields);
        self.field_state
            .inherited_field_indices
            .extend_empty(fields);
        self.field_state.accessor_field_indices.extend_empty(fields);
        self.field_state.method_caches.extend_empty(sites.methods);
        self.shape_state.object_shapes.extend_empty(sites.objects);
    }

    /// Empties every cache entry in `layout`'s ranges, which a reclaimed program left, for
    /// the program taking them over.
    ///
    /// Every table's empty entry stores as zero bits, so a range empties by handing its whole
    /// pages back to the kernel (`SiteTable::empty_range`): both when its program is reclaimed
    /// (`free_cache_layouts_of`), so the dead program's recorded pages leave the resident set
    /// at once, and again on reuse, where only the sites recorded since are written.
    pub(in crate::vm) fn empty_cache_ranges(&mut self, layout: ProgramCacheLayout) {
        let fields = layout.field_base..layout.field_base + usize::from(layout.sites.fields);
        self.field_state.field_caches.empty_range(fields.clone());
        self.field_state
            .field_add_indices
            .empty_range(fields.clone());
        self.field_state
            .megamorphic_field_indices
            .empty_range(fields.clone());
        self.field_state
            .inherited_field_indices
            .empty_range(fields.clone());
        self.field_state.accessor_field_indices.empty_range(fields);
        self.field_state
            .method_caches
            .empty_sites(layout.method_base..layout.method_base + layout.sites.methods);
        self.shape_state
            .object_shapes
            .empty_range(layout.object_base..layout.object_base + layout.sites.objects);
    }

    /// Files the cache-site ranges of reclaimed `programs` for programs with the same site
    /// counts to take over (`free_cache_layouts`).
    pub(crate) fn free_cache_layouts_of(&mut self, programs: impl IntoIterator<Item = ProgramId>) {
        for program in programs {
            let Some(&layout) = self
                .program_state
                .program_cache_layouts
                .get(program.raw() as usize)
            else {
                continue;
            };
            if layout.sites != crate::bytecode::CacheSiteCounts::default() {
                self.empty_cache_ranges(layout);
                self.program_state
                    .free_cache_layouts
                    .entry(layout.sites)
                    .or_default()
                    .push(layout);
            }
        }
    }

    /// Makes `program` the executing program and caches its layout, the projection every cache
    /// index reads. A program's layout is appended before the program can run.
    #[inline(always)]
    pub fn set_active_program(&mut self, program: ProgramId) {
        let context = self.program_context(program);
        self.activate_context(program, context);
    }

    /// `program`'s context (`ProgramContext`), derived again where something it comes from
    /// changed since.
    #[inline(always)]
    pub(crate) fn program_context(&mut self, program: ProgramId) -> *const ProgramContext {
        let epoch = self.program_state.programs.context_epoch();
        match self
            .program_state
            .program_contexts
            .get(program.raw() as usize)
        {
            Some(context) if context.epoch == epoch => &**context,
            _ => self.derive_program_context(program, epoch),
        }
    }

    /// `program_context` past its context's epoch, out of line.
    #[cold]
    #[inline(never)]
    fn derive_program_context(&mut self, program: ProgramId, epoch: u64) -> *const ProgramContext {
        let index = program.raw() as usize;
        while self.program_state.program_contexts.len() <= index {
            self.program_state
                .program_contexts
                .push(Box::new(ProgramContext::idle()));
        }
        let (code, views, constants) = match self.program_state.programs.residual(program) {
            Some(code) => (
                std::ptr::from_ref(code),
                self.program_state.programs.made_lane_views(program).map_or(
                    std::ptr::slice_from_raw_parts(std::ptr::null(), 0),
                    std::ptr::from_ref,
                ),
                std::ptr::from_ref(self.program_state.programs.constants(program)),
            ),
            None => (
                std::ptr::null(),
                std::ptr::slice_from_raw_parts(std::ptr::null(), 0),
                &[][..] as *const [Value],
            ),
        };
        let layout = self
            .program_cache_layouts
            .get(index)
            .copied()
            .unwrap_or_default();
        let field_entries = self
            .field_state
            .field_caches
            .entries_from(layout.field_base);
        let context = &mut self.program_state.program_contexts[index];
        **context = ProgramContext {
            epoch,
            code,
            views,
            constants,
            layout,
            field_entries,
        };
        &**context
    }

    /// `program_context` of a program the lane runs, whose view table it makes if the
    /// program has none yet. The program is one the store holds.
    #[inline(always)]
    pub fn program_context_in_lane(&mut self, program: ProgramId) -> *const ProgramContext {
        let context = self.program_context(program);
        // SAFETY: a context stays in its box while the VM lives.
        if unsafe { (*context).views.is_null() } {
            return self.make_context_views(program);
        }
        context
    }

    /// `program_context_in_lane` of a program without its view table yet, out of line.
    #[cold]
    #[inline(never)]
    pub(in crate::vm) fn make_context_views(
        &mut self,
        program: ProgramId,
    ) -> *const ProgramContext {
        let Some((_, views, _)) = self.program_state.programs.program_in_lane(program) else {
            unreachable!("a lane target names a program the store holds");
        };
        let views = std::ptr::from_ref(views);
        let context = &mut self.program_state.program_contexts[program.raw() as usize];
        context.views = views;
        &**context
    }

    /// Sets the construction whose callee's frame is pending (`construct_target`), which
    /// refuses cached lane calls while it is (`refresh_call_refusal`).
    #[inline]
    pub fn set_construct_target(&mut self, target: Option<ConstructionTarget>) {
        self.lanes.construct_target = target;
        self.refresh_call_refusal();
    }

    /// Whether cached lane calls are refused (`crate::vm::engine_types::LaneStack::set_refused`): under a
    /// pending construction, whose calls the lane does not make from a cache.
    #[inline]
    pub(crate) fn refresh_call_refusal(&mut self) {
        let refused = self.lanes.construct_target.is_some();
        self.lanes.lane_stack.set_refused(refused);
    }

    /// `set_active_program` with `program`'s context (`program_context`) in hand.
    #[inline(always)]
    pub fn activate_context(&mut self, program: ProgramId, context: *const ProgramContext) {
        self.program_state.active_program = program;
        self.lanes.lane_stack.enter_program(program);
        self.program_state.active_context = context;
        // SAFETY: a context stays in its box while the VM lives.
        self.program_state.active_field_entries = unsafe { (*context).field_entries };
    }

    /// Re-derive `active_field_entries` after the active program or the field cache table
    /// changed.
    /// The field cache entries of `program`'s sites, for generated code that reads them
    /// (`NATIVE_FIELD_CACHE_LAYOUT`); valid until the cache table grows or is replaced.
    pub fn program_field_entries(&self, program: ProgramId) -> Option<usize> {
        let layout = self
            .program_state
            .program_cache_layouts
            .get(program.raw() as usize)?;
        Some(
            self.field_state
                .field_caches
                .entries_from(layout.field_base) as usize,
        )
    }

    pub(crate) fn refresh_active_field_entries(&mut self) {
        // Every context's entries point into the table that moved.
        self.program_state.programs.bump_context_epoch();
        self.set_active_program(self.program_state.active_program);
    }

    /// The field cache table grew or was replaced: the only events that move its mapping, and so
    /// every pointer into it. The ones the VM keeps re-derive here, once, so no reader checks
    /// them: the active program's (`active_field_entries`), the lane frame's payload word
    /// generated code reads (`rebind_lane_field_entries`), and the epoch a run that kept one
    /// across a program install compares (`run_nested_lane_method`).
    pub(in crate::vm) fn field_caches_moved(&mut self) {
        self.program_state.cache_epochs.bump_field_entries();
        self.refresh_active_field_entries();
        self.rebind_lane_field_entries();
    }

    /// Constant `index` of the active program.
    #[inline(always)]
    pub fn active_constant(&self, index: usize) -> Option<Value> {
        // SAFETY: the active context is derived again whenever the active program or its
        // constants change, and an installed constant buffer stays put until the store is
        // reset, which reactivates the main program.
        let constants = unsafe { (*self.program_state.active_context).constants };
        debug_assert!(std::ptr::eq(
            constants,
            self.program_state
                .programs
                .constants(self.program_state.active_program)
        ));
        unsafe { (&*constants).get(index).copied() }
    }

    /// Makes `program` the executing program and returns the one it replaces, which
    /// `restore_active_program` makes executing again. The active program's projections hold
    /// while it stays active (`active_constant`, `active_cache_layout`), so a call within the
    /// running program re-derives nothing.
    #[inline(always)]
    pub fn replace_active_program(&mut self, program: ProgramId) -> ProgramId {
        let previous = self.program_state.active_program;
        self.restore_active_program(program);
        previous
    }

    /// `set_active_program` of `previous`, the program `replace_active_program` replaced,
    /// where it is not still the executing one.
    #[inline(always)]
    pub(crate) fn restore_active_program(&mut self, previous: ProgramId) {
        if self.program_state.active_program != previous {
            self.set_active_program(previous);
        }
    }

    #[inline(always)]
    pub(in crate::vm) fn active_cache_layout(&self) -> ProgramCacheLayout {
        // SAFETY: a context stays in its box while the VM lives.
        let layout = unsafe { (*self.program_state.active_context).layout };
        // Before any program the default context is active, with the default layout.
        debug_assert_eq!(
            layout,
            self.program_state
                .program_cache_layouts
                .get(self.program_state.active_program.raw() as usize)
                .copied()
                .unwrap_or_default()
        );
        layout
    }

    #[inline(always)]
    pub fn field_cache_index(&self, site: u16) -> usize {
        self.active_cache_layout().field_base + usize::from(site)
    }

    /// Whether the active program may record cache entries at `index`: every index but its
    /// shared overflow site, if it has one.
    pub fn field_cache_records(&self, index: usize) -> bool {
        self.active_cache_layout().shared_uncached_field != Some(index)
    }

    pub(crate) fn method_cache_index(&self, site: usize) -> usize {
        self.active_cache_layout().method_base + site
    }

    #[inline]
    pub(crate) fn object_cache_index(&self, site: usize) -> usize {
        self.active_cache_layout().object_base + site
    }

    /// Interns the atoms `program` adds to the VM's; its atom ids are the VM's, so it then reads
    /// every name through the shared sequence instead of keeping its own copy.
    pub(in crate::vm) fn intern_program_atoms(
        &mut self,
        mut program: ResidualProgram,
    ) -> ResidualProgram {
        // Only the names after the VM's sequence are new; the program shares the rest.
        for index in self.atom_state.atom_sequence.len()..program.atoms.len() {
            let atom = self.intern_atom(&program.atoms[index]);
            debug_assert_eq!(atom as usize, index);
        }
        debug_assert!(
            program
                .atoms
                .iter()
                .enumerate()
                .all(|(atom, name)| self.atom_name(atom as u32) == name),
            "a dynamic program's atoms are a prefix of the VM's"
        );
        program.atoms = crate::bytecode::AtomTable::shared(
            self.atom_state.atom_sequence.clone(),
            program.atoms.len(),
        );
        program
    }
}
