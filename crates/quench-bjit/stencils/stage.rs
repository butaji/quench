//! The stage the b-jit rows run on: machine words computed in registers, conditions as `bool`,
//! a failed guard as `None` (the row's caller leaves through its exit hole), and a per-site
//! operand (`site`) as the address of the next value hole `HOLE_V<n>`, which the stitcher
//! patches into the instruction that uses it. An operation with no stencil form calls an
//! `UNSUPPORTED_*` symbol, which `build.rs` rejects, so a row cannot silently use one.

use crate::layout::{
    JS_STEP_ARRAY_RECORD_BASE, JS_STEP_COLLECTION_RECORD_BASE, JS_STEP_ITERATOR_RECORD_BASE, JS_STEP_STRING_RECORD_BASE, JS_STEP_ELEMENT_RUN_BASE, JS_STEP_ENVIRONMENT_RUN_BASE,
    JS_STEP_EXTRAS_RECORD_BASE, JS_STEP_OBJECT_RECORD_BASE, JS_STEP_FUNCTION_RECORD_BASE, JS_STEP_FUNCTION_MARK_BLOCK_COUNT, JS_STEP_FUNCTION_MARK_BLOCKS,
    JS_STEP_OBJECT_MARK_BLOCK_COUNT, JS_STEP_OBJECT_MARK_BLOCKS, JS_STEP_PROPERTY_BUFFER,
    JS_STEP_STRING_LATIN1_BASE, JS_STEP_STRING_WIDE_BASE,
    JS_STEP_STORE_WATCH, JS_STEP_STORES_SPECIALIZED, LAYOUT_TABLE_BASE, PROPERTY_BUFFER_BASE,
};
use crate::staged::barrier::{MarkList, held_unlogged, store_unlogged};
use crate::staged::region::{Access, Region};
use crate::staged::machine::Machine;
use crate::staged::{AllocKind, ArenaStage, CallKind, LoadCell, Resolve, StoreCell, Passed, Stage, StagedRecordSpace, Table};
use crate::typed_ir::Type;
use crate::words::{HOLE_FOURTH, HOLE_THIRD, LAST_HOLE, S, WORD_BYTES, WORD_BYTES_I32, hole, payload};

// Statics, not functions: an operation with no stencil form reads one, so its relocation fails the
// build as a call's would, but the path holds no call, which would keep LLVM from unrolling a loop
// over static data (an IC's ops) whose unrolled form never reaches it.
unsafe extern "C" {
    static UNSUPPORTED_shape_in: u8;
    static UNSUPPORTED_dispatch: u8;
    static UNSUPPORTED_site: u8;
}

/// The word an unsupported operation answers: a volatile read of its `UNSUPPORTED_*` static, which
/// no optimization folds away, so the relocation stays and fails the build.
macro_rules! unsupported {
    ($symbol:ident) => {
        // SAFETY: never run; the relocation against the static fails the build.
        u64::from(unsafe { core::ptr::read_volatile(&raw const $symbol) })
    };
}

/// The stencil stage; `sites` is the number of the next value hole a `site` call names,
/// and `payload` the activation's dispatch payload
/// (`JsStepDispatch`), which the process tables (`table`) and the barrier words (`store_gate`)
/// are read through. A row that needs neither carries no dispatch.
/// The stage of a row's staged step, bound to the dispatch payload of the row's activation (`payload`),
/// through which the step's arena reads go.
#[inline(always)]
pub(crate) fn bound_stage(s: &S, first: u8) -> StencilStage {
    let mut stage = StencilStage::from_hole(first);
    stage.bind_dispatch(payload(s));
    stage
}

#[derive(Clone, Copy)]
pub(crate) struct StencilStage<A = ()> {
    sites: u8,
    payload: Option<u64>,
    arenas: std::marker::PhantomData<A>,
}

impl StencilStage {
    /// A stage whose first `site` is hole `first`.
    #[inline(always)]
    pub(crate) fn from_hole(first: u8) -> Self {
        Self {
            sites: first,
            payload: None,
            arenas: std::marker::PhantomData,
        }
    }

    /// As `from_hole`, for a row whose operations address a process table through `payload`.
    #[inline(always)]
    pub(crate) fn with_payload(first: u8, payload: u64) -> Self {
        Self {
            sites: first,
            payload: Some(payload),
            arenas: std::marker::PhantomData,
        }
    }
}

impl StencilStage {
    /// The stage with no dispatch bound, as the shared rows construct the interpreter's `Concrete`.
    #[inline(always)]
    pub(crate) fn new() -> Self {
        Self {
            sites: 0,
            payload: None,
            arenas: std::marker::PhantomData,
        }
    }
}

impl<A> StencilStage<A> {
    /// Bind the dispatch that supplied the record table, including the arenas it indexes.
    #[inline(always)]
    pub(crate) fn bind_dispatch(&mut self, payload: usize) {
        self.payload = Some(payload as u64);
    }

    /// Binding is static for a stencil. An unbound table read must fail at build time.
    #[inline(always)]
    fn dispatch(&self) -> u64 {
        self.payload.unwrap_or_else(|| unsupported!(UNSUPPORTED_dispatch))
    }




    /// The `T` at `base + offset`, which need not be aligned (a typed array's bytes).
    #[inline(always)]
    fn read<T>(&self, base: u64, offset: i32) -> T {
        // SAFETY: a staged operation loads only from a live record, backing or buffer at a layout offset.
        unsafe { (base.wrapping_add(offset as i64 as u64) as *const T).read_unaligned() }
    }

    /// Writes `value` at `base + offset`, which need not be aligned.
    #[inline(always)]
    fn write<T>(&self, base: u64, offset: i32, value: T) {
        // SAFETY: as `read`; a store writes only a live backing or buffer.
        unsafe { (base.wrapping_add(offset as i64 as u64) as *mut T).write_unaligned(value) }
    }

}

impl<A> StencilStage<A> {
    /// The dispatch word that says the run stores specialized (`JS_STEP_STORES_SPECIALIZED`), read from `payload`;
    /// `slot_store::store_admitted` tests it.
    #[inline(always)]
    pub(crate) fn stores_specialized(&mut self, payload: u64) -> u64 {
        self.load_u64(
            Region::Dispatch.mutable(),
            payload,
            JS_STEP_STORES_SPECIALIZED as i32,
        )
    }
}

/// The per-site operand of the row's stage: the address of its next value hole (`Stage::site`), which the
/// stitcher patches into the instruction that uses it.
#[inline(always)]
pub(crate) fn stage_site(stage: &mut StencilStage) -> u64 {
    stage.site(0)
}

crate::projection!([A] StencilStage<A> => StencilStage);

/// The stencil stage never rewrites a record: a requicken leaves through its miss edge (`Miss = ()`), and the
/// interpreter switches the record when it runs the row after the exit.
impl<A> crate::staged::requicken_trait::Requicken for StencilStage<A> {
    type Record = ();
    type Row = ();

    #[inline(always)]
    fn requicken<T: Copy>(&mut self, _record: (), _to: (), _assumed: T, _miss: ()) -> Option<()> {
        None
    }
}

impl<A> Machine for StencilStage<A> {
    type Word = u64;

    crate::staged::wasm_concrete::machine_operators! {}
}

impl<A> Stage for StencilStage<A> {
    type Proof = ();
    type Cond = bool;
    type Miss = ();
    type Imm = u64;
    fn call(&mut self, _kind: CallKind) {}
    fn allocate(&mut self, _kind: AllocKind) {}
    fn heap_read(&mut self) {}
    fn heap_write(&mut self) {}

    #[inline(always)]
    fn site(&mut self, _v: u64) -> u64 {
        let n = self.sites;
        self.sites += 1;
        // SAFETY: only the addresses of the statics are taken.
        unsafe {
            match n {
                0 => hole::<0>() as u64,
                1 => hole::<1>() as u64,
                HOLE_THIRD => hole::<HOLE_THIRD>() as u64,
                HOLE_FOURTH => hole::<HOLE_FOURTH>() as u64,
                LAST_HOLE => hole::<LAST_HOLE>() as u64,
                _ => unsupported!(UNSUPPORTED_site),
            }
        }
    }
    #[inline(always)]
    fn load_site(&mut self, _at: Access, base: u64, offset: u64) -> u64 {
        // SAFETY: the offset is a layout offset the site proved.
        unsafe { ((base.wrapping_add(offset)) as *const u64).read() }
    }
    #[inline(always)]
    fn shape_in_site(&mut self, shape: u64, _shapes: &[quench_edge::ShapeId]) -> bool {
        let _ = shape;
        unsupported!(UNSUPPORTED_shape_in) != 0
    }
    #[inline(always)]
    fn load_cell(&mut self, cell: LoadCell, _at: Access, base: u64, offset: i32) -> u64 {
        let addr = base.wrapping_add(offset as i64 as u64);
        // SAFETY: a staged operation loads only from a live record or table at a layout offset.
        match cell {
            LoadCell::U32 => u64::from(unsafe { (addr as *const u32).read() }),
            LoadCell::U64 => unsafe { (addr as *const u64).read() },
            LoadCell::U8 => u64::from(unsafe { (addr as *const u8).read() }),
            LoadCell::U16 => u64::from(unsafe { (addr as *const u16).read() }),
            LoadCell::I8 => u64::from(self.read::<i8>(base, offset) as i32 as u32),
            LoadCell::I16 => u64::from(self.read::<i16>(base, offset) as i32 as u32),
            LoadCell::I32 | LoadCell::F32 => u64::from(self.read::<u32>(base, offset)),
            LoadCell::F64 => self.read::<u64>(base, offset),
        }
    }
    crate::staged::word_ops::word_stage_ops!();
    /// A plain Rust loop: a stencil holds no call, and the body runs on the state until it says the loop ends.
    #[inline(always)]
    fn loop_words<const N: usize>(
        &mut self,
        init: [u64; N],
        body: impl FnMut(&mut Self, [u64; N]) -> (bool, [u64; N]),
    ) -> [u64; N] {
        crate::staged::run_words_loop(self, init, body)
    }
    #[inline(always)]
    fn uextend32(&mut self, a: u64) -> u64 {
        // SAFETY: the operation's contract is a 32-bit word (a width-checked index or length), which
        // the guard before it proved; LLVM drops the extension and any range check on the result.
        unsafe { core::hint::assert_unchecked(a <= u64::from(u32::MAX)) };
        a
    }
    #[inline(always)]
    fn store_cell(&mut self, cell: StoreCell, _at: Access, base: u64, offset: i32, value: u64) {
        let addr = base.wrapping_add(offset as i64 as u64);
        // SAFETY: a staged operation stores only into a live record or backing at a layout offset.
        match cell {
            StoreCell::U32 => unsafe { (addr as *mut u32).write(value as u32) },
            StoreCell::U64 => unsafe { (addr as *mut u64).write(value) },
            StoreCell::U8 => self.write(base, offset, value as u8),
            StoreCell::U16 => self.write(base, offset, value as u16),
            StoreCell::F32 => self.write(base, offset, value as u32),
            StoreCell::F64 => self.write(base, offset, value),
        }
    }
    #[inline(always)]
    fn box_number(&mut self, number: crate::staged::Float64<u64>) -> u64 {
        // `Value::number` (`words::canonical`): its truncation is the target's own instruction, where
        // a saturating `as` cast would load its bounds from a constant pool a stencil may not use.
        crate::words::canonical(f64::from_bits(number.word()))
    }
    #[inline(always)]
    fn clamp_u8(&mut self, a: u64) -> u64 {
        crate::units::clamp_u8(a)
    }
    #[inline(always)]
    fn store_gate(&mut self, space: StagedRecordSpace, record_id: u64, value: u64) -> bool {
        let list = match space {
            StagedRecordSpace::Object => MarkList {
                blocks: JS_STEP_OBJECT_MARK_BLOCKS,
                count: JS_STEP_OBJECT_MARK_BLOCK_COUNT,
            },
            StagedRecordSpace::Function => MarkList {
                blocks: JS_STEP_FUNCTION_MARK_BLOCKS,
                count: JS_STEP_FUNCTION_MARK_BLOCK_COUNT,
            },
        };
        let payload = self.dispatch();
        store_unlogged(
            self,
            payload,
            JS_STEP_STORE_WATCH,
            list,
            record_id,
            value,
            (),
        )
        .is_some()
    }
    #[inline(always)]
    fn held_store_gate(&mut self, space: StagedRecordSpace, record_id: u64, value: u64) -> bool {
        let list = match space {
            StagedRecordSpace::Object => MarkList {
                blocks: JS_STEP_OBJECT_MARK_BLOCKS,
                count: JS_STEP_OBJECT_MARK_BLOCK_COUNT,
            },
            StagedRecordSpace::Function => MarkList {
                blocks: JS_STEP_FUNCTION_MARK_BLOCKS,
                count: JS_STEP_FUNCTION_MARK_BLOCK_COUNT,
            },
        };
        let payload = self.dispatch();
        held_unlogged(
            self,
            payload,
            (JS_STEP_STORE_WATCH, crate::layout::STORE_WATCH_COUNTS),
            list,
            record_id,
            value,
            (),
        )
        .is_some()
    }
    #[inline(always)]
    fn immediate_store_open(&mut self) -> bool {
        // A row given no payload has no gate word to read; its immediate stores stay open, as they
        // were before counts were read (each counted store row is given the payload).
        let Some(payload) = self.payload else {
            return true;
        };
        // SAFETY: a payload word at a layout offset; a row that stores was given the live payload.
        let watch = unsafe { ((payload as usize + JS_STEP_STORE_WATCH) as *const u64).read() };
        watch & crate::layout::STORE_WATCH_COUNTS == 0
    }
    #[inline(always)]
    fn shape_in(&mut self, shape: u64, _shapes: &[quench_edge::ShapeId]) -> bool {
        let _ = shape;
        unsupported!(UNSUPPORTED_shape_in) != 0
    }
    #[inline(always)]
    fn guard(&mut self, cond: bool, _miss: ()) -> Option<()> {
        if cond {
            return Some(());
        }
        // A failed guard leaves through an exit hole: the hot path stays straight.
        core::hint::cold_path();
        None
    }
    #[inline(always)]
    fn effect_if_both(
        &mut self,
        first: bool,
        second: impl FnOnce(&mut Self) -> bool,
        then: impl FnOnce(&mut Self),
        cold: impl FnOnce(&mut Self),
    ) {
        if first && second(self) {
            then(self)
        } else {
            cold(self)
        }
    }
    fn known(&self, _cond: bool) -> Option<bool> {
        None
    }
    /// `fill_by_rows` with volatile stores: the window's prefix, the arguments it holds room for,
    /// then `undefined`. The stores are volatile so LLVM cannot make the loop a `memcpy` or `memset`
    /// call, which a stencil may not make. The window's `registers` words lie at the lane stack's
    /// top, which admission proved free.
    #[inline(always)]
    fn fill_window(
        &mut self,
        top: u64,
        undefined: u64,
        prefix: &[u64],
        passed: Passed<'_, u64>,
        registers: u16,
    ) {
        let mut next = 0_usize;
        for bits in prefix.iter().take(usize::from(registers)) {
            store_window_word(top, next, *bits);
            next += 1;
        }
        next = store_passed(self, top, passed, registers, next);
        for register in next..usize::from(registers) {
            store_window_word(top, register, undefined);
        }
    }
}

impl<A> ArenaStage for StencilStage<A> {
    #[inline(always)]
    fn walk_prototypes(
        &mut self,
        object: u64,
        target: u64,
        max_depth: u32,
    ) -> (bool, bool) {
        crate::staged::object::walk_prototypes_loop(self, object, target, max_depth)
    }
    #[inline(always)]
    fn table(&mut self, table: Table, _: Resolve) -> u64 {
        match table {
            // The arena's header is the allocator's own, whose base native code reads each time.
            Table::PropertyValues => {
                let header = self.load_u64(
                    Region::Dispatch.mutable(),
                    self.dispatch(),
                    JS_STEP_PROPERTY_BUFFER as i32,
                );
                self.load_u64(
                    Region::HeapMeta.mutable(),
                    header,
                    PROPERTY_BUFFER_BASE as i32,
                )
            }
            Table::ObjectRecords => self.load_u64(
                Region::Dispatch.mutable(),
                self.dispatch(),
                JS_STEP_OBJECT_RECORD_BASE as i32,
            ),
            Table::ArrayRecords => self.load_u64(
                Region::Dispatch.mutable(),
                self.dispatch(),
                JS_STEP_ARRAY_RECORD_BASE as i32,
            ),
            Table::ExtrasRecords => self.load_u64(
                Region::Dispatch.mutable(),
                self.dispatch(),
                JS_STEP_EXTRAS_RECORD_BASE as i32,
            ),
            // The element arena's base, which the dispatch head holds beside the extras base.
            Table::ElementRuns => self.load_u64(
                Region::Dispatch.mutable(),
                self.dispatch(),
                JS_STEP_ELEMENT_RUN_BASE as i32,
            ),
            // The environment arena's base, which the dispatch head holds beside the element base.
            Table::EnvironmentRuns => self.load_u64(
                Region::Dispatch.mutable(),
                self.dispatch(),
                JS_STEP_ENVIRONMENT_RUN_BASE as i32,
            ),
            Table::FunctionRecords => self.load_u64(
                Region::Dispatch.mutable(),
                self.dispatch(),
                JS_STEP_FUNCTION_RECORD_BASE as i32,
            ),
            Table::StringRecords => self.load_u64(
                Region::Dispatch.mutable(),
                self.dispatch(),
                JS_STEP_STRING_RECORD_BASE as i32,
            ),
            Table::IteratorRecords => self.load_u64(
                Region::Dispatch.mutable(),
                self.dispatch(),
                JS_STEP_ITERATOR_RECORD_BASE as i32,
            ),
            Table::CollectionRecords => self.load_u64(
                Region::Dispatch.mutable(),
                self.dispatch(),
                JS_STEP_COLLECTION_RECORD_BASE as i32,
            ),
            // The Latin-1 and wide unit arenas' bases, which the dispatch head holds beside the string record base.
            Table::LatinUnits => self.load_u64(
                Region::Dispatch.mutable(),
                self.dispatch(),
                JS_STEP_STRING_LATIN1_BASE as i32,
            ),
            Table::WideUnits => self.load_u64(
                Region::Dispatch.mutable(),
                self.dispatch(),
                JS_STEP_STRING_WIDE_BASE as i32,
            ),
            // A static of the runtime at a fixed address: no field to load.
            Table::Layouts => LAYOUT_TABLE_BASE,
        }
    }
}

/// Writes `value` to the window's word `index` (bytes from `top`), volatile as `fill_window` needs.
#[inline(always)]
fn store_window_word(top: u64, index: usize, value: u64) {
    // SAFETY: as `fill_window`; `index` is below `registers`.
    unsafe { (top.wrapping_add((index * WORD_BYTES) as u64) as *mut u64).write_volatile(value) }
}

/// The arguments the window holds room for, stored from word `next` on; returns the next free word.
#[inline(always)]
fn store_passed<A>(
    stage: &mut StencilStage<A>,
    top: u64,
    passed: Passed<'_, u64>,
    registers: u16,
    mut next: usize,
) -> usize {
    for index in 0..passed.count().min(usize::from(registers) - next) {
        let value = match passed {
            Passed::Window { arguments, .. } => stage.load_u64(
                Region::Frame.mutable(),
                arguments,
                (index * WORD_BYTES) as i32,
            ),
            Passed::List {
                file,
                registers: indices,
            } => stage.load_u64(
                Region::Frame.mutable(),
                file,
                i32::from(indices[index].raw()) * WORD_BYTES_I32,
            ),
        };
        store_window_word(top, next, value);
        next += 1;
    }
    next
}

const _: fn(Access, Type) = |_, _| {};
