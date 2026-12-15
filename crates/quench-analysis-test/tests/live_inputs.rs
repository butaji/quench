//! The backward solver's entry masks are the roots a frame must keep
//! before an instruction, including values a handler observes on a throw.
use quench_runtime::bytecode::ControlEdge::{Handler, Normal};
use quench_runtime::compile::liveness::{RegisterSet, analyze_graph};

#[test]
fn reads_are_live_before_their_instruction_and_writes_kill_only_on_success() {
    let empty = RegisterSet::default();
    let input = RegisterSet::bit(0);
    let output = RegisterSet::bit(1);
    let tail = RegisterSet::bit(2);
    let code = [(input, output), (output, empty)];
    for (edge, expected) in [(Normal, input | tail), (Handler, input | output | tail)] {
        let roots = analyze_graph(
            &code,
            &[0usize, 1, 2],
            &[1, 2],
            &[edge, Normal],
            |pc| if pc == code.len() { tail } else { empty },
        );
        assert_eq!(roots, [expected, output | tail, tail]);
    }
}
