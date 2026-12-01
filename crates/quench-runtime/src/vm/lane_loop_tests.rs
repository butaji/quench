use super::*;
use crate::Engine;
use crate::compiled::lane_compile::CompiledLanePlanningVm as _;
use crate::test_host::TestHost;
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

/// The frames `step`'s lane body inlines where its site called `add` through
/// `Function.prototype.call`, read under `spelling`.
fn forwarded_frames(spelling: &str) -> usize {
    let source = forwarded_call_source(spelling);
    let program = Engine::specialize(&source, "forwarded-call.js").unwrap();
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().join(","),
        (2000 + 1999 * 1000).to_string(),
        "{spelling}"
    );
    let (step_id, site, target) = forwarding_call_target(&mut vm, &program);
    vm.compile_lane_method(
        &program,
        step_id,
        &|function, pc| {
            if (function, pc) == (step_id, site) {
                vec![target]
            } else {
                Vec::new()
            }
        },
        &|_| (0, 0),
        Vec::new(),
        &[],
    )
    .expect("the forwarding caller compiles")
    .inlined
    .len()
}

/// The id of `step`, its `call` site, and the target that site forwards to `add`.
fn forwarding_call_target(
    vm: &mut Vm,
    program: &ResidualProgram,
) -> (u32, u32, crate::vm::engine_types::CallTarget) {
    let mut global = |name: &str| {
        let atom = vm.intern_atom(name);
        vm.own_property(vm.realm.globals, atom).unwrap()
    };
    let (add, step) = (global("add"), global("step"));
    let call = vm.intern_atom("call");
    let through = vm.own_property(vm.function_proto, call).unwrap();
    let id = |value| match vm.heap.function(value).unwrap().kind {
        crate::heap::FunctionKind::User(_, id) => id,
        _ => panic!("script"),
    };
    let (add_id, step_id) = (id(add), id(step));
    let site = program
        .function(step_id as usize)
        .instructions()
        .position(|instruction| instruction.op() == Op::Call)
        .unwrap() as u32;
    let target = crate::vm::engine_types::CallTarget {
        callee: crate::vm::engine_types::CalleeBinding::Forwarded {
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
    mode: crate::ExecutionMode,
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
