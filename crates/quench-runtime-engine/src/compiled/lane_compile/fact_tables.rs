//! What a lane body's lowering reads from the VM: the call targets, field proofs and names a unit's facts are taken from.

use super::*;

/// Whether the `depth`-th enclosing function of `function`, by the program's static parent chain,
/// is the root: depth zero is the parent (a capture read's environment is its closure's scope).
pub(super) fn reaches_root(program: &ResidualProgram, function: u32, depth: u16) -> bool {
    let mut current = function;
    for _ in 0..=depth {
        let Some(parent) = program
            .function_get(current as usize)
            .and_then(|body| body.parent)
        else {
            return false;
        };
        current = parent;
    }
    current == quench_runtime::vm::ROOT_FUNCTION_ID
}

/// The capture reads of `unit`'s own instructions that read a written-once root binding of the
/// active program (`Vm::root_slot_written_once`), by PC, with the value the root environment's
/// slot holds now, where that value is an initialized function. A read reaches the root by
/// `reaches_root`; the root environment is the one its activation promoted (`root_environment`).
// HAND-WRITTEN [Operation LoadCapture]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn root_constants(
    vm: &Vm,
    function: u32,
    unit: &lane_unit::Unit,
) -> std::collections::BTreeMap<usize, Value> {
    let program_id = vm.active_program;
    let (Some(program), Some(environment)) = (
        vm.programs.residual(program_id),
        vm.programs.root_environment(program_id),
    ) else {
        return Default::default();
    };
    unit.instructions
        .iter()
        .enumerate()
        .filter_map(|(pc, instruction)| {
            let Some(quench_runtime::staged::Operation::LoadCapture { depth, slot, .. }) =
                crate::compiled::decoded(instruction)
            else {
                return None;
            };
            let own = matches!(unit.origins.get(pc)?, lane_unit::Origin::Caller(_));
            if !own
                || !reaches_root(program, function, depth)
                || !vm.root_slot_written_once(program_id, slot)
            {
                return None;
            }
            let value = vm
                .heap_reads()
                .environment_slot(environment, usize::from(slot))?;
            (value != Value::DELETED && vm.function_record(value).is_some()).then_some((pc, value))
        })
        .collect()
}

/// The (function, PC) each construction of `unit` is recorded at: the caller's own PC, or the
/// inlined callee's (`Lowering::virtual_construct_plan`).
// HAND-WRITTEN [Meaning Construct]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn construction_sites(
    unit: &lane_unit::Unit,
    function: u32,
) -> impl Iterator<Item = (u32, u32)> + '_ {
    unit.instructions
        .iter()
        .enumerate()
        .filter(|(_, instruction)| {
            quench_runtime::staged::meaning::means(
                *instruction,
                quench_runtime::staged::meaning::Meaning::Construct,
            )
        })
        .filter_map(move |(pc, _)| match unit.origins.get(pc).copied()? {
            lane_unit::Origin::Caller(record) => Some((function, record)),
            lane_unit::Origin::Inlined { frame, pc } => {
                Some((unit.frames[frame].target.function, pc))
            }
        })
}

/// The scalar plans of `unit`'s constructions that `plan` answers, by (function, PC).
pub(crate) fn construction_plans(
    unit: &lane_unit::Unit,
    function: u32,
    plan: &dyn Fn(u32, u32) -> Option<ScalarConstructPlan>,
) -> std::collections::BTreeMap<(u32, u32), ScalarConstructPlan> {
    construction_sites(unit, function)
        .filter_map(|site| Some((site, plan(site.0, site.1)?)))
        .collect()
}

/// The names of the functions `unit` sets, as `vm` names them now (`FactTables::of`).
// HAND-WRITTEN [Meaning SetFunctionName]
// Why: the u-jit lane lowering decides this instruction's meaning itself instead of projecting its staged row.
// Delete by: deleting the u-jit lane family whole; the residual (Emit over staged rows) and the b-jit stencils already cover every mode.
pub(super) fn name_facts(vm: &Vm, unit: &lane_unit::Unit, tables: &mut FactTables) {
    for instruction in &unit.instructions {
        if quench_runtime::staged::meaning::means(
            instruction,
            quench_runtime::staged::meaning::Meaning::SetFunctionName,
        ) {
            let key = (instruction.cache_site_index(), instruction.atom_index());
            if let Some(name) = vm.native_function_name(key.0, key.1) {
                tables.names.insert(key, name);
            }
        }
    }
}

impl FactTables {
    /// Records the stable shapes among the field loads' shapes and holders, as `vm` keeps them.
    fn record_stable_shapes(&mut self, vm: &Vm, fields: &[Option<Vec<NativeFieldLoad>>]) {
        for load in fields.iter().flatten().flatten() {
            for shape in std::iter::once(load.shape).chain(load.holder) {
                if vm.shape_is_stable(shape) {
                    self.stable_shapes.insert(shape);
                }
            }
        }
    }

    /// What `vm` answers now to the questions `function`'s lowering of `unit` may ask;
    /// `construct` names a construction's scalar plan.
    pub(crate) fn of(
        vm: &Vm,
        function: u32,
        unit: &lane_unit::Unit,
        fields: &[Option<Vec<NativeFieldLoad>>],
        global_reads: &quench_runtime::vm::global_facts::GlobalReads,
        construct: &dyn Fn(u32, u32) -> Option<ScalarConstructPlan>,
    ) -> Self {
        use quench_runtime::vm::global_facts::GlobalRead;
        let mut tables = Self::default();
        let read_values =
            (0..unit.instructions.len()).filter_map(|pc| match global_reads.get(&pc)? {
                GlobalRead::NativeMember { value, .. } => Some(*value),
                read => read.folded_value(),
            });
        let frame_values = unit
            .frames
            .iter()
            .filter_map(|frame| frame.target.identity());
        for value in read_values.chain(frame_values) {
            if tables.instanceofs.contains_key(&value.to_bits()) {
                continue;
            }
            if let Some(fact) = vm.instanceof_fact(value) {
                tables.instanceofs.insert(value.to_bits(), fact);
            }
        }
        tables.record_stable_shapes(vm, fields);
        name_facts(vm, unit, &mut tables);
        tables.own_constants = vm.own_constants();
        tables.construct_plans = construction_plans(unit, function, construct);
        tables.root_program = vm.active_program;
        tables.root_constants = root_constants(vm, function, unit);
        tables
    }

    pub(crate) fn own_constant(&self, atom: Atom) -> Option<OwnConstant> {
        self.own_constants.get(&atom).copied()
    }

    pub(super) fn construct_plan(&self, function: u32, pc: u32) -> Option<ScalarConstructPlan> {
        self.construct_plans.get(&(function, pc)).cloned()
    }

    pub(crate) fn instanceof(
        &self,
        constructor: Value,
    ) -> Option<quench_runtime::code_dependencies::InstanceofFact> {
        self.instanceofs.get(&constructor.to_bits()).copied()
    }

    pub(crate) fn shape_stable(&self, shape: u32) -> bool {
        self.stable_shapes.contains(&shape)
    }

    pub(crate) fn name(
        &self,
        site: u16,
        atom: Atom,
    ) -> Option<(quench_runtime::staged::add_plan::Transition, u64)> {
        self.names.get(&(site, atom)).copied()
    }

    /// The root constant the capture read at `pc` takes (`root_constants`), with its program.
    pub(crate) fn root_constant(
        &self,
        pc: usize,
    ) -> Option<(quench_runtime::vm::program_store::ProgramId, Value)> {
        self.root_constants
            .get(&pc)
            .map(|value| (self.root_program, *value))
    }
}
