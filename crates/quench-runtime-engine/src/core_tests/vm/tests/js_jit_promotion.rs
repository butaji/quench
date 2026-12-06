//! VM regressions: js jit promotion.

use super::*;

#[test]
fn third_method_receiver_promotes_site_to_megamorphic() {
    let mut vm = Vm::new(TestHost::default());
    vm.field_state
        .method_caches
        .push([super::super::EMPTY_METHOD_CACHE; 2]);
    for shape in 1..=4 {
        vm.record_method_cache(
            0,
            MethodCache {
                shape,
                atom: 0,
                proto: quench_runtime::Value::NULL,
                callee: quench_runtime::Value::NULL,
                guard: super::super::EMPTY_METHOD_GUARD,
                target: Some(CallTarget::User(
                    super::super::program_store::ProgramId::MAIN,
                    shape,
                    quench_runtime::Value::NULL,
                )),
            },
        );
    }
    assert_eq!(vm.field_state.megamorphic_methods[0].len, 4);
}

#[test]
fn js_jit_tier_tracking_has_a_hard_bound() {
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        "void 0",
        "js-jit-cap.js",
    ))
    .unwrap();
    let mut programs = super::super::program_store::ProgramStore::default();
    let id = programs.insert(program).unwrap();
    for function in 0..4096 {
        assert!(!programs.note_js_function_entry(id, function, false, false));
    }
    assert_eq!(programs.js_jit_tracked_function_count(), 2048);
    assert_eq!(programs.js_jit_tracking_exhaustion_count(), 2048);
}

#[cfg(not(quench_profiled))]
#[test]
fn js_jit_failed_install_leaves_the_function_terminal() {
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        "function add(a, b) { return a + b; }",
        "js-jit-failed-install.js",
    ))
    .unwrap();
    let function = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .or_else(|| body.header().inferred_name)
                .is_some_and(|atom| &program.atoms[atom as usize] == "add")
        })
        .unwrap() as u32;
    let mut vm = Vm::new(TestHost::default());
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let id = vm.program_state.programs.insert(program.clone()).unwrap();
    for _ in 0..32 {
        vm.program_state
            .programs
            .note_js_function_entry(id, function, false, false);
    }
    vm.program_state
        .programs
        .install_js_tier(id, function, None);
    assert!(
        !vm.js_tier_may_claim(&program, id, function),
        "code-cache or codegen exhaustion remains terminal"
    );
}

#[test]
fn js_jit_promotion_requires_a_confident_numeric_profile() {
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        "void 0",
        "js-jit-profile-gate.js",
    ))
    .unwrap();
    let mut programs = super::super::program_store::ProgramStore::default();
    let id = programs.insert(program).unwrap();
    for observation in 0..16 {
        assert!(!programs.note_js_function_entry(id, 1, observation < 15, false));
    }
    assert!(matches!(
        programs.js_tier(id, 1),
        Some(super::super::program_store::JsTierState::Hot {
            observations: 16,
            numeric: 15
        })
    ));
}

#[test]
fn js_jit_profile_gate_uses_prespecified_exact_binomial_looks() {
    // Each fixed look spends alpha/4 under p=0.8. Testing at these points
    // bounds false promotion across looks for this function at 5%.
    for (observations, minimum) in quench_runtime::vm::tier_policy::TierRows::PROCESS
        .table()
        .js_function
        .promotion_looks
    {
        assert!(upper_tail(observations, minimum, 0.8) <= 0.05 / 4.0);
        assert!(upper_tail(observations, minimum - 1, 0.8) > 0.05 / 4.0);
    }

    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        "void 0",
        "js-jit-sequential-profile-gate.js",
    ))
    .unwrap();
    let mut programs = super::super::program_store::ProgramStore::default();
    let id = programs.insert(program).unwrap();
    for observation in 0..31 {
        assert!(!programs.note_js_function_entry(id, 1, observation != 0, false));
    }
    assert!(programs.note_js_function_entry(id, 1, true, false));
    assert!(matches!(
        programs.js_tier(id, 1),
        Some(super::super::program_store::JsTierState::Hot {
            observations: 32,
            numeric: 31
        })
    ));
}

fn upper_tail(n: u8, k: u8, p: f64) -> f64 {
    let n = u32::from(n);
    let k = u32::from(k);
    let mut mass = (1.0 - p).powi(n as i32);
    let mut total = 0.0;
    for successes in 0..=n {
        if successes >= k {
            total += mass;
        }
        if successes < n {
            mass *= (n - successes) as f64 / f64::from(successes + 1) * p / (1.0 - p);
        }
    }
    total
}

#[test]
fn js_jit_keeps_promotion_pending_until_a_numeric_entry() {
    let program = Engine::compile(quench_runtime::ExecutionRequest::script(
        "void 0",
        "js-jit-pending-promotion.js",
    ))
    .unwrap();
    let mut programs = super::super::program_store::ProgramStore::default();
    let id = programs.insert(program).unwrap();
    for _ in 0..31 {
        assert!(!programs.note_js_function_entry(id, 1, true, false));
    }
    assert!(!programs.note_js_function_entry(id, 1, false, false));
    assert!(matches!(
        programs.js_tier(id, 1),
        Some(super::super::program_store::JsTierState::PromotionPending)
    ));
    assert!(programs.note_js_function_entry(id, 1, true, false));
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
        vm.program_state
            .programs
            .js_tier(super::super::program_store::ProgramId::MAIN, 1)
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
