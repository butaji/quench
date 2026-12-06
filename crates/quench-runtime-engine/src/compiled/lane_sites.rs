//! What a lane unit's by-name loads read at compile time: the global scope's bindings.
use super::*;
#[path = "lane_sites/code_flow.rs"]
mod code_flow;
#[path = "lane_sites/global_stores.rs"]
mod global_stores;
#[path = "lane_sites/helpers.rs"]
mod helpers;
#[path = "lane_sites/native_members.rs"]
mod native_members;
use code_flow::*;
pub(crate) use global_stores::LaneSitesGlobalStores;
use helpers::*;
pub(crate) use native_members::LaneSitesNativeMembers;

use super::base_region::callees::Held;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::vm::global_facts::{
    GlobalRead, GlobalReads, GlobalSlot, GlobalTable, ReceiverLink, StableCell, scalar_native,
};

#[quench_macros::ext(CompiledLaneSitesVm)]
impl Vm {
    /// The PCs of `unit` whose by-name loads read the global scope as the lane's own does
    /// (`dispatch_fast::name_resolution`): in a function whose unresolved names are
    /// global and resolve statically, a name no internal binding owns; each with its constant
    /// where the name is an immutable global (`builtins::immutable_globals`), else with the
    /// cell it reads now as a Stable fact (`Vm::stable_global_read`).
    pub(crate) fn global_reads_in_lane(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        unit: &lane_unit::Unit,
    ) -> quench_runtime::vm::global_facts::GlobalReads {
        // Before the loads hold their cells: a store reaches a cell no code holds, and the loads of
        // a name the unit stores read its slot (`stored`), typed by the slot's dependency, not folded
        // as a fact the store would retire each time.
        let slots = self.global_slots_in_lane(program, function, unit);
        // The first store of each name holds its slot.
        let mut stored: std::collections::HashMap<quench_runtime::bytecode::Atom, GlobalRead> =
            std::collections::HashMap::new();
        for (pc, _, slot) in slots.iter().filter(|(_, store, _)| *store) {
            stored
                .entry(unit.instructions[*pc].atom_index())
                .or_insert(*slot);
        }
        let reads = name_load_reads(self, program, function, unit, &stored);
        let members: Vec<(usize, GlobalRead)> = reads
            .iter()
            .filter_map(|(pc, read)| self.native_member(unit, *pc, read))
            .collect();
        let methods = method_native_reads(self, unit);
        reads
            .into_iter()
            .chain(members)
            .chain(methods)
            .chain(slots.into_iter().map(|(pc, _, read)| (pc, read)))
            .collect()
    }

    /// The loads of `unit` that read a global by name, as (PC, atom, cache site): those whose name
    /// resolves in the global scope of the function that holds them.
    // HAND-WRITTEN [Operation LoadName; dispatches per opcode or row]
    // Why: filters the unit for LoadName rows and maps each to its global scope read, by hand.
    // Delete by: a reads query on the staged LoadName row (staged/names.rs) should list global reads, not this filter.
    fn global_name_loads(
        &self,
        program: &ResidualProgram,
        function: u32,
        unit: &lane_unit::Unit,
    ) -> Vec<(usize, quench_runtime::bytecode::Atom, u16)> {
        unit.instructions
            .iter()
            .enumerate()
            .filter(|(_, instruction)| {
                matches!(
                    quench_runtime::staged::Operation::<u64, ()>::decode_load_name(
                        **instruction,
                        ()
                    ),
                    Some(quench_runtime::staged::Operation::LoadName { .. })
                )
            })
            .filter(|(pc, instruction)| {
                let function = unit_function(unit, function, *pc);
                self.reads_global_scope(program, function, instruction.atom_index())
            })
            .map(|(pc, instruction)| (pc, instruction.atom_index(), instruction.cache_site_index()))
            .collect()
    }

    /// The by-name global accesses of `unit` as `table`'s tier takes them: the lane's own
    /// (`global_reads_in_lane`), or the b-jit's, where a load of a global object's own data property that
    /// is no constant is held as a slot of the object's layout too, which its row reads live.
    pub(crate) fn global_table(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        unit: &lane_unit::Unit,
        table: GlobalTable,
    ) -> GlobalReads {
        let reads = self.global_reads_in_lane(program, function, unit);
        let loads: Vec<(usize, GlobalRead)> = reads
            .range(0..=usize::MAX)
            .map(|(pc, read)| (pc, *read))
            .collect();
        match table {
            GlobalTable::Lane => loads
                .into_iter()
                .map(|(pc, read)| (pc, self.lane_native_read(unit, pc, read)))
                .collect(),
            GlobalTable::Base => {
                let stores = self.lexical_stores(program, function, unit);
                let lexical = lexical_loads(self, program, function, unit);
                let held = held_objects(&loads);
                loads
                    .into_iter()
                    .map(|(pc, read)| {
                        let read = if held.contains(&pc) {
                            read
                        } else {
                            self.slot_load(unit, pc, read)
                        };
                        (pc, self.native_slot(pc, unit, read))
                    })
                    .chain(stores)
                    .chain(lexical)
                    .collect()
            }
        }
    }

    /// The by-name load at `pc` of a global object's own data property that holds a scalar native (`parseInt`), as the
    /// lane reads it: a `NativeSlot` the call guards by identity (`lane_region::native_calls`), where the load is a
    /// `Stable` read of that same function; `read` otherwise.
    // HAND-WRITTEN [Operation LoadName; lane handler]
    // Why: checks the LoadName row by hand and rewrites a stable global read into its native slot.
    // Delete by: a global-read plan from the staged LoadName row (staged/names.rs) replaces this rewrite.
    fn lane_native_read(
        &mut self,
        unit: &lane_unit::Unit,
        pc: usize,
        read: GlobalRead,
    ) -> GlobalRead {
        let GlobalRead::Stable { value, .. } = read else {
            return read;
        };
        let instruction = unit.instructions[pc];
        if !matches!(
            quench_runtime::staged::Operation::<u64, ()>::decode_load_name(instruction, ()),
            Some(quench_runtime::staged::Operation::LoadName { .. })
        ) {
            return read;
        }
        let atom = instruction.atom_index();
        let Some(slot) = self.stable_global_slot(atom, false) else {
            return read;
        };
        match self.native_slot_of(slot, atom) {
            Some(native @ GlobalRead::NativeSlot { value: held, .. }) if held == value => native,
            _ => read,
        }
    }

    /// The by-name load at `pc` held as a slot of the global object (`GlobalRead::Slot`) that holds a scalar native
    /// (`native_slot_of`) becomes a `NativeSlot`, which the b-jit's call row and the lane's inline call guard by identity.
    fn native_slot(&mut self, pc: usize, unit: &lane_unit::Unit, read: GlobalRead) -> GlobalRead {
        let GlobalRead::Slot(slot) = read else {
            return read;
        };
        let atom = unit.instructions[pc].atom_index();
        self.native_slot_of(slot, atom).unwrap_or(read)
    }

    fn native_slot_of(
        &mut self,
        slot: GlobalSlot,
        atom: quench_runtime::bytecode::Atom,
    ) -> Option<GlobalRead> {
        let Some(Some(value)) = self.own_plain_data(slot.global, atom) else {
            return None;
        };
        let native = self.native_of(value)?;
        if !scalar_native(native) {
            return None;
        }
        let holder = self.native_holder(slot.global)?;
        Some(GlobalRead::NativeSlot {
            slot,
            value,
            native,
            holder,
        })
    }

    /// The native function `value` is, where it is one.
    fn native_of(
        &self,
        value: quench_runtime::value::Value,
    ) -> Option<quench_runtime::tier_surface::Native> {
        let quench_runtime::tier_surface::FunctionRecord {
            kind: quench_runtime::tier_surface::FunctionKind::Native(native),
            ..
        } = self.function_record(value)?
        else {
            return None;
        };
        Some(*native)
    }

    /// The by-name load at `pc` held as a slot of the global object's layout where its read is no
    /// constant and the object owns the name as a data property (`Vm::stable_global_slot`), or as a global lexical
    /// binding's word read live (`Vm::global_lexical_slot`); `read` otherwise.
    // HAND-WRITTEN [Operation LoadName]
    // Why: decides by hand which LoadName reads become slot loads, with its own opcode test.
    // Delete by: a staged names row query (staged/names.rs) should answer slot eligibility; this opcode test goes.
    fn slot_load(&mut self, unit: &lane_unit::Unit, pc: usize, read: GlobalRead) -> GlobalRead {
        let instruction = unit.instructions[pc];
        let loads = matches!(read, GlobalRead::Stable { .. } | GlobalRead::Dynamic)
            && matches!(
                quench_runtime::staged::Operation::<u64, ()>::decode_load_name(instruction, ()),
                Some(quench_runtime::staged::Operation::LoadName { .. })
            );
        if !loads {
            return read;
        }
        let atom = instruction.atom_index();
        match self.stable_global_slot(atom, false) {
            Some(slot) => GlobalRead::Slot(slot),
            None => self
                .global_lexical_slot(atom, false)
                .map_or(read, GlobalRead::Lexical),
        }
    }

    /// Whether a by-name load of `atom` in `function` reads the global scope as the lane's own load does
    /// (`dispatch_fast::name_resolution`): the function's unresolved names are global and resolve
    /// statically, and no internal binding owns the name.
    fn reads_global_scope(
        &self,
        program: &ResidualProgram,
        function: u32,
        atom: quench_runtime::bytecode::Atom,
    ) -> bool {
        program
            .function_get(function as usize)
            .is_some_and(|body| body.names_resolve_statically(program))
            && self
                .program_state
                .programs
                .names_are_global(self.program_state.active_program)
            && (!self
                .atom_class(atom)
                .contains(quench_runtime::vm::object::AtomClass::INTERNAL)
                || quench_runtime::bytecode::INTERNAL_GLOBAL_BINDINGS
                    .contains(&self.atom_name(atom)))
    }

    /// What each call site's callee register holds, by PC: the Stable global cell its by-name read took, where that read
    /// is the register's only definition reaching the call and the cell holds the function the site recorded (`recorded`,
    /// by PC); or the body's own depth-0 capture of a declaration nothing writes, which the body's entry checks against
    /// the recorded function (`Held::Captured`). Code that folds the callee holds the fact and tests nothing at the call.
    // HAND-WRITTEN [Meaning ThrowingNameLoad; Operation LoadCapture]
    // Why: matches a LoadCapture row at depth zero by hand to find each callee's captured definition.
    // Delete by: an edge fact minted at publish for captured callees replaces this re-check (see staged/edge.rs).
    pub(crate) fn stable_callees(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        code: &[quench_runtime::bytecode::WideInstruction],
        recorded: &[Option<quench_runtime::value::Value>],
    ) -> Vec<Option<Held>> {
        let entered = branch_targets(code);
        recorded
            .iter()
            .enumerate()
            .map(|(call, callee)| {
                let callee = (*callee)?;
                let load = code[straight_definition(code, &entered, call)?];
                self.callee_held_by(program, function, load, callee)
            })
            .collect()
    }

    /// What a call site's callee register holds, where `load` defines it and the site recorded `callee`: the
    /// body's own depth-0 capture (`captured_callee`), or the Stable global cell a by-name read took.
    fn callee_held_by(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        load: quench_runtime::bytecode::WideInstruction,
        callee: quench_runtime::value::Value,
    ) -> Option<Held> {
        if matches!(
            quench_runtime::staged::Operation::<u64, ()>::of(load),
            Some(quench_runtime::staged::Operation::LoadCapture { depth: 0, .. })
        ) {
            return captured_callee(program, function, load, callee);
        }
        if !quench_runtime::staged::meaning::means(
            load,
            quench_runtime::staged::meaning::Meaning::ThrowingNameLoad,
        ) {
            return None;
        }
        let atom = load.atom_index();
        if !self.reads_global_scope(program, function, atom) {
            return None;
        }
        match self.stable_global_read(program, atom, load.cache_site_index()) {
            GlobalRead::Stable { value, fact, .. } if value == callee => Some(Held::Global(fact)),
            _ => None,
        }
    }

    /// The native a field read at `member` defines, as `native_callees` names it.
    // HAND-WRITTEN [Meaning ThrowingNameLoad]
    // Why: checks the field lookup row by hand to find a native member callee on the same object.
    // Delete by: a staged field-read row query (staged/property.rs) should return the member holder; this per-row check goes.
    fn native_member_callee(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        code: &[quench_runtime::bytecode::WideInstruction],
        entered: &quench_runtime::dataflow::BitSet,
        member: usize,
    ) -> Option<(
        quench_runtime::value::Value,
        quench_runtime::tier_surface::Native,
        u32,
    )> {
        if let Some(GlobalRead::NativeMember {
            value,
            native,
            holder,
            ..
        }) = self.method_native(&code[member])
        {
            return Some((value, native, holder));
        }
        let (object, atom) =
            self.member_of_stable_global(program, function, code, entered, member)?;
        let value = self.own_plain_data(object, atom)??;
        let native = self.native_of(value)?;
        Some((value, native, self.native_holder(object)?))
    }

    /// The property a field read at `member` names of the Stable global object its by-name read, one instruction
    /// before, holds: the object and the property's name.
    fn member_of_stable_global(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        code: &[quench_runtime::bytecode::WideInstruction],
        entered: &quench_runtime::dataflow::BitSet,
        member: usize,
    ) -> Option<(quench_runtime::value::Value, quench_runtime::bytecode::Atom)> {
        if code[member].op().immediate_role()
            != quench_runtime::bytecode::ImmediateRole::FieldLookup
        {
            return None;
        }
        let quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. } =
            code[member].field_lookup()?
        else {
            return None;
        };
        let read = member.checked_sub(1)?;
        if entered.contains(member) || base.register_index()? != code[read].result_register() {
            return None;
        }
        let load = code[read];
        if !quench_runtime::staged::meaning::means(
            load,
            quench_runtime::staged::meaning::Meaning::ThrowingNameLoad,
        ) || !self.reads_global_scope(program, function, load.atom_index())
        {
            return None;
        }
        let GlobalRead::Stable { value: object, .. } =
            self.stable_global_read(program, load.atom_index(), load.cache_site_index())
        else {
            return None;
        };
        Some((object, atom))
    }

    /// The field read that follows the global read `read` at `pc` and reads its register, where
    /// the member it names is an own data property holding a native function now.
    // HAND-WRITTEN [Operation GetField]
    // Why: tests the next row for a GetField by hand to pair a global object with its native member.
    // Delete by: a staged GetField row query (staged/property.rs) should pair the member read; this opcode check goes.
    fn native_member(
        &mut self,
        unit: &lane_unit::Unit,
        pc: usize,
        read: &GlobalRead,
    ) -> Option<(usize, GlobalRead)> {
        let (GlobalRead::Constant(object) | GlobalRead::Stable { value: object, .. }) = *read
        else {
            return None;
        };
        let atom = member_read_atom(unit, pc)?;
        let value = self.own_plain_data(object, atom)??;
        let native = self.native_of(value)?;
        Some((
            pc + 1,
            GlobalRead::NativeMember {
                value,
                native,
                holder: self.native_holder(object)?,
                folds: true,
                cell: stable_cell(*read),
                link: ReceiverLink::None,
            },
        ))
    }

    /// The exact shape of `holder`, an object whose own native functions code calls inline,
    /// made a watched prototype so that a write to one of its values retires that code.
    fn native_holder(&mut self, holder: Value) -> Option<u32> {
        self.mark_prototype(holder);
        Some(self.object_data(holder)?.shape())
    }
}

/// The property the GetField at `pc + 1` reads of the value the instruction at `pc` defines.
fn member_read_atom(unit: &lane_unit::Unit, pc: usize) -> Option<quench_runtime::bytecode::Atom> {
    let base = unit.instructions.get(pc)?.result_register();
    let member = unit.instructions.get(pc + 1)?;
    if !matches!(
        quench_runtime::staged::Operation::<u64, ()>::of(*member),
        Some(quench_runtime::staged::Operation::GetField { .. })
    ) {
        return None;
    }
    let Some(quench_runtime::bytecode::FieldLookup::Atom {
        base: read_base,
        atom,
        ..
    }) = member.field_lookup()
    else {
        return None;
    };
    (read_base.register_index() == Some(base)).then_some(atom)
}

/// The cell a Stable global read holds, which a folded member read keeps (`GlobalRead::NativeMember`'s `cell`).
fn stable_cell(read: GlobalRead) -> Option<StableCell> {
    match read {
        GlobalRead::Stable {
            fact,
            global,
            realm_offset,
            value,
            ..
        } => Some(StableCell {
            fact,
            global,
            realm_offset,
            value,
        }),
        _ => None,
    }
}

/// The depth-0 capture `load` reads, held as the callee `callee` the site recorded where `function` declares it.
fn captured_callee(
    program: &ResidualProgram,
    function: u32,
    load: quench_runtime::bytecode::WideInstruction,
    callee: quench_runtime::value::Value,
) -> Option<Held> {
    let declared = program
        .function_get(function as usize)?
        .declared_captures
        .contains(&load.capture_slot());
    declared.then_some(Held::Captured {
        slot: load.capture_slot(),
        callee: callee.to_bits(),
    })
}
