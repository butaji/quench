//! The Wasm loads and stores of a function's memory as staged rows (`Decoder::WasmMemory`).
//! The direct ops address the function's memory the frame holds (`WasmFrame::direct_memory`). The
//! generic ops (`WasmMemoryAddress`, `WasmMemoryLoad`, `WasmMemoryStore`) name their memory by
//! register, which the frame resolves (`WasmFrame::wasm_memory`). The access is the memory rule of
//! `staged::wasm_memory` (`load`, `store`) over the bytes it addresses: the bounds check and the
//! bytes an access moves are the rule's. An access past the memory's end, a value the frame does
//! not hold in its word's representation, or a vector access leaves the row to its miss, which
//! the hand handler of the op (or the general step) runs and raises.

use super::register_frame::WasmRep;
use crate::staged::Arenas;
use super::wasm_machine::{ConcreteBytes, ConcreteMemory};
use super::wasm_memory::{self, Access};
use super::{Concrete, DecodeContext, Fields, Operation, Step, WasmFrame};
use crate::WasmType;
use crate::bytecode::{Class, Register};
use crate::wasm::memory::{MemoryLoad, MemoryStore};

mod steps;
use steps::{
    direct_load, direct_store, effective_address, generic_load, generic_store, memory_copy,
    memory_fill, memory_size,
};

/// A Wasm memory access, with the operands its record names.
#[derive(Clone, Copy)]
pub enum WasmAccessOperation {
    /// `destination = load[address + offset]` of the function's memory (a direct op).
    Load(DirectLoad),
    /// `store[address + offset] = source` of the function's memory (a direct op).
    Store(DirectStore),
    /// `destination = load[address]` of the memory in `memory`, the scalar access `operator` names
    /// (`WasmMemoryLoad`); `address` holds the effective address `EffectiveAddress` made.
    GenericLoad {
        operator: MemoryLoad,
        destination: Register,
        memory: Register,
        address: Register,
    },
    /// `store[address] = source` of the memory in `memory`, the scalar access `operator` names
    /// (`WasmMemoryStore`).
    GenericStore {
        operator: MemoryStore,
        source: Register,
        memory: Register,
        address: Register,
    },
    /// `destination = index + offset`, the effective address of a generic access (`WasmMemoryAddress`):
    /// the index in `index`, read as the memory's index type (named by the memory in `memory`).
    EffectiveAddress {
        destination: Register,
        index: Register,
        memory: Register,
        offset: u64,
    },
    /// `destination = memory.size` of the memory in `memory` (`WasmMemorySize`): its length in pages,
    /// as the memory's index type.
    Size(MemorySize),
    /// `memory.fill` of the memory in `memory` (`WasmMemoryFill`).
    Fill(MemoryFill),
    /// `memory.copy` from the memory in `source` to the memory in `destination` (`WasmMemoryCopy`).
    /// The row copies within one memory; a copy between two memories leaves to its miss.
    Copy(MemoryCopy),
}

/// A direct load: `destination = load[address + offset]` of the function's memory.
#[derive(Clone, Copy)]
pub struct DirectLoad {
    access: Access,
    destination: Register,
    address: Register,
    offset: u32,
}

/// A direct store: `store[address + offset] = source` of the function's memory.
#[derive(Clone, Copy)]
pub struct DirectStore {
    access: Access,
    source: Register,
    address: Register,
    offset: u32,
}

/// A memory size: `destination = memory.size` of the memory in `memory`.
#[derive(Clone, Copy)]
pub struct MemorySize {
    destination: Register,
    memory: Register,
}

/// A memory fill: `memory.fill` of the memory in `memory`, `length` copies of the byte in `byte`
/// from the index in `output`, both read as the memory's index type.
#[derive(Clone, Copy)]
pub struct MemoryFill {
    memory: Register,
    byte: Register,
    length: Register,
    output: Register,
}

/// A memory copy: `length` bytes from the index in `input` to the index in `output` of one memory.
#[derive(Clone, Copy)]
pub struct MemoryCopy {
    destination: Register,
    source: Register,
    length: Register,
    output: Register,
    input: Register,
}

/// The register representation a value of type `ty` takes: an i32 or f32 as its 32 bits, an i64 or
/// f64 as its 64 bits. `None` for a type a scalar access does not move.
#[cfg_attr(not(quench_unoptimized), inline(always))]
const fn representation(ty: WasmType) -> Option<WasmRep> {
    match ty {
        WasmType::I32 | WasmType::F32 => Some(WasmRep::Int32),
        WasmType::I64 | WasmType::F64 => Some(WasmRep::Bits64),
        _ => None,
    }
}

impl WasmAccessOperation {
    /// The access `instruction` denotes. A size takes its result register from `a` and its memory
    /// from `b`; a fill its memory from `a`, its byte from `b`, its length from `c` and its
    /// destination index from the register pair; a copy its memories from `a` and `b`, its length
    /// from `c` and its two indexes from the pair. A direct load or store takes its address from `c` and its
    /// offset from its immediate. A generic load or store takes its value from `a`, its memory from
    /// `b` and its effective address from `c`, with the access its immediate tag names. An effective
    /// address takes its index from `b`, its memory from `c`, and its offset from its constant
    /// (read through `context`, or the lane's own constant).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn decode<F: Fields>(instruction: F, context: DecodeContext<'_>) -> Option<Self> {
        if let Some(direct) = Self::decode_direct(instruction) {
            return Some(direct);
        }
        Self::decode_generic(instruction, context)
    }

    /// `decode`'s generic loads, stores, effective addresses and sizes.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_generic<F: Fields>(instruction: F, context: DecodeContext<'_>) -> Option<Self> {
        let wide = instruction.wide();
        match instruction.op().class() {
            Class::WasmMemoryLoad => Some(Self::GenericLoad {
                operator: MemoryLoad::from_tag(wide.imm())?,
                destination: Register::from_raw(wide.a()),
                memory: Register::from_raw(wide.b()),
                address: Register::from_raw(wide.c()),
            }),
            Class::WasmMemoryStore => Some(Self::GenericStore {
                operator: MemoryStore::from_tag(wide.imm())?,
                source: Register::from_raw(wide.a()),
                memory: Register::from_raw(wide.b()),
                address: Register::from_raw(wide.c()),
            }),
            Class::WasmMemoryAddress => Some(Self::EffectiveAddress {
                destination: Register::from_raw(wide.a()),
                index: Register::from_raw(wide.b()),
                memory: Register::from_raw(wide.c()),
                offset: instruction.constant(context)?.value.bits64()?,
            }),
            Class::WasmMemorySize => Some(Self::Size(MemorySize {
                destination: Register::from_raw(wide.a()),
                memory: Register::from_raw(wide.b()),
            })),
            _ => Self::decode_bulk(instruction),
        }
    }

    /// `decode`'s bulk operations: a fill, or a copy within one memory.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_bulk<F: Fields>(instruction: F) -> Option<Self> {
        let wide = instruction.wide();
        match instruction.op().class() {
            Class::WasmMemoryFill => {
                let (output, _) = wide.register_pair();
                Some(Self::Fill(MemoryFill {
                    memory: Register::from_raw(wide.a()),
                    byte: Register::from_raw(wide.b()),
                    length: Register::from_raw(wide.c()),
                    output,
                }))
            }
            Class::WasmMemoryCopy => {
                let (output, input) = wide.register_pair();
                Some(Self::Copy(MemoryCopy {
                    destination: Register::from_raw(wide.a()),
                    source: Register::from_raw(wide.b()),
                    length: Register::from_raw(wide.c()),
                    output,
                    input,
                }))
            }
            _ => None,
        }
    }

    /// `decode`'s direct loads and stores, whose address and offset are the instruction's own fields.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn decode_direct<F: Fields>(instruction: F) -> Option<Self> {
        let op = instruction.op();
        let wide = instruction.wide();
        if let Some(access) = MemoryLoad::from_direct_op(op).and_then(Access::of_load) {
            return Some(Self::Load(DirectLoad {
                access,
                destination: Register::from_raw(wide.a()),
                address: Register::from_raw(wide.c()),
                offset: wide.imm(),
            }));
        }
        if let Some(store) = MemoryStore::from_direct_op(op) {
            return Some(Self::Store(DirectStore {
                access: Access::of_store(store),
                source: Register::from_raw(wide.a()),
                address: Register::from_raw(wide.c()),
                offset: wide.imm(),
            }));
        }
        None
    }
}

impl<W, P> Operation<W, P> {
    /// The memory access `instruction` denotes (`Decoder::WasmMemory`).
    pub fn decode_wasm_access<F: Fields>(
        instruction: F,
        context: DecodeContext<'_>,
    ) -> Option<Self> {
        WasmAccessOperation::decode(instruction, context).map(Self::WasmAccess)
    }
}

/// The index representation of a memory: 64 bits when the memory is 64-bit, else 32.
#[cfg_attr(not(quench_unoptimized), inline(always))]
const fn index_representation(wide: bool) -> WasmRep {
    if wide {
        WasmRep::Bits64
    } else {
        WasmRep::Int32
    }
}

/// Run `operation` on `frame`: a load's value, or a store's value; `Unresolved` where the frame
/// leaves it, including an out-of-bounds access, which the general step traps.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn step<F: WasmFrame<Concrete<Arenas>>>(
    stage: &mut Concrete<Arenas>,
    frame: &mut F,
    operation: WasmAccessOperation,
) -> Step<u64, F::Control> {
    match operation {
        WasmAccessOperation::Load(op) => direct_load(stage, frame, op),
        WasmAccessOperation::Store(op) => direct_store(stage, frame, op),
        WasmAccessOperation::GenericLoad {
            operator,
            destination,
            memory,
            address,
        } => generic_load(stage, frame, operator, destination, memory, address),
        WasmAccessOperation::GenericStore {
            operator,
            source,
            memory,
            address,
        } => generic_store(stage, frame, operator, source, memory, address),
        WasmAccessOperation::EffectiveAddress {
            destination,
            index,
            memory,
            offset,
        } => effective_address(stage, frame, destination, index, memory, offset),
        WasmAccessOperation::Size(op) => memory_size(stage, frame, op),
        WasmAccessOperation::Fill(op) => memory_fill(stage, frame, op),
        WasmAccessOperation::Copy(op) => memory_copy(stage, frame, op),
    }
}
