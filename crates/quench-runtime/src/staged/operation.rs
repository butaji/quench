//! The staged operation an instruction denotes: the `Operation` enum, its decode by the catalog
//! decoder for the opcode (`Op::staged`), and its queries over instructions. `staged.rs` re-exports it.

use super::wasm_jump::WasmJump;
use super::*;

const ZERO: u16 = 0;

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
            Self::StoreLocalChecked { .. } | Self::InitializeLocal { .. } | Self::Jump { .. } |
            Self::JumpIf { .. } | Self::CountedLoop { .. } | Self::LoadThis { .. } |
            Self::LoadCallee { .. } |
            Self::RequireObjectCoercible { .. } | Self::RequireIteratorResult { .. } |
            Self::LogicalNot { .. } | Self::TypeofIndex { .. } | Self::TypeofTest { .. } |
            Self::TypeofString { .. } | Self::IndexWrite { .. } | Self::AddSite { .. } |
            Self::NamingSite { .. } | Self::InstanceOf { .. } | Self::DirectArray { .. } |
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

#[cfg(not(stencil_build))]
impl<W, P> Operation<W, P> {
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
            Op::Nop { .. } | Op::CloneEnv { .. } | Op::Wide { .. } | Op::LoadConst { .. } |
            Op::LoadLocal { .. } | Op::StoreLocal { .. } | Op::StoreVarBinding { .. } |
            Op::LoadEnvLocal { .. } | Op::StoreEnvLocal { .. } | Op::LoadCapture { .. } |
            Op::StoreCapture { .. } | Op::LoadName { .. } | Op::LoadNameCall { .. } |
            Op::LoadNameTypeof { .. } | Op::ResolveName { .. } | Op::LoadResolvedName { .. } |
            Op::DeleteName { .. } | Op::StoreName { .. } | Op::LoadGlobalLexical { .. } |
            Op::StoreGlobalLexical { .. } | Op::StoreResolvedName { .. } |
            Op::StoreResolvedNameStrict { .. } | Op::LoadThis { .. } |
            Op::LoadCallee { .. } | Op::LoadImportMeta { .. } | Op::MakeClosure { .. } |
            Op::MakeArray { .. } | Op::MakeConstArray { .. } | Op::IntCaseIndex { .. } |
            Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. } | Op::MakeObject2 { .. } |
            Op::MakeObjectLiteral { .. } | Op::SuperConstArrayObject2 { .. } |
            Op::GetIterator { .. } | Op::GetAsyncIterator { .. } |
            Op::CreateRegExpLiteral { .. } | Op::IteratorClose { .. } | Op::AppendArray { .. } |
            Op::RequireObjectCoercible { .. } | Op::RequireIteratorResult { .. } |
            Op::SuperCallCheck { .. } | Op::IteratorCleanupPush { .. } |
            Op::IteratorCleanupPop { .. } | Op::ForInNext { .. } | Op::ForInStart { .. } |
            Op::GetEnumerated { .. } | Op::SetFunctionName { .. } |
            Op::SetFunctionNameKey { .. } | Op::InitializeTdz { .. } | Op::Await { .. } |
            Op::Yield { .. } | Op::YieldStar { .. } | Op::GetField { .. } | Op::GetIndex { .. } |
            Op::ToPropertyKey { .. } | Op::ToNumeric { .. } | Op::CopyDataProperties { .. } |
            Op::MarkPrivateName { .. } | Op::DefinePrivateField { .. } | Op::SetField { .. } |
            Op::DefineComputedField { .. } | Op::SetThisField { .. } | Op::SetIndex { .. } |
            Op::SetIndexStrict { .. } |
            Op::DefineArrayElement { .. } | Op::Binary { .. } | Op::IncDec { .. } |
            Op::Unary { .. } | Op::StringConcat { .. } | Op::Delete { .. } | Op::DeleteStrict { .. } |
            Op::CheckPrivate { .. } | Op::PrivateIn { .. } | Op::Move { .. } | Op::Call { .. } | Op::IteratorCall { .. } | Op::CloseScope { .. } |
            Op::CallArray { .. } | Op::CallSpread { .. } | Op::CallKnown { .. } |
            Op::CallMethod { .. } | Op::CallThisMethod { .. } | Op::Construct { .. } |
            Op::Jump { .. } | Op::CountedLoopPrep { .. } | Op::CountedLoopStep { .. } |
            Op::JumpFalse { .. } | Op::JumpBinaryFalse { .. } |
            Op::Return { .. } | Op::Throw { .. } | Op::NumericAdd { .. } |
            Op::NumericMultiply { .. } | Op::InitializeThis { .. } |
            Op::CacheTemplateObject { .. } | Op::LoadCachedTemplateObject { .. } |
            Op::DefineField { .. } | Op::ValidateClassHeritage { .. } |
            Op::SetFieldStrict { .. } | Op::SetThisFieldStrict { .. } |
            Op::LoadLocalPlain { .. } | Op::StoreLocalPlain { .. } | Op::JumpTrue { .. } |
            Op::CallForwardingArguments { .. } | Op::WasmI32Add { .. } |
            Op::WasmI32Subtract { .. } | Op::WasmI32Multiply { .. } |
            Op::WasmI32DivideSigned { .. } | Op::WasmI32DivideUnsigned { .. } |
            Op::WasmI32RemainderSigned { .. } | Op::WasmI32RemainderUnsigned { .. } |
            Op::WasmI32And { .. } | Op::WasmI32Or { .. } | Op::WasmI32Xor { .. } |
            Op::WasmI32ShiftLeft { .. } | Op::WasmI32ShiftRightSigned { .. } |
            Op::WasmI32ShiftRightUnsigned { .. } | Op::WasmI32RotateLeft { .. } |
            Op::WasmI32RotateRight { .. } | Op::WasmI32Equal { .. } | Op::WasmI32NotEqual { .. } |
            Op::WasmI32LessSigned { .. } | Op::WasmI32LessUnsigned { .. } |
            Op::WasmI32GreaterSigned { .. } | Op::WasmI32GreaterUnsigned { .. } |
            Op::WasmI32LessEqualSigned { .. } | Op::WasmI32LessEqualUnsigned { .. } |
            Op::WasmI32GreaterEqualSigned { .. } | Op::WasmI32GreaterEqualUnsigned { .. } |
            Op::WasmI32AddImmediate { .. } | Op::WasmI32SubtractImmediate { .. } |
            Op::WasmI32MultiplyImmediate { .. } | Op::WasmI32DivideSignedImmediate { .. } |
            Op::WasmI32DivideUnsignedImmediate { .. } |
            Op::WasmI32RemainderSignedImmediate { .. } |
            Op::WasmI32RemainderUnsignedImmediate { .. } | Op::WasmI32AndImmediate { .. } |
            Op::WasmI32OrImmediate { .. } | Op::WasmI32XorImmediate { .. } |
            Op::WasmI32ShiftLeftImmediate { .. } | Op::WasmI32ShiftRightSignedImmediate { .. } |
            Op::WasmI32ShiftRightUnsignedImmediate { .. } |
            Op::WasmI32RotateLeftImmediate { .. } | Op::WasmI32RotateRightImmediate { .. } |
            Op::WasmI32EqualImmediate { .. } | Op::WasmI32NotEqualImmediate { .. } |
            Op::WasmI32LessSignedImmediate { .. } | Op::WasmI32LessUnsignedImmediate { .. } |
            Op::WasmI32GreaterSignedImmediate { .. } |
            Op::WasmI32GreaterUnsignedImmediate { .. } |
            Op::WasmI32LessEqualSignedImmediate { .. } |
            Op::WasmI32LessEqualUnsignedImmediate { .. } |
            Op::WasmI32GreaterEqualSignedImmediate { .. } |
            Op::WasmI32GreaterEqualUnsignedImmediate { .. } |
            Op::WasmI32ShiftRightUnsignedAndImmediate { .. } |
            Op::WasmI32AddImmediateJumpNonZero { .. } | Op::WasmInstanceBinding { .. } |
            Op::WasmFillRegisters { .. } | Op::WasmSelect { .. } | Op::WasmJumpI32Zero { .. } |
            Op::WasmJumpI32NonZero { .. } | Op::WasmBranchTable { .. } |
            Op::WasmJumpI32Equal { .. } | Op::WasmJumpI32NotEqual { .. } |
            Op::WasmJumpI32LessSigned { .. } | Op::WasmJumpI32LessUnsigned { .. } |
            Op::WasmJumpI32GreaterSigned { .. } | Op::WasmJumpI32GreaterUnsigned { .. } |
            Op::WasmJumpI32LessEqualSigned { .. } | Op::WasmJumpI32LessEqualUnsigned { .. } |
            Op::WasmJumpI32GreaterEqualSigned { .. } |
            Op::WasmJumpI32GreaterEqualUnsigned { .. } | Op::WasmJumpI32EqualImmediate { .. } |
            Op::WasmJumpI32NotEqualImmediate { .. } | Op::WasmJumpI32LessSignedImmediate { .. } |
            Op::WasmJumpI32LessUnsignedImmediate { .. } |
            Op::WasmJumpI32GreaterSignedImmediate { .. } |
            Op::WasmJumpI32GreaterUnsignedImmediate { .. } |
            Op::WasmJumpI32LessEqualSignedImmediate { .. } |
            Op::WasmJumpI32LessEqualUnsignedImmediate { .. } |
            Op::WasmJumpI32GreaterEqualSignedImmediate { .. } |
            Op::WasmJumpI32GreaterEqualUnsignedImmediate { .. } | Op::WasmI32Unary { .. } |
            Op::WasmI64Binary { .. } | Op::WasmI64BinaryImmediate { .. } |
            Op::WasmI64Unary { .. } | Op::WasmI64BinaryRaw { .. } |
            Op::WasmI64BinaryImmediateRaw { .. } | Op::WasmI64UnaryRaw { .. } |
            Op::WasmF64BinaryRaw { .. } | Op::WasmF64UnaryRaw { .. } | Op::WasmReturn64 { .. } |
            Op::WasmScalarConvert { .. } | Op::WasmF32Binary { .. } | Op::WasmF32Unary { .. } |
            Op::WasmF64Binary { .. } | Op::WasmF64Unary { .. } | Op::WasmTableInit { .. } |
            Op::WasmIndirectTarget { .. } | Op::WasmGlobalGet { .. } | Op::WasmGlobalSet { .. } |
            Op::WasmRefFunc { .. } | Op::WasmRefIsNull { .. } | Op::WasmTableSize { .. } |
            Op::WasmTableGet { .. } | Op::WasmTableSet { .. } | Op::WasmTableGrow { .. } |
            Op::WasmTableFill { .. } | Op::WasmTableCopy { .. } | Op::WasmMemoryInit { .. } |
            Op::WasmMemoryCopy { .. } | Op::WasmMemoryFill { .. } | Op::WasmMemoryAddress { .. } |
            Op::WasmMemoryLoad { .. } | Op::WasmMemoryStore { .. } | Op::WasmI32Load { .. } |
            Op::WasmI64Load { .. } | Op::WasmF32Load { .. } | Op::WasmF64Load { .. } |
            Op::WasmI32Load8S { .. } | Op::WasmI32Load8U { .. } | Op::WasmI32Load16S { .. } |
            Op::WasmI32Load16U { .. } | Op::WasmI64Load8S { .. } | Op::WasmI64Load8U { .. } |
            Op::WasmI64Load16S { .. } | Op::WasmI64Load16U { .. } | Op::WasmI64Load32S { .. } |
            Op::WasmI64Load32U { .. } | Op::WasmI32Store { .. } | Op::WasmI64Store { .. } |
            Op::WasmF32Store { .. } | Op::WasmF64Store { .. } | Op::WasmI32Store8 { .. } |
            Op::WasmI32Store16 { .. } | Op::WasmI64Store8 { .. } | Op::WasmI64Store16 { .. } |
            Op::WasmI64Store32 { .. } | Op::WasmMemorySize { .. } | Op::WasmMemoryGrow { .. } |
            Op::WasmUnreachable { .. } | Op::WasmSimd { .. } | Op::WasmSimdShuffle { .. } |
            Op::DefinePropertyRecord { .. } | Op::WasmRefAsNonNull { .. } | Op::WasmI31 { .. } |
            Op::WasmRefTest { .. } | Op::WasmRefCast { .. } | Op::WasmRefEq { .. } |
            Op::WasmStructNew { .. } | Op::WasmStructNewDefault { .. } |
            Op::WasmStructGet { .. } | Op::WasmStructGetS { .. } | Op::WasmStructGetU { .. } |
            Op::WasmStructSet { .. } | Op::WasmStructGetRaw { .. } | Op::WasmStructSetRaw { .. } |
            Op::WasmArrayNew { .. } | Op::WasmArrayNewDefault { .. } |
            Op::WasmArrayNewFixed { .. } | Op::WasmArrayLen { .. } | Op::WasmArrayGet { .. } |
            Op::WasmArrayGetS { .. } | Op::WasmArrayGetU { .. } | Op::WasmArraySet { .. } |
            Op::WasmArrayGetRaw { .. } | Op::WasmArraySetRaw { .. } |
            Op::WasmExternalConversion { .. } | Op::WasmArrayFill { .. } |
            Op::WasmArrayCopy { .. } | Op::WasmArrayNewData { .. } | Op::WasmArrayNewElem { .. } |
            Op::WasmArrayInitData { .. } | Op::WasmArrayInitElem { .. } |
            Op::WasmExceptionNew { .. } | Op::WasmExceptionMatch { .. } |
            Op::WasmExceptionPayload { .. } | Op::WasmThrowRef { .. } |
            Op::WasmStructNewDesc { .. } | Op::WasmStructNewDefaultDesc { .. } |
            Op::WasmRefGetDesc { .. } | Op::WasmDescriptorTest { .. } |
            Op::WasmDescriptorCast { .. } | Op::WasmAtomicAccess { .. } |
            Op::WasmAtomicFence { .. } | Op::SetFunctionDebugName { .. } |
            Op::ArgumentsLength { .. } | Op::ArgumentGet { .. } | Op::RestLength { .. } |
            Op::RestGet { .. } | Op::CallRest { .. } | Op::CallFirstChunk { .. } |
            Op::ConstantFieldsHeld { .. } | Op::WasmSegmentDrop { .. } => return None,
        })
    }
}
