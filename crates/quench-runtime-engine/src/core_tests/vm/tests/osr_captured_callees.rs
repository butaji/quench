//! VM regressions: osr captured callees.

use super::*;
use crate::core_tests::vm::tests::function_named;

/// The program source of `shared_osr_gives_a_loop_storing_a_captured_binding_each_iteration_to_the_lane_body`.
const SHARED_OSR_GIVES_A_LOOP_STORING_A_CAPTURED_BINDING_EACH_ITERATION_TO_THE_LANE_BODY_SOURCE:
    &str = r#"
      function run() {
        let total = 0;
        const read = () => total;
        while (total < 2000) total += 1;
        return total + read();
      }
      let result = 0;
      for (let repeat = 0; repeat < 48; repeat++) result = run();
      print(result);
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_gives_a_loop_storing_a_captured_binding_each_iteration_to_the_lane_body() {
    // A nested closure retains the mutable binding, so the loop reads and updates it through
    // the environment. The store leaves to the interpreter on every iteration, so no region
    // is worth entering: the loop runs in the function's lane body.
    let source =
        SHARED_OSR_GIVES_A_LOOP_STORING_A_CAPTURED_BINDING_EACH_ITERATION_TO_THE_LANE_BODY_SOURCE;
    let program = Engine::specialize(source, "osr-captured-env-store-exit.js").unwrap();
    let function_id = function_named(&program, "run");
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut compiled = Vm::new(TestHost::writing_to(output.clone()));
    compiled.set_memory_policy(quench_runtime::MemoryPolicy::Throughput);
    compiled.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    compiled.program_state.programs.enable_js_jit_diagnostics();
    compiled.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["4000"]);
    assert_loop_left_at_store(&compiled, function_id);
}

/// The `source` text of `shared_nested_captured_store_loop_reaches_native_body`.
const SHARED_NESTED_CAPTURED_STORE_LOOP_REACHES_NATIVE_BODY_SOURCE: &str = r#"
        let mask=4;
        function Link(next,state){this.next=next;this.state=state;}
        Link.prototype.mark=function(){'use strict';this.state=this.state|mask;};
        function Owner(current){this.count=0;this.current=current;}
        Owner.prototype.step=function(){this.count++;this.current.mark();return this.current.next;};
        function walk(owner,count){for(let i=0;i<count;i=(i+1)|0)owner.current=owner.step();}
        let a=new Link(null,0),b=new Link(a,1);a.next=b;
        let owner=new Owner(a);walk(owner,10000);
        print(owner.count+' '+(owner.current===a)+' '+a.state+' '+b.state);
        mask=8;walk(owner,20);
        print(owner.count+' '+a.state+' '+b.state);
        Object.defineProperty(b,'state',{writable:false});
        try{walk(owner,2);}catch(error){print(error instanceof TypeError);}
        print(owner.count+' '+(owner.current===b)+' '+b.state);
        Object.defineProperty(b,'state',{writable:true});
        let marker={},effects=0;
        mask={valueOf(){effects++;$262.gc();throw marker;}};
        try{walk(owner,2);}catch(error){print(error===marker);}
        print(owner.count+' '+effects+' '+(owner.current===b));
        Link.prototype.mark=function(){this.state=31;};
        walk(owner,2);
        print(owner.count+' '+a.state+' '+b.state+' '+(owner.current===b));
    "#;

#[test]
#[cfg(not(quench_profiled))]
fn shared_nested_captured_store_loop_reaches_native_body() {
    for global in [false, true] {
        for deep in [false, true] {
            let source = SHARED_NESTED_CAPTURED_STORE_LOOP_REACHES_NATIVE_BODY_SOURCE;
            let source = if deep {
                source.replace(
        "Link.prototype.mark=function(){'use strict';this.state=this.state|mask;};",
        "Link.prototype.mark=function(){this.first();};\nLink.prototype.first=function(){this.second();};\nLink.prototype.second=function(){this.third();};\nLink.prototype.third=function(){'use strict';this.state=this.state|mask;};")
            } else {
                source.to_owned()
            };
            let source = if global {
                source.replace("let mask=4;", "var mask=4;")
            } else {
                source
            };
            let program = Engine::specialize(&source, "nested-captured-store.js").unwrap();
            let output = Rc::new(RefCell::new(Vec::new()));
            let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
            vm.set_memory_policy(quench_runtime::MemoryPolicy::Throughput);
            vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
            vm.program_state.programs.enable_js_jit_diagnostics();
            vm.execute(&program).unwrap();
            assert_eq!(
                output.borrow().as_slice(),
                [
                    "10000 true 4 5",
                    "10020 12 13",
                    "true",
                    "10022 true 13",
                    "true",
                    "10023 1 true",
                    "10025 31 31 true"
                ]
            );
        }
    }
}

#[cfg(not(quench_profiled))]
fn source_literal_of_shared_osr_projected_capture_observes_aliasing_global_field_stores()
-> &'static str {
    let source = r#"
        var captured = 1;
        function run(object) {
            let total = 0;
            for (let index = 0; index < 3000; index++) {
                total += captured;
                object.captured = index;
            }
            return total;
        }
        print(run(globalThis));
        print(captured);
    "#;
    source
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_projected_capture_observes_aliasing_global_field_stores() {
    let source =
        source_literal_of_shared_osr_projected_capture_observes_aliasing_global_field_stores();
    for dynamic in [false, true] {
        let source = if dynamic {
            source
                .replace("function run(object)", "function run(object, other)")
                .replace(
                    "object.captured = index;",
                    "let target = (index & 1) ? object : other; target.captured = index;",
                )
                .replace("run(globalThis)", "run(globalThis, globalThis)")
        } else {
            source.to_owned()
        };
        let program = Engine::specialize(&source, "osr-capture-global-alias.js").unwrap();
        let interpreted = Rc::new(RefCell::new(Vec::new()));
        Vm::new(TestHost::writing_to(interpreted.clone()))
            .execute(&program)
            .unwrap();
        assert_eq!(interpreted.borrow().as_slice(), ["4495502", "2999"]);
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()));
        vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        vm.execute(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), interpreted.borrow().as_slice());
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_osr_captured_array_replacement_preserves_reads_and_stores_after_gc() {
    for writing in [false, true] {
        let store = if writing { "values[0] = index;" } else { "" };
        let source = captured_array_replacement_source(store);
        let program = Engine::specialize(&source, "osr-captured-array-replacement.js").unwrap();
        let interpreted = Rc::new(RefCell::new(Vec::new()));
        Vm::new(TestHost::writing_to(interpreted.clone()).with_test262())
            .execute(&program)
            .unwrap();
        let expected = if writing {
            ["4494009", "1500", "2999"]
        } else {
            ["11994", "1", "7"]
        };
        assert_eq!(interpreted.borrow().as_slice(), expected);
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
        vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            interpreted.borrow().as_slice(),
            "writing={writing}"
        );
    }
}

/// The captured array program: `run` reads `values[0]` each step and calls `replace`, which swaps
/// the array after a GC, with `store` run between the read and the callback.
#[cfg(not(quench_profiled))]
fn captured_array_replacement_source(store: &str) -> String {
    format!(
        r#"
            let values = [1];
            const original = values;
            function replace(index) {{
                if (index === 1500) {{ values = [7]; $262.gc(); }}
            }}
            function run(callback) {{
                let total = 0;
                for (let index = 0; index < 3000; index++) {{
                    total += values[0];
                    {store}
                    callback(index);
                }}
                return total;
            }}
            print(run(replace));
            print(original[0]);
            print(values[0]);
        "#
    )
}

/// The loop's one OSR site was never admitted: each iteration leaves at the captured store.
fn assert_loop_left_at_store(compiled: &Vm, function_id: usize) {
    let views = compiled
        .programs
        .views_in_lane(super::super::program_store::ProgramId::MAIN)
        .unwrap();
    let osr = views
        .get(function_id)
        .and_then(super::super::program_store::derived_lane_view)
        .expect("loop lane view")
        .osr_diagnostics();
    let [site] = osr.sites.as_slice() else {
        panic!("one source loop, one OSR site: {osr:?}")
    };
    assert!(
        !site.admitted && site.native_region_runs == 0,
        "every iteration leaves at the store: {site:?}"
    );
    assert_eq!(
        site.analysis_rejection,
        Some(
            quench_runtime::vm::engine_types::RegionRejection::UnsupportedInstruction(
                quench_runtime::bytecode::Op::StoreEnvLocal as u16
            )
        )
    );
}
