//! Planning a `Call` for the b-jit: from the instruction and its site's call target record, one
//! chain of stencil parts (`quench-bjit/stencils/call_rows.rs` holds the rows and their register
//! and stack contract; `quench_bjit::call` names them).
//!
//! A call whose callees are small is not a chain at all: the stitch splices in each callee's rows
//! behind its identity guard (`inline::InlineSite`), so no part is planned and the pinned registers
//! stay where they are. A call that returns its result (`return f(x)`) is followed by the row that completes
//! the activation with it.
//!
//! The chain, in layout order:
//!
//! 1. one `Spill` row per pinned register live at the call, writing it to its frame slot as a
//!    canonical tagged word (the callee and the helpers read the frame); a leading argument's spill
//!    runs here too although the direct row reads the pin itself (`CallRecord::argument_places`): the
//!    rows' refusal passes every pinned register dead, so a spill behind them would write junk;
//! 2. when the target's entry cell is stable (`Choice::Direct`), the direct row for the call's
//!    argument count and receiver binding, whose record (`CallRecord`) the chain owns;
//! 3. the helper row (`body_call_helper`), the direct row's refusal path and the whole call
//!    otherwise;
//! 4. one `reload_*` row per pinned register live after the call (every pinned register is dead
//!    across a call row).
//!
//! `plan_step` is the same chain for any instruction the helper runs in place (`steps`): spills,
//! the helper row, reloads. The calls of the other forms (`CallForm`) are this chain with their own
//! helper row and no direct row; a returning call has no reloads, the completion following it.
//!
//! Successors are chain-local: a part's `taken` is the index of the part it branches to, and
//! `parts.len()` means the part after the chain (the next instruction). A part's `exits`, by
//! exit kind, say which leave the linker patches in (`HoleKind`: `At(pc)` leaves at `pc` without
//! spilling, the spills already ran; `Status` is `quench_bjit::call::LEAVE_STATUS`, the (status,
//! word) in the first two pinned ints being the leave's result). The chain's record
//! lives in the chain: the code that uses the chain must not outlive it.
//!
//! Direct admission reads the cell's facts word once at plan time (`CellFacts`: its registers,
//! room, params and entry kind must describe the callee this site recorded). A republish or
//! withdrawal rewrites the cell's `entry`, which the row calls through, so no validity word is kept.

use crate::compiled_ext_traits::*;
use quench_runtime::vm::pinned::Pinned;
pub mod builtin;
pub mod chain;
pub mod direct_rows;
pub mod inline;
pub mod parts;
pub mod shape;

/// The most arguments a native call's row computes from (`Math.min(a, b)`, `parseInt(s, radix)`).
pub const MAX_NATIVE_ARGUMENTS: u16 = 2;
use super::super::direct_callee::DirectCallee;
use super::super::{LaneHelper, LaneHelpers};
use super::{HoleKind, NO_SYMBOLS, SLOT, Symbolic};
use crate::aot_image::Symbol;
use crate::compiled::Refusal;
use builtin::BuiltinCall;
pub use chain::ChainRead;
use chain::chained_reads;
use direct_rows::direct_part;
use parts::{helper_part, part};
pub use parts::{reload_part, spill_part};
use quench_bjit::call::{self, CallRow, ThisRow};
use quench_facts::call_record::{CallRecord, DirectHole, HelperHole, PLACED_ARGUMENTS};
use quench_facts::call_facts::MAX_DIRECT_ARGC;
use quench_bjit::numeric::{self, Kind, Place};
use quench_bjit::{HOLES, Stencil, padded_holes};
use quench_runtime::bytecode::{ImmediateLayout, Register, WideInstruction};
use quench_runtime::staged::call::{CellFacts, ENTRY_ACTIVATES, ENTRY_CELL};
use quench_runtime::staged::frame::{ARGC_SHIFT, NATIVE_FLAG, PLAIN_FLAG};

pub use shape::{CallForm, CallShape, method_shape};

/// What the call site's target record says of its callee, read once (`DirectFacts::of`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DirectFacts {
    pub callee: u64,
    pub cell: usize,
    pub facts: CellFacts,
    /// The caller's call record and base, and the callee's function: the header words (`CallRecord::call`,
    /// `caller_base`, `packed`).
    pub call: u64,
    pub caller_base: u64,
    pub function: u32,
    pub captures: u64,
    /// The callee's closure environment and captures pointer (`CallRecord::env`, `capture`).
    pub env: u64,
    pub capture: u64,
    /// The global object a sloppy callee binds an `undefined` or `null` receiver to.
    pub global_this: Option<u64>,
    /// An arrow, which binds no receiver (`DirectCallee::lexical`).
    pub lexical: bool,
    pub registers: u16,
    /// A construction site's forwarding record: not a plain call.
    pub construction: bool,
    /// The site's callee register holds this callee by a Stable fact (`Callees::stable`): the body
    /// subscribes to the fact, so its change retires the body, and the row need not check the register.
    pub held: bool,
    /// The address of the callee's `DirectCallee`, which the body owns (`Callees::owned`, moved into the
    /// published method or region whole, so the address holds): the native header's descriptor word
    /// (`CallRecord::descriptor`), as the u-jit's `push_native` writes it. Zero where none is known yet
    /// (an AOT record before its binding, `aot_image::bound`), which the row refuses to the helper.
    pub descriptor: u64,
}

impl DirectFacts {
    /// The facts of `callee`, whose cell's facts word is read now; `held` is whether the site's
    /// callee register is a Stable fact's (`DirectFacts::held`).
    ///
    /// # Safety
    /// `callee.cell` is the address of the callee function's live entry cell.
    pub unsafe fn of(callee: &DirectCallee, held: bool) -> Self {
        // SAFETY: the caller's contract; the words are at the designed cell's offsets.
        let word = |offset: i32| unsafe { ((callee.cell + offset as usize) as *const u64).read() };
        Self {
            callee: callee.callee.to_bits(),
            cell: callee.cell,
            facts: CellFacts::of_word(word(ENTRY_CELL.facts_offset)),
            call: callee.call as u64,
            caller_base: callee.caller_base as u64,
            function: callee.target.function,
            captures: callee.capture_word(),
            env: crate::compiled::lane_interface::target_context_words(&callee.target).0,
            capture: crate::compiled::lane_interface::target_context_words(&callee.target).1,
            global_this: callee.sloppy.map(|global| global.to_bits()),
            lexical: callee.lexical,
            registers: callee.registers,
            construction: callee.forwarder.is_some(),
            held,
            descriptor: std::ptr::from_ref(callee).addr() as u64,
        }
    }

    /// Whether the cell's facts describe this callee as a plain activation that takes `argc`
    /// arguments, so the stencil's admission (room) is all that is left to check.
    fn describes(&self, argc: u16) -> bool {
        let facts = self.facts;
        facts.registers == self.registers
            && facts.room == self.registers
            && facts.params >= argc
            && u64::from(facts.entry) == ENTRY_ACTIVATES
    }
}

/// Why a call takes the helper row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Declined {
    /// The site recorded no stable target.
    NoTarget,
    /// More arguments than the direct rows pass (`MAX_DIRECT_ARGC`).
    Arguments,
    /// A construction, which the helper row's `body_call_helper` does not make either: the
    /// planner for `Construct` chooses.
    Construction,
    /// The call is not a plain `Call`: no direct row makes it (`CallForm`).
    Form,
    /// A callee with no registers has no window the room check can refuse.
    Window,
    /// The cell's facts do not describe the callee (not yet published, or another function's).
    Facts,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Direct,
    Helper(Declined),
}

/// The facts a call's row class is chosen from: the callee a site reached and what the target says of the call. The
/// b-jit reads them from the callee's entry cell (`DirectFacts`); the closed projection reads them from the solve's
/// call target (`closed::calls::SolvedTarget`), and a Wasm known call from its compiled callee (`wasm_call_stage::KnownCallee`).
/// `choose_direct` is the one decision over all of them.
pub trait CallSource {
    /// Why a call of `argc` arguments cannot be direct under these facts; `None` where it can.
    fn declined(&self, argc: u16) -> Option<Declined>;
}

impl CallSource for DirectFacts {
    fn declined(&self, argc: u16) -> Option<Declined> {
        [
            (usize::from(argc) > MAX_DIRECT_ARGC, Declined::Arguments),
            (self.construction, Declined::Construction),
            (self.registers == 0, Declined::Window),
            (!self.describes(argc), Declined::Facts),
        ]
        .into_iter()
        .find(|(declined, _)| *declined)
        .map(|(_, why)| why)
    }
}

/// The row class of a call of `argc` arguments whose callee's facts are `direct`: direct where those facts decline
/// nothing, else the helper row, with the first reason it cannot be direct (`NoTarget` where no callee is known).
pub fn choose_direct<F: CallSource>(argc: u16, direct: Option<&F>) -> Choice {
    let Some(facts) = direct else {
        return Choice::Helper(Declined::NoTarget);
    };
    // A returning call is a candidate only where the helper would admit it: `direct_callee::direct_callees_in_lane`
    // withholds returning sites under a host with proper tail calls and a strict body (`direct_call_row`).
    facts.declined(argc).map_or(Choice::Direct, Choice::Helper)
}

/// The row class of a call: direct when its target's cell is stable and describes the callee,
/// else the helper row, with the first reason it cannot be direct.
pub fn choose(shape: &CallShape, direct: Option<&DirectFacts>) -> Choice {
    let method = shape.form == CallForm::Method && shape.method.is_some();
    if shape.form != CallForm::Plain && !method {
        return Choice::Helper(Declined::Form);
    }
    choose_direct(shape.argc, direct)
}

/// One stencil of a chain with its hole values, chain-local `taken` successor and exits by kind.
pub struct CallPart {
    pub stencil: &'static Stencil,
    pub holes: [u64; HOLES],
    pub taken: Option<usize>,
    pub exits: Vec<HoleKind>,
    /// The holes whose run-time addresses are symbols the loader resolves, each with its symbol
    /// (`HelperHole::Symbol`, the generic row's entry and operand record).
    pub symbols: Symbolic,
}

/// A planned call: its parts, the records its direct rows read (one per callee the site reached), and
/// the choice that made them.
pub struct CallChain {
    pub parts: Vec<CallPart>,
    pub records: Vec<Pinned<CallRecord>>,
    pub choice: Choice,
}

/// Everything a call is planned from: the pinned registers live at the call (spilled before it)
/// and live after it (reloaded after it), each with the register whose frame slot it uses.
pub struct CallPlan<'a> {
    pub shape: CallShape,
    /// Each callee the site reached, latest first (`Layout::callees`).
    pub direct: &'a [DirectFacts],
    /// The address of `body_call_helper` (`helper_address`).
    pub helper: HelperPlace,
    pub spills: &'a [(Place, Register)],
    pub reloads: &'a [(Place, Register)],
    /// The arguments the caller proves Numbers (bit `k`: argument `k`, `call_args::proven_arguments`), which the direct row
    /// passes on to the callee's proven-arguments entry where its guards are covered (`CallRecord::proven_args`).
    pub proven_args: u64,
    /// The site read a `Method` call's direct rows follow (`plan::method_read`): its stencil and holes. Planned only
    /// where a direct row is, after the spills; its miss goes to the helper row behind the direct rows.
    pub read: Option<(&'static Stencil, [u64; HOLES])>,
    /// The prototype-held entries of a method site (`plan::chain_reads`), each a read of the method at a receiver shape
    /// with the value its holder held when planned. Where one pairs with a callee the site reached, the chain is its reads
    /// and direct rows (`chained_reads`), and `read` is not planned.
    pub chain: Vec<ChainRead>,
    /// The builtin the callee is, where the site's native callee is one the b-jit runs on a row (`builtin::of`).
    pub builtin: Option<BuiltinCall>,
}

/// Where a helper row's address goes: the address itself in a process helper table, or the symbol
/// an image's loader resolves to it (`LaneHelpers::Ahead`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HelperPlace {
    Address(usize),
    Symbol(LaneHelper),
}

/// The helper's place for `helper` under `helpers`: none for a linked or a frameless one.
pub fn helper_address(helpers: LaneHelpers, helper: LaneHelper) -> Option<HelperPlace> {
    match helpers {
        LaneHelpers::Process(table) => Some(HelperPlace::Address(table[helper as usize].addr())),
        LaneHelpers::Ahead => Some(HelperPlace::Symbol(helper)),
    }
}

/// The pinned register holding argument `k` of the call, where the call passes it by place (the leading
/// `PLACED_ARGUMENTS` only) and the register is spilled: its place and its window register.
fn pinned_argument(plan: &CallPlan, k: usize) -> Option<(Place, Register)> {
    if k >= usize::from(plan.shape.argc).min(PLACED_ARGUMENTS) {
        return None;
    }
    let register = plan.shape.window.offset(k as u16);
    let (place, _) = plan
        .spills
        .iter()
        .copied()
        .find(|&(_, spilled)| spilled == register)?;
    Some((place, register))
}

/// The place each leading argument is passed from (`CallRecord::argument_places`): its pinned register, else the window slot.
fn argument_places(plan: &CallPlan) -> [u8; PLACED_ARGUMENTS] {
    std::array::from_fn(|k| {
        let _ = pinned_argument(plan, k);
        Place::Mem.code()
    })
}

/// A call of the builtin's arity whose callee is that builtin declines the region: the interpreter runs the call in
/// place (`lane_call_in_place`), and with the call inside it the region measured slower than the interpreter
/// (TOD-2211). Any other call is planned as it is.
fn decline_builtin(shape: &CallShape, builtin: Option<BuiltinCall>) -> Result<(), Refusal> {
    let Some(BuiltinCall { row }) = builtin else {
        return Ok(());
    };
    if shape.form != CallForm::Plain || shape.returning || shape.argc != row.arguments() {
        return Ok(());
    }
    Err(Refusal::Unlowered(None))
}

/// The chain of a helper step at `pc` (any instruction whose operation the helper runs in place):
/// the spills, the helper row, the reloads.
pub fn plan_step(
    pc: u32,
    helper: HelperPlace,
    packed: Option<[u64; 2]>,
    spills: &[(Place, Register)],
    reloads: &[(Place, Register)],
) -> Result<Vec<CallPart>, Refusal> {
    let mut parts = spills
        .iter()
        .map(|&(place, register)| spill_part(place, register))
        .collect::<Result<Vec<_>, _>>()?;
    parts.push(helper_part(pc, helper, packed)?);
    for &(place, register) in reloads {
        parts.push(reload_part(place, register)?);
    }
    Ok(parts)
}

/// The choice of the call's chain: a direct row where one is chosen, else the first candidate's (or the lone choice).
fn chosen_choice(plan: &CallPlan, choices: &[(Choice, &DirectFacts)]) -> Choice {
    choices
        .iter()
        .map(|(choice, _)| *choice)
        .find(|choice| *choice == Choice::Direct)
        .unwrap_or_else(|| {
            choices
                .first()
                .map_or_else(|| choose(&plan.shape, None), |(choice, _)| *choice)
        })
}

/// The direct rows of a plan, one per choice that is direct, each with the record it owns.
fn direct_parts(
    plan: &CallPlan,
    choices: Vec<(Choice, &DirectFacts)>,
    arguments: [u8; PLACED_ARGUMENTS],
) -> Result<Vec<(CallPart, Pinned<CallRecord>)>, Refusal> {
    let mut directs = Vec::new();
    for (_, facts) in choices
        .into_iter()
        .filter(|(choice, _)| *choice == Choice::Direct)
    {
        directs.push(direct_part(
            &plan.shape,
            facts,
            arguments,
            plan.proven_args,
        )?);
    }
    Ok(directs)
}

/// Appends the direct rows to `parts`, each refusing to the row past every direct row and the helper
/// row behind them (`past`: the first reload, or the next instruction), and returns the records they own.
fn push_direct_rows(
    parts: &mut Vec<CallPart>,
    directs: Vec<(CallPart, Pinned<CallRecord>)>,
) -> Vec<Pinned<CallRecord>> {
    let past = parts.len() + directs.len() + 1;
    let mut records = Vec::new();
    for (mut row, owned) in directs {
        row.taken = Some(past);
        parts.push(row);
        records.push(owned);
    }
    records
}

/// The spills of the call, then its read of the method's entry when a direct row stands (`direct_count` rows). A miss
/// takes the helper row behind the direct rows, as a refused direct call does: the spills ran, so the frame is canonical.
fn leading_parts(plan: &CallPlan, direct_count: usize) -> Result<Vec<CallPart>, Refusal> {
    let mut parts = Vec::new();
    let read = plan.read.filter(|_| direct_count > 0);
    for &(place, register) in plan.spills {
        parts.push(spill_part(place, register)?);
    }
    if let Some((stencil, holes)) = read {
        let helper = 1 + direct_count;
        parts.push(CallPart {
            stencil,
            holes,
            taken: None,
            exits: vec![HoleKind::Ahead(helper)],
            symbols: NO_SYMBOLS,
        });
    }
    Ok(parts)
}

/// The chain of a call (see the module doc for its layout and successors). A polymorphic site's chain
/// holds one direct row per callee it reached, latest first: each refuses another callee to the next
/// (NEXT), the last to the helper row, so a site alternating between known callees calls each by its
/// entry, as the interpreter's own link does, and only an unknown one takes the helper.
pub fn plan_call(plan: &CallPlan) -> Result<CallChain, Refusal> {
    if let Some(chain) = chained_reads(plan)? {
        return Ok(chain);
    }
    let choices: Vec<(Choice, &DirectFacts)> = plan
        .direct
        .iter()
        .map(|facts| (choose(&plan.shape, Some(facts)), facts))
        .collect();
    let choice = chosen_choice(plan, &choices);
    let arguments = argument_places(plan);
    let directs = direct_parts(plan, choices, arguments)?;
    // A builtin callee where no direct row stands declines the region (`decline_builtin`).
    if directs.is_empty() {
        decline_builtin(&plan.shape, plan.builtin)?;
    }
    // Every spill comes before the direct rows. A spill behind them (a pinned argument only the refusal path
    // reads) wrote what the refused row passed on: every pinned register is dead past a direct row, whose NEXT
    // passes junk (`words::dead`), so the helper took a stale register word as the argument (JetStream ML's
    // "Row index out of range": `check(j)` in a nested loop got a pointer's low bits whenever its callee's cell
    // held the stub). The direct row still reads the argument from its pin (`argument_places`).
    let mut parts = leading_parts(plan, directs.len())?;
    let records = push_direct_rows(&mut parts, directs);
    parts.push(helper_part(plan.shape.call_pc, plan.helper, None)?);
    for &(place, register) in plan.reloads {
        parts.push(reload_part(place, register)?);
    }
    Ok(CallChain {
        parts,
        records,
        choice,
    })
}

