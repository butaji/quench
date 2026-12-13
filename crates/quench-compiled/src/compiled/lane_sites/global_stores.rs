//! The global scope's stores a lane unit makes: which PCs store a global name, and the lexical bindings they write.
use super::*;
use quench_runtime::vm::global_facts::GlobalRead;

#[quench_macros::ext(LaneSitesGlobalStores)]
impl Vm {
    /// The stores of `unit` (not a declaration's) of a global lexical binding, by name (`StoreName`) or by declaration index
    /// (`global_lexical_sites`), that is assignable and that no code holds the value of (`Vm::global_lexical_slot`), each with the
    /// binding's word, which its row writes live; a binding not `Mutable` yet is held (`GlobalRead::Held`) until its writes make it so.
    pub(super) fn lexical_stores(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        unit: &lane_unit::Unit,
    ) -> Vec<(usize, GlobalRead)> {
        let mut sites = self.global_store_sites(program, function, unit);
        sites.extend(global_lexical_sites(self, program, function, unit));
        sites
            .into_iter()
            .filter(|(_, _, store)| *store)
            .filter_map(|(pc, atom, _)| {
                let live = self
                    .global_lexical_slot(atom, true)
                    .map(GlobalRead::Lexical);
                Some((
                    pc,
                    live.or_else(|| self.held_lexical(atom).map(GlobalRead::Held))?,
                ))
            })
            .collect()
    }

    /// The PCs of `unit` whose `StoreName` (not a declaration's) or `LoadNameTypeof` reaches the
    /// global scope as `global_reads_in_lane` decides for a load, each with the global object's
    /// slot it holds (`Vm::stable_global_slot`), where it holds one.
    pub(super) fn global_slots_in_lane(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        unit: &lane_unit::Unit,
    ) -> Vec<(usize, bool, GlobalRead)> {
        let sites = self.global_store_sites(program, function, unit);
        sites
            .into_iter()
            .filter_map(|(pc, atom, store)| {
                Some((
                    pc,
                    store,
                    GlobalRead::Slot(self.stable_global_slot(atom, store)?),
                ))
            })
            .collect()
    }

    /// The PCs of `unit` with an access (the atom's, and whether it is a store) the global scope answers as the lane's own does: a
    /// `StoreName` that is no declaration's or a `LoadNameTypeof` of a name no internal binding owns, in a function whose names are global.
    fn global_store_sites(
        &self,
        program: &ResidualProgram,
        function: u32,
        unit: &lane_unit::Unit,
    ) -> Vec<(usize, quench_runtime::bytecode::Atom, bool)> {
        unit.instructions
            .iter()
            .enumerate()
            .filter_map(|(pc, instruction)| {
                // A strict code's reference (`strict_reference_step`): its store (no register defined) holds the slot as a
                // `StoreName` does, its resolution reads it.
                let store = quench_runtime::staged::meaning_facts::global_name_store(*instruction)?;
                let function = unit_function(unit, function, pc);
                (self.names_resolve_globally(program, self.active.program, function)
                    && !self
                        .atom_class(instruction.atom_index())
                        .contains(quench_runtime::vm::object::AtomClass::INTERNAL))
                .then_some((pc, instruction.atom_index(), store))
            })
            .collect()
    }
}
