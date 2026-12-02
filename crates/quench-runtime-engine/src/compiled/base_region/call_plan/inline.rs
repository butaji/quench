//! Stitch-inlining: at a direct-cell call whose callee is monomorphic and small
//! (`tier_policy::Stitch`), the stitcher splices the callee's rows into the caller in place of the
//! call chain (`function::cover`, `stitch::stitch`).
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
use super::{CallShape, Choice, DirectFacts, choose};
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_bjit::numeric::Kind;
use quench_runtime::bytecode::unfold;
use quench_runtime::bytecode::{
    Class, FieldBase, FieldLookup, REGISTER_MASK, Register, WideInstruction,
};
use quench_runtime::compile::liveness::RegisterMasks;
use quench_runtime::tier_surface::GlobalFact;
use quench_runtime::value::Value;

/// A callee the stitcher may inline, as its function and the call site's records show it.
pub(crate) struct Callee<'f> {
    pub(crate) function: u32,
    pub(crate) identity: Value,
    pub(crate) code: &'f [WideInstruction],
    pub(crate) registers: u16,
    /// Each parameter an argument passes to, as (argument index, home register).
    pub(crate) homes: &'f [(u16, Register)],
    /// The callee's constant table's Numbers.
    pub(crate) numbers: Numbers<'f>,
    /// The callee's other immediate constants its loads name, by pool index (`InlineBody::values`).
    pub(crate) values: &'f std::collections::BTreeMap<usize, Value>,
    /// The callee's live registers before each instruction (`compile::liveness`).
    pub(crate) live: &'f RegisterMasks,
    /// The Stable fact the callee register's by-name read took: the global cell holding `identity`.
    pub(crate) stable: Option<GlobalFact>,
    /// The address and length of the closure's own capture slots (its environment's dense run), which
    /// the site's proof fixes with `identity`: a depth-0 capture read is a read of one slot's address.
    pub(crate) captures: (usize, usize),
}

/// The activations around a call being planned, and what is left of the stitch's budget.
#[derive(Clone)]
pub(crate) struct Context {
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

impl Context {
    /// The context of `caller`, which has `registers` registers.
    pub(crate) fn root(caller: u32, registers: u16, policy: &'static Stitch) -> Self {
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
    pub(crate) fn above(&mut self, register: Register) {
        self.top = self.top.max(u32::from(register) + 1);
    }

    fn reserve(&mut self, bytecodes: usize) {
        self.budget -= bytecodes;
    }
}

/// Why a call keeps its call chain.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Refused {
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
    /// The registers of the window pass the policy's window or do not fit an instruction.
    Registers,
    /// A parameter takes an argument the call does not pass: it would read `undefined`.
    Arguments,
    /// A register that is no parameter is read before the callee writes it: the window holds
    /// no initial value for it.
    Uninitialized,
    /// The callee reads `this` where the call does not bind it to the call's receiver: an arrow (its
    /// lexical `this`), or a sloppy callee (an `undefined` receiver is the global object).
    Receiver,
    /// An opcode class outside the stitch's set.
    Opcode(Class),
    /// The instruction at this callee pc takes no row.
    Row(u32),
}

/// What proves a call runs the function its site was stitched for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Proof {
    /// The global cell holding it, which a change of retires the code.
    Held(GlobalFact),
    /// The callee register holds exactly this word, tested at the call.
    Guard(Register, u64),
}

/// A row of an inlined site.
pub(crate) struct SiteRow {
    pub(crate) decoded: Decoded,
    /// The callee instruction the row is part of; `None` for the copy of an argument, which
    /// runs before the callee's first instruction.
    pub(crate) pc: Option<u32>,
    /// The registers the interpreter resumed in the callee at this row would read before writing,
    /// renamed into the caller's registers and the window.
    pub(crate) live: Vec<Register>,
}

/// A call planned as its callee's rows, each over registers of the caller or its window.
pub(crate) struct InlineSite {
    pub(crate) shape: CallShape,
    pub(crate) proof: Proof,
    pub(crate) rows: Vec<SiteRow>,
    /// The first register above the callee's window.
    pub(crate) top: u32,
    /// The (parameter register, argument register) copies a leave inside the callee runs first:
    /// each parameter the callee never writes is read from its argument register, where the
    /// interpreter's activation expects it in its own.
    pub(crate) copies: Vec<(Register, Register)>,
    /// The call as the method's inlined frame, which a leave inside the callee recovers
    /// (`Vm::body_inlined_activation_in_lane`).
    pub(crate) frame: InlinedCall,
}

/// The first reason `callee` does not inline at `shape`.
fn admit(
    shape: &CallShape,
    facts: &DirectFacts,
    callee: &Callee,
    context: &Context,
) -> Result<(), Refused> {
    let early = early_refusals(shape, facts, callee, context);
    let late = late_refusals(shape, facts, callee, context);
    if let Some((_, why)) = early.into_iter().chain(late).find(|(refused, _)| *refused) {
        return Err(why);
    }
    // The opcode a callee body may hold: the numeric rows of the stencil library, its jumps (the
    // site's own rows), and the `Return` that becomes a move and a jump to the continuation.
    // A receiver read is a move of the call's `this` or a site read on it (`Emitter::receiver_row`).
    match callee.code.iter().find(|instruction| {
        !crate::compiled::meaning_compiled::stitchable(**instruction)
            && !reads_plain_receiver(**instruction)
            && !stores_plain_receiver(**instruction)
            && !reads_plain_field(**instruction)
            && !reads_plain_element(**instruction)
    }) {
        Some(instruction) => Err(Refused::Opcode(instruction.op().class())),
        None => Ok(()),
    }
}

/// The refusals of a call's shape, facts and callee that concern the call's policy and the callee's size and chain,
/// in the order `admit` takes them.
fn early_refusals(
    shape: &CallShape,
    facts: &DirectFacts,
    callee: &Callee,
    context: &Context,
) -> [(bool, Refused); 6] {
    let policy = context.policy;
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
    ]
}

/// The refusals of a call's registers, arguments, initialization and receiver, in the order `admit` takes them.
fn late_refusals(
    shape: &CallShape,
    facts: &DirectFacts,
    callee: &Callee,
    context: &Context,
) -> [(bool, Refused); 4] {
    let window = context.top + u32::from(callee.registers);
    [
        (window > context.limit, Refused::Registers),
        (
            callee
                .homes
                .iter()
                .any(|(argument, _)| *argument >= shape.argc),
            Refused::Arguments,
        ),
        (
            (0..callee.registers).any(|register| {
                callee.live.is_live(0, register)
                    && callee.homes.iter().all(|(_, home)| *home != register)
            }),
            Refused::Uninitialized,
        ),
        (
            (facts.lexical || facts.global_this.is_some())
                && callee
                    .code
                    .iter()
                    .any(|instruction| reads_receiver(*instruction)),
            Refused::Receiver,
        ),
    ]
}

/// Whether `instruction` reads the callee's `this`: a `LoadThis`, or a field read whose base is `this`.
fn reads_receiver(instruction: WideInstruction) -> bool {
    crate::compiled::meaning_compiled::is_load_this(instruction)
        || (crate::compiled::meaning_compiled::is_get_field(instruction)
            && instruction.b() == FieldBase::THIS.0)
}

/// Whether `instruction` is a plain element read of a register (`a[i]`), not returning: the emitter makes it the dense element
/// row with no entry view (`Heap::Index`), which leaves where the base is no dense array or the index is out of its run.
// HAND-WRITTEN [Operation ElementRead]
// Why: matches the ElementRead Operation by hand to decide the plain dense read can inline.
// Delete by: a query on the staged element row (staged/element_rows.rs) should answer this, replacing the decode match here.
fn reads_plain_element(instruction: WideInstruction) -> bool {
    instruction.result_flags() == 0
        && !instruction.returns_from_frame()
        && matches!(
            crate::compiled::decoded_completed(instruction),
            Some(quench_runtime::staged::Operation::ElementRead { .. })
        )
        && instruction.operand_b().register_index().is_some()
}

/// Whether `instruction` is a plain named field read of a register (`next.link`), not returning: the emitter makes it the
/// site read with no facts (`Emitter::receiver_row`), which leaves where the cache entry does not answer.
fn reads_plain_field(instruction: WideInstruction) -> bool {
    crate::compiled::meaning_compiled::is_get_field(instruction)
        && instruction.result_flags() == 0
        && matches!(instruction.field_lookup(), Some(FieldLookup::Atom { .. }))
}

/// Whether `instruction` is a named field store (`this.f = x`, `o.f = x`), not returning: the emitter makes it a site store on
/// the call's receiver or the renamed object register.
// HAND-WRITTEN [Operation SetField]
// Why: matches the SetField Operation by hand to decide the call's receiver store is plain and not returning.
// Delete by: a store query on the staged row (staged/effects.rs) should answer this, so the Operation match is removed.
fn stores_plain_receiver(instruction: WideInstruction) -> bool {
    instruction.result_flags() == 0
        && !instruction.returns_from_frame()
        && matches!(
            crate::compiled::decoded(instruction),
            Some(quench_runtime::staged::Operation::SetField { .. })
        )
}

/// Whether `instruction` is a receiver read the emitter takes as it is: a `LoadThis`, or a field read through
/// `this` of a named atom, neither returning (`Emitter::receiver_row`).
fn reads_plain_receiver(instruction: WideInstruction) -> bool {
    reads_receiver(instruction)
        && instruction.result_flags() == 0
        && (crate::compiled::meaning_compiled::is_load_this(instruction)
            || matches!(instruction.field_lookup(), Some(FieldLookup::Atom { .. })))
}

/// The tagged word of Number `value` as a constant operand: an int32 word where it is one (not `-0`), else a double.
fn number_word(value: f64) -> Value {
    let int = value as i32;
    if f64::from(int) == value && !(value == 0.0 && value.is_sign_negative()) {
        Value::integer(int)
    } else {
        Value::number(value)
    }
}

/// Whether `row` reads the register it writes.
fn rereads(row: &Decoded) -> bool {
    [row.a, row.b]
        .into_iter()
        .flatten()
        .filter_map(register_of)
        .any(|register| Some(register) == row.dst)
}

/// The callee unfolded at the site (`quench_runtime::bytecode::unfold`), its instructions laid out as the site's rows:
/// one row per unfolded instruction, so the unfolding's local jump targets are the rows'.
struct Emitter<'a> {
    callee: &'a Callee<'a>,
    base: Register,
    /// Each parameter register the callee never writes, with the argument register it reads.
    aliases: Vec<(Register, Register)>,
    rows: Vec<SiteRow>,
}

impl Emitter<'_> {
    fn register(&self, register: Register) -> Register {
        self.aliases
            .iter()
            .find(|(home, _)| *home == register)
            .map_or(self.base + register, |(_, argument)| *argument)
    }

    /// The callee's live registers before `pc`, renamed, and `value` where a row reads one the
    /// instruction at `pc` defines.
    fn live_at(&self, pc: u32, value: Option<Register>) -> Vec<Register> {
        let live = (0..self.callee.registers)
            .filter(|register| self.callee.live.is_live(pc as usize, *register));
        live.map(|register| self.register(register))
            .chain(value)
            .collect()
    }

    /// A depth-0 capture read of the closure's own environment: the slot's address, which the closure's
    /// identity fixes (`Heap::CalleeCapture`). A slot past the run is the interpreter's.
    // HAND-WRITTEN [Operation LoadCapture]
    // Why: builds the callee capture Decoded by matching the LoadCapture Operation and the slot bounds itself.
    // Delete by: an edge fact for the callee's captures minted at publish should replace the bounds check, and the staged row decodes the read.
    fn capture_row(&self, instruction: WideInstruction) -> Option<Decoded> {
        let (values, len) = self.callee.captures;
        let slot = usize::from(instruction.capture_slot());
        let capture = matches!(
            crate::compiled::decoded_completed(instruction),
            Some(quench_runtime::staged::Operation::LoadCapture { .. })
        );
        (capture && instruction.capture_depth() == 0 && values != 0 && slot < len).then(|| {
            Decoded {
                hole: (values + slot * std::mem::size_of::<Value>()) as u64,
                ..Decoded::heap(
                    Heap::CalleeCapture,
                    Some(instruction.result_register()),
                    None,
                    None,
                )
            }
        })
    }

    /// A dense element read through a register (`reads_plain_element`), its index a register or a Number constant.
    fn element_row(&self, renamed: WideInstruction) -> Option<Decoded> {
        if !reads_plain_element(renamed) {
            return None;
        }
        let base = renamed.operand_b().register_index()?;
        let index = match renamed.operand_c().register_index() {
            Some(register) => Source::Register(register),
            None => {
                let operand = renamed.operand_c();
                let at = (operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant))
                    .then_some(operand.payload())?;
                Source::Constant(number_word((self.callee.numbers)(usize::from(at))?).to_bits())
            }
        };
        Some(Decoded::heap(
            Heap::Index,
            Some(renamed.result_register()),
            Some(Source::Register(base)),
            Some(index),
        ))
    }

    /// A loose test of a register against `null` or `undefined` that jumps where it fails (`x == null`, `x != null`): the
    /// nullish jump row, as a function's own does (`decode::test_row`).
    fn nullish_row(&self, renamed: WideInstruction) -> Option<Decoded> {
        if !crate::compiled::meaning_compiled::is_jump_binary_false(renamed) {
            return None;
        }
        let nullish = |operand: quench_runtime::bytecode::Operand| {
            (operand.kind() == Some(quench_runtime::bytecode::OperandKind::Constant))
                .then(|| {
                    self.callee
                        .values
                        .get(&usize::from(operand.payload()))
                        .copied()
                })
                .flatten()
                .filter(|value| value.is_null() || value.is_undefined())
        };
        let (left, right) = (renamed.operand_b(), renamed.operand_c());
        let source = nullish(right)
            .and(left.register_index())
            .or_else(|| nullish(left).and(right.register_index()))?;
        let (strict, negated) =
            quench_runtime::vm::operations::equality_operator(renamed.binary_operator_field())?;
        let kind = if negated {
            Kind::NullishNe
        } else {
            Kind::NullishEq
        };
        (!strict).then(|| {
            Decoded::number(
                kind,
                None,
                Some(Source::Register(source)),
                None,
                Some(renamed.jump_target()),
            )
        })
    }

    /// A load of an immediate constant that is no Number (`null`, `undefined`, a boolean): a move of its word.
    fn value_row(&self, renamed: WideInstruction) -> Option<Decoded> {
        let (destination, index) =
            quench_runtime::staged::Operation::<(), ()>::decode_constant_load(renamed)?;
        let value = *self.callee.values.get(&index)?;
        (renamed.result_flags() == 0).then(|| {
            Decoded::number(
                Kind::Move,
                Some(destination),
                Some(Source::Value(value.to_bits())),
                None,
                None,
            )
        })
    }

    /// A relation or an equality as its value (`(s & 4) !== 0`): the staged row over a register left operand and a
    /// register or Number-constant right one, its miss the leave at the callee's instruction (`Step::Guard`), which the
    /// interpreter resumes in the materialized frame. No helper runs behind it, so it names no caller record.
    // HAND-WRITTEN [Meaning Binary]
    // Why: checks the Binary meaning and builds the guarded compare row by hand, choosing the staged binary code itself.
    // Delete by: a compare row minted by the staged decode (staged/compare.rs) should replace this hand-built Guard row.
    fn compare_row(&self, renamed: WideInstruction) -> Option<Decoded> {
        if !quench_runtime::staged::meaning::means(
            renamed,
            quench_runtime::staged::meaning::Meaning::Binary,
        ) || renamed.result_flags() != 0
        {
            return None;
        }
        let code = super::super::decode::staged_binary(renamed.binary_operator())?;
        let left = renamed.operand_b().register_index()?;
        let right = match renamed.operand_c().register_index() {
            Some(register) => Source::Register(register),
            None => {
                let operand = renamed.operand_c();
                let index = (operand.kind()
                    == Some(quench_runtime::bytecode::OperandKind::Constant))
                .then_some(operand.payload())?;
                Source::Constant(number_word((self.callee.numbers)(usize::from(index))?).to_bits())
            }
        };
        let fast = Heap::Staged(code);
        Some(Decoded {
            a: Some(Source::Register(left)),
            b: Some(right),
            ..Decoded::step(
                super::super::steps::Step::Guard(fast),
                Some(renamed.result_register()),
            )
        })
    }

    /// A plain named field read through a register (a `this` base the unfolding made the receiver register): the site
    /// read with no facts. A nested field lookup names the program's sites, which an inlined callee does not carry.
    fn field_row(&self, instruction: WideInstruction) -> Option<Decoded> {
        if instruction.result_flags() != 0
            || !crate::compiled::meaning_compiled::is_get_field(instruction)
        {
            return None;
        }
        match instruction.field_lookup()? {
            FieldLookup::Atom {
                base, cache_site, ..
            } => Some(site_read_row(
                base.register_index()?,
                cache_site,
                instruction.result_register(),
            )),
            FieldLookup::Site(_) => None,
        }
    }

    /// The row of the unfolded `instruction` from callee `pc`.
    fn row(&self, pc: u32, instruction: WideInstruction) -> Result<Decoded, Refused> {
        if stores_plain_receiver(instruction) {
            let object = instruction.field_store_register().ok_or(Refused::Row(pc))?;
            return Ok(site_store_row(
                object,
                instruction.cache_site_index(),
                instruction.atom_index(),
                instruction.register_a(),
            ));
        }
        let row = numeric_row(self.callee.numbers, instruction)
            .flatten()
            .or_else(|| self.capture_row(instruction))
            .or_else(|| self.field_row(instruction))
            .or_else(|| self.compare_row(instruction))
            .or_else(|| self.value_row(instruction))
            .or_else(|| self.nullish_row(instruction))
            .or_else(|| self.element_row(instruction))
            .ok_or(Refused::Row(pc))?;
        // A row behind which a step helper runs names its record by the running function's PC
        // (`Layout::record`), which an inlined callee's instruction has none of: the helper would make
        // whatever instruction of the caller sits at the row's index (a `p === 0` callee reset the
        // caller's counter, or spun its loop). Such a callee keeps its call.
        if row.step.is_some_and(|step| step.runs_helper()) {
            return Err(Refused::Row(pc));
        }
        Ok(row)
    }
    /// Lays out `unfolded`: a parameter copy runs before the callee with only the copies so far live; a completion's move
    /// reads the value its instruction defined, live with the rest.
    // HAND-WRITTEN [op Return; dispatches per opcode or row]
    // Why: decides the Return op and call completion by hand while laying out the unfolded body, one instruction at a time.
    // Delete by: the completion fact should come from a return query on the staged row (staged/control.rs), not an opcode comparison here.
    fn lay_out(&mut self, unfolded: &unfold::Unfolded) -> Result<(), Refused> {
        let mut copied = Vec::new();
        for (index, (instruction, origin)) in unfolded.code.iter().zip(&unfolded.origin).enumerate()
        {
            let Some(pc) = *origin else {
                self.push_copy(instruction, &mut copied);
                continue;
            };
            let source = self.callee.code[pc as usize];
            let first = index == 0 || unfolded.origin[index - 1] != Some(pc);
            let returning = unfold::returns_result(source);
            let completes =
                source.op() == quench_runtime::bytecode::Op::Return || (returning && !first);
            let decoded = self.row(pc, *instruction)?;
            // A leave between the computation and the return resumes at the instruction, which a row
            // reading what it wrote would apply twice.
            if returning && first && rereads(&decoded) {
                return Err(Refused::Row(pc));
            }
            let value = (completes && decoded.kind == Kind::Move)
                .then(|| decoded.a.and_then(register_of))
                .flatten();
            let live = self.live_at(pc, value);
            self.rows.push(SiteRow {
                decoded,
                pc: Some(pc),
                live,
            });
        }
        Ok(())
    }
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
    pub(crate) fn plan(
        shape: &CallShape,
        facts: &DirectFacts,
        callee: &Callee,
        context: &mut Context,
    ) -> Result<Self, Refused> {
        admit(shape, facts, callee, context)?;
        let base = Register::try_from(context.top).map_err(|_| Refused::Registers)?;
        let unfolded = unfold_at(callee, shape, base)?;
        let mut emitter = Emitter {
            callee,
            base,
            aliases: unfolded.aliases.clone(),
            rows: Vec::new(),
        };
        emitter.lay_out(&unfolded)?;
        context.reserve(callee.code.len());
        let proof = callee.stable.map_or(
            Proof::Guard(shape.callee, callee.identity.to_bits()),
            Proof::Held,
        );
        let copies = emitter
            .aliases
            .iter()
            .map(|(home, argument)| (base + *home, *argument))
            .collect();
        Ok(Self {
            shape: *shape,
            proof,
            rows: emitter.rows,
            top: context.top + u32::from(callee.registers),
            copies,
            frame: frame(shape, callee, base),
        })
    }
}

/// The callee's body unfolded at the call `shape`, its registers based at `base` (`unfold::unfold`).
fn unfold_at(
    callee: &Callee,
    shape: &CallShape,
    base: Register,
) -> Result<unfold::Unfolded, Refused> {
    let site = unfold::Site {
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
        },
        site,
    )
    .map_err(Refused::from)
}

impl From<unfold::Refused> for Refused {
    fn from(refused: unfold::Refused) -> Self {
        match refused {
            unfold::Refused::Arguments => Refused::Arguments,
            unfold::Refused::Uninitialized => Refused::Uninitialized,
            unfold::Refused::Registers => Refused::Registers,
            unfold::Refused::Row(pc) => Refused::Row(pc),
        }
    }
}

#[cfg(test)]
mod tests;
