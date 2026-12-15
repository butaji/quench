//! Stitched functions against the interpreter: the same results and the same traps.

use crate::compiled_ext_traits::*;
use quench_runtime::bytecode::Register;
use cranelift_codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext, Variable};
use std::rc::Rc;
use crate::compiled::CONTEXT_MEMORY_LENGTH;
use crate::compiled::stitcher::{self, Behind};
use crate::compiled_ext_traits::*;
use quench_bjit::wasm::{self as codes, WasmCode};
use quench_bjit::{HOLES, Row, Stencil, padded_holes};
use quench_runtime::bytecode::{Function, WideInstruction};
use quench_runtime::staged::frame::WASM_HEADER_WORDS;
use quench_runtime::staged::wasm::Width;
use quench_runtime::staged::wasm_flow::Flow;
use quench_runtime::staged::wasm_instance::Instance;
use quench_runtime::staged::wasm_memory::{Access, Memory};
use quench_runtime::staged::wasm_operation::{Operand, WasmOperation};
use quench_runtime::staged::wasm_step::Step;
use quench_runtime::wasm::integer::I64BinaryOperator as Binary;
use crate::compiled::wasm_stitch::plan::*;
use quench_runtime::vm::engine_types::World;
use quench_runtime::vm::engine_types::IndirectSite;
use crate::compiled::wasm_stitch::assembly::{stitch, stitch_naming};
use crate::compiled::wasm_stitch::wasm_stitch_memory::bulk;
use crate::compiled::wasm_stitch::wasm_stitch_instance::instance_op;

use crate::compiled::wasm_stitch::*;
use crate::compiled::CodeMemory;
use quench_runtime::vm::CallContext;
use quench_runtime::vm::Vm;
use quench_runtime::{Engine, WasmCallableType, WasmFunctionBody, WasmTypes, WasmValue};
use wasmparser::{BinaryReaderError, FuncType, Operator, ValType};
#[path = "wasm_stitch_tests/memory_and_bulk.rs"]
mod memory_and_bulk;

fn body(
    ty: u32,
    locals: Vec<ValType>,
    operators: Vec<Operator<'static>>,
) -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
    WasmFunctionBody {
        ty: WasmCallableType::Declared(ty),
        locals,
        operators: operators.into_iter().map(Ok).collect(),
    }
}

fn summing_body() -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
    use Operator::*;
    let get = |local_index| LocalGet { local_index };
    let set = |local_index| LocalSet { local_index };
    body(
        0,
        vec![ValType::I32, ValType::I32],
        vec![
            Block {
                blockty: wasmparser::BlockType::Empty,
            },
            Loop {
                blockty: wasmparser::BlockType::Empty,
            },
            get(1),
            get(0),
            I32GeS,
            BrIf { relative_depth: 1 },
            get(2),
            get(1),
            I32Add,
            set(2),
            get(1),
            I32Const { value: 1 },
            I32Add,
            set(1),
            Br { relative_depth: 0 },
            End,
            End,
            get(2),
            End,
        ],
    )
}

fn summing_types() -> WasmTypes {
    WasmTypes::from_functions([
        FuncType::new([ValType::I32], [ValType::I32]),
        FuncType::new([ValType::I32, ValType::I32], [ValType::I32]),
        FuncType::new([ValType::I64, ValType::I64], [ValType::I64]),
    ])
}

/// Function 0 sums `0..n` in a loop; function 1 divides signed; function 2 is `rotl(a * b, a)`
/// on i64; function 3 counts the set bits of `n` and tests it for zero.
fn module() -> quench_runtime::WasmModule {
    use Operator::*;
    let get = |local_index| LocalGet { local_index };
    Engine::lower_wasm_module_with_tables(
        "stitched",
        [
            summing_body(),
            body(1, vec![], vec![get(0), get(1), I32DivS, End]),
            body(
                2,
                vec![],
                vec![get(0), get(1), I64Mul, get(0), I64Rotl, End],
            ),
            body(
                0,
                vec![],
                vec![
                    get(0),
                    I32Popcnt,
                    I32Eqz,
                    I32Eqz,
                    I32Const { value: 100 },
                    I32Mul,
                    End,
                ],
            ),
        ],
        &summing_types(),
        &[],
        &[],
        &[],
        &[],
    )
    .unwrap()
}

type Entry = unsafe extern "C" fn(*mut CallContext, u64, u64, *const u64, *mut u64) -> u32;

/// The constant at `at` in `program`, as the 64-bit bits the stitched rows read.
fn stitched_constant(vm: &Vm, program: quench_runtime::vm::ProgramId, at: usize) -> Option<u64> {
    let value = vm.programs.constant(program, at)?;
    Some(
        vm.decode_bits64(value)
            .unwrap_or_else(|| u64::from(value.wasm_bits32())),
    )
}

/// Places stitched code bytes in executable memory, returning the memory and its entry routine.
fn place_entry(bytes: &[u8]) -> (CodeMemory, Entry) {
    let memory = CodeMemory::new(bytes).expect("code memory");
    // SAFETY: the code begins with the entry routine, which takes the `WasmEntry` ABI.
    let entry = unsafe { std::mem::transmute::<*const u8, Entry>(memory.pointer()) };
    (memory, entry)
}

/// Function `index` of `module` stitched and placed, as its entry, with its code kept alive.
fn stitched(vm: &Vm, module: &quench_runtime::WasmModule, index: usize) -> (CodeMemory, Entry) {
    // A module without globals binds its memory at slot 0.
    let memory_slot = (!module.memories.is_empty()).then_some(module.globals.len() as u32);
    let program = module_program(vm, module);
    let code = vm.programs.get(program).expect("its program");
    let constant = |at: usize| stitched_constant(vm, program, at);
    let function = code.function(index);
    let params = function.params as usize;
    let no_callee = |_: usize| None;
    let no_growth = quench_runtime::bitset::BitSet::default();
    let no_global = |_: usize| None;
    let no_indirect = |_: usize| None;
    let no_table = |_: usize| None;
    let no_vector = |_: usize| None;
    let no_move = |_: usize| false;
    let no_references = |_: usize| -> Vec<Register> { Vec::new() };
    let no_reads = |_: usize| -> Vec<(Register, u64)> { Vec::new() };
    let world = World {
        constant: &constant,
        memory_slot,
        memory_stable: false,
        callee: &no_callee,
        grows_memory: &no_growth,
        vm_call: 0,
        global: &no_global,
        globals_offset: 0,
        indirect: &no_indirect,
        table_callout: 0,
        gc_callout: 0,
        allocate_callout: 0,
        references: &no_references,
        gc_reads: &no_reads,
        table_bindings: &no_table,
        registers: function.registers,
        vector_constant: &no_vector,
        vector_move: &no_move,
    };
    place_entry(&stitch(function, params, true, &world).expect("rows for every instruction"))
}

/// The program of an instantiated `module`, which must be shared by the VM.
fn module_program(vm: &Vm, module: &quench_runtime::WasmModule) -> quench_runtime::vm::ProgramId {
    vm.programs
        .find_shared(&module.program)
        .expect("an instantiated module")
}

fn run(entry: Entry, arguments: &[u64]) -> Result<u64, u32> {
    run_over(entry, &mut [], arguments)
}

/// `run` over `memory`, which the entry passes the rows as the memory's base and length.
fn run_over(entry: Entry, memory: &mut [u8], arguments: &[u64]) -> Result<u64, u32> {
    let mut result = 0;
    // SAFETY: the rows read their frame and `memory` only, inside its length.
    // The context's first word is the stack limit the entry checks.
    let mut context = [0usize; 1];
    let status = unsafe {
        entry(
            context.as_mut_ptr().cast(),
            memory.as_mut_ptr() as u64,
            memory.len() as u64,
            arguments.as_ptr(),
            &mut result,
        )
    };
    if status == 0 { Ok(result) } else { Err(status) }
}

fn interpreted(
    vm: &mut Vm,
    instance: &quench_runtime::WasmInstance,
    index: u32,
    arguments: &[WasmValue],
) -> Result<u64, u32> {
    match vm.invoke_wasm(instance, index, arguments) {
        Ok(Some(value)) => Ok(value.word()),
        Ok(None) => Ok(0),
        Err(error) => Err(error
            .wasm_trap()
            .and_then(quench_runtime::WasmTrap::compiled_status)
            .expect("a compiled trap")),
    }
}

#[test]
fn a_stitched_function_computes_and_traps_as_the_interpreter() {
    let module = module();
    let mut vm = quench_runtime::test_support::vm(quench_runtime::SystemHost);
    let instance = vm.instantiate_wasm_module(&module).unwrap();
    sum_and_divide_agree(&mut vm, &module, &instance);
    wide_and_bits_agree(&mut vm, &module, &instance);
}

fn sum_and_divide_agree(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    instance: &quench_runtime::WasmInstance,
) {
    let (_sum_code, sum) = stitched(vm, module, 0);
    for n in [0, 1, 10, 1000, -5] {
        assert_eq!(
            run(sum, &[u64::from(n as u32)]),
            interpreted(vm, instance, 0, &[WasmValue::I32(n)]),
            "sum {n}"
        );
    }
    let (_divide_code, divide) = stitched(vm, module, 1);
    for (a, b) in [(7, 2), (-7, 2), (1, 0), (i32::MIN, -1), (i32::MIN, 1)] {
        let words = [u64::from(a as u32), u64::from(b as u32)];
        assert_eq!(
            run(divide, &words),
            interpreted(vm, instance, 1, &[WasmValue::I32(a), WasmValue::I32(b)]),
            "{a} / {b}"
        );
    }
}

fn wide_and_bits_agree(
    vm: &mut Vm,
    module: &quench_runtime::WasmModule,
    instance: &quench_runtime::WasmInstance,
) {
    let (_wide_code, wide) = stitched(vm, module, 2);
    for (a, b) in [(3_i64, 5_i64), (-1, i64::MAX), (0x1234_5678_9abc, 77)] {
        let words = [a as u64, b as u64];
        assert_eq!(
            run(wide, &words),
            interpreted(vm, instance, 2, &[WasmValue::I64(a), WasmValue::I64(b)]),
            "{a} {b}"
        );
    }
    let (_bits_code, bits) = stitched(vm, module, 3);
    for n in [0, 1, -1, 0x100] {
        assert_eq!(
            run(bits, &[u64::from(n as u32)]),
            interpreted(vm, instance, 3, &[WasmValue::I32(n)]),
            "bits {n}"
        );
    }
}

fn memory_module_body_0() -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
    use Operator::*;
    let get = |local_index| LocalGet { local_index };
    let at = |offset, align| wasmparser::MemArg {
        align,
        max_align: align,
        offset,
        memory: 0,
    };
    body(
        0,
        vec![],
        vec![
            get(0),
            get(1),
            I64Store { memarg: at(8, 3) },
            get(0),
            I64Load16S { memarg: at(8, 1) },
            End,
        ],
    )
}

/// Function 0 stores an i64 at `addr + 8` and loads its low 16 bits back sign-extended;
/// function 1 loads the byte at `addr`; one page of memory.
fn memory_module() -> quench_runtime::WasmModule {
    use Operator::*;
    let get = |local_index| LocalGet { local_index };
    let at = |offset, align| wasmparser::MemArg {
        align,
        max_align: align,
        offset,
        memory: 0,
    };
    Engine::lower_wasm_module_with_tables(
        "stitched-memory",
        [
            memory_module_body_0(),
            body(1, vec![], vec![get(0), I32Load8U { memarg: at(0, 0) }, End]),
        ],
        &WasmTypes::from_functions([
            FuncType::new([ValType::I32, ValType::I64], [ValType::I64]),
            FuncType::new([ValType::I32], [ValType::I32]),
        ]),
        &[],
        &[quench_runtime::WasmMemory {
            ty: wasmparser::MemoryType {
                memory64: false,
                shared: false,
                initial: 1,
                maximum: None,
                page_size_log2: None,
            },
            import: None,
        }],
        &[],
        &[],
    )
    .unwrap()
}

fn float_module_body_0() -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
    use Operator::*;
    let get = |local_index| LocalGet { local_index };
    let half = F64Const {
        value: wasmparser::Ieee64::from(0.5_f64),
    };
    body(
        0,
        vec![ValType::F64],
        vec![
            get(0),
            get(1),
            F64Mul,
            half,
            F64Add,
            F64Floor,
            LocalTee { local_index: 2 },
            get(1),
            get(2),
            get(1),
            F64Gt,
            Select,
            End,
        ],
    )
}

fn float_module_body_2() -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
    use Operator::*;
    let get = |local_index| LocalGet { local_index };
    body(
        2,
        vec![],
        vec![
            get(0),
            I32Eqz,
            If {
                blockty: wasmparser::BlockType::Empty,
            },
            Unreachable,
            End,
            get(0),
            End,
        ],
    )
}

/// Function 0 is `a * b + 0.5` on f64, then `floor` and a compare-select of the larger of it and
/// `b`; function 1 is f32 `sqrt(a) - b` promoted to f64; function 2 traps unreachable when `a` is 0.
fn float_module() -> quench_runtime::WasmModule {
    use Operator::*;
    let get = |local_index| LocalGet { local_index };
    Engine::lower_wasm_module_with_tables(
        "stitched-float",
        [
            float_module_body_0(),
            body(
                1,
                vec![],
                vec![get(0), F32Sqrt, get(1), F32Sub, F64PromoteF32, End],
            ),
            float_module_body_2(),
        ],
        &WasmTypes::from_functions([
            FuncType::new([ValType::F64, ValType::F64], [ValType::F64]),
            FuncType::new([ValType::F32, ValType::F32], [ValType::F64]),
            FuncType::new([ValType::I32], [ValType::I32]),
        ]),
        &[],
        &[],
        &[],
        &[],
    )
    .unwrap()
}

fn bulk_module_body_0() -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
    use Operator::*;
    let get = |local_index| LocalGet { local_index };
    let at = |offset| wasmparser::MemArg {
        align: 0,
        max_align: 0,
        offset,
        memory: 0,
    };
    body(
        0,
        vec![],
        vec![
            get(0),
            get(1),
            get(2),
            MemoryFill { mem: 0 },
            MemorySize { mem: 0 },
            get(0),
            I32Load8U { memarg: at(0) },
            I32Add,
            End,
        ],
    )
}

fn bulk_module_body_1() -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
    use Operator::*;
    let get = |local_index| LocalGet { local_index };
    let at = |offset| wasmparser::MemArg {
        align: 0,
        max_align: 0,
        offset,
        memory: 0,
    };
    body(
        0,
        vec![],
        vec![
            get(0),
            get(1),
            get(2),
            MemoryCopy {
                dst_mem: 0,
                src_mem: 0,
            },
            get(0),
            get(2),
            I32Add,
            I32Load8U { memarg: at(0) },
            End,
        ],
    )
}

/// Function 0 fills `c` bytes at `a` with `b` and returns the memory's size in pages plus the
/// byte at `a`; function 1 copies `c` bytes from `b` to `a` (overlap allowed) and returns the
/// byte at `a + c - 1`; one page of memory.
fn bulk_module() -> quench_runtime::WasmModule {
    Engine::lower_wasm_module_with_tables(
        "stitched-bulk",
        [bulk_module_body_0(), bulk_module_body_1()],
        &WasmTypes::from_functions([FuncType::new(
            [ValType::I32, ValType::I32, ValType::I32],
            [ValType::I32],
        )]),
        &[],
        &[quench_runtime::WasmMemory {
            ty: wasmparser::MemoryType {
                memory64: false,
                shared: false,
                initial: 1,
                maximum: None,
                page_size_log2: None,
            },
            import: None,
        }],
        &[],
        &[],
    )
    .unwrap()
}
