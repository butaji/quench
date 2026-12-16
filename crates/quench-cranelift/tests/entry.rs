//! The entry of a block on the shared frame, run through the public API on a JIT module.

use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::default_libcall_names;
use quench_cranelift::sink::ModuleSink;
use quench_cranelift::{Edges, EntryIds, Successor, entry, host_isa, lower};
use quench_exec::frame::HEADER_WORDS;
use quench_exec::{BlockId, Code, Frame, Next};
use quench_machine::{Binary, Machine, Signature, Slot};

/// Function id of the block.
const BLOCK_ID: u32 = 1;
/// Function ids of the entry's wrapper and tail body.
const ENTRY_IDS: EntryIds = EntryIds { code: 2, tail: 3 };
/// Register the block reads and writes.
const REGISTER: usize = 0;
/// Value the frame holds before the block runs.
const INPUT: u64 = 41;
/// Value the block leaves in the register.
const OUTPUT: u64 = 42;

/// Runtime edge table of the test. The block makes no runtime calls.
const fn test_edges() -> Edges {
    Edges {
        heap_allocate: 0,
        region_allocate: 1,
        barrier: 2,
        unwind: 3,
    }
}

/// Signature `(I64) -> I64`.
fn i64_to_i64() -> Signature {
    Signature {
        params: vec![Slot::I64],
        results: vec![Slot::I64],
    }
}

/// The block: adds one to its parameter.
fn add_one<M: Machine>(m: &mut M, params: &[M::Value]) {
    let one = m.constant(Slot::I64, 1);
    let sum = m.binary(Binary::Add, Slot::I64, params[0], one);
    m.ret(&[sum]);
}

#[test]
fn entry_runs_block_on_frame_and_exits_to_host() {
    let isa = host_isa().expect("host ISA");
    let builder = JITBuilder::new(default_libcall_names()).expect("host JIT");
    let mut sink = ModuleSink::new(JITModule::new(builder));
    let signature = i64_to_i64();
    lower(
        &mut sink,
        &*isa,
        BLOCK_ID,
        &signature,
        test_edges(),
        |m, p| {
            add_one(m, p);
            Ok::<(), ()>(())
        },
    )
    .expect("block lowered");
    let callees = entry(
        &mut sink,
        &*isa,
        ENTRY_IDS,
        BLOCK_ID,
        &signature,
        test_edges(),
        Successor::Host,
    );
    assert_eq!(callees, [BLOCK_ID]);
    sink.finalize().expect("finalized");

    let code = sink.entry(ENTRY_IDS.code).expect("entry code");
    // SAFETY: `code` is the finalized wrapper with the `Code` signature; `sink` owns the module
    // that keeps it mapped for the calls below.
    let code: Code = unsafe { std::mem::transmute::<*const u8, Code>(code) };
    let mut words = vec![0u64; HEADER_WORDS + 1];
    // SAFETY: `words` holds the header and one register.
    let frame = unsafe { Frame::outermost(words.as_mut_ptr()) };
    // SAFETY: register 0 exists in the frame.
    unsafe { frame.set(REGISTER, INPUT) };
    // SAFETY: a Host successor never reads the run context, so a null one is valid; the frame
    // and entry point are the executor's contract.
    let exit = unsafe { code(frame.raw(), std::ptr::null(), Next::enter(BlockId(0))) };
    // SAFETY: register 0 exists in the frame.
    assert_eq!(unsafe { frame.get(REGISTER) }, OUTPUT);
    assert!(exit.next.is_host());
}
