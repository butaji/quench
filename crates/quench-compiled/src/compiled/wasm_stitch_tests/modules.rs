//! The Wasm modules the stitched tests run: their bodies, and the modules they make.

use super::*;

pub(super) fn memory_module_body_0() -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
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
pub(super) fn memory_module() -> quench_runtime::WasmModule {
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

pub(super) fn float_module_body_0() -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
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

pub(super) fn float_module_body_2() -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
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
pub(super) fn float_module() -> quench_runtime::WasmModule {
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

pub(super) fn bulk_module_body_0() -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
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

pub(super) fn bulk_module_body_1() -> WasmFunctionBody<Vec<Result<Operator<'static>, BinaryReaderError>>> {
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
pub(super) fn bulk_module() -> quench_runtime::WasmModule {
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
