//! The projection driver: u-jit and AOT are one function.
//!
//! `project` lowers the roots and every block they call directly, each as one machine function,
//! by folding it into the Cranelift instance of the execution algebra. The only differences
//! between depths are inputs, never branches here: AOT passes the program's entry as root, an
//! object module sink, and blocks specialized to closed-world facts (their calls are `Direct`,
//! their constants `Static`); u-jit passes a hot block as root and a JIT module sink.

use std::collections::HashSet;

use cranelift_codegen::isa::TargetIsa;
use cranelift_object::ObjectModule;
use quench_block::{BlockId, Language, Session};
use quench_cranelift::sink::ModuleSink;
use quench_cranelift::{Edges, Sink, lower};
use quench_machine::{Callee, Machine};

/// Block id of the AOT entry trampoline. Real block ids are dense from zero, so this is free.
pub const ENTRY_ID: u32 = u32::MAX;
/// Symbol the AOT object exports the program's entry under, for the C runtime stub to call.
pub const ENTRY_SYMBOL: &str = "quench_main";

/// Lower `roots` and the closed world of direct calls they span into `sink`, each block once.
pub fn project<L: Language, S: Sink>(
    session: &mut Session<'_, L>,
    isa: &dyn TargetIsa,
    edges: Edges,
    roots: &[BlockId],
    sink: &mut S,
) -> Result<(), L::Error> {
    let mut lowered: HashSet<u32> = HashSet::new();
    let mut pending: Vec<u32> = roots.iter().map(|root| root.0).collect();
    while let Some(id) = pending.pop() {
        if !lowered.insert(id) {
            continue;
        }
        let block = BlockId(id);
        let signature = session.arena.signature(block).clone();
        let callees = lower(sink, isa, id, &signature, edges, |clif, params| {
            let results = session.fold(block, params, clif)?;
            clif.ret(&results);
            Ok(())
        })?;
        pending.extend(callees);
    }
    Ok(())
}

/// AOT: project the closed world of `root` into `sink`, then export `root` as [`ENTRY_SYMBOL`].
/// The entry is one trampoline with `root`'s signature that calls `root` directly and returns its
/// results. It is lowered after the projection, so its own callee list is not projected again.
pub fn aot<L: Language>(
    session: &mut Session<'_, L>,
    isa: &dyn TargetIsa,
    edges: Edges,
    root: BlockId,
    sink: &mut ModuleSink<ObjectModule>,
) -> Result<(), L::Error> {
    project(session, isa, edges, &[root], sink)?;
    let signature = session.arena.signature(root).clone();
    sink.name_block(ENTRY_ID, ENTRY_SYMBOL);
    lower(
        sink,
        isa,
        ENTRY_ID,
        &signature,
        edges,
        |clif, params| -> Result<(), L::Error> {
            let results = clif.call(Callee::Direct(root.0), &signature, params);
            clif.ret(&results);
            Ok(())
        },
    )?;
    Ok(())
}
