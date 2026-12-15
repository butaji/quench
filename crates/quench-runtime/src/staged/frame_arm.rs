//! The arm the frame loop takes for an instruction, one const table over the opcode catalog.
//!
//! The loop matches `FrameArm` as a plain jump table: `arm` is one indexed load of `FRAME_ARMS`,
//! built once at compile time from `frame_arm`, so the loop never decodes a record to pick its
//! arm. Each variant names the arm's opcodes exactly as the loop's former opcode arms did.

use crate::bytecode::{ControlFlowLayout, Op, Traits, WideInstruction};

/// The arm of the frame loop an opcode takes; `Other` is every opcode no arm names.
#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum FrameArm {
    Other,
    /// `LoadLocalPlain`.
    LoadLocalPlain,
    /// `StoreLocalPlain`.
    StoreLocalPlain,
    /// `Move`.
    Move,
    /// `LoadConst`.
    ConstLoad,
    /// `LoadCapture`.
    LoadCapture,
    /// `JumpFalse`, `JumpTrue`.
    JumpIf,
    /// `JumpBinaryFalse`.
    CompareJump,
    /// `SetField`, `SetFieldStrict`, `SetThisField`, `SetThisFieldStrict`.
    FieldStore,
    /// `Binary`.
    Binary,
    /// `NumericAdd`, `NumericMultiply`.
    NumericArith,
    /// `GetField`.
    GetField,
    /// `GetIndex`.
    GetIndex,
    /// `SetIndex`.
    SetIndex,
    /// `IncDec`.
    IncDec,
    /// `ToNumeric`.
    ToNumeric,
    /// `Jump`.
    Jump,
    /// `Return`.
    Return,
    /// `Call`.
    Call,
}

/// The loop arm of `op`.
pub(crate) const fn frame_arm(op: Op) -> FrameArm {
    match op {
        Op::LoadLocalPlain => FrameArm::LoadLocalPlain,
        Op::StoreLocalPlain => FrameArm::StoreLocalPlain,
        Op::Move => FrameArm::Move,
        Op::LoadConst => FrameArm::ConstLoad,
        Op::LoadCapture => FrameArm::LoadCapture,
        Op::JumpFalse | Op::JumpTrue => FrameArm::JumpIf,
        Op::JumpBinaryFalse => FrameArm::CompareJump,
        Op::SetField | Op::SetFieldStrict | Op::SetThisField | Op::SetThisFieldStrict => {
            FrameArm::FieldStore
        }
        Op::Nop { .. } | Op::CloneEnv { .. } | Op::Wide { .. } | Op::LoadLocal { .. } |
        Op::StoreLocal { .. } | Op::StoreVarBinding { .. } | Op::LoadEnvLocal { .. } |
        Op::StoreEnvLocal { .. } | Op::StoreCapture { .. } | Op::LoadName { .. } |
        Op::LoadNameCall { .. } | Op::LoadNameTypeof { .. } | Op::ResolveName { .. } |
        Op::LoadResolvedName { .. } | Op::DeleteName { .. } | Op::StoreName { .. } |
        Op::LoadGlobalLexical { .. } | Op::StoreGlobalLexical { .. } |
        Op::StoreResolvedName { .. } | Op::StoreResolvedNameStrict { .. } | Op::LoadThis { .. } | Op::LoadCallee { .. } |
        Op::LoadImportMeta { .. } | Op::MakeClosure { .. } | Op::MakeArray { .. } |
        Op::MakeConstArray { .. } | Op::StringCaseIndex { .. } | Op::IntCaseIndex { .. } |
        Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. } | Op::MakeObject2 { .. } |
        Op::MakeObjectLiteral { .. } | Op::SuperConstArrayObject2 { .. } |
        Op::GetIterator { .. } | Op::GetAsyncIterator { .. } | Op::CreateRegExpLiteral { .. } |
        Op::IteratorClose { .. } | Op::AppendArray { .. } | Op::RequireObjectCoercible { .. } |
        Op::RequireIteratorResult { .. } | Op::SuperCallCheck { .. } |
        Op::IteratorCleanupPush { .. } | Op::IteratorCleanupPop { .. } | Op::ForInNext { .. } |
        Op::ForInStart { .. } | Op::GetEnumerated { .. } | Op::SetFunctionName { .. } |
        Op::SetFunctionNameKey { .. } | Op::InitializeTdz { .. } | Op::Await { .. } |
        Op::Yield { .. } | Op::YieldStar { .. } | Op::GetField { .. } | Op::GetIndex { .. } |
        Op::ToPropertyKey { .. } | Op::ToNumeric { .. } | Op::CopyDataProperties { .. } |
        Op::MarkPrivateName { .. } | Op::DefinePrivateField { .. } |
        Op::DefineComputedField { .. } | Op::SetIndex { .. } | Op::SetIndexStrict { .. } | Op::DefineArrayElement { .. } |
        Op::Binary { .. } | Op::IncDec { .. } | Op::Unary { .. } | Op::StringConcat { .. } |
        Op::Delete { .. } | Op::DeleteStrict { .. } | Op::CheckPrivate { .. } | Op::PrivateIn { .. } | Op::Call { .. } | Op::IteratorCall { .. } |
        Op::CallArray { .. } | Op::CallSpread { .. } | Op::CallKnown { .. } |
        Op::CallMethod { .. } | Op::CallThisMethod { .. } | Op::Construct { .. } |
        Op::Jump { .. } | Op::CountedLoopPrep { .. } | Op::CountedLoopStep { .. } | Op::Return { .. } | Op::Throw { .. } | Op::NumericAdd { .. } |
        Op::NumericMultiply { .. } | Op::InitializeThis { .. } | Op::CacheTemplateObject { .. } |
        Op::LoadCachedTemplateObject { .. } | Op::DefineField { .. } |
        Op::ValidateClassHeritage { .. } | Op::CallForwardingArguments { .. } | Op::CloseScope { .. } |
        Op::WasmI32Add { .. } | Op::WasmI32Subtract { .. } | Op::WasmI32Multiply { .. } |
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
        Op::WasmI32DivideUnsignedImmediate { .. } | Op::WasmI32RemainderSignedImmediate { .. } |
        Op::WasmI32RemainderUnsignedImmediate { .. } | Op::WasmI32AndImmediate { .. } |
        Op::WasmI32OrImmediate { .. } | Op::WasmI32XorImmediate { .. } |
        Op::WasmI32ShiftLeftImmediate { .. } | Op::WasmI32ShiftRightSignedImmediate { .. } |
        Op::WasmI32ShiftRightUnsignedImmediate { .. } | Op::WasmI32RotateLeftImmediate { .. } |
        Op::WasmI32RotateRightImmediate { .. } | Op::WasmI32EqualImmediate { .. } |
        Op::WasmI32NotEqualImmediate { .. } | Op::WasmI32LessSignedImmediate { .. } |
        Op::WasmI32LessUnsignedImmediate { .. } | Op::WasmI32GreaterSignedImmediate { .. } |
        Op::WasmI32GreaterUnsignedImmediate { .. } | Op::WasmI32LessEqualSignedImmediate { .. } |
        Op::WasmI32LessEqualUnsignedImmediate { .. } |
        Op::WasmI32GreaterEqualSignedImmediate { .. } |
        Op::WasmI32GreaterEqualUnsignedImmediate { .. } |
        Op::WasmI32ShiftRightUnsignedAndImmediate { .. } |
        Op::WasmI32AddImmediateJumpNonZero { .. } | Op::WasmInstanceBinding { .. } |
        Op::WasmFillRegisters { .. } | Op::WasmSelect { .. } | Op::WasmJumpI32Zero { .. } |
        Op::WasmJumpI32NonZero { .. } | Op::WasmBranchTable { .. } | Op::WasmJumpI32Equal { .. } |
        Op::WasmJumpI32NotEqual { .. } | Op::WasmJumpI32LessSigned { .. } |
        Op::WasmJumpI32LessUnsigned { .. } | Op::WasmJumpI32GreaterSigned { .. } |
        Op::WasmJumpI32GreaterUnsigned { .. } | Op::WasmJumpI32LessEqualSigned { .. } |
        Op::WasmJumpI32LessEqualUnsigned { .. } | Op::WasmJumpI32GreaterEqualSigned { .. } |
        Op::WasmJumpI32GreaterEqualUnsigned { .. } | Op::WasmJumpI32EqualImmediate { .. } |
        Op::WasmJumpI32NotEqualImmediate { .. } | Op::WasmJumpI32LessSignedImmediate { .. } |
        Op::WasmJumpI32LessUnsignedImmediate { .. } |
        Op::WasmJumpI32GreaterSignedImmediate { .. } |
        Op::WasmJumpI32GreaterUnsignedImmediate { .. } |
        Op::WasmJumpI32LessEqualSignedImmediate { .. } |
        Op::WasmJumpI32LessEqualUnsignedImmediate { .. } |
        Op::WasmJumpI32GreaterEqualSignedImmediate { .. } |
        Op::WasmJumpI32GreaterEqualUnsignedImmediate { .. } | Op::WasmI32Unary { .. } |
        Op::WasmI64Binary { .. } | Op::WasmI64BinaryImmediate { .. } | Op::WasmI64Unary { .. } |
        Op::WasmI64BinaryRaw { .. } | Op::WasmI64BinaryImmediateRaw { .. } |
        Op::WasmI64UnaryRaw { .. } | Op::WasmF64BinaryRaw { .. } | Op::WasmF64UnaryRaw { .. } |
        Op::WasmReturn64 { .. } | Op::WasmScalarConvert { .. } | Op::WasmF32Binary { .. } |
        Op::WasmF32Unary { .. } | Op::WasmF64Binary { .. } | Op::WasmF64Unary { .. } |
        Op::WasmTableInit { .. } | Op::WasmIndirectTarget { .. } | Op::WasmGlobalGet { .. } |
        Op::WasmGlobalSet { .. } | Op::WasmRefFunc { .. } | Op::WasmRefIsNull { .. } |
        Op::WasmTableSize { .. } | Op::WasmTableGet { .. } | Op::WasmTableSet { .. } |
        Op::WasmTableGrow { .. } | Op::WasmTableFill { .. } | Op::WasmTableCopy { .. } |
        Op::WasmMemoryInit { .. } | Op::WasmMemoryCopy { .. } | Op::WasmMemoryFill { .. } |
        Op::WasmMemoryAddress { .. } | Op::WasmMemoryLoad { .. } | Op::WasmMemoryStore { .. } |
        Op::WasmI32Load { .. } | Op::WasmI64Load { .. } | Op::WasmF32Load { .. } |
        Op::WasmF64Load { .. } | Op::WasmI32Load8S { .. } | Op::WasmI32Load8U { .. } |
        Op::WasmI32Load16S { .. } | Op::WasmI32Load16U { .. } | Op::WasmI64Load8S { .. } |
        Op::WasmI64Load8U { .. } | Op::WasmI64Load16S { .. } | Op::WasmI64Load16U { .. } |
        Op::WasmI64Load32S { .. } | Op::WasmI64Load32U { .. } | Op::WasmI32Store { .. } |
        Op::WasmI64Store { .. } | Op::WasmF32Store { .. } | Op::WasmF64Store { .. } |
        Op::WasmI32Store8 { .. } | Op::WasmI32Store16 { .. } | Op::WasmI64Store8 { .. } |
        Op::WasmI64Store16 { .. } | Op::WasmI64Store32 { .. } | Op::WasmMemorySize { .. } |
        Op::WasmMemoryGrow { .. } | Op::WasmUnreachable { .. } | Op::WasmSimd { .. } |
        Op::WasmSimdShuffle { .. } | Op::DefinePropertyRecord { .. } |
        Op::WasmRefAsNonNull { .. } | Op::WasmI31 { .. } | Op::WasmRefTest { .. } |
        Op::WasmRefCast { .. } | Op::WasmRefEq { .. } | Op::WasmStructNew { .. } |
        Op::WasmStructNewDefault { .. } | Op::WasmStructGet { .. } | Op::WasmStructGetS { .. } |
        Op::WasmStructGetU { .. } | Op::WasmStructSet { .. } | Op::WasmStructGetRaw { .. } |
        Op::WasmStructSetRaw { .. } | Op::WasmArrayNew { .. } | Op::WasmArrayNewDefault { .. } |
        Op::WasmArrayNewFixed { .. } | Op::WasmArrayLen { .. } | Op::WasmArrayGet { .. } |
        Op::WasmArrayGetS { .. } | Op::WasmArrayGetU { .. } | Op::WasmArraySet { .. } |
        Op::WasmArrayGetRaw { .. } | Op::WasmArraySetRaw { .. } |
        Op::WasmExternalConversion { .. } | Op::WasmArrayFill { .. } | Op::WasmArrayCopy { .. } |
        Op::WasmArrayNewData { .. } | Op::WasmArrayNewElem { .. } | Op::WasmArrayInitData { .. } |
        Op::WasmArrayInitElem { .. } | Op::WasmExceptionNew { .. } |
        Op::WasmExceptionMatch { .. } | Op::WasmExceptionPayload { .. } |
        Op::WasmThrowRef { .. } | Op::WasmStructNewDesc { .. } |
        Op::WasmStructNewDefaultDesc { .. } | Op::WasmRefGetDesc { .. } |
        Op::WasmDescriptorTest { .. } | Op::WasmDescriptorCast { .. } |
        Op::WasmAtomicAccess { .. } | Op::WasmAtomicFence { .. } |
        Op::SetFunctionDebugName { .. } | Op::ArgumentsLength { .. } | Op::ArgumentGet { .. } |
        Op::RestLength { .. } | Op::RestGet { .. } | Op::CallRest { .. } |
        Op::CallFirstChunk { .. } | Op::ConstantFieldsHeld { .. } | Op::WasmSegmentDrop { .. } |
        Op::TierPrologue { .. } | Op::BodyEntry { .. } => frame_arm_past_fields(op),
    }
}

/// `frame_arm` past its local, jump and field rows: the arithmetic and index rows, then the
/// control and call rows.
const fn frame_arm_past_fields(op: Op) -> FrameArm {
    match op {
        Op::Binary => FrameArm::Binary,
        Op::NumericAdd | Op::NumericMultiply => FrameArm::NumericArith,
        Op::GetField => FrameArm::GetField,
        Op::GetIndex => FrameArm::GetIndex,
        Op::SetIndex { .. } | Op::SetIndexStrict { .. } => FrameArm::SetIndex,
        Op::IncDec => FrameArm::IncDec,
        Op::ToNumeric => FrameArm::ToNumeric,
        Op::Nop { .. } | Op::CloneEnv { .. } | Op::Wide { .. } | Op::LoadConst { .. } |
        Op::LoadLocal { .. } | Op::StoreLocal { .. } | Op::StoreVarBinding { .. } |
        Op::LoadEnvLocal { .. } | Op::StoreEnvLocal { .. } | Op::LoadCapture { .. } |
        Op::StoreCapture { .. } | Op::LoadName { .. } | Op::LoadNameCall { .. } |
        Op::LoadNameTypeof { .. } | Op::ResolveName { .. } | Op::LoadResolvedName { .. } |
        Op::DeleteName { .. } | Op::StoreName { .. } | Op::LoadGlobalLexical { .. } |
        Op::StoreGlobalLexical { .. } | Op::StoreResolvedName { .. } | Op::StoreResolvedNameStrict { .. } | Op::LoadThis { .. } |
        Op::LoadCallee { .. } | Op::LoadImportMeta { .. } | Op::MakeClosure { .. } |
        Op::MakeArray { .. } | Op::MakeConstArray { .. } | Op::StringCaseIndex { .. } |
        Op::IntCaseIndex { .. } | Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. } |
        Op::MakeObject2 { .. } | Op::MakeObjectLiteral { .. } |
        Op::SuperConstArrayObject2 { .. } | Op::GetIterator { .. } | Op::GetAsyncIterator { .. } |
        Op::CreateRegExpLiteral { .. } | Op::IteratorClose { .. } | Op::AppendArray { .. } |
        Op::RequireObjectCoercible { .. } | Op::RequireIteratorResult { .. } |
        Op::SuperCallCheck { .. } | Op::IteratorCleanupPush { .. } |
        Op::IteratorCleanupPop { .. } | Op::ForInNext { .. } | Op::ForInStart { .. } |
        Op::GetEnumerated { .. } | Op::SetFunctionName { .. } | Op::SetFunctionNameKey { .. } |
        Op::InitializeTdz { .. } | Op::Await { .. } | Op::Yield { .. } | Op::YieldStar { .. } |
        Op::ToPropertyKey { .. } | Op::CopyDataProperties { .. } | Op::MarkPrivateName { .. } |
        Op::DefinePrivateField { .. } | Op::SetField { .. } | Op::DefineComputedField { .. } |
        Op::SetThisField { .. } | Op::DefineArrayElement { .. } | Op::Unary { .. } |
        Op::StringConcat { .. } | Op::Delete { .. } | Op::DeleteStrict { .. } | Op::CheckPrivate { .. } |
        Op::PrivateIn { .. } | Op::Move { .. } | Op::Call { .. } | Op::IteratorCall { .. } | Op::CallArray { .. } |
        Op::CallSpread { .. } | Op::CallKnown { .. } | Op::CallMethod { .. } |
        Op::CallThisMethod { .. } | Op::Construct { .. } | Op::Jump { .. } | Op::CountedLoopPrep { .. } | Op::CountedLoopStep { .. } |
        Op::JumpFalse { .. } | Op::JumpBinaryFalse { .. } | Op::Return { .. } | Op::Throw { .. } |
        Op::InitializeThis { .. } | Op::CacheTemplateObject { .. } |
        Op::LoadCachedTemplateObject { .. } | Op::DefineField { .. } |
        Op::ValidateClassHeritage { .. } | Op::SetFieldStrict { .. } |
        Op::SetThisFieldStrict { .. } | Op::LoadLocalPlain { .. } | Op::StoreLocalPlain { .. } |
        Op::JumpTrue { .. } | Op::CallForwardingArguments { .. } | Op::CloseScope { .. } | Op::WasmI32Add { .. } |
        Op::WasmI32Subtract { .. } | Op::WasmI32Multiply { .. } | Op::WasmI32DivideSigned { .. } |
        Op::WasmI32DivideUnsigned { .. } | Op::WasmI32RemainderSigned { .. } |
        Op::WasmI32RemainderUnsigned { .. } | Op::WasmI32And { .. } | Op::WasmI32Or { .. } |
        Op::WasmI32Xor { .. } | Op::WasmI32ShiftLeft { .. } | Op::WasmI32ShiftRightSigned { .. } |
        Op::WasmI32ShiftRightUnsigned { .. } | Op::WasmI32RotateLeft { .. } |
        Op::WasmI32RotateRight { .. } | Op::WasmI32Equal { .. } | Op::WasmI32NotEqual { .. } |
        Op::WasmI32LessSigned { .. } | Op::WasmI32LessUnsigned { .. } |
        Op::WasmI32GreaterSigned { .. } | Op::WasmI32GreaterUnsigned { .. } |
        Op::WasmI32LessEqualSigned { .. } | Op::WasmI32LessEqualUnsigned { .. } |
        Op::WasmI32GreaterEqualSigned { .. } | Op::WasmI32GreaterEqualUnsigned { .. } |
        Op::WasmI32AddImmediate { .. } | Op::WasmI32SubtractImmediate { .. } |
        Op::WasmI32MultiplyImmediate { .. } | Op::WasmI32DivideSignedImmediate { .. } |
        Op::WasmI32DivideUnsignedImmediate { .. } | Op::WasmI32RemainderSignedImmediate { .. } |
        Op::WasmI32RemainderUnsignedImmediate { .. } | Op::WasmI32AndImmediate { .. } |
        Op::WasmI32OrImmediate { .. } | Op::WasmI32XorImmediate { .. } |
        Op::WasmI32ShiftLeftImmediate { .. } | Op::WasmI32ShiftRightSignedImmediate { .. } |
        Op::WasmI32ShiftRightUnsignedImmediate { .. } | Op::WasmI32RotateLeftImmediate { .. } |
        Op::WasmI32RotateRightImmediate { .. } | Op::WasmI32EqualImmediate { .. } |
        Op::WasmI32NotEqualImmediate { .. } | Op::WasmI32LessSignedImmediate { .. } |
        Op::WasmI32LessUnsignedImmediate { .. } | Op::WasmI32GreaterSignedImmediate { .. } |
        Op::WasmI32GreaterUnsignedImmediate { .. } | Op::WasmI32LessEqualSignedImmediate { .. } |
        Op::WasmI32LessEqualUnsignedImmediate { .. } |
        Op::WasmI32GreaterEqualSignedImmediate { .. } |
        Op::WasmI32GreaterEqualUnsignedImmediate { .. } |
        Op::WasmI32ShiftRightUnsignedAndImmediate { .. } |
        Op::WasmI32AddImmediateJumpNonZero { .. } | Op::WasmInstanceBinding { .. } |
        Op::WasmFillRegisters { .. } | Op::WasmSelect { .. } | Op::WasmJumpI32Zero { .. } |
        Op::WasmJumpI32NonZero { .. } | Op::WasmBranchTable { .. } | Op::WasmJumpI32Equal { .. } |
        Op::WasmJumpI32NotEqual { .. } | Op::WasmJumpI32LessSigned { .. } |
        Op::WasmJumpI32LessUnsigned { .. } | Op::WasmJumpI32GreaterSigned { .. } |
        Op::WasmJumpI32GreaterUnsigned { .. } | Op::WasmJumpI32LessEqualSigned { .. } |
        Op::WasmJumpI32LessEqualUnsigned { .. } | Op::WasmJumpI32GreaterEqualSigned { .. } |
        Op::WasmJumpI32GreaterEqualUnsigned { .. } | Op::WasmJumpI32EqualImmediate { .. } |
        Op::WasmJumpI32NotEqualImmediate { .. } | Op::WasmJumpI32LessSignedImmediate { .. } |
        Op::WasmJumpI32LessUnsignedImmediate { .. } |
        Op::WasmJumpI32GreaterSignedImmediate { .. } |
        Op::WasmJumpI32GreaterUnsignedImmediate { .. } |
        Op::WasmJumpI32LessEqualSignedImmediate { .. } |
        Op::WasmJumpI32LessEqualUnsignedImmediate { .. } |
        Op::WasmJumpI32GreaterEqualSignedImmediate { .. } |
        Op::WasmJumpI32GreaterEqualUnsignedImmediate { .. } | Op::WasmI32Unary { .. } |
        Op::WasmI64Binary { .. } | Op::WasmI64BinaryImmediate { .. } | Op::WasmI64Unary { .. } |
        Op::WasmI64BinaryRaw { .. } | Op::WasmI64BinaryImmediateRaw { .. } |
        Op::WasmI64UnaryRaw { .. } | Op::WasmF64BinaryRaw { .. } | Op::WasmF64UnaryRaw { .. } |
        Op::WasmReturn64 { .. } | Op::WasmScalarConvert { .. } | Op::WasmF32Binary { .. } |
        Op::WasmF32Unary { .. } | Op::WasmF64Binary { .. } | Op::WasmF64Unary { .. } |
        Op::WasmTableInit { .. } | Op::WasmIndirectTarget { .. } | Op::WasmGlobalGet { .. } |
        Op::WasmGlobalSet { .. } | Op::WasmRefFunc { .. } | Op::WasmRefIsNull { .. } |
        Op::WasmTableSize { .. } | Op::WasmTableGet { .. } | Op::WasmTableSet { .. } |
        Op::WasmTableGrow { .. } | Op::WasmTableFill { .. } | Op::WasmTableCopy { .. } |
        Op::WasmMemoryInit { .. } | Op::WasmMemoryCopy { .. } | Op::WasmMemoryFill { .. } |
        Op::WasmMemoryAddress { .. } | Op::WasmMemoryLoad { .. } | Op::WasmMemoryStore { .. } |
        Op::WasmI32Load { .. } | Op::WasmI64Load { .. } | Op::WasmF32Load { .. } |
        Op::WasmF64Load { .. } | Op::WasmI32Load8S { .. } | Op::WasmI32Load8U { .. } |
        Op::WasmI32Load16S { .. } | Op::WasmI32Load16U { .. } | Op::WasmI64Load8S { .. } |
        Op::WasmI64Load8U { .. } | Op::WasmI64Load16S { .. } | Op::WasmI64Load16U { .. } |
        Op::WasmI64Load32S { .. } | Op::WasmI64Load32U { .. } | Op::WasmI32Store { .. } |
        Op::WasmI64Store { .. } | Op::WasmF32Store { .. } | Op::WasmF64Store { .. } |
        Op::WasmI32Store8 { .. } | Op::WasmI32Store16 { .. } | Op::WasmI64Store8 { .. } |
        Op::WasmI64Store16 { .. } | Op::WasmI64Store32 { .. } | Op::WasmMemorySize { .. } |
        Op::WasmMemoryGrow { .. } | Op::WasmUnreachable { .. } | Op::WasmSimd { .. } |
        Op::WasmSimdShuffle { .. } | Op::DefinePropertyRecord { .. } |
        Op::WasmRefAsNonNull { .. } | Op::WasmI31 { .. } | Op::WasmRefTest { .. } |
        Op::WasmRefCast { .. } | Op::WasmRefEq { .. } | Op::WasmStructNew { .. } |
        Op::WasmStructNewDefault { .. } | Op::WasmStructGet { .. } | Op::WasmStructGetS { .. } |
        Op::WasmStructGetU { .. } | Op::WasmStructSet { .. } | Op::WasmStructGetRaw { .. } |
        Op::WasmStructSetRaw { .. } | Op::WasmArrayNew { .. } | Op::WasmArrayNewDefault { .. } |
        Op::WasmArrayNewFixed { .. } | Op::WasmArrayLen { .. } | Op::WasmArrayGet { .. } |
        Op::WasmArrayGetS { .. } | Op::WasmArrayGetU { .. } | Op::WasmArraySet { .. } |
        Op::WasmArrayGetRaw { .. } | Op::WasmArraySetRaw { .. } |
        Op::WasmExternalConversion { .. } | Op::WasmArrayFill { .. } | Op::WasmArrayCopy { .. } |
        Op::WasmArrayNewData { .. } | Op::WasmArrayNewElem { .. } | Op::WasmArrayInitData { .. } |
        Op::WasmArrayInitElem { .. } | Op::WasmExceptionNew { .. } |
        Op::WasmExceptionMatch { .. } | Op::WasmExceptionPayload { .. } |
        Op::WasmThrowRef { .. } | Op::WasmStructNewDesc { .. } |
        Op::WasmStructNewDefaultDesc { .. } | Op::WasmRefGetDesc { .. } |
        Op::WasmDescriptorTest { .. } | Op::WasmDescriptorCast { .. } |
        Op::WasmAtomicAccess { .. } | Op::WasmAtomicFence { .. } |
        Op::SetFunctionDebugName { .. } | Op::ArgumentsLength { .. } | Op::ArgumentGet { .. } |
        Op::RestLength { .. } | Op::RestGet { .. } | Op::CallRest { .. } |
        Op::CallFirstChunk { .. } | Op::ConstantFieldsHeld { .. } | Op::WasmSegmentDrop { .. } |
        Op::TierPrologue { .. } | Op::BodyEntry { .. } => frame_arm_control(op),
    }
}

/// `frame_arm` of the jump, return and call rows; every other opcode is `Other`. A jump is the row
/// whose flow is `Jump`, and the call is the row carrying `CALL_INVOKE` (its flow `Call` is shared
/// with the spreading and construction forms, which are other arms).
const fn frame_arm_control(op: Op) -> FrameArm {
    if op.is_return() {
        FrameArm::Return
    } else if matches!(op.control_flow_layout(), ControlFlowLayout::Jump) {
        FrameArm::Jump
    } else if op.traits().has(Traits::CALL_INVOKE) {
        FrameArm::Call
    } else {
        FrameArm::Other
    }
}

/// `frame_arm` of every opcode, indexed by the opcode's catalog index.
pub(crate) const FRAME_ARMS: [FrameArm; Op::COUNT] = {
    let mut table = [FrameArm::Other; Op::COUNT];
    let mut index = 0;
    while index < Op::COUNT {
        if let Some(op) = Op::from_index(index) {
            table[index] = frame_arm(op);
        }
        index += 1;
    }
    table
};

/// The loop arm of an instruction's opcode: one indexed load of `FRAME_ARMS`.
#[inline]
pub(crate) fn arm(op: Op) -> FrameArm {
    FRAME_ARMS[op as usize]
}

/// Whether a `JumpFalse`/`JumpTrue` record branches on a truthy operand (`JumpTrue`).
#[inline(always)]
pub(crate) fn jump_taken(instruction: WideInstruction) -> bool {
    matches!(
        super::Operation::<(), ()>::decode_flow(instruction, super::DecodeContext::EMPTY),
        Some(super::Operation::JumpIf { taken: true, .. })
    )
}
