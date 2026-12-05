//! Lane field store tests: native own stores.

use super::*;

use quench_runtime::bytecode::Op;


fn own_store_global(vm: &mut Vm, name: &str) -> Value {
    let atom = vm.intern_atom(name);
    vm.own_property(vm.realm.globals, atom).unwrap()
}

fn own_store_index(program: &quench_runtime::ResidualProgram, name: &str) -> usize {
    program
        .functions
        .iter()
        .position(|body| {
            body.header()
                .name
                .is_some_and(|atom| &program.atoms[atom as usize] == name)
        })
        .unwrap()
}


fn own_store_run(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    body: &quench_runtime::bytecode::Function,
    method: &quench_runtime::vm::engine_types::LaneMethod,
    object: Value,
    value: Value,
) -> (usize, Vec<Value>) {
    let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
    for (index, value) in [object, value].into_iter().enumerate() {
        let register = body
            .parameter_registers
            .map(|base| base + index as u16)
            .or_else(|| body.promoted_register(index as u16))
            .unwrap();
        registers[usize::from(register)] = value;
    }
    let pc = vm
        .run_lane_method(
            method,
            false,
            quench_runtime::vm::program_store::ProgramId::MAIN,
            &program,
            registers.as_mut_ptr(),
            Value::UNDEFINED,
            std::ptr::null(),
            std::ptr::null_mut(),
        )
        .caller_pc()
        .expect("caller exit");
    (pc, registers)
}

fn own_store_marked(vm: &Vm, object: Value) -> bool {
    let layout = quench_runtime::heap::NATIVE_OBJECT_LAYOUT;
    let id = object.direct_object_index().unwrap() as usize;
    let (blocks, count) = vm.heap.native_object_mark_blocks();
    let block = id / layout.mark_records_per_block;
    assert!(block < count);
    let within = id % layout.mark_records_per_block;
    let offset = block * layout.mark_block_size
        + layout.mark_offset
        + (within / layout.mark_word_bits) * std::mem::size_of::<u64>();
    // SAFETY: the rooted live record names an initialized mark block;
    // the authoritative layout derives aligned bitmap offsets.
    let word = unsafe { blocks.add(offset).cast::<u64>().read() };
    word & (1 << (within % layout.mark_word_bits)) != 0
}


fn own_store_packed(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    name: &str,
    body: &quench_runtime::bytecode::Function,
    method: &quench_runtime::vm::engine_types::LaneMethod,
    left: quench_runtime::bytecode::Atom,
) {
    let instructions: Vec<_> = body.instructions().collect();
    for object_name in ["packed", "arena"] {
        let object = own_store_global(vm, object_name);
        let before = vm.own_property(object, left).unwrap().as_number().unwrap();
        let right = vm.intern_atom("right");
        let other = vm.own_property(object, right).unwrap().as_number().unwrap();
        let (pc, registers) = own_store_run(vm, program, body, method, object, Value::integer(7));
        assert_eq!(
            instructions[pc].op(),
            Op::Return,
            "{name}({object_name}) left at {pc}"
        );
        assert_eq!(vm.own_property(object, left), Some(Value::integer(7)));
        let expected = if name == "updateAlias" {
            Value::number(before + 7.0 + other)
        } else {
            Value::integer(7)
        };
        assert_eq!(
            registers[usize::from(instructions[pc].register_a())],
            expected
        );
    }
}

fn own_store_accessors(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    name: &str,
    body: &quench_runtime::bytecode::Function,
    method: &quench_runtime::vm::engine_types::LaneMethod,
    function: Value,
    effects: quench_runtime::bytecode::Atom,
) {
    for object_name in ["accessor", "readonly", "proxy"] {
        own_store_accessor(
            vm,
            program,
            name,
            body,
            method,
            function,
            effects,
            object_name,
        );
    }
}

fn own_store_accessor(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    name: &str,
    body: &quench_runtime::bytecode::Function,
    method: &quench_runtime::vm::engine_types::LaneMethod,
    function: Value,
    effects: quench_runtime::bytecode::Atom,
    object_name: &str,
) {
    let instructions: Vec<_> = body.instructions().collect();
    let object = own_store_global(vm, object_name);
    let before = vm.own_property(vm.realm.globals, effects).unwrap();
    let (pc, _) = own_store_run(vm, program, body, method, object, Value::integer(3));
    assert!(
        matches!(instructions[pc].op(), Op::SetField | Op::SetFieldStrict),
        "{object_name} leaves before writing"
    );
    assert_eq!(vm.own_property(vm.realm.globals, effects), Some(before));
    let result = vm.call_value(
        &program,
        function,
        Value::UNDEFINED,
        &[object, Value::integer(3)],
    );
    assert_eq!(
        result.is_err(),
        name == "strictWrite" && object_name == "readonly"
    );
    let increment = match object_name {
        "accessor" => 3,
        "proxy" => 1,
        _ => 0,
    };
    assert_eq!(
        vm.own_property(vm.realm.globals, effects),
        Some(Value::integer(before.as_int().unwrap() + increment))
    );
}



fn own_store_number_values(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    numeric_body: &quench_runtime::bytecode::Function,
    numeric_method: &quench_runtime::vm::engine_types::LaneMethod,
    object: Value,
    left: quench_runtime::bytecode::Atom,
) {
    for value in [
        Value::integer(7),
        Value::number(1.5),
        Value::number(-0.0),
        Value::number(f64::NAN),
        Value::number(f64::INFINITY),
    ] {
        let (pc, _) = own_store_run(vm, program, numeric_body, numeric_method, object, value);
        assert_eq!(
            numeric_body.instructions().nth(pc).unwrap().op(),
            Op::Return,
            "verified Number store must remain native"
        );
        let stored = vm.own_property(object, left).unwrap().as_number().unwrap();
        let expected = value.as_number().unwrap();
        assert!(stored.to_bits() == expected.to_bits() || (stored.is_nan() && expected.is_nan()));
        assert!(
            own_store_marked(vm, object),
            "Number stores must not consume the reference barrier"
        );
    }
}

fn own_store_heap_write(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    function: Value,
    body: &quench_runtime::bytecode::Function,
    method: &quench_runtime::vm::engine_types::LaneMethod,
    object: Value,
    left: quench_runtime::bytecode::Atom,
) {
    let instructions: Vec<_> = body.instructions().collect();

    let child = vm.heap.alloc_object(quench_runtime::heap::Object::new(Value::NULL));
    let (pc, registers) = own_store_run(vm, program, body, method, object, child);
    assert_eq!(
        instructions[pc].op(),
        Op::Return,
        "a heap write remains native with the logged helper"
    );
    assert_eq!(registers[usize::from(instructions[pc].register_a())], child);
    assert_eq!(vm.own_property(object, left), Some(child));
    assert!(
        !own_store_marked(vm, object),
        "the shared barrier records and unmarks its owner"
    );
    vm.collect_slow(&program, false);
    assert!(
        vm.heap.object_record(child).is_some(),
        "the stored young value survives collection"
    );
    // Restore the Number fixture for the next function's oracle.
    vm.call_value(
        &program,
        function,
        Value::UNDEFINED,
        &[object, Value::integer(7)],
    )
    .unwrap();
}



fn own_store_replacement_pc(
    vm: &mut Vm,
    program: &quench_runtime::ResidualProgram,
    body: &quench_runtime::bytecode::Function,
    method: &quench_runtime::vm::engine_types::LaneMethod,
    object: Value,
    replacement: Value,
) -> usize {
    let mut registers = vec![Value::UNDEFINED; usize::from(body.registers)];
    for (index, value) in [object, replacement].into_iter().enumerate() {
        let register = body
            .parameter_registers
            .map(|base| base + index as u16)
            .or_else(|| body.promoted_register(index as u16))
            .unwrap();
        registers[usize::from(register)] = value;
    }
    let pc = vm
        .run_lane_method(
            method,
            false,
            quench_runtime::vm::program_store::ProgramId::MAIN,
            &program,
            registers.as_mut_ptr(),
            Value::UNDEFINED,
            std::ptr::null(),
            std::ptr::null_mut(),
        )
        .caller_pc()
        .expect("caller exit");

    pc
}
