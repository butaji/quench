//! The bytecode rows no call form names: every `Op` variant `CallForm::of` leaves to `None`. A call-family
//! record's form is decided by the explicit arms of `CallForm::of`, and this list is the complement, written once.

/// Every `Op` variant that is not a call-family record (`CallForm::of` answers `None` for it).
macro_rules! inert_ops {
    () => {
        Op::Nop { .. } | Op::CloneEnv { .. } | Op::Wide { .. } | Op::LoadConst { .. } | Op::LoadLocal { .. } |
        Op::StoreLocal { .. } | Op::StoreVarBinding { .. } | Op::LoadEnvLocal { .. } |
        Op::StoreEnvLocal { .. } | Op::LoadCapture { .. } | Op::StoreCapture { .. } | Op::LoadName { .. } |
        Op::LoadNameCall { .. } | Op::LoadNameTypeof { .. } | Op::ResolveName { .. } |
        Op::LoadResolvedName { .. } | Op::DeleteName { .. } | Op::StoreName { .. } |
        Op::StoreResolvedNameStrict { .. } | Op::SetIndexStrict { .. } | Op::DeleteStrict { .. } | Op::IteratorCall { .. } | Op::CloseScope { .. } | Op::CountedLoopPrep { .. } | Op::CountedLoopStep { .. } |
        Op::LoadGlobalLexical { .. } | Op::StoreGlobalLexical { .. } | Op::StoreResolvedName { .. } |
        Op::LoadThis { .. } | Op::LoadCallee { .. } | Op::LoadImportMeta { .. } | Op::MakeClosure { .. } |
        Op::MakeArray { .. } | Op::MakeConstArray { .. } | Op::StringCaseIndex { .. } |
        Op::IntCaseIndex { .. } | Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. } |
        Op::MakeObject2 { .. } | Op::MakeObjectLiteral { .. } | Op::SuperConstArrayObject2 { .. } |
        Op::GetIterator { .. } | Op::GetAsyncIterator { .. } | Op::CreateRegExpLiteral { .. } |
        Op::IteratorClose { .. } | Op::AppendArray { .. } | Op::RequireObjectCoercible { .. } |
        Op::RequireIteratorResult { .. } | Op::SuperCallCheck { .. } | Op::IteratorCleanupPush { .. } |
        Op::IteratorCleanupPop { .. } | Op::ForInNext { .. } | Op::ForInStart { .. } |
        Op::GetEnumerated { .. } | Op::SetFunctionName { .. } | Op::SetFunctionNameKey { .. } |
        Op::InitializeTdz { .. } | Op::Await { .. } | Op::Yield { .. } | Op::YieldStar { .. } |
        Op::GetField { .. } | Op::GetIndex { .. } | Op::ToPropertyKey { .. } | Op::ToNumeric { .. } |
        Op::CopyDataProperties { .. } | Op::MarkPrivateName { .. } | Op::DefinePrivateField { .. } |
        Op::SetField { .. } | Op::DefineComputedField { .. } | Op::SetThisField { .. } | Op::SetIndex { .. } |
        Op::DefineArrayElement { .. } | Op::Binary { .. } | Op::IncDec { .. } | Op::Unary { .. } |
        Op::StringConcat { .. } | Op::Delete { .. } | Op::CheckPrivate { .. } | Op::PrivateIn { .. } |
        Op::Move { .. } | Op::CountedLoopPrep | Op::CountedLoopStep | Op::Jump { .. } | Op::JumpFalse { .. } | Op::JumpBinaryFalse { .. } |
        Op::Return { .. } | Op::Throw { .. } | Op::NumericAdd { .. } | Op::NumericMultiply { .. } |
        Op::InitializeThis { .. } | Op::CacheTemplateObject { .. } | Op::LoadCachedTemplateObject { .. } |
        Op::DefineField { .. } | Op::ValidateClassHeritage { .. } | Op::SetFieldStrict { .. } |
        Op::SetThisFieldStrict { .. } | Op::LoadLocalPlain { .. } | Op::StoreLocalPlain { .. } |
        Op::JumpTrue { .. } | Op::WasmI32Add { .. } | Op::WasmI32Subtract { .. } |
        Op::WasmI32Multiply { .. } | Op::WasmI32DivideSigned { .. } | Op::WasmI32DivideUnsigned { .. } |
        Op::WasmI32RemainderSigned { .. } | Op::WasmI32RemainderUnsigned { .. } | Op::WasmI32And { .. } |
        Op::WasmI32Or { .. } | Op::WasmI32Xor { .. } | Op::WasmI32ShiftLeft { .. } |
        Op::WasmI32ShiftRightSigned { .. } | Op::WasmI32ShiftRightUnsigned { .. } |
        Op::WasmI32RotateLeft { .. } | Op::WasmI32RotateRight { .. } | Op::WasmI32Equal { .. } |
        Op::WasmI32NotEqual { .. } | Op::WasmI32LessSigned { .. } | Op::WasmI32LessUnsigned { .. } |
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
        Op::WasmI32LessEqualUnsignedImmediate { .. } | Op::WasmI32GreaterEqualSignedImmediate { .. } |
        Op::WasmI32GreaterEqualUnsignedImmediate { .. } | Op::WasmI32ShiftRightUnsignedAndImmediate { .. } |
        Op::WasmI32AddImmediateJumpNonZero { .. } | Op::WasmInstanceBinding { .. } |
        Op::WasmFillRegisters { .. } | Op::WasmSelect { .. } | Op::WasmJumpI32Zero { .. } |
        Op::WasmJumpI32NonZero { .. } | Op::WasmBranchTable { .. } | Op::WasmJumpI32Equal { .. } |
        Op::WasmJumpI32NotEqual { .. } | Op::WasmJumpI32LessSigned { .. } |
        Op::WasmJumpI32LessUnsigned { .. } | Op::WasmJumpI32GreaterSigned { .. } |
        Op::WasmJumpI32GreaterUnsigned { .. } | Op::WasmJumpI32LessEqualSigned { .. } |
        Op::WasmJumpI32LessEqualUnsigned { .. } | Op::WasmJumpI32GreaterEqualSigned { .. } |
        Op::WasmJumpI32GreaterEqualUnsigned { .. } | Op::WasmJumpI32EqualImmediate { .. } |
        Op::WasmJumpI32NotEqualImmediate { .. } | Op::WasmJumpI32LessSignedImmediate { .. } |
        Op::WasmJumpI32LessUnsignedImmediate { .. } | Op::WasmJumpI32GreaterSignedImmediate { .. } |
        Op::WasmJumpI32GreaterUnsignedImmediate { .. } | Op::WasmJumpI32LessEqualSignedImmediate { .. } |
        Op::WasmJumpI32LessEqualUnsignedImmediate { .. } | Op::WasmJumpI32GreaterEqualSignedImmediate { .. } |
        Op::WasmJumpI32GreaterEqualUnsignedImmediate { .. } | Op::WasmI32Unary { .. } |
        Op::WasmI64Binary { .. } | Op::WasmI64BinaryImmediate { .. } | Op::WasmI64Unary { .. } |
        Op::WasmI64BinaryRaw { .. } | Op::WasmI64BinaryImmediateRaw { .. } | Op::WasmI64UnaryRaw { .. } |
        Op::WasmF64BinaryRaw { .. } | Op::WasmF64UnaryRaw { .. } | Op::WasmReturn64 { .. } |
        Op::WasmScalarConvert { .. } | Op::WasmF32Binary { .. } | Op::WasmF32Unary { .. } |
        Op::WasmF64Binary { .. } | Op::WasmF64Unary { .. } | Op::WasmTableInit { .. } |
        Op::WasmIndirectTarget { .. } | Op::WasmGlobalGet { .. } | Op::WasmGlobalSet { .. } |
        Op::WasmRefFunc { .. } | Op::WasmRefIsNull { .. } | Op::WasmTableSize { .. } |
        Op::WasmTableGet { .. } | Op::WasmTableSet { .. } | Op::WasmTableGrow { .. } |
        Op::WasmTableFill { .. } | Op::WasmTableCopy { .. } | Op::WasmMemoryInit { .. } |
        Op::WasmMemoryCopy { .. } | Op::WasmMemoryFill { .. } | Op::WasmMemoryAddress { .. } |
        Op::WasmMemoryLoad { .. } | Op::WasmMemoryStore { .. } | Op::WasmI32Load { .. } |
        Op::WasmI64Load { .. } | Op::WasmF32Load { .. } | Op::WasmF64Load { .. } | Op::WasmI32Load8S { .. } |
        Op::WasmI32Load8U { .. } | Op::WasmI32Load16S { .. } | Op::WasmI32Load16U { .. } |
        Op::WasmI64Load8S { .. } | Op::WasmI64Load8U { .. } | Op::WasmI64Load16S { .. } |
        Op::WasmI64Load16U { .. } | Op::WasmI64Load32S { .. } | Op::WasmI64Load32U { .. } |
        Op::WasmI32Store { .. } | Op::WasmI64Store { .. } | Op::WasmF32Store { .. } |
        Op::WasmF64Store { .. } | Op::WasmI32Store8 { .. } | Op::WasmI32Store16 { .. } |
        Op::WasmI64Store8 { .. } | Op::WasmI64Store16 { .. } | Op::WasmI64Store32 { .. } |
        Op::WasmMemorySize { .. } | Op::WasmMemoryGrow { .. } | Op::WasmUnreachable { .. } |
        Op::WasmSimd { .. } | Op::WasmSimdShuffle { .. } | Op::DefinePropertyRecord { .. } |
        Op::WasmRefAsNonNull { .. } | Op::WasmI31 { .. } | Op::WasmRefTest { .. } | Op::WasmRefCast { .. } |
        Op::WasmRefEq { .. } | Op::WasmStructNew { .. } | Op::WasmStructNewDefault { .. } |
        Op::WasmStructGet { .. } | Op::WasmStructGetS { .. } | Op::WasmStructGetU { .. } |
        Op::WasmStructSet { .. } | Op::WasmStructGetRaw { .. } | Op::WasmStructSetRaw { .. } |
        Op::WasmArrayNew { .. } | Op::WasmArrayNewDefault { .. } | Op::WasmArrayNewFixed { .. } |
        Op::WasmArrayLen { .. } | Op::WasmArrayGet { .. } | Op::WasmArrayGetS { .. } |
        Op::WasmArrayGetU { .. } | Op::WasmArraySet { .. } | Op::WasmArrayGetRaw { .. } |
        Op::WasmArraySetRaw { .. } | Op::WasmExternalConversion { .. } | Op::WasmArrayFill { .. } |
        Op::WasmArrayCopy { .. } | Op::WasmArrayNewData { .. } | Op::WasmArrayNewElem { .. } |
        Op::WasmArrayInitData { .. } | Op::WasmArrayInitElem { .. } | Op::WasmExceptionNew { .. } |
        Op::WasmExceptionMatch { .. } | Op::WasmExceptionPayload { .. } | Op::WasmThrowRef { .. } |
        Op::WasmStructNewDesc { .. } | Op::WasmStructNewDefaultDesc { .. } | Op::WasmRefGetDesc { .. } |
        Op::WasmDescriptorTest { .. } | Op::WasmDescriptorCast { .. } | Op::WasmAtomicAccess { .. } |
        Op::WasmAtomicFence { .. } | Op::SetFunctionDebugName { .. } | Op::ArgumentsLength { .. } |
        Op::ArgumentGet { .. } | Op::RestLength { .. } | Op::RestGet { .. } | Op::CallFirstChunk { .. } |
        Op::ConstantFieldsHeld { .. } | Op::WasmSegmentDrop { .. } | Op::TierPrologue { .. } |
        Op::BodyEntry { .. }
    };
}

pub(super) use inert_ops;
