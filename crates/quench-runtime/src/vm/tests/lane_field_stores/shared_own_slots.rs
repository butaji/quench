//! Lane field store tests: shared own slots.

use super::*;

#[test]
#[cfg(not(quench_profiled))]
fn lane_bodies_leave_before_a_store_changes_property_storage() {
    let program = Engine::specialize(
        r#"
      function put(value) {
        this.value = value;
        return this.value + 1;
      }
      function aliasPut(value) {
        const alias = this;
        this.value = value;
        return alias.value + 1;
      }
      globalThis.direct = { value: 0 };
      globalThis.aliased = { value: 0 };
      for (let i = 0; i < 100; i++) {
        put.call(direct, 0);
        aliasPut.call(aliased, 0);
      }
    "#,
        "lane-storage-transition.js",
    )
    .unwrap();
    let mut vm = Vm::new(TestHost::default());
    vm.execute(&program).unwrap();
    for (name, object_name) in [("put", "direct"), ("aliasPut", "aliased")] {
        check_storage_transition(&mut vm, &program, name, object_name);
    }
}

/// `name` declines before its store changes the receiver's storage, then proves the arena form.
#[cfg(not(quench_profiled))]
fn check_storage_transition(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    name: &str,
    object_name: &str,
) {
    use crate::bytecode::Op;
    let id = function_named(program, name);
    let body = program.function(id);
    let instructions: Vec<_> = body.instructions().collect();
    let store_pc = instructions
        .iter()
        .position(|instruction| {
            matches!(instruction.op(), Op::SetThisField | Op::SetThisFieldStrict)
        })
        .unwrap();
    let method = compile_warmed_entry(vm, program, id);
    let atom = vm.intern_atom(object_name);
    let receiver = vm.own_property(vm.realm.globals, atom).unwrap();
    let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
    registers[0] = Value::number(0.5);
    let pc = run_storage_entry(vm, program, &method, &mut registers, receiver);
    assert_eq!(
        pc, store_pc,
        "{name}: decline before changing the native entry's storage facts"
    );
    check_declined_call(vm, program, name, receiver);
    check_arena_form(
        vm,
        program,
        &method,
        &instructions,
        &mut registers,
        receiver,
    );
}

/// The same artifact proves the new arena form at its next entry, which returns 3.5.
#[cfg(not(quench_profiled))]
fn check_arena_form(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    method: &crate::vm::engine_types::LaneMethod,
    instructions: &[crate::bytecode::WideInstruction],
    registers: &mut Vec<Value>,
    receiver: Value,
) {
    use crate::bytecode::Op;
    registers.fill(Value::UNDEFINED);
    registers[0] = Value::number(2.5);
    let pc = run_storage_entry(vm, program, method, registers, receiver);
    let instruction = instructions[pc];
    assert_eq!(instruction.op(), Op::Return);
    assert_eq!(
        registers[usize::from(instruction.register_a())],
        Value::number(3.5)
    );
}

/// After the declined entry, the call still stores 0 before the store and returns 1.5.
#[cfg(not(quench_profiled))]
fn check_declined_call(vm: &mut Vm, program: &crate::ResidualProgram, name: &str, receiver: Value) {
    let value_atom = vm.intern_atom("value");
    assert_eq!(
        vm.own_property(receiver, value_atom),
        Some(Value::integer(0))
    );
    let atom = vm.intern_atom(name);
    let function = vm.own_property(vm.realm.globals, atom).unwrap();
    assert_eq!(
        vm.call_value(program, function, receiver, &[Value::number(0.5)])
            .unwrap(),
        Value::number(1.5)
    );
}

/// The lane method of the warmed function `id`, compiled without call targets.
#[cfg(not(quench_profiled))]
fn compile_warmed_entry(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    id: usize,
) -> crate::vm::engine_types::LaneMethod {
    vm.compile_lane_method(
        program,
        id as u32,
        &|_, _| Vec::new(),
        &|_| (0, 0),
        Vec::new(),
        &[],
    )
    .expect("warmed lane method")
}

/// Runs a compiled entry on `receiver` with `registers`, and returns the pc of the caller exit.
#[cfg(not(quench_profiled))]
fn run_storage_entry(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    method: &crate::vm::engine_types::LaneMethod,
    registers: &mut [Value],
    receiver: Value,
) -> usize {
    vm.run_lane_method(
        method,
        false,
        crate::vm::program_store::ProgramId::MAIN,
        program,
        registers.as_mut_ptr(),
        receiver,
        std::ptr::null(),
        std::ptr::null_mut(),
    )
    .caller_pc()
    .expect("caller exit")
}

#[test]
#[cfg(not(quench_profiled))]
fn shared_own_slot_proofs_preserve_alias_stores_and_receiver_changes() {
    let source = include_str!("../../../../tests/fixtures/own-slot-proofs.js");
    let typescript = source
        .replace(
            "function readPair(node)",
            "function readPair(node: {left: number, right: number}): number",
        )
        .replace(
            "function update(value)",
            "function update(value: number): number",
        );
    for program in [
        Engine::specialize(source, "own-slot-proofs.js"),
        Engine::specialize_typescript(&typescript, "own-slot-proofs.ts"),
    ] {
        let program = program.unwrap();
        let mut vm = Vm::new(TestHost::default());
        vm.execute(&program).unwrap();
        let packed = global_value(&mut vm, "packed");
        let arena = global_value(&mut vm, "arena");
        let wider = global_value(&mut vm, "wider");
        for name in ["readPair", "reassigned", "joined", "update"] {
            check_own_slot_function(&mut vm, &program, name, [packed, arena, wider]);
        }
    }
}

/// A fixture function compiled as a lane method, with the facts its runs read.
#[cfg(not(quench_profiled))]
struct OwnSlotEntry<'a> {
    program: &'a crate::ResidualProgram,
    body: &'a crate::bytecode::Function,
    instructions: Vec<crate::bytecode::WideInstruction>,
    method: crate::vm::engine_types::LaneMethod,
}

#[cfg(not(quench_profiled))]
impl<'a> OwnSlotEntry<'a> {
    fn compile(vm: &mut Vm, program: &'a crate::ResidualProgram, id: usize) -> Self {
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
            .expect("own-slot native artifact");
        Self {
            program,
            body,
            instructions,
            method,
        }
    }

    /// Runs the entry on `receiver` with `arguments` in its parameter registers, and returns the
    /// pc of the caller exit with the final registers.
    fn run(&self, vm: &mut Vm, receiver: Value, arguments: &[Value]) -> (usize, Vec<Value>) {
        let body = self.body;
        let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
        for (index, value) in arguments.iter().copied().enumerate() {
            let register = body
                .parameter_registers
                .map(|base| base + index as u16)
                .or_else(|| body.promoted_register(index as u16))
                .expect("register parameter");
            registers[usize::from(register)] = value;
        }
        let pc = vm
            .run_lane_method(
                &self.method,
                false,
                crate::vm::program_store::ProgramId::MAIN,
                self.program,
                registers.as_mut_ptr(),
                receiver,
                std::ptr::null(),
                std::ptr::null_mut(),
            )
            .caller_pc()
            .expect("caller exit");
        (pc, registers)
    }
}

/// The value of the global `name`.
#[cfg(not(quench_profiled))]
fn global_value(vm: &mut Vm, name: &str) -> Value {
    let atom = vm.intern_atom(name);
    vm.own_property(vm.realm.globals, atom).unwrap()
}

/// Runs `name` on the packed, arena and wider objects, and for `update` its alias stores.
#[cfg(not(quench_profiled))]
fn check_own_slot_function(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    name: &str,
    objects: [Value; 3],
) {
    let id = function_named(program, name);
    let entry = OwnSlotEntry::compile(vm, program, id);
    let function = global_value(vm, name);
    if name == "update" {
        check_alias_stores(vm, &entry, [objects[0], objects[1]]);
        check_packed_widening(vm, &entry, function, objects[0]);
    } else {
        check_argument_entries(vm, &entry, name, function, objects);
        if name == "readPair" {
            check_getter_effects(vm, &entry, function);
        }
    }
}

/// Calls `name` on the packed and arena objects with each flag, and checks every return value.
#[cfg(not(quench_profiled))]
fn check_argument_entries(
    vm: &mut Vm,
    entry: &OwnSlotEntry,
    name: &str,
    function: Value,
    [packed, arena, wider]: [Value; 3],
) {
    use crate::bytecode::Op;
    let instructions = &entry.instructions;
    for object in [packed, arena] {
        for flag in [Value::FALSE, Value::TRUE] {
            let arguments = [
                object,
                if name == "reassigned" { wider } else { arena },
                flag,
            ];
            let expected = vm
                .call_value(entry.program, function, Value::UNDEFINED, &arguments)
                .unwrap();
            let (pc, registers) = entry.run(
                vm,
                Value::UNDEFINED,
                &arguments[..usize::from(entry.body.params)],
            );
            assert_eq!(
                instructions[pc].op(),
                Op::Return,
                "{name} left at {pc}: {instructions:?}"
            );
            assert_eq!(
                registers[usize::from(instructions[pc].register_a())],
                expected
            );
        }
    }
}

/// `readPair` leaves before its first read of each getter, proxy and plain object, and its
/// effects are counted exactly once per call.
#[cfg(not(quench_profiled))]
fn check_getter_effects(vm: &mut Vm, entry: &OwnSlotEntry, function: Value) {
    use crate::bytecode::Op;
    let instructions = &entry.instructions;
    let effects = vm.intern_atom("effects");
    for (name, expected, count) in [("getter", 23, 1), ("proxy", 27, 2), ("extras", 10, 0)] {
        let object = global_value(vm, name);
        let before = vm
            .own_property(vm.realm.globals, effects)
            .unwrap()
            .as_int()
            .unwrap();
        let (pc, _) = entry.run(vm, Value::UNDEFINED, &[object]);
        assert_eq!(
            instructions[pc].op(),
            Op::GetField,
            "{name} leaves before the first read"
        );
        assert_eq!(
            vm.own_property(vm.realm.globals, effects),
            Some(Value::integer(before))
        );
        assert_eq!(
            vm.call_value(entry.program, function, Value::UNDEFINED, &[object])
                .unwrap(),
            Value::integer(expected)
        );
        assert_eq!(
            vm.own_property(vm.realm.globals, effects),
            Some(Value::integer(before + count))
        );
    }
}

/// The alias store through `this` writes each packed and arena object, and each result sums the
/// stored value with the untouched right slot.
#[cfg(not(quench_profiled))]
fn check_alias_stores(vm: &mut Vm, entry: &OwnSlotEntry, [packed, arena]: [Value; 2]) {
    use crate::bytecode::Op;
    let instructions = &entry.instructions;
    let left = vm.intern_atom("left");
    let right = vm.intern_atom("right");
    for object in [packed, arena] {
        for value in [Value::integer(5), Value::integer(7)] {
            let before = vm.own_property(object, left).unwrap().as_number().unwrap();
            let other = vm.own_property(object, right).unwrap().as_number().unwrap();
            let expected = Value::number(before + value.as_number().unwrap() + other);
            let (pc, registers) = entry.run(vm, object, &[value]);
            assert_eq!(
                instructions[pc].op(),
                Op::Return,
                "alias store left at {pc}"
            );
            assert_eq!(
                registers[usize::from(instructions[pc].register_a())],
                expected,
                "a layout proof must not snapshot writable packed contents"
            );
            assert_eq!(vm.own_property(object, left), Some(value));
        }
    }
}

/// The packed object leaves before its storage widens, and the same artifact then admits the
/// arena layout.
#[cfg(not(quench_profiled))]
fn check_packed_widening(vm: &mut Vm, entry: &OwnSlotEntry, function: Value, packed: Value) {
    use crate::bytecode::Op;
    let instructions = &entry.instructions;
    let left = vm.intern_atom("left");
    let (pc, _) = entry.run(vm, packed, &[Value::number(0.5)]);
    assert!(
        matches!(
            instructions[pc].op(),
            Op::SetThisField | Op::SetThisFieldStrict
        ),
        "leave before packed storage widens, after proving its first read"
    );
    assert_eq!(vm.own_property(packed, left), Some(Value::integer(7)));
    assert_eq!(
        vm.call_value(entry.program, function, packed, &[Value::number(0.5)])
            .unwrap(),
        Value::number(9.5)
    );
    let (pc, registers) = entry.run(vm, packed, &[Value::number(1.5)]);
    assert_eq!(
        instructions[pc].op(),
        Op::Return,
        "the same artifact admits the new arena layout"
    );
    assert_eq!(
        registers[usize::from(instructions[pc].register_a())],
        Value::number(4.0)
    );
}
