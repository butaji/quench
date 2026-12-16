//! Integration tests of the fold through the public API: lowering to memory and to an object.

use cranelift_module::default_libcall_names;
use cranelift_object::{ObjectBuilder, ObjectModule};
use quench_cranelift::sink::{MemorySink, ObjectSink, Target as RelocTarget, install};
use quench_cranelift::{Edges, host_isa, lower};
use quench_machine::{Binary, Callee, Compare, Machine, Signature, Slot, Target};

/// Name of the object file the AOT test writes.
const OBJECT_NAME: &str = "fold";
/// Function id of every test function.
const FN_ID: u32 = 1;
/// Id of the runtime edge the call test invokes.
const CALLED_EDGE: u32 = 7;
/// Id of the block the call test calls directly.
const CALLED_BLOCK: u32 = 1;

/// Runtime edge table of the tests.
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

/// Sum of `0..n` as a loop: the head takes `(i, acc)`, the body adds `i` and steps `i`.
fn sum_body<M: Machine>(m: &mut M, params: &[M::Value]) {
    let n = params[0];
    let zero = m.constant(Slot::I64, 0);
    let head = m.label(&[Slot::I64, Slot::I64]);
    let body = m.label(&[]);
    let exit = m.label(&[Slot::I64]);
    m.jump(Target {
        label: head,
        args: &[zero, zero],
    });
    let head_params = m.enter(head);
    let (i, acc) = (head_params[0], head_params[1]);
    let below = m.compare(Compare::Less, Slot::I64, i, n);
    m.branch(
        below,
        Target {
            label: body,
            args: &[],
        },
        Target {
            label: exit,
            args: &[acc],
        },
    );
    m.enter(body);
    let one = m.constant(Slot::I64, 1);
    let next_acc = m.binary(Binary::Add, Slot::I64, acc, i);
    let next_i = m.binary(Binary::Add, Slot::I64, i, one);
    m.jump(Target {
        label: head,
        args: &[next_i, next_acc],
    });
    let result = m.enter(exit);
    m.ret(&result);
}

/// Calls the runtime edge, then calls the block directly with its result.
fn calls_body<M: Machine>(m: &mut M, params: &[M::Value]) {
    let sig = i64_to_i64();
    let once = m.call(Callee::Edge(CALLED_EDGE), &sig, &params[..1]);
    let twice = m.call(Callee::Direct(CALLED_BLOCK), &sig, &once);
    m.ret(&twice);
}

#[test]
fn sum_lowers_to_memory() {
    let isa = host_isa().expect("host ISA");
    let mut sink = MemorySink::new();
    lower(
        &mut sink,
        &*isa,
        FN_ID,
        &i64_to_i64(),
        test_edges(),
        |m, p| {
            sum_body(m, p);
            Ok::<(), ()>(())
        },
    )
    .expect("lowered");
    let items = sink.compiled();
    assert_eq!(items.len(), 1);
    assert!(!items[0].bytes.is_empty());
}

#[test]
fn sum_lowers_to_object() {
    let isa = host_isa().expect("host ISA");
    let builder = ObjectBuilder::new(isa.clone(), OBJECT_NAME, default_libcall_names())
        .expect("object builder");
    let mut sink = ObjectSink::new(ObjectModule::new(builder));
    lower(
        &mut sink,
        &*isa,
        FN_ID,
        &i64_to_i64(),
        test_edges(),
        |m, p| {
            sum_body(m, p);
            Ok::<(), ()>(())
        },
    )
    .expect("lowered");
    let bytes = sink.finish().expect("object emitted");
    assert!(!bytes.is_empty());
}

#[test]
fn calls_record_edge_and_direct_relocations() {
    let isa = host_isa().expect("host ISA");
    let mut sink = MemorySink::new();
    let callees = lower(
        &mut sink,
        &*isa,
        FN_ID,
        &i64_to_i64(),
        test_edges(),
        |m, p| {
            calls_body(m, p);
            Ok::<(), ()>(())
        },
    )
    .expect("lowered");
    assert_eq!(callees, [CALLED_BLOCK]);
    let items = sink.compiled();
    let relocs = &items[0].relocs;
    assert!(
        relocs
            .iter()
            .any(|r| matches!(r.target, RelocTarget::Edge(CALLED_EDGE)))
    );
    assert!(
        relocs
            .iter()
            .any(|r| matches!(r.target, RelocTarget::Block(CALLED_BLOCK)))
    );
}

#[test]
fn sum_runs_installed() {
    let isa = host_isa().expect("host ISA");
    let mut sink = MemorySink::new();
    lower(
        &mut sink,
        &*isa,
        FN_ID,
        &i64_to_i64(),
        test_edges(),
        |m, p| {
            sum_body(m, p);
            Ok::<(), ()>(())
        },
    )
    .expect("lowered");
    let installed = install(&sink, &[], &[]).expect("installed");
    let entry = installed.entry(FN_ID).expect("entry of the sum");
    // SAFETY: `entry` starts the sum function, lowered for `(I64) -> I64` under the host's default
    // call convention, which is the C ABI on SystemV and AAPCS64 hosts. `installed` keeps the
    // code mapped and executable for as long as the call below can run.
    let sum: extern "C" fn(i64) -> i64 = unsafe { std::mem::transmute(entry) };
    assert_eq!(sum(10), 45);
    assert_eq!(sum(0), 0);
}
