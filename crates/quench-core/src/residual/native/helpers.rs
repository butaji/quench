//! The runtime calls native code makes. A native body runs without the closure world: its values
//! are words in registers, and a row (a kernel word body over the heap) is called through
//! `row_call`. A fault sets `Ctx::fault`; every body then returns at once, and the entry reports
//! the failure, so the printed closure body reruns the call and raises the same fault.

use cranelift_codegen::ir::{AbiParam, Signature, types};
use cranelift_codegen::isa::CallConv;

use crate::heap::Heap;
use crate::kernel::WordFn;
use crate::repr::word::Boxed;

/// The state one native call shares: the heap the rows work on, and whether a row faulted.
#[repr(C)]
pub struct Ctx {
    pub heap: *mut Heap,
    pub fault: u64,
}

/// Bytes per word, and the byte offset of the fault flag in `Ctx`: the native code's layout facts.
pub const WORD_BYTES: usize = std::mem::size_of::<u64>();
pub const FAULT_OFFSET: i32 = std::mem::offset_of!(Ctx, fault) as i32;

/// The fault flag's values: a row faulted, or a shift deoptimized (`FAULT`); a call of a body that
/// is not compiled yet (`COLD_FAULT`, which the entry reports as a deopt that is not a miss).
pub const FAULT: u64 = 1;
pub const COLD_FAULT: u64 = 2;

/// The symbol the row call is registered under in the JIT.
pub const ROW_CALL: &str = "quench_row_call";
/// The row call's arguments: the context, the row's address, the argument frame and its length.
const ROW_CALL_ARGS: usize = 4;

/// Runs the row `word` on the `n` words at `args`. Returns the result's word, or sets the fault.
extern "C" fn row_call(ctx: *mut Ctx, word: usize, args: *const u64, n: usize) -> u64 {
    // SAFETY: `ctx` is the entry's live `Ctx`, `args` the frame of `n` words the body stored, and
    // `word` the address of a `WordFn` taken when the body was emitted.
    unsafe {
        let ctx = &mut *ctx;
        let f: WordFn = std::mem::transmute::<usize, WordFn>(word);
        let words = std::slice::from_raw_parts(args.cast::<Boxed>(), n);
        match f(&mut *ctx.heap, words) {
            Ok(v) => v.to_bits(),
            Err(_) => {
                ctx.fault = FAULT;
                0
            }
        }
    }
}

/// The address of the row-call helper, for the JIT's symbol table.
pub fn row_call_address() -> *const u8 {
    row_call as *const u8
}

/// The helper's signature: `(ctx, word, args, n) -> result`, all words.
pub fn row_call_signature() -> Signature {
    let mut sig = Signature::new(CallConv::SystemV);
    sig.params.extend((0..ROW_CALL_ARGS).map(|_| AbiParam::new(types::I64)));
    sig.returns.push(AbiParam::new(types::I64));
    sig
}
