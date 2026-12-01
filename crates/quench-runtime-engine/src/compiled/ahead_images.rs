//! The ahead-of-time image of a program as a loadable file. `AheadImages` holds the program's
//! lowered `AotImage` (`aot_image::lower`), links it into the VM that loads it
//! (`aot_image::live::install`), and reads and writes the file (`aot_image::file`). A recording
//! bundles the images of one run into one file.
use super::lane_unit::Origin;
use super::*;
#[cfg(feature = "jit")]
use crate::aot_image::symbols::Symbol;
use crate::aot_image::{
    self, AotImage,
    file::Words,
    live::{self, LiveImage},
};
use crate::aot_image::{LaneImage, base::BaseImage, symbols::SymbolTable};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::compile::aot_facts::AotFacts;
#[cfg(feature = "jit")]
use quench_runtime::vm::jit_backend::relocatable_code::RelocatableCode;
#[cfg(feature = "jit")]
use std::collections::BTreeMap;
#[cfg(feature = "jit")]
#[path = "ahead_images/constructions.rs"]
pub(crate) mod constructions;
#[cfg(feature = "jit")]
#[path = "ahead_images/fields.rs"]
pub(crate) mod fields;

/// This build of the engine and the core (`build.rs`): the only build an ahead image runs on.
pub const AHEAD_BUILD_ID: u64 = match u64::from_str_radix(env!("QUENCH_ENGINE_BUILD_ID"), 16) {
    Ok(id) => id,
    Err(_) => 0,
};

/// The link-time hook through which the core's `quench compile` reads this build (`native_link::NativeSupport::check_build`).
#[unsafe(no_mangle)]
fn quench_engine_build_id() -> u64 {
    AHEAD_BUILD_ID
}
const _: fn() -> u64 = quench_engine_build_id;

pub use quench_runtime::vm::engine_types::AHEAD_BUILD_ID_PREFIX;

/// `AHEAD_BUILD_ID_PREFIX` and the build ID, kept in every object of this crate's library so
/// `quench compile` can read which build a runtime library is before it links an image against
/// it (`native_link::NativeSupport::check_build`): an image only runs on its own build.
#[used]
pub(crate) static AHEAD_BUILD_ID_MARK: [u8; 32] = {
    let id = env!("QUENCH_ENGINE_BUILD_ID").as_bytes();
    let mut mark = [0u8; 32];
    let mut at = 0;
    while at < 16 {
        mark[at] = AHEAD_BUILD_ID_PREFIX[at];
        mark[16 + at] = id[at];
        at += 1;
    }
    mark
};

/// What names a program: a hash of its source text and every function's registers and opcodes
/// (atom numbers are per VM, so no operand), which an image is valid for and no other (plus the helper count the code was linked against; it is a validity key, never a reason to treat a program specially).
pub fn ahead_program_fingerprint(program: &ResidualProgram) -> u64 {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0000_0100_0000_01b3;
    let mix = |hash: u64, bytes: &[u8]| {
        bytes.iter().fold(hash, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(FNV_PRIME)
        })
    };
    let mut hash = mix(FNV_OFFSET, &(super::LaneHelper::COUNT as u32).to_le_bytes());
    hash = mix(hash, program.source_text().unwrap_or_default().as_bytes());
    // Each function as the image lowered it (`lowered_function`): a tier-0 record and its promoted
    // record differ in opcodes, so a program fingerprinted before and after a promotion would not match.
    for index in 0..program.function_count() {
        let function = program.lowered_function(index);
        hash = mix(hash, &function.registers.to_le_bytes());
        hash = function.instructions().fold(hash, |hash, instruction| {
            mix(hash, &(instruction.op() as u16).to_le_bytes())
        });
    }
    hash
}

/// The calls the unit of an image's lane body inlines: each call whose target the closed world
/// proves (`AotFacts::call_target`), bound by its function, which its admission does not compare
/// (`Lowering::closed_call`). A callee whose leaves restart the call (`numeric_restartable`) leaves
/// at its call; any other leaves into its own activation, materialized from the unit's frame
/// (`CallRecovery::Materialize`, the join's inlined leave).
fn closed_targets(
    program: &ResidualProgram,
    facts: &AotFacts,
    (caller, pc): (u32, u32),
) -> Vec<lane_unit::CallTarget> {
    let _ = program;
    let target = facts.function_facts(caller).call_target(pc);
    target
        .map(|function| lane_unit::CallTarget {
            callee: lane_unit::CalleeBinding::Function,
            function,
        })
        .into_iter()
        .collect()
}

/// The unit of `function`'s lane body under the closed world's call targets (`lane_unit::unit`, its
/// default budget); `None` where a frame it inlines would leave by making the callee's activation.
fn unit_of(program: &ResidualProgram, function: u32, facts: &AotFacts) -> Option<lane_unit::Unit> {
    unit_or_refusal(program, function, facts).ok()
}

/// `unit_of`, or why there is none.
fn unit_or_refusal(
    program: &ResidualProgram,
    function: u32,
    facts: &AotFacts,
) -> Result<lane_unit::Unit, &'static str> {
    let body = program
        .function_get(function as usize)
        .ok_or("no such function")?;
    let unit = lane_unit::unit(
        program,
        function,
        body,
        &|caller, pc| closed_targets(program, facts, (caller, pc)),
        &|callee| program.function_get(callee as usize),
    )
    .ok_or("no lane unit")?;
    if quench_runtime::trace::Channel::AotLanes.on() {
        let targets: Vec<_> = (0..body.code.len() as u32)
            .filter_map(|pc| {
                facts
                    .function_facts(function)
                    .call_target(pc)
                    .map(|target| (pc, target))
            })
            .collect();
        let frames: Vec<_> = unit
            .frames
            .iter()
            .map(|frame| (frame.target.function, frame.call))
            .collect();
        eprintln!(
            "aot-lanes: unit of function {function}: closed targets {targets:?}, inlined frames (function, call) {frames:?}"
        );
    }
    Ok(unit)
}

/// The code of the lane body `unit` lowers to under `facts` (`LaneHelpers::Ahead`), and whether
/// it polls for faults; `None` where it gives no native record.
#[cfg(feature = "jit")]
fn lowered_code(
    program: &ResidualProgram,
    unit: &lane_unit::Unit,
    function: u32,
    (facts, global_reads): (VmFacts<'_>, &quench_runtime::vm::global_facts::GlobalReads),
    fields: &lane_region::FieldSites,
    target: &quench_runtime::vm::jit_backend::NativeTarget,
) -> Result<(RelocatableCode, bool, ExitTable), &'static str> {
    // An image body is the lane projection's first body: it lowers from the leave set a JIT body starts
    // with (none), so every fact holds where it is proved, and a miss leaves as the JIT body's does.
    let admitted =
        super::admission::ahead_unit(function).ok_or("the image lowering is declined")?;
    // An image has no run to learn from, so it lowers as a JIT body that already left at its entry
    // (`lane_region::entry_leave` in its leave set): no requirement a run may skip (an inlined call's
    // receiver under `packet != null`, a field read under a branch) is checked at its entry. Each is
    // checked where the run reaches it; what every run needs is the closed world's to prove.
    let entry = [lane_region::entry_leave(unit)];
    let mut lowered = lane_region::lower_body(lane_region::BodyRequest {
        program,
        function_id: function,
        unit,
        helpers: LaneHelpers::Ahead,
        fields,
        global_reads,
        vm: facts,
        generic: &entry,
        direct: &BTreeMap::new(),
        frame_captures: &[],
        entry: None,
        number_reads: &[],
        views: Default::default(),
        admitted,
    })
    .ok_or("the lane lowering declines")?;
    if lowered.region.native == 0 {
        return Err("no native record");
    }
    let native = std::mem::replace(&mut lowered.region.function, ir::Function::new());
    let isa = quench_runtime::vm::jit_backend::ahead_lane_isa(target).ok_or("no lane ISA")?;
    let code = quench_runtime::vm::jit_backend::compile_function(
        native,
        &*isa,
        Some(admitted.code_ceiling()),
        |compiled, body| {
            RelocatableCode::extract_or_reason(compiled, body).map_err(|why| {
                if quench_runtime::trace::Channel::AotLanes.on() {
                    eprintln!("aot-lanes: function {function}: {why}");
                }
                NativeCompileRejection::Relocations
            })
        },
    )
    .map_err(|rejection| rejection_reason(function, rejection))?;
    Ok((
        code,
        lowered.region.fault_poll,
        std::mem::take(&mut lowered.region.exits),
    ))
}

/// The message a rejected image body is refused with, printing the structured rejection under
/// `QUENCH_TRACE=aot-lanes` (Cranelift's own error is printed where it is raised).
#[cfg(feature = "jit")]
fn rejection_reason(function: u32, rejection: NativeCompileRejection) -> &'static str {
    if quench_runtime::trace::Channel::AotLanes.on() {
        eprintln!("aot-lanes: function {function}: image body rejected: {rejection:?}");
    }
    match rejection {
        NativeCompileRejection::CodeSizeBudget => "code past the lane body budget",
        NativeCompileRejection::Relocations => "a relocation the image cannot name",
        _ => "Cranelift rejects the code",
    }
}

/// The lane body of `function` for an AOT image under the closed-world `facts`, whose leaves
/// return their exit words as a JIT lane's do (`AheadLeaves`). The whole-program values of `frozen` fold at their reads, each read checked where it is made
/// (`GlobalRead::Frozen`, `VmFacts::frozen_fields`), as the JIT's frozen division folds them. A
/// construction the closed world proves keeps its receiver as its fields (`constructions`). A call
/// the closed world proves reads its callee's words from the base body's record (`proven_calls`).
/// `None` where it gives no native record.
#[cfg(feature = "jit")]
pub(crate) fn closed_lane_image(
    program: &ResidualProgram,
    function: u32,
    (facts, frozen): (&AotFacts, &ClosedFrozen),
    (_base, calls): (&BaseImage, &[aot_image::CallSite]),
    symbols: &mut SymbolTable,
    target: &aot_image::ImageTarget,
) -> (Result<LaneImage, &'static str>, Vec<aot_image::CallSite>) {
    let unit = match unit_or_refusal(program, function, facts) {
        Ok(unit) => unit,
        Err(why) => return (Err(why), Vec::new()),
    };
    // The calls the closed world proves that the unit keeps as calls take records of the lane's own (`lane_call_sites`).
    // The symbols name them as the lowering goes, so the image keeps them whether or not the lane lowers.
    let own = lane_call_sites(&unit, function, facts, calls);
    let lane = lower_closed_lane(
        program,
        function,
        (facts, frozen),
        calls,
        &unit,
        &own,
        symbols,
        target,
    );
    (lane, own)
}

/// `closed_lane_image`'s lowering of `unit` with its own records `own`.
#[cfg(feature = "jit")]
#[allow(clippy::too_many_arguments)]
fn lower_closed_lane(
    program: &ResidualProgram,
    function: u32,
    (facts, frozen): (&AotFacts, &ClosedFrozen),
    calls: &[aot_image::CallSite],
    unit: &lane_unit::Unit,
    own: &[aot_image::CallSite],
    symbols: &mut SymbolTable,
    target: &aot_image::ImageTarget,
) -> Result<LaneImage, &'static str> {
    let sites: Vec<aot_image::CallSite> =
        calls.iter().cloned().chain(own.iter().cloned()).collect();
    let proven = proven_calls(program, unit, function, &sites, symbols);
    let plans = constructions::construct_plans(program, unit, function, facts, symbols);
    let strings = string_constants(program, unit, symbols);
    let fields = fields::guessed_fields(program, unit, facts, symbols);
    let plan_of = |caller: u32, pc: u32| plans.get(&(caller, pc)).cloned();
    let global_reads = super::frozen::frozen_unit_reads(program, unit, function, &frozen.globals);
    let facts = VmFacts {
        ahead: Some(lane_region::AheadLeaves {
            calls: &proven,
            strings: &strings,
        }),
        closed: Some(facts),
        frozen_fields: Some(&frozen.fields),
        construct_plans: Some(&plan_of),
        // An image runs only in a VM whose host makes no IsHTMLDDA object (`install_ahead_body`), so `== null`
        // decides by the word: an object of any record family is not nullish.
        html_dda: false,
        ..VmFacts::STATIC
    };
    let crosses = crosses_bodies(unit, |pc| proven.contains_key(&pc));
    let (code, fault_poll, exits) = lowered_code(
        program,
        unit,
        function,
        (facts, &global_reads),
        &fields,
        target,
    )?;
    // A lane body's call through the VM's call helper steps its callee's records, where the base
    // body binds and enters the callee's body: richards' IdleTask.run (`this.scheduler.release(packet)`)
    // cost 5x the whole run as a lane.
    // A member of a global name (`Math.sqrt`) is left out: the helper runs a native in place.
    if calls_through_helper(&code) && calls_script(unit, &proven) {
        if quench_runtime::trace::Channel::AotLanes.on() {
            trace_unproven_calls(
                program,
                function,
                unit,
                &proven,
                (facts.closed.expect("an image unit's facts"), calls),
            );
        }
        return Err("calls through the VM's helper");
    }
    // A lane body that polls and makes a call the closed world does not prove enters its callee's body
    // through the VM's call helper, where the base body binds its callee directly: deltablue's drivers
    // cost 3.4x the base body as lanes (4.46G -> 15.3G Ir). A proven call reads its callee from the
    // base body's record (`proven_calls`), so a loop whose every call is proven runs as a lane.
    if fault_poll && crosses {
        return Err("polls and calls through the VM's helper");
    }
    Ok(LaneImage {
        code,
        fault_poll,
        exits,
    })
}

/// Pushes the unbound call site of `function`'s record `record` to `callee`, unless `calls` or `sites` holds it.
#[cfg(feature = "jit")]
fn push_unbound_call_site(
    sites: &mut Vec<aot_image::CallSite>,
    calls: &[aot_image::CallSite],
    function: u32,
    record: u32,
    callee: u32,
) {
    let named = |site: &aot_image::CallSite| {
        site.function == function && site.pc == record && site.callee == callee
    };
    if calls.iter().any(named) || sites.iter().any(named) {
        return;
    }
    sites.push(aot_image::CallSite {
        function,
        pc: record,
        callee,
        record: quench_bjit::call_record::CallRecord {
            callee: aot_image::unbound_callee(),
            ..Default::default()
        },
    });
}

/// The call sites of `function`'s `unit` that `facts` prove a callee for and no record of `calls` names: each a record
/// the image's loader keeps (`AotImage::calls`), unbound until the VM's call of the site binds it (`rebind_ahead_call`),
/// from which the lane's direct call reads its callee's words (`ProvenCall`). A call the unit inlines takes none.
#[cfg(feature = "jit")]
fn lane_call_sites(
    unit: &lane_unit::Unit,
    function: u32,
    facts: &AotFacts,
    calls: &[aot_image::CallSite],
) -> Vec<aot_image::CallSite> {
    use quench_runtime::staged::meaning::{Meaning, means};
    let facts = facts.function_facts(function);
    let mut sites: Vec<aot_image::CallSite> = Vec::new();
    for (pc, instruction) in unit.instructions.iter().enumerate() {
        if !(means(*instruction, Meaning::Call) || means(*instruction, Meaning::MethodCall))
            || !super::base_region::callees::chains(*instruction)
        {
            continue;
        }
        let Some(Origin::Caller(record)) = unit.origins.get(pc).copied() else {
            continue;
        };
        // One record per function the call may reach: its one target, or each of a method read's closed set.
        for callee in facts.call_targets(record) {
            push_unbound_call_site(&mut sites, calls, function, record, callee);
        }
    }
    sites
}

#[cfg(not(feature = "jit"))]
pub(crate) fn closed_lane_image(
    _: &ResidualProgram,
    _: u32,
    _: (&AotFacts, &ClosedFrozen),
    _: (&BaseImage, &[aot_image::CallSite]),
    _: &mut SymbolTable,
    _: &aot_image::ImageTarget,
) -> (Result<LaneImage, &'static str>, Vec<aot_image::CallSite>) {
    (
        Err("ahead image lowering requires the jit feature"),
        Vec::new(),
    )
}

/// The slot observations the guessed field reads of `code` depend on (`fields`): each guard its
/// loader resolved to a shape whose slot holds a type within Number, which a widening may recode to
/// raw doubles, where float slots are on; under tagged slots no word is raw.
/// The typed reads' guards (`GuardAccess::read`) depend on their slot's type whatever it is: the
/// read takes the slot's words as its field's class, which a store of anything else widens.
fn guard_dependencies(
    image: &AotImage,
    vm: &mut Vm,
    code: &quench_runtime::vm::jit_backend::relocatable_code::RelocatableCode,
) -> Box<[quench_runtime::code_dependencies::SlotDependency]> {
    let float_slots = quench_runtime::vm::switches::float_slots();
    let mut keys: Vec<u32> = code
        .relocations
        .iter()
        .filter(|relocation| {
            relocation.namespace == super::lane_region::relocs::RelocKind::GuardShape as u32
        })
        .map(|relocation| relocation.key)
        .collect();
    keys.sort_unstable();
    keys.dedup();
    keys.into_iter()
        .filter_map(|key| {
            aot_image::symbols::guarded_shape(image, vm, key)
                .map(|guarded| (aot_image::symbols::guard_read_type(key).is_some(), guarded))
        })
        .filter(|(typed, (_, _, ty))| {
            *ty != quench_runtime::typed_ir::Type::NEVER
                && (*typed
                    || (float_slots && ty.is_subtype(quench_runtime::typed_ir::Type::NUMBER)))
        })
        .map(
            |(_, (shape, slot, ty))| quench_runtime::code_dependencies::SlotDependency {
                shape,
                slot,
                ty,
            },
        )
        .collect()
}

/// The exact shapes of the holders whose values `code` took as constants when it linked
/// (`RelocKind::HolderValue`, `symbols::holder_constant`): its publication subscribes to their
/// prototype-value watch (`StableFacts::holders`), so a write of a method it took retires it.
fn holder_dependencies(
    image: &AotImage,
    vm: &mut Vm,
    code: &quench_runtime::vm::jit_backend::relocatable_code::RelocatableCode,
) -> Box<[u32]> {
    let mut keys: Vec<u32> = code
        .relocations
        .iter()
        .filter(|relocation| {
            relocation.namespace == super::lane_region::relocs::RelocKind::HolderValue as u32
        })
        .map(|relocation| relocation.key)
        .collect();
    keys.sort_unstable();
    keys.dedup();
    let mut shapes: Vec<u32> = keys
        .into_iter()
        .filter_map(|key| aot_image::symbols::holder_constant(image, vm, key))
        .map(|(shape, _, _)| shape)
        .collect();
    shapes.sort_unstable();
    shapes.dedup();
    shapes.into_boxed_slice()
}

/// Whether `unit` may enter another body through the VM's call: a call of any form or a construction
/// that it neither inlines (a call whose frame the unit holds runs in the body; its alternatives' last
/// leaves at the call, as any guard does) nor calls through a proven record (`proven`).
fn crosses_bodies(unit: &lane_unit::Unit, proven: impl Fn(usize) -> bool) -> bool {
    use quench_runtime::staged::meaning::{Meaning, means};
    let inlined = |unit_pc: usize| {
        let site = match unit.origins.get(unit_pc) {
            Some(Origin::Caller(pc)) => (None, *pc),
            Some(Origin::Inlined { frame, pc }) => (Some(*frame), *pc),
            None => return false,
        };
        unit.frames
            .iter()
            .any(|frame| (frame.parent, frame.call) == site)
    };
    unit.instructions
        .iter()
        .enumerate()
        .any(|(unit_pc, instruction)| {
            !inlined(unit_pc)
                && !proven(unit_pc)
                && [Meaning::Call, Meaning::MethodCall, Meaning::Construct]
                    .into_iter()
                    .any(|meaning| means(*instruction, meaning))
        })
}

/// Whether `unit` makes a call `proven` does not name whose callee may be a script function: any
/// but a member read of a global name (`Math.sqrt(x)`), which is a native wherever the program
/// writes no such member (the base body would call it through the same helper).
#[cfg(feature = "jit")]
fn calls_script(
    unit: &lane_unit::Unit,
    proven: &BTreeMap<usize, Vec<lane_region::ProvenCall>>,
) -> bool {
    use quench_runtime::staged::meaning::{Meaning, means};
    let defined = |register, before: usize| {
        (0..before).rev().find(|at| {
            unit.instructions[*at]
                .written_registers()
                .any(|written| written == register)
        })
    };
    let global_member = |pc: usize, callee| {
        defined(callee, pc).is_some_and(|read| {
            let field = unit.instructions[read];
            let base = super::meaning_compiled::is_get_field(field)
                .then(|| field.field_lookup())
                .flatten();
            let Some(quench_runtime::bytecode::FieldLookup::Atom { base, .. }) = base else {
                return false;
            };
            base.register_index()
                .and_then(|object| defined(object, read))
                .is_some_and(|load| unit.instructions[load].op().loads_name())
        })
    };
    unit.instructions
        .iter()
        .enumerate()
        .any(|(pc, instruction)| {
            (means(*instruction, Meaning::Call) || means(*instruction, Meaning::MethodCall))
                && !proven.contains_key(&pc)
                && !global_member(pc, instruction.register_b())
        })
}

/// The `QUENCH_TRACE=aot-lanes` list of `unit`'s calls `proven` does not name, each with the name its callee was read by.
#[cfg(feature = "jit")]
fn trace_unproven_calls(
    program: &ResidualProgram,
    function: u32,
    unit: &lane_unit::Unit,
    proven: &BTreeMap<usize, Vec<lane_region::ProvenCall>>,
    (facts, calls): (&AotFacts, &[aot_image::CallSite]),
) {
    use quench_runtime::staged::meaning::{Meaning, means};
    for (pc, instruction) in unit.instructions.iter().enumerate() {
        if !(means(*instruction, Meaning::Call) || means(*instruction, Meaning::MethodCall))
            || proven.contains_key(&pc)
        {
            continue;
        }
        let callee = instruction.register_b();
        let read = (0..pc).rev().find(|at| {
            unit.instructions[*at]
                .written_registers()
                .any(|written| written == callee)
        });
        let name = read
            .and_then(|at| unit.instructions[at].field_lookup())
            .and_then(|lookup| match lookup {
                quench_runtime::bytecode::FieldLookup::Atom { atom, .. } => program
                    .atoms
                    .get(atom as usize)
                    .map(|name| name.to_string()),
                _ => None,
            });
        let origin = match unit.origins.get(pc) {
            Some(Origin::Caller(record)) => Some(*record as u32),
            _ => None,
        };
        let target = origin.and_then(|record| facts.function_facts(function).call_target(record));
        let recorded = origin.is_some_and(|record| {
            calls
                .iter()
                .any(|site| site.function == function && site.pc == record)
        });
        eprintln!(
            "aot-lanes: function {function} unproven call at unit pc {pc} ({:?}) callee {} fact {target:?} record {recorded}",
            unit.origins.get(pc),
            name.as_deref().unwrap_or("?")
        );
    }
}

/// Whether `code` calls the VM's call helper (`LaneHelper::Call`), the lowering's own record of a
/// call it neither proved nor made in place.
#[cfg(feature = "jit")]
fn calls_through_helper(code: &RelocatableCode) -> bool {
    code.relocations.iter().any(|relocation| {
        relocation.namespace == lane_region::relocs::RelocKind::Helper as u32
            && relocation.key == LaneHelper::Call as u32
    })
}

/// By constant pool slot, the heap value key of each string constant `unit` loads (`HeapValueRecipe::String`).
#[cfg(feature = "jit")]
fn string_constants(
    program: &ResidualProgram,
    unit: &lane_unit::Unit,
    symbols: &mut SymbolTable,
) -> BTreeMap<usize, u32> {
    unit.instructions
        .iter()
        .filter(|instruction| {
            quench_runtime::staged::meaning::means(
                *instruction,
                quench_runtime::staged::meaning::Meaning::LoadConst,
            )
        })
        .filter_map(|instruction| {
            let slot = instruction.constant_index();
            let quench_runtime::bytecode::Constant::String(text) = program.constants.get(slot)?
            else {
                return None;
            };
            let atom = symbols.text_atom(text);
            let Symbol::HeapValue(key) =
                symbols.heap_value(aot_image::HeapValueRecipe::String(atom))
            else {
                return None;
            };
            Some((slot, key))
        })
        .collect()
}

/// By unit PC, the caller calls the closed world proves that the base body planned a record for
/// (`calls`, its `AotImage::calls`): the lane body calls each through the same record, which the
/// loader binds (`BoundCalls::bind`) and the lane reads by `Symbol::CallRecord`. An arrow is left
/// to the VM's call, as the JIT's lane leaves it (`direct_callee_in_lane`): it binds no receiver.
#[cfg(feature = "jit")]
fn proven_calls(
    program: &ResidualProgram,
    unit: &lane_unit::Unit,
    function: u32,
    calls: &[aot_image::CallSite],
    symbols: &mut SymbolTable,
) -> BTreeMap<usize, Vec<lane_region::ProvenCall>> {
    (0..unit.origins.len())
        .filter_map(|pc| {
            let arms: Vec<_> = proven_sites(program, unit, function, calls, pc)
                .into_iter()
                .map(|(site, callee, this)| {
                    let record = symbols.intern(Symbol::CallRecord {
                        function: site.function,
                        pc: site.pc,
                        callee: site.callee,
                    });
                    lane_region::ProvenCall {
                        function: site.callee,
                        registers: callee.registers,
                        sloppy: this.sloppy,
                        record,
                    }
                })
                .collect();
            (!arms.is_empty()).then_some((pc, arms))
        })
        .collect()
}

/// The call at unit pc `pc` of `function`'s unit, where the image proves it (`calls`) and its row
/// reads the callee's words from the site's record: its site, callee and callee's `this` form. A
/// lexical-`this` callee is not proven, as its `this` is no receiver the row binds.
/// Every function of a closed set has its own site; the call is proven only where each of them is.
fn proven_sites<'a>(
    program: &'a ResidualProgram,
    unit: &lane_unit::Unit,
    function: u32,
    calls: &'a [aot_image::CallSite],
    pc: usize,
) -> Vec<(
    &'a aot_image::CallSite,
    &'a quench_runtime::bytecode::Function,
    super::base_region::callees::ThisForm,
)> {
    let Some(Origin::Caller(record)) = unit.origins.get(pc).copied() else {
        return Vec::new();
    };
    let arms: Option<Vec<_>> = calls
        .iter()
        .filter(|site| site.function == function && site.pc == record)
        .map(|site| {
            let callee = program.function_get(site.callee as usize)?;
            let this = super::base_region::callees::ThisForm::of(callee);
            (!this.lexical).then_some((site, callee, this))
        })
        .collect();
    arms.unwrap_or_default()
}

pub use quench_runtime::vm::engine_types::AheadImages;

/// The price of `function`'s image body: the ladder's first rung, a quick body of its bytecodes' IR. Once its runs repay
/// the optimizing compile, the JIT respecializes it on what the run observed, its call targets above all, as it does a
/// quick JIT body (`LaneView::optimize_due`, `respecializes`).
pub(crate) fn ahead_quick_ir(
    tiers: &quench_runtime::vm::tier_policy::Tiers,
    program: &ResidualProgram,
    function: u32,
) -> usize {
    let bytecodes = program
        .function_get(function as usize)
        .map_or(0, |body| body.code.len()) as u64;
    usize::try_from(bytecodes.saturating_mul(tiers.loops.ir_per_bytecode)).unwrap_or(usize::MAX)
}

use quench_runtime::vm::engine_types::recorded;

#[quench_macros::ext(AheadImagesOps1)]
impl AheadImages {
    /// How many functions the image has.
    pub fn len(&self) -> usize {
        self.image.functions.len()
    }

    /// The file of this image (`from_bytes` reads it back).
    pub fn to_bytes(&self) -> Vec<u8> {
        aot_image::file::to_bytes(&self.image)
    }

    /// The image the system linker placed in this executable (`aot_image::object`), as its entry
    /// table lists it: its file read back, its code and records used where they are placed.
    pub(crate) fn of_linked(table: &live::LinkedTable) -> Result<Self, String> {
        let image = aot_image::file::from_bytes(table.file)?;
        let linked = live::linked(&image, table)?;
        Ok(Self {
            linked: Some(linked),
            placed: Some(table.entries.as_ptr().addr()),
            ..Self::of(image)
        })
    }

    /// The image `to_bytes` wrote; an error names what the file lacks.
    pub fn from_bytes(file: &[u8]) -> Result<Self, String> {
        Ok(Self::of(aot_image::file::from_bytes(file)?))
    }

    /// Starts collecting the images of every program this thread stores (`finish_recording`).
    #[cfg(feature = "jit")]
    pub fn start_recording() {
        *recorded() = Some(quench_runtime::vm::engine_types::Recording {
            lower: |program| AheadImages::compile(program),
            lower_wasm: |vm, id, program, bindings| {
                AheadImages::compile_wasm(vm, id, program, bindings)
            },
            images: Vec::new(),
        });
    }

    /// An execution-only build records no images (it carries no lowering).
    #[cfg(not(feature = "jit"))]
    pub fn start_recording() {}

    /// What was recorded since `start_recording`, which stops.
    pub fn finish_recording() -> Vec<AheadImages> {
        recorded()
            .take()
            .map(|recording| recording.images)
            .unwrap_or_default()
            .into_iter()
            .map(Self::of)
            .collect()
    }

    /// A file of several programs' images: each as `to_bytes` wrote it, after its length.
    pub fn bundle(all: &[AheadImages]) -> Vec<u8> {
        let mut out = (all.len() as u32).to_le_bytes().to_vec();
        for images in all {
            let bytes = images.to_bytes();
            out.extend((bytes.len() as u32).to_le_bytes());
            out.extend(bytes);
        }
        out
    }

    /// The images `bundle` wrote.
    pub fn unbundle(file: &[u8]) -> Result<Vec<AheadImages>, String> {
        let mut words = Words(file);
        (0..words.half()?)
            .map(|_| {
                let length = words.half()? as usize;
                Self::from_bytes(words.bytes(length)?)
            })
            .collect()
    }
}

/// Whether `direct`, a closure of function `callee`, is what a proven site's row was planned for: it
/// binds `this` as the row does (`ThisForm`), and its cell holds the facts of a plain activation of
/// its window (as `DirectFacts::describes` admits a JIT plan's).
fn admits_proven(program: &ResidualProgram, callee: u32, direct: &DirectCallee) -> bool {
    let Some(body) = program.function_get(callee as usize) else {
        return false;
    };
    let this = super::base_region::callees::ThisForm::of(body);
    direct.sloppy.is_some() == this.sloppy
        && direct.lexical == this.lexical
        && plain_cell(direct, body.registers)
}

/// Whether `callee`'s entry cell holds the facts of a plain activation of `registers` registers, the
/// facts an image's direct row is planned with (`callees::proven_facts`).
fn plain_cell(callee: &DirectCallee, registers: u16) -> bool {
    // SAFETY: a direct callee's cell is its function's live entry cell (`DirectCallee::cell`).
    let facts = quench_runtime::staged::call::CellFacts::of_word(unsafe {
        (*(callee.cell as *const entry_cell::EntryCell)).facts.get()
    });
    facts.registers == registers
        && facts.room == registers
        && u64::from(facts.entry) == quench_runtime::staged::call::ENTRY_ACTIVATES
}

/// The `QUENCH_TRACE=aot-lanes` diagnostic for a lane body the image has but this VM cannot publish.
fn refuse_lane(function: u32, why: &str) {
    if quench_runtime::trace::Channel::AotLanes.on() {
        eprintln!("aot-lanes: install function {function}: image lane refused, {why}");
    }
}

#[path = "ahead_images/lanes.rs"]
mod lanes;
pub use lanes::CompiledAheadLanesVm;

#[quench_macros::ext(CompiledAheadImagesVm)]
impl Vm {}
