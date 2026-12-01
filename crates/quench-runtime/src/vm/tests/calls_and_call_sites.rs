//! VM regressions: calls and call sites.

use super::*;

#[test]
fn call_sites_test_each_target_their_link_names() {
    // One call site links the target cache entry of a plain callee, which dies; after the
    // collection, functions that need another entry (a kept `arguments`, values past their
    // parameters) can take its handle, and so its entry. Each call still makes the tests its
    // own target needs. Expected values are Node's (v26). It guards the plain call's tests;
    // the trunk crash it follows (JetStream typescript-lib) it does not reproduce itself.
    let source = r#"
      function site(f, v) { return f(v, 2); }
      function plain(i) { return function (x, y) { return x + y + i; }; }
      var out = 0;
      for (var round = 0; round < 40; round++) {
        var f = plain(round);
        for (var k = 0; k < 60; k++) out += site(f, k) - k - 2 - round;
        f = null;
        $262.gc();
        for (var j = 0; j < 30; j++) {
          var keeps = function () { return arguments.length * 100 + arguments[1]; };
          var fewer = function (x) { return x; };
          out += site(keeps, j) - 202;
          out += site(fewer, j) - j;
        }
      }
      print(String(out));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()).with_test262());
    let program = Engine::specialize(source, "call-link-reuse.js").unwrap();
    vm.execute(&program).unwrap();
    assert_eq!(output.borrow().as_slice(), ["0"]);
}

#[test]
fn super_inside_with_reads_the_home_object() {
    // A `with` object cannot shadow the compiler's binding of a method's home object.
    let source = "var o = { m() { with ({ x: 9 }) { return super.x + x + (() => super.x)(); } } };\n\
                  Object.setPrototypeOf(o, { x: 3 });\n\
                  var result = o.m();";
    let program = Engine::specialize(source, "super-inside-with.js").unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    let name = vm.intern_atom("result");
    let result = vm.own_property(vm.realm.globals, name).unwrap();
    assert_eq!(result.as_number(), Some(15.0));
}

#[test]
fn lane_forwarded_calls_run_callees_of_other_programs_in_their_program() {
    // `f.call(...)` and a bound call of a callee compiled as another program, made from a
    // lane function often enough that its cross-program target is cached: the callee reads
    // its own program's names, constants and field sites (`globalThis`, a defined property,
    // string keys), not the caller's.
    let source = r#"
      const loose = Function('return function(){ return this === globalThis ? "global" : typeof this; }')();
      const definer = Function('o', 'k', 'Object.defineProperty(o, k, { value: k.length, enumerable: true }); o[k + "x"] = "v"; return Object.keys(o).join("+");');
      function run(i) {
        const bound = loose.bind(null);
        return [bound(), loose.call(null), loose.call(i), definer.call(null, {}, 'key' + i)].join(",");
      }
      const out = [];
      for (let i = 0; i < 24; i++) out.push(run(i % 2));
      print(out.join("|"));
    "#;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "lane-cross-program-forwarded.js").unwrap())
        .unwrap();
    let expected = (0..24)
        .map(|i| format!("global,global,object,key{0}+key{0}x", i % 2))
        .collect::<Vec<_>>()
        .join("|");
    assert_eq!(output.borrow().as_slice(), [expected]);
}

/// The `source` text of `call_apply_and_reflect_apply_push_callees_of_other_programs`.
const CALL_APPLY_AND_REFLECT_APPLY_PUSH_CALLEES_OF_OTHER_PROGRAMS_SOURCE: &str = r#"
const out = [];
const other = new Function('a', 'b', '"use strict"; return [this === undefined ? "u" : typeof this, a, b, arguments.length].join(":");');
const sloppy = new Function('a', 'return [typeof this, a, arguments.length].join(":");');
const thrower = new Function('x', 'throw new RangeError("r" + x);');
const recur = new Function('n', 'return n <= 0 ? 0 : n + Reflect.apply(arguments.callee, null, [n - 1]);');
function local(a, b) { return [this && this.tag, a, b].join(":"); }
function run(i) {
  const o = { tag: 't' + i };
  out.push(other.call(o, i, 'x'), other.call(undefined, i), other.apply(o, [i, 'y']), other.apply(null),
    Reflect.apply(other, o, [i, 'z', 'extra']), sloppy.call(null, i), sloppy.apply(5, [i]),
    Reflect.apply(sloppy, 'str', []), local.call(o, i, 1), Reflect.apply(local, o, [i, 2]), recur(3));
  try { Reflect.apply(thrower, null, [i]); } catch (e) { out.push(e.name + e.message); }
  try { thrower.apply(null, [i]); } catch (e) { out.push(e.name + e.message); }
  try { Reflect.apply(other, null, undefined); } catch (e) { out.push(e.constructor.name); }
  try { Reflect.apply({}, null, []); } catch (e) { out.push(e.constructor.name); }
  out.push(Reflect.apply(other, o, { length: 2, 0: 'al', 1: 'b' }), other.apply(o, [, 'hole']));
  const getterList = [1, 2]; Object.defineProperty(getterList, 0, { get() { out.push('g'); return 'got'; } });
  out.push(Reflect.apply(other, o, getterList));
  const bound = other.bind(o, 'B'); out.push(bound(i), bound.call(null, 'c'), Reflect.apply(bound, null, ['d']));
  const args = (function () { return Reflect.apply(other, o, arguments); })('A1', 'A2'); out.push(args);
}
for (let i = 0; i < 3; i++) run(i);
// EventEmitter-like dispatch through ReflectApply from another program
const emit = new Function('handler', 'self', 'args', 'return Reflect.apply(handler, self, args);');
const seen = []; for (let i = 0; i < 3; i++) emit(function (a, b) { seen.push(this.n + a + b); }, { n: i }, ['-', i]);
out.push(seen.join());
print(JSON.stringify(out));
"#;

#[test]
fn call_apply_and_reflect_apply_push_callees_of_other_programs() {
    // `call`, `apply` and `Reflect.apply` of user functions compiled as other programs run
    // as in-loop frames in their program; receivers, argument lists, holes, getters on the
    // list, throws, bound targets and forwarded `arguments` keep the natives' results.
    let source = CALL_APPLY_AND_REFLECT_APPLY_PUSH_CALLEES_OF_OTHER_PROGRAMS_SOURCE;
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&Engine::specialize(source, "cross-program-applies.js").unwrap())
        .unwrap();
    assert_eq!(
        output.borrow().as_slice(),
        [
            r#"["object:0:x:2","u:0::1","object:0:y:2","object:::0","object:0:z:3","object:0:1","object:0:1","object::0","t0:0:1","t0:0:2",6,"RangeErrorr0","RangeErrorr0","TypeError","TypeError","object:al:b:2","object::hole:2","g","object:got:2:2","object:B:0:2","object:B:c:2","object:B:d:2","object:A1:A2:2","object:1:x:2","u:1::1","object:1:y:2","object:::0","object:1:z:3","object:1:1","object:1:1","object::0","t1:1:1","t1:1:2",6,"RangeErrorr1","RangeErrorr1","TypeError","TypeError","object:al:b:2","object::hole:2","g","object:got:2:2","object:B:1:2","object:B:c:2","object:B:d:2","object:A1:A2:2","object:2:x:2","u:2::1","object:2:y:2","object:::0","object:2:z:3","object:2:1","object:2:1","object::0","t2:2:1","t2:2:2",6,"RangeErrorr2","RangeErrorr2","TypeError","TypeError","object:al:b:2","object::hole:2","g","object:got:2:2","object:B:2:2","object:B:c:2","object:B:d:2","object:A1:A2:2","0-0,1-1,2-2"]"#
        ]
    );
}

#[test]
fn inlined_recovery_keeps_parameters_observable_through_legacy_arguments() {
    let program = Engine::specialize(r#"(function () {
      function add(k, unused) { k = k + 1; this.calls = this.calls + 1; return add.arguments; }
      function step(k) { k = k + 1; const a = this.add(k, 9); return a[0] + a[1] + step.arguments[0]; }
      globalThis.receiver = { calls: 0, add };
      globalThis.entry = step;
      let sum = 0;
      for (let i = 0; i < 2000; i++) sum += step.call(receiver, 1);
      globalThis.answer = sum;
    })();"#, "inline-legacy-recovery.js").unwrap();
    for mode in [
        crate::ExecutionMode::Interpreted,
        crate::ExecutionMode::Compiled,
    ] {
        check_legacy_recovery_in_mode(&program, mode);
    }
}

/// The inlined recovery of `step`'s call to `add`, run under `mode`.
fn check_legacy_recovery_in_mode(program: &crate::ResidualProgram, mode: crate::ExecutionMode) {
    let mut vm = Vm::new(TestHost::default());
    vm.programs.enable_js_lane_methods();
    vm.set_execution_mode(mode);
    vm.execute(program).unwrap();
    let atom = vm.intern_atom("answer");
    assert_eq!(
        vm.own_property(vm.realm.globals, atom),
        Some(Value::number(28000.0))
    );
    let atom = vm.intern_atom("receiver");
    let receiver = vm.own_property(vm.realm.globals, atom).unwrap();
    let atom = vm.intern_atom("entry");
    let caller = vm.own_property(vm.realm.globals, atom).unwrap();
    let atom = vm.intern_atom("add");
    let callee = vm.own_property(receiver, atom).unwrap();
    let crate::heap::FunctionKind::User(_, caller_id) = vm.heap.function(caller).unwrap().kind
    else {
        panic!("script caller")
    };
    let crate::heap::FunctionKind::User(_, callee_id) = vm.heap.function(callee).unwrap().kind
    else {
        panic!("script callee")
    };
    let method = compile_legacy_caller(&mut vm, program, caller_id, callee, callee_id);
    check_legacy_exit(
        &mut vm,
        program,
        &method,
        (receiver, caller, caller_id, callee_id),
    );
}

/// Compiles `caller_id` with its one `Call` site forwarding to `callee` as an identity target.
fn compile_legacy_caller(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    caller_id: u32,
    callee: Value,
    callee_id: u32,
) -> crate::vm::engine_types::LaneMethod {
    let body = program.function(caller_id as usize);
    let call = body
        .instructions()
        .position(|instruction| instruction.op() == crate::bytecode::Op::Call)
        .unwrap();
    let mut targets = vec![None; body.code.len()];
    targets[call] = Some(crate::vm::engine_types::CallTarget {
        callee: crate::vm::engine_types::CalleeBinding::Identity(callee),
        function: callee_id,
    });
    let callee_captures = vm.callee_capture_slots(callee);
    vm.compile_lane_method(
        program,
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
    .expect("legacy-observable inlined unit")
}

/// Checks the inlined exit into `add` and the parameter the callee recovers from the suspended
/// caller.
fn check_legacy_exit(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    method: &crate::vm::engine_types::LaneMethod,
    (receiver, caller, caller_id, callee_id): (Value, Value, u32, u32),
) {
    let callee_body = program.function(callee_id as usize);
    let (exit, registers, parameter) =
        run_legacy_caller(vm, program, method, (receiver, caller, caller_id));
    assert_eq!(
        registers[parameter],
        Value::number(6.0),
        "suspended caller retains its reflected parameter"
    );
    let crate::vm::engine_types::LaneExit::Inlined { frame, pc } = exit else {
        panic!("expected exact callee exit, got {exit:?}")
    };
    assert_eq!(frame, 0);
    assert_eq!(
        callee_body.instructions().nth(pc as usize).unwrap().op(),
        crate::bytecode::Op::GetField
    );
    let recovered = recover_callee_parameter(method, frame, callee_body);
    assert_eq!(
        recovered,
        Value::number(7.0),
        "recovery retains the changed reflected parameter"
    );
    let atom = vm.intern_atom("calls");
    assert_eq!(
        vm.own_property(receiver, atom),
        Some(Value::number(2001.0)),
        "store runs exactly once before recovery"
    );
}

/// Runs the compiled caller with its reflected parameter set to 5, and returns the exit, the
/// final registers and the index of the parameter register.
fn run_legacy_caller(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    method: &crate::vm::engine_types::LaneMethod,
    (receiver, caller, caller_id): (Value, Value, u32),
) -> (crate::vm::engine_types::LaneExit, Vec<Value>, usize) {
    let body = program.function(caller_id as usize);
    let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
    let parameter = body
        .parameter_registers
        .or_else(|| body.promoted_register(0))
        .unwrap();
    registers[usize::from(parameter)] = Value::number(5.0);
    let env = vm.heap.function(caller).unwrap().env;
    let (slots, _) = vm.environment_capture_slots(env, false, 0).unwrap();
    let slots = slots.dense_storage().unwrap();
    let exit = vm.run_lane_method(
        method,
        false,
        super::super::program_store::ProgramId::MAIN,
        program,
        registers.as_mut_ptr(),
        receiver,
        slots,
        std::ptr::null_mut(),
    );
    (exit, registers, usize::from(parameter))
}

/// The value of the callee's parameter register, read from the inlined frame `frame` of `method`.
fn recover_callee_parameter(
    method: &crate::vm::engine_types::LaneMethod,
    frame: usize,
    callee_body: &crate::bytecode::Function,
) -> Value {
    let parameter = callee_body
        .parameter_registers
        .or_else(|| callee_body.promoted_register(0))
        .unwrap();
    let mut recovered = Value::UNDEFINED;
    let scratch = usize::from(method.inlined[frame].base - method.caller_registers());
    Vm::scratch_in_lane(
        scratch,
        usize::from(callee_body.registers),
        |register, value| {
            if register == parameter {
                recovered = value;
            }
        },
    );
    recovered
}

/// The `source` text of `set_function_name_runs_the_staged_naming_row_from_the_site_it_recorded`.
const SET_FUNCTION_NAME_RUNS_THE_STAGED_NAMING_ROW_FROM_THE_SITE_IT_RECORDED_SOURCE: &str = r#"
     (function () {
      let out = [];
      for (let i = 0; i < 40; i++) {
        let f = function () {};
        let c = i % 8 === 0 ? class { static name() { return 1; } } : class {};
        out.push(f.name, typeof c.name);
      }
      let g = (() => 1);
      globalThis.answer = out.join() + '|' + g.name + '|' + Object.getOwnPropertyDescriptor(g, 'name').writable;
     })();
    "#;

#[test]
fn set_function_name_runs_the_staged_naming_row_from_the_site_it_recorded() {
    // The first closure a site names records the edge (its shape before and after, the name
    // slot); the later ones run `staged::naming`'s row, and a function that no longer holds the
    // empty name (a class with a static `name`) takes the general path and keeps its own.
    let source = SET_FUNCTION_NAME_RUNS_THE_STAGED_NAMING_ROW_FROM_THE_SITE_IT_RECORDED_SOURCE;
    let program = Engine::specialize(source, "function-name-row.js").unwrap();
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
        let answer = vm
            .own_property(global, atom)
            .and_then(|value| vm.heap.string(value).map(|text| text.to_string()));
        answers.push(answer);
    }
    assert!(
        answers[0]
            .as_deref()
            .is_some_and(|text| text.starts_with("f,function,f,string,f,string"))
    );
    assert!(
        answers[0]
            .as_deref()
            .is_some_and(|text| text.ends_with("|g|false"))
    );
    assert_eq!(answers[0], answers[1]);
}

#[test]
fn non_callable_call_sites_derive_from_source_at_the_first_error() {
    let source = "const o = { a: { b: 1 } };\n\
        function call() { try { o.a.b(); } catch (error) { print(error.message); } }\n\
        call(); call();\n\
        try { new o.a(); } catch (error) { print(error.message); }";
    let program = Engine::specialize(source, "call-sites.js").unwrap();
    assert!(
        program.source.as_ref().unwrap().call_sites.get().is_none(),
        "compilation parses no call sites"
    );
    let output = Rc::new(RefCell::new(Vec::new()));
    let mut vm = Vm::new(TestHost::writing_to(output.clone()));
    vm.execute(&program).unwrap();
    assert_eq!(
        *output.borrow(),
        [
            "o.a.b is not a function",
            "o.a.b is not a function",
            "o.a is not a constructor",
        ]
    );
}
