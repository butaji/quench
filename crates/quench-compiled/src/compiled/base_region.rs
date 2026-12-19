//! A Number loop region built from BaseJIT stencils (`quench-bjit`) instead of Cranelift IR,
//! behind `--b-jit`, as the same stitched program of rows a function's body is
//! (`function`, `stitch`): the loop's span of its function, its small monomorphic calls inlined.
//! The registers the region touches most live in pinned machine registers through the whole chain
//! of stencils and the rest stay tagged `Value` words in the activation's register file; every exit
//! writes the pinned registers back first, so it leaves the lane's state canonical. An instruction
//! that is no row of the stencil library is lowered by `steps` (a helper step or a leave), so no
//! region is declined for its instructions.
//!
//! The result word is the exit: the PC a leave out of the region resumes at, a guard inside it
//! exits at its instruction (nothing of that instruction has run; inside an inlined callee, at the
//! callee's, `LaneExit::Inlined`), a backward jump exits at the jump when an interrupt is
//! requested so the interpreter's safepoint runs, and an entry guard that finds a register that is
//! no Number returns `LaneExit::Entry`.

use super::LaneHelpers;
use super::base_rows::{self, Heap, HeapRow};
use super::lane_unit::{InlinedCall, Origin};
use super::osr_loop::LoopRegion;
use super::{ElementViews, NativeFieldLoad};
use crate::compiled::lane_interface::OperandKinds;
use crate::compiled_ext_traits::*;
use oxc_ast::ast::{BinaryOperator, UnaryOperator};
use quench_bjit::numeric::{self, Kind, Place};
use quench_bjit::{PINNED, PINNED_F, Row as Placed, Stencil};
use quench_runtime::bitset::BitSet;
use quench_runtime::bytecode::{
    Atom, FieldBase, FieldLookup, Register, ResidualProgram, WideInstruction,
};
use quench_runtime::code_dependencies::InstanceofFact;
use quench_runtime::typed_ir::{Rep, Type};
use quench_runtime::value::Value;
use quench_runtime::vm::in_presence::InPresence;
use std::collections::BTreeMap;
use std::sync::Mutex;

pub mod adds;
pub mod arg_facts;
pub mod keyed_calls;
pub mod call_args;
pub mod call_plan;
pub mod callees;
pub mod declared;
pub mod decode;
pub mod entry_facts;
pub mod exact;
pub mod fold;
pub mod function;
pub mod sites;
pub use function::inlined_exit_key;
pub mod globals;
pub mod link;
pub mod locals;
mod entry_liveness;
pub mod numbers;
pub mod plan;
pub mod proofs;
pub mod repr;
pub mod residuals;
pub mod resume;
pub mod span;
pub mod steps;
pub mod stitch;
pub mod throws;
pub mod tile;
pub mod webs;
use sites::*;
use decode::*;
use entry_facts::*;
use globals::*;
pub use link::SymbolSite;
pub use link::row_entries;
use link::*;
pub use plan::*;
use repr::*;
pub use resume::ResumeTable;
use resume::*;
use span::*;
pub use steps::covers;
use steps::*;
use stitch::*;
use webs::*;

/// The loads each field cache site proves for a read (`Known::reads`), where the code may hold them: `None` where no
/// fact may be held.
pub type Reads<'a> = Option<&'a dyn Fn(u16) -> Vec<std::rc::Rc<NativeFieldLoad>>>;

/// Constant-pool values visible to row lowering without allocating a pool-sized mirror.
#[derive(Clone, Copy)]
pub enum KnownConstants<'a> {
    Values(&'a [Value]),
    Immediates(&'a [quench_runtime::bytecode::Constant]),
}

impl KnownConstants<'_> {
    /// Returns the immediate or materialized constant at `index`, ignoring `Value::DELETED`.
    pub fn get(self, index: usize) -> Option<Value> {
        match self {
            Self::Values(values) => values.get(index).copied().filter(|&v| v != Value::DELETED),
            Self::Immediates(constants) => constants.get(index).and_then(super::facts::immediate),
        }
    }
}

/// What a row reads of the running program rather than of the registers: the names its
/// instructions' atoms are, and whether a store may run in place.
#[derive(Clone, Copy)]
pub struct Known<'a> {
    pub program: &'a ResidualProgram,
    /// The compiling VM's stitch-inlining thresholds (`tier_policy::Stitch`), a Static fact of the code.
    pub stitch: &'static super::tier_policy::Stitch,
    /// Whether the VM and the program run specialized, so a store may run in place: a method
    /// cache stands on its owner's own facts (`MethodFact`), which a store retires itself.
    pub stores: bool,
    /// The loads a cache site proves for a read (`Vm::native_field_read_descriptors`), where the VM and
    /// the program run specialized and the code may hold Stable facts: a read of a field its receiver's
    /// prototype chain holds folds to the value the holder holds now (`folded_read`), which a change of the
    /// holder's values or of a layout on the way retires the code over (`Body::holders`, `Body::chains`). `None`
    /// where no fact may be held.
    pub reads: Reads<'a>,
    /// The add a cache site recorded for an atom, as a define's (`false`) or an adding store's (`true`,
    /// whose proved prototype chain is then a Stable fact) transition (`Vm::native_field_add`): a
    /// `DefineField` or an adding `SetField` runs it as `staged::add`'s row. `None` where no fact may be held.
    pub adds:
        Option<&'a dyn Fn(u16, Atom, bool) -> Option<quench_runtime::staged::add_plan::AddSite>>,
    /// The program's constants as the compiling VM materialized them or as immediates alone.
    pub constants: KnownConstants<'a>,
    /// The compiling VM's table of `typeof` result strings (`Vm::typeof_names`), indexed as
    /// `bytecode::TYPEOF_NAMES`: a `typeof` string row names it, so a value's string is the entry its tag's
    /// index selects. Empty for a region, whose `typeof` is the helper step.
    pub typeof_names: &'a [Value],
    /// The constructor the `instanceof` at a PC names and what the VM proved of it (`Vm::instanceof_fact`), where the VM and
    /// the program run specialized and the code may hold Stable facts: the row stands on the constructor's identity (its
    /// register is guarded against it) and walks the value's chain for its `prototype` link, which a write of that
    /// slot, a departure of its shape or a change of the `@@hasInstance` holder's values retires the code over
    /// (`Body::instanceofs`). `None` where no fact may be held.
    pub instanceofs: Option<&'a dyn Fn(usize) -> Option<(Value, InstanceofFact)>>,
    /// What `key in object` answered at the PC of an `in` whose key is a constant string (`Vm::membership_facts`), where
    /// the VM and the program run specialized and the code may hold Stable facts: the row answers the boolean while its
    /// object has the receiver layout (exact shape and prototype link) that answered, which a layout change of a
    /// prototype on its chain retires the code over (`Body::chains`). `None` where no fact may be held.
    pub presences: Option<&'a [Option<InPresence>]>,
    /// Whether a field cache site's primary entry holds a receiver (`Vm::field_cache_filled`), where the VM runs
    /// specialized: admits a field row's direct arm (`family_helpers::admits`). `None` where none may be held.
    pub fields: Option<&'a dyn Fn(u16) -> bool>,
    /// What each by-name global access takes (`Vm::global_table`, the b-jit's), where the code may hold
    /// Stable facts: a global object's slot under its layout (`globals`). `None` where none may.
    pub globals: Option<&'a quench_runtime::vm::global_facts::GlobalReads>,
    /// The prototypes the class-typed parameters entered with, as the compiling VM observed them (`VM::class_prototypes`):
    /// a named read of such a parameter folds to its prototype's own value (`declared::class_member_read`), and the entry
    /// seeds each the caller guarantees (`declared::class_prototypes`). Empty where none was observed.
    pub classes: &'a [function::ClassProto],
    /// The declared parameters' language sets the caller guarantees (`declared::entry_guards`), which the folds read
    /// (`declared::typeof_fold`, `declared::branch_fold`) and the entry seeds. Empty for the generic body.
    pub guards: &'a [declared::EntryGuard],
    /// The exact shapes the region's field accesses of each loop-invariant receiver saw at entry (`osr_compile::loop_shapes`):
    /// the entry checks each (`Heap::Shape`). Empty for a body, whose parameters are `classes`.
    pub shapes: &'a [function::ShapeProto],
}

/// The realm a body's inlined callees were found in: where the active realm's global object sits in
/// the VM (`Vm::realm_globals_offset`) and the global object itself. A body that inlines code runs
/// it under its own realm's globals, so its entry proves this realm active (`Heap::Realm`).
#[derive(Default)]
pub struct RealmProof {
    pub offset: u64,
    pub global: u64,
}

impl RealmProof {
    /// A second holder of the same realm: a body keeps its spec's proof and its entry facts' copy,
    /// both naming the one realm, so the duplicate is intended.
    pub fn share(&self) -> Self {
        Self {
            offset: self.offset,
            global: self.global,
        }
    }
}

impl Known<'_> {
    /// Whether `atom` names `length`.
    fn names_length(&self, atom: Atom) -> bool {
        super::names_length(self.program, atom)
    }
}

use call_plan::parts::slot as frame_slot;

/// Bytes of a register slot in the activation's register file: the shared word (`call_record::REGISTER_BYTES`,
/// which the call rows read the same slots by; a test pins it to `size_of::<Value>()`).
#[quench_macros::test_visible]
const SLOT: u64 = quench_facts::call_record::REGISTER_BYTES as u64;

/// A pinned register and the register of the activation it holds.
type Pin = (usize, Register);

#[derive(Default)]
struct Totals {
    regions: u64,
    ops: u64,
    bytes: u64,
    nanos: u64,
    rejected: u64,
    /// Whole-function bodies built (`function::build_body`), and their instructions that run as
    /// rows and that leave the body.
    bodies: u64,
    covered: u64,
    exits: u64,
    /// The call sites of bodies that call a callee's entry cell directly, and those that take the
    /// helper row (`call_plan::Choice`).
    direct_calls: u64,
    helper_calls: u64,
}

static TOTALS: Mutex<Totals> = Mutex::new(Totals {
    regions: 0,
    ops: 0,
    bytes: 0,
    nanos: 0,
    rejected: 0,
    bodies: 0,
    covered: 0,
    exits: 0,
    direct_calls: 0,
    helper_calls: 0,
});
static REJECTS: Mutex<BTreeMap<String, u64>> = Mutex::new(BTreeMap::new());
static REPORT: std::sync::Once = std::sync::Once::new();

/// What a loop site did in the lane, counted under `QUENCH_TRACE=js-jit` (printed with the totals): the
/// cost of the tier machinery around the regions, which `--b-jit` pays whether or not a region exists.
#[derive(Clone, Copy)]
pub enum Event {
    /// A loop site's run entered published code.
    Entered,
    /// A run left its code at an exit (the interpreter resumed mid-loop).
    Left,
    /// A run did not start code: the site is waiting for code, or the entry declined it.
    Declined,
    /// A compilation of a loop region started (`loop_compile_in_lane`).
    Compiled,
    /// A lane body compile started (a Cranelift function tier; none under `--b-jit`).
    BodyCompile,
    /// Of those, the ones its recurrence started (`LaneView::recurrent`), not a warm-up count.
    BodyRecurrent,
    /// What an attempt came to (`LaneBodyOutcome`): published, too short to amortize, declined,
    /// or handed to a b-jit body (base).
    BodyPublished,
    BodyShort,
    BodyDeclined,
    BodyBase,
}

/// How many `Event`s there are.
const EVENT_COUNT: usize = Event::BodyBase as usize + 1;

#[cfg(feature = "test-support")]
thread_local! {
    /// The rows planned as a fast arm (`Step::Fast`, or a constant a row writes as it is), by the opcode
    /// they stand for, counted whether or not the trace channel is on: a test asks that an operation's
    /// fast row exists in the bodies it compiled. Per thread, as bodies compile on the thread that runs
    /// them, so a test counts its own rows and no test running beside it answers for it.
    static FAST_ROWS: [std::cell::Cell<u64>; quench_runtime::bytecode::Op::COUNT] = const { [const { std::cell::Cell::new(0) }; quench_runtime::bytecode::Op::COUNT] };
}

/// The fast rows planned for `op` on this thread.
#[cfg(feature = "test-support")]
pub fn fast_rows(op: quench_runtime::bytecode::Op) -> u64 {
    FAST_ROWS.with(|rows| rows[op as usize].get())
}

#[cfg(feature = "test-support")]
fn note_fast(op: quench_runtime::bytecode::Op) {
    FAST_ROWS.with(|rows| rows[op as usize].update(|count| count + 1));
}

/// The direct-cell call sites the stitcher inlined (`call_plan::plan_call`), counted whether or not
/// the trace channel is on and reported with the totals.
static INLINED_SITES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

fn note_inlined() {
    INLINED_SITES.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn inlined_sites() -> u64 {
    INLINED_SITES.load(std::sync::atomic::Ordering::Relaxed)
}

static EVENTS: [std::sync::atomic::AtomicU64; EVENT_COUNT] =
    [const { std::sync::atomic::AtomicU64::new(0) }; EVENT_COUNT];

/// Whether regions and events are counted: the js-jit report that reads them is on (`report`).
fn counted() -> bool {
    static COUNTED: quench_stack::lazy::SharedLazy<quench_stack::lazy::Compute<bool>> =
        quench_stack::lazy::SharedLazy::computed(|| quench_runtime::trace::Trace::JsJit.on());
    *COUNTED.get(())
}

/// Counts `event` where a report is on.
pub fn count(event: Event) {
    if !counted() {
        return;
    }
    REPORT.call_once(|| {
        // SAFETY: `report` is an `extern "C" fn()` that touches only statics.
        unsafe { libc::atexit(report) };
    });
    EVENTS[event as usize].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

extern "C" fn report() {
    if !quench_runtime::trace::Trace::JsJit.on() {
        return;
    }
    let (Ok(totals), Ok(rejects)) = (TOTALS.lock(), REJECTS.lock()) else {
        return;
    };
    report_totals(&totals);
    report_events();
    report_rejects(&rejects);
}

/// Prints the region and body totals, with their per-op and covered shares.
fn report_totals(totals: &Totals) {
    let ops = totals.ops.max(1);
    eprintln!(
        "bjit regions={} rejected={} ops={} bytes={} bytes_per_op={:.1} build_ns={} build_ns_per_op={:.1}",
        totals.regions,
        totals.rejected,
        totals.ops,
        totals.bytes,
        totals.bytes as f64 / ops as f64,
        totals.nanos,
        totals.nanos as f64 / ops as f64
    );
    let rows = (totals.covered + totals.exits).max(1);
    eprintln!(
        "bjit-bodies bodies={} covered={} exits={} covered_share={:.1}% direct_calls={} helper_calls={}",
        totals.bodies,
        totals.covered,
        totals.exits,
        100.0 * totals.covered as f64 / rows as f64,
        totals.direct_calls,
        totals.helper_calls
    );
}

/// Prints the loop and lane-body event counts.
fn report_events() {
    let [
        entered,
        left,
        declined,
        compiled,
        bodies,
        recurrent,
        published,
        short,
        body_declined,
        base,
    ] = std::array::from_fn::<u64, EVENT_COUNT, _>(|i| {
        EVENTS[i].load(std::sync::atomic::Ordering::Relaxed)
    });
    eprintln!(
        "bjit-loops entered={entered} left={left} declined={declined} compiles={compiled} lane_body_compiles={bodies} inlined_sites={}",
        inlined_sites()
    );
    eprintln!(
        "lane-body-attempts started={bodies} recurrent={recurrent} published={published} short={short} declined={body_declined} base={base}"
    );
}

/// Prints the rejects by count.
fn report_rejects(rejects: &BTreeMap<String, u64>) {
    let mut ranked: Vec<_> = rejects.iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    for (name, count) in ranked {
        eprintln!("bjit-reject {name} {count}");
    }
}

/// Counts a loop region the OSR compile refused, under its refusal.
pub fn note_refusal(why: super::Refusal) {
    note(|totals, rejects| {
        totals.rejected += 1;
        *rejects.entry(why.to_string()).or_default() += 1;
    });
}

fn note(update: impl FnOnce(&mut Totals, &mut BTreeMap<String, u64>)) {
    if !counted() {
        return;
    }
    REPORT.call_once(|| {
        // SAFETY: `report` is an `extern "C" fn()` that touches only statics.
        unsafe { libc::atexit(report) };
    });
    if let (Ok(mut totals), Ok(mut rejects)) = (TOTALS.lock(), REJECTS.lock()) {
        update(&mut totals, &mut rejects);
    }
}

/// The webs of `decoded`, their representations and homes, and the rows renamed to webs.
fn analyze(
    span: &Span,
    decoded: &[Decoded],
    widened: (&[usize], &[Option<OperandKinds>]),
    seen: &[Type],
) -> (Reprs, Homes, Webs, Vec<Decoded>) {
    // A register with several webs may not have a web in an int slot, whose writes keep a
    // tagged word's high half; such a register is left whole.
    let mut merged = BitSet::default();
    loop {
        let (webs, renamed) = Webs::split(span, decoded, &merged);
        let reprs = representations(span, &renamed, widened, seen, &webs);
        let homes = Homes::of(
            &ranked(&renamed, &reprs, Some(Rep::Int32)),
            &ranked(&renamed, &reprs, Some(Rep::Float64)),
            webs.orig.clone(),
            &webs.clashes(span, &renamed),
        );
        let split: Vec<Register> = homes
            .slots
            .iter()
            .map(|web| webs.orig[web.index()])
            .filter(|register| webs.count(*register) > 1)
            .collect();
        if split.is_empty() {
            return (reprs, homes, webs, renamed);
        }
        for register in split {
            merged.insert_growing(register.index());
        }
    }
}
