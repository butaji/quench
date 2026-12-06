//! Wasm runtime tests: jit entry.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;

#[cfg(not(quench_profiled))]
#[test]
fn javascript_and_wasm_jit_share_one_vm_and_backend() {
    let script = quench_runtime::Engine::compile(quench_runtime::ExecutionRequest::script(
        "function plusOne(value) { return value + 1; } for (let i = 0; i < 40; i++) plusOne(i);",
        "shared-js-wasm-jit.js",
    ))
    .unwrap();
    let wasm = quench_runtime::Engine::lower_wasm_module(
        "shared-js-wasm-jit-wasm",
        0,
        [quench_runtime::WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(quench_runtime::WasmSignature {
                params: vec![],
                results: vec![quench_runtime::WasmType::I32],
            }),
            locals: vec![],
            operators: [Operator::I32Const { value: 42 }, Operator::End]
                .into_iter()
                .map(Ok),
        }],
    )
    .unwrap();

    let mut vm = Vm::new(quench_runtime::SystemHost);

    vm.program_state
        .programs
        .compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    vm.execute(&script).unwrap();
    assert!(matches!(
        vm.program_state
            .programs
            .js_tier(super::super::super::program_store::ProgramId::MAIN, 1),
        Some(super::super::super::program_store::JsTierState::Compiled(_))
    ));
    let js_mapped_bytes = vm.program_state.programs.jit_mapped_bytes();
    assert!(js_mapped_bytes > 0);
    assert_eq!(vm.execute_wasm_i32(&wasm, &[]).unwrap(), Some(42));
    assert!(vm.program_state.programs.jit_mapped_bytes() > js_mapped_bytes);
}

#[test]
fn compiled_wasm_first_call_compiles_and_enters_its_root() {
    let function = quench_runtime::Engine::lower_wasm_module(
        "compiled-wasm-first-root",
        0,
        [quench_runtime::WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(quench_runtime::WasmSignature {
                params: vec![],
                results: vec![quench_runtime::WasmType::I32],
            }),
            locals: vec![],
            operators: [Operator::I32Const { value: 42 }, Operator::End]
                .into_iter()
                .map(Ok),
        }],
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.program_state
        .programs
        .compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);

    assert_eq!(vm.execute_wasm_i32(&function, &[]).unwrap(), Some(42));

    let program = vm
        .programs
        .find_shared(&function.module.program)
        .expect("registered Wasm program");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("first call compiled the Wasm root");
    assert_eq!(compiled.native_entries(0), Some(1));
}

/// A loop that repeats through its branch alone.
fn spin_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::Loop {
            blockty: wasmparser::BlockType::Empty,
        },
        Operator::Br { relative_depth: 0 },
        Operator::End,
        Operator::I32Const { value: 0 },
        Operator::End,
    ]
}

/// fib(n) = n < 2 ? n : fib(n - 1) + fib(n - 2), with no loop.
fn fib_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::LocalGet { local_index: 0 },
        Operator::I32Const { value: 2 },
        Operator::I32LtU,
        Operator::If {
            blockty: wasmparser::BlockType::Type(wasmparser::ValType::I32),
        },
        Operator::LocalGet { local_index: 0 },
        Operator::Else,
        Operator::LocalGet { local_index: 0 },
        Operator::I32Const { value: 1 },
        Operator::I32Sub,
        Operator::Call { function_index: 0 },
        Operator::LocalGet { local_index: 0 },
        Operator::I32Const { value: 2 },
        Operator::I32Sub,
        Operator::Call { function_index: 0 },
        Operator::I32Add,
        Operator::End,
        Operator::End,
    ]
}

/// block { loop { br_table [0] default 1 (i32.const 0) } }: the loop
/// repeats through the table alone.
fn table_spin_operators() -> Vec<Operator<'static>> {
    static TABLE_SPIN: &[u8] = &[
        0x02, 0x40, 0x03, 0x40, 0x41, 0x00, 0x0e, 0x01, 0x00, 0x01, 0x0b, 0x0b, 0x41, 0x00, 0x0b,
    ];
    wasmparser::OperatorsReader::new(wasmparser::BinaryReader::new(TABLE_SPIN, 0))
        .into_iter()
        .map(Result::unwrap)
        .collect()
}

/// loop { br_if 0 (i32.eqz (local.get 0)) } with a zero argument.
fn zero_spin_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::Loop {
            blockty: wasmparser::BlockType::Empty,
        },
        Operator::LocalGet { local_index: 0 },
        Operator::I32Eqz,
        Operator::BrIf { relative_depth: 0 },
        Operator::End,
        Operator::I32Const { value: 0 },
        Operator::End,
    ]
}

/// Compiled code checks for an interrupt on each backward edge and at each function entry:
/// a run stops whether it repeats through a loop or only through calls.
#[test]
fn compiled_wasm_observes_termination_in_loops_and_loop_free_recursion() {
    for (name, params, operators, args) in [
        ("compiled-wasm-spin", 0, spin_operators(), vec![]),
        (
            "compiled-wasm-table-spin",
            0,
            table_spin_operators(),
            vec![],
        ),
        ("compiled-wasm-zero-spin", 1, zero_spin_operators(), vec![0]),
        ("compiled-wasm-fib", 1, fib_operators(), vec![60]),
    ] {
        let function = quench_runtime::Engine::lower_wasm_i32_module(
            name,
            0,
            [(params, 0, true, operators.into_iter().map(Ok))],
        )
        .unwrap();
        let mut vm = Vm::new(quench_runtime::SystemHost);
        vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
        let interrupt = vm.execution_interrupt_handle();
        let stopper = std::thread::spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(100));
            interrupt.request_termination();
        });
        let error = vm.execute_wasm_i32(&function, &args).unwrap_err();
        assert!(error.is_execution_terminated(), "{name}");
        stopper.join().unwrap();
    }
}

/// The constant that function `function` mixes in at step `index` of `steps`.
fn mix_constant(function: usize, index: usize, steps: usize) -> i32 {
    (function * steps + index) as i32
}

/// Function `function` adds and xors `steps` constants into its argument.
fn mixing_operators(function: usize, steps: usize) -> Vec<Operator<'static>> {
    let mut operators = vec![Operator::LocalGet { local_index: 0 }];
    for index in 0..steps {
        let constant = mix_constant(function, index, steps);
        operators.extend([
            Operator::I32Const { value: constant },
            Operator::I32Add,
            Operator::I32Const {
                value: constant.rotate_left(7),
            },
            Operator::I32Xor,
        ]);
    }
    operators.push(Operator::End);
    operators
}

/// The value `mixing_operators(function, steps)` returns for `argument`.
fn mixed_value(function: usize, argument: i32, steps: usize) -> i32 {
    (0..steps).fold(argument, |value, index| {
        let constant = mix_constant(function, index, steps);
        value.wrapping_add(constant) ^ constant.rotate_left(7)
    })
}

/// Asserts that each of the first `functions` mixing functions returns its value for a sample argument.
fn assert_mixed_results(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    functions: usize,
    steps: usize,
) {
    for function in 0..functions {
        let argument = function as i32 * 1_000_003;
        assert_eq!(
            vm.invoke_wasm(
                instance,
                function as u32,
                &[quench_runtime::WasmValue::I32(argument)]
            )
            .unwrap(),
            Some(quench_runtime::WasmValue::I32(mixed_value(
                function, argument, steps
            ))),
            "function {function}"
        );
    }
}

#[test]
fn memory_first_compile_bounds_instructions_in_flight_and_compiles_every_function() {
    // More functions than workers, together past memory-first's in-flight bound, so the
    // building thread waits for results before sending more.
    const FUNCTIONS: usize = 8;
    const STEPS: usize = 1_500;
    let module = quench_runtime::Engine::lower_wasm_module_with_state(
        "memory-first-compile",
        (0..FUNCTIONS).map(|function| {
            embedded_body(
                quench_runtime::WasmSignature {
                    params: vec![quench_runtime::WasmType::I32],
                    results: vec![quench_runtime::WasmType::I32],
                },
                mixing_operators(function, STEPS),
            )
        }),
        &quench_runtime::WasmTypes::default(),
        &[],
        &[],
        &[],
    )
    .unwrap();
    let mut vm = Vm::new(quench_runtime::SystemHost);
    vm.set_memory_policy(quench_runtime::MemoryPolicy::MemoryFirst);
    vm.program_state
        .programs
        .compile_wasm_modules_at_first_entry();
    vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    assert_mixed_results(&mut vm, &instance, FUNCTIONS, STEPS);
    let compiled = vm
        .programs
        .find_shared(&module.program)
        .and_then(|program| vm.program_state.programs.compiled(program).flatten())
        .expect("compiled program");
    assert!((0..FUNCTIONS).all(|function| compiled.native_entries(function) == Some(1)));
}
