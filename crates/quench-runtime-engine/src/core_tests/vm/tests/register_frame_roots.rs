//! VM regressions: register frame roots.

use super::*;

#[test]
fn reused_frames_resolve_captures_from_their_own_environment_state() {
    // `worker` owns an environment (captured), so its depth-0 captures are its parent's. A
    // later frame running `lookup` sees that same environment as its parent, where depth 0
    // is the environment itself; a cached resolution must not carry across that change.
    let source = "'use strict';\n\
         var result = (() => { var t = 0, i = 'wrong';\n\
           function trace() {}\n\
           function worker(first, t, n) {\n\
             if (first) return lookup();\n\
             return trace(), lookup();\n\
             function lookup() { return n; }\n\
           }\n\
           return [worker(true, 0, 'own'), worker(false, 0, 'own')].join();\n\
         })();";
    assert_eq!(global_text(source, "result"), "own,own");
}

#[test]
fn unrepresentable_register_maps_keep_the_conservative_frame_roots() {
    let mut program = Engine::specialize("print(0);", "wide-roots.js").unwrap();
    program.functions[0].registers = 65;
    program.functions[0].register_roots = quench_runtime::bytecode::RegisterRoots::new(false);

    let mut vm = Vm::new(TestHost::default());
    vm.initialize(&program).unwrap();
    let live = vm
        .heap
        .alloc(quench_runtime::heap::Cell::Error("live register".into()));
    let original = vm.heap.alloc(quench_runtime::heap::Cell::Error(
        "original argument".into(),
    ));
    let mut registers =
        super::super::register_file::RegisterFile::from_registers(&[Value::UNDEFINED; 65]);
    registers[64] = live;
    push_frame(&mut vm, registers, original);

    vm.collect_now(&program);
    assert!(vm.heap.is_live(live));
    assert!(vm.heap.is_live(original));

    vm.frames.pop();
    vm.collect_now(&program);
    assert!(!vm.heap.is_live(live));
    assert!(!vm.heap.is_live(original));
}

/// Pushes a frame that owns `registers` and whose original argument is `original`.
fn push_frame(vm: &mut Vm, registers: super::super::register_file::RegisterFile, original: Value) {
    vm.frames.push(Box::new(super::super::Frame {
        context: super::super::activation::CallOrigin::Internal,
        reflected_parameters: 0,
        original_arguments: vec![original],
        program: super::super::program_store::ProgramId::MAIN,
        function: 0,
        pc: 0,
        pc_is_resume: true,
        source_field: None,
        binding_site_pc: None,
        env: Value::NULL,
        this: Value::UNDEFINED,
        locals: vec![],
        dynamic_bindings: vec![],
        captured: false,
        registers,
        initialized_registers: 65,
        capture_cache: super::super::CaptureCache::default(),
        active_iterators: vec![],
        with_objects: Vec::new(),
        with_base: 0,
        fixed_this: false,
        region_base: Default::default(),
    }));
}

#[test]
fn untaken_closure_branch_does_not_allocate_environments() {
    const CALLS: usize = 1_000;
    fn environments(
        body: &str,
        make: bool,
        compile: fn(
            &str,
            &str,
        )
            -> Result<quench_runtime::ResidualProgram, Vec<quench_runtime::Diagnostic>>,
    ) -> usize {
        let source = format!(
            "function maybe(make) {{ var value = 1; {body} return value; }} \
             var i = 0; while (i < {CALLS}) {{ maybe({make}); i = i + 1; }}"
        );
        let program = compile(&source, "lazy-env.js").unwrap();
        let mut vm = Vm::new(TestHost::default());
        vm.initialize(&program).unwrap();
        vm.heap.retain_allocations_for_test();
        let baseline = vm.heap.environment_count_for_test();
        let root = vm.closure(&program, 0, Value::NULL).unwrap();
        let globals = vm.realm.globals;
        vm.call_value(&program, root, globals, &[]).unwrap();
        assert_eq!(vm.heap.stats().1, 0, "census must retain every allocation");
        vm.heap.environment_count_for_test() - baseline
    }

    for compile in [Engine::specialize, Engine::specialize_unspecialized] {
        let no_closure = environments("", false, compile);
        let closure_branch = "if (make) return function() { return value; };";
        let untaken = environments(closure_branch, false, compile);
        let taken = environments(closure_branch, true, compile);
        assert_eq!(untaken, no_closure, "untaken closure adds environments");
        assert_eq!(taken - untaken, CALLS, "one environment per taken closure");
    }
}

#[test]
fn pooled_frame_registers_are_reset_when_their_length_is_reused() {
    let mut frame = pooled_test_frame();

    frame.prepare_registers(1, quench_runtime::bytecode::InitialRegister::Undefined);
    assert_eq!(frame.registers, [Value::UNDEFINED]);

    frame.registers[0] = Value::heap(13);
    frame.prepare_registers(3, quench_runtime::bytecode::InitialRegister::Undefined);
    assert_eq!(
        frame.registers,
        [Value::UNDEFINED, Value::UNDEFINED, Value::UNDEFINED]
    );
    frame.registers[1] = Value::heap(13);
    frame.prepare_registers(2, quench_runtime::bytecode::InitialRegister::I32Zero);
    assert_eq!(frame.registers, [Value::integer(0), Value::integer(0)]);
    assert_eq!(frame.original_arguments, [Value::heap(14)]);
    frame.context = super::super::activation::CallOrigin::Function(Value::heap(15));
    let mut recycled = frame;
    Vm::recycle_frame(&mut recycled);
    assert_eq!(
        recycled.context,
        super::super::activation::CallOrigin::Internal
    );
    assert!(recycled.original_arguments.is_empty());
    assert!(recycled.with_objects.is_empty());
}

fn pooled_test_frame() -> super::super::Frame {
    super::super::Frame {
        context: super::super::activation::CallOrigin::Internal,
        reflected_parameters: 0,
        original_arguments: vec![Value::heap(14)],
        program: super::super::program_store::ProgramId::MAIN,
        function: 0,
        pc: 0,
        pc_is_resume: true,
        source_field: None,
        binding_site_pc: None,
        env: Value::NULL,
        this: Value::UNDEFINED,
        locals: vec![],
        dynamic_bindings: vec![],
        captured: false,
        registers: super::super::register_file::RegisterFile::from_registers(&[
            Value::heap(11),
            Value::heap(12),
        ]),
        initialized_registers: 0,
        capture_cache: super::super::CaptureCache::default(),
        active_iterators: vec![],
        with_objects: vec![Value::heap(16)],
        with_base: 0,
        fixed_this: false,
        region_base: Default::default(),
    }
}

#[test]
fn wasm_retirement_invalidates_register_reuse_after_shrinking() {
    let mut vm = Vm::new(TestHost::default());
    let mut frame = Box::new(super::super::Frame::empty(
        super::super::program_store::ProgramId::MAIN,
        0,
        Default::default(),
    ));
    frame.prepare_registers(u16::MAX, quench_runtime::bytecode::InitialRegister::I32Zero);
    let prior_capacity = frame.registers.capacity();
    let callee = vm.push_frame(frame);
    vm.retire_wasm_frame(callee);
    let mut frame = vm.pooled_frame();
    assert!(frame.registers.capacity() < prior_capacity);
    assert_eq!(frame.initialized_registers, 0);

    // Exercise register preparation only: a mapped JS activation must grow and
    // initialize the retired buffer, rather than set its length past capacity.
    let mut program =
        Engine::specialize("function identity(x) { return x; }", "retired-frame.js").unwrap();
    program.compile_released();
    let function = &mut program.functions[1];
    function.registers = u16::MAX;
    function.register_roots = quench_runtime::bytecode::RegisterRoots::new(true);
    frame.prepare_registers_for(function);
    assert_eq!(frame.registers.len(), usize::from(u16::MAX));
    assert!(frame.registers.capacity() >= frame.registers.len());
    assert!(
        frame
            .registers
            .iter()
            .all(|value| *value == Value::UNDEFINED)
    );
}

/// A function the tier claims stays a frameless lane target: its activations start at the
/// tier prologue (the tier prologue row (`PrologueFrame::tier_prologue`)), which enters the compiled body and completes the
/// activation at its `Return`.
#[test]
#[cfg(not(quench_profiled))]
fn js_jit_enters_compiled_callees_from_frameless_lane_activations() {
    let program = frameless_entry_program();
    let add = function_named(&program, "add");
    for lane_methods in [false, true] {
        let mut vm = Vm::new(TestHost::default());
        if lane_methods {
            vm.programs.enable_js_lane_methods();
        }
        vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        vm.execute(&program).unwrap();
        assert_numeric_callee_entered(&vm, add, lane_methods);
        // A loop-free callee shorter than a native entry's overhead stays a frameless activation
        // (`JS_TIER_LANE_ENTRY_RECORDS`).
        let plus = function_named(&program, "plus");
        let native = match vm
            .programs
            .js_tier(super::super::program_store::ProgramId::MAIN, plus)
        {
            Some(super::super::program_store::JsTierState::Compiled(compiled)) => {
                compiled.native_entries()
            }
            _ => 0,
        };
        assert!(
            native < 500,
            "a short loop-free callee should run in the lane, got {native} native entries"
        );
    }
}

/// The index of the program's function named `name`.
fn function_named(program: &quench_runtime::ResidualProgram, name: &str) -> u32 {
    program
        .functions
        .iter()
        .position(|function| {
            function
                .header()
                .name
                .is_some_and(|atom| &program.atoms[atom.index()] == name)
        })
        .unwrap() as u32
}

fn frameless_entry_program() -> quench_runtime::ResidualProgram {
    Engine::compile(quench_runtime::ExecutionRequest::script(
        r#"
          function add(left, right) { let t = left + right; t = t * 1; t = t + 0; t = t * 1; t = t + 0; t = t * 1; t = t + 0; t = t * 1; t = t + 0; t = t * 1; t = t + 0; t = t * 1; t = t + 0; t = t * 1; t = t + 0; t = t * 1; t = t + 0; t = t * 1; t = t + 0; t = t * 1; t = t + 0; t = t * 1; t = t + 0; t = t * 1; t = t + 0; return t; }
          function plus(left, right) { return left + right; }
          function drive(count) {
            let sum = 0;
            for (let index = 0; index < count; index++) sum = plus(add(sum, index), 0);
            return sum;
          }
          for (let round = 0; round < 4; round++) {
            if (drive(200) !== 19900) throw Error('frameless tier result');
          }
        "#,
        "js-jit-frameless-entry.js",
    ))
    .unwrap()
}

fn assert_numeric_callee_entered(vm: &Vm, add: u32, lane_methods: bool) {
    // Lane units may inline `add` into `drive` instead of compiling its entry.
    if !lane_methods {
        let Some(super::super::program_store::JsTierState::Compiled(compiled)) = vm
            .programs
            .js_tier(super::super::program_store::ProgramId::MAIN, add)
        else {
            panic!("the numeric callee should be compiled");
        };
        assert!(
            compiled.native_entries() >= 500,
            "the lane's frameless calls should enter native code, got {}",
            compiled.native_entries()
        );
    }
}

/// A function the tier claims stays a frameless lane target: its activations start at the tier prologue (the tier
/// prologue row (`PrologueFrame::tier_prologue`)), and a lane caller continues after the callee returns.
#[cfg(not(quench_profiled))]
#[test]
fn lane_callers_continue_after_a_callee_returns() {
    assert_lane_matches_interpreter(
        r#"
      function callee(value) {
        try { return value + 1; }
        catch (error) { return 0; }
      }
      function caller(value) { return callee(value) + 2; }
      var result = 0;
      for (let index = 0; index < 48; index++) result = caller(index);
      if (result !== 50) throw Error('call result');
    "#,
        "js-jit-general-resume-pc.js",
        &["result"],
    );
}

/// The `source` text of `lane_framed_calls_and_returns_keep_frames_and_their_semantics`.
const LANE_FRAMED_CALLS_AND_RETURNS_KEEP_FRAMES_AND_THEIR_SEMANTICS_SOURCE: &str = r#"
      const out = [];
      function counter() { let n = 0; return { inc: () => ++n, get: () => n }; }
      function withArgs() { return arguments.length + ":" + [].join.call(arguments, "-"); }
      function sloppyThis() { return typeof this; }
      function strictThis() { "use strict"; return this === undefined ? "u" : typeof this; }
      function thrower(x) { const f = () => x; if (x > 1) throw new Error("boom" + f()); return f(); }
      function deep(n) { const g = () => n; return n === 0 ? g() : deep(n - 1) + g(); }
      function tail(n) { const h = () => n; if (n === 0) return h(); return tail(n - 1); }
      class K { constructor() { this.v = 1; } }
      function callsCtor() { try { return K(); } catch (e) { return e.constructor.name; } }
      function* gen() { yield 1; }
      async function af() { return 2; }
      function usesEval(s) { const local = 5; return eval(s); }
      function run() {
        const c = counter(); c.inc(); c.inc();
        for (let i = 0; i < 4; i++) {
          out.push(c.inc(), c.get(), withArgs(i, "a"), sloppyThis(), strictThis(), deep(3), tail(4), callsCtor());
          try { out.push(thrower(i)); } catch (e) { out.push(e.message); }
          out.push([...gen()].join(), typeof af(), usesEval("local + 1"));
          const o = { m() { const x = () => this; return x() === o; } }; out.push(o.m());
          const err = (() => { try { null.x; } catch (e) { return e.constructor.name; } })(); out.push(err);
        }
      }
      run();
      print(out.join(","));
    "#;

#[test]
fn lane_framed_calls_and_returns_keep_frames_and_their_semantics() {
    // Calls of functions that need a frame are pushed and returned from the lane: closures,
    // `arguments`, `this` modes, throws, recursion, tail returns, generators, async functions
    // and `eval` keep the general loop's results.
    let source = LANE_FRAMED_CALLS_AND_RETURNS_KEEP_FRAMES_AND_THEIR_SEMANTICS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-framed-calls.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            "3,3,2:0-a,object,u,6,0,TypeError,0,1,object,6,true,TypeError,4,4,2:1-a,object,u,6,0,TypeError,1,1,object,6,true,TypeError,5,5,2:2-a,object,u,6,0,TypeError,boom2,1,object,6,true,TypeError,6,6,2:3-a,object,u,6,0,TypeError,boom3,1,object,6,true,TypeError"
        ]
    );
}

#[test]
fn catch_bindings_live_in_registers_and_keep_their_thrown_values() {
    // A catch binding read only by its block moves into a register: the wrapper calls no
    // frame of its own, and each catch still sees the value its own throw made.
    let source = r#"
      function wrap(layer, path) { try { return layer.match(path); } catch (err) { return err; } }
      const ok = { match(path) { return 'ok:' + path; } };
      const bad = { match(path) { throw new Error('bad:' + path); } };
      const seen = [];
      for (let i = 0; i < 3; i++) {
        seen.push(wrap(ok, i));
        seen.push(wrap(bad, i).message);
      }
      print(seen.join(','));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "catch-register.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["ok:0,bad:0,ok:1,bad:1,ok:2,bad:2"]
    );
    let wrap = program.function(1);
    assert!(wrap.handlers.iter().all(|handler| matches!(
        handler.slot,
        Some(quench_runtime::bytecode::ThrownValueSlot::Register(_))
    )));
    assert!(wrap.call_plan(&program).registers_only);
}

#[test]
fn promoted_var_locals_read_undefined_before_their_first_store() {
    // A frame's registers start stale from its pool, so a `var` promoted to a register that
    // a read reaches before any store must still read undefined on every call.
    let source = r#"
      function H(m) { this.message = m; }
      function f() { var err; var msg; msg = arguments[1]; if (!err) { err = new H(msg); } return err; }
      const first = f(404, 'config');
      const second = f(404, 'again');
      print([first.message, second.message, first !== second].join(','));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "promoted-var-entry.js").unwrap())
        .unwrap();
    assert_eq!(output.borrow().as_slice(), ["config,again,true"]);
}

#[test]
fn lane_activations_made_frames_by_a_native_call_read_their_own_registers() {
    // A frameless activation that calls a native becomes a VM frame, in which the lane goes
    // on: the general steps it then runs in place (computed keys, spreads, object literals)
    // read and write that frame's registers, not its caller's.
    let source = r#"
      function ensure(obj, tag) {
        for (var i = 0, keys = Object.keys(obj); i < keys.length; i++) {
          var key = keys[i];
          var fns = obj[key];
          if (typeof fns === 'function') obj[key] = { enter: fns, [tag + i]: [i, ...keys] };
        }
        return obj;
      }
      function visit(n) {
        var out = [], a = 'a', b = 1.5, c = null;
        for (var j = 0; j < n; j++) {
          var visitor = ensure({ x() {}, y: { enter: j } }, 'k');
          out.push(typeof visitor.x.enter + visitor.x.k0.join('|') + visitor.y.enter + a + b + c);
        }
        return out.join(',');
      }
      print(visit(3));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-materialized-registers.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        ["function0|x|y0a1.5null,function0|x|y1a1.5null,function0|x|y2a1.5null"]
    );
}

#[test]
fn lane_raised_errors_unwind_through_callees_of_other_programs() {
    // A lane step that throws in a callee of another program, pushed in the loop, unwinds to
    // its caller's handler, which the caller's own program locates.
    let source = r#"
      function a() {} function b() {} function c() {} function d() {} function e() {}
      const other = new Function('xs', 'let n = 0; for (let i = 0; i < xs.length; i++) { n += [...xs[i]].length; } return n;');
      function run(xs) {
        try { return other(xs); } catch (error) { return error.constructor.name; }
      }
      const out = [];
      for (let k = 0; k < 4; k++) out.push(run([[1], [2, 3], k & 1 ? [4] : 5]));
      print(out.join());
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-raised-other-program.js").unwrap())
        .unwrap();
    assert_eq!(output.borrow().as_slice(), ["TypeError,4,TypeError,4"]);
}
