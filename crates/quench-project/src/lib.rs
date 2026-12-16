//! The projection driver: u-jit and AOT are one function.
//!
//! `project` lowers the roots and every block they call directly, each as one machine function,
//! by folding it into the Cranelift instance of the execution algebra. The only differences
//! between depths are inputs, never branches here: AOT passes the program's entry as root, an
//! object sink, and blocks specialized to closed-world facts (their calls are `Direct`, their
//! constants `Static`); u-jit passes a hot block as root and a memory sink.

use std::collections::HashSet;

use cranelift_codegen::isa::TargetIsa;
use quench_block::{BlockId, Language, Session};
use quench_cranelift::{Edges, Sink, lower};
use quench_machine::Machine;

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
