//! What a lane unit's by-name loads read at compile time: the global scope's bindings.
use super::*;
#[path = "lane_sites/helpers.rs"]
mod helpers;
use helpers::*;

use super::base_region::callees::Held;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::vm::global_facts::{
    GlobalRead, GlobalReads, GlobalSlot, GlobalTable, ReceiverLink, StableCell, scalar_native,
};
use quench_runtime::vm::native_rows::Holder;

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
                let function = match unit.origins[*pc] {
                    lane_unit::Origin::Caller(_) => function,
                    lane_unit::Origin::Inlined { frame, .. } => unit.frames[frame].target.function,
                };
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

    /// The `NativeSlot` of the global object's own data property `atom` at `slot`, where it holds a scalar native now
    /// (`global_facts::scalar_native`): the native, its value, and the watched exact shape of the global object.
    fn native_slot_of(
        &mut self,
        slot: GlobalSlot,
        atom: quench_runtime::bytecode::Atom,
    ) -> Option<GlobalRead> {
        let (value, native) = self.own_native(slot.global, atom)?;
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

    /// The `StoreName`s of `unit` (not a declaration's) of a global lexical binding that is assignable and that no code holds the value of
    /// (`Vm::global_lexical_slot`), each with the binding's word, which its row writes live; a binding not `Mutable` yet is held
    /// (`GlobalRead::Held`) until its writes make it so.
    fn lexical_stores(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        unit: &lane_unit::Unit,
    ) -> Vec<(usize, GlobalRead)> {
        let sites = self.global_store_sites(program, function, unit);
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
            && self.programs.names_are_global(self.active_program)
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
    ) -> Vec<Option<super::base_region::callees::Held>> {
        let entered = branch_targets(code);
        recorded
            .iter()
            .enumerate()
            .map(|(call, callee)| {
                let callee = (*callee)?;
                let load = code[straight_definition(code, &entered, call)?];
                if matches!(
                    quench_runtime::staged::Operation::<u64, ()>::of(load),
                    Some(quench_runtime::staged::Operation::LoadCapture { depth: 0, .. })
                ) {
                    return declared_capture_callee(program, function, load, callee);
                }
                match self.throwing_global_name_read(program, function, load)? {
                    GlobalRead::Stable { value, fact, .. } if value == callee => {
                        Some(Held::Global(fact))
                    }
                    _ => None,
                }
            })
            .collect()
    }

    /// The native function each call site's callee register holds, by PC, where a field read defines it: a method
    /// of strings or arrays (`method_native`), or a member of a Stable global read by name (`Math.floor`). Each
    /// with its identity, which the call guards, and the holder whose values the code depends on (the b-jit's
    /// builtin rows, `base_region::call_plan::builtin`).
    pub(crate) fn native_callees(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        code: &[quench_runtime::bytecode::WideInstruction],
    ) -> Vec<
        Option<(
            quench_runtime::value::Value,
            quench_runtime::tier_surface::Native,
            u32,
        )>,
    > {
        let entered = branch_targets(code);
        (0..code.len())
            .map(|call| {
                if !crate::compiled::meaning_compiled::is_call(code[call]) {
                    return None;
                }
                let member = straight_definition(code, &entered, call)?;
                self.native_member_callee(program, function, code, &entered, member)
            })
            .collect()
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
        let (atom, load) = defined_field_read(code, entered, member)?;
        let GlobalRead::Stable { value: object, .. } =
            self.throwing_global_name_read(program, function, load)?
        else {
            return None;
        };
        let (value, native) = self.own_native(object, atom)?;
        Some((value, native, self.native_holder(object)?))
    }

    /// The field read `instruction` of a method of strings, arrays or DataViews that a call runs inline
    /// (`lane_region::native_calls`), where the realm's prototype holds that native as an own
    /// data property now. The receiver is not known: the call guards the callee it reads.
    pub(crate) fn method_native(
        &mut self,
        instruction: &quench_runtime::bytecode::WideInstruction,
    ) -> Option<GlobalRead> {
        if !crate::compiled::meaning_compiled::is_get_field(*instruction) {
            return None;
        }
        let Some(quench_runtime::bytecode::FieldLookup::Atom { atom, .. }) =
            instruction.field_lookup()
        else {
            return None;
        };
        let name = self.atom_name(atom);
        let Some(row) = quench_runtime::vm::native_rows::lane_method(name) else {
            return self.cached_method_native(instruction);
        };
        self.lane_method_read(atom, row.holder, row.native)
    }

    /// The read of the lane method `atom` where `kind`'s prototype holds `native` as an own data property now.
    fn lane_method_read(
        &mut self,
        atom: quench_runtime::bytecode::Atom,
        kind: Holder,
        native: quench_runtime::tier_surface::Native,
    ) -> Option<GlobalRead> {
        let prototype = match kind {
            Holder::ArrayPrototype => self.array_proto,
            Holder::DataViewPrototype => self.data_view_proto,
            _ => self.string_proto,
        };
        let (value, held) = self.own_native(prototype, atom)?;
        let link = match kind {
            Holder::ArrayPrototype => {
                ReceiverLink::Array(quench_runtime::tier_surface::ProtoLink::of(prototype).bits())
            }
            _ => ReceiverLink::None,
        };
        (held == native)
            .then(|| self.native_holder(prototype))
            .flatten()
            .map(|holder| GlobalRead::NativeMember {
                value,
                native,
                holder,
                folds: false,
                cell: None,
                link,
            })
    }

    /// The field read `instruction` of a method by a name some realm prototype holds as a native a loop
    /// calls in place (`lane_region::native_calls::Inline::InPlace`): `map.get`, `set.has`. That
    /// native is only the analysis's witness: the call checks its callee is such a native at each
    /// run (`lane_allocations::scalar_native_in_lane`), as a name may be several prototypes' (`has`).
    /// Where the read's cache saw a Map or Set receiver, the read folds on that receiver's shape
    /// and the prototype it saw hold the member (`ReceiverLink::Collection`).
    fn cached_method_native(
        &mut self,
        instruction: &quench_runtime::bytecode::WideInstruction,
    ) -> Option<GlobalRead> {
        let Some(quench_runtime::bytecode::FieldLookup::Atom {
            atom, cache_site, ..
        }) = instruction.field_lookup()
        else {
            return None;
        };
        let row = quench_runtime::vm::native_rows::in_place_method(self.atom_name(atom))?;
        let observed = self.field_cache_entry(cache_site);
        // The prototype the read's cache saw hold the member, where it is Map's or Set's: the read folds on
        // receivers of the shape it saw (`ReceiverLink::Collection`); else the row's own prototype names the call.
        let seen = self.seen_collection_prototype(observed);
        let holder = seen.or_else(|| self.collection_prototype(row.holder))?;
        let (value, native) = self.own_native(holder, atom)?;
        if !quench_runtime::vm::engine_calls::in_place_in_loop(native) {
            return None;
        }
        Some(GlobalRead::NativeMember {
            value,
            native,
            holder: self.native_holder(holder)?,
            folds: false,
            cell: None,
            link: collection_link(seen, observed),
        })
    }

    /// The Map or Set prototype a read's cache saw hold the member, where the read saw that collection's receiver.
    fn seen_collection_prototype(
        &mut self,
        observed: quench_runtime::vm::FieldCache,
    ) -> Option<Value> {
        [self.map_proto, self.set_proto]
            .into_iter()
            .find(|prototype| {
                self.native_holder(*prototype) == Some(observed.holder)
                    && observed.receiver != quench_runtime::vm::NO_FIELD_RECEIVER
            })
    }

    /// The prototype a collection method row names: Map's, Set's, WeakMap's or WeakSet's.
    fn collection_prototype(&self, kind: Holder) -> Option<Value> {
        match kind {
            Holder::MapPrototype => Some(self.map_proto),
            Holder::SetPrototype => Some(self.set_proto),
            Holder::WeakMapPrototype => Some(self.weak_map_proto),
            Holder::WeakSetPrototype => Some(self.weak_set_proto),
            _ => None,
        }
    }

    /// The PCs of `unit` whose `StoreName` (not a declaration's) or `LoadNameTypeof` reaches the
    /// global scope as `global_reads_in_lane` decides for a load, each with the global object's
    /// slot it holds (`Vm::stable_global_slot`), where it holds one.
    fn global_slots_in_lane(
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
                let store = global_store_flag(*instruction)?;
                let function = match unit.origins[pc] {
                    lane_unit::Origin::Caller(_) => function,
                    lane_unit::Origin::Inlined { frame, .. } => unit.frames[frame].target.function,
                };
                let statically_global = program
                    .function_get(function as usize)
                    .is_some_and(|body| body.names_resolve_statically(program))
                    && self.programs.names_are_global(self.active_program);
                (statically_global
                    && !self
                        .atom_class(instruction.atom_index())
                        .contains(quench_runtime::vm::object::AtomClass::INTERNAL))
                .then_some((pc, instruction.atom_index(), store))
            })
            .collect()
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
        let cell = stable_cell(*read);
        let atom = folded_member_atom(unit, pc)?;
        let (value, native) = self.own_native(object, atom)?;
        Some((
            pc + 1,
            GlobalRead::NativeMember {
                value,
                native,
                holder: self.native_holder(object)?,
                folds: true,
                cell,
                link: ReceiverLink::None,
            },
        ))
    }

    /// The native function own data property `atom` of `holder` holds now, with its value.
    fn own_native(
        &self,
        holder: Value,
        atom: quench_runtime::bytecode::Atom,
    ) -> Option<(Value, quench_runtime::tier_surface::Native)> {
        let value = self.own_plain_data(holder, atom)??;
        let quench_runtime::tier_surface::FunctionRecord {
            kind: quench_runtime::tier_surface::FunctionKind::Native(native),
            ..
        } = self.function_record(value)?
        else {
            return None;
        };
        Some((value, *native))
    }

    /// The read a by-name load of a global name makes, where the load throws on a name the global scope answers.
    fn throwing_global_name_read(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        load: quench_runtime::bytecode::WideInstruction,
    ) -> Option<GlobalRead> {
        if !quench_runtime::staged::meaning::means(
            load,
            quench_runtime::staged::meaning::Meaning::ThrowingNameLoad,
        ) || !self.reads_global_scope(program, function, load.atom_index())
        {
            return None;
        }
        Some(self.stable_global_read(program, load.atom_index(), load.cache_site_index()))
    }

    /// The exact shape of `holder`, an object whose own native functions code calls inline,
    /// made a watched prototype so that a write to one of its values retires that code.
    fn native_holder(&mut self, holder: Value) -> Option<u32> {
        self.mark_prototype(holder);
        Some(self.object_data(holder)?.shape())
    }
}

/// The PCs a jump or a branch table enters: where control may arrive other than by falling through.
fn branch_targets(
    code: &[quench_runtime::bytecode::WideInstruction],
) -> quench_runtime::dataflow::BitSet {
    let mut entered = quench_runtime::dataflow::BitSet::with_capacity(code.len());
    for (pc, instruction) in code.iter().enumerate() {
        quench_runtime::bytecode::for_each_instruction_successor(pc, *instruction, |successor| {
            if successor != pc + 1 {
                entered.insert(successor);
            }
        });
    }
    entered
}

/// The captured callee a depth-zero `LoadCapture` holds, where its function declares the capture slot.
fn declared_capture_callee(
    program: &ResidualProgram,
    function: u32,
    load: quench_runtime::bytecode::WideInstruction,
    callee: Value,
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

/// The field read at `member` of the register its straight-line predecessor loads: the atom it reads and that load.
fn defined_field_read(
    code: &[quench_runtime::bytecode::WideInstruction],
    entered: &quench_runtime::dataflow::BitSet,
    member: usize,
) -> Option<(
    quench_runtime::bytecode::Atom,
    quench_runtime::bytecode::WideInstruction,
)> {
    if code[member].op().immediate_role() != quench_runtime::bytecode::ImmediateRole::FieldLookup {
        return None;
    }
    let quench_runtime::bytecode::FieldLookup::Atom { atom, base, .. } =
        code[member].field_lookup()?
    else {
        return None;
    };
    let read = member.checked_sub(1)?;
    if entered.contains(member) || Some(base.register_index()?) != code[read].defined_register() {
        return None;
    }
    Some((atom, code[read]))
}

/// The receiver link of a Map or Set member read: the shape its cache saw, with the prototype it saw hold the member.
fn collection_link(seen: Option<Value>, observed: quench_runtime::vm::FieldCache) -> ReceiverLink {
    match seen {
        Some(prototype) => ReceiverLink::Collection {
            shape: observed.receiver,
            link: quench_runtime::tier_surface::ProtoLink::of(prototype).bits(),
        },
        None => ReceiverLink::None,
    }
}

/// The slot-and-value cell a Stable global read holds, for a folded member read to subscribe to.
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

/// The atom of the `GetField` at `pc + 1` that reads the register the instruction at `pc` defines: the member a global read holds.
fn folded_member_atom(unit: &lane_unit::Unit, pc: usize) -> Option<quench_runtime::bytecode::Atom> {
    let (base, member) = (
        unit.instructions.get(pc)?.result_register(),
        unit.instructions.get(pc + 1)?,
    );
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

/// The PC of the instruction defining the callee register of the call at `call`, if it is the only
/// one reaching it: the nearest before the call that writes the register, with no jump landing
/// between the two.
fn straight_definition(
    code: &[quench_runtime::bytecode::WideInstruction],
    entered: &quench_runtime::dataflow::BitSet,
    call: usize,
) -> Option<usize> {
    let callee = code[call].register_b();
    let defined = (0..call).rev().find(|pc| {
        code[*pc]
            .written_registers()
            .any(|register| register == callee)
    })?;
    (defined + 1..=call)
        .all(|pc| !entered.contains(pc))
        .then_some(defined)
}

/// The by-name loads of a global object a folded member read holds (`GlobalRead::NativeMember`'s `cell`): a Stable read at `pc` whose
/// member read at `pc + 1` holds the same cell fact. The base table keeps these as held rows (`globals::global_row`), with no live slot
/// read per use; the body subscribes to the fact, so a reassignment retires it.
fn held_objects(loads: &[(usize, GlobalRead)]) -> Vec<usize> {
    loads.iter().filter_map(|(pc, read)| {
        let GlobalRead::Stable { fact, .. } = read else { return None };
        let member = |next: &(usize, GlobalRead)| next.0 == pc + 1 && matches!(next.1, GlobalRead::NativeMember { cell: Some(cell), .. } if cell.fact == *fact);
        loads.iter().any(member).then_some(*pc)
    }).collect()
}
