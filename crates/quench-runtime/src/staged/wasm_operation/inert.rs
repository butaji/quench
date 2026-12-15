//! The bytecode classes no integer or float operation names: every `Class` variant `WasmOperation::of_class`
//! leaves to `None`. The named classes are that function's explicit arms; this list is the complement, written once.

/// Every `Class` variant that is not a Wasm integer or float operation (`WasmOperation::of_class` answers `None`).
macro_rules! inert_classes {
    () => {
         Class::AppendArray { .. } | Class::ArgumentGet { .. } | Class::ArgumentsLength { .. } |
         Class::Await { .. } | Class::Binary { .. } | Class::BodyEntry { .. } | Class::Call { .. } |
         Class::CallArray { .. } | Class::CallForwardingArguments { .. } | Class::CallKnown { .. } |
         Class::CallMethod { .. } | Class::CallRest { .. } | Class::CallSpread { .. } |
         Class::CheckPrivate { .. } | Class::CloneEnv { .. } | Class::Construct { .. } |
         Class::CopyDataProperties { .. } | Class::CreateRegExpLiteral { .. } |
         Class::DefineArrayElement { .. } | Class::DefineField { .. } | Class::DefinePrivateField { .. } |
         Class::DefinePropertyRecord { .. } | Class::Delete { .. } | Class::ForInNext { .. } |
         Class::ForInStart { .. } | Class::GetField { .. } | Class::GetIndex { .. } |
         Class::GetIterator { .. } | Class::IncDec { .. } | Class::InitializeTdz { .. } |
         Class::IteratorCall | Class::CloseScope | Class::CountedLoop |
         Class::IteratorCleanupPop { .. } | Class::IteratorCleanupPush { .. } | Class::IteratorClose { .. } |
         Class::Jump { .. } | Class::JumpBinaryFalse { .. } | Class::JumpFalse { .. } | Class::JumpTrue { .. } |
         Class::LoadCallee { .. } | Class::LoadCapture { .. } | Class::LoadConst { .. } |
         Class::LoadEnvLocal { .. } | Class::LoadLocal { .. } | Class::LoadLocalPlain { .. } |
         Class::LoadName { .. } | Class::LoadNameCall { .. } | Class::LoadNameTypeof { .. } |
         Class::LoadThis { .. } | Class::MakeArray { .. } | Class::MakeClosure { .. } |
         Class::MakeConstArray { .. } | Class::MakeObject { .. } | Class::MakeObject2 { .. } |
         Class::MakeObjectLiteral { .. } | Class::MarkPrivateName { .. } | Class::Move { .. } |
         Class::Nop { .. } | Class::NumericAdd { .. } | Class::NumericMultiply { .. } | Class::Other { .. } |
         Class::PrivateIn { .. } | Class::RequireIteratorResult { .. } | Class::RequireObjectCoercible { .. } |
         Class::RestGet { .. } | Class::RestLength { .. } | Class::Return { .. } |
         Class::SetFunctionName { .. } | Class::SetIndex { .. } | Class::StoreCapture { .. } |
         Class::StoreEnvLocal { .. } | Class::StoreLocal { .. } | Class::StoreLocalPlain { .. } |
         Class::StoreName { .. } | Class::StoreVarBinding { .. } | Class::StringCaseIndex { .. } |
         Class::SuperConstArrayObject2 { .. } | Class::Throw { .. } | Class::TierPrologue { .. } |
         Class::ToNumeric { .. } | Class::ToPropertyKey { .. } | Class::Unary { .. } |
         Class::WasmArrayNew { .. } | Class::WasmArrayNewData { .. } | Class::WasmArrayNewDefault { .. } |
         Class::WasmArrayNewElem { .. } | Class::WasmArrayNewFixed { .. } | Class::WasmBranchTable { .. } |
         Class::WasmDescriptorCast { .. } | Class::WasmDescriptorTest { .. } | Class::WasmFillRegisters { .. } |
         Class::WasmGlobalGet { .. } | Class::WasmGlobalSet { .. } | Class::WasmI32AddImmediate { .. } |
         Class::WasmI32AddRegister { .. } | Class::WasmI32Load { .. } | Class::WasmI32Load16S { .. } |
         Class::WasmI32Load16U { .. } | Class::WasmI32Load8S { .. } | Class::WasmI32Load8U { .. } |
         Class::WasmI32SubtractImmediate { .. } | Class::WasmIndirectTarget { .. } |
         Class::WasmInstanceBinding { .. } | Class::WasmJumpI32EqualImmediate { .. } |
         Class::WasmJumpI32NotEqualImmediate { .. } | Class::WasmMemoryAddress { .. } |
         Class::WasmMemoryCopy { .. } | Class::WasmMemoryFill { .. } | Class::WasmMemoryGrow { .. } |
         Class::WasmMemoryInit { .. } | Class::WasmMemoryLoad { .. } | Class::WasmMemorySize { .. } |
         Class::WasmMemoryStore { .. } | Class::WasmRefCast { .. } | Class::WasmRefFunc { .. } |
         Class::WasmRefGetDesc { .. } | Class::WasmRefTest { .. } | Class::WasmReturn64 { .. } |
         Class::WasmSegmentDrop { .. } | Class::WasmSelect { .. } | Class::WasmSimd { .. } |
         Class::WasmSimdShuffle { .. } | Class::WasmTableCopy { .. } | Class::WasmTableFill { .. } |
         Class::WasmTableGet { .. } | Class::WasmTableGrow { .. } | Class::WasmTableInit { .. } |
         Class::WasmTableSet { .. } | Class::WasmTableSize { .. } | Class::WasmUnreachable { .. } |
         Class::Yield { .. } | Class::YieldStar { .. }
    };
}

pub(super) use inert_classes;
