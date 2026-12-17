//! Register, slot and memory-view operations of a lane activation, and the carried view.

use super::*;

/// `this` trust (`Vm::this_trust`): trusted from the start, retired for good.
pub(super) const THIS_TRUSTED: u8 = 1;

pub(super) const THIS_RETIRED: u8 = 2;

/// The generated rows of the hot `this` sites (a `this` own read, a formed `this` store, a `this`
/// nested read's first hop) and their trusted forms (`lane_frame::trusted_this_rows`).
pub(super) const TRUSTED_THIS_ROWS: [(LaneRow, LaneRow); 4] = [
    (
        lane_row!(generated_row; 53, ACC_NONE, 14, false),
        lane_row!(
            lane_frame::trusted_this_rows::generated_row::<53, ACC_NONE, 14, false>;
            53,
            ACC_NONE,
            14, false
        ),
    ),
    (
        lane_row!(generated_row; 62, ACC_NONE, 42, false),
        lane_row!(
            lane_frame::trusted_this_rows::generated_row::<62, ACC_NONE, 42, false>;
            62,
            ACC_NONE,
            42, false
        ),
    ),
    // A store's instance under the typed key rule (`SetThisField`, `row_for_keys`).
    (
        lane_row!(generated_row; 62, ACC_NONE, 42, true),
        lane_row!(
            lane_frame::trusted_this_rows::generated_row::<62, ACC_NONE, 42, true>;
            62,
            ACC_NONE,
            42, true
        ),
    ),
    (
        lane_row!(generated_row; 53, ACC_NONE, 8, false),
        lane_row!(lane_frame::trusted_this_rows::generated_row::<53, ACC_NONE, 8, false>; 53, ACC_NONE, 8, false),
    ),
];

const _: () = assert!(CONTEXT_BODY == quench_runtime::vm::register_file::FRAME_CONTEXT);

const _: () = assert!(CAPTURE_STORES as u64 == quench_bjit::shared_words::CAPTURE_STORES_BIT);

#[quench_macros::ext(RegistersOps1)]
impl Registers {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn set_this(self, this: Value) {
        // SAFETY: as for `this`.
        unsafe { *self.0.sub(CONTEXT_THIS) = this }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn set_env(self, env: Value) {
        // SAFETY: as for `this`.
        unsafe { *self.0.sub(CONTEXT_ENV) = env }
    }

    /// The frame's captures (`ScriptCallTarget::capture`), the context word below its
    /// environment: null where none are read yet (a VM frame's, until first found).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn capture(self) -> *const usize {
        // SAFETY: as for `this`; the word holds a pointer's bits.
        unsafe { *self.0.sub(CONTEXT_CAPTURE).cast::<*const usize>() }
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn set_capture(self, capture: *const usize) {
        // SAFETY: as for `capture`.
        unsafe { *self.0.sub(CONTEXT_CAPTURE).cast::<*const usize>() = capture }
    }

    /// Write the plain header's call record, caller registers and caller records: a trampoline's
    /// header taking its trampoline's words as its own (`LaneStack::edit_top_side`), a moved
    /// caller window (`LaneStack::relocate_plain`).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn set_plain_caller(self, call: Ip, registers: Registers, base: Ip) {
        // SAFETY: as for `plain_caller`; the words are the header's own.
        unsafe {
            *self.0.sub(CONTEXT_CALL).cast::<Ip>() = call;
            *self.0.sub(CONTEXT_CALLER_REGISTERS).cast::<Registers>() = registers;
            *self.0.sub(CONTEXT_CALLER_BASE).cast::<Ip>() = base;
        }
    }

    /// The plain header's function, argc and callee.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn plain_callee(self) -> (u32, u16, Value) {
        // SAFETY: as for `plain_caller`.
        unsafe {
            let packed = *self.0.sub(CONTEXT_PACKED).cast::<u64>();
            // Emitted direct calls' plain frames (compiled bodies, native frames) are spilled
            // by their rows' own branch of `LaneStack::spill_plain` once those rows write them.
            // A native header (NATIVE_FLAG) is plain: it names its callee in the same word until linked.
            debug_assert!(packed & quench_runtime::staged::frame::BODY_FLAG == 0);
            (
                packed as u32,
                (packed >> quench_runtime::staged::frame::ARGC_SHIFT) as u16,
                *self.0.sub(CONTEXT_CALLEE),
            )
        }
    }

    /// The register's int32, read as two dwords: the tag half compared in memory
    /// (`cmp dword [..+4], imm; jne`) and the value half loaded as it is, where a whole-word
    /// read pays a copy, a shift and a compare for the tag (V8-v7 Crypto's integer records).
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn int(
        self,
        register: Register,
        edge: &quench_facts::fact_edge::FactEdge<'_>,
    ) -> Option<quench_runtime::staged::Int32<u64>> {
        // SAFETY: as for `get`; a Value is two dwords, the tag in the high one (little endian).
        let halves = unsafe { self.0.add(register.index()) }.cast::<u32>();
        quench_runtime::staged::Int32::guard_halves(
            unsafe { halves.add(1).read() },
            || unsafe { halves.read() },
            edge,
        )
    }

    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn i32(self, register: Register) -> i32 {
        self.get(register).wasm_bits32() as i32
    }
}

#[quench_macros::ext(SlotOps1)]
impl<T: Copy> Slot<T> {
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    const fn unset() -> Self {
        Self(std::mem::MaybeUninit::uninit())
    }

    /// SAFETY: the slot was set (`Slot::of`) on the way here.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    unsafe fn get(self) -> T {
        unsafe { self.0.assume_init() }
    }
}

#[quench_macros::ext(MemoryViewOps1)]
impl MemoryView {
    const NONE: Self = Self::new(std::ptr::null_mut(), 0);

    /// A JavaScript run's view. JavaScript binds no memory (`frame_memory_view`), so the
    /// register a Wasm view's bytes take carries the run's context instead, which
    /// `script_handler!` handlers read without the thread-local load. Its reach is unset: no
    /// JavaScript record accesses memory.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn script(cx: *mut LaneContext) -> Self {
        Self {
            bytes: cx.cast(),
            reach: Slot::unset(),
        }
    }

    /// The base and length of the memory the view addresses, for a row that reads its bytes itself
    /// (`Decoder::WasmMemory`). The reach is the length less the widest access, so the length is the
    /// reach plus that width. A null base has no binding, even for a zero-length view.
    ///
    /// SAFETY: the view must have been resolved during the current lane run.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    unsafe fn extent(self) -> Option<std::ptr::NonNull<[u8]>> {
        let base = std::ptr::NonNull::new(self.bytes)?;
        let length = unsafe { self.reach.get() } + WIDEST_DIRECT_ACCESS as isize;
        Some(std::ptr::NonNull::slice_from_raw_parts(base, length.max(0) as usize))
    }
}

/// Whether each opcode's field A is its result register (`FieldLayout::ResultRegister`), one bit per
/// opcode's catalog index. Built from the catalog once, so a general step reads one bit for it instead of
/// looking up the operand layout per step (`Carried::stepped`).
pub(super) const RESULT_A_OPS: [u64; quench_runtime::bytecode::Op::COUNT
    .div_ceil(u64::BITS as usize)] = {
    let mut words = [0; quench_runtime::bytecode::Op::COUNT.div_ceil(u64::BITS as usize)];
    let mut index = 0;
    while index < quench_runtime::bytecode::Op::COUNT {
        let result = match quench_runtime::bytecode::Op::from_index(index) {
            Some(op) => matches!(
                op.field_layout(InstructionField::A),
                FieldLayout::ResultRegister
            ),
            None => panic!("catalog index is below the opcode count"),
        };
        if result {
            words[index / u64::BITS as usize] |= 1 << (index % u64::BITS as usize);
        }
        index += 1;
    }
    words
};

/// Whether the opcode at catalog index `op` answers its result in field A.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(super) fn result_in_field_a(op: usize) -> bool {
    RESULT_A_OPS[op / u64::BITS as usize] >> (op % u64::BITS as usize) & 1 != 0
}

/// The state handlers carry from one to the next in machine registers.
#[derive(Clone, Copy)]
pub(super) struct Carried {
    pub(super) memory: MemoryView,
    pub(super) integers: quench_runtime::value::IntegerEncoding,
    /// The value an accumulator producer just wrote to its result register.
    /// A record reads it only where the view proved it equals that register; unset after
    /// any other record.
    pub(super) acc: Slot<Value>,
}

impl Carried {
    /// What a JavaScript record that produces no accumulator carries on: the run's view
    /// (`MemoryView::script`), tagged integers, and no accumulator, which only the record
    /// after a producer reads. Passing this instead of the incoming state frees the
    /// registers the rest of that state would occupy across the record.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn script(cx: *mut LaneContext) -> Self {
        Self {
            memory: MemoryView::script(cx),
            integers: quench_runtime::value::IntegerEncoding::TAG,
            acc: Slot::unset(),
        }
    }

    /// `script` with the integer encoding `incoming` carried in: the same constant
    /// (`IntegerEncoding::TAG`), passed on in the register it arrived in, so a record makes no
    /// copy of it for the next.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn script_in(cx: *mut LaneContext, incoming: Carried) -> Self {
        Self {
            integers: incoming.integers,
            ..Self::script(cx)
        }
    }

    /// What a record that writes its result register carries on: `incoming` with no accumulator, since
    /// no earlier producer's accumulator holds past the write. The memory view stays: a Wasm record
    /// (`WasmI32AddImmediateJumpNonZero`) runs where later records address linear memory through it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn past_result(incoming: Carried) -> Self {
        Self {
            acc: Slot::unset(),
            ..incoming
        }
    }

    /// What the general step of `instruction` carries on: `script_in`, with the accumulator its
    /// result register now holds, since the record was selected as an accumulator producer
    /// (`LaneHandler::produces`) and the next record may read the accumulator for it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(super) fn stepped(
        cx: *mut LaneContext,
        incoming: Carried,
        r: Registers,
        instruction: WideInstruction,
    ) -> Self {
        let produced = result_in_field_a(instruction.op() as usize);
        let acc = if produced {
            Slot::of(r.get(instruction.result_register()))
        } else {
            Slot::unset()
        };
        Self {
            acc,
            ..Self::script_in(cx, incoming)
        }
    }
}
