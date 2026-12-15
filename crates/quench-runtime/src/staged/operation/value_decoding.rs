//! The value and local-slot decodes of `Operation`: the register-value operations, unary operators,
//! and the local slot accesses.

use super::*;
use crate::staged::numeric::{
    BitwiseNotOperation, IncDecOperation, ToNumericOperation, UnaryOperation,
};

impl<W, P> Operation<W, P> {
    /// The value-level operations of `decode`.
    #[inline(always)]
    pub fn decode_value(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::LoadThis => Self::LoadThis {
                destination: instruction.result_register(),
            },
            Op::LoadCallee => Self::LoadCallee {
                destination: instruction.result_register(),
            },
            Op::RequireObjectCoercible => Self::RequireObjectCoercible {
                register: instruction.register_b(),
            },
            Op::RequireIteratorResult => Self::RequireIteratorResult {
                register: instruction.register_b(),
            },
            Op::StoreCapture => Self::StoreCapture {
                source: instruction.register_a(),
                depth: instruction.capture_depth(),
                slot: instruction.capture_slot(),
            },
            Op::Unary => Self::decode_unary(instruction),
            Op::Nop { .. } | Op::CloneEnv { .. } | Op::Wide { .. } | Op::LoadConst { .. } |
            Op::LoadLocal { .. } | Op::StoreLocal { .. } | Op::StoreVarBinding { .. } |
            Op::LoadEnvLocal { .. } | Op::StoreEnvLocal { .. } | Op::LoadCapture { .. } |
            Op::LoadName { .. } | Op::LoadNameCall { .. } | Op::LoadNameTypeof { .. } |
            Op::ResolveName { .. } | Op::LoadResolvedName { .. } | Op::DeleteName { .. } |
            Op::StoreName { .. } | Op::LoadGlobalLexical { .. } | Op::StoreGlobalLexical { .. } |
            Op::StoreResolvedName { .. } | Op::LoadImportMeta { .. } | Op::MakeClosure { .. } |
            Op::MakeArray { .. } | Op::MakeConstArray { .. } | Op::StringCaseIndex { .. } |
            Op::IntCaseIndex { .. } | Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. } |
            Op::MakeObject2 { .. } | Op::MakeObjectLiteral { .. } |
            Op::SuperConstArrayObject2 { .. } | Op::GetIterator { .. } |
            Op::GetAsyncIterator { .. } | Op::CreateRegExpLiteral { .. } |
            Op::IteratorClose { .. } | Op::AppendArray { .. } | Op::SuperCallCheck { .. } |
            Op::IteratorCleanupPush { .. } | Op::IteratorCleanupPop { .. } |
            Op::ForInNext { .. } | Op::ForInStart { .. } | Op::GetEnumerated { .. } |
            Op::SetFunctionName { .. } | Op::SetFunctionNameKey { .. } |
            Op::InitializeTdz { .. } | Op::Await { .. } | Op::Yield { .. } |
            Op::YieldStar { .. } | Op::GetField { .. } | Op::GetIndex { .. } |
            Op::ToPropertyKey { .. } | Op::ToNumeric { .. } | Op::CopyDataProperties { .. } |
            Op::MarkPrivateName { .. } | Op::DefinePrivateField { .. } | Op::SetField { .. } |
            Op::DefineComputedField { .. } | Op::SetThisField { .. } | Op::SetIndex { .. } |
            Op::DefineArrayElement { .. } | Op::Binary { .. } | Op::IncDec { .. } |
            Op::StringConcat { .. } | Op::Delete { .. } | Op::CheckPrivate { .. } |
            Op::PrivateIn { .. } | Op::Move { .. } | Op::Call { .. } | Op::CallArray { .. } |
            Op::CallSpread { .. } | Op::CallKnown { .. } | Op::CallMethod { .. } |
            Op::CallThisMethod { .. } | Op::Construct { .. } | Op::Jump { .. } |
            Op::JumpFalse { .. } | Op::JumpBinaryFalse { .. } | Op::Return { .. } |
            Op::Throw { .. } | Op::NumericAdd { .. } | Op::NumericMultiply { .. } |
            Op::InitializeThis { .. } | Op::CacheTemplateObject { .. } |
            Op::LoadCachedTemplateObject { .. } | Op::DefineField { .. } |
            Op::ValidateClassHeritage { .. } | Op::SetFieldStrict { .. } |
            Op::SetThisFieldStrict { .. } | Op::LoadLocalPlain { .. } |
            Op::StoreLocalPlain { .. } | Op::JumpTrue { .. } |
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
            Op::ConstantFieldsHeld { .. } | Op::WasmSegmentDrop { .. } | Op::TierPrologue { .. } |
            Op::BodyEntry { .. } => return Self::decode_number_or_capture(instruction),
        })
    }

    /// The Number operations and the capture read of `decode_value`: a numeric conversion or increment, and a
    /// `LoadCapture` whose record leaves its result flags to the frame.
    #[inline(always)]
    fn decode_number_or_capture(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::ToNumeric => Self::Number(NumberOperation::ToNumeric(ToNumericOperation {
                destination: instruction.result_register(),
                source: instruction.register_b(),
            })),
            Op::IncDec => Self::decode_inc_dec(instruction)?,
            Op::Nop { .. } | Op::CloneEnv { .. } | Op::Wide { .. } | Op::LoadConst { .. }
            | Op::LoadLocal { .. } | Op::StoreLocal { .. } | Op::StoreVarBinding { .. }
            | Op::LoadEnvLocal { .. } | Op::StoreEnvLocal { .. } | Op::LoadCapture { .. }
            | Op::StoreCapture { .. } | Op::LoadName { .. } | Op::LoadNameCall { .. }
            | Op::LoadNameTypeof { .. } | Op::ResolveName { .. } | Op::LoadResolvedName { .. }
            | Op::DeleteName { .. } | Op::StoreName { .. } | Op::LoadGlobalLexical { .. }
            | Op::StoreGlobalLexical { .. } | Op::StoreResolvedName { .. } | Op::LoadThis { .. }
            | Op::LoadCallee { .. } | Op::LoadImportMeta { .. } | Op::MakeClosure { .. }
            | Op::MakeArray { .. } | Op::MakeConstArray { .. } | Op::StringCaseIndex { .. }
            | Op::IntCaseIndex { .. } | Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. }
            | Op::MakeObject2 { .. } | Op::MakeObjectLiteral { .. }
            | Op::SuperConstArrayObject2 { .. } | Op::GetIterator { .. } | Op::GetAsyncIterator { .. }
            | Op::CreateRegExpLiteral { .. } | Op::IteratorClose { .. } | Op::AppendArray { .. }
            | Op::RequireObjectCoercible { .. } | Op::RequireIteratorResult { .. }
            | Op::SuperCallCheck { .. } | Op::IteratorCleanupPush { .. }
            | Op::IteratorCleanupPop { .. } | Op::ForInNext { .. } | Op::ForInStart { .. }
            | Op::GetEnumerated { .. } | Op::SetFunctionName { .. } | Op::SetFunctionNameKey { .. }
            | Op::InitializeTdz { .. } | Op::Await { .. } | Op::Yield { .. } | Op::YieldStar { .. }
            | Op::GetField { .. } | Op::GetIndex { .. } | Op::ToPropertyKey { .. }
            | Op::CopyDataProperties { .. } | Op::MarkPrivateName { .. }
            | Op::DefinePrivateField { .. } | Op::SetField { .. } | Op::DefineComputedField { .. }
            | Op::SetThisField { .. } | Op::SetIndex { .. } | Op::DefineArrayElement { .. }
            | Op::Binary { .. } | Op::Unary { .. } | Op::StringConcat { .. } | Op::Delete { .. }
            | Op::CheckPrivate { .. } | Op::PrivateIn { .. } | Op::Move { .. } | Op::Call { .. }
            | Op::CallArray { .. } | Op::CallSpread { .. } | Op::CallKnown { .. }
            | Op::CallMethod { .. } | Op::CallThisMethod { .. } | Op::Construct { .. }
            | Op::Jump { .. } | Op::JumpFalse { .. } | Op::JumpBinaryFalse { .. } | Op::Return { .. }
            | Op::Throw { .. } | Op::NumericAdd { .. } | Op::NumericMultiply { .. }
            | Op::InitializeThis { .. } | Op::CacheTemplateObject { .. }
            | Op::LoadCachedTemplateObject { .. } | Op::DefineField { .. }
            | Op::ValidateClassHeritage { .. } | Op::SetFieldStrict { .. }
            | Op::SetThisFieldStrict { .. } | Op::LoadLocalPlain { .. } | Op::StoreLocalPlain { .. }
            | Op::JumpTrue { .. } | Op::CallForwardingArguments { .. } | Op::WasmI32Add { .. }
            | Op::WasmI32Subtract { .. } | Op::WasmI32Multiply { .. } | Op::WasmI32DivideSigned { .. }
            | Op::WasmI32DivideUnsigned { .. } | Op::WasmI32RemainderSigned { .. }
            | Op::WasmI32RemainderUnsigned { .. } | Op::WasmI32And { .. } | Op::WasmI32Or { .. }
            | Op::WasmI32Xor { .. } | Op::WasmI32ShiftLeft { .. } | Op::WasmI32ShiftRightSigned { .. }
            | Op::WasmI32ShiftRightUnsigned { .. } | Op::WasmI32RotateLeft { .. }
            | Op::WasmI32RotateRight { .. } | Op::WasmI32Equal { .. } | Op::WasmI32NotEqual { .. }
            | Op::WasmI32LessSigned { .. } | Op::WasmI32LessUnsigned { .. }
            | Op::WasmI32GreaterSigned { .. } | Op::WasmI32GreaterUnsigned { .. }
            | Op::WasmI32LessEqualSigned { .. } | Op::WasmI32LessEqualUnsigned { .. }
            | Op::WasmI32GreaterEqualSigned { .. } | Op::WasmI32GreaterEqualUnsigned { .. }
            | Op::WasmI32AddImmediate { .. } | Op::WasmI32SubtractImmediate { .. }
            | Op::WasmI32MultiplyImmediate { .. } | Op::WasmI32DivideSignedImmediate { .. }
            | Op::WasmI32DivideUnsignedImmediate { .. } | Op::WasmI32RemainderSignedImmediate { .. }
            | Op::WasmI32RemainderUnsignedImmediate { .. } | Op::WasmI32AndImmediate { .. }
            | Op::WasmI32OrImmediate { .. } | Op::WasmI32XorImmediate { .. }
            | Op::WasmI32ShiftLeftImmediate { .. } | Op::WasmI32ShiftRightSignedImmediate { .. }
            | Op::WasmI32ShiftRightUnsignedImmediate { .. } | Op::WasmI32RotateLeftImmediate { .. }
            | Op::WasmI32RotateRightImmediate { .. } | Op::WasmI32EqualImmediate { .. }
            | Op::WasmI32NotEqualImmediate { .. } | Op::WasmI32LessSignedImmediate { .. }
            | Op::WasmI32LessUnsignedImmediate { .. } | Op::WasmI32GreaterSignedImmediate { .. }
            | Op::WasmI32GreaterUnsignedImmediate { .. } | Op::WasmI32LessEqualSignedImmediate { .. }
            | Op::WasmI32LessEqualUnsignedImmediate { .. }
            | Op::WasmI32GreaterEqualSignedImmediate { .. }
            | Op::WasmI32GreaterEqualUnsignedImmediate { .. }
            | Op::WasmI32ShiftRightUnsignedAndImmediate { .. }
            | Op::WasmI32AddImmediateJumpNonZero { .. } | Op::WasmInstanceBinding { .. }
            | Op::WasmFillRegisters { .. } | Op::WasmSelect { .. } | Op::WasmJumpI32Zero { .. }
            | Op::WasmJumpI32NonZero { .. } | Op::WasmBranchTable { .. } | Op::WasmJumpI32Equal { .. }
            | Op::WasmJumpI32NotEqual { .. } | Op::WasmJumpI32LessSigned { .. }
            | Op::WasmJumpI32LessUnsigned { .. } | Op::WasmJumpI32GreaterSigned { .. }
            | Op::WasmJumpI32GreaterUnsigned { .. } | Op::WasmJumpI32LessEqualSigned { .. }
            | Op::WasmJumpI32LessEqualUnsigned { .. } | Op::WasmJumpI32GreaterEqualSigned { .. }
            | Op::WasmJumpI32GreaterEqualUnsigned { .. } | Op::WasmJumpI32EqualImmediate { .. }
            | Op::WasmJumpI32NotEqualImmediate { .. } | Op::WasmJumpI32LessSignedImmediate { .. }
            | Op::WasmJumpI32LessUnsignedImmediate { .. }
            | Op::WasmJumpI32GreaterSignedImmediate { .. }
            | Op::WasmJumpI32GreaterUnsignedImmediate { .. }
            | Op::WasmJumpI32LessEqualSignedImmediate { .. }
            | Op::WasmJumpI32LessEqualUnsignedImmediate { .. }
            | Op::WasmJumpI32GreaterEqualSignedImmediate { .. }
            | Op::WasmJumpI32GreaterEqualUnsignedImmediate { .. } | Op::WasmI32Unary { .. }
            | Op::WasmI64Binary { .. } | Op::WasmI64BinaryImmediate { .. } | Op::WasmI64Unary { .. }
            | Op::WasmI64BinaryRaw { .. } | Op::WasmI64BinaryImmediateRaw { .. }
            | Op::WasmI64UnaryRaw { .. } | Op::WasmF64BinaryRaw { .. } | Op::WasmF64UnaryRaw { .. }
            | Op::WasmReturn64 { .. } | Op::WasmScalarConvert { .. } | Op::WasmF32Binary { .. }
            | Op::WasmF32Unary { .. } | Op::WasmF64Binary { .. } | Op::WasmF64Unary { .. }
            | Op::WasmTableInit { .. } | Op::WasmIndirectTarget { .. } | Op::WasmGlobalGet { .. }
            | Op::WasmGlobalSet { .. } | Op::WasmRefFunc { .. } | Op::WasmRefIsNull { .. }
            | Op::WasmTableSize { .. } | Op::WasmTableGet { .. } | Op::WasmTableSet { .. }
            | Op::WasmTableGrow { .. } | Op::WasmTableFill { .. } | Op::WasmTableCopy { .. }
            | Op::WasmMemoryInit { .. } | Op::WasmMemoryCopy { .. } | Op::WasmMemoryFill { .. }
            | Op::WasmMemoryAddress { .. } | Op::WasmMemoryLoad { .. } | Op::WasmMemoryStore { .. }
            | Op::WasmI32Load { .. } | Op::WasmI64Load { .. } | Op::WasmF32Load { .. }
            | Op::WasmF64Load { .. } | Op::WasmI32Load8S { .. } | Op::WasmI32Load8U { .. }
            | Op::WasmI32Load16S { .. } | Op::WasmI32Load16U { .. } | Op::WasmI64Load8S { .. }
            | Op::WasmI64Load8U { .. } | Op::WasmI64Load16S { .. } | Op::WasmI64Load16U { .. }
            | Op::WasmI64Load32S { .. } | Op::WasmI64Load32U { .. } | Op::WasmI32Store { .. }
            | Op::WasmI64Store { .. } | Op::WasmF32Store { .. } | Op::WasmF64Store { .. }
            | Op::WasmI32Store8 { .. } | Op::WasmI32Store16 { .. } | Op::WasmI64Store8 { .. }
            | Op::WasmI64Store16 { .. } | Op::WasmI64Store32 { .. } | Op::WasmMemorySize { .. }
            | Op::WasmMemoryGrow { .. } | Op::WasmUnreachable { .. } | Op::WasmSimd { .. }
            | Op::WasmSimdShuffle { .. } | Op::DefinePropertyRecord { .. }
            | Op::WasmRefAsNonNull { .. } | Op::WasmI31 { .. } | Op::WasmRefTest { .. }
            | Op::WasmRefCast { .. } | Op::WasmRefEq { .. } | Op::WasmStructNew { .. }
            | Op::WasmStructNewDefault { .. } | Op::WasmStructGet { .. } | Op::WasmStructGetS { .. }
            | Op::WasmStructGetU { .. } | Op::WasmStructSet { .. } | Op::WasmStructGetRaw { .. }
            | Op::WasmStructSetRaw { .. } | Op::WasmArrayNew { .. } | Op::WasmArrayNewDefault { .. }
            | Op::WasmArrayNewFixed { .. } | Op::WasmArrayLen { .. } | Op::WasmArrayGet { .. }
            | Op::WasmArrayGetS { .. } | Op::WasmArrayGetU { .. } | Op::WasmArraySet { .. }
            | Op::WasmArrayGetRaw { .. } | Op::WasmArraySetRaw { .. }
            | Op::WasmExternalConversion { .. } | Op::WasmArrayFill { .. } | Op::WasmArrayCopy { .. }
            | Op::WasmArrayNewData { .. } | Op::WasmArrayNewElem { .. } | Op::WasmArrayInitData { .. }
            | Op::WasmArrayInitElem { .. } | Op::WasmExceptionNew { .. }
            | Op::WasmExceptionMatch { .. } | Op::WasmExceptionPayload { .. }
            | Op::WasmThrowRef { .. } | Op::WasmStructNewDesc { .. }
            | Op::WasmStructNewDefaultDesc { .. } | Op::WasmRefGetDesc { .. }
            | Op::WasmDescriptorTest { .. } | Op::WasmDescriptorCast { .. }
            | Op::WasmAtomicAccess { .. } | Op::WasmAtomicFence { .. }
            | Op::SetFunctionDebugName { .. } | Op::ArgumentsLength { .. } | Op::ArgumentGet { .. }
            | Op::RestLength { .. } | Op::RestGet { .. } | Op::CallRest { .. }
            | Op::CallFirstChunk { .. } | Op::ConstantFieldsHeld { .. } | Op::WasmSegmentDrop { .. }
            | Op::TierPrologue { .. } | Op::BodyEntry { .. } => {
                if instruction.op().traits().has(crate::bytecode::Traits::CAPTURE_LOAD)
                    && instruction.result_flags() == 0
                {
                    Self::LoadCapture {
                        destination: instruction.result_register(),
                        depth: instruction.capture_depth(),
                        slot: instruction.capture_slot(),
                        root: false,
                    }
                } else {
                    return None;
                }
            }
        })
    }

    /// The `IncDec` record as its Number operation, or as the increment of a numeric local target.
    #[inline(always)]
    fn decode_inc_dec(instruction: WideInstruction) -> Option<Self> {
        let decrement = instruction.boolean_flag()?;
        Some(match instruction.numeric_local_target() {
            None => Self::Number(NumberOperation::IncDec(IncDecOperation {
                destination: instruction.result_register(),
                source: instruction.register_b(),
                decrement,
                overflow: Overflow::Exit,
            })),
            Some(local) => Self::IncDecLocal {
                local,
                source: instruction.register_b(),
                decrement,
            },
        })
    }

    /// The unary operators of `decode_value`.
    #[inline(always)]
    fn decode_unary(instruction: WideInstruction) -> Self {
        let (destination, source) = (instruction.result_register(), instruction.register_b());
        let operator = instruction.unary_operator();
        if let Some((index, negated)) = crate::bytecode::typeof_test(operator) {
            return Self::TypeofTest {
                destination,
                source,
                index: index as u64,
                negated,
            };
        }
        Self::decode_unary_operator(
            destination,
            source,
            operator,
            TruthRule::from_flag(u16::from(
                instruction
                    .boolean_field(crate::bytecode::InstructionField::C)
                    .unwrap_or(false),
            )),
        )
    }

    /// The unary `operator` of a `Unary` record that is no `typeof` test, over the registers `destination` and
    /// `source`, as the operation it denotes.
    #[inline(always)]
    fn decode_unary_operator(
        destination: Register,
        source: Register,
        operator: u32,
        truth: TruthRule,
    ) -> Self {
        match operator {
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::LogicalNot => {
                Self::LogicalNot {
                    destination,
                    source,
                    truth,
                }
            }
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::Typeof => Self::TypeofString {
                destination,
                source,
            },
            _ if operator == crate::bytecode::UNARY_TYPEOF_INDEX => Self::TypeofIndex {
                destination,
                source,
            },
            _ => Self::decode_arithmetic_unary(destination, source, operator),
        }
    }

    /// The Number unary operators and `void` of a `Unary` record; any other operator is the VM's `Unary`.
    #[inline(always)]
    fn decode_arithmetic_unary(destination: Register, source: Register, operator: u32) -> Self {
        match operator {
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::BitwiseNot => {
                Self::Number(NumberOperation::BitwiseNot(BitwiseNotOperation {
                    destination,
                    source: Operand::register(source),
                }))
            }
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::UnaryNegation => {
                Self::number_unary(
                    destination,
                    source,
                    crate::vm::operations::NumberUnary::Negate,
                )
            }
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::UnaryPlus => {
                Self::number_unary(
                    destination,
                    source,
                    crate::vm::operations::NumberUnary::Plus,
                )
            }
            #[cfg(not(stencil_build))]
            _ if operator == crate::vm::operations::unary_operator::Void => {
                Self::Void { destination }
            }
            _ => Self::Unary {
                destination,
                source,
                operator,
            },
        }
    }

    /// `operation` of a Number `source` in the int32 domain: an int32 operand decides it, a double
    /// or a value no Number leaves to the frame's miss edge (`Unary`'s arm).
    #[inline(always)]
    fn number_unary(
        destination: Register,
        source: Register,
        operation: crate::vm::operations::NumberUnary,
    ) -> Self {
        Self::Number(NumberOperation::Unary(UnaryOperation {
            destination,
            source: Operand::register(source),
            operation,
            domain: Domain::Int32,
        }))
    }

    /// The local-slot operations of `decode`.
    #[inline(always)]
    pub fn decode_local(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::LoadLocalPlain => Self::LoadLocalPlain {
                destination: instruction.result_register(),
                slot: window_slot(instruction.imm()),
            },
            Op::StoreLocalPlain => Self::StoreLocalPlain {
                source: instruction.register_a(),
                slot: window_slot(instruction.imm()),
                result: instruction.optional_register_b(),
            },
            Op::LoadLocal => Self::LoadLocalChecked {
                destination: instruction.result_register(),
                slot: window_slot(instruction.imm()),
                numeric: instruction.result_flags() & crate::bytecode::NUMERIC_LOCAL_TARGET != 0,
            },
            Op::StoreLocal => Self::StoreLocalChecked {
                source: instruction.register_a(),
                slot: window_slot(instruction.imm()),
                result: instruction.optional_register_b(),
                initializing: instruction.c() != 0,
            },
            Op::InitializeTdz => Self::InitializeLocal {
                slot: window_slot(instruction.imm()),
            },
            Op::Nop { .. } | Op::CloneEnv { .. } | Op::Wide { .. } | Op::LoadConst { .. } |
            Op::StoreVarBinding { .. } | Op::LoadEnvLocal { .. } | Op::StoreEnvLocal { .. } |
            Op::LoadCapture { .. } | Op::StoreCapture { .. } | Op::LoadName { .. } |
            Op::LoadNameCall { .. } | Op::LoadNameTypeof { .. } | Op::ResolveName { .. } |
            Op::LoadResolvedName { .. } | Op::DeleteName { .. } | Op::StoreName { .. } |
            Op::LoadGlobalLexical { .. } | Op::StoreGlobalLexical { .. } |
            Op::StoreResolvedName { .. } | Op::LoadThis { .. } | Op::LoadCallee { .. } |
            Op::LoadImportMeta { .. } | Op::MakeClosure { .. } | Op::MakeArray { .. } |
            Op::MakeConstArray { .. } | Op::StringCaseIndex { .. } | Op::IntCaseIndex { .. } |
            Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. } | Op::MakeObject2 { .. } |
            Op::MakeObjectLiteral { .. } | Op::SuperConstArrayObject2 { .. } |
            Op::GetIterator { .. } | Op::GetAsyncIterator { .. } |
            Op::CreateRegExpLiteral { .. } | Op::IteratorClose { .. } | Op::AppendArray { .. } |
            Op::RequireObjectCoercible { .. } | Op::RequireIteratorResult { .. } |
            Op::SuperCallCheck { .. } | Op::IteratorCleanupPush { .. } |
            Op::IteratorCleanupPop { .. } | Op::ForInNext { .. } | Op::ForInStart { .. } |
            Op::GetEnumerated { .. } | Op::SetFunctionName { .. } |
            Op::SetFunctionNameKey { .. } | Op::Await { .. } | Op::Yield { .. } |
            Op::YieldStar { .. } | Op::GetField { .. } | Op::GetIndex { .. } |
            Op::ToPropertyKey { .. } | Op::ToNumeric { .. } | Op::CopyDataProperties { .. } |
            Op::MarkPrivateName { .. } | Op::DefinePrivateField { .. } | Op::SetField { .. } |
            Op::DefineComputedField { .. } | Op::SetThisField { .. } | Op::SetIndex { .. } |
            Op::DefineArrayElement { .. } | Op::Binary { .. } | Op::IncDec { .. } |
            Op::Unary { .. } | Op::StringConcat { .. } | Op::Delete { .. } |
            Op::CheckPrivate { .. } | Op::PrivateIn { .. } | Op::Move { .. } | Op::Call { .. } |
            Op::CallArray { .. } | Op::CallSpread { .. } | Op::CallKnown { .. } |
            Op::CallMethod { .. } | Op::CallThisMethod { .. } | Op::Construct { .. } |
            Op::Jump { .. } | Op::JumpFalse { .. } | Op::JumpBinaryFalse { .. } |
            Op::Return { .. } | Op::Throw { .. } | Op::NumericAdd { .. } |
            Op::NumericMultiply { .. } | Op::InitializeThis { .. } |
            Op::CacheTemplateObject { .. } | Op::LoadCachedTemplateObject { .. } |
            Op::DefineField { .. } | Op::ValidateClassHeritage { .. } |
            Op::SetFieldStrict { .. } | Op::SetThisFieldStrict { .. } | Op::JumpTrue { .. } |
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
            Op::ConstantFieldsHeld { .. } | Op::WasmSegmentDrop { .. } | Op::TierPrologue { .. } |
            Op::BodyEntry { .. } => return None,
        })
    }
}
