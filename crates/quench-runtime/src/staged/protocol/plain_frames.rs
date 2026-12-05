//! The plain activations' frame records: the header a plain call writes below its window, and the
//! push and pop of the plain frames' words (`frame::PLAIN_*`) that count and name them.

use super::*;

/// A plain activation's frame header (call protocol v2 stage C), the context words below its
/// window at `frame::CONTEXT_CALL`..`CONTEXT_CALLEE`, written in place of an activation record.
#[derive(Clone, Copy)]
pub struct PlainHeader<W> {
    /// The caller's call record.
    pub call: W,
    pub(crate) caller_registers: W,
    /// The caller's records (the lane context's `base`).
    pub caller_base: W,
    /// `plain_packed`'s word.
    pub(crate) packed: W,
    pub(crate) callee: W,
}

impl PlainHeader<u64> {
    /// The header of a plain activation of `function` with `argc` values and side-record `flags`,
    /// called from `call` with its caller's `caller_registers` and `caller_base`, running
    /// `callee`. The one constructor of the words every plain push writes: the interpreter's
    /// record-shaped push (`LaneStack::push_activation`), a proved call (`enter_plain_window`)
    /// and a native callback's trampoline header.
    #[inline(always)]
    pub const fn new(
        call: u64,
        caller_registers: u64,
        caller_base: u64,
        function: u32,
        argc: u16,
        flags: u64,
        callee: u64,
    ) -> Self {
        Self {
            call,
            caller_registers,
            caller_base,
            packed: plain_packed(function, argc, flags),
            callee,
        }
    }
}

/// What a plain activation's return reads of its header: the caller's call record, registers
/// and records.
#[derive(Clone, Copy)]
pub struct PlainCaller<W> {
    pub call: W,
    pub registers: W,
    pub base: W,
}

/// The header's packed word: `function`, the plain flag and `flags` (`frame::BODY_FLAG`,
/// `frame::NATIVE_FLAG`), and `argc`.
#[inline(always)]
pub(crate) const fn plain_packed(function: u32, argc: u16, flags: u64) -> u64 {
    function as u64 | frame::PLAIN_FLAG | flags | ((argc as u64) << frame::ARGC_SHIFT)
}

/// The byte offset of context word `word` below a window's register 0.
#[inline(always)]
const fn context_at(word: usize) -> i32 {
    -((word * frame::VALUE_WORD_BYTES) as i32)
}

/// Push a plain activation whose window starts at `window`: its header below the window, then
/// the plain activations' words at `plain` (`frame::PLAIN_*_AT`) count it and name its window
/// and program. One row for the interpreter, the b-jit's direct calls and the u-jit's. The
/// tier moves the values' top past the window itself.
#[inline(always)]
pub fn push_plain<S: Stage>(
    stage: &mut S,
    plain: S::Word,
    window: S::Word,
    header: PlainHeader<S::Word>,
    program: S::Word,
) {
    let depth = stage.load_u64(
        Region::Payload.mutable(),
        plain,
        frame::PLAIN_DEPTH_AT as i32,
    );
    push_plain_at(stage, plain, window, header, program, depth);
}

/// `push_plain` where the tier already holds the plain depth word `depth` (it loaded it for its
/// admission, `LaneStack::plain_room`): the same stores, without reloading it.
#[inline(always)]
pub fn push_plain_at<S: Stage>(
    stage: &mut S,
    plain: S::Word,
    window: S::Word,
    header: PlainHeader<S::Word>,
    program: S::Word,
    depth: S::Word,
) {
    let at = Region::Frame.mutable();
    stage.store_u64(at, window, context_at(frame::CONTEXT_CALL), header.call);
    stage.store_u64(
        at,
        window,
        context_at(frame::CONTEXT_CALLER_REGISTERS),
        header.caller_registers,
    );
    stage.store_u64(
        at,
        window,
        context_at(frame::CONTEXT_CALLER_BASE),
        header.caller_base,
    );
    stage.store_u64(at, window, context_at(frame::CONTEXT_PACKED), header.packed);
    stage.store_u64(at, window, context_at(frame::CONTEXT_CALLEE), header.callee);
    let words = Region::Payload.mutable();
    let depth = stage.add_imm(depth, 1u64);
    stage.store_u64(words, plain, frame::PLAIN_DEPTH_AT as i32, depth);
    stage.store_u64(words, plain, frame::PLAIN_REGISTERS_AT as i32, window);
    stage.store_u32(words, plain, frame::PLAIN_PROGRAM_AT as i32, program);
}

/// Pop the innermost plain activation, whose window is `window`: the plain activations' words
/// at `plain` drop it and name its caller's window, which is the next plain activation's where
/// one remains. Its caller, which the return resumes. The tier releases the window itself.
#[inline(always)]
pub fn pop_plain<S: Stage>(stage: &mut S, plain: S::Word, window: S::Word) -> PlainCaller<S::Word> {
    let at = Region::Frame.mutable();
    let call = stage.load_u64(at, window, context_at(frame::CONTEXT_CALL));
    let registers = stage.load_u64(at, window, context_at(frame::CONTEXT_CALLER_REGISTERS));
    let base = stage.load_u64(at, window, context_at(frame::CONTEXT_CALLER_BASE));
    let words = Region::Payload.mutable();
    let depth = stage.load_u64(words, plain, frame::PLAIN_DEPTH_AT as i32);
    let depth = stage.add_imm(depth, u64::MAX);
    stage.store_u64(words, plain, frame::PLAIN_DEPTH_AT as i32, depth);
    stage.store_u64(words, plain, frame::PLAIN_REGISTERS_AT as i32, registers);
    PlainCaller {
        call,
        registers,
        base,
    }
}
