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
    #[inline]
    pub(crate) fn store_module_program(&mut self, program: ResidualProgram) -> Option<ProgramId> {
        let program = self.intern_program_atoms(program);
        self.store_module_program_shared(Rc::new(program))
    }

    pub fn store_module_program_shared(
        &mut self,
        program: Rc<ResidualProgram>,
    ) -> Option<ProgramId> {
        let id = self.programs.insert_module_shared(program)?;
        let residual = self.programs.get(id)?;
        self.append_program_cache_layout(id, &residual);
        self.materialize_program_constants(id, &residual);
        Some(id)
    }

    #[inline]
    pub(crate) fn store_dynamic_program(&mut self, program: ResidualProgram) -> Option<ProgramId> {
        let program = self.intern_program_atoms(program);
        self.store_dynamic_program_shared(Rc::new(program))
    }

    pub(in crate::vm) fn store_dynamic_program_shared(
        &mut self,
        program: Rc<ResidualProgram>,
    ) -> Option<ProgramId> {
        let footprint = crate::compile::program_profile::ProgramFootprint::of(&program).total();
        self.heap.charge_reclaimable_program(footprint);
        let id = self
            .programs
            .insert_reclaimable_shared(program, footprint)?;
        let residual = self.programs.get(id)?;
        self.append_program_cache_layout(id, &residual);
        self.materialize_program_constants(id, &residual);
        Some(id)
    }

    /// Appends only the installed program's cache layout. Function bodies stay deferred.
    pub(in crate::vm) fn append_program_cache_layout(
        &mut self,
        id: ProgramId,
        program: &ResidualProgram,
    ) {
        self.append_cache_layout(id, program.cache_site_counts());
    }

    /// Lays out the cache tables of program `id`, with `sites` of each kind, after those of
    /// the programs before it.
    pub(crate) fn append_cache_layout(
        &mut self,
        id: ProgramId,
        sites: crate::bytecode::CacheSiteCounts,
    ) {
        debug_assert_eq!(id.raw() as usize, self.program.cache_layouts.len());
        self.programs.bump_context_epoch();
        if let Some(layout) = self.take_free_cache_layout(sites) {
            self.empty_cache_ranges(layout);
            self.program.cache_layouts.push(layout);
            return;
        }
        self.program.cache_layouts.push(ProgramCacheLayout {
            sites,
            shared_uncached_field: ProgramCacheLayout::shared_uncached_field(
                self.field.caches.len(),
                sites.fields,
            ),
            field_base: self.field.caches.len(),
            method_base: self.method.caches.borrow().len(),
            object_base: self.shape.object.len(),
        });
        self.field.extend_all(usize::from(sites.fields));
        self.field_caches_moved();
        self.method.caches.borrow_mut().extend_empty(sites.methods);
        self.shape.object.extend_empty(sites.objects);
    }

    /// Takes the best-fitting freed range for a program with `sites`: the smallest whose counts
    /// hold `sites` in every table. The program takes its prefix of each table; the tail stays free.
    fn take_free_cache_layout(
        &mut self,
        sites: crate::bytecode::CacheSiteCounts,
    ) -> Option<ProgramCacheLayout> {
        let (&counts, _) = self
            .program
            .free_cache_layouts
            .iter()
            .filter(|(free, layouts)| !layouts.is_empty() && sites.fits_within(**free))
            .min_by_key(|(free, _)| usize::from(free.fields) + free.methods + free.objects)?;
        let free = self.program.free_cache_layouts.get_mut(&counts)?.pop()?;
        let fields = usize::from(sites.fields);
        let tail = crate::bytecode::CacheSiteCounts {
            fields: counts.fields - sites.fields,
            methods: counts.methods - sites.methods,
            objects: counts.objects - sites.objects,
        };
        if tail != crate::bytecode::CacheSiteCounts::default() {
            let tail_layout = ProgramCacheLayout::at(
                free.field_base + fields,
                free.method_base + sites.methods,
                free.object_base + sites.objects,
                tail,
            );
            self.program
                .free_cache_layouts
                .entry(tail)
                .or_default()
                .push(tail_layout);
        }
        Some(ProgramCacheLayout::at(
            free.field_base,
            free.method_base,
            free.object_base,
            sites,
        ))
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
        self.field.empty_range_all(fields.clone());
        // The hint probes are a table of their own, which a program's range may not reach.
        let probes = &mut self.field.holder_hints.probes;
        if fields.end <= probes.len() {
            probes.empty_range(fields);
        }
        self.method
            .caches
            .borrow_mut()
            .empty_sites(layout.method_base..layout.method_base + layout.sites.methods);
        self.shape
            .object
            .empty_range(layout.object_base..layout.object_base + layout.sites.objects);
    }

    /// Files the cache-site ranges of reclaimed `programs` for programs that fit in them to take
    /// over (`take_free_cache_layout`), and empties the reclaimed programs' layouts.
    pub(crate) fn free_cache_layouts_of(&mut self, programs: impl IntoIterator<Item = ProgramId>) {
        for program in programs {
            let Some(layout) = self.program.cache_layouts.get_mut(program.raw() as usize) else {
                continue;
            };
            let layout = std::mem::take(layout);
            if layout.sites != crate::bytecode::CacheSiteCounts::default() {
                self.empty_cache_ranges(layout);
                self.program
                    .free_cache_layouts
                    .entry(layout.sites)
                    .or_default()
                    .push(layout);
            }
        }
    }

    /// Makes `program` the executing program and caches its layout, the projection every cache
    /// index reads. A program's layout is appended before the program can run.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn set_active_program(&mut self, program: ProgramId) {
        let context = self.program_context(program);
        // SAFETY: `program_context` of this VM.
        unsafe { self.activate_context(program, context) };
    }

    /// `program`'s context (`ProgramContext`), derived again where something it comes from
    /// changed since.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn program_context(&mut self, program: ProgramId) -> *const ProgramContext {
        let epoch = self.programs.context_epoch();
        match self.program.contexts.get(program.raw() as usize) {
            Some(Some(context)) if context.epoch == epoch => &**context,
            _ => self.derive_program_context(program, epoch),
        }
    }

    /// `program_context` past its context's epoch, out of line.
    #[cold]
    #[inline(never)]
    fn derive_program_context(&mut self, program: ProgramId, epoch: u64) -> *const ProgramContext {
        let index = program.raw() as usize;
        while self.program.contexts.len() <= index {
            self.program.contexts.push(None);
        }
        let (code, views, constants) = match self.programs.residual(program) {
            Some(code) => (
                std::ptr::from_ref(code),
                self.programs.made_lane_views(program).map_or(
                    std::ptr::slice_from_raw_parts(std::ptr::null(), 0),
                    std::ptr::from_ref,
                ),
                std::ptr::from_ref(self.programs.constants(program)),
            ),
            None => (
                std::ptr::null(),
                std::ptr::slice_from_raw_parts(std::ptr::null(), 0),
                &[][..] as *const [Value],
            ),
        };
        let layout = self.program.cache_layouts.get(index);
        let layout = layout.copied().unwrap_or_default();
        let field_entries = self.field.caches.entries_from(layout.field_base);
        let context = self.program.contexts[index]
            .get_or_insert_with(|| crate::vm::pinned::Pinned::new(ProgramContext::idle()));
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
    #[cfg_attr(not(quench_unoptimized), inline(always))]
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
        let Some((_, views, _)) = self.programs.program_in_lane(program) else {
            unreachable!("a lane target names a program the store holds");
        };
        let views = std::ptr::from_ref(views);
        let context = self.program.contexts[program.raw() as usize]
            .as_mut()
            .expect("a lane target's context is derived");
        context.views = views;
        &**context
    }

    /// The pending construction target, if any (`set_construct_target`).
    #[inline]
    pub fn construct_target(&self) -> Option<ConstructionTarget> {
        self.call.construct_target
    }

    /// Sets the construction whose callee's frame is pending (`construct_target`), which
    /// refuses cached lane calls while it is (`refresh_call_refusal`).
    #[inline]
    pub fn set_construct_target(&mut self, target: Option<ConstructionTarget>) {
        self.call.construct_target = target;
        self.refresh_call_refusal();
    }

    /// Whether cached lane calls are refused (`crate::vm::engine_types::LaneStack::set_refused`): under a
    /// pending construction, whose calls the lane does not make from a cache.
    #[inline]
    pub(crate) fn refresh_call_refusal(&mut self) {
        let refused = self.call.construct_target.is_some();
        self.lane_stack.set_refused(refused);
    }

    /// `set_active_program` with `program`'s context (`program_context`) in hand.
    ///
    /// # Safety
    /// `context` is `program_context(program)` of this VM, whose box outlives the VM's run.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub unsafe fn activate_context(&mut self, program: ProgramId, context: *const ProgramContext) {
        self.active.program = program;
        self.lane_stack.enter_program(program);
        self.active.context = context;
        // SAFETY: the caller's contract.
        self.active.field_entries = unsafe { (*context).field_entries };
    }

    /// Re-derive `active_field_entries` after the active program or the field cache table
    /// changed.
    /// The field cache entries of `program`'s sites, for generated code that reads them
    /// (`NATIVE_FIELD_CACHE_LAYOUT`); valid until the cache table grows or is replaced.
    #[inline]
    pub fn program_field_entries(&self, program: ProgramId) -> Option<usize> {
        let layout = self.program.cache_layouts.get(program.raw() as usize)?;
        Some(self.field.caches.entries_from(layout.field_base) as usize)
    }

    #[inline]
    pub(crate) fn refresh_active_field_entries(&mut self) {
        // Every context's entries point into the table that moved.
        self.programs.bump_context_epoch();
        self.set_active_program(self.active.program);
    }

    /// The field cache table grew or was replaced: the only events that move its mapping, and so
    /// every pointer into it. The ones the VM keeps re-derive here, once, so no reader checks
    /// them: the active program's (`active_field_entries`), the lane frame's payload word
    /// generated code reads (`rebind_lane_field_entries`), and the validity a run that kept one
    /// across a program install checks (`run_lane_method`).
    pub(in crate::vm) fn field_caches_moved(&mut self) {
        crate::code_dependencies::retire_field_table();
        self.refresh_active_field_entries();
        layer_hooks::rebind_lane_field_entries(self);
    }

    /// Constant `index` of the active program.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn active_constant(&self, index: usize) -> Option<Value> {
        // SAFETY: the active context is derived again whenever the active program or its
        // constants change, and an installed constant buffer stays put until the store is
        // reset, which reactivates the main program.
        let constants = unsafe { (*self.active.context).constants };
        debug_assert!(std::ptr::eq(
            constants,
            self.programs.constants(self.active.program)
        ));
        unsafe { (&*constants).get(index).copied() }
    }

    /// Makes `program` the executing program and returns the one it replaces, which
    /// `restore_active_program` makes executing again. The active program's projections hold
    /// while it stays active (`active_constant`, `active_cache_layout`), so a call within the
    /// running program re-derives nothing.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn replace_active_program(&mut self, program: ProgramId) -> ProgramId {
        let previous = self.active.program;
        self.restore_active_program(program);
        previous
    }

    /// `set_active_program` of `previous`, the program `replace_active_program` replaced,
    /// where it is not still the executing one.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn restore_active_program(&mut self, previous: ProgramId) {
        if self.active.program != previous {
            self.set_active_program(previous);
        }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(in crate::vm) fn active_cache_layout(&self) -> ProgramCacheLayout {
        // SAFETY: a context stays in its box while the VM lives.
        let layout = unsafe { (*self.active.context).layout };
        // Before any program the default context is active, with the default layout.
        debug_assert_eq!(
            layout,
            self.program
                .cache_layouts
                .get(self.active.program.raw() as usize)
                .copied()
                .unwrap_or_default()
        );
        layout
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn field_cache_index(&self, site: u16) -> usize {
        self.active_cache_layout().field_base + usize::from(site)
    }

    /// Whether the active program may record cache entries at `index`: every index but its
    /// shared overflow site, if it has one.
    #[inline]
    pub fn field_cache_records(&self, index: usize) -> bool {
        self.active_cache_layout().shared_uncached_field != Some(index)
    }

    #[inline]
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
        let shared_len = self.atom.sequence.len().min(program.atoms.len());
        // A prefix taken from this VM's sequence names its atoms by the sequence's own ids: the
        // names are not compared again.
        // The static prefix is every table's own, so only the names past it are compared.
        let is_prefix = program
            .atoms
            .shared_prefix_len(&self.atom.sequence)
            .is_some()
            || (static_atoms::COUNT..shared_len).all(|index| {
                self.atom_name(Atom::from_raw(index as u32)) == &program.atoms[index]
            });
        if is_prefix {
            for index in self.atom.sequence.len()..program.atoms.len() {
                let atom = self.intern_atom(&program.atoms[index]);
                debug_assert_eq!(atom.index(), index);
            }
            program.atoms =
                crate::bytecode::AtomTable::shared(self.atom.sequence.clone(), program.atoms.len());
            return program;
        }
        let map: Vec<Atom> = (0..program.atoms.len())
            .map(|index| self.intern_atom(&program.atoms[index]))
            .collect();
        program.remap_atoms(&map);
        program.atoms = crate::bytecode::AtomTable::shared(
            self.atom.sequence.clone(),
            self.atom.sequence.len(),
        );
        program
    }
}
