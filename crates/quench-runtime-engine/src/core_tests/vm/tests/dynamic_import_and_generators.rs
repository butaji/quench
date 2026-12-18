//! VM regressions: dynamic import and generators.

use super::*;

/// The program source of `dynamic_import_jobs_evaluate_in_the_requesting_realm`.
const DYNAMIC_IMPORT_JOBS_EVALUATE_IN_THE_REQUESTING_REALM_SOURCE: &str = r#"
        globalThis.marker = 'outer';
        const realm = new ShadowRealm();
        realm.evaluate("globalThis.marker = 'inner'");
        realm.importValue('inner.js', 'read').then(read => print(read()));
        realm.importValue('throws.js', 'read').catch(error => print(error instanceof TypeError));
        import('outer.js').then(module => print(module.read()));
        Promise.resolve().then(() => { $262.gc(); print(globalThis.marker); });
    "#;

#[test]
fn dynamic_import_jobs_evaluate_in_the_requesting_realm() {
    let source = DYNAMIC_IMPORT_JOBS_EVALUATE_IN_THE_REQUESTING_REALM_SOURCE;
    for program in [
        Engine::compile(quench_runtime::ExecutionRequest {
            source,
            name: "import-realm.js",
            kind: quench_runtime::SourceKind::Script,
        })
        .unwrap(),
        Engine::specialize(source, "import-realm.js").unwrap(),
    ] {
        let output = Rc::new(RefCell::new(Vec::new()));
        let host = TestHost::writing_to(output.clone())
            .with_test262()
            .with_modules(|name| {
                let source = if name == "throws.js" {
                    "$262.gc(); throw new Error(globalThis.marker);"
                } else {
                    "$262.gc(); export function read() { return globalThis.marker; }"
                };
                Ok(Some(quench_runtime::ModuleSource::text(
                    name.to_owned(),
                    source.to_owned(),
                )))
            });
        let mut vm = Vm::new(host);
        vm.execute(&program).unwrap();
        assert_eq!(
            output.borrow().as_slice(),
            ["outer", "outer", "inner", "true"]
        );
    }
}

#[test]
fn empty_leaf_module_keeps_hoisted_functions_and_self_import_identity() {
    let source = r#"
        if (read() !== 41) throw new Error('hoisted module function was not initialized');
        print(import.meta.url);
        import('leaf-module.mjs').then(namespace => {
            print(Object.keys(namespace).length);
        });
        function read() { return 41; }
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let host = TestHost::writing_to(output.clone()).with_modules(|name| {
        Ok(Some(quench_runtime::ModuleSource::text(
            name.to_owned(),
            "print('self module was reloaded');",
        )))
    });
    let mut vm = Vm::new(host);
    let program = Engine::specialize_module(source, "leaf-module.mjs").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["leaf-module.mjs", "0"]);
}

fn enqueue_dynamic_import_job(vm: &mut Vm, index: usize) -> Value {
    use super::super::module_graph::DynamicImportJob;
    let promise = vm.promise_object().unwrap();
    let name = format!("dynamic-job-{index}.js");
    let source = "$262.gc(); export const value = 57;".to_owned();
    vm.realm.promise.dynamic_import_jobs.push(DynamicImportJob {
        cache_key: format!("{name}:javascript"),
        module: quench_runtime::ModuleSource::text(name, source),
        promise,
        realm: vm.realm.globals,
        module_type: None,
    });
    promise
}

#[test]
fn dynamic_import_waiters_are_rooted_while_queued_and_during_batch_evaluation() {
    for collect_while_queued in [false, true] {
        check_dynamic_import_waiters(collect_while_queued);
    }
}

fn check_dynamic_import_waiters(collect_while_queued: bool) {
    use super::super::promise::PromiseState;
    let mut vm = Vm::new(TestHost::default().with_test262());
    let program = Engine::specialize("", "dynamic-import-owner.js").unwrap();
    vm.execute(&program).unwrap();
    let mut promises = Vec::new();
    for index in 0..2 {
        let promise = enqueue_dynamic_import_job(&mut vm, index);
        promises.push((promise, vm.heap.weak_handle(promise).unwrap()));
    }
    if collect_while_queued {
        vm.collect_now(&program);
        for (promise, weak) in &promises {
            assert_eq!(vm.heap.weak_value(*weak), Some(*promise));
        }
        vm.advance_dynamic_import_jobs(&program, false).unwrap();
        assert_eq!(vm.realm.promise.dynamic_import_jobs.len(), promises.len());
    }
    vm.advance_dynamic_import_jobs(&program, true).unwrap();
    assert!(vm.realm.promise.dynamic_import_jobs.is_empty());
    for (promise, weak) in &promises {
        assert_eq!(vm.heap.weak_value(*weak), Some(*promise));
        assert_eq!(
            vm.promise_record(*promise).expect("promise record").state(),
            PromiseState::Fulfilled
        );
    }
    vm.collect_now(&program);
    for (promise, weak) in promises {
        assert!(vm.heap.weak_value(weak).is_none());
        assert!(!vm.heap.is_live(promise));
    }
}

#[test]
fn lane_generator_window_mapped_arguments_alias_parameters_through_the_owning_activation() {
    // Elements of a sloppy generator's mapped `arguments` write through to its parameters while
    // it runs as a lane activation (`LaneStack::window_parameter`), nested beside another
    // generator's activation; the expectations are Node's.
    let source = r#"
      function* inner(b) { arguments[0] = b + 1; yield b; }
      function* outer(a) {
        arguments[0] = a * 2;
        for (var v of inner(a)) yield v;
        yield a;
        a = 5;
        yield arguments[0];
      }
      var total = 0;
      for (var i = 0; i < 2000; i++) {
        var got = [];
        for (var v of outer(i)) got.push(v);
        if (got.join() !== [i * 2 + 1, i * 2, 5].join()) throw Error(got.join());
        total++;
      }
      print(String(total));
    "#;
    let run = assert_outcomes_agree_after(&[], source, Tier::Full);
    assert_eq!(run.outcome.printed, ["2000"]);
}
