//! The residual program’s queries: root masks, source positions, binary encodings, and snapshots.

use super::*;
use quench_stack::lazy::Block;
use std::convert::Infallible;

impl ResidualProgram {
    /// Compiles every released record again. // AUDIT(TOD-2540 #70) open work order (do it, then delete this comment; never delete it unfixed): Remove this recompile pass; released records load from their stored header and are not compiled again in validation.
    #[inline]
    pub fn compile_released(&self) {
        for index in 0..self.functions.len() {
            self.function(index);
        }
    }

    /// Drops the record of every function the program can compile again from its source,
    /// which then compiles on its first read. A program whose source keeps only part of
    /// its compiled text, as host builtins do, keeps its records.
    pub(crate) fn release_replayable_records(&mut self) {
        let Some(replay) = self.replay.clone() else {
            return;
        };
        if self.source.as_ref().is_none_or(|source| source.base != 0) {
            return;
        }
        for id in replay.replayable() {
            self.functions[id as usize].release();
        }
    }

    /// The registers live at `pc` in `function`, when liveness covers it.
    #[cfg(test)]
    pub(crate) fn register_root_mask(
        &self,
        function: u32,
        pc: usize,
    ) -> Option<crate::compile::liveness::RegisterSet> {
        self.register_root_masks(function)?.get(pc)
    }

    /// The registers an activation of `function` starts with its initial value (`entry_fill`):
    /// those below every register live at its entry, derived from this program's tables on the
    /// first ask.
    pub fn entry_fill(&self, function: &Function) -> u16 {
        function
            .register_roots
            .entry_live_with(|| {
                crate::compile::liveness::derive_entry_live_keeping(
                    function,
                    self,
                    &self.field_sites,
                    &self.superinstructions,
                )
            })
            .min(function.registers)
    }

    /// `function`'s live register masks by pc, one past its last instruction included, when
    /// liveness covers it.
    #[inline]
    pub fn register_root_masks(
        &self,
        function: u32,
    ) -> Option<&crate::compile::liveness::RegisterMasks> {
        self.shared_register_root_masks(function)
            .map(|masks| &**masks)
    }

    /// `register_root_masks`, as the shared derivation the loop tier's regions hold.
    pub fn shared_register_root_masks(
        &self,
        function: u32,
    ) -> Option<&std::rc::Rc<crate::compile::liveness::RegisterMasks>> {
        let function = self.function_get(function as usize)?;
        if !function.register_roots.covered {
            return None;
        }
        let masks = function.caches().register_masks.get((function, self));
        Some(masks)
    }

    /// The byte offset in the kept source text of the entry in effect at `pc` of `function`.
    #[inline]
    pub(crate) fn source_offset(&self, function: u32, pc: u32) -> Option<u32> {
        let offset = self
            .function_get(function as usize)?
            .source_positions
            .at(pc)?;
        self.source.as_ref()?.text_offset(offset)
    }

    /// The line and column of the entry in effect at `pc` of `function`.
    #[inline]
    pub(crate) fn source_position(&self, function: u32, pc: u32) -> Option<SourcePosition> {
        let offset = self
            .function_get(function as usize)?
            .source_positions
            .at(pc)?;
        self.offset_position(offset)
    }

    /// The source line of the entry in effect at `pc` of `function` (`source_position`): the line a host's error
    /// location names.
    #[inline]
    pub fn source_line(&self, function: u32, pc: u32) -> Option<u32> {
        self.source_position(function, pc).map(|position| position.line)
    }

    /// The line and column of compiled-source byte `offset`, which the kept source text maps.
    #[inline]
    pub(crate) fn offset_position(&self, offset: u32) -> Option<SourcePosition> {
        self.source.as_ref()?.position(offset)
    }

    /// Whether the entry uses module semantics, including an import-only bootstrap.
    #[inline]
    pub fn is_module(&self) -> bool {
        self.kind == ProgramKind::Module
    }

    /// Declared module requests in source order, before execution. Hosts can
    /// resolve and compile a static graph from the compiler's syntax result.
    #[inline]
    pub fn module_requests(&self) -> &[ModuleRequest] {
        &self.module_requests
    }

    #[inline]
    pub(crate) fn root_variables_are_local(&self) -> bool {
        self.is_module()
            || (self.kind == ProgramKind::Eval
                && self.functions.first().is_some_and(|root| root.strict))
    }

    /// Whether root `slot` is its binding alone (`RootSlotRule::Binding`) that a store also writes
    /// plainly, so the root frame's environment slot answers it as a function's does: a Script's
    /// slot with no global var, lexical or immutable global of its name (a Static fact of its
    /// declaration, `SlotDeclaration::binds_alone`), or a module's slot that no import binds (an
    /// import-free module's every slot, as `ProgramStore::root_slots_are_bindings` reads it). An
    /// eval's slots may stand for its caller's vars, so none is.
    #[inline]
    pub fn root_slot_is_own_binding(&self, slot: usize) -> bool {
        match self.kind {
            ProgramKind::Module => self.module_imports.is_empty() || !self.root_slot_is_import(slot),
            ProgramKind::Script => self
                .functions
                .first()
                .is_some_and(|root| root.slot_declaration(slot).binds_alone()),
            ProgramKind::Eval | ProgramKind::Wasm => false,
        }
    }

    /// Whether a module import binds root `slot` (its local name is an import's).
    fn root_slot_is_import(&self, slot: usize) -> bool {
        let Some(root) = self.functions.first() else {
            return true;
        };
        root.local_atoms.get(slot).is_none_or(|atom| {
            let name = &self.atoms[atom.index()];
            self.module_imports.iter().any(|import| import.local == *name)
        })
    }

    /// What root `slot` of this program holds (`RootSlotRule`), from its declaration.
    pub(crate) fn root_slot_rule(&self, slot: usize) -> RootSlotRule {
        let Some(root) = self.functions.first() else {
            return RootSlotRule::Binding;
        };
        let declaration = root.slot_declaration(slot);
        if declaration.global_var && !self.root_variables_are_local() {
            RootSlotRule::GlobalVar(root.local_atoms[slot])
        } else if declaration.global_lexical && self.kind == ProgramKind::Script {
            RootSlotRule::GlobalLexical(root.local_atoms[slot])
        } else {
            RootSlotRule::Binding
        }
    }

    /// The id of the first function named `name`, read from the headers alone (tests: no record is
    /// compiled for it).
    #[cfg(any(test, feature = "test-support"))]
    pub fn function_named(&self, name: &str) -> Option<usize> {
        self.functions.iter().position(|slot| {
            slot.header()
                .name
                .is_some_and(|atom| &self.atoms[atom.index()] == name)
        })
    }

    /// Every function, compiled where its slot is not yet (tests).
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn compiled_functions(&self) -> impl Iterator<Item = &Function> {
        (0..self.function_count()).map(|index| self.function(index))
    }

    #[inline]
    pub fn function_count(&self) -> usize {
        self.functions.len()
    }
    #[inline]
    pub fn write_binary(&self, path: &std::path::Path) -> Result<(), String> {
        binary::write_program(self, path)
    }

    #[inline]
    pub fn read_binary(path: &std::path::Path) -> Result<Self, String> {
        binary::read_program(path)
    }

    /// Read the same validated metadata from an embedded native image asset.
    #[inline]
    pub fn from_binary_bytes(bytes: KeptBytes) -> Result<Self, String> {
        binary::read_program_bytes(bytes)
    }

    /// The compile-cache form of this program (`binary::encode_compact_program`) and the atom
    /// ids its table names, in order.
    #[inline]
    pub(crate) fn encode_compact(&self) -> (Vec<u8>, Vec<u32>) {
        binary::encode_compact_program(self)
    }

    /// This program as an application entry's cached form: its own atom ids, its source and a
    /// checksum (`binary::encode_trusted_program`). Every released record compiles first.
    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn encode_trusted(&self) -> Vec<u8> {
        binary::encode_trusted_program(self)
    }

    /// Decodes `encode_trusted`'s bytes into a program proven valid: this build's compiler
    /// output, which the host keys by build and whose checksum held.
    /// `decode_trusted`, with the program's atoms named by `intern`'s ids.
    #[inline]
    pub(crate) fn decode_trusted_interned(
        bytes: KeptBytes,
        intern: &mut dyn FnMut(&str) -> u32,
    ) -> Result<Self, String> {
        binary::decode_trusted_program_interned(bytes, intern)
    }

    #[quench_macros::test_visible]
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn decode_trusted(bytes: KeptBytes) -> Result<Self, String> {
        let mut program = binary::decode_trusted_program(bytes)?;
        program.validated.establish();
        Ok(program)
    }

    /// This program as a snapshot keeps it (`crate::snapshot`): its own atom ids, which the
    /// snapshot's atom table keeps, and its source written apart (`SourceText`).
    #[inline]
    pub(crate) fn encode_snapshot(&self) -> Vec<u8> {
        binary::encode_snapshot_program(self)
    }

    /// `encode_snapshot`'s bytes, sharing `atoms` (the restored VM's) and with `text` as the
    /// source; valid as the compiler output it was when written.
    /// The sizes the program's inline-cache site tables may reach, which a VM lays out per
    /// program: the room a program that appends chunks reserved is laid out with it.
    pub(crate) fn cache_site_counts(&self) -> CacheSiteCounts {
        CacheSiteCounts {
            fields: self.cache_sites.capacity(),
            methods: self.method_sites.capacity(),
            objects: self.object_sites.capacity(),
        }
    }

    /// Primes the loop decoding of every function record the program holds; a released
    /// record primes as it compiles again (`ResidualProgram::function`).
    #[quench_macros::test_visible]
    pub(crate) fn prime_loop_decoding(&self) {
        for function in self.functions.iter().filter_map(FunctionSlot::record) {
            function.decoded.prime_loop(&function.code, &function.wide);
        }
    }

    /// Checks `encode_snapshot`'s bytes as `decode_snapshot` would before decoding them.
    #[inline]
    pub(crate) fn verify_snapshot(bytes: &[u8]) -> Result<(), String> {
        binary::verify_snapshot_program(bytes)
    }

    pub(crate) fn decode_snapshot(
        bytes: KeptBytes,
        text: Option<SourceText>,
        atoms: &std::rc::Rc<AtomSequence>,
    ) -> Result<Self, String> {
        let (mut program, atom_count) = binary::decode_snapshot_program(bytes, text)?;
        if atom_count > atoms.len() {
            return Err("snapshot program names atoms its VM lacks".into());
        }
        program.atoms = AtomTable::shared(atoms.clone(), atom_count);
        program.validated.establish();
        Ok(program)
    }

    /// Decodes `encode_compact`'s bytes with `intern`'s ids and `text` as the source; the
    /// caller sets the atom table and validates.
    #[inline]
    pub(crate) fn decode_compact(
        bytes: KeptBytes,
        intern: &mut dyn FnMut(&str) -> u32,
        text: SourceText,
    ) -> Result<Self, String> {
        binary::decode_compact_program(bytes, intern, text)
    }
}

/// A covered function's live register masks: the lowering's solve when it kept one, else a fresh
/// solve (`ResidualProgram::shared_register_root_masks`).
pub(crate) struct LiveRegisterMasks;

impl Block for LiveRegisterMasks {
    type Source = ();
    type Ready = std::rc::Rc<crate::compile::liveness::RegisterMasks>;
    type Ctx<'c> = (&'c Function, &'c ResidualProgram);
    type Error = Infallible;

    fn materialize((): &(), (function, program): Self::Ctx<'_>) -> Result<Self::Ready, Infallible> {
        // The masks the lowering or the entry bound's derivation solved, when kept, else a solve.
        let masks = function.register_roots.take_solved().unwrap_or_else(|| {
            crate::compile::liveness::RegisterMasks::of(
                function,
                program,
                &program.field_sites,
                &program.superinstructions,
            )
            .expect("a covered function's liveness is derivable")
        });
        Ok(std::rc::Rc::new(masks))
    }
}
