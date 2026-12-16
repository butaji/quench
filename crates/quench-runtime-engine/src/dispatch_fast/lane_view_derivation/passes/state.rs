//! The state a derivation's passes share: the function facts the scan fixes once, and the
//! specialization outputs each pass fills in, empty until it runs.
use super::*;

/// The facts of a function and its program that the record scan and the passes read, derived once.
pub(super) struct FunctionFacts<'a, 'live> {
    pub(super) function: &'a Function,
    pub(super) constants: &'a [Value],
    pub(super) live: &'a dyn Fn() -> Option<
        &'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>,
    >,
    pub(super) decoded: Vec<WideInstruction>,
    pub(super) wasm: bool,
    pub(super) plan: crate::compiled::admission::RecordPlan,
    pub(super) resolves_names: bool,
    pub(super) admits_returns: bool,
    pub(super) memory_register: Option<quench_runtime::bytecode::Register>,
    pub(super) entered: InstructionSet,
    /// The program keys its tables by value (`KeyRule::TypedValue`): the row each record installs.
    pub(super) typed: bool,
}

/// What the specialization passes fill in, empty until each one runs.
#[derive(Default)]
pub(super) struct Specialized {
    pub(super) vector_regions: Box<[vector_region::VectorRegion]>,
    pub(super) environment_window: Option<EnvironmentWindow>,
    pub(super) loops: Box<[LoopSite]>,
    pub(super) int_kinds: Option<int_kinds::IntKinds>,
    pub(super) int_speculating: Vec<(u32, LaneRow, LaneRow)>,
    pub(super) allocations: Vec<(u32, quench_runtime::vm::allocation_forms::AllocationForms)>,
    pub(super) placements: Vec<(u32, quench_runtime::staged::lifetime::Placed)>,
    pub(super) entries: Box<[u64]>,
    pub(super) returns_from_entry: bool,
}

impl<'a, 'live> FunctionFacts<'a, 'live> {
    /// The facts of one derivation's function, decoded and derived once here.
    pub(super) fn of(
        function: &'a Function,
        constants: &'a [Value],
        live: &'a dyn Fn() -> Option<
            &'live std::rc::Rc<quench_runtime::compile::liveness::RegisterMasks>,
        >,
        kind: quench_runtime::bytecode::ProgramKind,
        plan: crate::compiled::admission::RecordPlan,
        proper_tail_calls: bool,
        typed: bool,
    ) -> Self {
        // A returning call is admitted by its function and host (`returning_call_admitted`), both fixed here.
        let admits_returns = quench_runtime::staged::call_complete::concrete_admits_returning_call(
            proper_tail_calls,
            function.strict,
        );
        // Each pass below reads instructions by PC; they are decoded once, here.
        let decoded: Vec<WideInstruction> = function.instructions().collect();
        // Only Wasm bodies access linear memory.
        let wasm = kind == quench_runtime::bytecode::ProgramKind::Wasm;
        let memory_register = wasm.then(|| memory_register(function)).flatten();
        let entered = entered_records(&decoded, function.parameter_end_pc);
        Self {
            function,
            constants,
            live,
            decoded,
            wasm,
            plan,
            resolves_names: function.has_dynamic_scope_access(),
            admits_returns,
            memory_register,
            entered,
            typed,
        }
    }

    /// The record scan's view of these facts, which fills `kept_arguments` (`Scan`).
    pub(super) fn scan<'s>(
        &'s self,
        kept_arguments: &'s quench_stack::lazy::Lazy<quench_stack::lazy::Derive<Function, Option<quench_runtime::bytecode::KeptArguments>>>,
    ) -> Scan<'s, 'live> {
        Scan {
            function: self.function,
            decoded: &self.decoded,
            constants: self.constants,
            live: self.live,
            memory_register: self.memory_register,
            entries: &self.entered,
            wasm: self.wasm,
            resolves_names: self.resolves_names,
            kept_arguments,
            typed: self.typed,
        }
    }
}

impl Specialized {
    /// The registers its records read as `Speculative` int32s (`int_steps::native_handed_doubles`).
    pub(super) fn speculative_registers(&self) -> Box<[u16]> {
        // Only a native loop exit can hand back unchecked register writes.
        if self.loops.is_empty() {
            return Box::new([]);
        }
        self.int_kinds
            .as_ref()
            .map(int_kinds::IntKinds::speculative)
            .unwrap_or_default()
    }
}
