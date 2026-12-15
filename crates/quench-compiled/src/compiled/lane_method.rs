//! The method one lane body's code makes, from facts its plan or its image established. Kept
//! apart from the JIT plan so an image installer links no lowering or machine IR.
use super::lane_compile::LaneDependencies;
use super::lane_facts::amortizes_entry;
use super::*;
use quench_facts::call_facts::{Forget, ReturnFact};

/// What a lane body's plan and lowering established: everything `finish_lane_method` holds but
/// its code. An image body linked at its run address has the same facts without a lowering.
pub struct LaneMethodFacts {
    pub unit: lane_unit::Unit,
    pub stable: region_facts::StableFacts,
    pub fields: Vec<Option<Vec<std::rc::Rc<NativeFieldLoad>>>>,
    pub direct: Box<[DirectCallee]>,
    pub closed: bool,
    pub function: u32,
    /// Whether the function's records address a local (`CallPlan::addresses_locals`).
    pub addresses_locals: bool,
    pub invalidation: quench_runtime::code_dependencies::Invalidation,
    pub tiers: &'static Tiers,
    pub fault_poll: bool,
    pub exits: ExitTable,
    pub summary: Option<region_facts::TypeSummary>,
    pub clif: Option<String>,
    /// Whether the code makes proven calls (`LaneMethod::proven_calls`): an image body's, whose
    /// calls name no `direct` callee but still bind shadow frames.
    pub proven_calls: bool,
}

/// The method one lane body's code makes, from what its plan or its image established. Shared by
/// a freshly compiled body and by an image body, so installing an image never constructs the
/// lowering or its machine IR.
pub fn finish_lane_method(
    memory: CodeMemory,
    scalar: Option<usize>,
    proven: Option<(usize, Box<[quench_runtime::typed_ir::Type]>)>,
    facts: LaneMethodFacts,
) -> Option<LaneMethod> {
    dump_lane_method_clif(&memory, facts.function, scalar, facts.clif.as_deref());
    let code = lane_code(memory, scalar, proven);
    Some(lane_method_of(code, facts))
}

/// The code a lane body's method runs: the memory holding it, and its entry points at the
/// addresses they have there.
struct LaneCode {
    memory: CodeMemory,
    entry: BodyEntry,
    scalar: Option<usize>,
    proven: Option<(usize, Box<[quench_runtime::typed_ir::Type]>)>,
}

/// Writes the lane body's code at `memory` (its CLIF, when a native dump directory is set), as the
/// `scalar` and `function` it was made for.
fn dump_lane_method_clif(
    memory: &CodeMemory,
    function: u32,
    scalar: Option<usize>,
    clif: Option<&str>,
) {
    if let (Some(directory), Some(clif)) = (native_dump_directory(), clif) {
        dump_native_code(
            directory,
            DumpSite::Body { function, scalar },
            memory,
            clif,
            "",
        );
    }
}

/// The entry points of the code at `memory`: the entry, and the scalar and proven entries at their
/// offsets from it.
fn lane_code(
    memory: CodeMemory,
    scalar: Option<usize>,
    proven: Option<(usize, Box<[quench_runtime::typed_ir::Type]>)>,
) -> LaneCode {
    // SAFETY: the lane region lowers a body with the lane body ABI (`body_signature_in_lane`).
    let entry = unsafe { std::mem::transmute::<*mut u8, BodyEntry>(memory.pointer()) };
    let base = memory.pointer().addr();
    LaneCode {
        entry,
        scalar: scalar.map(|at| base + at),
        proven: proven.map(|(at, params)| (base + at, params)),
        memory,
    }
}

/// The dependencies and the recovery space the lane body's `facts` name.
fn lane_dependencies(
    facts: &LaneMethodFacts,
) -> (LaneDependencies, crate::compiled::lane_interface::LaneRecoverySpace) {
    (
        LaneDependencies::of(
            facts.fields.iter().flatten().flatten().cloned(),
            &facts.direct,
        ),
        crate::compiled::lane_interface::recovery_space_inlined(&facts.unit.frames),
    )
}

/// Whether a direct callee's body polls the fault flag, so the caller's code must too.
fn any_callee_polls(direct: &[DirectCallee]) -> bool {
    direct
        .iter()
        .any(|callee| callee.body.as_ref().is_some_and(|body| body.fault_poll))
}

/// The method `facts` make over the code `code` runs.
fn lane_method_of(code: LaneCode, facts: LaneMethodFacts) -> LaneMethod {
    let amortizes = amortizes_entry(facts.tiers, &facts.unit, facts.function, &facts.direct);
    let (dependencies, recovery_space) = lane_dependencies(&facts);
    let certificate = crate::compiled::checks_certificate::leaves_certificate(&facts.exits);
    LaneMethod {
        certificate,
        dependencies,
        entry_facts: quench_runtime::vm::engine_types::EntryFacts::of(facts.addresses_locals),
        stable: facts.stable,
        invalidation: facts.invalidation,
        returns: ReturnFact::forget(Forget::Imaged),
        _code: Some(code.memory),
        entry: code.entry,
        resumes: Default::default(),
        scalar: code.scalar,
        proven: code.proven,
        rows: None,
        recovery_space,
        fault_poll: facts.fault_poll || any_callee_polls(&facts.direct),
        // A body that names a callee's body retires with it (`DirectCallee::method`).
        names_shapes: !facts.fields.is_empty() || !facts.direct.is_empty(),
        exits: facts.exits,
        inlined: facts.unit.frames,
        scratch_width: usize::from(facts.unit.registers - facts.unit.caller_registers),
        caller_registers: facts.unit.caller_registers,
        frame_reach: 0,
        amortizes,
        calls: quench_runtime::vm::engine_types::BodyCalls::of(facts.direct, facts.proven_calls),
        closed: facts.closed,
        framed: false,
        _records: Vec::new(),
        constructors: Box::default(),
        realm_bound: false,
        summary: facts.summary,
        withdrawn: Default::default(),
    }
}
