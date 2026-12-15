//! The staged operation an instruction denotes: the `Operation` enum, its decode by the catalog
//! decoder for the opcode (`Op::staged`), and its queries over instructions. `staged.rs` re-exports it.

#[cfg(not(stencil_build))]
use super::wasm_jump::WasmJump;
use super::*;

#[cfg(not(stencil_build))]
const ZERO: u16 = 0;

#[cfg(not(stencil_build))]
#[path = "operation/variants.rs"]
mod variants;
#[cfg(stencil_build)]
mod variants {
    include!(concat!(env!("OUT_DIR"), "/operation_kinds.rs"));
}
pub use variants::Operation;

/// The 73 variants that are neither in `plain_operation_arms!` nor in `operation_extra_arms!`. Each match that uses
/// these lists names its own remaining variants beside them, so a new variant fails to compile in each match until
/// it is placed.
macro_rules! operation_core_arms {
    () => {
        Operation::LoadConst { .. } | Operation::StoreLocalPlain { .. } |
        Operation::StoreLocalChecked { .. } | Operation::InitializeLocal { .. } |
        Operation::Jump { .. } | Operation::JumpIf { .. } | Operation::CountedLoop(_) |
        Operation::LoadThis { .. } | Operation::LoadCallee { .. } | Operation::Number { .. } |
        Operation::RequireObjectCoercible { .. } | Operation::TypeofTest { .. } |
        Operation::TypeofString { .. } | Operation::IndexWrite { .. } | Operation::AddSite { .. } |
        Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
        Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
        Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
        Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
        Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
        Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
        Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
        Operation::GuardStores { .. } | Operation::BackEdge { .. } |
        Operation::IndexSetHelper { .. } | Operation::Void { .. } | Operation::Unary { .. } |
        Operation::PropertyKey { .. } | Operation::Equality { .. } |
        Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
        Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
        Operation::CloneEnv { .. } | Operation::SetFunctionName { .. } |
        Operation::GlobalWrite { .. } | Operation::GlobalLexicalLoad { .. } |
        Operation::GlobalLexicalStore { .. } | Operation::Protocol { .. } |
        Operation::ForInNext { .. } | Operation::EnumeratedGet { .. } |
        Operation::FieldStoreMiss { .. } | Operation::IteratorCleanupPush { .. } |
        Operation::IteratorCleanupPop { .. } | Operation::StringCaseIndex { .. } |
        Operation::Suspend { .. } | Operation::StoreField { .. } | Operation::FieldGetHost { .. } |
        Operation::FieldAdd { .. } | Operation::Delete { .. } | Operation::IndexGetHost { .. } |
        Operation::Call { .. } | Operation::SpreadCall { .. } | Operation::SuperCall { .. } |
        Operation::Return { .. } | Operation::Throw { .. } | Operation::ElementReadOperand { .. } |
        Operation::IncDecLocal { .. } | Operation::LoadCapture { .. } |
        Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
        Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmState { .. } |
        Operation::WasmAccess { .. } | Operation::WasmVector { .. }
    };
}

/// The 77 variants that the dispatch matches leave to their fallback arm: `operation_core_arms!` and the four
/// register and local reads (`Nop`, `Move`, and the plain and checked local loads).
macro_rules! plain_operation_arms {
    () => {
        operation_core_arms!() | Operation::Move { .. } | Operation::LoadLocalPlain { .. } |
        Operation::LoadLocalChecked { .. } | Operation::Nop { .. }
    };
}

/// The fourteen variants `plain_operation_arms!` does not name.
macro_rules! operation_extra_arms {
    () => {
        Operation::RequireIteratorResult { .. } | Operation::LogicalNot { .. } |
        Operation::TypeofIndex { .. } | Operation::LoadName { .. } | Operation::Binary { .. } |
        Operation::GlobalTypeof { .. } | Operation::GetField { .. } | Operation::SetField { .. } |
        Operation::ElementRead { .. } | Operation::ElementWrite { .. } |
        Operation::WasmJump { .. } | Operation::BranchTable { .. } | Operation::Prologue { .. } |
        Operation::BodyEntry { .. }
    };
}

/// Every `Operation` variant as one or-pattern: the fallback arm of each decision on an operation. Explicit arms
/// come first and the fallback names every variant, so a new variant fails to compile at each decision until it
/// is routed there.
macro_rules! operation_variants {
    () => {
        plain_operation_arms!() | operation_extra_arms!()
    };
}

/// Each `Operation` variant as a number, for the dispatchers' compile-time choice of arm (`step_of` and the other
/// `*_of` steps): a caller that knows its variant passes it, and every other arm is dropped before code generation
/// (an `if const` test); `ANY` runs every arm, as the interpreter does.
#[path = "operation/kind.rs"]
pub mod kind;

/// The compare-and-jump row: a jump on the failing comparison of two operands, which `decode_generic`
/// reads as `CompareJump` (`decode_compare`). A tier names the row by this constant.
#[cfg(not(stencil_build))]

/// The method-call row: a call whose callee is a property of its receiver, through a method site, which
/// `decode_call` reads as a call site (`Invocation::of`, its `method` form). A tier names the row by this constant.
#[cfg(not(stencil_build))]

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
    pub fn decode_constant_load(instruction: WideInstruction) -> Option<(Register, usize)> {
        super::loads_constant(instruction.op())
            .then(|| (instruction.result_register(), instruction.constant_index()))
    }

    #[cfg(not(stencil_build))]
    /// The lane's own rows (`Decoder::Lane`): a string-case index over the constants the record names, and the
    /// tier prologue and body entry records.
    #[inline(always)]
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

    /// The record the `Op::Move` arm of `decode_flow` reads as `Move { destination: a, source: b }`:
    /// that arm's inverse, which a tier's rewrite writes a copy with.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_move(a: Register, b: Register) -> WideInstruction {
        let record = WideInstruction::new(Op::Move, a.raw(), b.raw(), ZERO, 0);
        debug_assert!(Operation::<u64, ()>::of(record)
            .and_then(Operation::as_move)
            .is_some_and(|m| m.destination == record.result_register() && m.source == b));
        record
    }

    /// The record the `Op::Jump` arm of `decode_flow` reads as `Jump`, to the PC `target` (the field
    /// the decode leaves to the dispatcher).
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_jump(target: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Jump, ZERO, ZERO, ZERO, target);
        debug_assert!(
            Operation::<u64, ()>::of(record).and_then(Operation::as_jump).is_some()
                && record.imm() == target
        );
        record
    }

    /// The record the `Op::Nop` arm of `decode_flow` reads as `Nop`: a marker a rewrite leaves or a
    /// slot a residual clears.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_nop() -> WideInstruction {
        let record = WideInstruction::new(Op::Nop, ZERO, ZERO, ZERO, 0);
        debug_assert!(Operation::<u64, ()>::of(record).and_then(Operation::as_nop).is_some());
        record
    }

    /// The call operations of `decode`: a call or construction through its forms (`Invocation`),
    /// except `super(...)`, whose arguments the VM gathers (`spread`). Inlined: a call row decodes
    /// its record on every run, which its constant opcode folds only once the decode is in place.
    #[inline(always)]
    pub fn decode_call(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Self> {
        if super::constructs(instruction.op()) && instruction.is_super_construct() {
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
    pub fn encode_call(a: Register, b: Register, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Call, a.raw(), b.raw(), c, imm);
        debug_assert!(Operation::<u64, ()>::of(record).and_then(Operation::as_call).is_some());
        record
    }

    /// The construction record `decode_call` reads, over the operands of an original construction.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_construct(a: Register, b: Register, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::Construct, a.raw(), b.raw(), c, imm);
        debug_assert!(Operation::<u64, ()>::of(record)
            .is_some_and(|op| op.as_call().is_some() || op.as_super_call().is_some()));
        record
    }

    /// Whether an opcode index is the plain call `encode_call` writes: the stop the inliner takes
    /// over once the call site is hot.
    #[inline]
    pub const fn is_call_index(opcode: u16) -> bool {
        opcode == crate::bytecode::index::CALL
    }

    /// The record `decode_get_field` reads as `GetField`: a named read into `a` through the base in
    /// `b`, the lookup in `c` and the atom in `imm`. A record whose `a` carries result flags is one
    /// the decode leaves to the frame, as it leaves any such read.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_get_field(a: Register, b: Register, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::GetField, a.raw(), b.raw(), c, imm);
        debug_assert!(
            record.result_flags() != 0
                || record.field_lookup().is_none()
                || Operation::<u64, ()>::of(record)
                    .and_then(Operation::as_get_field)
                    .is_some_and(|g| g.destination == record.result_register())
        );
        record
    }

    /// The record the field-store arm of `decode_property` reads as `SetField` of `a` into the
    /// object in `b`, through the lookup in `c` and atom `imm`.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_set_field(a: Register, b: Register, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::SetField, a.raw(), b.raw(), c, imm);
        debug_assert!(Self::stores_field(record, a));
        record
    }

    /// The record the field-store arm of `decode_property` reads as the `SetField` of `a` into the
    /// `this` field named by the site in `c` and atom `imm`: the sink of a fused read.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_set_this_field(a: Register, b: Register, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::SetThisField, a.raw(), b.raw(), c, imm);
        debug_assert!(Self::stores_field(record, a));
        record
    }

    /// Whether `record` decodes as the field store of `value` with the atom and site it holds.
    #[cfg(not(stencil_build))]
    fn stores_field(record: WideInstruction, value: Register) -> bool {
        Operation::<u64, ()>::of(record)
            .and_then(Operation::as_set_field)
            .is_some_and(|s| s.value == value
                && s.atom == record.atom_index()
                && s.site == record.cache_site_index())
    }

    /// The record the `Op::LoadCapture` arm of `decode_value` reads as `LoadCapture` into `a` at the
    /// depth and slot `imm` names; a record whose `a` carries result flags the decode leaves to the frame.
    #[cfg(not(stencil_build))]
    #[inline(always)]
    pub fn encode_load_capture(a: Register, b: u16, c: u16, imm: u32) -> WideInstruction {
        let record = WideInstruction::new(Op::LoadCapture, a.raw(), b, c, imm);
        debug_assert!(
            record.result_flags() != 0
                || Operation::<u64, ()>::of(record)
                    .and_then(Operation::as_load_capture)
                    .is_some_and(|l| l.destination == record.result_register()
                        && l.depth == record.capture_depth()
                        && l.slot == record.capture_slot())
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
            Self::Move { .. } | Self::LoadConst { .. } | Self::LoadLocalPlain { .. } |
            Self::StoreLocalPlain { .. } | Self::LoadLocalChecked { .. } |
            Self::StoreLocalChecked { .. } | Self::InitializeLocal { .. } | Self::Jump { .. } | Self::CountedLoop(_) |
            Self::JumpIf { .. } | Self::LoadThis { .. } | Self::LoadCallee { .. } |
            Self::RequireObjectCoercible { .. } | Self::RequireIteratorResult { .. } |
            Self::LogicalNot { .. } | Self::TypeofIndex { .. } | Self::TypeofTest { .. } |
            Self::TypeofString { .. } | Self::IndexWrite { .. } | Self::AddSite { .. } |
            Self::InstanceOf { .. } | Self::DirectArray { .. } |
            Self::ArrayLength { .. } | Self::TypedLength { .. } | Self::ArrayAppend { .. } |
            Self::Allocate { .. } | Self::SuperConstArrayObject2 { .. } |
            Self::DefineElement { .. } | Self::Safepoint { .. } | Self::GuardIdentity { .. } |
            Self::GuardRealm { .. } | Self::GuardDeclared { .. } | Self::GuardPrototype { .. } |
            Self::GuardShape { .. } | Self::GuardStores { .. } | Self::BackEdge { .. } |
            Self::IndexSetHelper { .. } | Self::LoadName { .. } | Self::Void { .. } |
            Self::Unary { .. } | Self::PropertyKey { .. } | Self::Equality { .. } |
            Self::Binary { .. } | Self::LoadEnvLocal { .. } | Self::StoreEnvLocal { .. } |
            Self::ArgumentsLength { .. } | Self::ArgumentGet { .. } | Self::CloneEnv { .. } |
            Self::GlobalTypeof { .. } | Self::SetFunctionName { .. } | Self::GlobalWrite { .. } |
            Self::GlobalLexicalLoad { .. } | Self::GlobalLexicalStore { .. } |
            Self::Protocol { .. } | Self::ForInNext { .. } | Self::EnumeratedGet { .. } |
            Self::FieldStoreMiss { .. } | Self::IteratorCleanupPush { .. } |
            Self::IteratorCleanupPop { .. } | Self::StringCaseIndex { .. } |
            Self::Suspend { .. } | Self::Nop { .. } | Self::GetField { .. } |
            Self::SetField { .. } | Self::StoreField { .. } | Self::FieldGetHost { .. } |
            Self::FieldAdd { .. } | Self::Delete { .. } | Self::IndexGetHost { .. } |
            Self::Call { .. } | Self::SpreadCall { .. } | Self::SuperCall { .. } |
            Self::Return { .. } | Self::Throw { .. } | Self::ElementRead { .. } |
            Self::ElementReadOperand { .. } | Self::IncDecLocal { .. } |
            Self::ElementWrite { .. } | Self::LoadCapture { .. } | Self::StoreCapture { .. } |
            Self::CompareJump { .. } | Self::WasmFloat { .. } | Self::WasmInt { .. } |
            Self::WasmJump { .. } | Self::BranchTable { .. } | Self::WasmState { .. } |
            Self::WasmAccess { .. } | Self::WasmVector { .. } | Self::Prologue { .. } |
            Self::BodyEntry { .. } => None,
        }
    }

    /// Whether `instruction` is a call through its callee register (`Call`, including the eval
    /// forms that decode to no operation), which an inlined unit plans and admits as a call.
    pub fn is_plain_call(instruction: WideInstruction) -> bool {
        super::calls(instruction.op())
    }

    /// Whether `instruction` constructs (`Construct`), with its callee and arguments in registers.
    pub(crate) fn is_construction(instruction: WideInstruction) -> bool {
        super::constructs(instruction.op())
    }

    /// Whether `instruction` throws: its decoded operation is `Throw`, which leaves at the miss edge.
    pub fn is_throw(instruction: WideInstruction) -> bool {
        matches!(Self::of(instruction), Some(Self::Throw { .. }))
    }

    /// Whether `instruction` is a named field read (`GetField`), whatever its result flags.
    pub fn is_field_read(instruction: WideInstruction) -> bool {
        super::reads_named_field(instruction.op())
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
