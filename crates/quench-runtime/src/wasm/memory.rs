//! Memory layout and scalar access rules. Heap ownership stays in the VM.

use super::{WasmTrap, WasmType, WasmValue};
use crate::bytecode::Register;
use crate::staged::wasm_emit;
use std::ops::Range;

/// The registers a store reserves with its value and its address, until both are read.
const OPERAND_DEPTH_WITH_VALUE: u16 = 2;

mod storage;
pub use storage::*;

const BYTE_PAGE_BITS: u32 = 0;
#[cfg(any(test, feature = "test-support"))]
pub const WASM_PAGE_BYTES: usize = 1 << WASM_PAGE_BITS;

#[derive(Clone, Debug)]
pub struct WasmMemory {
    pub ty: wasmparser::MemoryType,
    pub import: Option<super::WasmImportName>,
}

impl WasmMemory {
    pub fn byte_length(&self) -> Option<usize> {
        if !supported_memory(&self.ty) {
            return None;
        }
        usize::try_from(self.ty.initial)
            .ok()?
            .checked_mul(self.ty.page_size() as usize)
    }
}

pub(crate) fn memory_page_limit(ty: &wasmparser::MemoryType) -> u64 {
    let (bits, index_maximum) = if ty.memory64 {
        (u64::BITS, u64::MAX)
    } else {
        (u32::BITS, u64::from(u32::MAX))
    };
    let pages = (1_u128 << bits) / u128::from(ty.page_size());
    u64::try_from(pages).unwrap_or(u64::MAX).min(index_maximum)
}

pub(crate) fn supported_memory(ty: &wasmparser::MemoryType) -> bool {
    (!ty.shared || ty.maximum.is_some())
        && matches!(ty.page_size_log2(), BYTE_PAGE_BITS | WASM_PAGE_BITS)
        && ty.initial <= memory_page_limit(ty)
        && ty
            .maximum
            .is_none_or(|maximum| maximum >= ty.initial && maximum <= memory_page_limit(ty))
}

pub(crate) fn maximum_bytes(ty: &wasmparser::MemoryType) -> usize {
    let pages = ty.maximum.unwrap_or_else(|| memory_page_limit(ty));
    usize::try_from(u128::from(pages) * u128::from(ty.page_size())).unwrap_or(usize::MAX)
}

#[derive(Clone, Debug)]
pub struct WasmData {
    pub mode: WasmDataMode,
    pub bytes: std::rc::Rc<Vec<u8>>,
}

/// Active segments initialize memory once and start dropped; passive segments
/// remain available until data.drop in each independently rooted instance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WasmDataMode {
    Active {
        memory: u32,
        offset: super::WasmConstantExpression,
    },
    Passive,
}

#[inline]
pub(crate) fn checked_range(
    address: u64,
    length: usize,
    available: usize,
) -> Result<Range<usize>, WasmTrap> {
    let start = usize::try_from(address).map_err(|_| WasmTrap::OutOfBoundsMemory)?;
    let end = start
        .checked_add(length)
        .filter(|end| *end <= available)
        .ok_or(WasmTrap::OutOfBoundsMemory)?;
    Ok(start..end)
}

#[macro_use]
#[path = "../staged/wasm_lists.rs"]
mod wasm_lists;

/// The page size of a Wasm memory as a shift, from the one list the b-jit codes also read.
macro_rules! page_bits_const {
    ($bits:literal) => {
        pub const WASM_PAGE_BITS: u32 = $bits;
    };
}
wasm_page_bits!(page_bits_const);

/// The `MemoryLoad` enum, its discriminants the list's order (`wasm_lists.rs`).
macro_rules! define_memory_loads {
    ($($name:ident $family:ident),* $(,)?) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u32)]
        pub enum MemoryLoad { $($name,)* }
        impl MemoryLoad {
            const ALL: &'static [Self] = &[$(Self::$name,)*];
        }
    };
}
memory_load_list!(define_memory_loads);

/// The loads of the scalar rows run `staged::wasm_memory`'s access (`Access::of_load`); the
/// vector rows, whose widening and splatting are SIMD semantics, decode their own bytes.
macro_rules! loads {
    ($value:ident; scalar { $($scalar:ident, $swidth:ty;)+ } vector { $($name:ident, $word:ty => $result:expr;)+ }) => {
        impl MemoryLoad {
            pub const fn from_tag(tag: u32) -> Option<Self> { if (tag as usize) < Self::ALL.len() { Some(Self::ALL[tag as usize]) } else { None } }
            pub(super) fn from_wasm(op: &wasmparser::Operator<'_>) -> Option<(Self, wasmparser::MemArg)> {
                match op { $(wasmparser::Operator::$scalar { memarg } => Some((Self::$scalar, *memarg)),)+ $(wasmparser::Operator::$name { memarg } => Some((Self::$name, *memarg)),)+ _ => None }
            }
            #[inline(always)] pub(crate) const fn width(self) -> usize { match self { $(Self::$scalar => std::mem::size_of::<$swidth>(),)+ $(Self::$name => std::mem::size_of::<$word>(),)+ } }
            /// The value of a vector load of the zero-extended lane `word` (its `width` bytes, the
            /// staged lane load), the widening, splatting or zeroing the load's own semantics.
            #[inline(always)]
            pub(crate) fn vector_of_word(self, word: u64) -> WasmValue {
                match self {
                    $(Self::$scalar)|+ => unreachable!("a scalar load has an access"),
                    $(Self::$name => {
                        let $value = word as $word;
                        $result
                    },)+
                }
            }
        }
    }
}
loads! { word;
    scalar {
        I32Load, i32; I64Load, i64; F32Load, u32; F64Load, u64;
        I32Load8S, i8; I32Load8U, u8; I32Load16S, i16; I32Load16U, u16;
        I64Load8S, i8; I64Load8U, u8; I64Load16S, i16; I64Load16U, u16; I64Load32S, i32; I64Load32U, u32;
    }
    vector {
        V128Load, u128 => WasmValue::V128(word as u128);
        V128Load8x8S, u64 => super::simd::SimdOperator::I16x8ExtendLowI8x16S.apply(WasmValue::V128(u128::from(word)), None, 0);
        V128Load8x8U, u64 => super::simd::SimdOperator::I16x8ExtendLowI8x16U.apply(WasmValue::V128(u128::from(word)), None, 0);
        V128Load16x4S, u64 => super::simd::SimdOperator::I32x4ExtendLowI16x8S.apply(WasmValue::V128(u128::from(word)), None, 0);
        V128Load16x4U, u64 => super::simd::SimdOperator::I32x4ExtendLowI16x8U.apply(WasmValue::V128(u128::from(word)), None, 0);
        V128Load32x2S, u64 => super::simd::SimdOperator::I64x2ExtendLowI32x4S.apply(WasmValue::V128(u128::from(word)), None, 0);
        V128Load32x2U, u64 => super::simd::SimdOperator::I64x2ExtendLowI32x4U.apply(WasmValue::V128(u128::from(word)), None, 0);
        V128Load8Splat, u8 => super::simd::SimdOperator::I8x16Splat.apply(WasmValue::I32(word as i32), None, 0);
        V128Load16Splat, u16 => super::simd::SimdOperator::I16x8Splat.apply(WasmValue::I32(word as i32), None, 0);
        V128Load32Splat, u32 => super::simd::SimdOperator::I32x4Splat.apply(WasmValue::I32(word as i32), None, 0);
        V128Load64Splat, u64 => super::simd::SimdOperator::I64x2Splat.apply(WasmValue::I64(word as i64), None, 0);
        V128Load32Zero, u32 => WasmValue::V128(u128::from(word));
        V128Load64Zero, u64 => WasmValue::V128(u128::from(word));
    }
}

impl MemoryLoad {
    pub(crate) fn read_atomic(self, bytes: &[u8], address: u64) -> Result<WasmValue, WasmTrap> {
        if !address.is_multiple_of(self.width() as u64) {
            return Err(WasmTrap::UnalignedAtomic);
        }
        self.read(bytes, address)
    }
}

/// The stores of the scalar rows run `staged::wasm_memory`'s access (`Access::of_store`); the
/// vector store is `staged::wasm_memory_vector::store_vector`.
macro_rules! stores {
    (scalar { $($scalar:ident, $swidth:ty, $variant:ident;)+ } vector { $($name:ident, $word:ty;)+ }) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        #[repr(u32)]
        pub enum MemoryStore { $($scalar,)+ $($name,)+ }
        impl MemoryStore {
            const ALL: &'static [Self] = &[$(Self::$scalar,)+ $(Self::$name,)+];
            pub const fn from_tag(tag: u32) -> Option<Self> { if (tag as usize) < Self::ALL.len() { Some(Self::ALL[tag as usize]) } else { None } }
            pub(super) fn from_wasm(op: &wasmparser::Operator<'_>) -> Option<(Self, wasmparser::MemArg)> {
                match op { $(wasmparser::Operator::$scalar { memarg } => Some((Self::$scalar, *memarg)),)+ $(wasmparser::Operator::$name { memarg } => Some((Self::$name, *memarg)),)+ _ => None }
            }
            #[inline(always)] pub const fn value_type(self) -> WasmType { match self { $(Self::$scalar => WasmType::$variant,)+ $(Self::$name => WasmType::V128,)+ } }
            #[inline(always)] pub(crate) const fn width(self) -> usize { match self { $(Self::$scalar => std::mem::size_of::<$swidth>(),)+ $(Self::$name => std::mem::size_of::<$word>(),)+ } }
        }
    }
}
stores! {
    scalar {
        I32Store, i32, I32; I64Store, i64, I64; F32Store, u32, F32; F64Store, u64, F64;
        I32Store8, i8, I32; I32Store16, i16, I32; I64Store8, i8, I64; I64Store16, i16, I64; I64Store32, i32, I64;
    }
    vector { V128Store, u128; }
}

/// The direct opcode for a scalar access, when the memory has a prologue
/// binding register and the access can use the direct memory32 form.
pub(super) fn direct_access(
    operator: &wasmparser::Operator<'_>,
) -> Option<(crate::bytecode::Op, wasmparser::MemArg)> {
    MemoryLoad::from_wasm(operator)
        .and_then(|(load, memarg)| Some((load.direct_op()?, memarg)))
        .or_else(|| {
            MemoryStore::from_wasm(operator)
                .and_then(|(store, memarg)| Some((store.direct_op()?, memarg)))
        })
}

/// Whether a memory access reads or writes; the emit functions name the opcode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Direction {
    Load,
    Store,
}

// Lane accesses compose existing scalar memory access with SIMD lane rules.
macro_rules! lane_accesses {
    ($($wasm:ident, $direction:ident, $access:path, $lane_op:ident;)+) => {
        // HAND-WRITTEN [lane handler]
        // Why: maps each lane access operator to its direction, memarg and lane rule by hand, one arm per operator.
        // Delete by: the Wasm operator table should come from the staged row (staged/wasm_simd_lanes.rs), so this per-operator list is removed.
        fn lane_access(op: &wasmparser::Operator<'_>) -> Option<(Direction, u32, wasmparser::MemArg, super::simd::SimdOperator, u8)> {
            match op {
                $(wasmparser::Operator::$wasm { memarg, lane } => Some((Direction::$direction, $access as u32, *memarg, super::simd::SimdOperator::$lane_op, *lane)),)+
                _ => None,
            }
        }
    }
}
lane_accesses! {
    V128Load8Lane, Load, MemoryLoad::I32Load8U, I8x16ReplaceLane;
    V128Store8Lane, Store, MemoryStore::I32Store8, I8x16ExtractLaneU;
    V128Load16Lane, Load, MemoryLoad::I32Load16U, I16x8ReplaceLane;
    V128Store16Lane, Store, MemoryStore::I32Store16, I16x8ExtractLaneU;
    V128Load32Lane, Load, MemoryLoad::I32Load, I32x4ReplaceLane;
    V128Store32Lane, Store, MemoryStore::I32Store, I32x4ExtractLane;
    V128Load64Lane, Load, MemoryLoad::I64Load, I64x2ReplaceLane;
    V128Store64Lane, Store, MemoryStore::I64Store, I64x2ExtractLane;
}

/// The access an operator names: its direction, its selector, its memarg and, for a lane access,
/// the SIMD lane rule and the lane.
fn access_operator(
    operator: &wasmparser::Operator<'_>,
) -> Option<(
    Direction,
    u32,
    wasmparser::MemArg,
    Option<(super::simd::SimdOperator, u8)>,
)> {
    MemoryLoad::from_wasm(operator)
        .map(|(load, arg)| (Direction::Load, load as u32, arg, None))
        .or_else(|| {
            MemoryStore::from_wasm(operator)
                .map(|(store, arg)| (Direction::Store, store as u32, arg, None))
        })
        .or_else(|| {
            lane_access(operator).map(|(direction, selector, arg, lane_op, lane)| {
                (direction, selector, arg, Some((lane_op, lane)))
            })
        })
}

/// The Memory32 binding `operator` shares with the body's other loads and stores,
/// `memory.size`, `memory.grow` and `memory.fill`, by memory index: one register loaded once
/// per call serves vector and lane accesses as it serves the direct ones.
pub(super) fn direct_access_memory(
    memories: &[WasmMemory],
    operator: &wasmparser::Operator<'_>,
) -> Option<usize> {
    let index = MemoryLoad::from_wasm(operator)
        .map(|(_, memarg)| memarg)
        .or_else(|| MemoryStore::from_wasm(operator).map(|(_, memarg)| memarg))
        .or_else(|| lane_access(operator).map(|(_, _, memarg, _, _)| memarg))
        .map(|memarg| memarg.memory)
        .or(match operator {
            wasmparser::Operator::MemorySize { mem }
            | wasmparser::Operator::MemoryGrow { mem }
            | wasmparser::Operator::MemoryFill { mem } => Some(*mem),
            _ => None,
        })? as usize;
    memories
        .get(index)
        .is_some_and(|memory| !memory.ty.memory64)
        .then_some(index)
}

impl super::Lowering<'_> {
    pub(super) fn memory_binding(
        &mut self,
        index: u32,
    ) -> Result<crate::bytecode::Register, crate::Diagnostic> {
        self.memories.get(index as usize).ok_or_else(|| {
            crate::Diagnostic::unsupported(self.name, "Wasm memory out of bounds")
        })?;
        if let Some(Some(register)) = self.memory_registers.get(index as usize) {
            return Ok(*register);
        }
        self.instance_binding(self.layout.slot(super::WasmBinding::Memory(index as usize)))
    }

    pub(super) fn instance_binding(
        &mut self,
        slot: usize,
    ) -> Result<crate::bytecode::Register, crate::Diagnostic> {
        let register = self.push()?;
        self.emit_emission(wasm_emit::instance_binding(register, slot as u32))?;
        Ok(register)
    }

    pub(super) fn memory_operator(
        &mut self,
        operator: &wasmparser::Operator<'_>,
    ) -> Result<bool, crate::Diagnostic> {
        if self.atomic_operator(operator)? || self.bulk_memory_operator(operator)? {
            return Ok(true);
        }
        if self.direct_memory_operator(operator)? || self.addressed_memory_operator(operator)? {
            return Ok(true);
        }
        self.memory_size_operator(operator)
    }

    /// A lane access: a scalar access of the lane's word composed with the SIMD lane rule.
    // HAND-WRITTEN [lane handler]
    // Why: composes a scalar memory access with the SIMD lane rule by hand, emitting its own load and replace steps.
    // Delete by: the staged Wasm SIMD row (staged/wasm_simd.rs) should own this composition, with the lane rule from its row.
    fn lane_memory_access(&mut self, lane: LaneAccess) -> Result<(), crate::Diagnostic> {
        let lane_selector = lane.lane_op.selector(lane.lane);
        if super::simd::SimdOperator::from_selector(lane_selector).is_none() {
            return Err(crate::Diagnostic::unsupported(
                self.name,
                "invalid SIMD memory lane",
            ));
        }
        let scalar = self.push()?;
        let emissions = match lane.direction {
            Direction::Load => [
                wasm_emit::memory_load(scalar, lane.memory, lane.effective, lane.selector),
                wasm_emit::lane_replace(lane.address, lane.vector, scalar, lane_selector),
            ],
            Direction::Store => [
                wasm_emit::lane_extract(scalar, lane.vector, lane_selector),
                wasm_emit::memory_store(scalar, lane.memory, lane.effective, lane.selector),
            ],
        };
        for emission in emissions {
            self.emit_emission(emission)?;
        }
        Ok(())
    }

    fn memory_size_operator(
        &mut self,
        operator: &wasmparser::Operator<'_>,
    ) -> Result<bool, crate::Diagnostic> {
        let (index, grow) = match operator {
            wasmparser::Operator::MemorySize { mem } => (*mem, false),
            wasmparser::Operator::MemoryGrow { mem } => (*mem, true),
            _ => return Ok(false),
        };
        self.memories.get(index as usize).ok_or_else(|| {
            crate::Diagnostic::unsupported(self.name, "Wasm memory out of bounds")
        })?;
        if self.path == super::Reachability::Dead {
            return Ok(true);
        }
        let delta = if grow { Some(self.pop()?) } else { None };
        let result = self.push()?;
        let depth = self.depth;
        let memory = self.memory_binding(index)?;
        let emission = match delta {
            Some(delta) => wasm_emit::memory_grow(result, memory, delta),
            None => wasm_emit::memory_size(result, memory),
        };
        self.emit_emission(emission)?;
        self.depth = depth;
        Ok(true)
    }
}

/// The operands of one addressed access: its direction, its selector, the stored value when it
/// has one, the address, the memory and the effective address.
struct AddressedAccess {
    direction: Direction,
    selector: u32,
    value: Option<Register>,
    address: Register,
    memory: Register,
    effective: Register,
}

/// The operands of one lane access: its direction and the SIMD lane rule with its lane, the
/// memory access's selector, the address, the vector, the memory and the effective address.
struct LaneAccess {
    direction: Direction,
    lane_op: super::simd::SimdOperator,
    lane: u8,
    selector: u32,
    address: Register,
    vector: Register,
    memory: Register,
    effective: Register,
}

impl super::Lowering<'_> {
    pub(super) fn data_slot(&self, index: u32) -> Result<u16, crate::Diagnostic> {
        self.data.get(index as usize).ok_or_else(|| {
            crate::Diagnostic::unsupported(self.name, "Wasm data segment out of bounds")
        })?;
        Ok(self.layout.slot(super::WasmBinding::Data(index as usize)) as u16)
    }
}

mod access;
mod direct;
pub use direct::addressable_in_place;
mod bulk;
#[cfg(test)]
mod storage_tests;
