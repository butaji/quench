//! Stitch-inlining: at a direct-cell call whose callees are small (`tier_policy::Stitch`), the
//! stitcher splices each callee's rows into the caller in place of the call chain, behind the
//! identity guard that dispatches to it (`function::cover`, `calls::dispatch`, `stitch::stitch`).
//!
//! * The callee's registers are a fresh window `base ..` above the registers of the activation
//!   that makes the call (`Context`), in the frame slots past the caller's, which the body's
//!   recovery room covers (`LaneRecoverySpace`). An argument reaches its parameter by renaming: a
//!   parameter the callee never writes is read from the caller's argument register itself (an
//!   alias, no row); one it writes is first copied (`Move`).
//! * The callee's own jumps stay rows of the site, its registers renamed; a `Return` is a `Move`
//!   of the value to the call's result register and a jump to the continuation, the end of the
//!   site's rows; a final `Return` falls through to it. Several returns are several such pairs.
//! * The callee's identity is a Stable fact where the callee register's by-name read is a global
//!   cell (`Proof::Held`): the publication subscribes it (`StableFacts::globals`), so a
//!   redefinition of the callee retires the code and the next plan names the new identity, with no
//!   check per call. Any other callee (one a closure holds) is proved by a row at the call
//!   (`Proof::Guard`).
//! * The callee belongs to the realm the body was compiled in, which the body's entry proves active
//!   (`Heap::Realm`): a callee of another realm is not inlined (`Vm::inlinable_callee`), as its
//!   rows would read the caller's globals.
//! * Each row names the registers of the callee that are live before it (`SiteRow::live`), renamed
//!   into the window, so the stitch derives what is live at every row of the flat program.
//! * The callee's receiver is the call's `this` register (`CallShape::this`), which the caller's
//!   rows hold live across the site. A `this` read is that register (`LoadThis` a move, a field
//!   read through `this` a `Heap::Site` on it), which holds only for a strict callee: an arrow's
//!   `this` is lexical and a sloppy callee binds an `undefined` receiver to the global object, so
//!   a callee of either kind that reads `this` is refused (`Refused::Receiver`).
//!
//! Jump targets of the rows are local to the site (`0 ..= rows.len()`, where `rows.len()` is the
//! continuation); the stitcher adds the row index the first is placed at.

use super::super::super::base_rows::Heap;
use super::super::super::lane_unit::{CallRecovery, CallTarget, CalleeBinding, InlinedCall};
use super::super::super::tier_policy::Stitch;
use super::super::decode::{
    Decoded, Numbers, Source, numeric_row, register_of, site_read_row, site_store_row,
};
use super::super::callees::Feedback;
use super::super::Reads;
use super::{CallShape, Choice, DirectFacts, choose};
use quench_bjit::numeric::Kind;
use quench_runtime::bytecode::unfold;
use quench_runtime::bytecode::{
    Class, FieldBase, FieldLookup, FieldSite, REGISTER_MASK, Register, WideInstruction,
};
use quench_runtime::compile::liveness::RegisterMasks;
use quench_runtime::tier_surface::GlobalFact;
use quench_runtime::value::Value;
use quench_runtime::staged::row_facts::RowFacts;

/// A callee the stitcher may inline, as its function and the call site's records show it.
pub struct Callee<'f> {
    pub function: u32,
    pub identity: Value,
    pub code: &'f [WideInstruction],
    pub registers: u16,
    /// Each parameter an argument passes to, as (argument index, home register).
    pub homes: &'f [(u16, Register)],
    /// The callee's constant table's Numbers.
    pub numbers: Numbers<'f>,
    /// The callee's other immediate constants its loads name, sorted by pool index (`InlineBody::values`).
    pub values: &'f [(u32, Value)],
    /// The callee's live registers before each instruction (`compile::liveness`).
    pub live: &'f RegisterMasks,
    /// The Stable fact the callee register's by-name read took: the global cell holding `identity`.
    pub stable: Option<GlobalFact>,
    /// The callee's feedback (`Feedback`), which its rows carry as the site's own.
    pub feedback: std::rc::Rc<Feedback>,
    /// The address and length of the closure's own capture slots (its environment's dense run), which
    /// the site's proof fixes with `identity`: a depth-0 capture read is a read of one slot's address.
    pub captures: (usize, usize),
    /// The loads the callee's field cache sites prove (`Known::reads`): the callee is the caller program's, so its
    /// sites are the program's, which its read and store rows take their inline-cache rows from.
    pub reads: Reads<'f>,
    /// The program's nested field lookups by index (`FieldLookup::Site`), which the callee's nested reads name: its
    /// sites are the program's, as `reads` says.
    pub field_site: &'f dyn Fn(usize) -> Option<FieldSite>,
    pub undefined_register: Option<Register>,
    pub allow_empty_return: bool,
}

/// The activations around a call being planned, and what is left of the stitch's budget.
#[derive(Clone)]
#[quench_macros::test_visible]
pub struct Context {
    /// The functions making the call, outermost first.
    chain: Vec<u32>,
    /// The first register above the registers of the innermost.
    top: u32,
    /// The first register no window may reach: the caller's registers and the policy's window.
    limit: u32,
    budget: usize,
    /// The thresholds this stitch plans under (`Known::stitch`).
    policy: &'static Stitch,
}

#[path = "inline/copies.rs"]
mod copies;
#[path = "inline/emit.rs"]
pub mod emit;
use emit::Emitter;

impl Context {
    /// The first register of a callee's window: the first above the registers of the innermost activation.
    fn window_base(&self) -> Result<Register, Refused> {
        let top = u16::try_from(self.top).map_err(|_| Refused::Unfold(unfold::Refused::Registers))?;
        Ok(Register::from_raw(top))
    }

    /// The context of `caller`, which has `registers` registers.
    pub fn root(caller: u32, registers: u16, policy: &'static Stitch) -> Self {
        let limit =
            (u32::from(registers) + policy.window_registers).min(u32::from(REGISTER_MASK) + 1);
        Self {
            chain: vec![caller],
            top: u32::from(registers),
            limit,
            budget: policy.max_total_instructions,
            policy,
        }
    }

    /// Keeps the windows planned from now on above `register`, which the site holds across its callee's rows.
    pub fn above(&mut self, register: Register) {
        self.top = self.top.max(u32::from(register.raw()) + 1);
    }

    fn reserve(&mut self, bytecodes: usize) {
        self.budget -= bytecodes;
    }
}

/// Why a call keeps its call chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The call is not a direct-cell call (`call_plan::choose`).
    NotDirect,
    /// The callee is not the function the call's record names.
    Identity,
    /// The callee is already being inlined around this call.
    Recursion,
    /// More activations than the inline depth.
    Depth,
    Size,
    Budget,
    /// The callee's code does not unfold into the caller's window (`unfold::Refused`); `Registers` also
    /// names a window past the inline policy's limit.
    Unfold(unfold::Refused),
    /// The callee reads `this` where the call does not bind it to the call's receiver: an arrow (its
    /// lexical `this`), or a sloppy callee (an `undefined` receiver is the global object).
    Receiver,
    /// An opcode class outside the stitch's set.
    Opcode(Class),
}

/// What proves a call runs the function its site was stitched for.
#[derive(Debug, PartialEq, Eq)]
pub enum Proof {
    /// The global cell holding it, which a change of retires the code.
    Held(GlobalFact),
    /// The callee register holds exactly this word, tested at the call.
    Guard(Register, u64),
}

/// A row of an inlined site.
pub struct SiteRow {
    pub decoded: Decoded,
    /// The callee instruction the row is part of; `None` for the copy of an argument, which
    /// runs before the callee's first instruction.
    pub pc: Option<u32>,
    /// The registers the interpreter resumed in the callee at this row would read before writing,
    /// renamed into the caller's registers and the window.
    pub live: Vec<Register>,
}

/// A call planned as its callee's rows, each over registers of the caller or its window.
pub struct InlineSite {
    pub shape: CallShape,
    pub proof: Proof,
    pub rows: Vec<SiteRow>,
    /// The first register above the callee's window.
    pub top: u32,
    /// The (parameter register, argument register) copies a leave inside the callee runs first:
    /// each parameter the callee never writes is read from its argument register, where the
    /// interpreter's activation expects it in its own.
    pub copies: Vec<(Register, Register)>,
    /// The call as the method's inlined frame, which a leave inside the callee recovers
    /// (`Vm::body_inlined_activation_in_lane`).
    pub frame: InlinedCall,
    /// The callee's feedback (`Feedback`), by its PC, which the stitch keeps for the frame.
    pub feedback: std::rc::Rc<Feedback>,
}

/// The first reason `callee` does not inline at `shape`: the call site's, then the callee's own, then its opcodes'.
fn admit(
    shape: &CallShape,
    facts: &DirectFacts,
    callee: &Callee,
    context: &Context,
) -> Result<(), Refused> {
    if let Some(why) =
        site_refusal(shape, facts, callee, context).or_else(|| callee_refusal(facts, callee))
    {
        return Err(why);
    }
    // The opcode a callee body may hold: the numeric rows of the stencil library, its jumps (the
    // site's own rows), and the `Return` that becomes a move and a jump to the continuation.
    // A receiver read is a move of the call's `this` or a site read on it (`unfold`, `Emitter::field_row`).
    // An instruction that returns its result is admitted by its computation, which the unfolding
    // follows with that move and jump (`unfold::returns_result`).
    match callee.code.iter().find(|instruction| {
        let computed = instruction.split_return().0;
        !quench_runtime::staged::meaning::stitchable(computed)
            && !admitted_empty_return(callee, **instruction)
            && !reads_plain_receiver(computed)
            && !stores_plain_receiver(computed)
            && !reads_plain_field(computed)
            && !reads_plain_element(computed)
            && !stores_plain_element(computed)
    }) {
        Some(instruction) => Err(Refused::Opcode(instruction.op().class())),
        None => Ok(()),
    }
}

/// The first refusal of the call site and the callee's size against the context's budget and limits.
fn site_refusal(
    shape: &CallShape,
    facts: &DirectFacts,
    callee: &Callee,
    context: &Context,
) -> Option<Refused> {
    let policy = context.policy;
    let window = context.top + u32::from(callee.registers);
    [
        // A returning call grows no stack where it inlines, so it is direct as the call that does not return is.
        (
            choose(
                &CallShape {
                    returning: false,
                    ..*shape
                },
                Some(facts),
            ) != Choice::Direct,
            Refused::NotDirect,
        ),
        (facts.callee != callee.identity.to_bits(), Refused::Identity),
        (context.chain.contains(&callee.function), Refused::Recursion),
        (context.chain.len() > policy.max_depth, Refused::Depth),
        (callee.code.len() > policy.max_instructions, Refused::Size),
        (callee.code.len() > context.budget, Refused::Budget),
        (
            window > context.limit,
            Refused::Unfold(unfold::Refused::Registers),
        ),
    ]
    .into_iter()
    .find(|(refused, _)| *refused)
    .map(|(_, why)| why)
}

/// The first refusal of the call's arguments, the callee's registers and its receiver.
fn callee_refusal(facts: &DirectFacts, callee: &Callee) -> Option<Refused> {
    [
        (
            (0..callee.registers).map(Register::from_raw).any(|register| {
                callee.live.is_live(0, register)
                    && callee.undefined_register != Some(register)
                    && callee.homes.iter().all(|(_, home)| *home != register)
            }),
            Refused::Unfold(unfold::Refused::Uninitialized),
        ),
        (
            (facts.lexical || facts.global_this.is_some()) && reads_this(callee),
            Refused::Receiver,
        ),
    ]
    .into_iter()
    .find(|(refused, _)| *refused)
    .map(|(_, why)| why)
}

/// Whether `callee` reads its `this`: an instruction that does (`reads_receiver`), or a nested field lookup whose site's
/// base is `this` (`nested_site`).
fn reads_this(callee: &Callee) -> bool {
    callee.code.iter().any(|instruction| {
        reads_receiver(*instruction)
            || nested_site(callee, *instruction).is_some_and(|site| site.base == FieldBase::THIS)
    })
}

/// The program's field site a nested field lookup `instruction` of `callee` reads through (`FieldLookup::Site`), whose
/// read sinks into no store; none for any other instruction.
fn nested_site(callee: &Callee, instruction: WideInstruction) -> Option<FieldSite> {
    match quench_runtime::staged::meaning_facts::read_field_lookup(
        crate::compiled::decoded(instruction).as_ref(),
    )? {
        FieldLookup::Site(index) => (callee.field_site)(index).filter(|site| site.sink.is_none()),
        FieldLookup::Atom { .. } => None,
    }
}

/// Whether `instruction` reads the callee's `this`: a `LoadThis`, or a field read whose base is `this`.
fn reads_receiver(instruction: WideInstruction) -> bool {
    RowFacts::of(instruction).load_this
        || matches!(
            quench_runtime::staged::meaning_facts::read_field_lookup(
                quench_runtime::staged::meaning::performed(instruction).as_ref()
            ),
            Some(FieldLookup::Atom { base, .. }) if base == FieldBase::THIS
        )
}

/// Whether `instruction` is a plain element read of a register (`a[i]`), not returning: the emitter makes it the dense element
/// row with no entry view (`Heap::Index`), which leaves where the base is no dense array or the index is out of its run.
fn reads_plain_element(instruction: WideInstruction) -> bool {
    instruction.result_flags() == 0
        && !instruction.returns_from_frame()
        && quench_runtime::staged::meaning_facts::is_element_read_operation(
            crate::compiled::decoded_completed(instruction).as_ref(),
        )
        && instruction.operand_b().register_index().is_some()
}

/// Whether `instruction` is a plain element store (`a[i] = v`) through registers, not returning:
/// the emitter makes it the dense store row with no entry view (`Heap::Store`).
pub(super) fn stores_plain_element(instruction: WideInstruction) -> bool {
    instruction.result_flags() == 0
        && !instruction.returns_from_frame()
        && quench_runtime::staged::meaning_facts::is_element_write_operation(
            crate::compiled::decoded_completed(instruction).as_ref(),
        )
}

/// Whether `instruction` is an empty return (`RETURN_NO_VALUES`) admitted when the call ignores return counts.
fn admitted_empty_return(callee: &Callee, instruction: WideInstruction) -> bool {
    callee.allow_empty_return && instruction.result_flags() == 0 && instruction.returns_no_values()
}
/// Whether `instruction` is a plain named field read of a register (`next.link`) or a nested lookup through its site
/// (`this.output.mark`), not returning: the emitter makes it the site read with no facts (`Emitter::field_row`), which
/// leaves where the cache entry does not answer.
fn reads_plain_field(instruction: WideInstruction) -> bool {
    instruction.result_flags() == 0
        && quench_runtime::staged::meaning_facts::read_field_lookup(
            crate::compiled::decoded(instruction).as_ref(),
        )
        .is_some()
}

/// Whether `instruction` is a named field store (`this.f = x`, `o.f = x`), not returning: the emitter makes it a site store on
/// the call's receiver or the renamed object register.
fn stores_plain_receiver(instruction: WideInstruction) -> bool {
    instruction.result_flags() == 0
        && !instruction.returns_from_frame()
        && quench_runtime::staged::meaning_facts::is_set_field_operation(
            crate::compiled::decoded(instruction).as_ref(),
        )
}

/// Whether `instruction` is a receiver read the emitter takes as it is: a `LoadThis`, or a field read through
/// `this` of a named atom, neither returning (`Emitter::field_row`).
fn reads_plain_receiver(instruction: WideInstruction) -> bool {
    reads_receiver(instruction)
        && instruction.result_flags() == 0
        && (RowFacts::of(instruction).load_this
            || matches!(instruction.field_lookup(), Some(FieldLookup::Atom { .. })))
}

/// Whether `row` reads the register it writes.
fn rereads(row: &Decoded) -> bool {
    [row.a, row.b]
        .into_iter()
        .flatten()
        .filter_map(register_of)
        .any(|register| Some(register) == row.dst)
}

/// The call of `callee` at `shape`, its window at `base`, as the inlined frame the interpreter
/// recovers by materializing the callee's activation.
fn frame(shape: &CallShape, callee: &Callee, base: Register) -> InlinedCall {
    InlinedCall {
        recovery: CallRecovery::Materialize,
        parent: None,
        call: shape.call_pc,
        target: CallTarget {
            callee: CalleeBinding::Identity(callee.identity),
            function: callee.function,
        },
        callee_register: shape.callee,
        callee_entry_word: None,
        receiver: shape.this,
        window: shape.window,
        arguments: shape.argc,
        result: (!shape.returning).then_some(shape.result),
        base,
        registers: callee.registers,
        alternative: None,
        function_call: None,
    }
}

impl InlineSite {
    /// `callee` spliced in at `shape` in `context`, reserving its registers and budget; the first
    /// reason it does not (`Refused`) leaves the context as it was.
    pub fn plan(
        shape: &CallShape,
        facts: &DirectFacts,
        callee: &Callee,
        context: &mut Context,
    ) -> Result<Self, Refused> {
        admit(shape, facts, callee, context)?;
        let base = context.window_base()?;
        let unfolded = unfold_at(callee, shape, base)?;
        let mut emitter = Emitter {
            callee,
            this: shape.this,
            base,
            aliases: unfolded.aliases.clone(),
            rows: Vec::new(),
        };
        emitter.lay_out(&unfolded)?;
        context.reserve(callee.code.len());
        let proof = callee.stable.map_or_else(
            || Proof::Guard(shape.callee, callee.identity.to_bits()),
            Proof::Held,
        );
        let copies = emitter
            .aliases
            .iter()
            .map(|(home, argument)| (base.offset(home.raw()), *argument))
            .collect();
        Ok(Self {
            shape: *shape,
            proof,
            rows: emitter.rows,
            top: context.top + u32::from(callee.registers),
            copies,
            frame: frame(shape, callee, base),
            feedback: callee.feedback.clone(),
        })
    }
}

/// The callee's body unfolded at the call `shape`, its registers based at `base` (`unfold::unfold`).
fn unfold_at(
    callee: &Callee,
    shape: &CallShape,
    base: Register,
) -> Result<unfold::Unfolded, Refused> {
    let site = unfold::UnfoldSite {
        result: shape.result,
        this: shape.this,
        window: shape.window,
        argc: shape.argc,
        base,
    };
    unfold::unfold(
        unfold::Body {
            code: callee.code,
            registers: callee.registers,
            homes: callee.homes,
            undefined_register: callee.undefined_register,
            allow_empty_return: callee.allow_empty_return,
        },
        site,
    )
    .map_err(Refused::Unfold)
}

