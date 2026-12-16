//! The interpreter's stage: every staged operation run on machine words of live memory.

use crate::staged::ArenaStage;
use crate::staged::LoadCell;
use crate::staged::Resolve;
use crate::staged::StoreCell;
use quench_edge::ShapeId;
use super::machine::Machine;
use super::region::Access;
use super::wasm::Width;
use super::wasm_concrete::ConcreteWasm;
use super::{AllocKind, CallKind, Stage, Table};
use crate::wasm::conversion::ScalarConversionOperator;
use crate::wasm::integer::I64BinaryOperator as IntegerBinary;

mod arenas;
mod copy;

pub use arenas::Arenas;
use copy::{copy_overlapping_run, copy_remaining_run};

/// Bytes in a wide (16-bit) unit.
const CONCRETE_WIDE_UNIT_BYTES: usize = 2;
/// Bytes in a 16-bit word.
const CONCRETE_U16_BYTES: usize = 2;
/// Bytes in a 64-bit word: the widest word a short copy or fill reads.
const CONCRETE_U64_BYTES: usize = 8;
/// The largest span a short copy takes as two overlapping words; longer ones are a memcpy.
const SHORT_COPY_MAX: usize = 16;
/// The largest fill a short fill takes as two overlapping words; longer ones are a memset.
const SHORT_FILL_MAX: u64 = 16;
/// The low byte of a word.
const LOW_BYTE_MASK: u64 = 0xff;
/// A byte repeated across a 64-bit word.
const BYTE_REPEAT: u64 = 0x0101_0101_0101_0101;

/// No arena bases: a stage that resolves no arena id. An id row on it does not compile.
#[derive(Clone, Copy)]
pub struct NoArenas;

/// The interpreter's stage: machine words, read from live memory. It knows every condition,
/// so a guard never fails and each `choose` runs one arm.
#[derive(Clone, Copy)]
pub struct Concrete<A = NoArenas> {
    arenas: A,
    /// The heap whose store barrier `store_gate` reads; null where no store runs.
    heap: *const crate::heap::Heap,
}

impl Concrete<NoArenas> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn new() -> Self {
        Self {
            arenas: NoArenas,
            heap: std::ptr::null(),
        }
    }
}

impl Default for Concrete<NoArenas> {
    fn default() -> Self {
        Self::new()
    }
}

impl<A> Concrete<A> {
    /// The `T` at `base + offset`, which need not be aligned (a typed array's bytes).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn read<T>(&self, base: u64, offset: i32) -> T {
        // SAFETY: a staged operation loads only from a live record, backing or buffer at a layout offset.
        unsafe { ((base as *const u8).offset(offset as isize) as *const T).read_unaligned() }
    }

    /// Writes `value` at `base + offset`, which need not be aligned.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn write<T>(&self, base: u64, offset: i32, value: T) {
        // SAFETY: as `read`; a store writes only a live backing or buffer.
        unsafe { ((base as *mut u8).offset(offset as isize) as *mut T).write_unaligned(value) }
    }
}

impl Concrete<Arenas> {
    /// The stage of reads over `arenas`: the bases an operation resolves an arena id against.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn over(arenas: Arenas) -> Self {
        Self {
            arenas,
            heap: std::ptr::null(),
        }
    }

    /// The stage of reads from `heap`'s arenas: the property values, extras records, element runs and
    /// environment runs an operation resolves an id against. No store barrier: a caller takes its own.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn reading(heap: &crate::heap::Heap) -> Self {
        Self::over(Arenas::of(
            &heap.properties,
            heap.object_record_base().map_or(0, |base| base as u64),
            heap.array_record_base().map_or(0, |base| base as u64),
            &heap.extras_arena,
            &heap.element_arena,
            &heap.environment_runs,
            heap.function_record_base().map_or(0, |base| base as u64),
            (
                heap.string_record_base().map_or(0, |base| base as u64),
                heap.iterator_record_base().map_or(0, |base| base as u64),
                heap.collection_record_base().map_or(0, |base| base as u64),
            ),
            heap.string_unit_bases().unwrap_or_default(),
        ))
    }

    /// `storing` over the running VM's heap.
    #[cfg(not(stencil_build))]
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub fn storing_in(vm: &crate::vm::Vm) -> Self {
        Self::storing(&raw const vm.heap)
    }

    /// The stage of stores into `heap`'s objects.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn storing(heap: *const crate::heap::Heap) -> Self {
        // SAFETY: the caller's heap is live.
        let mut stage = Self::reading(unsafe { &*heap });
        stage.heap = heap;
        stage
    }
}

crate::projection!([A] Concrete<A> => Concrete);

impl<A: Copy> Machine for Concrete<A> {
    type Word = u64;

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn operate(&mut self, operator: IntegerBinary, width: Width, left: u64, right: u64) -> u64 {
        ConcreteWasm.operate(operator, width, left, right)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn convert(&mut self, operator: ScalarConversionOperator, value: u64) -> u64 {
        ConcreteWasm.convert(operator, value)
    }
}

impl ArenaStage for Concrete<Arenas> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn walk_prototypes(
        &mut self,
        object: u64,
        target: u64,
        max_depth: u32,
    ) -> (bool, bool) {
        super::object::walk_prototypes_loop(self, object, target, max_depth)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn table(&mut self, table: Table, _: Resolve) -> u64 {
        self.arenas.base(table)
    }
}

impl<A: Copy> Stage for Concrete<A> {
    type Proof = ();
    type Cond = bool;
    type Miss = ();
    type Imm = u64;
    fn call(&mut self, _kind: CallKind) {}
    fn allocate(&mut self, _kind: AllocKind) {}
    fn heap_read(&mut self) {}
    fn heap_write(&mut self) {}

    #[inline]
    fn site(&mut self, v: u64) -> u64 {
        v
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn load_site(&mut self, _at: Access, base: u64, offset: u64) -> u64 {
        // SAFETY: as `load_u64`; the offset is a layout offset the site proved.
        unsafe { ((base as *const u8).offset(offset as isize) as *const u64).read_unaligned() }
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn shape_in_site(&mut self, shape: u64, shapes: &[ShapeId]) -> bool {
        self.shape_in(shape, shapes)
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn load_cell(&mut self, cell: LoadCell, _at: Access, base: u64, offset: i32) -> u64 {
        match cell {
            // SAFETY: a staged operation loads only from a live record or table at a layout offset.
            LoadCell::U32 => u64::from(unsafe {
                ((base as *const u8).offset(offset as isize) as *const u32).read()
            }),
            // SAFETY: as `U32`. Unaligned: an `ObjectHead` is `packed(4)`, so the payload word of every other record
            // in its space sits 4 bytes off an 8-byte boundary (the same `mov` on x86-64 and AArch64).
            LoadCell::U64 => unsafe {
                ((base as *const u8).offset(offset as isize) as *const u64).read_unaligned()
            },
            LoadCell::U8 => u64::from(self.read::<u8>(base, offset)),
            LoadCell::U16 => u64::from(self.read::<u16>(base, offset)),
            LoadCell::I8 => u64::from(self.read::<i8>(base, offset) as i32 as u32),
            LoadCell::I16 => u64::from(self.read::<i16>(base, offset) as i32 as u32),
            LoadCell::I32 | LoadCell::F32 => u64::from(self.read::<u32>(base, offset)),
            LoadCell::F64 => self.read::<u64>(base, offset),
        }
    }
    super::word_ops::word_stage_ops!();
    /// A plain Rust loop: the body runs on the state until it says the loop ends.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn loop_words<const N: usize>(
        &mut self,
        init: [u64; N],
        body: impl FnMut(&mut Self, [u64; N]) -> (bool, [u64; N]),
    ) -> [u64; N] {
        super::stage::run_words_loop(self, init, body)
    }
    #[inline]
    fn uextend32(&mut self, a: u64) -> u64 {
        a
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn store_cell(&mut self, cell: StoreCell, _at: Access, base: u64, offset: i32, value: u64) {
        match cell {
            // SAFETY: a staged operation stores only into a live record or backing at a layout offset.
            StoreCell::U32 => unsafe {
                ((base as *mut u8).offset(offset as isize) as *mut u32).write(value as u32)
            },
            // SAFETY: as `U32`; unaligned for the payload word of a `packed(4)` record (`load_u64`).
            StoreCell::U64 => unsafe {
                ((base as *mut u8).offset(offset as isize) as *mut u64).write_unaligned(value)
            },
            StoreCell::U8 => self.write(base, offset, value as u8),
            StoreCell::U16 => self.write(base, offset, value as u16),
            StoreCell::F32 => self.write(base, offset, value as u32),
            StoreCell::F64 => self.write(base, offset, value),
        }
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    // `Value::number` without its call (`Value::number_inline`): an element or slot read boxes its Number in
    // place, as the row's other arms make their words.
    fn box_number(&mut self, number: super::Float64<u64>) -> u64 {
        crate::Value::number_inline(f64::from_bits(number.word())).to_bits()
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn clamp_u8(&mut self, a: u64) -> u64 {
        u64::from(super::math::clamp_u8(f64::from_bits(a)))
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn fill_window(
        &mut self,
        top: u64,
        undefined: u64,
        prefix: &[u64],
        passed: super::Passed<'_, u64>,
        registers: u16,
    ) {
        match passed {
            // SAFETY: the window at `top` holds `registers` words, none live, and the `count` arguments lie
            // outside it (`protocol::fill_window`): the interpreter's own fill and argument copy.
            super::Passed::Window { arguments, count } if prefix.is_empty() => unsafe {
                crate::vm::fill_registers(
                    top as *mut crate::Value,
                    usize::from(registers),
                    crate::Value::from_bits(undefined),
                );
                crate::vm::copy_arguments(
                    top as *mut crate::Value,
                    arguments as *const crate::Value,
                    count.min(registers),
                );
            },
            super::Passed::Window { .. } |
            super::Passed::List { .. } => super::fill_by_rows(self, top, undefined, prefix, passed, registers),
        }
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn shape_in(&mut self, shape: u64, shapes: &[ShapeId]) -> bool {
        u32::try_from(shape).is_ok_and(|shape| shapes.binary_search(&ShapeId::from_raw(shape)).is_ok())
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn guard(&mut self, cond: bool, _miss: ()) -> Option<()> {
        cond.then_some(())
    }
    #[inline]
    fn known(&self, cond: bool) -> Option<bool> {
        Some(cond)
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn store_gate(&mut self, space: super::StagedRecordSpace, record_id: u64, value: u64) -> bool {
        // SAFETY: a stage that stores holds its live heap.
        !self.heap.is_null()
            && unsafe {
                (*self.heap).store_unlogged(space, record_id as u32, crate::Value::from_bits(value))
            }
    }
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn held_store_gate(
        &mut self,
        space: super::StagedRecordSpace,
        record_id: u64,
        value: u64,
    ) -> bool {
        // SAFETY: a stage that stores holds its live heap.
        !self.heap.is_null()
            && unsafe {
                (*self.heap).held_store_unlogged(
                    space,
                    record_id as u32,
                    crate::Value::from_bits(value),
                )
            }
    }
    #[inline]
    fn immediate_store_open(&mut self) -> bool {
        // An immediate store needs no barrier log: old records keep no counts to update.
        true
    }
    /// The tuned search of `vm::wtf16::search` (memchr, the block filter, memmem; memrchr or memmem's
    /// reverse search backward for ASCII, `Units::rfind` otherwise).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn search_span(
        &mut self,
        direction: super::spans::Direction,
        text: super::spans::UnitSpan<u64>,
        needle: super::spans::UnitSpan<u64>,
        from: u64,
    ) -> (bool, u64) {
        let found = match direction {
            super::spans::Direction::Forward => {
                super::spans::concrete_units(text).find(super::spans::concrete_units(needle), from as usize)
            }
            super::spans::Direction::Backward => {
                super::spans::concrete_units(text).rfind(super::spans::concrete_units(needle), from as usize)
            }
        };
        (
            found.is_some(),
            found.map_or(u64::MAX, |index| index as u64),
        )
    }
    /// Slice equality of the units from `start`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn span_equal_at(
        &mut self,
        text: super::spans::UnitSpan<u64>,
        needle: super::spans::UnitSpan<u64>,
        start: u64,
    ) -> bool {
        let start = start as usize;
        super::spans::concrete_units(text).slice(start..start + needle.length as usize)
            == super::spans::concrete_units(needle)
    }
    /// memcpy of the units.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn copy_span(&mut self, wide: bool, target: u64, source: u64, length: u64) {
        let bytes = length as usize * if wide { CONCRETE_WIDE_UNIT_BYTES } else { 1 };
        // SAFETY: a Concrete span names live, disjoint units the caller holds for the call.
        unsafe {
            // A short run is cheaper copied in line than through a memcpy call.
            if (CONCRETE_U16_BYTES..=SHORT_COPY_MAX).contains(&bytes) {
                copy_overlapping_run(source as *const u8, target as *mut u8, bytes);
            } else if bytes == 1 {
                (target as *mut u8).write((source as *const u8).read());
            } else {
                copy_remaining_run(source, target, bytes);
            }
        }
    }
    /// memset of a byte, or a slice fill of a wide unit.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn fill_span(&mut self, wide: bool, target: u64, unit: u64, length: u64) {
        // SAFETY: a Concrete span names live units the caller holds for the call.
        unsafe {
            if wide {
                std::slice::from_raw_parts_mut(target as *mut u16, length as usize)
                    .fill(unit as u16);
            } else if (CONCRETE_U64_BYTES as u64..=SHORT_FILL_MAX).contains(&length) {
                // A short fill is two overlapping words of the byte, from each end, not a memset call.
                let (to, word) = (target as *mut u8, (unit & LOW_BYTE_MASK) * BYTE_REPEAT);
                to.cast::<u64>().write_unaligned(word);
                to.add(length as usize - CONCRETE_U64_BYTES)
                    .cast::<u64>()
                    .write_unaligned(word);
            } else {
                std::slice::from_raw_parts_mut(target as *mut u8, length as usize).fill(unit as u8);
            }
        }
    }
    /// The slice loop of the case map, which the compiler vectorizes.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn case_span(&mut self, target: u64, source: u64, length: u64, upper: bool) {
        // SAFETY: a Concrete span names live, disjoint bytes the caller holds for the call; the
        // target may be uninitialized, so it is written through its pointer only.
        let bytes = unsafe { std::slice::from_raw_parts(source as *const u8, length as usize) };
        let out = target as *mut u8;
        for (index, byte) in bytes.iter().enumerate() {
            let mapped = if upper {
                byte.to_ascii_uppercase()
            } else {
                byte.to_ascii_lowercase()
            };
            unsafe { out.add(index).write(mapped) };
        }
    }
    /// The slice scan of the case map's first change: it stops at the first byte it changes.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn case_first_change_span(&mut self, source: u64, length: u64, upper: bool) -> u64 {
        // SAFETY: a Concrete span names live bytes the caller holds for the call.
        let bytes = unsafe { std::slice::from_raw_parts(source as *const u8, length as usize) };
        let changing = if upper { b'a'..=b'z' } else { b'A'..=b'Z' };
        let first = bytes.iter().position(|byte| changing.contains(byte));
        first.unwrap_or(bytes.len()) as u64
    }
}
