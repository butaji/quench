//! Driver tests: projection into a JIT module and the AOT entry into an object, over a tiny language.

use cranelift_jit::{JITBuilder, JITModule};
use cranelift_module::default_libcall_names;
use cranelift_object::{ObjectBuilder, ObjectModule};
use quench_block::{Arena, BlockId, Language, Session};
use quench_cranelift::sink::ModuleSink;
use quench_cranelift::{Edges, host_isa};
use quench_lattice::{Deps, Facts};
use quench_machine::{Binary, Compare, Machine, Signature, Slot};
use quench_project::{ENTRY_SYMBOL, aot, project};

/// Name of the object file the AOT test writes.
const OBJECT_NAME: &str = "project";
/// Runtime edge table of the tests; the lowering here calls no edge.
const EDGES: Edges = Edges {
    heap_allocate: 0,
    region_allocate: 1,
    barrier: 2,
    unwind: 3,
};

/// Rows of the test language.
#[derive(Clone, Debug)]
enum Row {
    /// Produces the constant as an I64.
    Const(i64),
    /// Adds two I64 arguments.
    Add,
    /// Compares two I64 arguments, producing a Bit.
    LessThan,
}

/// The test language: no deferred code and no specialization.
struct Arith;

/// The error of loads and specializations, which the tests never demand.
#[derive(Debug)]
struct Unsupported;

impl Language for Arith {
    type Row = Row;
    type Source = ();
    type Error = Unsupported;

    fn lower<M: Machine>(
        &self,
        row: &Row,
        _signature: &Signature,
        args: &[M::Value],
        m: &mut M,
    ) -> Vec<M::Value> {
        match row {
            Row::Const(value) => vec![m.constant(Slot::I64, *value as u64)],
            Row::Add => vec![m.binary(Binary::Add, Slot::I64, args[0], args[1])],
            Row::LessThan => vec![m.compare(Compare::Less, Slot::I64, args[0], args[1])],
        }
    }

    fn load(&self, _source: &(), _arena: &mut Arena<Self>) -> Result<BlockId, Unsupported> {
        Err(Unsupported)
    }

    fn specialize(
        &self,
        _arena: &mut Arena<Self>,
        _block: BlockId,
        _facts: &[Facts],
    ) -> Result<(BlockId, Deps), Unsupported> {
        Err(Unsupported)
    }
}

/// A signature from parameter and result slots.
fn sig(params: &[Slot], results: &[Slot]) -> Signature {
    Signature {
        params: params.to_vec(),
        results: results.to_vec(),
    }
}

/// Block `add`: `(I64, I64) -> I64`, the callee every test root calls.
fn add_block(arena: &mut Arena<Arith>) -> BlockId {
    arena.row(Row::Add, sig(&[Slot::I64, Slot::I64], &[Slot::I64]))
}

/// Calls `add` three times over four inputs: two calls side by side, then one on their results.
fn dedupe_root(arena: &mut Arena<Arith>, add: BlockId) -> BlockId {
    let first = arena.call(add);
    let second = arena.call(add);
    let pair = arena.par(&[first, second]);
    let third = arena.call(add);
    arena.seq(&[pair, third])
}

/// Adds a constant to `add`'s result and compares it with the second input, so `Const`,
/// `Call` and `LessThan` all lower: `(I64, I64) -> Bit`.
fn mixed_root(arena: &mut Arena<Arith>, add: BlockId) -> BlockId {
    let constant = arena.row(Row::Const(1), sig(&[], &[Slot::I64]));
    let sum = arena.call(add);
    let pair = arena.par(&[constant, sum]);
    let less = arena.row(Row::LessThan, sig(&[Slot::I64, Slot::I64], &[Slot::Bit]));
    arena.seq(&[pair, less])
}

/// A sink over a fresh JIT module for the host.
fn jit_sink() -> ModuleSink<JITModule> {
    let builder = JITBuilder::new(default_libcall_names()).expect("host JIT");
    ModuleSink::new(JITModule::new(builder))
}

/// Whether `needle` occurs in `haystack`.
fn contains(haystack: &[u8], needle: &[u8]) -> bool {
    haystack
        .windows(needle.len())
        .any(|window| window == needle)
}

#[test]
fn project_lowers_root_and_callee_once() {
    let isa = host_isa().expect("host ISA");
    let mut arena = Arena::<Arith>::default();
    let add = add_block(&mut arena);
    let root = dedupe_root(&mut arena, add);
    let mut session = Session {
        arena: &mut arena,
        language: &Arith,
    };
    let mut sink = jit_sink();
    project(&mut session, &*isa, EDGES, &[root], &mut sink).expect("projected");
    assert_eq!(sink.defined(), 2);
}

#[test]
fn project_lowers_constants_and_compares() {
    let isa = host_isa().expect("host ISA");
    let mut arena = Arena::<Arith>::default();
    let add = add_block(&mut arena);
    let root = mixed_root(&mut arena, add);
    let mut session = Session {
        arena: &mut arena,
        language: &Arith,
    };
    let mut sink = jit_sink();
    project(&mut session, &*isa, EDGES, &[root], &mut sink).expect("projected");
    assert_eq!(sink.defined(), 2);
}

#[test]
fn aot_exports_entry_symbol() {
    let isa = host_isa().expect("host ISA");
    let mut arena = Arena::<Arith>::default();
    let add = add_block(&mut arena);
    let root = dedupe_root(&mut arena, add);
    let builder = ObjectBuilder::new(isa.clone(), OBJECT_NAME, default_libcall_names())
        .expect("object builder");
    let mut sink = ModuleSink::new(ObjectModule::new(builder));
    let mut session = Session {
        arena: &mut arena,
        language: &Arith,
    };
    aot(&mut session, &*isa, EDGES, root, &mut sink).expect("aot lowered");
    let bytes = sink.finish().expect("object emitted");
    assert!(!bytes.is_empty());
    assert!(contains(&bytes, ENTRY_SYMBOL.as_bytes()));
}
