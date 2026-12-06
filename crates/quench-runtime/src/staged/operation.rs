//! The staged operation an instruction denotes: the `Operation` enum, its decode by the catalog
//! decoder for the opcode (`Op::staged`), and its queries over instructions. `staged.rs` re-exports it.

#[cfg(not(stencil_build))]
use super::wasm_jump::WasmJump;
use super::*;

#[path = "operation/variants.rs"]
mod variants;
pub use variants::Operation;

/// Each `Operation` variant as a number, for the dispatchers' compile-time choice of arm (`step_of` and the other
/// `*_of` steps): a caller that knows its variant passes it, and every other arm is dropped before code generation
/// (an `if const` test); `ANY` runs every arm, as the interpreter does.
#[path = "operation/kind.rs"]
pub mod kind;

/// The compare-and-jump row: a jump on the failing comparison of two operands, which `decode_generic`
/// reads as `CompareJump` (`decode_compare`). A tier names the row by this constant.
#[cfg(not(stencil_build))]
pub const COMPARE_JUMP_ROW: u16 = Op::JumpBinaryFalse as u16;

/// The method-call row: a call whose callee is a property of its receiver, through a method site, which
/// `decode_call` reads as a call site (`Invocation::of`, its `method` form). A tier names the row by this constant.
#[cfg(not(stencil_build))]
pub const METHOD_CALL_ROW: u16 = Op::CallMethod as u16;

/// Decoding reads instructions and the opcode catalog, which the stencil build (`quench-bjit`) does
/// not have: a stencil row builds its operation from its holes instead.
#[cfg(not(stencil_build))]
#[path = "operation/decoding.rs"]
mod decoding;

#[cfg(not(stencil_build))]
impl<W, P> Operation<W, P> {
    /// The destination and constant index of an instruction `decode_flow` reads as `LoadConst`,
    /// for a tier that holds its constants in a table of its own (the b-jit's Numbers): the
    /// same decode, with the constant left for the tier to look up.
    #[inline(always)]
    // HAND-WRITTEN [list LoadConst; dispatches per opcode or row]
    // Why: matches the LoadConst opcode by hand to read its register and constant index, deciding the row here.
    // Delete by: decode the row with Operation decode from the instruction (staged/decode.rs), not an opcode test in this helper.
    pub fn decode_constant_load(instruction: WideInstruction) -> Option<(Register, usize)> {
        (instruction.op() == Op::LoadConst)
            .then(|| (instruction.result_register(), instruction.constant_index()))
    }

    /// The record the `Op::Move` arm of `decode_flow` reads as `Move { destination: a, source: b }`:
    /// that arm's inverse, which a tier's rewrite writes a copy with.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_move(a: Register, b: Register) -> WideInstruction {
        let record = WideInstruction::new(Op::Move, a, b, 0, 0);
        debug_assert!(matches!(Operation::<u64, ()>::of(record),
            Some(Operation::Move { destination, source }) if destination == record.result_register() && source == b));
        record
    }

    /// The record the `Op::Jump` arm of `decode_flow` reads as `Jump`, to the PC `target` (the field
    /// the decode leaves to the dispatcher).
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_jump(target: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Jump, 0, 0, 0, target);
        debug_assert!(
            matches!(Operation::<u64, ()>::of(record), Some(Operation::Jump))
                && record.imm() == target
        );
        record
    }

    // HAND-WRITTEN [list Nop]
    // Why: builds the Nop record by hand and asserts that it decodes back to the Nop row.
    // Delete by: an emit projection of the staged Nop row replaces this builder and its decode assertion.
    /// The record the `Op::Nop` arm of `decode_flow` reads as `Nop`: a marker a rewrite leaves or a
    /// slot a residual clears.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    // HAND-WRITTEN [list Nop]
    // Why: repeats the Nop tag for the same record builder, so the record shape is fixed here, not by the row.
    // Delete by: one staged row encoder in staged/decode.rs replaces this record build; this duplicate tag goes with it.
    pub fn encode_nop() -> WideInstruction {
        let record = WideInstruction::new(Op::Nop, 0, 0, 0, 0);
        debug_assert!(matches!(
            Operation::<u64, ()>::of(record),
            Some(Operation::Nop)
        ));
        record
    }

    /// The call operations of `decode`: a call or construction through its forms (`Invocation`),
    /// except `super(...)`, whose arguments the VM gathers (`spread`). Inlined: a call row decodes
    /// its record on every run, which its constant opcode folds only once the decode is in place.
    #[inline(always)]
    // HAND-WRITTEN [list Construct]
    // Why: matches Construct with super calls by hand to route them to the spread path before any call row is built.
    // Delete by: a staged call row query (staged/call.rs) should own the super-call split, not this branch.
    pub fn decode_call(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Self> {
        if instruction.op() == Op::Construct && instruction.is_super_construct() {
            return spread::decode(instruction);
        }
        Some(Self::Call(CallOperation::Site(Invocation::of(
            instruction,
            context,
        )?)))
    }

    /// The plain call record `decode_call` reads as a call site: callee in `b`, result in `a`,
    /// receiver and arguments from `c` as `imm` lays them out.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    // HAND-WRITTEN [list Call]
    // Why: builds the plain Call record by hand and asserts that it decodes as a call site.
    // Delete by: an emit projection of the staged Call row replaces this hand-built record and its assertion.
    pub fn encode_call(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Call, a, b, c, imm);
        debug_assert!(matches!(
            Operation::<u64, ()>::of(record),
            Some(Operation::Call(_))
        ));
        record
    }

    /// The construction record `decode_call` reads, over the operands of an original construction.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    // HAND-WRITTEN [list Construct; dispatches per opcode or row]
    // Why: builds the Construct record by hand and asserts that it decodes as a call or super call.
    // Delete by: an emit projection of the staged Construct row, through staged/call.rs, replaces this builder.
    pub fn encode_construct(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Construct, a, b, c, imm);
        debug_assert!(matches!(
            Operation::<u64, ()>::of(record),
            Some(Operation::Call(_) | Operation::SuperCall { .. })
        ));
        record
    }

    /// Whether an opcode index is the plain call `encode_call` writes: the stop the inliner takes
    /// over once the call site is hot.
    #[inline(always)]
    // HAND-WRITTEN [list Call]
    // Why: tests a raw opcode index against the plain Call opcode to choose the inliner stop point.
    // Delete by: a row query on the staged call row (staged/call.rs) answers the hot stop, so this raw test goes.
    pub const fn is_call_index(opcode: u16) -> bool {
        opcode == Op::Call as u16
    }

    /// The record `decode_get_field` reads as `GetField`: a named read into `a` through the base in
    /// `b`, the lookup in `c` and the atom in `imm`. A record whose `a` carries result flags is one
    /// the decode leaves to the frame, as it leaves any such read.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    // HAND-WRITTEN [list GetField]
    // Why: builds the GetField record by hand and checks its result register against the decoded lookup.
    // Delete by: an emit projection of the staged GetField row replaces this builder and its destination check.
    pub fn encode_get_field(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::GetField, a, b, c, imm);
        debug_assert!(
            record.result_flags() != 0
                || record.field_lookup().is_none()
                || matches!(Operation::<u64, ()>::of(record),
            Some(Operation::GetField { destination, .. }) if destination == record.result_register())
        );
        record
    }

    /// The record the field-store arm of `decode_property` reads as `SetField` of `a` into the
    /// object in `b`, through the lookup in `c` and atom `imm`.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    // HAND-WRITTEN [list SetField]
    // Why: builds the SetField record by hand and checks the store with its own helper.
    // Delete by: an emit projection of the staged SetField row replaces this builder; the store check moves into the row.
    pub fn encode_set_field(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::SetField, a, b, c, imm);
        debug_assert!(Self::stores_field(record, a));
        record
    }

    /// The record the field-store arm of `decode_property` reads as the `SetField` of `a` into the
    /// `this` field named by the site in `c` and atom `imm`: the sink of a fused read.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_set_this_field(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::SetThisField, a, b, c, imm);
        debug_assert!(Self::stores_field(record, a));
        record
    }

    /// Whether `record` decodes as the field store of `value` with the atom and site it holds.
    #[cfg(not(stencil_build))]
    fn stores_field(record: WideInstruction, value: Register) -> bool {
        matches!(Operation::<u64, ()>::of(record), Some(Operation::SetField { value: stored, atom, site, .. })
            if stored == value && atom == record.atom_index() && site == record.cache_site_index())
    }

    /// The record the `Op::LoadCapture` arm of `decode_value` reads as `LoadCapture` into `a` at the
    /// depth and slot `imm` names; a record whose `a` carries result flags the decode leaves to the frame.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_load_capture(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::LoadCapture, a, b, c, imm);
        debug_assert!(
            record.result_flags() != 0
                || matches!(Operation::<u64, ()>::of(record),
            Some(Operation::LoadCapture { destination, depth, slot, .. })
                if destination == record.result_register() && depth == record.capture_depth() && slot == record.capture_slot())
        );
        record
    }
}

#[cfg(not(stencil_build))]
#[path = "operation/field_decoding.rs"]
mod field_decoding;

#[cfg(not(stencil_build))]
#[path = "operation/value_decoding.rs"]
mod value_decoding;

/// The site fact a direct run of the packed step helper needs (`Operation::direct_admission`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DirectAdmission {
    /// A binary operator: its operands are of a seen kind (the site's operand class is not `Any`).
    OperandClass,
    /// An element access: its site met a dense or typed element.
    ElementKinds,
    /// A field access through this cache site: the site is filled.
    FieldCache(u16),
    /// A pure unary query: always.
    Always,
}

/// A checked access of a local binding as its staged row makes it (`Operation::checked_local`): the
/// steps of `LoadLocalChecked`, `StoreLocalChecked` and `InitializeLocal` a tier's fast row over the
/// slot follows, with the row's own miss (the deleted marker) leaving to the interpreter's step.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CheckedLocal {
    /// The read of an initialized binding: a slot holding the deleted marker misses (`read_initialized_local`).
    Read,
    /// The write of the first operand: a declaration's own store (`initializing`) whatever the slot holds,
    /// else only over an initialized binding (`write_initialized_local`).
    Write { initializing: bool },
    /// The opening of the binding's temporal dead zone: the deleted marker written.
    Open,
}

#[path = "operation/rewrites.rs"]
mod rewrites;

// The instruction queries the tiers ask: runtime only, as the stencils decode no instruction.
#[cfg(not(stencil_build))]
impl Operation<u64, ()> {
    /// The operation `instruction` denotes, decoded with no tables (`DecodeContext::EMPTY`): what a
    /// tier asks an instruction's meaning by, where the row's operands need no table.
    pub fn of(instruction: WideInstruction) -> Option<Self> {
        Self::decode(instruction, DecodeContext::EMPTY)
    }

    /// The Number operation `instruction` decodes to, where it denotes one: the row a tier specializes by its
    /// operands' facts (rule 1: domain, overflow) without naming the opcode.
    pub fn number_of(instruction: WideInstruction) -> Option<NumberOperation> {
        match Self::of(instruction)? {
            Self::Number(operation) => Some(operation),
            _ => None,
        }
    }

    /// The lane's own rows (`Decoder::Lane`): a string-case index over the constants the record names, and an
    /// `await` the lane's frame suspends.
    #[inline(always)]
    // HAND-WRITTEN [dispatches per opcode or row]
    // Why: per-opcode match choosing the string case, tier prologue and body entry rows by hand.
    // Delete by: the lane rows in staged/decode.rs should decode these; route through Operation decode, not this match.
    pub fn decode_lane(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::StringCaseIndex => Self::StringCaseIndex {
                destination: instruction.result_register(),
                source: instruction.register_c(),
                start: instruction.imm(),
                count: instruction.element_count(),
            },
            Op::TierPrologue => Self::Prologue {
                function: instruction.imm(),
                parameters: instruction.a(),
            },
            Op::BodyEntry => Self::BodyEntry {
                function: instruction.imm(),
                binds_this: instruction.b() != 0,
            },
            _ => return None,
        })
    }

    #[cfg_attr(not(test), allow(dead_code))]
    /// Whether `instruction` is the named store `SetField` itself (not a store to `this`).
    // HAND-WRITTEN [list SetField]
    // Why: tests the raw SetField opcode to decide whether a record stores a named field.
    // Delete by: a row query on the staged SetField row (staged/property.rs) answers this, not an opcode comparison.
    pub(crate) fn is_set_field(instruction: WideInstruction) -> bool {
        instruction.op() == Op::SetField
    }

    /// Whether `instruction` does nothing: a marker that defines and writes nothing.
    // HAND-WRITTEN [list Nop]
    // Why: tests the raw Nop opcode to decide whether a record does nothing.
    // Delete by: a reads/writes query on the staged row (staged/effects.rs) answers emptiness; this opcode test goes.
    pub fn is_nop(instruction: WideInstruction) -> bool {
        instruction.op() == Op::Nop
    }

    /// Whether `instruction` is a Number binary operation (`NumericBinary`): its operator is the
    /// Number arithmetic, relation or bitwise operation the tier reads from its operands.
    pub(crate) fn is_number_binary(instruction: WideInstruction) -> bool {
        instruction.op().js_denotation() == crate::bytecode::JsDenotation::NumericBinary
    }

    /// Whether `instruction` is a Number unary operation (`NumericUnary`), whose operator the tier
    /// reads from the instruction's unary operator field.
    pub(crate) fn is_number_unary(instruction: WideInstruction) -> bool {
        instruction.op().js_denotation() == crate::bytecode::JsDenotation::NumericUnary
    }

    /// Whether `instruction` is a call through its callee register (`Call`, including the eval
    /// forms that decode to no operation), which an inlined unit plans and admits as a call.
    // HAND-WRITTEN [list Call]
    // Why: tests the raw Call opcode to decide whether a record is a plain call.
    // Delete by: a row query on the staged call row (staged/call.rs) answers this instead of an opcode comparison.
    pub fn is_plain_call(instruction: WideInstruction) -> bool {
        instruction.op() == Op::Call
    }

    /// Whether `instruction` is an ordinary call through its callee register, with a window or a
    /// spread array of arguments (`Call`, `CallArray`).
    pub(crate) fn is_ordinary_call(instruction: WideInstruction) -> bool {
        instruction.op().is_ordinary_call()
    }

    /// Whether `instruction` constructs (`Construct`), with its callee and arguments in registers.
    // HAND-WRITTEN [list Construct]
    // Why: tests the raw Construct opcode to decide whether a record builds an object.
    // Delete by: a row query on the staged Construct row (staged/call.rs) answers this; the opcode comparison goes.
    pub(crate) fn is_construction(instruction: WideInstruction) -> bool {
        instruction.op() == Op::Construct
    }

    /// Whether `instruction` throws: its decoded operation is `Throw`, which leaves at the miss edge.
    pub fn is_throw(instruction: WideInstruction) -> bool {
        matches!(Self::of(instruction), Some(Self::Throw { .. }))
    }

    /// Whether `instruction` yields a value from a generator (`Yield`, a lane row). The interpreter
    /// frame answers no suspension (`Frame::suspend_yield`), so its yield is the general loop's step.
    pub(crate) fn is_yield(instruction: WideInstruction) -> bool {
        matches!(
            Self::decode_lane(instruction),
            Some(Self::Suspend {
                kind: super::Suspension::Yield { .. },
                ..
            })
        )
    }

    /// Whether `instruction` awaits a value (`Await`, a lane row). The interpreter frame answers no
    /// suspension (`Frame::suspend_await`), so an async frame's await is the general loop's step.
    pub(crate) fn is_await(instruction: WideInstruction) -> bool {
        matches!(
            Self::decode_lane(instruction),
            Some(Self::Suspend {
                kind: super::Suspension::Await,
                ..
            })
        )
    }

    /// Whether `instruction` is a named field read (`GetField`), whatever its result flags.
    // HAND-WRITTEN [list GetField]
    // Why: tests the raw GetField opcode to decide whether a record is a named read.
    // Delete by: a reads query on the staged GetField row (staged/effects.rs) replaces this opcode comparison.
    pub fn is_field_read(instruction: WideInstruction) -> bool {
        instruction.op() == Op::GetField
    }

    /// Whether `instruction` is a named field store (`SetField`, `SetThisField`, or a store of a
    /// field of `this`), whatever its operand.
    pub fn is_field_store(instruction: WideInstruction) -> bool {
        instruction.op().is_field_store()
    }

    /// The field cache sites `instruction` reads (`true`) or stores through (`false`), as the
    /// program's field sites name them: a named read's lookup (its site, or the sites of a
    /// nested lookup), and a field store's cache site.
    pub fn field_cache_sites(
        instruction: WideInstruction,
        field_sites: &[crate::bytecode::FieldSite],
    ) -> FieldCacheSites {
        let mut sites = FieldCacheSites::new();
        if Self::is_field_read(instruction) {
            match instruction.field_lookup() {
                Some(FieldLookup::Atom { cache_site, .. }) => sites.push((cache_site, true)),
                Some(FieldLookup::Site(index)) => {
                    if let Some(site) = field_sites.get(index) {
                        let reads = [Some(site.first), site.second].into_iter().flatten();
                        sites.extend(reads.map(|(_, cache)| (cache, true)));
                        sites.extend(site.sink.map(|(_, cache)| (cache, false)));
                    }
                }
                None => {}
            }
        } else if Self::is_field_store(instruction) {
            sites.push((instruction.cache_site_index(), false));
        }
        sites
    }

    /// Whether a unit holds `instruction` by its own rewrite or an exit rather than by renaming
    /// (the catalog's `UNIT_REWRITTEN` trait).
    pub fn is_unit_rewritten(instruction: WideInstruction) -> bool {
        instruction.op().is_unit_rewritten()
    }
}

/// The most cache sites one instruction names: a nested lookup's first and second reads and its sink.
#[cfg(not(stencil_build))]
const MAX_FIELD_CACHE_SITES: usize = 3;
/// The field cache sites of one instruction, each with whether it is read (`true`) or stored through.
#[cfg(not(stencil_build))]
pub type FieldCacheSites = smallvec::SmallVec<[(u16, bool); MAX_FIELD_CACHE_SITES]>;

// Queries the runtime's profile and VM ask of the rows.
#[cfg(not(stencil_build))]
impl Operation<u64, ()> {
    /// The row that completes the activation (`Return`). `decode_flow` decodes it as its fallback arm
    /// (`Self::Return`, `invoke::ret`); the profile's tests name a second physical row by it.
    pub const RETURN_ROW: u16 = Op::Return as u16;
}
