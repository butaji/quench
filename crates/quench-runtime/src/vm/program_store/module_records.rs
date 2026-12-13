//! ProgramStore: module records.

use super::*;

impl ProgramStore {
    /// The footprints of the reclaimable programs the last reclamation pass found still
    /// referenced after a pass before it (`ProgramEntry::reclaimable`): programs that stay.
    /// Those inserted since are still pending (`reclaim_unreferenced`) and are not counted,
    /// so a stream of short-lived programs does not raise its own threshold.
    pub(crate) fn settled_reclaimable_bytes(&self) -> usize {
        self.settled_reclaimable_bytes
    }

    pub(in crate::vm) fn set_script_or_module(&mut self, id: ProgramId, name: Rc<str>) {
        if let Some(entry) = self.entry_mut(id) {
            entry.script_or_module = Some(name);
        }
    }

    /// The name of the Script or Module the program's code belongs to.
    pub(in crate::vm) fn script_or_module(&self, id: ProgramId) -> Option<Rc<str>> {
        let entry = self.entry(id)?;
        Some(
            entry
                .script_or_module
                .clone()
                .unwrap_or_else(|| Rc::from(entry.residual.source_name.as_str())),
        )
    }

    pub(super) fn module_kind(&self, id: ProgramId) -> bool {
        self.entry(id)
            .is_some_and(|entry| entry.residual.kind == crate::bytecode::ProgramKind::Module)
    }

    pub(crate) fn insert_module_shared(
        &mut self,
        program: Rc<ResidualProgram>,
    ) -> Option<ProgramId> {
        let id = self.insert_shared(program)?;
        if let Some(entry) = self.entry_mut(id) {
            entry.module = true;
        }
        Some(id)
    }

    /// What `slot` of `id`'s root environment holds for the reads through it
    /// (`RootSlotRule`), derived once per program.
    pub fn root_slot(&self, id: ProgramId, slot: u16) -> crate::bytecode::RootSlotRule {
        use crate::bytecode::RootSlotRule;
        let Some(entry) = self.entry(id) else {
            return RootSlotRule::Import;
        };
        match root_slot_table(entry).get(usize::from(slot)) {
            Some(root) => root.rule,
            // A slot past the root's named locals is a temporary, the binding itself.
            None if imports_slot(entry, usize::from(slot)) => RootSlotRule::Import,
            None => RootSlotRule::Binding,
        }
    }

    /// The cached binding of root slot `slot` of `id` (`RootBindingHint`): `Unknown` where no
    /// read has filled it, and for a slot past the root's named locals.
    pub(in crate::vm) fn root_binding_hint(&self, id: ProgramId, slot: u16) -> RootBindingHint {
        self.root_slot_cell(id, slot)
            .map_or(RootBindingHint::Unknown, |root| root.hint.get())
    }

    /// Fills the cached binding of root slot `slot` of `id` (`root_binding_hint`).
    pub(in crate::vm) fn set_root_binding_hint(
        &self,
        id: ProgramId,
        slot: u16,
        hint: RootBindingHint,
    ) {
        if let Some(root) = self.root_slot_cell(id, slot) {
            root.hint.set(hint);
        }
    }

    fn root_slot_cell(&self, id: ProgramId, slot: u16) -> Option<&RootSlot> {
        let entry = self.entry(id)?;
        root_slot_table(entry).get(usize::from(slot))
    }

    /// Whether every slot of `id`'s root environment is the binding itself
    /// (`RootSlotRule::Binding`), as a strict eval's, a function-wrapped script's or an
    /// import-free module's is: its dense slots then serve a closure's captures as any
    /// function environment's do (`Vm::target_capture`, `Vm::environment_capture_slots`).
    /// A module's imports read through their records, so a module that declares any (its
    /// residual's, known before linking) has none.
    pub fn root_slots_are_bindings(&self, id: ProgramId) -> bool {
        let Some(entry) = self.entry(id) else {
            return false;
        };
        *entry.root_bindings.get_or_init(|| {
            if !entry.module_imports.is_empty() || !entry.residual.module_imports.is_empty() {
                return false;
            }
            let locals = entry
                .residual
                .functions
                .first()
                .map_or(0, |root| root.local_atoms.len());
            // Past the named locals every slot is a temporary, the binding itself (`root_slot`).
            (0..locals).all(|slot| {
                self.root_slot(id, slot as u16) == crate::bytecode::RootSlotRule::Binding
            })
        })
    }

    /// Whether `slot` of `id`'s root environment is the binding itself: no global var,
    /// module-import or (unless `lexical_slots_are_bindings`) global lexical projection reads
    /// through it.
    pub(crate) fn root_slot_is_binding(
        &self,
        id: ProgramId,
        slot: u16,
        lexical_slots_are_bindings: bool,
    ) -> bool {
        use crate::bytecode::RootSlotRule;
        match self.root_slot(id, slot) {
            RootSlotRule::Binding => true,
            RootSlotRule::GlobalLexical(_) => lexical_slots_are_bindings,
            RootSlotRule::GlobalVar(_) | RootSlotRule::Import => false,
        }
    }

    pub(crate) fn is_module(&self, id: ProgramId) -> bool {
        self.entry(id).is_some_and(|entry| entry.module)
    }

    #[quench_macros::test_visible]
    pub(crate) fn set_module_environment(&mut self, id: ProgramId, environment: Value) {
        if let Some(entry) = self.entry_mut(id)
            && entry.module
        {
            entry.module_environment = Some(environment);
        }
    }

    /// Every live program's compiled form.
    pub(crate) fn residuals(&self) -> impl Iterator<Item = &ResidualProgram> {
        self.programs
            .iter()
            .flatten()
            .map(|entry| &**entry.residual)
    }

    pub(crate) fn module_environment(&self, id: ProgramId) -> Option<Value> {
        self.entry(id)?.module_environment
    }

    pub(crate) fn import_meta(&self, id: ProgramId) -> Option<Value> {
        self.entry(id)?.import_meta
    }

    pub(crate) fn set_import_meta(&mut self, id: ProgramId, value: Value) {
        if let Some(entry) = self.entry_mut(id)
            && entry.module
        {
            entry.import_meta = Some(value);
        }
    }

    pub(crate) fn set_module_imports(&mut self, id: ProgramId, imports: Vec<(u16, ModuleImport)>) {
        if let Some(entry) = self.entry_mut(id) {
            entry.module_imports = imports;
            entry.root_slots = std::cell::OnceCell::new();
            entry.root_bindings = std::cell::OnceCell::new();
        }
    }

    pub(crate) fn module_imports(&self, id: ProgramId) -> &[(u16, ModuleImport)] {
        self.entry(id).map_or(&[], |entry| &entry.module_imports)
    }

    pub(crate) fn module_import(&self, id: ProgramId, slot: u16) -> Option<ModuleImport> {
        self.entry(id).and_then(|entry| {
            entry
                .module_imports
                .iter()
                .find_map(|(local, import)| (*local == slot).then_some(*import))
        })
    }

    /// The cache site counts of program `id`, which a restored program knows undecoded.
    pub(crate) fn cache_site_counts(
        &self,
        id: ProgramId,
    ) -> Option<crate::bytecode::CacheSiteCounts> {
        Some(self.entry(id)?.residual.sites)
    }

    /// Borrows the residual without the reference-count traffic of `get`.
    /// The decoded residuals of the stored programs, a shared one once per program sharing it.
    pub(crate) fn decoded_residuals(&self) -> impl Iterator<Item = &ResidualProgram> {
        self.programs
            .iter()
            .flatten()
            .filter_map(|entry| entry.residual.if_decoded().map(|program| &**program))
    }

    /// The registers of `function` of program `id` live before each pc that hold raw words,
    /// which a collection reads past (`RegisterMasks::extend_live_except`); `None` for a
    /// function with no raw op. Derived once per function, when a collection first asks.
    pub(crate) fn raw_register_masks(
        &self,
        id: ProgramId,
        function: u32,
    ) -> Option<Rc<crate::compile::liveness::RegisterMasks>> {
        let entry = self.entry(id)?;
        if entry.residual.kind != crate::bytecode::ProgramKind::Wasm {
            return None;
        }
        if let Some(masks) = entry
            .raw_masks
            .borrow()
            .get(function as usize)
            .cloned()
            .flatten()
        {
            return masks;
        }
        let masks = entry
            .residual
            .function_get(function as usize)
            .and_then(crate::compile::liveness::raw_webs::raw_live)
            .map(|live| Rc::new(crate::compile::liveness::RegisterMasks::new(live)));
        let mut raw_masks = entry.raw_masks.borrow_mut();
        *grown_slot(&mut *raw_masks, function as usize) = Some(masks.clone());
        masks
    }

    #[inline]
    pub fn residual(&self, id: ProgramId) -> Option<&ResidualProgram> {
        self.entry(id).map(|entry| &**entry.residual)
    }

    pub fn get(&self, id: ProgramId) -> Option<Rc<ResidualProgram>> {
        self.entry(id).map(|entry| entry.residual.clone())
    }

    /// Sets program `id`'s materialized constants, with room for `headroom` more.
    #[quench_macros::test_visible]
    pub(crate) fn set_constants(&mut self, id: ProgramId, constants: Vec<Value>, headroom: usize) {
        if let Some(entry) = self.entry_mut(id) {
            entry.const_arrays.clear();
            entry.constants =
                crate::bytecode::append_vec::AppendVec::with_headroom(constants, headroom);
            // Lane views carry constants, so they derive from the new set.
            entry.views_in_lane = LaneViews::default();
        }
    }
}

/// `entry`'s root slots, each with its rule and binding hint, derived on first use.
fn root_slot_table(entry: &ProgramEntry) -> &[RootSlot] {
    entry.root_slots.get_or_init(|| {
        let locals = entry
            .residual
            .functions
            .first()
            .map_or(0, |root| root.local_atoms.len());
        (0..locals)
            .map(|slot| {
                let rule = if imports_slot(entry, slot) {
                    crate::bytecode::RootSlotRule::Import
                } else {
                    entry.residual.root_slot_rule(slot)
                };
                RootSlot {
                    rule,
                    hint: std::cell::Cell::new(RootBindingHint::Unknown),
                }
            })
            .collect()
    })
}

/// Whether `entry`'s module imports bind `slot`.
fn imports_slot(entry: &ProgramEntry, slot: usize) -> bool {
    entry
        .module_imports
        .iter()
        .any(|(local, _)| usize::from(*local) == slot)
}
