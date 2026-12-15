//! Wasm runtime tests: loop safepoints.

use super::*;
use crate::compiled::CompiledProgramOps1 as _;

/// loop: count += 1; n -= 1 (local.tee) ; br_if loop. The step and test
/// lower to one fused counter-jump, whose safepoint may hand the jump to
/// the general path; the step must still apply exactly once.
fn counted_loop_function() -> quench_runtime::WasmFunction {
    quench_runtime::Engine::lower_wasm_i32_function(
        "counted-loop-safepoint",
        1,
        1,
        true,
        [
            Operator::Loop {
                blockty: wasmparser::BlockType::Empty,
            },
            Operator::LocalGet { local_index: 1 },
            Operator::I32Const { value: 1 },
            Operator::I32Add,
            Operator::LocalSet { local_index: 1 },
            Operator::LocalGet { local_index: 0 },
            Operator::I32Const { value: -1 },
            Operator::I32Add,
            Operator::LocalTee { local_index: 0 },
            Operator::BrIf { relative_depth: 0 },
            Operator::End,
            Operator::LocalGet { local_index: 1 },
            Operator::End,
        ]
        .into_iter()
        .map(Ok),
    )
    .unwrap()
}

#[test]
fn counted_loop_steps_once_when_its_safepoint_leaves_the_lane() {
    let function = counted_loop_function();
    assert!(
        function
            .residual()
            .disassemble()
            .contains("WasmI32AddImmediateJumpNonZero")
    );
    let mut vm = Vm::new(quench_runtime::SystemHost);
    let script = quench_runtime::Engine::specialize("void 0", "counted-loop-host.js").unwrap();
    vm.execute(&script).unwrap();
    vm.heap.make_collection_due_for_test();
    assert_eq!(vm.execute_wasm_i32(&function, &[5]).unwrap(), Some(5));
}

struct StartHost(std::sync::mpsc::Sender<()>);
impl quench_runtime::Host for StartHost {
    // Its test runs compiled Wasm only (`HostProfile::runs_lane`).
    fn profile(&self) -> quench_runtime::HostProfile {
        quench_runtime::HostProfile {
            runs_lane: false,
            ..quench_runtime::HostProfile::standard()
        }
    }
    fn write_line(&mut self, _: &str) {}
    fn clock_millis(&mut self) -> f64 {
        0.0
    }
    fn call_wasm(
        &mut self,
        _: quench_runtime::WasmHostFunctionId,
        _: &[quench_runtime::WasmHostValue],
    ) -> Result<Vec<quench_runtime::WasmHostValue>, String> {
        self.0.send(()).map_err(|error| error.to_string())?;
        Ok(Vec::new())
    }
}

fn void_signature() -> quench_runtime::WasmSignature {
    quench_runtime::WasmSignature {
        params: vec![],
        results: vec![],
    }
}

/// Entry 0 calls the `started` import, and entry 1 loops on its backedge until interrupted.
fn backedge_module() -> quench_runtime::WasmModule {
    quench_runtime::Engine::lower_wasm_module_with_imports(
        "compiled-wasm-interrupt-backedge",
        [quench_runtime::WasmFunctionBody {
            ty: quench_runtime::WasmCallableType::Embedded(void_signature()),
            locals: vec![],
            operators: [
                Operator::Call { function_index: 0 },
                Operator::Loop {
                    blockty: wasmparser::BlockType::Empty,
                },
                Operator::Br { relative_depth: 0 },
                Operator::End,
                Operator::End,
            ]
            .into_iter()
            .map(Ok),
        }],
        &quench_runtime::WasmTypes::default(),
        &[],
        &[],
        &[],
        &[],
        &[],
        &[quench_runtime::WasmFunctionImport {
            exact: false,
            ty: quench_runtime::WasmCallableType::Embedded(void_signature()),
            name: quench_runtime::WasmImportName {
                index: 0,
                module: "interrupt-test".into(),
                name: "started".into(),
            },
        }],
    )
    .unwrap()
}

/// Runs the backedge loop in `vm` until its interrupt stops it, then checks that the loop
/// stayed compiled.
fn assert_backedge_polls_interrupt(vm: &mut Vm) {
    let module = backedge_module();
    let host_function = vm
        .create_wasm_host_function(
            "started",
            quench_runtime::heap::WasmHostTarget::Host(quench_runtime::WasmHostFunctionId(0)),
            void_signature(),
        )
        .unwrap();
    let host_root = vm.root(host_function);
    let instance = vm
        .instantiate_wasm_module_with_imports(&module, &[host_root])
        .unwrap();
    assert!(
        vm.invoke_wasm(&instance, 1, &[])
            .unwrap_err()
            .is_execution_terminated()
    );
    let program = vm
        .programs
        .find_shared(&module.program)
        .expect("registered interrupt-test module");
    let compiled = vm
        .programs
        .compiled(program)
        .flatten()
        .expect("compiled loop remains installed");
    assert_eq!(compiled.native_entries(0), Some(1));
}

#[test]
fn compiled_wasm_loop_backedge_polls_execution_interrupt() {
    let (entered_tx, entered_rx) = std::sync::mpsc::channel();
    let (finished_tx, finished_rx) = std::sync::mpsc::channel();
    let interrupt = quench_runtime::ExecutionInterrupt::default();
    let worker_interrupt = interrupt.clone();
    let worker = std::thread::Builder::new()
        .stack_size(quench_runtime::WORKER_STACK_SIZE)
        .spawn(move || {
            let mut vm = Vm::new_with_execution_interrupt(StartHost(entered_tx), worker_interrupt);
            vm.programs.compile_wasm_modules_at_first_entry();
            vm.set_execution_mode(quench_runtime::ExecutionMode::Compiled);
            assert_backedge_polls_interrupt(&mut vm);
            finished_tx.send(()).unwrap();
        })
        .unwrap();

    entered_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("native loop reached its import callout");
    interrupt.request_termination();
    finished_rx
        .recv_timeout(std::time::Duration::from_secs(5))
        .expect("compiled loop observed termination at its backedge");
    worker.join().unwrap();
}

#[test]
fn lane_safepoint_resumes_a_list_reversal_with_its_carried_register() {
    // CoreMark's `core_list_reverse` shape: the loop's head moves the list into the
    // current node and loads the next one through it, and its latch stores the previous
    // node, moves the current one there and tests the list. Both edges into the head
    // carry the list register in the accumulator, which the head reads instead of the
    // register (`edges_carry`); so must a safepoint that resumes it from the lane loop.
    // Only builds that form sibling calls carry the accumulator (`ACCUMULATOR`), so an
    // optimized test build (`cargo test --release`) is the one that checks it.
    const NODES: i32 = 3_000;
    const WORD: i32 = 4;
    const LIST_HEAD: i32 = WORD;
    // Locals: 1 the list, 2 the reversed list, 3 the current node.
    let mut reverse = vec![
        Operator::I32Const { value: 0 },
        Operator::LocalSet { local_index: 2 },
        Operator::I32Const { value: LIST_HEAD },
        Operator::LocalSet { local_index: 3 },
        Operator::LocalGet { local_index: 3 },
        Operator::LocalSet { local_index: 1 },
        Operator::Loop {
            blockty: wasmparser::BlockType::Empty,
        },
    ];
    reverse.extend(reversal_back_edge_operators());
    // The reversed list starts at the last node.
    assert_eq!(
        walk_list_at_safepoints("list-reversal", NODES, reverse),
        Some(quench_runtime::WasmValue::I32(NODES * WORD))
    );
}

fn reversal_back_edge_operators() -> Vec<Operator<'static>> {
    vec![
        Operator::LocalGet { local_index: 1 },
        Operator::LocalSet { local_index: 3 },
        Operator::LocalGet { local_index: 3 },
        Operator::I32Load {
            memarg: WALK_MEMARG,
        },
        Operator::LocalSet { local_index: 1 },
        Operator::LocalGet { local_index: 3 },
        Operator::LocalGet { local_index: 2 },
        Operator::I32Store {
            memarg: WALK_MEMARG,
        },
        Operator::LocalGet { local_index: 3 },
        Operator::LocalSet { local_index: 2 },
        Operator::LocalGet { local_index: 1 },
        Operator::BrIf { relative_depth: 0 },
        Operator::End,
    ]
}
