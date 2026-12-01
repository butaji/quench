//! Lane number relation tests: typed lane numbers.

use super::*;

/// A function of a fixture compiled as a lane method, with the facts its runs read.
struct TypedEntry<'a> {
    program: &'a crate::ResidualProgram,
    body: &'a crate::bytecode::Function,
    instructions: Vec<crate::bytecode::WideInstruction>,
    method: crate::vm::engine_types::LaneMethod,
}

impl<'a> TypedEntry<'a> {
    fn compile(vm: &mut Vm, program: &'a crate::ResidualProgram, id: usize, expect: &str) -> Self {
        let body = program.function(id);
        let instructions: Vec<_> = body.instructions().collect();
        let method = vm
            .compile_lane_method(
                program,
                id as u32,
                &|_, _| Vec::new(),
                &|_| (0, 0),
                Vec::new(),
                &[],
            )
            .expect(expect);
        Self {
            program,
            body,
            instructions,
            method,
        }
    }

    /// Enters the compiled body on `receiver` with `registers` as its frame.
    fn run(
        &self,
        vm: &mut Vm,
        registers: &mut Vec<Value>,
        receiver: Value,
    ) -> crate::vm::engine_types::LaneExit {
        vm.run_lane_method(
            &self.method,
            false,
            crate::vm::program_store::ProgramId::MAIN,
            self.program,
            registers.as_mut_ptr(),
            receiver,
            std::ptr::null(),
            std::ptr::null_mut(),
        )
    }
}

/// The TypeScript form of the typed-number fixture: each function gets its parameter types.
fn typed_numbers_typescript(source: &str) -> String {
    source
        .replace(
            "function accumulate(input, count)",
            "function accumulate(input: number, count: number): number",
        )
        .replace(
            "function scratch(input)",
            "function scratch(input: number): number",
        )
        .replace(
            "function mixed(input, flag)",
            "function mixed(input: number, flag: boolean): number | boolean",
        )
        .replace(
            "function preserve(input, flag)",
            "function preserve(input: number, flag: boolean): number",
        )
        .replace(
            "function floatingBranch(input)",
            "function floatingBranch(input: number): number",
        )
}

#[test]
#[cfg(not(quench_profiled))]
fn typed_lane_numbers_keep_native_views_and_exact_recovery() {
    let source = include_str!("../../../../tests/fixtures/typed-lane-numbers.js");
    let typescript = typed_numbers_typescript(source);
    for program in [
        Engine::specialize(source, "typed-lane-numbers.js"),
        Engine::specialize_typescript(&typescript, "typed-lane-numbers.ts"),
    ] {
        let program = program.unwrap();
        let mut vm = Vm::new(TestHost::default());
        vm.execute(&program).unwrap();
        for name in [
            "accumulate",
            "scratch",
            "mixed",
            "preserve",
            "floatingBranch",
        ] {
            check_typed_function(&mut vm, &program, name);
        }
    }
}

/// `name` runs over every input and count, and `accumulate` also over its loop bound.
#[cfg(not(quench_profiled))]
fn check_typed_function(vm: &mut Vm, program: &crate::ResidualProgram, name: &str) {
    let id = function_named(program, name);
    let entry = TypedEntry::compile(vm, program, id, "typed lane method");
    let atom = vm.intern_atom(name);
    let function = vm.own_property(vm.realm.globals, atom).unwrap();
    check_typed_inputs(vm, &entry, name, function);
    if name == "accumulate" {
        check_accumulate_bounds(vm, &entry, function);
    }
}

/// The inputs every typed function runs over, including the float and integer edges.
fn typed_inputs() -> [f64; 8] {
    [
        0.0,
        -0.0,
        0.5,
        f64::from(i32::MIN),
        f64::from(i32::MAX),
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ]
}

/// Each input and count runs through the lane body and returns what the interpreter returns.
#[cfg(not(quench_profiled))]
fn check_typed_inputs(vm: &mut Vm, entry: &TypedEntry, name: &str, function: Value) {
    use crate::bytecode::Op;
    let instructions = &entry.instructions;
    for input in typed_inputs() {
        for count in [0, 1, 7] {
            let arguments = [Value::number(input), Value::integer(count)];
            let expected = vm
                .call_value(entry.program, function, Value::UNDEFINED, &arguments)
                .unwrap();
            let mut registers = vec![Value::UNDEFINED; usize::from(entry.body.registers)];
            registers[..arguments.len()].copy_from_slice(&arguments);
            let pc = entry
                .run(vm, &mut registers, Value::UNDEFINED)
                .settled(&mut registers, instructions)
                .expect("caller exit");
            let instruction = instructions[pc];
            assert_eq!(
                instruction.op(),
                Op::Return,
                "{name}({input}, {count}) exited at {pc}"
            );
            let actual = registers[usize::from(instruction.register_a())];
            assert_eq!(
                actual.to_bits(),
                expected.to_bits(),
                "{name}({input}, {count})"
            );
        }
    }
}

/// `accumulate` leaves before coercing a non-Number bound, and coerces the bound once per JS
/// comparison; the nullish-coercing inputs leave before numeric effects.
#[cfg(not(quench_profiled))]
fn check_accumulate_bounds(vm: &mut Vm, entry: &TypedEntry, function: Value) {
    let atom = vm.intern_atom("counting");
    let counting = vm.own_property(vm.realm.globals, atom).unwrap();
    let mut registers = vec![Value::UNDEFINED; usize::from(entry.body.registers)];
    registers[0] = Value::number(0.5);
    registers[1] = counting;
    let pc = entry
        .run(vm, &mut registers, Value::UNDEFINED)
        .caller_pc()
        .expect("caller exit");
    assert_eq!(pc, 0, "a non-Number bound leaves before any coercion");
    let atom = vm.intern_atom("countCoercions");
    assert_eq!(
        vm.own_property(vm.realm.globals, atom),
        Some(Value::integer(0))
    );
    assert_eq!(
        vm.call_value(
            entry.program,
            function,
            Value::UNDEFINED,
            &[Value::number(0.5), counting]
        )
        .unwrap(),
        Value::number(0.890625)
    );
    assert_eq!(
        vm.own_property(vm.realm.globals, atom),
        Some(Value::integer(3)),
        "loop-bound coercion remains once per JS comparison"
    );
    for input_name in ["textInput", "bigInput", "coercing"] {
        check_coerced_input(vm, entry, function, input_name);
    }
}

/// Enters the body with `input` as its first parameter and 1 as its second.
#[cfg(not(quench_profiled))]
fn run_with_input(vm: &mut Vm, entry: &TypedEntry, input: Value) -> (usize, Vec<Value>) {
    let mut registers = vec![Value::UNDEFINED; usize::from(entry.body.registers)];
    registers[0] = input;
    registers[1] = Value::integer(1);
    let pc = entry
        .run(vm, &mut registers, Value::UNDEFINED)
        .caller_pc()
        .expect("caller exit");
    (pc, registers)
}

/// `input_name` leaves the lane body before numeric effects, and the call's own result follows
/// its coercion (an error for a BigInt, a value for an object with `valueOf`).
#[cfg(not(quench_profiled))]
fn check_coerced_input(vm: &mut Vm, entry: &TypedEntry, function: Value, input_name: &str) {
    use crate::bytecode::Op;
    let atom = vm.intern_atom(input_name);
    let input = vm.own_property(vm.realm.globals, atom).unwrap();
    let (pc, registers) = run_with_input(vm, entry, input);
    assert!(
        pc < entry.instructions.len() && entry.instructions[pc].op() != Op::Return,
        "{input_name} must leave before numeric effects"
    );
    assert_eq!(
        registers[0].to_bits(),
        input.to_bits(),
        "recover the original input"
    );
    let atom = vm.intern_atom("coercions");
    assert_eq!(
        vm.own_property(vm.realm.globals, atom),
        Some(Value::integer(0))
    );
    let result = vm.call_value(
        entry.program,
        function,
        Value::UNDEFINED,
        &[input, Value::integer(1)],
    );
    if input_name == "bigInput" {
        assert!(result.is_err());
    } else if input_name == "coercing" {
        assert_eq!(result.unwrap(), Value::number(3.9375));
        assert_eq!(
            vm.own_property(vm.realm.globals, atom),
            Some(Value::integer(1))
        );
    } else {
        assert!(result.unwrap().as_number().unwrap().is_nan());
    }
}

#[test]
#[cfg(not(quench_profiled))]
fn typed_lane_nullish_branches_share_semantics_without_number_guards() {
    let program = Engine::specialize(r#"
      function loose(value) { let result=0; if (value==null) result=1; return result; }
      function strictNull(value) { let result=0; if (value===null) result=1; return result; }
      function strictUndefined(value) { let result=0; if (value===(void 0)) result=1; return result; }
      function reversed(value) { let result=1; if ((void 0)!=value) result=0; return result; }
      globalThis.nullValue=null;
      globalThis.undefinedValue=undefined;
      globalThis.zeroValue=0;
      globalThis.nanValue=NaN;
      globalThis.booleanValue=false;
      globalThis.objectValue={ valueOf() { throw 'must not coerce'; } };
      globalThis.arrayValue=[];
      globalThis.stringValue='';
      globalThis.bigValue=1n;
      globalThis.functionValue=function(){};
      globalThis.symbolValue=Symbol('nullish');
      globalThis.htmlValue=$262.IsHTMLDDA;
    "#, "typed-lane-nullish.js").unwrap();
    let mut vm = Vm::new(TestHost::default().with_test262());
    vm.execute(&program).unwrap();
    for name in ["loose", "strictNull", "strictUndefined", "reversed"] {
        check_nullish_function(&mut vm, &program, name);
    }
}

/// `name` runs on every nullish-candidate global, and each result matches the interpreter.
#[cfg(not(quench_profiled))]
fn check_nullish_function(vm: &mut Vm, program: &crate::ResidualProgram, name: &str) {
    let id = function_named(program, name);
    let entry = TypedEntry::compile(vm, program, id, "nullish lane method");
    let atom = vm.intern_atom(name);
    let function = vm.own_property(vm.realm.globals, atom).unwrap();
    for value_name in [
        "nullValue",
        "undefinedValue",
        "zeroValue",
        "nanValue",
        "booleanValue",
        "objectValue",
        "arrayValue",
        "stringValue",
        "bigValue",
        "functionValue",
        "symbolValue",
        "htmlValue",
    ] {
        check_nullish_value(vm, &entry, name, function, value_name);
    }
}

/// Enters the body with `value` as its first parameter, and returns the settled exit pc and the
/// final registers.
#[cfg(not(quench_profiled))]
fn run_nullish_entry(vm: &mut Vm, entry: &TypedEntry, value: Value) -> (usize, Vec<Value>) {
    let mut registers = vec![Value::UNDEFINED; usize::from(entry.body.registers)];
    registers[0] = value;
    let pc = entry
        .run(vm, &mut registers, Value::UNDEFINED)
        .settled(&mut registers, &entry.instructions)
        .expect("caller exit");
    (pc, registers)
}

/// `name` on the global `value_name`: strict and non-legacy values return, while legacy heap
/// values leave for IsHTMLDDA recovery.
#[cfg(not(quench_profiled))]
fn check_nullish_value(
    vm: &mut Vm,
    entry: &TypedEntry,
    name: &str,
    function: Value,
    value_name: &str,
) {
    use crate::bytecode::Op;
    let instructions = &entry.instructions;
    let atom = vm.intern_atom(value_name);
    let value = vm.own_property(vm.realm.globals, atom).unwrap();
    let expected = vm
        .call_value(entry.program, function, Value::UNDEFINED, &[value])
        .unwrap();
    let (pc, registers) = run_nullish_entry(vm, entry, value);
    let instruction = instructions[pc];
    if name.starts_with("strict") || value.is_record() || value.heap_reference().is_none() {
        assert_eq!(
            instruction.op(),
            Op::Return,
            "{name}({value_name}) exited at {pc}: {instructions:?}"
        );
        assert_eq!(
            registers[usize::from(instruction.register_a())],
            expected,
            "{name}({value_name})"
        );
    } else {
        assert_eq!(
            instruction.op(),
            Op::JumpBinaryFalse,
            "legacy heap values need IsHTMLDDA recovery"
        );
        assert_eq!(registers[0].to_bits(), value.to_bits());
    }
}
