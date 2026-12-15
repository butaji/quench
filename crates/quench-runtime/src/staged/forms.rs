//! The forms of a call instruction as data: where its callee, receiver and arguments live and
//! where its result goes. A form is decoded once from the record and the function's tables
//! (`DecodeContext`); the call protocol (`protocol`, `invoke`) reads these and never the opcode:
//!
//! - a callee is a register, a function the record names (`CallKnown`), or a method the site
//!   names, which the receiver's property rows load;
//! - a receiver is a register, the activation's `this` (through an optional field path), the
//!   `undefined` of a known call, or the object a construction's plan allocates;
//! - the arguments are a window of consecutive registers, or a list of registers the call
//!   records keep.

#[cfg(not(stencil_build))]
use super::DecodeContext;
use crate::bytecode::Register;
#[cfg(not(stencil_build))]
use crate::bytecode::{ConstructArguments, ImmediateLayout, Op, RETURN_REGISTER, WideInstruction};

/// The row of a plain call: a call through a callee register, a receiver register and a window
/// of arguments. `CallForm::of` reads its record as `CallForm::Plain` (the call arm), and
/// `Invocation::operands` reads the same record's callee and receiver.
#[cfg(not(stencil_build))]
pub const PLAIN_CALL_ROW: u16 = Op::Call as u16;

/// A function of the running program, by its index (`CallKnown`).
pub type FunctionId = u16;

/// The registers a method call passes: `count` entries of the program's method arguments from
/// `start`, in the order the arguments are passed, not necessarily consecutive.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct RegisterList {
    pub start: u32,
    pub count: u16,
}

impl RegisterList {
    /// The registers the list names in `records`; none where the records do not hold them.
    pub fn registers(self, records: &[Register]) -> &[Register] {
        let start = self.start as usize;
        records
            .get(start..start + usize::from(self.count))
            .unwrap_or(&[])
    }
}

/// Where a call's arguments are.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Arguments {
    /// `count` consecutive registers from `first`.
    Window { first: Register, count: u16 },
    /// The registers of a call record's list.
    List(RegisterList),
}

impl Arguments {
    /// How many arguments the call passes.
    #[inline]
    pub const fn count(self) -> u16 {
        match self {
            Self::Window { count, .. } | Self::List(RegisterList { count, .. }) => count,
        }
    }

    /// The registers the arguments name: a window's consecutive ones, or the list's in `records`.
    pub fn registers(self, records: &[Register]) -> impl DoubleEndedIterator<Item = Register> + Clone + '_ {
        let (window, listed) = match self {
            Self::Window { first, count } => (first..first + count, &[][..]),
            Self::List(list) => (0..0, list.registers(records)),
        };
        window.chain(listed.iter().copied())
    }

    /// The first register past a window; a list's registers are the call records' to name.
    pub(crate) const fn window_end(self) -> u32 {
        match self {
            Self::Window { first, count } => first as u32 + count as u32,
            Self::List(_) => 0,
        }
    }
}

/// Where a call's callee comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Callee {
    /// The value of a register, whose identity the call binds to or checks.
    Register(Register),
    /// A function of the program the record names: its identity is a static operand.
    Known(FunctionId),
    /// The property `atom` of the receiver, through method site `site`.
    Method { atom: u32, site: u32 },
}

/// Where a call's receiver comes from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Receiver {
    Register(Register),
    /// The activation's `this`, or the field of it a path reads (an atom and its cache site).
    This {
        path: Option<(u32, u16)>,
    },
    /// `undefined`: a known function is called with no receiver.
    Undefined,
    /// The object a construction's plan allocates.
    Allocated,
    /// The base a read met, whose accessor the call is (a getter's receiver): a value, not an
    /// operand, which the frame holds (`CallFrame::call_base`).
    Base,
}

/// The static operands of a call instruction: its callee, receiver and arguments, and where its
/// result goes.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Invocation {
    pub callee: Callee,
    pub receiver: Receiver,
    pub arguments: Arguments,
    pub result: Register,
    /// Whether the call's completion is its activation's: the call returns its callee's value.
    pub returns: bool,
    /// Whether the window's last argument is the caller's `arguments`, which the activation keeps
    /// as values (`CallForwardingArguments`).
    pub forwards: bool,
}

/// What a tier fixes around its calls: the registers its code holds, whether it completes its
/// activations by status (a call may return its callee's completion), whether its call reads the
/// values a forwarding call keeps, and whether its VM call reads the forms beyond a register
/// window (a known function, a method site).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct CallFacts {
    pub registers: u16,
    pub activates: bool,
    pub forwarding: bool,
    pub forms: bool,
}

impl CallFacts {
    /// Whether the tier holds `register`.
    pub(crate) const fn holds(self, register: Register) -> bool {
        register < self.registers
    }
}

impl Invocation {
    #[cfg(not(stencil_build))]
    /// The operands of `instruction`, read with the tables of `context`; `None` for any form no
    /// row runs: an eval, which the host decides, a super construction, and an array of arguments.
    #[inline(always)]
    pub fn of(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Self> {
        let (callee, receiver, arguments) = Self::operands(instruction, context)?;
        matches!(instruction.result_flags(), 0 | RETURN_REGISTER).then(|| Self {
            callee,
            receiver,
            arguments,
            result: instruction.result_register(),
            returns: instruction.returns_from_frame(),
            forwards: matches!(CallForm::of(instruction), Some(CallForm::Forwarding)),
        })
    }

    #[cfg(not(stencil_build))]
    #[inline(always)]
    fn operands(
        instruction: WideInstruction,
        context: DecodeContext<'_>,
    ) -> Option<(Callee, Receiver, Arguments)> {
        match instruction.op() {
            Op::Call | Op::CallForwardingArguments => Self::call(instruction),
            Op::CallKnown => Some(Self::known(instruction)),
            Op::CallMethod | Op::CallThisMethod => Self::method(instruction, context),
            Op::Construct => Self::construction(instruction),
            Op::Nop { .. } | Op::CloneEnv { .. } | Op::Wide { .. } | Op::LoadConst { .. } |
            Op::LoadLocal { .. } | Op::StoreLocal { .. } | Op::StoreVarBinding { .. } |
            Op::LoadEnvLocal { .. } | Op::StoreEnvLocal { .. } | Op::LoadCapture { .. } |
            Op::StoreCapture { .. } | Op::LoadName { .. } | Op::LoadNameCall { .. } |
            Op::LoadNameTypeof { .. } | Op::ResolveName { .. } | Op::LoadResolvedName { .. } |
            Op::DeleteName { .. } | Op::StoreName { .. } | Op::LoadGlobalLexical { .. } |
            Op::StoreGlobalLexical { .. } | Op::StoreResolvedName { .. } | Op::LoadThis { .. } |
            Op::LoadCallee { .. } | Op::LoadImportMeta { .. } | Op::MakeClosure { .. } |
            Op::MakeArray { .. } | Op::MakeConstArray { .. } | Op::StringCaseIndex { .. } |
            Op::IntCaseIndex { .. } | Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. } |
            Op::MakeObject2 { .. } | Op::MakeObjectLiteral { .. } |
            Op::SuperConstArrayObject2 { .. } | Op::GetIterator { .. } |
            Op::GetAsyncIterator { .. } | Op::CreateRegExpLiteral { .. } |
            Op::IteratorClose { .. } | Op::AppendArray { .. } |
            Op::RequireObjectCoercible { .. } | Op::RequireIteratorResult { .. } |
            Op::SuperCallCheck { .. } | Op::IteratorCleanupPush { .. } |
            Op::IteratorCleanupPop { .. } | Op::ForInNext { .. } | Op::ForInStart { .. } |
            Op::GetEnumerated { .. } | Op::SetFunctionName { .. } |
            Op::SetFunctionNameKey { .. } | Op::InitializeTdz { .. } | Op::Await { .. } |
            Op::Yield { .. } | Op::YieldStar { .. } | Op::GetField { .. } | Op::GetIndex { .. } |
            Op::ToPropertyKey { .. } | Op::ToNumeric { .. } | Op::CopyDataProperties { .. } |
            Op::MarkPrivateName { .. } | Op::DefinePrivateField { .. } | Op::SetField { .. } |
            Op::DefineComputedField { .. } | Op::SetThisField { .. } | Op::SetIndex { .. } |
            Op::DefineArrayElement { .. } | Op::Binary { .. } | Op::IncDec { .. } |
            Op::Unary { .. } | Op::StringConcat { .. } | Op::Delete { .. } |
            Op::CheckPrivate { .. } | Op::PrivateIn { .. } | Op::Move { .. } |
            Op::CallArray { .. } | Op::CallSpread { .. } | Op::Jump { .. } |
            Op::JumpFalse { .. } | Op::JumpBinaryFalse { .. } | Op::Return { .. } |
            Op::Throw { .. } | Op::NumericAdd { .. } | Op::NumericMultiply { .. } |
            Op::InitializeThis { .. } | Op::CacheTemplateObject { .. } |
            Op::LoadCachedTemplateObject { .. } | Op::DefineField { .. } |
            Op::ValidateClassHeritage { .. } | Op::SetFieldStrict { .. } |
            Op::SetThisFieldStrict { .. } | Op::LoadLocalPlain { .. } |
            Op::StoreLocalPlain { .. } | Op::JumpTrue { .. } | Op::WasmI32Add { .. } |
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
            Op::BodyEntry { .. } => None,
        }
    }

    #[cfg(not(stencil_build))]
    /// A call through registers: the callee, receiver and a window of arguments; `None` for an
    /// eval, which the host decides.
    #[inline(always)]
    fn call(instruction: WideInstruction) -> Option<(Callee, Receiver, Arguments)> {
        let imm = instruction.imm();
        (!instruction.direct_eval() && !instruction.parameter_eval()).then(|| {
            (
                Callee::Register(instruction.register_b()),
                Receiver::Register(instruction.register_c()),
                Arguments::Window {
                    first: ImmediateLayout::call_window_base(imm),
                    count: ImmediateLayout::argument_count(imm),
                },
            )
        })
    }

    #[cfg(not(stencil_build))]
    /// A call of a function the record names: no receiver, the window the record names.
    fn known(instruction: WideInstruction) -> (Callee, Receiver, Arguments) {
        let window = instruction.call_window();
        (
            Callee::Known(instruction.known_function_index()),
            Receiver::Undefined,
            Arguments::Window {
                first: window.base,
                count: window.count,
            },
        )
    }

    #[cfg(not(stencil_build))]
    /// A construction with its arguments in registers; `None` for `super(...)` and an array of arguments.
    fn construction(instruction: WideInstruction) -> Option<(Callee, Receiver, Arguments)> {
        match instruction.construct_arguments() {
            ConstructArguments::Registers(window) if !instruction.is_super_construct() => Some((
                Callee::Register(instruction.register_b()),
                Receiver::Allocated,
                Arguments::Window {
                    first: window.base,
                    count: window.count,
                },
            )),
            ConstructArguments::Registers { .. } | ConstructArguments::Array { .. } => None,
        }
    }

    #[cfg(not(stencil_build))]
    /// A method call: the receiver and the method atom come from the method site, the arguments
    /// from its call record.
    fn method(
        instruction: WideInstruction,
        context: DecodeContext<'_>,
    ) -> Option<(Callee, Receiver, Arguments)> {
        let index = instruction.method_site_index();
        let site = context.method_site(index)?;
        let receiver = match instruction.op() {
            Op::CallMethod => Receiver::Register(instruction.register_b()),
            Op::Nop { .. } | Op::CloneEnv { .. } | Op::Wide { .. } | Op::LoadConst { .. } |
            Op::LoadLocal { .. } | Op::StoreLocal { .. } | Op::StoreVarBinding { .. } |
            Op::LoadEnvLocal { .. } | Op::StoreEnvLocal { .. } | Op::LoadCapture { .. } |
            Op::StoreCapture { .. } | Op::LoadName { .. } | Op::LoadNameCall { .. } |
            Op::LoadNameTypeof { .. } | Op::ResolveName { .. } | Op::LoadResolvedName { .. } |
            Op::DeleteName { .. } | Op::StoreName { .. } | Op::LoadGlobalLexical { .. } |
            Op::StoreGlobalLexical { .. } | Op::StoreResolvedName { .. } | Op::LoadThis { .. } |
            Op::LoadCallee { .. } | Op::LoadImportMeta { .. } | Op::MakeClosure { .. } |
            Op::MakeArray { .. } | Op::MakeConstArray { .. } | Op::StringCaseIndex { .. } |
            Op::IntCaseIndex { .. } | Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. } |
            Op::MakeObject2 { .. } | Op::MakeObjectLiteral { .. } |
            Op::SuperConstArrayObject2 { .. } | Op::GetIterator { .. } |
            Op::GetAsyncIterator { .. } | Op::CreateRegExpLiteral { .. } |
            Op::IteratorClose { .. } | Op::AppendArray { .. } |
            Op::RequireObjectCoercible { .. } | Op::RequireIteratorResult { .. } |
            Op::SuperCallCheck { .. } | Op::IteratorCleanupPush { .. } |
            Op::IteratorCleanupPop { .. } | Op::ForInNext { .. } | Op::ForInStart { .. } |
            Op::GetEnumerated { .. } | Op::SetFunctionName { .. } |
            Op::SetFunctionNameKey { .. } | Op::InitializeTdz { .. } | Op::Await { .. } |
            Op::Yield { .. } | Op::YieldStar { .. } | Op::GetField { .. } | Op::GetIndex { .. } |
            Op::ToPropertyKey { .. } | Op::ToNumeric { .. } | Op::CopyDataProperties { .. } |
            Op::MarkPrivateName { .. } | Op::DefinePrivateField { .. } | Op::SetField { .. } |
            Op::DefineComputedField { .. } | Op::SetThisField { .. } | Op::SetIndex { .. } |
            Op::DefineArrayElement { .. } | Op::Binary { .. } | Op::IncDec { .. } |
            Op::Unary { .. } | Op::StringConcat { .. } | Op::Delete { .. } |
            Op::CheckPrivate { .. } | Op::PrivateIn { .. } | Op::Move { .. } | Op::Call { .. } |
            Op::CallArray { .. } | Op::CallSpread { .. } | Op::CallKnown { .. } |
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
            Op::BodyEntry { .. } => Receiver::This {
                path: site.receiver_path.get(),
            },
        };
        Some((
            Callee::Method {
                atom: site.atom,
                site: u32::try_from(index).ok()?,
            },
            receiver,
            Arguments::List(RegisterList {
                start: site.argument_start,
                count: site.argument_count,
            }),
        ))
    }

    /// Whether the call allocates its callee's receiver (a construction) instead of binding the
    /// `this` of a receiver.
    #[inline]
    pub fn constructs(&self) -> bool {
        self.receiver == Receiver::Allocated
    }

    /// The first register past the call's window (`Arguments::window_end`).
    pub fn window_end(&self) -> u32 {
        self.arguments.window_end()
    }

    /// Whether the call's operands are all registers of the caller's file: a register callee and
    /// receiver and a window, the form the VM's register call reads.
    fn in_registers(&self) -> bool {
        matches!(self.callee, Callee::Register(_))
            && matches!(self.receiver, Receiver::Register(_) | Receiver::Allocated)
            && matches!(self.arguments, Arguments::Window { .. })
    }

    /// Whether `facts` holds every register the call names outside its arguments: the callee's
    /// and the receiver's where they are registers, and the result.
    fn names_held(&self, facts: CallFacts) -> bool {
        let held =
            |register: Option<Register>| register.is_none_or(|register| facts.holds(register));
        let callee = match self.callee {
            Callee::Register(register) => Some(register),
            Callee::Known { .. } | Callee::Method { .. } => None,
        };
        let receiver = match self.receiver {
            Receiver::Register(register) => Some(register),
            Receiver::This { .. } | Receiver::Undefined { .. } | Receiver::Allocated { .. } |
            Receiver::Base { .. } => None,
        };
        held(callee) && held(receiver) && facts.holds(self.result)
    }

    /// Whether a tier of `facts` lowers the call: it completes by status, holds the registers
    /// the call names and its whole window, reads a forwarding call's kept values if the call
    /// forwards, and reads the call's form.
    pub(crate) fn admits(&self, facts: CallFacts) -> bool {
        facts.activates
            && (facts.forwarding || !self.forwards)
            && (facts.forms || self.in_registers())
            && self.window_end() <= u32::from(facts.registers)
            && self.names_held(facts)
    }
}

/// The form a call-family record makes, for every record of the family: also the ones with no
/// staged operation (a direct or parameter eval, whose callee the host decides; a construction
/// over an array of arguments). Where a record decodes, its operation has the same form
/// (`Invocation`, `Operation::SpreadCall`, `Operation::SuperCall`); a tier that asks what kind of
/// call a record is asks this, not the opcode.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CallForm {
    /// A call through a callee register and a receiver register, over a window of arguments.
    Plain,
    /// A call of a function the record names.
    Known,
    /// A method call through a method site.
    Method,
    /// A call that passes the activation's `arguments` as its last argument.
    Forwarding,
    /// A construction, allocating its receiver.
    Construct,
    /// A call whose one argument register holds the array to apply.
    Array,
    /// A call whose one argument register holds the iterable to spread.
    Spread,
    /// A call whose one argument register holds a rest view.
    Rest,
    /// `super(...)`.
    Super,
}

#[cfg(not(stencil_build))]
impl CallForm {
    /// The form of the call-family record `instruction`, whatever its result flags; `None` for a
    /// record of no call family.
    #[inline]
    pub fn of(instruction: WideInstruction) -> Option<Self> {
        Some(match instruction.op() {
            Op::Call => Self::Plain,
            Op::CallForwardingArguments => Self::Forwarding,
            Op::CallKnown => Self::Known,
            Op::CallMethod | Op::CallThisMethod => Self::Method,
            Op::Construct if instruction.is_super_construct() => Self::Super,
            Op::Construct => Self::Construct,
            Op::CallArray => Self::Array,
            Op::CallSpread => Self::Spread,
            Op::CallRest => Self::Rest,
            Op::Nop { .. } | Op::CloneEnv { .. } | Op::Wide { .. } | Op::LoadConst { .. } |
            Op::LoadLocal { .. } | Op::StoreLocal { .. } | Op::StoreVarBinding { .. } |
            Op::LoadEnvLocal { .. } | Op::StoreEnvLocal { .. } | Op::LoadCapture { .. } |
            Op::StoreCapture { .. } | Op::LoadName { .. } | Op::LoadNameCall { .. } |
            Op::LoadNameTypeof { .. } | Op::ResolveName { .. } | Op::LoadResolvedName { .. } |
            Op::DeleteName { .. } | Op::StoreName { .. } | Op::LoadGlobalLexical { .. } |
            Op::StoreGlobalLexical { .. } | Op::StoreResolvedName { .. } | Op::LoadThis { .. } |
            Op::LoadCallee { .. } | Op::LoadImportMeta { .. } | Op::MakeClosure { .. } |
            Op::MakeArray { .. } | Op::MakeConstArray { .. } | Op::StringCaseIndex { .. } |
            Op::IntCaseIndex { .. } | Op::MakeLiteralTemplate { .. } | Op::MakeObject { .. } |
            Op::MakeObject2 { .. } | Op::MakeObjectLiteral { .. } |
            Op::SuperConstArrayObject2 { .. } | Op::GetIterator { .. } |
            Op::GetAsyncIterator { .. } | Op::CreateRegExpLiteral { .. } |
            Op::IteratorClose { .. } | Op::AppendArray { .. } |
            Op::RequireObjectCoercible { .. } | Op::RequireIteratorResult { .. } |
            Op::SuperCallCheck { .. } | Op::IteratorCleanupPush { .. } |
            Op::IteratorCleanupPop { .. } | Op::ForInNext { .. } | Op::ForInStart { .. } |
            Op::GetEnumerated { .. } | Op::SetFunctionName { .. } |
            Op::SetFunctionNameKey { .. } | Op::InitializeTdz { .. } | Op::Await { .. } |
            Op::Yield { .. } | Op::YieldStar { .. } | Op::GetField { .. } | Op::GetIndex { .. } |
            Op::ToPropertyKey { .. } | Op::ToNumeric { .. } | Op::CopyDataProperties { .. } |
            Op::MarkPrivateName { .. } | Op::DefinePrivateField { .. } | Op::SetField { .. } |
            Op::DefineComputedField { .. } | Op::SetThisField { .. } | Op::SetIndex { .. } |
            Op::DefineArrayElement { .. } | Op::Binary { .. } | Op::IncDec { .. } |
            Op::Unary { .. } | Op::StringConcat { .. } | Op::Delete { .. } |
            Op::CheckPrivate { .. } | Op::PrivateIn { .. } | Op::Move { .. } | Op::Jump { .. } |
            Op::JumpFalse { .. } | Op::JumpBinaryFalse { .. } | Op::Return { .. } |
            Op::Throw { .. } | Op::NumericAdd { .. } | Op::NumericMultiply { .. } |
            Op::InitializeThis { .. } | Op::CacheTemplateObject { .. } |
            Op::LoadCachedTemplateObject { .. } | Op::DefineField { .. } |
            Op::ValidateClassHeritage { .. } | Op::SetFieldStrict { .. } |
            Op::SetThisFieldStrict { .. } | Op::LoadLocalPlain { .. } |
            Op::StoreLocalPlain { .. } | Op::JumpTrue { .. } | Op::WasmI32Add { .. } |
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
            Op::RestGet { .. } | Op::CallFirstChunk { .. } | Op::ConstantFieldsHeld { .. } |
            Op::WasmSegmentDrop { .. } | Op::TierPrologue { .. } | Op::BodyEntry { .. } => return None,
        })
    }
}

#[cfg(test)]
mod tests;
