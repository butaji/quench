//! What a lane unit's by-name loads read at compile time: the global scope's bindings.
use super::*;
#[quench_macros::test_visible]
#[path = "lane_sites/code_flow.rs"]
mod code_flow;
#[path = "lane_sites/global_stores.rs"]
mod global_stores;
#[path = "lane_sites/helpers.rs"]
mod helpers;
#[path = "lane_sites/host_intrinsics.rs"]
mod host_intrinsics;
#[path = "lane_sites/native_members.rs"]
mod native_members;
use code_flow::*;
pub use global_stores::LaneSitesGlobalStores;
use helpers::*;
pub use native_members::LaneSitesNativeMembers;

use super::base_region::callees::Held;
use quench_runtime::vm::global_facts::{
    GlobalRead, GlobalReads, GlobalSlot, GlobalTable, ReceiverLink, StableCell, scalar_native,
};

type NativeMember = (
    quench_runtime::value::Value,
    quench_runtime::tier_surface::Native,
    u32,
);

#[quench_macros::ext(CompiledLaneSitesVm)]
impl Vm {
    /// The PCs of `unit` whose by-name loads read the global scope as the lane's own does
    /// (`dispatch_fast::name_resolution`): in a function whose unresolved names are
    /// global and resolve statically, a name no internal binding owns; each with its constant
    /// where the name is an immutable global (`builtins::IMMUTABLE_GLOBALS`), else with the
    /// cell it reads now as a Stable fact (`Vm::stable_global_read`).
    pub fn global_reads_in_lane(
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
        let mut stored: Vec<Option<GlobalRead>> = Vec::new();
        for (pc, _, slot) in slots.iter().filter(|(_, store, _)| *store) {
            let atom = unit.instructions[*pc].atom_index().index();
            if stored.len() <= atom {
                stored.resize(atom + 1, None);
            }
            if stored[atom].is_none() {
                stored[atom] = Some(*slot);
            }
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
    fn global_name_loads(
        &self,
        program: &ResidualProgram,
        function: u32,
        unit: &lane_unit::Unit,
    ) -> Vec<(usize, quench_runtime::bytecode::Atom, u16)> {
        unit.instructions
            .iter()
            .enumerate()
            .filter_map(|(pc, instruction)| {
                let (atom, site) =
                    quench_runtime::staged::meaning_facts::loaded_name_site(*instruction)?;
                Some((pc, atom, site))
            })
            .filter(|(pc, atom, _)| {
                let function = unit_function(unit, function, *pc);
                self.reads_global_scope(program, function, *atom)
            })
            .collect()
    }

    /// The by-name global accesses of `unit` as `table`'s tier takes them: the lane's own
    /// (`global_reads_in_lane`), or the b-jit's, where a load of a global object's own data property that
    /// is no constant is held as a slot of the object's layout too, which its row reads live.
    pub fn global_table(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        unit: &lane_unit::Unit,
        table: GlobalTable,
    ) -> GlobalReads {
        self.global_table_with_captures(program, function, unit, table, &[])
    }

    /// Collects the function's global and folded host-intrinsic reads, including live captured math intrinsics.
    pub fn global_table_with_captures(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        unit: &lane_unit::Unit,
        table: GlobalTable,
        captured: &[(usize, Value)],
    ) -> GlobalReads {
        let reads = self.global_reads_in_lane(program, function, unit);
        let loads = reads.range(0..=usize::MAX).map(|(pc, read)| (pc, *read));
        match table {
            GlobalTable::Lane => loads
                .map(|(pc, read)| (pc, self.native_read_in_lane(unit, pc, read)))
                .collect(),
            GlobalTable::Base => {
                let stores = self.lexical_stores(program, function, unit);
                let lexical = lexical_loads(self, program, function, unit);
                let captured_intrinsics = host_intrinsics::captured_host_intrinsics(self, captured);
                loads
                    .map(|(pc, read)| {
                        let read = if held_object(&reads, pc, read) {
                            read
                        } else {
                            self.slot_load(unit, pc, read)
                        };
                        (pc, self.native_slot(pc, unit, read))
                    })
                    .chain(stores)
                    .chain(lexical)
                    .chain(captured_intrinsics)
                    .collect()
            }
        }
    }

    /// The by-name load at `pc` of a global object's own data property that holds a scalar native (`parseInt`), as the
    /// lane reads it: a `NativeSlot` the call guards by identity (`lane_region::native_calls`), where the load is a
    /// `Stable` read of that same function; `read` otherwise.
    fn native_read_in_lane(
        &mut self,
        unit: &lane_unit::Unit,
        pc: usize,
        read: GlobalRead,
    ) -> GlobalRead {
        let GlobalRead::Stable { value, .. } = read else {
            return read;
        };
        let instruction = unit.instructions[pc];
        let Some(atom) = quench_runtime::staged::meaning_facts::loaded_name_atom(instruction)
        else {
            return read;
        };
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
    pub(in crate::compiled) fn native_of(
        &self,
        value: quench_runtime::value::Value,
    ) -> Option<quench_runtime::tier_surface::Native> {
        use quench_runtime::host::HostIntrinsic;
        use quench_runtime::tier_surface::{FunctionKind, Native};
        let record = self.function_record(value)?;
        match record.kind() {
            FunctionKind::Native(Native::HostFunction) => {
                let op = self.host_operation_index(record.env)? as usize;
                match self.host.host_function_intrinsic(op)? {
                    HostIntrinsic::FloatSqrt => Some(Native::MathSqrt),
                    HostIntrinsic::FloatSin => Some(Native::MathSin),
                    HostIntrinsic::FloatCos => Some(Native::MathCos),
                    HostIntrinsic::ExactAbs => Some(Native::MathAbs),
                    _ => None,
                }
            }
            FunctionKind::Native(native) => Some(native),
            _ => None,
        }
    }

    /// The by-name load at `pc` held as a slot of the global object's layout where its read is no
    /// constant and the object owns the name as a data property (`Vm::stable_global_slot`), or as a global lexical
    /// binding's word read live (`Vm::global_lexical_slot`); `read` otherwise.
    fn slot_load(&mut self, unit: &lane_unit::Unit, pc: usize, read: GlobalRead) -> GlobalRead {
        let instruction = unit.instructions[pc];
        let loaded = matches!(read, GlobalRead::Stable { .. } | GlobalRead::Dynamic)
            .then(|| quench_runtime::staged::meaning_facts::loaded_name_atom(instruction))
            .flatten();
        let Some(atom) = loaded else {
            return read;
        };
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
            && self.programs.names_are_global(self.active.program)
            && (!self
                .atom_class(atom)
                .contains(quench_runtime::vm::object::AtomClass::INTERNAL)
                || quench_runtime::bytecode::INTERNAL_GLOBAL_BINDINGS
                    .contains(&self.atom_name(atom)))
    }

    /// Resolve each plain call's source once for both held identities and guarded native members.
    /// A captured declaration is checked on entry, a stable global is held by its cell dependency.
    pub fn callee_facts(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        code: &[quench_runtime::bytecode::WideInstruction],
        candidates: &[DirectCandidates],
    ) -> (Vec<Option<Held>>, Vec<Option<NativeMember>>) {
        let entered = branch_targets(&program.function(function as usize).handlers, code);
        (0..code.len())
            .map(|call| {
                let Some(source) = straight_definition(code, &entered, call) else {
                    return (None, None);
                };
                let held = candidates
                    .get(call)
                    .and_then(|site| site.first())
                    .and_then(|target| {
                        self.callee_held_by(program, function, code[source], target.callee)
                    });
                let member = self.native_member_callee(program, function, code, &entered, source);
                (held, member)
            })
            .unzip()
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
        if let Some(slot) = quench_runtime::staged::meaning_facts::own_capture_slot(
            quench_runtime::staged::Operation::<u64, ()>::of(load).as_ref(),
        ) {
            return captured_callee(program, function, slot, callee);
        }
        let (atom, site) = quench_runtime::staged::meaning_facts::loaded_name_site(load)?;
        if !self.reads_global_scope(program, function, atom) {
            return None;
        }
        match self.stable_global_read(program, atom, site) {
            GlobalRead::Stable { value, fact, .. } if value == callee => Some(Held::Global(fact)),
            _ => None,
        }
    }

    /// The native a field read at `member` defines, as `native_callees` names it.
    fn native_member_callee(
        &mut self,
        program: &ResidualProgram,
        function: u32,
        code: &[quench_runtime::bytecode::WideInstruction],
        entered: &quench_runtime::bitset::BitSet,
        member: usize,
    ) -> Option<NativeMember> {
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
        entered: &quench_runtime::bitset::BitSet,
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
        if entered.contains(member) || Some(base.register_index()?) != code[read].defined_register()
        {
            return None;
        }
        let load = code[read];
        let (global_atom, site) = quench_runtime::staged::meaning_facts::loaded_name_site(load)?;
        if !self.reads_global_scope(program, function, global_atom) {
            return None;
        }
        let GlobalRead::Stable { value: object, .. } =
            self.stable_global_read(program, global_atom, site)
        else {
            return None;
        };
        Some((object, atom))
    }

    /// The field read that follows the global read `read` at `pc` and reads its register, where
    /// the member it names is an own data property holding a native function now.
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
        let holder = self.native_holder(object)?;
        let cell = stable_cell(*read);
        if let Some(native) = self.native_of(value) {
            return Some((
                pc + 1,
                GlobalRead::NativeMember {
                    value,
                    native,
                    holder,
                    folds: true,
                    cell,
                    link: ReceiverLink::None,
                },
            ));
        }
        let intrinsic = self.resolve_host_intrinsic(value)?;
        host_intrinsics::host_intrinsic_member(value, intrinsic, holder, cell).map(|r| (pc + 1, r))
    }

    /// The exact shape of `holder`, an object whose own native functions code calls inline,
    /// made a watched prototype so that a write to one of its values retires that code.
    pub(super) fn native_holder(&mut self, holder: Value) -> Option<u32> {
        self.mark_prototype(holder);
        Some(self.object_data(holder)?.shape().raw())
    }
}

/// The property the GetField at `pc + 1` reads of the value the instruction at `pc` defines.
fn member_read_atom(unit: &lane_unit::Unit, pc: usize) -> Option<quench_runtime::bytecode::Atom> {
    let base = unit.instructions.get(pc)?.result_register();
    let member = unit.instructions.get(pc + 1)?;
    if !quench_runtime::staged::meaning_facts::is_get_field_operation(
        quench_runtime::staged::Operation::<u64, ()>::of(*member).as_ref(),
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

/// The capture `slot` of the body's own scope, held as the callee `callee` the site recorded where `function` declares it.
fn captured_callee(
    program: &ResidualProgram,
    function: u32,
    slot: u16,
    callee: quench_runtime::value::Value,
) -> Option<Held> {
    let declared = program
        .function_get(function as usize)?
        .declared_captures
        .contains(&slot);
    declared.then_some(Held::Captured {
        slot,
        callee: callee.to_bits(),
    })
}
