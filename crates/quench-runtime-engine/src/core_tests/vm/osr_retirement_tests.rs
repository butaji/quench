//! OSR facts that change between entries: a receiver field use guards the shape it reads, so
//! its departure falls out there, and only a shape compaction retires embedded shape IDs.

use super::super::Vm;
use crate::ext_traits::*;
use quench_runtime::test_host::TestHost;
use quench_runtime::{Engine, Value};
#[path = "osr_retirement_tests/receiver_shapes.rs"]
mod receiver_shapes;
#[path = "osr_retirement_tests/typed_and_array_loops.rs"]
mod typed_and_array_loops;

const SOURCE: &str = r#"
    function sum(list, n) {
      let total = 0;
      for (let i = 0; i < n; i++) {
        let node = list[i & 0];
        total = (total + node.value) | 0;
      }
      return total;
    }
    var anchor = { value: 1 };
    var list = [anchor];
"#;

fn test_vm() -> Vm {
    let mut vm = Vm::new(TestHost::default());
    vm.set_memory_policy(quench_runtime::MemoryPolicy::Throughput);
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.program_state.programs.enable_js_jit_diagnostics();
    vm
}

fn function_named(program: &quench_runtime::bytecode::ResidualProgram, name: &str) -> usize {
    program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .expect("receiver-departure loop function")
}

fn sum_and_objects(vm: &mut Vm) -> (Value, Value, Value) {
    let globals = vm.core.realm.globals;
    let mut get = |name: &str| {
        let atom = vm.intern_atom(name);
        vm.own_property(globals, atom).expect(name)
    };
    (get("sum"), get("anchor"), get("list"))
}

fn depart(vm: &mut Vm, anchor: Value, shape: u32, round: i32) -> u32 {
    let atom = vm.intern_atom(&format!("extra-{round}"));
    let next = vm.transition_shape(shape, atom);
    vm.core
        .heap
        .property_add(anchor, Value::integer(round), next);
    next
}

/// The OSR site of `function_id`'s outermost loop: the first header's, closed by its last
/// backward jump.
fn osr_site(vm: &Vm, function_id: usize) -> quench_runtime::vm::engine_types::OsrSiteDiagnostics {
    let osr = vm
        .programs
        .views_in_lane(quench_runtime::vm::program_store::ProgramId::MAIN)
        .unwrap()
        .get(function_id)
        .and_then(quench_runtime::vm::program_store::derived_lane_view)
        .expect("receiver-departure loop lane view")
        .osr_diagnostics();
    osr.sites
        .iter()
        .min_by_key(|site| (site.header_pc, std::cmp::Reverse(site.backedge_pc)))
        .unwrap_or_else(|| panic!("a loop, an OSR site: {osr:?}"))
        .clone()
}

const REMAINDER_SOURCE: &str = r#"
      function rems(a, b, n) {
        let s = 0;
        for (let i = 0; i < n; i++) {
          const r = (a[i & 7] | 0) % (b[i & 3] | 0);
          s = (s * 31 + (r === r ? r : 77) + (1 / r < 0 ? 1000 : 0)) | 0;
        }
        return s;
      }
      function frems(a, b, n) {
        let s = 0;
        for (let i = 0; i < n; i++) {
          const r = a[i & 7] % b[i & 3];
          s = (s * 31 + (r === r ? r : 77) + (1 / r < 0 ? 1000 : 0)) | 0;
        }
        return s;
      }
      function table(a, b) {
        const out = [];
        for (let i = 0; i < a.length; i++) for (let j = 0; j < b.length; j++) {
          const r = a[i] % b[j];
          out.push(Object.is(r, -0) ? "-0" : String(r));
        }
        return out.join(" ");
      }
      var ints = [7, -7, 0, 1, -1, 6, -6, 2147483647, -2147483648, 100, -100];
      var divisors = [3, -3, 1, -1, 0, 2, 2147483647, -2147483648, 7];
      var doubles = [5.5, -7.25, NaN, Infinity, -Infinity, -0, 0.5];
      var out = [];
      for (var round = 0; round < 40; round++) {
        out.push(rems([1, 2, 3, 4, 5, 6, 7, 8], [3, 5, 7, 2], 3000), table(ints, divisors));
        if (round > 30) out.push(rems([-8, -7, 9, 0, 2147483647, -2147483648, 4, -4], [-1, 3, 0, -2], 500));
      }
      for (var round = 0; round < 20; round++) out.push(frems([5.5, -7.25, NaN, Infinity, -0, 0.5, -3, 8], [3, -2.5, 0, Infinity], 500));
      print(out.join(",") + table(doubles, divisors) + table(ints, doubles));
"#;

/// What `program` prints run in `mode` under `policy`, with its VM.
fn printed_run(
    program: &quench_runtime::bytecode::ResidualProgram,
    mode: quench_runtime::ExecutionMode,
    policy: quench_runtime::MemoryPolicy,
) -> (Vec<String>, Vm) {
    let output = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.set_memory_policy(policy);
    vm.set_execution_mode(mode);
    vm.program_state.programs.enable_js_jit_diagnostics();
    vm.execute(program).unwrap();
    let printed = output.borrow().clone();
    (printed, vm)
}

/// Runs `source` interpreted, then compiled under every memory policy: each prints what the
/// interpreter prints, and each loop of `native` (one per function) runs natively wherever
/// the policy compiles loops. The throughput run's VM.
fn assert_typed_osr(source: &str, native: &[&str]) -> Vm {
    // The fixtures are too small to repay a compile at the wall-clock cost the model has learned.
    quench_runtime::vm::tier_policy::force_admission();
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        source,
        "osr-typed.js",
    ))
    .unwrap();
    let (expected, _) = printed_run(
        &program,
        quench_runtime::ExecutionMode::Interpreted,
        quench_runtime::MemoryPolicy::Throughput,
    );
    for policy in quench_runtime::MemoryPolicy::ALL {
        let (printed, vm) = printed_run(&program, quench_runtime::ExecutionMode::Compiled, policy);
        assert_eq!(printed, expected, "{policy:?}");
        for name in native
            .iter()
            .filter(|_| crate::compiled::loop_tier_compiles(policy))
        {
            let site = osr_site(&vm, function_named(&program, name));
            assert!(
                site.native_region_runs > 0,
                "{name}'s loop runs natively under {policy:?}: {site:?}"
            );
        }
    }
    printed_run(
        &program,
        quench_runtime::ExecutionMode::Compiled,
        quench_runtime::MemoryPolicy::Throughput,
    )
    .1
}

const REPATCH_SOURCE: &str = r#"
    function sum(list, n) {
      let total = 0;
      for (let i = 0; i < n; i++) {
        let node = list[i & 0];
        total = (total + node.value) | 0;
      }
      return total;
    }
    var anchor = { value: 1, second: 2, third: 3 };
    var list = [anchor];
"#;

/// The leaves a BaseJIT region makes in one `sum` call after `anchor` changes shape `changes`
/// times in a row, one call to each: the exits and native runs that call added.
fn repatch_leaves(changes: i32) -> Vec<(u64, u64)> {
    quench_runtime::jit_mode::with_mode(quench_runtime::jit_mode::JitMode::BaseOnly, || {
        repatch_leaves_in_mode(changes)
    })
}

fn repatch_leaves_in_mode(changes: i32) -> Vec<(u64, u64)> {
    let program = repatch_program();
    let function_id = function_named(&program, "sum");
    let mut vm = test_vm();
    vm.execute(&program).unwrap();
    let (sum, anchor, list) = sum_and_objects(&mut vm);
    let call = |vm: &mut Vm| {
        assert_eq!(
            vm.call_value(
                &program,
                sum,
                Value::UNDEFINED,
                &[list, Value::number(3000.0)]
            )
            .unwrap(),
            Value::number(3000.0)
        );
        let site = osr_site(vm, function_id);
        (site.exits, site.native_region_runs)
    };
    (0..4).for_each(|_| {
        call(&mut vm);
    });
    let mut shape = vm.core.heap.object(anchor).unwrap().exact_shape();
    let mut last = call(&mut vm);
    assert!(
        last.1 > 0,
        "the field loop runs natively before the shape changes"
    );
    let mut leaves = Vec::new();
    for round in 0..changes {
        shape = depart(&mut vm, anchor, shape, round);
        let now = call(&mut vm);
        leaves.push((now.0 - last.0, now.1 - last.1));
        last = now;
    }
    leaves
}

/// The program whose `sum` is repatched in place.
fn repatch_program() -> quench_runtime::ResidualProgram {
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        REPATCH_SOURCE,
        "bjit-repatch.js",
    ))
    .unwrap();
    program
}
