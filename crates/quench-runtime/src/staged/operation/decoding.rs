//! The decode dispatch of `Operation`: `decode` routes each catalog decoder to its family, then the
//! completion split, the literal and flow records, and the call record.

use super::*;

impl<W, P> Operation<W, P> {
    /// The staged operation `instruction` denotes, with the operands the catalog fixes and the
    /// tables of `context` its operands index, by the decoder the catalog names for its opcode
    /// (`Op::staged`). `None` where the opcode has no staged operation, or where its constant or
    /// method site is not available to this tier: the caller then takes its own exact path. The
    /// heap operations are the frame's (`Frame::field_read`); a tier decodes those itself.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn decode(instruction: WideInstruction, context: DecodeContext<'_>) -> Option<Self> {
        let decoder = instruction.op().staged()?;
        match decoder {
            Decoder::Flow => Self::decode_flow(instruction, context),
            Decoder::Local => Self::decode_local(instruction),
            Decoder::Generic => Self::decode_generic(instruction),
            Decoder::Value => Self::decode_value(instruction),
            Decoder::Property => Self::decode_property(instruction),
            Decoder::Element => Self::decode_element(instruction),
            Decoder::Call => Self::decode_call(instruction, context),
            Decoder::Names => names::decode(instruction),
            Decoder::CountedLoop => {
                crate::staged::CountedLoop::decode(instruction).map(Self::CountedLoop)
            }
            // Under the tier's proof of the allocation (`decode_literal`), so none here. A lane row is the
            // lane's own (`decode_lane`): the plan keeps its generic or exit route for it.
            Decoder::Proved | Decoder::Literal | Decoder::Lane => None,
            Decoder::WasmFloat
            | Decoder::WasmInt
            | Decoder::WasmJump
            | Decoder::WasmState
            | Decoder::WasmMemory
            | Decoder::WasmVector => Self::decode_wasm(decoder, instruction, context),
        }
    }

    /// Both halves of projection decode the same row with their respective
    /// allocation and name proofs. A zero-result return still carries the
    /// ordinary register value. Only its count needs the general VM path.
    pub fn decode_projected<A: FnMut() -> P>(
        instruction: WideInstruction,
        context: DecodeContext<'_>,
        (allocation, name): (A, P),
        unobserved_count: bool,
    ) -> Option<Self> {
        match instruction.op().staged()? {
            Decoder::Literal => Self::decode_literal(instruction, allocation),
            Decoder::Proved => Self::decode_load_name(instruction, name),
            Decoder::Flow if unobserved_count => Self::flow(instruction, context),
            Decoder::CountedLoop | Decoder::Flow { .. } | Decoder::Local { .. } | Decoder::Generic { .. } |
            Decoder::Value { .. } | Decoder::Property { .. } | Decoder::Element { .. } |
            Decoder::Call { .. } | Decoder::Names { .. } | Decoder::CountedLoop { .. } | Decoder::WasmInt { .. } |
            Decoder::WasmFloat { .. } | Decoder::WasmJump { .. } | Decoder::WasmState { .. } |
            Decoder::WasmMemory { .. } | Decoder::WasmVector { .. } | Decoder::Lane { .. } => Self::decode(instruction, context),
        }
    }

    /// The Wasm operations of `decode`, by their catalog decoder `decoder` (one of the Wasm decoders): each reads
    /// its record's wide fields, and the state, memory and vector decoders the table of `context` too.
    #[inline(always)]
    fn decode_wasm(
        decoder: Decoder,
        instruction: WideInstruction,
        context: DecodeContext<'_>,
    ) -> Option<Self> {
        match decoder {
            Decoder::WasmFloat => Self::decode_wasm_float(instruction),
            Decoder::WasmInt => Self::decode_wasm_int(instruction),
            Decoder::WasmJump => Self::decode_wasm_jump(instruction),
            Decoder::WasmState => Self::decode_wasm_state(instruction, context),
            Decoder::WasmMemory => Self::decode_wasm_access(instruction, context),
            Decoder::WasmVector => Self::decode_wasm_vector(instruction, context),
            _ => None,
        }
    }

    /// Whether the packed step helper runs this operation directly (`dispatch_fast::family_helpers`): its
    /// direct arm reads the operands from the running frame and declines, before any effect, where the
    /// general step decides. Only the operations whose arms are shared with `Vm::step` and whose miss the
    /// site's feedback can gate qualify (`write_binary_result`; element sites record `OperandKinds::DENSE`
    /// and `TYPED`; field sites have no direct arm yet).
    pub fn direct_helper(&self) -> bool {
        matches!(
            self,
            Self::Binary { .. }
                | Self::ElementRead { .. }
                | Self::ElementWrite { .. }
                | Self::GetField { .. }
                | Self::SetField { .. }
                | Self::LogicalNot { .. }
                | Self::TypeofIndex { .. }
        )
    }

    /// The register an element access indexes (`ElementRead`, `ElementWrite`), if this is one: a frame local's base
    /// (`ElementReadOperand`) is no register.
    #[inline]
    pub fn element_base(&self) -> Option<Register> {
        match self {
            Self::ElementRead { base, .. } | Self::ElementWrite { base, .. } => Some(*base),
            Operation::Move { .. } | Operation::LoadConst { .. } |
            Operation::LoadLocalPlain { .. } | Operation::StoreLocalPlain { .. } |
            Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. } |
            Operation::InitializeLocal { .. } | Operation::Jump { .. } |
            Operation::JumpIf { .. } | Operation::CountedLoop { .. } | Operation::LoadThis { .. } | Operation::LoadCallee { .. } |
            Operation::Number { .. } | Operation::RequireObjectCoercible { .. } |
            Operation::RequireIteratorResult { .. } | Operation::LogicalNot { .. } |
            Operation::TypeofIndex { .. } | Operation::TypeofTest { .. } |
            Operation::TypeofString { .. } | Operation::IndexWrite { .. } |
            Operation::AddSite { .. } | Operation::NamingSite { .. } |
            Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
            Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
            Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
            Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
            Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
            Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
            Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
            Operation::GuardStores { .. } | Operation::BackEdge { .. } |
            Operation::IndexSetHelper { .. } | Operation::LoadName { .. } |
            Operation::Void { .. } | Operation::Unary { .. } | Operation::PropertyKey { .. } |
            Operation::Equality { .. } | Operation::Binary { .. } |
            Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
            Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
            Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. } |
            Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
            Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
            Operation::Protocol { .. } | Operation::ForInNext { .. } |
            Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
            Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
            Operation::StringCaseIndex { .. } | Operation::Suspend { .. } |
            Operation::Nop { .. } | Operation::GetField { .. } | Operation::SetField { .. } |
            Operation::StoreField { .. } | Operation::FieldGetHost { .. } |
            Operation::FieldAdd { .. } | Operation::Delete { .. } |
            Operation::IndexGetHost { .. } | Operation::Call { .. } |
            Operation::SpreadCall { .. } | Operation::SuperCall { .. } |
            Operation::Return { .. } | Operation::Throw { .. } |
            Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
            Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
            Operation::CompareJump { .. } | Operation::WasmFloat { .. } |
            Operation::WasmInt { .. } | Operation::WasmJump { .. } |
            Operation::BranchTable { .. } | Operation::WasmState { .. } |
            Operation::WasmAccess { .. } | Operation::WasmVector { .. } |
            Operation::Prologue { .. } | Operation::BodyEntry { .. } => None,
        }
    }

    /// The key an element access (`ElementRead`, `ElementReadOperand`, `ElementWrite`) indexes by, if this is one.
    #[inline]
    pub fn element_key(&self) -> Option<Operand> {
        match self {
            Self::ElementRead { key, .. } | Self::ElementReadOperand { key, .. } => Some(*key),
            Self::ElementWrite { key, .. } => Some(Operand::register(*key)),
            Operation::Move { .. } | Operation::LoadConst { .. } |
            Operation::LoadLocalPlain { .. } | Operation::StoreLocalPlain { .. } |
            Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. } |
            Operation::InitializeLocal { .. } | Operation::Jump { .. } |
            Operation::JumpIf { .. } | Operation::CountedLoop { .. } | Operation::LoadThis { .. } | Operation::LoadCallee { .. } |
            Operation::Number { .. } | Operation::RequireObjectCoercible { .. } |
            Operation::RequireIteratorResult { .. } | Operation::LogicalNot { .. } |
            Operation::TypeofIndex { .. } | Operation::TypeofTest { .. } |
            Operation::TypeofString { .. } | Operation::IndexWrite { .. } |
            Operation::AddSite { .. } | Operation::NamingSite { .. } |
            Operation::InstanceOf { .. } | Operation::DirectArray { .. } |
            Operation::ArrayLength { .. } | Operation::TypedLength { .. } |
            Operation::ArrayAppend { .. } | Operation::Allocate { .. } |
            Operation::SuperConstArrayObject2 { .. } | Operation::DefineElement { .. } |
            Operation::Safepoint { .. } | Operation::GuardIdentity { .. } |
            Operation::GuardRealm { .. } | Operation::GuardDeclared { .. } |
            Operation::GuardPrototype { .. } | Operation::GuardShape { .. } |
            Operation::GuardStores { .. } | Operation::BackEdge { .. } |
            Operation::IndexSetHelper { .. } | Operation::LoadName { .. } |
            Operation::Void { .. } | Operation::Unary { .. } | Operation::PropertyKey { .. } |
            Operation::Equality { .. } | Operation::Binary { .. } |
            Operation::LoadEnvLocal { .. } | Operation::StoreEnvLocal { .. } |
            Operation::ArgumentsLength { .. } | Operation::ArgumentGet { .. } |
            Operation::CloneEnv { .. } | Operation::GlobalTypeof { .. } |
            Operation::SetFunctionName { .. } | Operation::GlobalWrite { .. } |
            Operation::GlobalLexicalLoad { .. } | Operation::GlobalLexicalStore { .. } |
            Operation::Protocol { .. } | Operation::ForInNext { .. } |
            Operation::EnumeratedGet { .. } | Operation::FieldStoreMiss { .. } |
            Operation::IteratorCleanupPush { .. } | Operation::IteratorCleanupPop { .. } |
            Operation::StringCaseIndex { .. } | Operation::Suspend { .. } |
            Operation::Nop { .. } | Operation::GetField { .. } | Operation::SetField { .. } |
            Operation::StoreField { .. } | Operation::FieldGetHost { .. } |
            Operation::FieldAdd { .. } | Operation::Delete { .. } |
            Operation::IndexGetHost { .. } | Operation::Call { .. } |
            Operation::SpreadCall { .. } | Operation::SuperCall { .. } |
            Operation::Return { .. } | Operation::Throw { .. } | Operation::IncDecLocal { .. } |
            Operation::LoadCapture { .. } | Operation::StoreCapture { .. } |
            Operation::CompareJump { .. } | Operation::WasmFloat { .. } |
            Operation::WasmInt { .. } | Operation::WasmJump { .. } |
            Operation::BranchTable { .. } | Operation::WasmState { .. } |
            Operation::WasmAccess { .. } | Operation::WasmVector { .. } |
            Operation::Prologue { .. } | Operation::BodyEntry { .. } => None,
        }
    }

    /// The Wasm i32 jumps of `decode` (`Decoder::WasmJump`), from any record's wide fields
    /// (`Fields::wide`).
    #[inline(always)]
    pub fn decode_wasm_jump(instruction: WideInstruction) -> Option<Self> {
        WasmJump::decode(instruction)
            .map(Self::WasmJump)
            .or_else(|| BranchTable::decode(instruction).map(Self::BranchTable))
    }

    /// The Wasm integer operations of `decode` (`Decoder::WasmInt`), from a record's wide fields.
    #[inline(always)]
    pub fn decode_wasm_int(instruction: WideInstruction) -> Option<Self> {
        wasm_int::decode(instruction).map(Self::WasmInt)
    }

    /// The staged operation `instruction` makes apart from how its result completes the frame
    /// (its result flags: a return, a `this` write), and those flags. A tier that completes a
    /// record's result itself asks this instead of naming the opcode; `decode` alone stays the
    /// operation with no completion.
    #[inline(always)]
    pub fn decode_completed(
        instruction: WideInstruction,
        context: DecodeContext<'_>,
    ) -> Option<(Self, crate::bytecode::Register)> {
        let (plain, flags) = Self::completion_split(instruction)?;
        Some((Self::decode(plain, context)?, flags))
    }

    /// `decode_completed` of the literal operations (`decode_literal_with`) under the tier's `proof`, with the
    /// superinstruction parts `parts` of `decode_literal_with`: the operation and the flags its record completes
    /// the frame by.
    #[inline]
    pub fn decode_literal_completed_with<F: FnMut() -> P>(
        instruction: WideInstruction,
        parts: Option<[WideInstruction; 4]>,
        proofs: F,
    ) -> Option<(Self, crate::bytecode::Register)> {
        let (plain, flags) = Self::completion_split(instruction)?;
        Some((Self::decode_literal_with(plain, parts, proofs)?, flags))
    }

    /// The record `instruction` is without its completion flags, and those flags: a return, or a `this` write.
    #[inline(always)]
    pub(crate) fn completion_split(
        instruction: WideInstruction,
    ) -> Option<(WideInstruction, crate::bytecode::Register)> {
        use crate::bytecode::{RETURN_REGISTER, SET_THIS_REGISTER};
        // The returned flags are the completions only: a return, or a `this` write. A numeric local target
        // is where the result goes, not how it completes, so it is left to the record (`writes_numeric_local`);
        // it shares its bit with the `this` write, and only the layout tells them apart.
        let layout = instruction.op().result_layout();
        let completing = (layout.allowed_flags() & RETURN_REGISTER)
            | if matches!(layout, crate::bytecode::ResultLayout::ReturnableAndThis) {
                SET_THIS_REGISTER
            } else {
                0
            };
        let flags = instruction.result_flags() & completing;
        if instruction.result_flags() & !layout.allowed_flags() != 0 {
            return None;
        }
        // Every allowed flag is a completion or the numeric local target, which the row's caller writes
        // (`writes_numeric_local`), so the plain record carries none of them.
        let plain = if instruction.result_flags() != 0 {
            instruction.without_result_flags()
        } else {
            instruction
        };
        Some((plain, Register::from_raw(flags)))
    }

    /// The environment, global and iteration operations of `decode` (`Decoder::Names`), from a
    /// record's wide fields (`Fields::wide`).
    #[inline(always)]
    pub fn decode_names(instruction: WideInstruction) -> Option<Self> {
        names::decode(instruction)
    }

    /// The opcode of an element definition, which `decode_literal_with` reads as `DefineElement`
    /// (its `DefineArrayElement` arm): the row a tier's literal step matches on.
    pub const DEFINE_ELEMENT_OP: Op = Op::DefineArrayElement;

    /// The literal operations of `decode` (`Decoder::Literal`) under the tier's `proof` of the
    /// allocation: the allocation a literal, closure or constant array record makes
    /// (`Allocation::decode`, which an array literal's element definitions do not change: the
    /// array is a hole array and each definition is `DefineElement`), and an element definition.
    #[inline(always)]
    pub fn decode_literal<F: FnMut() -> P>(instruction: WideInstruction, proofs: F) -> Option<Self> {
        Self::decode_literal_with(instruction, None, proofs)
    }

    /// `decode_literal`, where `parts` are the four records of the superinstruction a
    /// `SuperConstArrayObject2` record names (the program's table entry); `None` for any other record,
    /// and for a pair whose `parts` are none. `proofs` supplies one proof per allocation the record
    /// makes (a single allocation asks once, a pair asks once per allocation), since a proof is linear.
    #[inline(always)]
    pub fn decode_literal_with<F: FnMut() -> P>(
        instruction: WideInstruction,
        parts: Option<[WideInstruction; 4]>,
        mut proofs: F,
    ) -> Option<Self> {
        match instruction.op() {
            Op::DefineArrayElement => Some(Self::DefineElement {
                array: instruction.register_b(),
                index: instruction.imm(),
                value: instruction.register_a(),
            }),
            Op::SuperConstArrayObject2 => {
                let pair = super::superinstructions::ConstArrayPair::decode(
                    instruction,
                    parts?,
                    proofs,
                )?;
                Some(Self::SuperConstArrayObject2(pair))
            }
            _ => {
                let (destination, allocation) = Allocation::decode(instruction, &[])?;
                Some(Self::Allocate {
                    destination,
                    allocation,
                    proof: proofs(),
                })
            }
        }
    }

    /// The register moves and control transfers of `decode`, from any record a tier holds
    /// (`Fields`): the one flow decoder, the bytecode's and the lane's alike.
    #[inline(always)]
    pub fn decode_flow<F: Fields>(instruction: F, context: DecodeContext<'_>) -> Option<Self> {
        // General returns must settle the count in Vm::settle_return_count.
        if instruction.op() == Op::Return && instruction.wide().returns_no_values() {
            return None;
        }
        Self::flow(instruction, context)
    }

    #[inline(always)]
    fn flow<F: Fields>(instruction: F, context: DecodeContext<'_>) -> Option<Self> {
        Some(match instruction.op() {
            Op::Await | Op::Yield | Op::YieldStar => {
                return Self::decode_suspend(instruction.wide());
            }
            Op::Move => Self::Move {
                destination: instruction.result_register(),
                source: instruction.register_b(),
            },
            Op::LoadConst => Self::LoadConst {
                destination: instruction.result_register(),
                constant: instruction.constant(context)?,
            },
            Op::Jump => Self::Jump,
            Op::JumpFalse => Self::decode_conditional_jump(instruction, false),
            Op::JumpTrue => Self::decode_conditional_jump(instruction, true),
            Op::Throw => Self::Throw {
                source: instruction.register_a(),
            },
            Op::Nop => Self::Nop,
            _ => Self::Return {
                source: instruction.register_a(),
            },
        })
    }

    /// A conditional jump on register A, of the polarity `taken` and the truth rule of field B.
    #[inline(always)]
    fn decode_conditional_jump<F: Fields>(instruction: F, taken: bool) -> Self {
        Self::JumpIf {
            register: instruction.register_a(),
            taken,
            truth: TruthRule::from_flag(u16::from(
                instruction
                    .boolean_field(crate::bytecode::InstructionField::B)
                    .unwrap_or(false),
            )),
        }
    }
}
