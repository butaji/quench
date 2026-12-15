//! VM regressions: js jit promotion.

use super::*;

#[test]
fn third_method_receiver_promotes_site_to_megamorphic() {
    let mut vm = Vm::new(TestHost::default());
    vm.method.caches.push([super::super::EMPTY_METHOD_CACHE; 2]);
    for shape in 1..=4 {
        vm.record_method_cache(
            0,
            MethodCache {
                shape,
                atom: 0,
                proto: quench_runtime::Value::NULL,
                callee: quench_runtime::Value::NULL,
                fact: super::super::EMPTY_METHOD_FACT,
                target: Some(CallTarget::User(
                    super::super::program_store::ProgramId::MAIN,
                    shape,
                    quench_runtime::Value::NULL,
                )),
            },
        );
    }
    assert_eq!(vm.method.megamorphic[0].len, 4);
}

#[cfg(quench_profiled)]
#[test]
fn js_jit_leaves_profiling_builds_on_the_instrumented_dispatcher() {
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        "function add(a, b) { return a + b; } for (let i = 0; i < 40; i++) if (add(i, 2) !== i + 2) throw Error('bad result');",
        "js-jit-profile.js",
    ))
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.execute(&program).unwrap();
    assert!(
        vm.programs
            .js_tier_ref(super::super::program_store::ProgramId::MAIN, 1)
            .is_none()
    );
}

#[test]
fn promoted_move_coalescing_reads_liveness_of_the_code_it_rewrites() {
    // Coalescing the copies frame-register promotion leaves runs in rounds that drop `Nop`s;
    // a round after one must not judge producers by the earlier positions, or the callback
    // copied into `filter`'s argument window is lost to an earlier call's result.
    let source = r#"
      function run(ex) {
        var f = function (m) { return { d: m }; };
        Object.defineProperty(ex, "e", { value: 1 });
        const n = f({ SIGA: 1, b: 2, SIGC: 3 });
        ex.x = Object.keys(n.d).filter(k => k.startsWith("SIG"));
        return ex.x.join();
      }
      print(run({}));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "promoted-move-rounds.js").unwrap())
        .unwrap();
    assert_eq!(output.borrow().as_slice(), ["SIGA,SIGC"]);
}

#[test]
fn js_function_tiers_follow_the_memory_policy() {
    for policy in quench_runtime::MemoryPolicy::ALL {
        let mut vm = Vm::new(TestHost::default());
        vm.set_memory_policy(policy);
        vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        assert_eq!(
            vm.tier_may_run(quench_runtime::jit_mode::Tier::ANY),
            quench_runtime::vm::tier_policy::tier_may_run(
                policy,
                quench_runtime::jit_mode::Tier::ANY
            ),
            "{policy:?}"
        );
    }
    assert!(quench_runtime::vm::tier_policy::tier_may_run(
        quench_runtime::MemoryPolicy::Throughput,
        quench_runtime::jit_mode::Tier::ANY
    ));
    assert!(!quench_runtime::vm::tier_policy::tier_may_run(
        quench_runtime::MemoryPolicy::MemoryFirst,
        quench_runtime::jit_mode::Tier::ANY
    ));
}
