//! VM regressions: lane body calls.

use super::*;

/// The `source` text of `lane_body_returns_ssa_values_from_a_vm_owned_frame`.
const LANE_BODY_RETURNS_SSA_VALUES_FROM_A_VM_OWNED_FRAME_SOURCE: &str = r#"
        function sum(first, second, limit) {
            let total = 0;
            for (let index = 0; index < limit; index++) {
                first.value = first.value + 1;
                total += second.value;
            }
            return total;
        }
        const item = { value: 0 };
        for (let pass = 0; pass < 512; pass++) {
            const before = item.value;
            const result = sum(item, item, 40);
            if (result !== before * 40 + 820) throw 'stale SSA return';
        }
        globalThis.answer = item.value;
    "#;

#[test]
fn lane_body_returns_ssa_values_from_a_vm_owned_frame() {
    let source = LANE_BODY_RETURNS_SSA_VALUES_FROM_A_VM_OWNED_FRAME_SOURCE;
    let program = Engine::specialize(
        &format!("(function(){{{source}}})();"),
        "osr-frame-return.js",
    )
    .unwrap();
    for mode in [
        crate::ExecutionMode::Interpreted,
        crate::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.set_execution_mode(mode);
        vm.programs.enable_js_lane_methods();
        #[cfg(not(quench_profiled))]
        vm.programs.enable_js_jit_diagnostics();
        vm.execute(&program).unwrap();
        let answer = vm.intern_atom("answer");
        assert_eq!(
            vm.own_property(vm.realm.globals, answer),
            Some(Value::integer(20480))
        );
        #[cfg(not(quench_profiled))]
        if mode == crate::ExecutionMode::Compiled {
            assert_return_completes_in_lane_body(&vm);
        }
    }
}

/// Requires that the SSA return of function 2 completed in the lane body of `vm`.
#[cfg(not(quench_profiled))]
fn assert_return_completes_in_lane_body(vm: &Vm) {
    let view = vm
        .programs
        .views_in_lane(super::super::program_store::ProgramId::MAIN)
        .unwrap()
        .get(2)
        .and_then(super::super::program_store::derived_lane_view)
        .unwrap();
    let report = view
        .tier()
        .body_stats
        .report(0, view.body_state_in_lane(), &|_, _| None)
        .expect("the return must run in the lane body");
    assert!(
        !report.contains("\"completed\":0,"),
        "SSA returns must complete: {report}"
    );
}

#[test]
fn lane_calls_passing_extra_values_keep_them_only_for_legacy_reflection() {
    // A lane call passing more values than its callee's parameters keeps them for a sloppy
    // callee, whose `f.arguments` and caller's `arguments` read them, and passes a strict
    // function, an arrow or a method its parameters alone (`drops_extra_arguments`).
    let source = r#"
      function sloppy(a) { return sloppy.arguments.length + ":" + Array.prototype.join.call(sloppy.arguments, ","); }
      function viaCaller(a) { return inner(); }
      function inner() { return Array.prototype.join.call(inner.caller.arguments, ","); }
      function strict(a, b) { "use strict"; return a + b; }
      const arrow = (a) => a * 2;
      const object = { method(a) { return a + 1; } };
      function run() {
        let out = "";
        let sum = 0;
        for (let i = 0; i < 2000; i++) {
          out = sloppy(i, 2, 3) + "|" + viaCaller(i, 5, 6);
          sum += strict(i, 1, 2, 3) + arrow(i, 9, 9) + object.method(i, 8);
        }
        return out + "|" + sum;
      }
      print(run());
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    let program = Engine::specialize(source, "lane-extra-values.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["3:1999,2,3|1999,5,6|8000000"]);
}

#[test]
#[cfg(not(quench_profiled))]
fn lane_calls_with_materialized_array_arguments_keep_their_result() {
    let padding = "padding = padding + 1;\n".repeat(80);
    let source = format!(
        "function add(left, right) {{ return left + right; }}\
         function drive() {{ let padding = 0; {padding}\
         const result = add(1, ...[padding]); return result + 1; }}\
         var total = 0; for (let index = 0; index < 12000; index++) total = drive();\
         if (total !== 82) throw Error('array call lost its result');"
    );
    assert_lane_matches_interpreter(&source, "js-jit-call-array.js", &["total"]);
}

const LANE_BODY_INLINE_STORING_SOURCE: &str = r#"(function () {
      function Counter(n) { this.n = n; this.total = 0; this.calls = 0; }
      let bias = 7, coercions = 0;
      function makeAdder(scale) {
        globalThis.changeScale = function (value) { scale = value; };
        return function (k) {
        this.calls = this.calls + 1;
        this.total = this.total + k * scale;
        if (this.total > 1000) { this.total = this.total - 1000; }
        return this.total;
      }; }
      Counter.prototype.add = makeAdder(1);
      Counter.prototype.step = function (k) {
        const t = this.add(k);
        return t + this.n + bias;
      };
      const COUNTERS = 6, ROUNDS = 4000, REPLACE_AT = 3000;
      const counters = [];
      for (let i = 0; i < COUNTERS; i++) counters.push(new Counter(i));
      let sum = 0;
      for (let round = 0; round < ROUNDS; round++) {
        for (const c of counters) sum = (sum + c.step(round & 31)) % 1000003;
        if (round === 1500) counters[2].total = "x";
        if (round === 1501) counters[2].total = 0;
        if (round === 1700) changeScale({ valueOf() { coercions++; return 1; } });
        if (round === 1701) changeScale(1);
        if (round === 2200) counters[3].total = 0.25;
        if (round === 2201) counters[3].total = 0;
        if (round === REPLACE_AT) { Counter.prototype.add = makeAdder(2); bias = 11; }
      }
      let calls = 0;
      for (const c of counters) calls += c.calls;
      if (calls !== COUNTERS * ROUNDS) throw Error('repeated or lost inlined store');
      if (coercions !== COUNTERS) throw Error('repeated or lost capture coercion');
      globalThis.answer = sum + calls;
      globalThis.totals = counters.map(c => c.total).join(',');
      globalThis.inlineCounter = counters[0];
      globalThis.inlineStep = Counter.prototype.step;
    })();"#;

#[test]
fn lane_bodies_inline_storing_callees_and_leave_inside_them_exactly() {
    // `step` calls `add`, which stores `this` fields: the call inlines into `step`'s lane
    // body. A string total makes `add` leave inside it, a double makes its int path
    // leave, and swapping `add` makes the call's guard leave at the call itself. The callee
    // captures its scale in an environment distinct from the caller's mutable bias.
    let source = LANE_BODY_INLINE_STORING_SOURCE;
    let program = Engine::specialize(source, "lane-inline.js").unwrap();
    let mut answers = Vec::new();
    for mode in [
        crate::ExecutionMode::Interpreted,
        crate::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.programs.enable_js_lane_methods();
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        let global = vm.realm.globals;
        let atom = vm.intern_atom("answer");
        let answer = vm.own_property(global, atom).map(Value::to_bits);
        let atom = vm.intern_atom("totals");
        let totals = vm
            .own_property(global, atom)
            .and_then(|value| vm.heap.string(value))
            .map(ToString::to_string);
        answers.push((answer, totals));
        let caller = vm.intern_atom("inlineStep");
        let caller = vm.own_property(global, caller).unwrap();
        let callee = vm.intern_atom("inlineCounter");
        let receiver = vm.own_property(global, callee).unwrap();
        let callee = vm.intern_atom("add");
        let callee = vm.get_property(&program, receiver, callee).unwrap();
        let crate::heap::FunctionKind::User(_, caller_id) = vm.heap.function(caller).unwrap().kind
        else {
            panic!("script caller")
        };
        let crate::heap::FunctionKind::User(_, callee_id) = vm.heap.function(callee).unwrap().kind
        else {
            panic!("script callee")
        };
        let body = program.function(caller_id as usize);
        let mut targets = vec![None; body.code.len()];
        let call = body
            .instructions()
            .position(|instruction| instruction.op() == crate::bytecode::Op::Call)
            .unwrap();
        targets[call] = Some(crate::vm::engine_types::CallTarget {
            callee: crate::vm::engine_types::CalleeBinding::Identity(callee),
            function: callee_id,
        });
        let callee_captures = vm.callee_capture_slots(callee);
        let method = vm
            .compile_lane_method(
                &program,
                caller_id,
                &|function, pc| {
                    if function == caller_id {
                        targets
                            .get(pc as usize)
                            .copied()
                            .flatten()
                            .into_iter()
                            .collect()
                    } else {
                        Vec::new()
                    }
                },
                &|_| callee_captures,
                Vec::new(),
                &[],
            )
            .expect("closure capture unit compiles");
        assert_eq!(
            method.inlined.len(),
            1,
            "callee captures must not retain a guest call"
        );
        let total = vm.intern_atom("total");
        let calls = vm.intern_atom("calls");
        let before_total = vm
            .own_property(receiver, total)
            .unwrap()
            .as_number()
            .unwrap();
        let before_calls = vm
            .own_property(receiver, calls)
            .unwrap()
            .as_number()
            .unwrap();
        let expected_total = before_total + 3.0 * 2.0;
        let expected_total = if expected_total > 1000.0 {
            expected_total - 1000.0
        } else {
            expected_total
        };
        let env = vm.heap.function(caller).unwrap().env;
        let (slots, _) = vm.environment_capture_slots(env, false, 0).unwrap();
        let slots = slots.dense_storage().unwrap();
        let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
        let parameter = body
            .parameter_registers
            .or_else(|| body.promoted_register(0))
            .unwrap();
        registers[usize::from(parameter)] = Value::number(3.0);
        let instructions: Vec<_> = body.instructions().collect();
        let exit = vm.run_lane_method(
            &method,
            false,
            super::super::program_store::ProgramId::MAIN,
            &program,
            registers.as_mut_ptr(),
            receiver,
            slots,
            std::ptr::null_mut(),
        );
        let pc = exit
            .settled(&mut registers, &instructions)
            .unwrap_or_else(|| panic!("inlined closure reaches caller return, not {exit:?}"));
        let terminal = body.instructions().nth(pc).unwrap();
        assert_eq!(terminal.op(), crate::bytecode::Op::Return);
        assert_eq!(
            registers[usize::from(terminal.register_a())],
            Value::number(expected_total + 11.0)
        );
        assert_eq!(
            vm.own_property(receiver, total),
            Some(Value::number(expected_total))
        );
        assert_eq!(
            vm.own_property(receiver, calls),
            Some(Value::number(before_calls + 1.0))
        );
        if mode == crate::ExecutionMode::Compiled
            && crate::vm::tier_policy::tier_may_run(vm.memory_policy(), crate::jit_mode::Tier::ANY)
        {
            assert!(
                vm.tier_events().count(Event::Inlined) > 0,
                "the storing callee runs inlined in its caller's lane body"
            );
        }
    }
    assert!(answers[0].0.is_some() && answers[0].1.is_some());
    assert_eq!(answers[0], answers[1]);
}

/// The program source of `lane_bodies_match_the_interpreter_across_exits_and_accumulator_resumes`.
const LANE_BODIES_MATCH_THE_INTERPRETER_ACROSS_EXITS_AND_ACCUMULATOR_RESUMES_SOURCE: &str = r#"(function () {
      const HELD = 4, SUSPENDED = 2, LIMIT = 3, SCALE = 7;
      function Task(id) { this.id = id; this.state = 0; this.count = 0; this.label = "t" + id; this.next = null; this.sum = 0; }
      Task.prototype.release = function () { this.state = this.state & ~HELD; return this.state; };
      Task.prototype.step = function (n) {
        this.count++;
        this.sum = this.sum + n * SCALE;
        if ((this.state & HELD) != 0 || this.state == SUSPENDED) { this.sum = this.sum - 1; }
        if (this.count < LIMIT) { this.state = this.state | HELD; return this.sum + this.count; }
        this.count = 0;
        this.state = this.state & ~HELD;
        this.sum = (this.sum + this.state + this.id) & 65535;
        return this.sum;
      };
      Task.prototype.walk = function (k) {
        let n = k;
        for (let t = this; t !== null; t = t.next) { n += t.id; n = n & 1023; }
        this.sum = this.sum + n;
        this.count = this.count + 0;
        return n + this.state + this.id + this.count;
      };
      Task.prototype.spin = function (k) {
        let a = k, b = 0;
        for (let i = 0; i < 5; i++) { b = (b + i) | 0; a++; }
        return a + b + this.id;
      };
      let head = null;
      for (let i = 0; i < 8; i++) { const t = new Task(i); t.next = head; head = t; }
      let total = 0;
      for (let round = 0; round < 3000; round++) {
        for (let t = head; t !== null; t = t.next) {
          total = (total + t.step(round & 15)) & 1048575;
          if (round % 50 === 0) total = (total + t.walk(round)) & 1048575;
          total = (total + t.spin(round % 7 === 0 ? 0.5 : round & 7)) % 1048575;
          if (round === 1500) t.state = "odd";
          if (round === 1501) t.state = 0;
          if (round === 2000) t.sum = 0.5;
        }
      }
      globalThis.answer = total;
    })();"#;

/// Lane bodies (`compiled/lane_region.rs`) run declined call-free methods on their lane
/// activations' registers and leave at exact PCs: at unsupported records, at failed guards
/// and at records that read the carried accumulator. Every result must equal the interpreter's.
#[test]
fn lane_bodies_match_the_interpreter_across_exits_and_accumulator_resumes() {
    let source = LANE_BODIES_MATCH_THE_INTERPRETER_ACROSS_EXITS_AND_ACCUMULATOR_RESUMES_SOURCE;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert!(run.outcome.answer.is_some());
    assert!(
        run.events.count(Event::Published) > 0,
        "a declined method runs as a lane body"
    );
}

/// Lane bodies call the callees they do not inline natively (`dispatch_fast::body_call_helper`):
/// a callee that completes in its own body returns its value to the caller's native code; one
/// that leaves continues in the lane in its own activation; a callee with no body, a host
/// function or a throwing one leaves the caller at the call. Every result must equal the
/// interpreter's.
#[test]
fn lane_bodies_call_natively_and_match_the_interpreter_across_callee_exits() {
    let source = r#"(function () {
      const MASK = 65535, DEPTH = 3;
      function Node(id) { this.id = id; this.v = 0; this.next = null; this.tag = "n"; }
      Node.prototype.inner = function (k) { let a = 0; for (let i = 0; i < 3; i++) { a = (a + i + k) | 0; } this.v = (this.v + a) & MASK; return a; };
      Node.prototype.outer = function (k) {
        let r = this.inner(k) + this.inner(k + 1);
        if (k === 13) { this.tag = this.tag + k; }
        return (r + this.v) & MASK;
      };
      Node.prototype.deep = function (d) { if (d === 0) return this.id; return (this.deep(d - 1) + d) & MASK; };
      Node.prototype.risky = function (k) { if (k === 99) throw new Error("x" + k); return k + this.id; };
      let shared = 0;
      Node.prototype.bump = function (k) { for (let i = 0; i < 2; i++) { shared = (shared + k + i) & MASK; } return shared; };
      Node.prototype.reads = function (k) { const before = shared; const r = this.bump(k); return (before + shared + r) & MASK; };
      Node.prototype.tail = function (k) { const j = (k + this.id) & 7; if (j === 3) { return this.deep(1); } return this.outer(j); };
      Node.prototype.chain = function () { return this.next === null ? this.id : this.next.v & 15; };
      Node.prototype.grow = function (k) { if (k === 40 && this.extra === undefined) { this.extra = k; } return 1; };
      Node.prototype.copy = function (k) {
        this.v = (this.v + 1) & MASK;
        this.grow(k);
        this.v = (this.v + 2) & MASK;
        this.mirror = this.next === null ? 0 : this.next.v;
        if (this.next !== null) { this.peer = this.next.next; }
        return this.v + (this.mirror & 3);
      };
      Node.prototype.top = function (k) {
        let s = this.outer(k);
        s = (s + this.deep(DEPTH)) & MASK;
        s = (s + Math.max(k, this.id)) & MASK;
        s = (s + this.reads(k)) & MASK;
        s = (s + this.tail(k) + this.chain()) & MASK;
        s = (s + this.copy(k)) & MASK;
        try { s = (s + this.risky(k)) & MASK; } catch (e) { s = s + 1; }
        this.v = (this.v + s) & MASK;
        return s;
      };
      let head = null;
      for (let i = 0; i < 6; i++) { const n = new Node(i); n.next = head; head = n; }
      let total = 0;
      for (let round = 0; round < 2000; round++) {
        for (let n = head; n !== null; n = n.next) {
          total = (total + n.top(round % 101)) & 1048575;
          if (round === 1200) n.v = 0.25;
        }
      }
      globalThis.answer = total + head.tag.length;
    })();"#;
    let run = assert_tier_agrees(source, Tier::Full, Expect::ENGAGED);
    assert!(run.outcome.answer.is_some());
}

/// Lane bodies call through every form of a call record (`dispatch_fast::BodyCall`): a method site
/// (`this.add(z, x)`, whose receiver is `this`, and `cell.add(...)`'s register) whose argument
/// registers are the site's own list, not a window, in an order no window has, and a call whose
/// arguments are consecutive. Every result must equal the interpreter's, and no run may leave its
/// body at a method call.
#[test]
fn lane_bodies_call_method_sites_with_listed_arguments_like_the_interpreter() {
    let program =
        Engine::specialize(LANE_METHOD_SITES_SOURCE, "lane-body-method-sites.js").unwrap();
    #[cfg(not(quench_profiled))]
    let drive = program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == "drive")
        })
        .unwrap();
    let mut answers = Vec::new();
    for mode in [
        crate::ExecutionMode::Interpreted,
        crate::ExecutionMode::Compiled,
    ] {
        let mut vm = Vm::new(TestHost::default());
        vm.programs.enable_js_lane_methods();
        #[cfg(not(quench_profiled))]
        vm.programs.enable_js_jit_diagnostics();
        vm.set_execution_mode(mode);
        vm.execute(&program).unwrap();
        let global = vm.realm.globals;
        let atom = vm.intern_atom("answer");
        answers.push(vm.own_property(global, atom).and_then(Value::as_number));
        if mode == crate::ExecutionMode::Compiled
            && crate::vm::tier_policy::tier_may_run(vm.memory_policy(), crate::jit_mode::Tier::ANY)
        {
            assert!(
                vm.tier_events().count(Event::Published) > 0,
                "a method making method calls runs as a lane body"
            );
            #[cfg(not(quench_profiled))]
            assert_drive_leaves_no_method_call(&vm, &program, drive);
        }
    }
    assert!(answers[0].is_some());
    assert_eq!(answers[0], answers[1]);
}
