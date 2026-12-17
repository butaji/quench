//! The proofs' fixpoint over the rows, from the entry seed, and the entry of a region's proof.

use super::*;
use quench_runtime::dataflow::{self, Dataflow};

/// Marks each reached row whose receiver every path proves a direct object (`Decoded::proven`), and
/// each row a proof the body established reaches (`Decoded::relies`), which the code must not be resumed at.
/// `entry` holds the registers the entry proves plain direct objects and the function never writes
/// (`declared::exact_objects`): they are proved at every row, from the entry on, and a resume stub
/// re-establishes them with the declared entry rows. `shaped` holds the class-typed receivers the entry checked for
/// exact shape and prototype link (`declared::class_prototypes`): a held read of one becomes a constant load on every
/// path where no row since may change the shape (`may_reshape`). `layouts` holds the layout of each receiver whose entry
/// proved one, the class-typed (`ClassProto::layout`) and the loop-invariant (`ShapeProto::layout`), which a call key carries
/// to the callee (`keys::exact_shape`). A proven access whose site expects that layout is `Decoded::flat`, with no compare
/// beyond the entry's. Each proven store the run-level stores test admits, with no
/// call since the entry, is marked `Decoded::admitted`; a store a call cleared the test for re-reads the word (`Decoded::recheck`)
/// where a proven store follows it before the next such clear.
#[allow(clippy::too_many_arguments)]
pub fn prove(
    span: &Span,
    origins: &[Origin],
    rows: &mut [Decoded],
    reached: &BitSet,
    entry: &[Register],
    shaped: &[Register],
    loops: &[Register],
    layouts: &[(Register, quench_edge::LayoutId)],
    exact: &[(Register, ExactShape)],
) -> ReturnFact {
    if rows.is_empty() {
        return ReturnFact::forget(Forget::Unreached);
    }
    let seed = entry_seed(entry, shaped, loops, layouts);
    let mut before = dataflow::solve(&mut Proofs::new(rows, origins, span, seed));
    let returns = returns::fact(rows, reached, &before, exact);
    settle(rows, span, reached, &mut before, exact);
    returns
}

/// The proofs the entry holds before its first row: the objects, shapes, loop receivers and layouts it proves.
fn entry_seed(
    entry: &[Register],
    shaped: &[Register],
    loops: &[Register],
    layouts: &[(Register, quench_edge::LayoutId)],
) -> Proved {
    // The entry tests the run's stores (`Heap::Stores`) wherever a row is admitted, so the seed holds it.
    Proved {
        objects: entry.to_vec(),
        shapes: shaped.to_vec(),
        loop_held: loops.to_vec(),
        layouts: layouts
            .iter()
            .map(|&(register, layout)| (register, LayoutSet::one(layout)))
            .collect(),
        stores: true,
        ..Proved::default()
    }
}

/// The proofs of the rows as a dataflow problem: a row's input is the meet of its predecessors' outputs, and the
/// entry row starts from `seed`. Each row's successors are fixed by its decoding, so they are tabled once.
struct Proofs<'a> {
    rows: &'a [Decoded],
    origins: &'a [Origin],
    seed: Proved,
    edges: Vec<Vec<usize>>,
}

impl<'a> Proofs<'a> {
    fn new(rows: &'a [Decoded], origins: &'a [Origin], span: &Span, seed: Proved) -> Self {
        Self { rows, origins, seed, edges: region_edges(span, rows) }
    }
}

impl Dataflow for Proofs<'_> {
    type State = Proved;

    fn blocks(&self) -> usize {
        self.rows.len()
    }

    fn edges(&self, row: usize) -> &[usize] {
        &self.edges[row]
    }

    fn entry_state(&self, row: usize) -> Option<Proved> {
        (row == 0).then(|| self.seed.clone())
    }

    // The first row is the region's entry, where the entry seed holds. A back edge into it joins like any
    // other edge: a row since may have reshaped a class-typed receiver the seed proved (`may_reshape`), and
    // the seed's shape is then no longer held on the next iteration.
    fn join(&self, into: &mut Proved, incoming: &Proved) -> bool {
        let joined = meet(into, incoming);
        let changed = joined != *into;
        *into = joined;
        changed
    }

    fn transfer(&mut self, row: usize, before: &Proved) -> Proved {
        let decoded = &self.rows[row];
        let mut out = after(decoded, before);
        // Only carry these facts through the composition. The first caller
        // row may consume them, but a later resume can bypass the return.
        match self.origins[row] {
            Origin::Inlined { .. } => out.record_boolean(decoded, before),
            Origin::Caller(_) => out.booleans.clear(),
        }
        out
    }
}
