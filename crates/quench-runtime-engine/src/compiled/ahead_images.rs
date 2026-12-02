//! The ahead-of-time image of a program as a loadable file. `AheadImages` holds the program's
//! lowered `AotImage` (`aot_image::lower`), links it into the VM that loads it
//! (`aot_image::live::install`), and reads and writes the file (`aot_image::file`). A recording
//! bundles the images of one run into one file.
use super::lane_unit::Origin;
use super::*;
use crate::aot_image::{
    self, AotImage,
    file::Words,
    live::{self, LiveImage},
};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::compile::aot_facts::AotFacts;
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


#[path = "ahead_images/call_sites.rs"]
mod call_sites;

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
            relocation.namespace == super::region_facts::RelocKind::GuardShape as u32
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
            relocation.namespace == super::region_facts::RelocKind::HolderValue as u32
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
// HAND-WRITTEN [Meaning Call; Meaning Construct; Meaning MethodCall; dispatches per opcode or row]
// Why: tests Call, Construct and MethodCall rows by hand to see whether a call crosses into another body.
// Delete by: an edge fact minted at publish for cross-body calls replaces this per-row check.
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
