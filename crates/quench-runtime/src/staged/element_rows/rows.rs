//! The complements of the element rows: the opcodes and the operations no element row names, each written once.
//! `decode_element` and `step_of` name their rows explicitly and take these for the rest.

/// Every bytecode opcode but `GetIndex` and `SetIndex`, the element rows `decode_element` reads.
#[cfg(not(stencil_build))]
macro_rules! non_element_ops {
    () => {
         Op::AppendArray { .. } | Op::ArgumentGet { .. } | Op::ArgumentsLength { .. } | Op::Await { .. } |
         Op::Binary { .. } | Op::BodyEntry { .. } | Op::CacheTemplateObject { .. } | Op::Call { .. } |
         Op::CallArray { .. } | Op::CallFirstChunk { .. } | Op::CallForwardingArguments { .. } |
         Op::CallKnown { .. } | Op::CallMethod { .. } | Op::CallRest { .. } | Op::CallSpread { .. } |
         Op::CallThisMethod { .. } | Op::CheckPrivate { .. } | Op::CloneEnv { .. } |
         Op::ConstantFieldsHeld { .. } | Op::Construct { .. } | Op::CopyDataProperties { .. } |
         Op::CreateRegExpLiteral { .. } | Op::DefineArrayElement { .. } | Op::DefineComputedField { .. } |
         Op::DefineField { .. } | Op::DefinePrivateField { .. } | Op::DefinePropertyRecord { .. } |
         Op::Delete { .. } | Op::DeleteName { .. } | Op::ForInNext { .. } | Op::ForInStart { .. } |
         Op::GetAsyncIterator { .. } | Op::GetEnumerated { .. } | Op::GetField { .. } | Op::GetIterator { .. } |
         Op::IncDec { .. } | Op::InitializeTdz { .. } | Op::InitializeThis { .. } | Op::IntCaseIndex { .. } |
         Op::IteratorCleanupPop { .. } | Op::IteratorCleanupPush { .. } | Op::IteratorClose { .. } |
         Op::Jump { .. } | Op::JumpBinaryFalse { .. } | Op::JumpFalse { .. } | Op::JumpTrue { .. } |
         Op::LoadCachedTemplateObject { .. } | Op::LoadCallee { .. } | Op::LoadCapture { .. } |
         Op::LoadConst { .. } | Op::LoadEnvLocal { .. } | Op::LoadGlobalLexical { .. } |
         Op::LoadImportMeta { .. } | Op::LoadLocal { .. } | Op::LoadLocalPlain { .. } | Op::LoadName { .. } |
         Op::LoadNameCall { .. } | Op::LoadNameTypeof { .. } | Op::LoadResolvedName { .. } |
         Op::LoadThis { .. } | Op::MakeArray { .. } | Op::MakeClosure { .. } | Op::MakeConstArray { .. } |
         Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. } | Op::MakeObject2 { .. } |
         Op::MakeObjectLiteral { .. } | Op::MarkPrivateName { .. } | Op::Move { .. } | Op::Nop { .. } |
         Op::NumericAdd { .. } | Op::NumericMultiply { .. } | Op::PrivateIn { .. } |
         Op::RequireIteratorResult { .. } | Op::RequireObjectCoercible { .. } | Op::ResolveName { .. } |
         Op::RestGet { .. } | Op::RestLength { .. } | Op::Return { .. } | Op::SetField { .. } |
         Op::SetFieldStrict { .. } | Op::SetFunctionDebugName { .. } | Op::SetFunctionName { .. } |
         Op::SetFunctionNameKey { .. } | Op::SetThisField { .. } | Op::SetThisFieldStrict { .. } |
         Op::StoreCapture { .. } | Op::StoreEnvLocal { .. } | Op::StoreGlobalLexical { .. } |
         Op::StoreLocal { .. } | Op::StoreLocalPlain { .. } | Op::StoreName { .. } |
         Op::StoreResolvedName { .. } | Op::StoreVarBinding { .. } | Op::StringCaseIndex { .. } |
         Op::StringConcat { .. } | Op::SuperCallCheck { .. } | Op::SuperConstArrayObject2 { .. } |
         Op::Throw { .. } | Op::TierPrologue { .. } | Op::ToNumeric { .. } | Op::ToPropertyKey { .. } |
         Op::Unary { .. } | Op::ValidateClassHeritage { .. } | Op::WasmArrayCopy { .. } |
         Op::WasmArrayFill { .. } | Op::WasmArrayGet { .. } | Op::WasmArrayGetRaw { .. } |
         Op::WasmArrayGetS { .. } | Op::WasmArrayGetU { .. } | Op::WasmArrayInitData { .. } |
         Op::WasmArrayInitElem { .. } | Op::WasmArrayLen { .. } | Op::WasmArrayNew { .. } |
         Op::WasmArrayNewData { .. } | Op::WasmArrayNewDefault { .. } | Op::WasmArrayNewElem { .. } |
         Op::WasmArrayNewFixed { .. } | Op::WasmArraySet { .. } | Op::WasmArraySetRaw { .. } |
         Op::WasmAtomicAccess { .. } | Op::WasmAtomicFence { .. } | Op::WasmBranchTable { .. } |
         Op::WasmDescriptorCast { .. } | Op::WasmDescriptorTest { .. } | Op::WasmExceptionMatch { .. } |
         Op::WasmExceptionNew { .. } | Op::WasmExceptionPayload { .. } | Op::WasmExternalConversion { .. } |
         Op::WasmF32Binary { .. } | Op::WasmF32Load { .. } | Op::WasmF32Store { .. } | Op::WasmF32Unary { .. } |
         Op::WasmF64Binary { .. } | Op::WasmF64BinaryRaw { .. } | Op::WasmF64Load { .. } |
         Op::WasmF64Store { .. } | Op::WasmF64Unary { .. } | Op::WasmF64UnaryRaw { .. } |
         Op::WasmFillRegisters { .. } | Op::WasmGlobalGet { .. } | Op::WasmGlobalSet { .. } |
         Op::WasmI31 { .. } | Op::WasmI32Add { .. } | Op::WasmI32AddImmediate { .. } |
         Op::WasmI32AddImmediateJumpNonZero { .. } | Op::WasmI32And { .. } | Op::WasmI32AndImmediate { .. } |
         Op::WasmI32DivideSigned { .. } | Op::WasmI32DivideSignedImmediate { .. } |
         Op::WasmI32DivideUnsigned { .. } | Op::WasmI32DivideUnsignedImmediate { .. } |
         Op::WasmI32Equal { .. } | Op::WasmI32EqualImmediate { .. } | Op::WasmI32GreaterEqualSigned { .. } |
         Op::WasmI32GreaterEqualSignedImmediate { .. } | Op::WasmI32GreaterEqualUnsigned { .. } |
         Op::WasmI32GreaterEqualUnsignedImmediate { .. } | Op::WasmI32GreaterSigned { .. } |
         Op::WasmI32GreaterSignedImmediate { .. } | Op::WasmI32GreaterUnsigned { .. } |
         Op::WasmI32GreaterUnsignedImmediate { .. } | Op::WasmI32LessEqualSigned { .. } |
         Op::WasmI32LessEqualSignedImmediate { .. } | Op::WasmI32LessEqualUnsigned { .. } |
         Op::WasmI32LessEqualUnsignedImmediate { .. } | Op::WasmI32LessSigned { .. } |
         Op::WasmI32LessSignedImmediate { .. } | Op::WasmI32LessUnsigned { .. } |
         Op::WasmI32LessUnsignedImmediate { .. } | Op::WasmI32Load { .. } | Op::WasmI32Load16S { .. } |
         Op::WasmI32Load16U { .. } | Op::WasmI32Load8S { .. } | Op::WasmI32Load8U { .. } |
         Op::WasmI32Multiply { .. } | Op::WasmI32MultiplyImmediate { .. } | Op::WasmI32NotEqual { .. } |
         Op::WasmI32NotEqualImmediate { .. } | Op::WasmI32Or { .. } | Op::WasmI32OrImmediate { .. } |
         Op::WasmI32RemainderSigned { .. } | Op::WasmI32RemainderSignedImmediate { .. } |
         Op::WasmI32RemainderUnsigned { .. } | Op::WasmI32RemainderUnsignedImmediate { .. } |
         Op::WasmI32RotateLeft { .. } | Op::WasmI32RotateLeftImmediate { .. } | Op::WasmI32RotateRight { .. } |
         Op::WasmI32RotateRightImmediate { .. } | Op::WasmI32ShiftLeft { .. } |
         Op::WasmI32ShiftLeftImmediate { .. } | Op::WasmI32ShiftRightSigned { .. } |
         Op::WasmI32ShiftRightSignedImmediate { .. } | Op::WasmI32ShiftRightUnsigned { .. } |
         Op::WasmI32ShiftRightUnsignedAndImmediate { .. } | Op::WasmI32ShiftRightUnsignedImmediate { .. } |
         Op::WasmI32Store { .. } | Op::WasmI32Store16 { .. } | Op::WasmI32Store8 { .. } |
         Op::WasmI32Subtract { .. } | Op::WasmI32SubtractImmediate { .. } | Op::WasmI32Unary { .. } |
         Op::WasmI32Xor { .. } | Op::WasmI32XorImmediate { .. } | Op::WasmI64Binary { .. } |
         Op::WasmI64BinaryImmediate { .. } | Op::WasmI64BinaryImmediateRaw { .. } |
         Op::WasmI64BinaryRaw { .. } | Op::WasmI64Load { .. } | Op::WasmI64Load16S { .. } |
         Op::WasmI64Load16U { .. } | Op::WasmI64Load32S { .. } | Op::WasmI64Load32U { .. } |
         Op::WasmI64Load8S { .. } | Op::WasmI64Load8U { .. } | Op::WasmI64Store { .. } |
         Op::WasmI64Store16 { .. } | Op::WasmI64Store32 { .. } | Op::WasmI64Store8 { .. } |
         Op::WasmI64Unary { .. } | Op::WasmI64UnaryRaw { .. } | Op::WasmIndirectTarget { .. } |
         Op::WasmInstanceBinding { .. } | Op::WasmJumpI32Equal { .. } | Op::WasmJumpI32EqualImmediate { .. } |
         Op::WasmJumpI32GreaterEqualSigned { .. } | Op::WasmJumpI32GreaterEqualSignedImmediate { .. } |
         Op::WasmJumpI32GreaterEqualUnsigned { .. } | Op::WasmJumpI32GreaterEqualUnsignedImmediate { .. } |
         Op::WasmJumpI32GreaterSigned { .. } | Op::WasmJumpI32GreaterSignedImmediate { .. } |
         Op::WasmJumpI32GreaterUnsigned { .. } | Op::WasmJumpI32GreaterUnsignedImmediate { .. } |
         Op::WasmJumpI32LessEqualSigned { .. } | Op::WasmJumpI32LessEqualSignedImmediate { .. } |
         Op::WasmJumpI32LessEqualUnsigned { .. } | Op::WasmJumpI32LessEqualUnsignedImmediate { .. } |
         Op::WasmJumpI32LessSigned { .. } | Op::WasmJumpI32LessSignedImmediate { .. } |
         Op::WasmJumpI32LessUnsigned { .. } | Op::WasmJumpI32LessUnsignedImmediate { .. } |
         Op::WasmJumpI32NonZero { .. } | Op::WasmJumpI32NotEqual { .. } |
         Op::WasmJumpI32NotEqualImmediate { .. } | Op::WasmJumpI32Zero { .. } | Op::WasmMemoryAddress { .. } |
         Op::WasmMemoryCopy { .. } | Op::WasmMemoryFill { .. } | Op::WasmMemoryGrow { .. } |
         Op::WasmMemoryInit { .. } | Op::WasmMemoryLoad { .. } | Op::WasmMemorySize { .. } |
         Op::WasmMemoryStore { .. } | Op::WasmRefAsNonNull { .. } | Op::WasmRefCast { .. } |
         Op::WasmRefEq { .. } | Op::WasmRefFunc { .. } | Op::WasmRefGetDesc { .. } | Op::WasmRefIsNull { .. } |
         Op::WasmRefTest { .. } | Op::WasmReturn64 { .. } | Op::WasmScalarConvert { .. } |
         Op::WasmSegmentDrop { .. } | Op::WasmSelect { .. } | Op::WasmSimd { .. } | Op::WasmSimdShuffle { .. } |
         Op::WasmStructGet { .. } | Op::WasmStructGetRaw { .. } | Op::WasmStructGetS { .. } |
         Op::WasmStructGetU { .. } | Op::WasmStructNew { .. } | Op::WasmStructNewDefault { .. } |
         Op::WasmStructNewDefaultDesc { .. } | Op::WasmStructNewDesc { .. } | Op::WasmStructSet { .. } |
         Op::WasmStructSetRaw { .. } | Op::WasmTableCopy { .. } | Op::WasmTableFill { .. } |
         Op::WasmTableGet { .. } | Op::WasmTableGrow { .. } | Op::WasmTableInit { .. } |
         Op::WasmTableSet { .. } | Op::WasmTableSize { .. } | Op::WasmThrowRef { .. } |
         Op::WasmUnreachable { .. } | Op::Wide { .. } | Op::Yield { .. } | Op::YieldStar { .. }
    };
}

/// Every `Operation` variant but `ElementRead`, `ElementReadOperand` and `ElementWrite`.
macro_rules! non_element_rows {
    () => {
         Operation::AddSite { .. } | Operation::Allocate { .. } | Operation::ArgumentGet { .. } |
         Operation::ArgumentsLength { .. } | Operation::ArrayAppend { .. } | Operation::ArrayLength { .. } |
         Operation::BackEdge { .. } | Operation::Binary { .. } | Operation::BodyEntry { .. } |
         Operation::BranchTable { .. } | Operation::Call { .. } | Operation::CloneEnv { .. } |
         Operation::CompareJump { .. } | Operation::DefineElement { .. } | Operation::Delete { .. } |
         Operation::DirectArray { .. } | Operation::EnumeratedGet { .. } | Operation::Equality { .. } |
         Operation::FieldAdd { .. } | Operation::FieldGetHost { .. } | Operation::FieldStoreMiss { .. } |
         Operation::ForInNext { .. } | Operation::GetField { .. } | Operation::GlobalLexicalLoad { .. } |
         Operation::GlobalLexicalStore { .. } | Operation::GlobalTypeof { .. } | Operation::GlobalWrite { .. } |
         Operation::GuardDeclared { .. } | Operation::GuardIdentity { .. } | Operation::GuardPrototype { .. } |
         Operation::GuardRealm { .. } | Operation::GuardShape { .. } | Operation::GuardStores { .. } |
         Operation::IncDecLocal { .. } | Operation::IndexGetHost { .. } | Operation::IndexSetHelper { .. } |
         Operation::IndexWrite { .. } | Operation::InitializeLocal { .. } | Operation::InstanceOf { .. } |
         Operation::IteratorCleanupPop { .. } | Operation::IteratorCleanupPush { .. } | Operation::Jump { .. } |
         Operation::JumpIf { .. } | Operation::LoadCallee { .. } | Operation::LoadCapture { .. } |
         Operation::LoadConst { .. } | Operation::LoadEnvLocal { .. } | Operation::LoadLocalChecked { .. } |
         Operation::LoadLocalPlain { .. } | Operation::LoadName { .. } | Operation::LoadThis { .. } |
         Operation::LogicalNot { .. } | Operation::Move { .. } | Operation::NamingSite { .. } |
         Operation::Nop { .. } | Operation::Number { .. } | Operation::Prologue { .. } |
         Operation::PropertyKey { .. } | Operation::Protocol { .. } | Operation::RequireIteratorResult { .. } |
         Operation::RequireObjectCoercible { .. } | Operation::Return { .. } | Operation::Safepoint { .. } |
         Operation::SetField { .. } | Operation::SetFunctionName { .. } | Operation::SpreadCall { .. } |
         Operation::StoreCapture { .. } | Operation::StoreEnvLocal { .. } | Operation::StoreField { .. } |
         Operation::StoreLocalChecked { .. } | Operation::StoreLocalPlain { .. } |
         Operation::StringCaseIndex { .. } | Operation::SuperCall { .. } |
         Operation::SuperConstArrayObject2 { .. } | Operation::Suspend { .. } | Operation::Throw { .. } |
         Operation::TypedLength { .. } | Operation::TypeofIndex { .. } | Operation::TypeofString { .. } |
         Operation::TypeofTest { .. } | Operation::Unary { .. } | Operation::Void { .. } |
         Operation::WasmAccess { .. } | Operation::WasmFloat { .. } | Operation::WasmInt { .. } |
         Operation::WasmJump { .. } | Operation::WasmState { .. } | Operation::WasmVector { .. }
    };
}

#[cfg(not(stencil_build))]
pub(super) use non_element_ops;
pub(super) use non_element_rows;
