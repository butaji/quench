use super::*;
use crate::ext_traits::*;
use quench_runtime::bytecode::Op;
use quench_runtime::Engine;
use quench_runtime::test_host::TestHost;
use crate::test_oracle::{Expect, Tier, assert_tier_agrees};
use std::{cell::RefCell, rc::Rc};
mod environments_and_arguments;
mod forwarded_and_inlined_calls;
mod loops_and_warm_up;

/// The source of a program whose `step` calls `add` through `spelling`.
fn forwarded_call_source(spelling: &str) -> String {
    format!(
        r#"
      function add(x) {{ return this.base + x; }}
      Function.prototype.via = Function.prototype.call;
      function step(o, x) {{ return add.{spelling}(o, x); }}
      const box = {{ base: 1 }};
      let total = 0;
      for (let i = 0; i < 2000; i++) total += step(box, i);
      print(total);
    "#
    )
}


/// The id of `step`, its `call` site, and the target that site forwards to `add`.
fn forwarding_call_target(
    vm: &mut Vm,
    program: &ResidualProgram,
) -> (u32, u32, quench_runtime::vm::engine_types::CallTarget) {
    let mut global = |name: &str| {
        let atom = vm.intern_atom(name);
        vm.own_property(vm.realm.globals, atom).unwrap()
    };
    let (add, step) = (global("add"), global("step"));
    let call = vm.intern_atom("call");
    let through = vm.own_property(vm.function_proto, call).unwrap();
    let id = |value| match vm.heap.function(value).unwrap().kind {
        quench_runtime::heap::FunctionKind::User(_, id) => id,
        _ => panic!("script"),
    };
    let (add_id, step_id) = (id(add), id(step));
    let site = program
        .function(step_id as usize)
        .instructions()
        .position(|instruction| instruction.op() == Op::Call)
        .unwrap() as u32;
    let target = quench_runtime::vm::engine_types::CallTarget {
        callee: quench_runtime::vm::engine_types::CalleeBinding::Forwarded {
            through,
            callee: add,
        },
        function: add_id,
    };
    (step_id, site, target)
}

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
        vm.programs.enable_js_lane_methods();
    }
    vm.execute(&program).unwrap();
    output.take()
}
