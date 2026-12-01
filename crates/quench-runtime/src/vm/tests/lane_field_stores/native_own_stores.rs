//! Lane field store tests: native own stores.

use super::*;

use crate::bytecode::Op;

#[test]
#[cfg(not(quench_profiled))]
fn native_own_stores_share_barriers_and_exact_fallback() {
    let source = include_str!("../../../tests/fixtures/own-store-proof.js");
    let typescript = source
        .replace(
            "function write(object, value)",
            "function write(object: {left: number, right: number}, value: number): number",
        )
        .replace(
            "function strictWrite(object, value)",
            "function strictWrite(object: {left: number, right: number}, value: number): number",
        );
    for program in [
        Engine::specialize(source, "own-store-proof.js"),
        Engine::specialize_typescript(&typescript, "own-store-proof.ts"),
    ] {
        let program = program.unwrap();
        own_store_program(&program);
    }
}

fn own_store_global(vm: &mut Vm, name: &str) -> Value {
    let atom = vm.intern_atom(name);
    vm.own_property(vm.realm.globals, atom).unwrap()
}

fn own_store_index(program: &crate::ResidualProgram, name: &str) -> usize {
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

fn own_store_program(program: &crate::ResidualProgram) {
    let mut vm = Vm::new(TestHost::default());
    vm.execute(program).unwrap();
    let left = vm.intern_atom("left");
    let effects = vm.intern_atom("effects");
    for name in ["updateAlias", "write", "strictWrite"] {
        own_store_function(&mut vm, program, name, left, effects);
    }
    own_store_method_owner(&mut vm, program, left);
}

fn own_store_run(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    body: &crate::bytecode::Function,
    method: &crate::vm::engine_types::LaneMethod,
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
            super::super::program_store::ProgramId::MAIN,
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
    let layout = crate::heap::NATIVE_OBJECT_LAYOUT;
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

fn own_store_function(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    name: &str,
    left: crate::bytecode::Atom,
    effects: crate::bytecode::Atom,
) {
    let id = own_store_index(program, name);
    let body = program.function(id);
    let instructions: Vec<_> = body.instructions().collect();
    let function = own_store_global(vm, name);

    let method = vm
        .compile_lane_method(
            &program,
            id as u32,
            &|_, _| Vec::new(),
            &|_| (0, 0),
            Vec::new(),
            &[],
        )
        .unwrap_or_else(|| panic!("native {name}: {instructions:?}"));

    own_store_packed(vm, program, name, body, &method, left);

    if name == "updateAlias" {
        return;
    }
    own_store_accessors(vm, program, name, body, &method, function, effects);
    let (object, method) = own_store_collection(vm, program, function, id);
    own_store_numeric(vm, program, object, left);
    own_store_heap_write(vm, program, function, body, &method, object, left);
}

fn own_store_packed(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    name: &str,
    body: &crate::bytecode::Function,
    method: &crate::vm::engine_types::LaneMethod,
    left: crate::bytecode::Atom,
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
    program: &crate::ResidualProgram,
    name: &str,
    body: &crate::bytecode::Function,
    method: &crate::vm::engine_types::LaneMethod,
    function: Value,
    effects: crate::bytecode::Atom,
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
    program: &crate::ResidualProgram,
    name: &str,
    body: &crate::bytecode::Function,
    method: &crate::vm::engine_types::LaneMethod,
    function: Value,
    effects: crate::bytecode::Atom,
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

fn own_store_collection(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    function: Value,
    id: usize,
) -> (Value, crate::vm::engine_types::LaneMethod) {
    // A marked owner must use the logged helper. Recompile after GC may
    // renumber shapes, then create a young value with no independent root.
    vm.collect_now(&program);
    vm.collect_now(&program);
    let object = own_store_global(vm, "arena");
    vm.call_value(
        &program,
        function,
        Value::UNDEFINED,
        &[object, Value::integer(7)],
    )
    .unwrap();
    let method = vm
        .compile_lane_method(
            &program,
            id as u32,
            &|_, _| Vec::new(),
            &|_| (0, 0),
            Vec::new(),
            &[],
        )
        .unwrap();

    (object, method)
}

fn own_store_numeric(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    object: Value,
    left: crate::bytecode::Atom,
) {
    assert!(
        own_store_marked(vm, object),
        "the first heap write must require logging"
    );
    let numeric = own_store_index(program, "writeNumber");
    let numeric_function = own_store_global(vm, "writeNumber");
    vm.call_value(
        &program,
        numeric_function,
        Value::UNDEFINED,
        &[object, Value::number(1.5)],
    )
    .unwrap();
    let numeric_body = program.function(numeric);
    let numeric_method = vm
        .compile_lane_method(
            &program,
            numeric as u32,
            &|_, _| Vec::new(),
            &|_| (0, 0),
            Vec::new(),
            &[],
        )
        .unwrap();

    own_store_number_values(vm, program, numeric_body, &numeric_method, object, left);
}

fn own_store_number_values(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    numeric_body: &crate::bytecode::Function,
    numeric_method: &crate::vm::engine_types::LaneMethod,
    object: Value,
    left: crate::bytecode::Atom,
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
    program: &crate::ResidualProgram,
    function: Value,
    body: &crate::bytecode::Function,
    method: &crate::vm::engine_types::LaneMethod,
    object: Value,
    left: crate::bytecode::Atom,
) {
    let instructions: Vec<_> = body.instructions().collect();

    let child = vm.heap.alloc_object(crate::heap::Object::new(Value::NULL));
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

fn own_store_method_owner(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    left: crate::bytecode::Atom,
) {
    let object = own_store_global(vm, "methodOwner");
    let invoke = own_store_global(vm, "invoke");
    assert_eq!(
        vm.call_value(&program, invoke, Value::UNDEFINED, &[object])
            .unwrap(),
        Value::integer(1)
    );
    // This frontend's Call site uses its lane cache. Install a valid legacy
    // method entry explicitly to exercise the shared atom-admission policy.
    let original = vm.own_property(object, left).unwrap();
    let shape = vm.heap.object_record(object).unwrap().shape();
    let target = vm.call_target(original).unwrap();
    let slot = vm.shape_slot(shape, left).unwrap() as u16;
    let site = vm.method_caches.len();
    vm.method_caches.push([super::super::EMPTY_METHOD_CACHE; 2]);
    vm.record_method_cache(
        site,
        MethodCache {
            shape,
            atom: left,
            proto: object,
            callee: original,
            guard: super::super::MethodGuard {
                owner: object,
                owner_shape: shape,
                slot,
                depth: 0,
            },
            target: Some(target),
        },
    );
    assert!(vm.method_caches_may_name(left));

    own_store_replaced_method(vm, program, object, invoke, original, left);
}

fn own_store_replaced_method(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    object: Value,
    invoke: Value,
    original: Value,
    left: crate::bytecode::Atom,
) {
    let id = own_store_index(program, "write");
    let body = program.function(id);
    let method = vm
        .compile_lane_method(
            &program,
            id as u32,
            &|_, _| Vec::new(),
            &|_| (0, 0),
            Vec::new(),
            &[],
        )
        .unwrap();

    let replacement = own_store_global(vm, "replacement");

    let pc = own_store_replacement_pc(vm, program, body, &method, object, replacement);

    assert_eq!(body.instructions().nth(pc).unwrap().op(), Op::SetField);
    assert_eq!(
        vm.own_property(object, left),
        Some(original),
        "method invalidation happens before the write"
    );
    let write = own_store_global(vm, "write");
    vm.call_value(&program, write, Value::UNDEFINED, &[object, replacement])
        .unwrap();
    assert_eq!(
        vm.call_value(&program, invoke, Value::UNDEFINED, &[object])
            .unwrap(),
        Value::integer(2)
    );
}

fn own_store_replacement_pc(
    vm: &mut Vm,
    program: &crate::ResidualProgram,
    body: &crate::bytecode::Function,
    method: &crate::vm::engine_types::LaneMethod,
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
            super::super::program_store::ProgramId::MAIN,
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
