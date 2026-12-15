//! Wasm SIMD steps as bytecode sees them: the vector opcodes' classes (`Simd`), each step's memory
//! and operand registers. The operator semantics are `wasm_simd_rules`, re-exported here for the
//! tiers' lowering.

#[allow(unused_imports)]
pub use super::wasm_simd_rules::{Lanes, Native, NativeOp, WasmSimd, native_of, simd, simd_scalar};

// The vector steps' classes and operands read bytecode and the Wasm kernels: runtime only.
#[cfg(not(stencil_build))]
use crate::bytecode::{Class, InstructionField, Op, WideInstruction};
#[cfg(not(stencil_build))]
use crate::wasm::memory::{MemoryLoad, MemoryStore};
#[cfg(not(stencil_build))]
use crate::wasm::simd::SimdKernel;

#[cfg(not(stencil_build))]
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Simd {
    /// `a = operator(b, c)`; the selector (the operator and its lane immediate) is `imm`.
    Operator { selector: u32 },
    /// `a = shuffle(b, c)` by the sixteen lane indices of the constant.
    Shuffle,
    /// `a = b + offset`, the effective address of a vector access: the 32-bit `b` plus the
    /// constant's static offset, as 64 bits; the memory is in `c`.
    Address,
    /// `a = v128.load` of the memory in `b` at the 64-bit address `c`.
    Load,
    /// `v128.store a` to the memory in `b` at the 64-bit address `c`.
    Store,
}
#[cfg(not(stencil_build))]
impl Simd {
    /// The vector step `op` is, with `tag` its selector where the opcode takes one: a selector
    /// or access the tiers do not run is none.
    pub(crate) const fn of(op: Op, tag: u32) -> Option<Self> {
        match op.class() {
            Class::WasmSimd if SimdKernel::of(tag).is_some() => {
                Some(Self::Operator { selector: tag })
            }
            Class::WasmSimdShuffle => Some(Self::Shuffle),
            Class::WasmMemoryAddress => Some(Self::Address),
            Class::WasmMemoryLoad => match MemoryLoad::from_tag(tag) {
                Some(MemoryLoad::V128Load) => Some(Self::Load),
                _ => None,
            },
            Class::WasmMemoryStore => match MemoryStore::from_tag(tag) {
                Some(MemoryStore::V128Store) => Some(Self::Store),
                _ => None,
            },
            _ => None,
        }
    }

    /// Whether the step reads a memory.
    pub(crate) const fn reads_memory(self) -> bool {
        matches!(self, Self::Address | Self::Load | Self::Store)
    }

    /// The register naming the memory the step reads, where it reads one.
    pub fn memory(self, instruction: WideInstruction) -> Option<u16> {
        match self {
            Self::Address => Some(instruction.c()),
            Self::Load | Self::Store => Some(instruction.b()),
            Self::Operator { .. } | Self::Shuffle => None,
        }
    }

    /// The register whose slot the plan records for the step: the address of an access, else
    /// the first operand.
    pub(crate) fn operand(self, instruction: WideInstruction) -> u16 {
        match self {
            Self::Load | Self::Store => instruction.c(),
            Operation::Move { .. } | Operation::LoadConst { .. } |
            Operation::LoadLocalPlain { .. } | Operation::StoreLocalPlain { .. } |
            Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. } |
            Operation::InitializeLocal { .. } | Operation::Jump { .. } |
            Operation::JumpIf { .. } | Operation::LoadThis { .. } | Operation::LoadCallee { .. } |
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
            Operation::Return { .. } | Operation::Throw { .. } | Operation::ElementRead { .. } |
            Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
            Operation::ElementWrite { .. } | Operation::LoadCapture { .. } |
            Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
            Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmJump { .. } |
            Operation::BranchTable { .. } | Operation::WasmState { .. } |
            Operation::WasmAccess { .. } | Operation::WasmVector { .. } |
            Operation::Prologue { .. } | Operation::BodyEntry { .. } => instruction.b(),
        }
    }

    /// Whether `field` is the unused second operand of a one-operand operator, which lowering
    /// leaves naming register 0 and nothing reads.
    pub(crate) fn leaves_unread(self, field: InstructionField) -> bool {
        match self {
            Self::Operator { selector } => {
                field == InstructionField::C
                    && SimdKernel::of(selector).is_some_and(|(kernel, _)| kernel.right.is_none())
            }
            Operation::Move { .. } | Operation::LoadConst { .. } |
            Operation::LoadLocalPlain { .. } | Operation::StoreLocalPlain { .. } |
            Operation::LoadLocalChecked { .. } | Operation::StoreLocalChecked { .. } |
            Operation::InitializeLocal { .. } | Operation::Jump { .. } |
            Operation::JumpIf { .. } | Operation::LoadThis { .. } | Operation::LoadCallee { .. } |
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
            Operation::Return { .. } | Operation::Throw { .. } | Operation::ElementRead { .. } |
            Operation::ElementReadOperand { .. } | Operation::IncDecLocal { .. } |
            Operation::ElementWrite { .. } | Operation::LoadCapture { .. } |
            Operation::StoreCapture { .. } | Operation::CompareJump { .. } |
            Operation::WasmFloat { .. } | Operation::WasmInt { .. } | Operation::WasmJump { .. } |
            Operation::BranchTable { .. } | Operation::WasmState { .. } |
            Operation::WasmAccess { .. } | Operation::WasmVector { .. } |
            Operation::Prologue { .. } | Operation::BodyEntry { .. } => false,
        }
    }
}

// The interpreter's vector records as a staged operation (`Decoder::WasmVector`): runtime only.
#[cfg(not(stencil_build))]
#[allow(unused_imports)]
pub use operation::{VectorOperation, step};
#[cfg(not(stencil_build))]
pub mod operation {
    use crate::staged::Arenas;
    use crate::WasmType;
    use crate::bytecode::{Op, Register};
    use crate::staged::register_frame::WasmRep;
    use crate::staged::wasm_simd_concrete::ConcreteSimd;
    use crate::staged::wasm_simd_rules::{Native, WasmSimd, native_of, simd};
    use crate::staged::{AllocKind, Concrete, Constant, DecodeContext, Fields, Operation, Stage, Step, WasmFrame};
    use crate::wasm::simd::SimdKernel;

    /// A Wasm vector operation on the lane's registers: a SIMD operator on its operands, or a byte
    /// shuffle of two vectors by a constant's lane indices.
    #[derive(Clone, Copy)]
    pub enum VectorOperation {
        /// `destination = operator(left, right)`, the operator and its lane immediate `selector`
        /// (`WasmSimd`), and the machine row `native` that computes it (`native_of`), decided here
        /// once rather than per step; `right` is read only where the operator takes two operands.
        Operator {
            destination: Register,
            left: Register,
            right: Register,
            selector: u32,
            native: Option<Native>,
        },
        /// `destination = shuffle(left, right)` by the sixteen lane indices of `indices`
        /// (`WasmSimdShuffle`).
        Shuffle {
            destination: Register,
            left: Register,
            right: Register,
            indices: Constant,
        },
    }

    impl VectorOperation {
        /// The operation `instruction` denotes (`Decoder::WasmVector`): an operator's selector is its
        /// immediate, a shuffle's indices its constant (read through `context`, or the lane's own).
        pub(crate) fn decode<F: Fields>(
            instruction: F,
            context: DecodeContext<'_>,
        ) -> Option<Self> {
            let op = instruction.op();
            let wide = instruction.wide();
            Some(match op {
                Op::WasmSimd => Self::Operator {
                    destination: wide.a(),
                    left: wide.b(),
                    right: wide.c(),
                    selector: wide.imm(),
                    native: native_of(wide.imm()),
                },
                Op::WasmSimdShuffle => Self::Shuffle {
                    destination: wide.a(),
                    left: wide.b(),
                    right: wide.c(),
                    indices: instruction.constant(context)?,
                },
                _ => return None,
            })
        }
    }

    impl<W, P> Operation<W, P> {
        /// The Wasm vector operation `instruction` denotes (`Decoder::WasmVector`).
        pub fn decode_wasm_vector<F: Fields>(
            instruction: F,
            context: DecodeContext<'_>,
        ) -> Option<Self> {
            VectorOperation::decode(instruction, context).map(Self::WasmVector)
        }
    }

    /// Run `operation` on `frame`: its vector, or `Unresolved` where the frame leaves it. A scalar
    /// result (an extract, a bitmask) and an operand of another representation are left to the
    /// general step, which computes or raises them.
    #[inline(always)]
    pub fn step<F: WasmFrame<Concrete<Arenas>>>(
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        operation: VectorOperation,
    ) -> Step<u64, F::Control> {
        match operation {
            VectorOperation::Operator {
                destination,
                left,
                right,
                selector,
                native,
            } => operator_step(stage, frame, destination, left, right, selector, native),
            VectorOperation::Shuffle {
                destination,
                left,
                right,
                indices,
            } => shuffle_step(stage, frame, destination, left, right, indices),
        }
    }

    /// A SIMD operator on its operands: the kernel's operands are read at its static types, then
    /// the operator's vector is defined in `destination`. A scalar result is left to the general step.
    #[inline(always)]
    fn operator_step<F: WasmFrame<Concrete<Arenas>>>(
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        destination: Register,
        left: Register,
        right: Register,
        selector: u32,
        native: Option<Native>,
    ) -> Step<u64, F::Control> {
        let Some((kernel, _)) = SimdKernel::of(selector) else {
            return Step::Unresolved;
        };
        if kernel.result != WasmType::V128 {
            return Step::Unresolved;
        }
        let Some(left) = vector_bits(stage, frame, left, kernel.left) else {
            return Step::Unresolved;
        };
        let right = match kernel.right {
            None => None,
            Some(ty) => match vector_bits(stage, frame, right, ty) {
                Some(right) => Some(right),
                None => return Step::Unresolved,
            },
        };
        let bits = simd(&mut ConcreteSimd, selector, native, left, right);
        store_vector(stage, frame, destination, bits)
    }

    /// A byte shuffle of two vectors by the lane indices of the constant `indices`.
    #[inline(always)]
    fn shuffle_step<F: WasmFrame<Concrete<Arenas>>>(
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        destination: Register,
        left: Register,
        right: Register,
        indices: Constant,
    ) -> Step<u64, F::Control> {
        let (Some(indices), Some(left), Some(right)) = (
            frame.vector_constant(stage, indices),
            frame.vector(stage, left),
            frame.vector(stage, right),
        ) else {
            return Step::Unresolved;
        };
        let shuffled = ConcreteSimd.vector_shuffle(
            indices,
            u128::from_le_bytes(left),
            u128::from_le_bytes(right),
        );
        store_vector(stage, frame, destination, shuffled)
    }

    /// A SIMD operand of static type `ty` read from `register` as its bits: a vector whole, or an
    /// i32 in its low word as the frame holds it; any other scalar type is `None`, which leaves the
    /// row to its miss.
    fn vector_bits<F: WasmFrame<Concrete<Arenas>>>(
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        register: Register,
        ty: WasmType,
    ) -> Option<u128> {
        match ty {
            WasmType::V128 => frame.vector(stage, register).map(u128::from_le_bytes),
            WasmType::I32 => frame
                .wasm_read(stage, register, WasmRep::Int32)
                .map(|word| u128::from(word as u32)),
            _ => None,
        }
    }

    /// Define `destination` with the vector `bits` in a fresh cell, answering its word.
    fn store_vector<F: WasmFrame<Concrete<Arenas>>>(
        stage: &mut Concrete<Arenas>,
        frame: &mut F,
        destination: Register,
        bits: u128,
    ) -> Step<u64, F::Control> {
        stage.allocate(AllocKind::Storage);
        match frame.set_vector(stage, destination, bits.to_le_bytes()) {
            Some(word) => Step::Value(word),
            None => Step::Unresolved,
        }
    }
}
