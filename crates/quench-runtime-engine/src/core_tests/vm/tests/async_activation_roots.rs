//! VM regressions: async activation roots.

use super::*;

#[test]
fn async_continuation_lifetime_follows_reachable_callbacks_and_jobs() {
    for queued in [false, true] {
        let mut vm = Vm::new(TestHost::default());
        let program = Engine::specialize(
            "function make() { var gate = Promise.withResolvers(), held = {value:57}; async function run() { let retained = held; await gate.promise; return retained; } return {gate:gate, result:run(), held:held}; }",
            "async-continuation-owner.js",
        ).unwrap();
        vm.execute(&program).unwrap();
        let name = vm.intern_atom("make");
        let factory = vm.own_property(vm.core.realm.globals, name).unwrap();
        let values = vm
            .call_value(&program, factory, Value::UNDEFINED, &[])
            .unwrap();
        let held_atom = vm.intern_atom("held");
        let held = vm.own_property(values, held_atom).unwrap();
        let held_weak = vm.core.heap.weak_handle(held).unwrap();
        assert_eq!(pending_await_continuations(&mut vm), 1);
        let root = vm.core.heap.root(values);
        vm.collect_now(&program);
        assert_eq!(vm.core.heap.weak_value(held_weak), Some(held));
        if queued {
            resolve_gate(&mut vm, &program, values);
            assert!(!vm.core.realm.jobs.is_empty());
        }
        assert!(vm.core.heap.release_root(root));
        vm.collect_now(&program);
        if queued {
            assert_eq!(vm.core.heap.weak_value(held_weak), Some(held));
            vm.drain_jobs(&program).unwrap();
            vm.collect_now(&program);
        }
        assert!(
            vm.core.heap.weak_value(held_weak).is_none(),
            "queued={queued}"
        );
        assert_eq!(pending_await_continuations(&mut vm), 0, "queued={queued}");
    }
}

/// Resolves the gate that a suspended continuation awaits, queueing its reaction job.
fn resolve_gate(vm: &mut Vm, program: &quench_runtime::ResidualProgram, values: Value) {
    let gate_atom = vm.intern_atom("gate");
    let gate = vm.own_property(values, gate_atom).unwrap();
    let resolve_atom = vm.intern_atom("resolve");
    let resolve = vm.own_property(gate, resolve_atom).unwrap();
    vm.call_value(program, resolve, Value::UNDEFINED, &[])
        .unwrap();
}

/// Allocates an await state that suspends a continuation over `live`, `held`, `original` and `scope`.
fn suspended_await_state(vm: &mut Vm, live: Value) -> (Value, Value, Value, Value) {
    let held = vm.core.heap.alloc(quench_runtime::heap::Cell::Error(
        "suspended binding".into(),
    ));
    let original = vm.core.heap.alloc(quench_runtime::heap::Cell::Error(
        "suspended argument".into(),
    ));
    let scope = vm
        .heap
        .alloc(quench_runtime::heap::Cell::Error("suspended scope".into()));
    let held_atom = vm.intern_atom("held");
    let mut frame = Box::new(super::super::Frame::empty(
        super::super::program_store::ProgramId::MAIN,
        0,
    ));
    frame.original_arguments = vec![original];
    frame.with_objects = vec![scope];
    frame.env = live;
    frame.dynamic_bindings = vec![(held_atom, held)];
    let continuation = Continuation::suspend(
        frame,
        Completion::Yield(Value::UNDEFINED),
        None,
        Value::UNDEFINED,
    );
    let state = vm
        .heap
        .alloc(quench_runtime::heap::Cell::AwaitState(Box::new(
            quench_runtime::heap::AwaitState::arm(
                quench_runtime::heap::AwaitKind::function(continuation),
                Value::UNDEFINED,
                Value::UNDEFINED,
            ),
        )));
    (state, held, original, scope)
}

#[test]
fn await_state_traces_its_continuation_until_a_reaction_takes_it() {
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize("print(0);", "continuation.js").unwrap();
    vm.initialize(&program).unwrap();
    let live = empty_environment(&mut vm);
    let (state, held, original, scope) = suspended_await_state(&mut vm, live);
    let root = vm.core.heap.root(state);
    vm.collect_now(&program);
    assert!(vm.core.heap.is_live(live));
    assert!(vm.core.heap.is_live(held));
    assert!(vm.core.heap.is_live(original));
    assert!(vm.core.heap.is_live(scope));
    let take = |vm: &mut Vm| match vm.core.heap.await_state_mut(state) {
        Some(state) => state.take_function_continuation(),
        _ => panic!("await state"),
    };
    assert_eq!(
        take(&mut vm).unwrap().frame.original_arguments(),
        [original]
    );
    assert!(take(&mut vm).is_none());
    vm.collect_now(&program);
    assert!(!vm.core.heap.is_live(live));
    assert!(!vm.core.heap.is_live(held));
    assert!(!vm.core.heap.is_live(original));
    assert!(!vm.core.heap.is_live(scope));
    assert!(vm.core.heap.is_live(state));
    assert!(vm.core.heap.release_root(root));
}

/// An environment record with no slots, no scope bindings and no parent.
fn empty_environment(vm: &mut Vm) -> Value {
    let live = vm
        .heap
        .alloc_environment(
            Value::NULL,
            u32::MAX,
            Vec::<Value>::new().into_boxed_slice().into(),
            quench_runtime::heap::EnvironmentScopeRef::new(
                quench_runtime::heap::EnvironmentScope {
                    program: None,
                    root_eval_scope: false,
                    binding_site_pc: None,
                    dynamic_bindings: vec![].into(),
                    with_objects: Box::default(),
                },
            ),
        )
        .0;
    live
}

/// A suspended async activation is traced by the registers live at its await alone
/// (`FrameRecord::live_registers`): what it made between awaits survives minor collections
/// under either promotion age and full ones, and reads back whole when it resumes.
#[test]
fn suspended_async_activations_keep_their_live_values_across_collections() {
    use quench_runtime::heap::PromotionAge;

    let source = r#"
        async function tick() {}
        function churn(n) { let keep = null; for (let i = 0; i < n; i++) keep = { i, next: keep }; return n; }
        async function chain(id) {
            await tick();
            const made = { id, list: [id, id + 1] };
            let sum = 0;
            for (let step = 0; step < 4; step++) {
                const inner = { step, made };
                await tick();
                sum += churn(64);
                if (id % 50 === 0) $262.gc();
                await tick();
                if (inner.made !== made || inner.step !== step) throw new Error('lost ' + id);
            }
            return made.list[1] - made.id + sum;
        }
        const all = [];
        for (let i = 0; i < 300; i++) all.push(chain(i));
        Promise.all(all).then(
            values => print(values.length + ' ' + values[0] + ' ' + values[299]),
            error => print('FAIL ' + error.message));
    "#;
    for age in PromotionAge::ALL {
        let output = Rc::new(RefCell::new(Vec::new()));
        let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
        vm.core.heap.set_promotion_age_for_test(age);
        let program = Engine::specialize(source, "suspended-live-values.js").unwrap();
        vm.execute(&program).unwrap();
        vm.drain_jobs(&program).unwrap();
        assert_eq!(output.borrow().as_slice(), ["300 257 257"], "{age:?}");
    }
}

#[test]
fn suspended_owners_trace_complete_frame_and_request_state() {
    for completion in [Completion::Return, Completion::Yield, Completion::Await] {
        for generator in [false, true] {
            check_suspended_owner_roots(completion, generator);
        }
    }
}

/// The heap objects a suspended owner's frame, continuation and requests refer to.
struct OwnerObjects {
    env: Value,
    receiver: Value,
    local: Value,
    binding: Value,
    register: Value,
    iterator: Value,
    completion_value: Value,
    promise: Value,
    realm: Value,
    request_promise: Value,
    request_value: Value,
}

fn owner_objects(vm: &mut Vm) -> OwnerObjects {
    OwnerObjects {
        env: vm.object(),
        receiver: vm.object(),
        local: vm.object(),
        binding: vm.object(),
        register: vm.object(),
        iterator: vm.object(),
        completion_value: vm.object(),
        promise: vm.object(),
        realm: vm.object(),
        request_promise: vm.object(),
        request_value: vm.object(),
    }
}

/// The values a suspended owner keeps alive: its frame's values, and a generator's realm and request.
fn owned_values(objects: &OwnerObjects, generator: bool) -> Vec<Value> {
    let frame_values = [
        objects.env,
        objects.receiver,
        objects.local,
        objects.binding,
        objects.register,
        objects.iterator,
        objects.completion_value,
        objects.promise,
    ];
    if generator {
        frame_values
            .into_iter()
            .chain([
                objects.realm,
                objects.request_promise,
                objects.request_value,
            ])
            .collect()
    } else {
        frame_values.to_vec()
    }
}

/// Allocates the owner of a suspended continuation: a generator record with one request, or an await state.
fn suspended_owner_value(
    vm: &mut Vm,
    objects: &OwnerObjects,
    generator: bool,
    continuation: Continuation,
) -> Value {
    if generator {
        generator_owner_value(vm, objects, continuation)
    } else {
        vm.core.heap.alloc(super::super::Cell::AwaitState(Box::new(
            quench_runtime::heap::AwaitState::arm(
                quench_runtime::heap::AwaitKind::function(continuation),
                Value::UNDEFINED,
                objects.promise,
            ),
        )))
    }
}

/// Allocates a generator record that holds the continuation and one pending request.
fn generator_owner_value(vm: &mut Vm, objects: &OwnerObjects, continuation: Continuation) -> Value {
    use super::super::activation::{
        AsyncGeneratorOperation, AsyncGeneratorRequest, GeneratorRecord,
    };
    vm.core
        .heap
        .alloc_iterator(quench_runtime::heap::IteratorRecord {
            object: Vm::empty_object(Value::NULL),
            source: Value::NULL,
            kind: super::super::IteratorKind::AsyncGenerator,
            index: 0,
            done: false,
            ext: quench_runtime::heap::IteratorExt {
                generator: Some(Box::new(GeneratorRecord {
                    requests: [AsyncGeneratorRequest {
                        operation: AsyncGeneratorOperation::Next,
                        promise: objects.request_promise,
                        value: objects.request_value,
                    }]
                    .into(),
                    ..GeneratorRecord::new(continuation, objects.realm)
                })),
                ..Default::default()
            },
        })
}

/// Suspends a frame over the owner objects and roots the owner that holds it.
fn suspend_owner(
    vm: &mut Vm,
    objects: &OwnerObjects,
    generator: bool,
    completion: fn(Value) -> Completion,
) -> quench_runtime::heap::RootId {
    let atom = vm.intern_atom("binding");
    let frame = suspended_frame(atom, objects);
    let continuation = Continuation::suspend(
        Box::new(frame),
        completion(objects.completion_value),
        Some(0),
        objects.promise,
    );
    let value = suspended_owner_value(vm, objects, generator, continuation);
    vm.core.heap.root(value)
}

/// Takes the suspended continuation back out of its await state or generator record.
fn take_owner_continuation(vm: &mut Vm, value: Value) -> Continuation {
    if let Some(state) = vm.core.heap.await_state_mut(value) {
        state.take_function_continuation().unwrap()
    } else {
        match vm.core.heap.iterator_mut(value) {
            Some(quench_runtime::heap::IteratorRecord { ext, .. }) => ext
                .generator
                .as_mut()
                .expect("generator owner")
                .take_suspended()
                .unwrap(),
            _ => panic!("suspended owner"),
        }
    }
}

/// Checks the frame a resumed owner rebuilds: its locals, binding, registers and active iterator.
fn assert_resumed_owner_frame(
    resumed: Continuation,
    atom: quench_runtime::bytecode::Atom,
    objects: &OwnerObjects,
) {
    let resumed = resumed.frame.into_frame(0);
    assert_eq!(resumed.locals, [objects.local]);
    assert_eq!(resumed.dynamic_bindings, [(atom, objects.binding)]);
    assert_eq!(
        resumed.registers,
        [objects.register, objects.iterator, Value::FALSE]
    );
    assert_eq!(
        resumed.active_iterators,
        [super::super::ActiveIterator {
            iterator: 1,
            done: 2
        }]
    );
}

/// Suspends an owner and checks that it traces all of its values until it is released.
fn check_suspended_owner_roots(completion: fn(Value) -> Completion, generator: bool) {
    let mut vm = Vm::new(TestHost::default());
    let program = Engine::specialize("", "suspended-owner-roots.js").unwrap();
    vm.initialize(&program).unwrap();
    let objects = owner_objects(&mut vm);
    let owned = owned_values(&objects, generator);
    let handles = owned
        .iter()
        .map(|v| vm.core.heap.weak_handle(*v).unwrap())
        .collect::<Vec<_>>();
    let roots = vm.core.heap.root_count_for_test();
    let owner = suspend_owner(&mut vm, &objects, generator, completion);
    vm.collect_now(&program);
    for (handle, value) in handles.iter().zip(&owned) {
        assert_eq!(
            vm.core.heap.weak_value(*handle),
            Some(*value),
            "generator={generator} completion={:?}",
            completion(objects.completion_value)
        );
    }
    let value = vm.core.heap.root_value(owner).unwrap();
    let resumed = take_owner_continuation(&mut vm, value);
    assert_eq!(resumed.completion, completion(objects.completion_value));
    assert_eq!(resumed.promise, objects.promise);
    let binding = vm.intern_atom("binding");
    assert_resumed_owner_frame(resumed, binding, &objects);
    vm.core.heap.release_root(owner);
    assert_eq!(vm.core.heap.root_count_for_test(), roots);
    vm.collect_now(&program);
    for handle in handles {
        assert!(vm.core.heap.weak_value(handle).is_none());
    }
}

/// The suspended frame of the owner test: its environment, receiver, locals, binding and registers.
fn suspended_frame(
    atom: quench_runtime::bytecode::Atom,
    objects: &OwnerObjects,
) -> super::super::Frame {
    super::super::Frame {
        context: CallContext::Internal,
        reflected_parameters: 0,
        original_arguments: vec![],
        program: super::super::program_store::ProgramId::MAIN,
        function: 0,
        pc: 0,
        pc_is_resume: true,
        js_jit_skip_entry_once: false,
        source_field: None,
        binding_site_pc: None,
        env: objects.env,
        this: objects.receiver,
        locals: vec![objects.local],
        dynamic_bindings: vec![(atom, objects.binding)],
        captured: true,
        registers: suspended_registers(objects.register, objects.iterator),
        initialized_registers: 0,
        capture_cache: super::super::CaptureCache::default(),
        active_iterators: suspended_iterators(),
        with_objects: Vec::new(),
        with_base: 0,
        js_jit_interpreter_started: None,
        fixed_this: false,
    }
}

/// The suspended frame's registers: the awaited value, the iterator and a false flag.
fn suspended_registers(
    register: Value,
    iterator: Value,
) -> super::super::register_file::RegisterFile {
    super::super::register_file::RegisterFile::from_registers(&[register, iterator, Value::FALSE])
}

/// The one active iterator of the suspended frame, held in register 1 and done at register 2.
fn suspended_iterators() -> Vec<super::super::ActiveIterator> {
    vec![super::super::ActiveIterator {
        iterator: 1,
        done: 2,
    }]
}

#[test]
fn async_activations_await_again_through_their_spent_state() {
    // An async function's later awaits suspend into the state its last await's reaction
    // spent: the state, promoted by collections between awaits, takes young frames past the
    // write barrier, and rejections and nested settles resume as Node's do (expected output
    // from Node 22 with --expose-gc).
    let source = r#"
      const order = [];
      async function leaf(i) { return { v: i }; }
      async function walk(tag, n) {
        let kept = [];
        let sum = 0;
        for (let i = 0; i < n; i++) {
          const fresh = { tag, i, items: [i, i + 1] };
          kept.push(fresh);
          const o = await leaf(i);
          sum += o.v + fresh.items[1];
          if (i % 7 === 0) await null;
          if (i % 25 === 0) $262.gc();
          if (i % 40 === 39) { kept = kept.slice(-3); order.push(tag + i); }
        }
        try { await Promise.reject(new Error(tag)); } catch (e) { sum += e.message.length; }
        return sum + kept.length + kept[kept.length - 1].items[0];
      }
      Promise.all([walk("a", 200), walk("b", 120), walk("c", 80)]).then((sums) => print(sums.join(",") + "|" + order.join(",")));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
    vm.execute(&Engine::specialize(source, "await-again.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["40203,14523,6483|a39,b39,c39,a79,b79,c79,a119,b119,a159,a199"]
    );
}
