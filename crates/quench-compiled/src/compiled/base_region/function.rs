//! A whole function as one stitched body, or a loop's span of it as one stitched region: every
//! instruction is a row the base-region decode covers (the numeric rows, the heap rows read through
//! the heap's own tables: an array word's record, a field's cache entry, the activation's captures,
//! a fast arm over the activation's locals or a value's tag with the interpreter's step behind it, a
//! helper step, a call of any form the call planner chains, a call stitched in as its callee's rows,
//! a `Return` of a register, or a `throw`: the catch's jump where a handler of the function covers it,
//! else the raising step), followed by the completion with its result where the instruction carries
//! the return flag, or a leave row at its PC, where the interpreter resumes exactly (`steps` lists
//! which instructions are those).
//! The rows are laid out as one flat program (`stitch`), whose rows the webs, homes and exits are
//! keyed by (`analyze`, `plan`, `link`), for a region as for a body: the body is entered and left
//! as a lane body is (`Ending::Body`) and polls the interrupt flag at every branch back
//! (`Ending::poll`); the region reads the entry record its loop's entry made, leaves its loop by
//! a leave row at the PC it resumes the interpreter at, and its calls that complete no activation
//! are inlined or chained as a body's are (`Ending::Region`).
use super::super::LaneHelpers;
use super::call_plan::inline::Context;
use super::call_plan::{CallForm, CallShape, DirectFacts};
use super::callees::{Callees, chains};
use super::*;
use crate::compiled::Refusal;
use quench_bjit::call_record::CallRecord;
use quench_bjit::{HOLES, padded_holes};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::Function;
use quench_runtime::tier_surface::GlobalFact;
use quench_runtime::vm::pinned::Pinned;
use quench_edge::{ShapeId, LayoutId};

pub mod calls;
pub mod planning;
pub mod rows;
pub mod switch;

use calls::*;
use planning::*;
use rows::*;

/// A function's code: bytes entered at the lane body ABI, and what its rows are.
pub struct Body {
    pub code: Vec<u8>,
    /// The row table of the code for `jit-dump` (`link::row_map`): empty unless dumping.
    pub rows: String,
    /// Instructions that run as rows (a `Return` included), and those that leave the body.
    pub covered: usize,
    pub exits: usize,
    /// Whether it jumps backward: a loop pays an entry's cost over its iterations.
    pub loops: bool,
    /// The records its direct call rows read, which its code must not outlive.
    pub records: Vec<Pinned<CallRecord>>,
    /// The calls it runs as their callees' rows, by frame.
    pub frames: Vec<InlinedCall>,
    /// The Stable facts it folded, which its publication subscribes.
    pub stable: Box<[GlobalFact]>,
    /// The exact shapes of the holders whose values its folded reads hold (a Stable fact): a change
    /// of a value a prototype of one holds retires the body (`StableFacts::holders`).
    pub holders: Box<[u32]>,
    /// The prototype chains its folded reads, membership tests and adding stores read through (a
    /// Stable fact): a layout change of a prototype on one retires the body (`StableFacts::chains`).
    pub chains: Box<[quench_runtime::code_dependencies::PrototypeChain]>,
    /// What its `instanceof` fast arms hold of their constructors' `prototype`s (a Stable fact): a write of a `prototype`,
    /// a departure of a constructor's shape or a change of the `@@hasInstance` holder's values retires the body
    /// (`StableFacts::instanceofs`).
    pub instanceofs: Box<[InstanceofFact]>,
    /// The constructors those arms guard their operands against by identity, which a collection must not free
    /// while the body lives (`LaneMethod::constructors`).
    pub constructors: Box<[Value]>,
    /// Whether it reads no heap row, makes no step and proves no realm: a loop region that does not
    /// needs from its payload only the entry record's address (`Crossing::Bare`).
    pub bare: bool,
    /// The global layouts and slot types its rows hold (a Stable fact): a change retires the body
    /// (`StableFacts::layouts`, `StableFacts::slots`).
    pub layouts: Box<[quench_runtime::tier_surface::GlobalLayoutFact]>,
    pub slot_types: Box<[quench_runtime::code_dependencies::SlotDependency]>,
    /// The exact shapes of the objects its typed object reads hold (`globals::held_object_shapes`): a departure of one
    /// retires the body (`StableFacts::shapes`).
    pub shapes: Box<[ShapeId]>,
    /// Where a run that left a loop region at a PC re-enters it (`resume`); none for a body.
    pub resumes: ResumeTable,
    /// The registers its rows name past the function's own: its inlined callees' windows and the scratch of its
    /// `instanceof`/`in` jumps, whose frame slots its recovery room covers (`LaneRecoverySpace::reaching`).
    pub scratch: usize,
    /// Whether its inline-cache rows hold shape ids, which a shape compaction renumbers
    /// (`LaneMethod::names_shapes`).
    pub names_shapes: bool,
    /// The run-time addresses the code names by symbol (`SymbolSite`), which a linked image's loader fills; none
    /// for a body built for this process.
    pub symbols: Box<[SymbolSite]>,
    /// The code offset of each PC's first row, ascending by PC, for the PCs a control may enter (`link::Linked`).
    pub entries: Box<[(u32, usize)]>,
    /// The PCs with no stencil row of their own, which take the generic row (`steps::generic_row`), ascending.
    pub generic: Box<[u32]>,
    /// The parameter registers whose Number guards its proven-arguments entry skips (`RowEntries::numbers`).
    pub number_guards: u64,
    /// Whether the activation reads its `this` (`RowEntries::uses_this`), so a direct call writes the receiver for it.
    pub uses_this: bool,
    /// The feedback owners of the PCs whose operand feedback the body's plan read (`StableFacts::sites`), a gained
    /// bit retiring it.
    pub sites: Box<[u32]>,
    /// Whether its fast array appends hold the array-integrity fact (`StableFacts::integrity`).
    pub integrity: bool,
    /// What its completing rows prove of the value it returns (`proofs::returns`), which its publication carries
    /// (`LaneMethod::returns`).
    pub returns: quench_facts::call_facts::ReturnFact,
    /// The frame facts each reached row of the body's own function that leaves holds before it, by PC, ascending
    /// (`assembly::leave_facts`); the leave at that PC carries them (`ExitTable::of_code`).
    pub leaves: Box<[(u32, quench_runtime::vm::engine_types::FrameFacts)]>,
    /// The facts the body's entry assumes of its receivers (`link::entry::entry_facts`).
    pub entry: quench_runtime::vm::engine_types::FrameFacts,
    /// The code offset of a loop region's proven entry, past its shape checks (`link::region_proven_offset`).
    pub proven_entry: Option<usize>,
    /// The exit census of the body's classified residual (`link::certify_exits`): the exits the installed code keeps.
    pub certificate: quench_rows::residual::Certificate,
    /// The Dep of each call site observation its plans keyed by, which its publication subscribes: a widened
    /// observation retires the body (`StableFacts::arguments`).
    pub arguments: Box<[quench_rows::Dep]>,
}

impl Body {
    /// The Stable facts a base body folded, taken out of the body, which its publication subscribes.
    pub(crate) fn take_stable(&mut self) -> quench_runtime::vm::engine_types::StableFacts {
        use quench_runtime::vm::engine_types::StableFacts;
        StableFacts {
            globals: std::mem::take(&mut self.stable),
            holders: std::mem::take(&mut self.holders),
            chains: std::mem::take(&mut self.chains),
            instanceofs: std::mem::take(&mut self.instanceofs),
            layouts: std::mem::take(&mut self.layouts),
            slots: std::mem::take(&mut self.slot_types),
            shapes: std::mem::take(&mut self.shapes).iter().map(|shape| shape.raw()).collect(),
            sites: std::mem::take(&mut self.sites),
            integrity: std::mem::take(&mut self.integrity),
            arguments: std::mem::take(&mut self.arguments),
            ..Default::default()
        }
    }
}

/// What a stitch decides its call sites by: the callees they recorded and the stitch's budget, the
/// program facts its rows read, and what it stitches (`Ending`), with, for a region, whether its
/// arrays' views are the entry record's (`Facts::Entry::views`).
struct Sites<'a> {
    function: &'a Function,
    /// The index of `function` in its program.
    id: u32,
    callees: &'a Callees,
    /// By PC, every callee the call site recorded, the first the one it may inline (`Callees::targets`).
    targets: &'a [Vec<DirectFacts>],
    context: Context,
    registers: u16,
    /// The first register the rows may write past the function's own (`inline_base`).
    scratch: Register,
    known: Known<'a>,
    ending: Ending,
    views: Views,
}

/// A row that runs no code: a row control never reaches, or one a tile covers.
pub fn skipped() -> Planned {
    static EMPTY: Stencil = Stencil {
        code: Vec::new(),
        relocs: Vec::new(),
        imm32: Vec::new(),
        tail: None,
        hot_len: 0,
    };
    Planned::single(&EMPTY, [0; HOLES], None, None)
}

/// What a body is built for: its function and registers, the rows whose int32 speculation failed
/// (`widened`, by caller PC), the types its entry held by register (`seen`, its declared Numbers joining as Number types), and what
/// the program holds Stable (`Known`), and the realm its inlined callees belong to (`RealmProof`).
pub struct BodySpec<'a> {
    pub function: u32,
    pub registers: u16,
    pub known: Known<'a>,
    /// The realm the body proves active at its entry; none where it folds nothing realm-bound (an image's body).
    pub realm: Option<RealmProof>,
    /// The argument facts the body's callers prove, which its entry need not test (`ArgFacts`); `UNKNOWN` for the generic body.
    pub key: super::arg_facts::ArgFacts,
    pub widened: &'a [usize],
    /// The type each entry register held when the compile observed it, by register (a register past the slice
    /// is no observation: `Type::ANY`).
    pub seen: &'a [Type],
    /// The specialization of each of the spanned instructions' sites to the kinds it saw of its operands
    /// (`OperandKinds::of_specialization`), from the header: which variant of row an arithmetic or comparison site takes
    /// (`variant_of`) and whether it is widened. Empty where nothing was recorded.
    pub kinds: &'a [quench_rows::specialization::Specialization],
    /// The typed array kind each spanned instruction's interpreter record observed, from the header
    /// (`Observation::typed_rows`); empty where nothing was recorded.
    pub typed: &'a [Option<quench_runtime::tier_surface::TypedArrayKind>],
    /// The argument observations of the function's call sites, by PC, read through the registry (`Vm::observed_calls`).
    pub observed_args: &'a [(u32, &'a quench_rows::specialization::Specialization)],
    /// The frame register each parameter enters in, by parameter index (`parameter_register`); the argument `k` of a
    /// call is the parameter `k`'s, so `ArgFacts`' positions name these registers.
    pub param_registers: &'a [quench_runtime::bytecode::Register],
}

/// A class-typed parameter's prototype as the entry observed it: the parameter's register, the receiver's exact shape
/// and prototype link (the receiver check of `PrototypeProof::Linked`, `entry::shape_link_matches`), the prototype's
/// exact shape (`holder`, which the body subscribes to, so a change of its values retires the body), and the prototype's
/// own data values of the named reads the body makes of the parameter (`members`, by atom, as bits). `layout`: the instance's
/// layout id where its values are a flat arena run and every site the body makes of the parameter holds its shape, so the
/// flat rows read the slot the shape gives (`class_protos::flat_layout`); a caller that proves this layout guarantees it
/// (`ExactShape::layout`), and the body seeds the proof with it (`Proved::layouts`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassProto {
    pub register: quench_runtime::bytecode::Register,
    pub param: usize,
    pub shape: ShapeId,
    pub link: u32,
    pub holder: u32,
    pub members: Vec<(quench_runtime::bytecode::Atom, u64)>,
    pub layout: Option<LayoutId>,
}

/// A loop-invariant receiver and the exact shape its field accesses saw at the region's entry: the entry checks the shape
/// once (`Heap::Shape`), and every access of the register the proofs carry takes its known-shape row (`proofs::prove`).
/// `layout`: the layout id every access's loads observed on the receiver (`NativeFieldLoad::formed`), where they all agree; the
/// entry checks it (`Heap::ShapeFlat`, which compares the layout id itself), and the accesses whose site expects it take the flat
/// rows (`Proved::layouts`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShapeProto {
    pub register: quench_runtime::bytecode::Register,
    /// The parameter the receiver is, where it is one (`None` for a loop's receiver).
    pub param: Option<usize>,
    pub shape: ShapeId,
    pub layout: Option<LayoutId>,
}

/// The body of the function `spec` names that `region` spans, over the callees its call sites
/// recorded, counted under the trace. An error where its first row leaves at once: such a body is
/// pure entry cost.
///
/// # Safety
/// Each of `callees` names its function's live entry cell (`Callees::targets`).
pub unsafe fn build_body(
    region: &LoopRegion,
    spec: &BodySpec,
    callees: &Callees,
    helpers: LaneHelpers,
) -> Result<Body, Refusal> {
    // SAFETY: the caller's contract.
    unsafe { build(region, spec, (Ending::Body, Views::Frame), callees, helpers) }
}

/// The code of the loop region `region` spans of the function `spec` names, over its entry's
/// element `views` (the entry record's, unless a call row it keeps changes what the entry recorded) and the callees its call sites recorded: the loop's
/// calls inlined or chained as a body's are, the rest of its rows its own.
///
/// # Safety
/// Each of `callees` names its function's live entry cell (`Callees::targets`).
pub unsafe fn build_region(
    region: &LoopRegion,
    spec: &BodySpec,
    views: ElementViews,
    callees: &Callees,
    helpers: LaneHelpers,
) -> Result<Body, Refusal> {
    // SAFETY: the caller's contract.
    unsafe {
        build(
            region,
            spec,
            (Ending::Region, Views::of(views, region)),
            callees,
            helpers,
        )
    }
}

/// The stitch of `region` (`ending`: what it is, and for a region how its arrays are viewed).
///
/// # Safety
/// As `build_body`.
unsafe fn build(
    region: &LoopRegion,
    spec: &BodySpec,
    (ending, views): (Ending, Views),
    callees: &Callees,
    helpers: LaneHelpers,
) -> Result<Body, Refusal> {
    let started = quench_runtime::clock::host_instant();
    // SAFETY: the caller's contract.
    let targets = unsafe { callees.targets() };
    let function = spec.known.program.function(spec.function as usize);
    // The prototypes and declared languages the entry may seed and the rows may fold on: only those the caller's key guarantees.
    let classes = super::declared::class_prototypes(function, &spec.key, spec.known.classes);
    let shapes = super::declared::shape_protos(&spec.key, spec.known.shapes);
    let guards = super::declared::entry_guards(function, &spec.key);
    let known = Known {
        classes: &classes,
        shapes: &shapes,
        guards: &guards,
        ..spec.known
    };
    let window_base = inline_base(function, spec.registers);
    let sites = Sites {
        function,
        id: spec.function,
        callees,
        targets: &targets,
        context: Context::root(spec.function, window_base, spec.known.stitch),
        registers: spec.registers,
        scratch: Register::from_raw(window_base),
        known,
        ending,
        views,
    };
    let built =
        assemble(region, spec, sites, helpers).map(|body| with_native_holders(body, callees));
    tally_built(&built, region, ending, started);
    built
}

/// The first register past `function`'s own (`registers`) that the code's rows may write: an inlined
/// callee's window and a body's scratch (`expanded`). A region and a body alike run over an activation
/// that may keep its environment window (its header words, the environment among them, and its
/// locals) right past its registers, in a lane activation's value stack or a VM frame's register file
/// (`context_locals_in_window_in_lane`); the rows' registers start past it, so they never overlap it
/// whatever the activation, and the run is admitted only where the storage reaches them
/// (`dispatch_fast::frame_holds_window_in_lane`, `body_admits_in_lane`). A body's scratch written at
/// `registers` overwrote the environment word (JetStream earley-boyer's "invalid local environment").
fn inline_base(function: &quench_runtime::bytecode::Function, registers: u16) -> u16 {
    registers
        .saturating_add(crate::compiled::lane_interface::WINDOW_LOCALS)
        .saturating_add(function.locals)
}

/// `body` with the holders its builtin calls' guards depend on (`Callees::native_holders`) among its own.
fn with_native_holders(mut body: Body, callees: &Callees) -> Body {
    body.holders = body
        .holders
        .iter()
        .copied()
        .chain(callees.native_holders())
        .collect();
    body
}

/// The bit of a widened key that says the instruction is an inlined callee's (`inlined_exit_key`).
const INLINED_KEY: usize = 1 << (usize::BITS - 1);

/// The key a leave inside an inlined callee is counted and widened by: the callee's instruction `pc`
/// of the frame whose call is at the caller's PC `call`.
pub fn inlined_exit_key(call: u32, pc: u32) -> usize {
    INLINED_KEY | (call as usize) << u32::BITS | pc as usize
}

/// The facts a body keeps once its rows are proved (`entry_facts`): what it checks at entry and what its rows rely on.
struct EntryFacts {
    realm: Option<RealmProof>,
    relies: BitSet,
    numbers: Vec<Register>,
    entry_reads: super::numbers::EntryReads,
    number_held: BitSet,
}

/// The facts a body keeps once its rows are proved (`EntryFacts`): its realm, the Numbers
/// its rows rely on (a declared Number's rows rely on its entry guard, and an inlined frame's copies run at a leave), and
/// the operand proofs over the span, whose int bounds the rows take.
fn entry_facts(
    ctx: &Proofs<'_>,
    (homes, webs): (&Homes, &Webs),
    decoded: &mut [Decoded],
    kinds: &[Option<OperandKinds>],
) -> EntryFacts {
    let (spec, stitched) = (ctx.spec, ctx.stitched);
    // A body proves the realm it was compiled in at its entry, whatever it folds: a program shared by
    // realms enters it only in that one, so a realm switch need not retire it (`LaneMethod::realm_bound`).
    let realm = (ctx.ending == Ending::Body || !stitched.frames.is_empty())
        .then_some(spec.realm.as_ref().map(RealmProof::share))
        .flatten()
        .or_else(|| held_realm(decoded));
    let relies = BitSet::from_fn(decoded.len(), |row| decoded[row].relies);
    let numbers = super::declared::entry_numbers(ctx.function);
    let (entry_reads, number_held) = number_proofs(ctx, decoded, (homes, webs), kinds, &numbers);
    assign_int_bounds(ctx, decoded, (homes, webs));
    EntryFacts {
        realm,
        relies,
        numbers,
        entry_reads,
        number_held,
    }
}

/// The entry reads and the Number operands the entry proves, over the registers the entry keeps: the declared
/// Numbers and the copied parameters and arguments of an inlined frame.
fn number_proofs(
    ctx: &Proofs<'_>,
    decoded: &[Decoded],
    (homes, webs): (&Homes, &Webs),
    kinds: &[Option<OperandKinds>],
    numbers: &[Register],
) -> (super::numbers::EntryReads, BitSet) {
    let kept: Vec<Register> = numbers
        .iter()
        .copied()
        .chain(
            ctx.stitched
                .copies
                .iter()
                .flatten()
                .flat_map(|&(param, arg)| [param, arg]),
        )
        .collect();
    let entry_reads = numbers::entry_reads(ctx.span, decoded, homes, kinds, &kept);
    let number_held = numbers::proven_operands(
        ctx.span,
        decoded,
        ctx.reached,
        homes,
        webs,
        &entry_reads,
        kinds,
        ctx.ending,
        &ctx.stitched.entries,
    );
    (entry_reads, number_held)
}

/// The holders the body subscribes to: its rows', its chains', and each class-typed parameter's prototype holder (a value
/// change there retires it).
fn body_holders(layout: &Layout, decoded: &[Decoded]) -> Box<[u32]> {
    let mut holders: Vec<u32> = held_holders(decoded)
        .iter()
        .copied()
        .chain(layout.prototypes.iter().map(|proto| proto.holder))
        .chain(layout.holders.borrow().iter().copied())
        .collect();
    holders.sort_unstable();
    holders.dedup();
    holders.into()
}

#[path = "function/analysis.rs"]
mod analysis;
use analysis::*;
#[path = "function/assembly.rs"]
mod assembly;
use assembly::*;

#[path = "function/statics.rs"]
mod statics;
use statics::*;
#[path = "function/report.rs"]
mod report;
use report::*;
fn process_statics() -> [(u64, crate::aot_image::Symbol); 2] {
    use crate::aot_image::Symbol;

    [
        (
            quench_runtime::value::narrow_upper_words() as u64,
            Symbol::NarrowUpperWords,
        ),
        (
            quench_runtime::execution_interrupt::attention_address(),
            Symbol::Attention,
        ),
    ]
}
/// An element row no loop entry proves (`Heap::Index`, `Heap::Store` with no entry hole) whose interpreter
/// record observed a native typed kind becomes that kind's typed row, which proves the array's view for
/// the kind on each access (`TYPED_INDEX_ROW`, `TYPED_STORE_ROW` without entry) instead of dispatching on it.
fn typed_rows(
    region: &LoopRegion,
    origins: &[super::super::lane_unit::Origin],
    typed: &[Option<quench_runtime::tier_surface::TypedArrayKind>],
    rows: &mut [Decoded],
) {
    for (row, origin) in rows.iter_mut().zip(origins) {
        let super::super::lane_unit::Origin::Caller(pc) = origin else {
            continue;
        };
        let Some(Some(kind)) = typed.get((*pc - region.header) as usize) else {
            continue;
        };
        if row.hole != 0 || quench_runtime::staged::typed_elements::NativeKind::new(*kind).is_none()
        {
            continue;
        }
        row.heap = match row.heap {
            // An integer kind's read delivers a double (`TYPED_INDEX_ROW`'s Float destination), which an index or
            // bitwise use would convert back: only a float kind's read takes the typed row.
            Some(Heap::Index)
                if matches!(
                    kind,
                    quench_runtime::tier_surface::TypedArrayKind::Float64
                        | quench_runtime::tier_surface::TypedArrayKind::Float32
                ) =>
            {
                Some(Heap::TypedIndex(*kind as u8))
            }
            Some(Heap::Store) => Some(Heap::TypedStore(*kind as u8)),
            other => other,
        };
    }
}

/// Admits a packed helper row only where its site's feedback admits its direct arm (`family_helpers::admits`):
/// a binary site met Number operands only, an element site met a dense or typed element. Another site would
/// run the general step on every execution. An inlined row has no site of its own, and is not admitted.
fn feedback_admits(
    decoded: &mut [Decoded],
    kinds: &[Option<OperandKinds>],
    fields: Option<&dyn Fn(u16) -> bool>,
) {
    for (row, site) in decoded.iter_mut().zip(kinds) {
        if let Some(words) = row.packed
            && !crate::compiled::lane_interface::family_admits(words, *site, fields)
        {
            row.packed = None;
        }
    }
}
