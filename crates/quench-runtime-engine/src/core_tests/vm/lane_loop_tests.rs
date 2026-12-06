use super::*;
use crate::ext_traits::*;
use crate::test_oracle::{Expect, Tier, assert_tier_agrees};
use quench_runtime::Engine;
use quench_runtime::test_host::TestHost;
use std::{cell::RefCell, rc::Rc};
mod environments_and_arguments;
mod forwarded_and_inlined_calls;
mod loops_and_warm_up;

/// What `source`, wrapped in a function, prints when run in `mode`, with lane bodies where
/// `lane_methods`.
fn printed(
    source: &str,
    name: &str,
    mode: quench_runtime::ExecutionMode,
    lane_methods: bool,
) -> Vec<String> {
    let program = Engine::specialize(&format!("(function(){{{source}}})();"), name).unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_execution_mode(mode);
    if lane_methods {
        vm.program_state.programs.enable_js_lane_methods();
    }
    vm.execute(&program).unwrap();
    output.take()
}
