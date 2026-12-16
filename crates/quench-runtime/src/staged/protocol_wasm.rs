//! The Wasm GC, reference, table, memory-init, atomic and exception opcodes as staged call-out
//! rows (`Operation::Protocol`): each is one definition every tier runs, and its step is the
//! interpreter's own helper (`vm/dispatch_wasm`), which the host makes (`Vm::call_out` ->
//! `Vm::wasm_host_step`).
use super::Protocol;
use crate::bytecode::{Op, ProtocolWasmRoute, Register, Traits, WasmOperandRoute, WideInstruction};

macro_rules! host_steps {
    ($($op:ident),* $(,)?) => {
        /// A Wasm heap, table, memory, atomic or exception step the host makes by the interpreter's
        /// own definition, one variant per opcode, carrying the instruction's fields.
        #[derive(Clone, Copy, PartialEq, Eq, Debug)]
        pub(crate) enum WasmHostStep {
            $($op(WideInstruction),)*
        }

        impl WasmHostStep {
            /// The step `instruction` denotes among these opcodes; `None` for any other.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            fn of(instruction: WideInstruction) -> Option<Self> {
                Some(match instruction.op().protocol_wasm_route() {
                    $(ProtocolWasmRoute::$op => Self::$op(instruction),)*
                    ProtocolWasmRoute::None => return None,
                })
            }

            /// The instruction passed to the host unchanged.
            #[cfg_attr(not(quench_unoptimized), inline(always))]
            pub(crate) fn instruction(self) -> WideInstruction {
                match self {
                    $(Self::$op(fields) => fields,)*
                }
            }
        }
    };
}

host_steps! {
    WasmArrayCopy, WasmArrayFill, WasmArrayGet, WasmArrayGetS, WasmArrayGetU,
    WasmArrayInitData, WasmArrayInitElem, WasmArrayLen, WasmArrayNew, WasmArrayNewData,
    WasmArrayNewDefault, WasmArrayNewElem, WasmArrayNewFixed, WasmArraySet, WasmArrayGetRaw, WasmArraySetRaw,
    WasmAtomicAccess, WasmAtomicFence,
    WasmDescriptorCast, WasmDescriptorTest,
    WasmExceptionMatch, WasmExceptionNew, WasmExceptionPayload,
    WasmExternalConversion, WasmI31, WasmIndirectTarget,
    WasmMemoryInit,
    WasmRefAsNonNull, WasmRefCast, WasmRefEq, WasmRefFunc, WasmRefGetDesc, WasmRefIsNull, WasmRefTest,
    WasmStructGet, WasmStructGetS, WasmStructGetU, WasmStructNew, WasmStructNewDefault,
    WasmStructNewDefaultDesc, WasmStructNewDesc, WasmStructSet, WasmStructGetRaw, WasmStructSetRaw,
    WasmTableCopy, WasmTableFill, WasmTableGet, WasmTableGrow, WasmTableInit, WasmTableSet,
    WasmTableSize, WasmThrowRef,
}

/// The registers `Vm::call_out` reads for `instruction`'s (at most two) operands: the first the
/// tier reads as the first operand, the second as the second. Every other register the helper
/// reads, it reads from the running frame.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn operands(instruction: WideInstruction) -> [Option<Register>; 2] {
    match instruction.op().wasm_operand_route() {
        WasmOperandRoute::WriteAB => [Some(instruction.register_a()), Some(instruction.register_b())],
        WasmOperandRoute::ReadBC => [Some(instruction.register_b()), Some(instruction.register_c())],
        WasmOperandRoute::ThrowA => [Some(instruction.register_a()), None],
        WasmOperandRoute::ReadB => [Some(instruction.register_b()), None],
        WasmOperandRoute::None => [None, None],
    }
}

/// Whether `instruction`'s opcode defines no register: a write, a fill, a copy or an
/// initialization, which the interpreter's handler writes nothing for.
#[cfg_attr(not(quench_unoptimized), inline(always))]
const fn defines_nothing(op: Op) -> bool {
    op.traits().has(Traits::DEFINES_NOTHING)
}

#[cfg(not(stencil_build))]
/// The step `instruction` denotes among these opcodes, with the register it defines and its (at
/// most two) operand registers, which `Vm::call_out` reads; `None` for any other opcode.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn decode(
    instruction: WideInstruction,
) -> Option<(WasmHostStep, Option<Register>, [Option<Register>; 2])> {
    let step = WasmHostStep::of(instruction)?;
    let destination = (!defines_nothing(instruction.op())).then(|| instruction.result_register());
    Some((step, destination, operands(instruction)))
}

#[cfg(not(stencil_build))]
impl Protocol {
    /// The original Wasm instruction for a tier whose host
    /// runs it over its own registers (a GC value step, `Vm::wasm_gc_value_step`); `None` for a
    /// step that is no Wasm host step.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn wasm_instruction(self) -> Option<WideInstruction> {
        match self {
            Protocol::Wasm(step) => Some(step.instruction()),
            Protocol::GetIterator | Protocol::ForInStart |
            Protocol::IteratorClose | Protocol::AppendArray { .. } |
            Protocol::RestView { .. } | Protocol::ConstantFieldsHeld { .. } |
            Protocol::Literal { .. } | Protocol::Class { .. } | Protocol::Value { .. } |
            Protocol::Owned { .. } => None,
        }
    }
}
