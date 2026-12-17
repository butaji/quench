//! The backward solver's entry masks are the roots a frame must keep
//! before an instruction, including values a handler observes on a throw.
use quench_runtime::bytecode::ControlEdge::{Handler, Normal};
use quench_runtime::bytecode::{Analysis, Cfg, ControlEdge, Forward, fold_cfg};
use quench_runtime::compile::liveness::{RegisterSet, analyze_graph};

#[test]
fn reads_are_live_before_their_instruction_and_writes_kill_only_on_success() {
    let empty = RegisterSet::default();
    let input = RegisterSet::bit(0);
    let output = RegisterSet::bit(1);
    let tail = RegisterSet::bit(2);
    let code = [(input, output), (output, empty)];
    for (edge, expected) in [(Normal, input | tail), (Handler, input | output | tail)] {
        let roots = analyze_graph(&code, &[0usize, 1, 2], &[1, 2], &[edge, Normal], |pc| {
            if pc == code.len() { tail } else { empty }
        });
        assert_eq!(roots, [expected, output | tail, tail]);
    }
}

/// Two instructions, each with a normal and handler edge independently
/// present or absent to each of the two instructions and the implicit exit.
#[test]
fn backward_masks_match_repeated_substitution_on_all_two_instruction_graphs() {
    let a = RegisterSet::bit(0);
    let b = RegisterSet::bit(1);
    let exit = RegisterSet::bit(2);
    let transfers = [(a, b), (b, a)];
    for graph in 0..1 << 12 {
        let mut starts = vec![0usize];
        let mut targets = Vec::new();
        let mut kinds = Vec::new();
        for pc in 0..2 {
            for bit in 0..6 {
                if graph & (1 << (6 * pc + bit)) != 0 {
                    targets.push(bit / 2);
                    kinds.push([Normal, Handler][bit % 2]);
                }
            }
            starts.push(targets.len());
        }
        let expected = substitute(&starts, &targets, &kinds, [a, b, exit], [b, a]);
        let end = kinds.iter().rposition(|&kind| kind == Handler).map_or(0, |i| i + 1);
        for labels in [&kinds[..], &kinds[..end]] {
            let live = analyze_graph(&transfers, &starts, &targets, labels, |pc| {
                if pc == 2 { exit } else { RegisterSet::default() }
            });
            assert_eq!(live, expected, "graph {graph:#x}, labels {labels:?}");
        }
    }
}

fn substitute(
    starts: &[usize],
    targets: &[usize],
    kinds: &[ControlEdge],
    mut expected: [RegisterSet; 3],
    writes: [RegisterSet; 2],
) -> [RegisterSet; 3] {
    loop {
        let previous = expected;
        for pc in 0..2 {
            for edge in starts[pc]..starts[pc + 1] {
                let value = previous[targets[edge]];
                expected[pc] |= match kinds[edge] {
                    Handler => value,
                    Normal => value & !writes[pc],
                };
            }
        }
        if expected == previous {
            return expected;
        }
    }
}

struct Fork;

impl Cfg for Fork {
    fn count(&self) -> usize {
        3
    }

    fn successors(&self, pc: usize, visit: &mut dyn FnMut(usize, ControlEdge)) {
        if pc == 0 {
            visit(1, Handler);
            visit(1, Normal);
            visit(3, Normal);
        }
    }
}

#[derive(Default)]
struct Trace(Vec<usize>, std::cell::RefCell<Vec<ControlEdge>>);

impl Analysis<RegisterSet> for Trace {
    fn seed(&self, pc: usize) -> RegisterSet {
        RegisterSet::bit(pc)
    }

    fn transfer(&mut self, pc: usize, state: &RegisterSet) -> RegisterSet {
        self.0.push(pc);
        *state
    }

    fn join_edge(&self, edge: ControlEdge, out: &RegisterSet) -> RegisterSet {
        self.1.borrow_mut().push(edge);
        *out
    }
}

#[test]
fn forward_fold_preserves_parallel_edge_order_and_seeds_disconnected_nodes() {
    let mut trace = Trace::default();
    let states = fold_cfg::<_, Forward, _, _>(&Fork, &mut trace);
    assert_eq!(trace.0, [0, 1, 2, 3]);
    assert_eq!(trace.1.into_inner(), [Handler, Normal, Normal]);
    assert_eq!(states, [1u64, 3, 4, 9].map(RegisterSet::from));
}

#[test]
fn transpose_preserves_parallel_edges_and_the_implicit_exit() {
    use quench_runtime::bytecode::Backward;
    let mut trace = Trace::default();
    let states = fold_cfg::<_, Backward, _, _>(&Fork, &mut trace);
    assert_eq!(trace.0, [3, 2, 1, 0]);
    assert_eq!(trace.1.into_inner(), [Normal, Handler, Normal]);
    assert_eq!(states, [11u64, 2, 4, 8].map(RegisterSet::from));
}

#[test]
fn transpose_ignores_outside_targets_and_keeps_empty_rows() {
    let empty = RegisterSet::default();
    let bit = RegisterSet::bit(0);
    let live = analyze_graph(
        &[(empty, empty); 3],
        &[0usize, 2, 2, 3],
        &[2, usize::MAX, 3],
        &[],
        |pc| if pc == 3 { bit } else { empty },
    );
    assert_eq!(live, [bit, empty, bit, bit]);
}

#[test]
fn a_backedge_reactivates_earlier_words_without_recomputing_recovery() {
    use std::cell::Cell;

    const COUNT: usize = 1025;
    let zero = RegisterSet::default();
    let saved = RegisterSet::bit(1);
    let read = RegisterSet::bit(2);
    let mut code = vec![(zero, zero); COUNT];
    code[0] = (read, zero);
    code[COUNT - 1] = (zero, read);
    let starts: Vec<_> = (0..=COUNT).collect();
    let targets: Vec<_> = (1..COUNT).chain([0]).collect();
    let calls = vec![Cell::new(0); COUNT + 1];
    let live = analyze_graph(&code, &starts, &targets, &[], |pc| {
        calls[pc].set(calls[pc].get() + 1);
        if pc == 0 { saved } else { zero }
    });
    assert_eq!(live[0], saved | read);
    assert!(live[1..COUNT].iter().all(|&mask| mask == saved));
    assert_eq!(live[COUNT], zero);
    assert!(calls.iter().all(|count| count.get() == 1));
}
