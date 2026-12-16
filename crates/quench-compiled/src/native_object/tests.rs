use crate::compiled_ext_traits::*;
use quench_emit::codegen::ir::{self, types};
use quench_emit::{Builder, FunctionBuilderContext};
use std::rc::Rc;
use crate::native_object::module::{
    NativeCode,
};
use cranelift_module::{DataDescription, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};

use crate::native_object::{
    NATIVE_DATA_NAMESPACE, NATIVE_FUNCTION_NAMESPACE, NativeData, NativeFunction,
    NativeFunctionAddress, Temperature, emit_native_module,
};
use quench_emit::codegen::ir::AbiParam;
use quench_compiled::compiled::closed_code;

const PROGRAM_EXIT_STATUS: i64 = 42;

fn signature() -> ir::Signature {
    let isa = quench_emit::jit_backend::target_isa().unwrap();
    let mut signature = ir::Signature::new(isa.default_call_conv());
    signature.returns.push(AbiParam::new(types::I32));
    signature
}

fn function(name: &str, target: Option<u32>) -> NativeFunction {
    let mut function = ir::Function::with_name_signature(
        ir::UserFuncName::user(NATIVE_FUNCTION_NAMESPACE, 0),
        signature(),
    );
    let mut context = FunctionBuilderContext::new();
    let mut builder = Builder::new(&mut function, &mut context);
    let entry = builder.create_block();
    builder.switch_to_block(entry);
    builder.seal_block(entry);
    let result = if let Some(target) = target {
        call_target_result(&mut builder, target)
    } else {
        closed_code::constant(&mut builder, types::I32, PROGRAM_EXIT_STATUS)
    };
    closed_code::ret(&mut builder, &[result]);
    let isa = quench_emit::jit_backend::target_isa().unwrap();
    builder.finalize(isa.frontend_config());
    NativeFunction::Definition {
        name: name.into(),
        function,
        temperature: Temperature::Hot,
    }
}

fn call_target_result(builder: &mut Builder, target: u32) -> ir::Value {
    let signature = builder.import_signature(signature());
    let target = builder.import_user_function(
        ir::UserExternalName::new(NATIVE_FUNCTION_NAMESPACE, target),
        signature,
    );
    // The program's entry, a direct call the machine makes (`MachineAccess::call_function`).
    quench_runtime::staged::scalar_stage_rules::call_direct(
        builder,
        target,
        &[],
    )[0]
}

#[test]
fn object_links_and_runs_a_forward_symbolic_call() {
    let object = emit_native_module("native-call", vec![function("main", Some(1)), function("answer", None)], Vec::new(), &quench_runtime::vm::native_code::NativeTarget::default(), None)
    .unwrap();
    assert_eq!(link_and_run(object), Some(PROGRAM_EXIT_STATUS as i32));
}

#[test]
fn inlined_import_metadata_needs_no_linked_symbol() {
    let NativeFunction::Definition {
        function: mut main, ..
    } = function("main", None)
    else {
        unreachable!()
    };
    let signature = main.import_signature(signature());
    let private = main
        .declare_imported_user_function(ir::UserExternalName::new(u32::from_be_bytes(*b"INLN"), 0));
    main.import_function(ir::ExtFuncData {
        name: ir::ExternalName::user(private),
        signature,
        colocated: false,
        patchable: false,
    });
    let object = emit_native_module("inlined-import", vec![NativeFunction::Definition {
            name: "main".into(),
            function: main,
            temperature: Temperature::Hot,
        }], Vec::new(), &quench_runtime::vm::native_code::NativeTarget::default(), None)
    .unwrap();
    assert_eq!(link_and_run(object), Some(PROGRAM_EXIT_STATUS as i32));
}

#[test]
fn object_links_and_loads_relocated_program_data() {
    let isa = quench_emit::jit_backend::target_isa().unwrap();
    let main = program_loading_function(&*isa, 0);
    let object = emit_native_module("native-data", vec![NativeFunction::Definition {
            name: "main".into(),
            function: main,
            temperature: Temperature::Hot,
        }], vec![NativeData {
            name: "answer".into(),
            bytes: (PROGRAM_EXIT_STATUS as u32).to_ne_bytes().to_vec(),
            alignment: std::mem::align_of::<u32>() as u64,
            writable: false,
            function_addresses: Vec::new(),
            data_addresses: Vec::new(),
        }], &quench_runtime::vm::native_code::NativeTarget::default(), None)
    .unwrap();
    assert_eq!(link_and_run(object), Some(PROGRAM_EXIT_STATUS as i32));
}

/// The function that loads a relocated data word and returns it: the data symbol's address, then its word.
fn program_loading_function(isa: &dyn quench_emit::codegen::isa::TargetIsa, data: u32) -> ir::Function {
    let mut main = ir::Function::with_name_signature(
        ir::UserFuncName::user(NATIVE_FUNCTION_NAMESPACE, 0),
        signature(),
    );
    let mut context = FunctionBuilderContext::new();
    let mut builder = Builder::new(&mut main, &mut context);
    let entry = builder.create_block();
    builder.switch_to_block(entry);
    builder.seal_block(entry);
    let constant = builder.user_symbol(ir::UserExternalName::new(NATIVE_DATA_NAMESPACE, data), false);
    let pointer = closed_code::data_address(&mut builder, isa.pointer_type(), constant);
    let answer = quench_runtime::staged::emit_stage_rules::load(
        &mut builder,
        quench_runtime::staged::machine::Lane::I32,
        ir::MemFlagsData::trusted(),
        pointer,
        0,
    );
    closed_code::ret(&mut builder, &[answer]);
    builder.finalize(isa.frontend_config());
    main
}

#[test]
fn invalid_data_layout_and_symbol_kind_are_diagnostics() {
    invalid_alignments_and_duplicate_symbols_are_diagnostics();
    data_called_as_a_function_is_a_diagnostic();
}

/// A data alignment that is not a power of two, and a data symbol that shares a function's name, are diagnostics.
fn invalid_alignments_and_duplicate_symbols_are_diagnostics() {
    for alignment in [0, 3] {
        let error = emit_native_module("alignment", Vec::new(), vec![NativeData {
                name: "data".into(),
                bytes: vec![0],
                alignment,
                writable: false,
                function_addresses: Vec::new(),
                data_addresses: Vec::new(),
            }], &quench_runtime::vm::native_code::NativeTarget::default(), None)
        .unwrap_err();
        assert!(error.contains("alignment"), "{error}");
    }
    let error = emit_native_module("duplicate", vec![function("main", None)], vec![NativeData {
            name: "main".into(),
            bytes: vec![0],
            alignment: 1,
            writable: false,
            function_addresses: Vec::new(),
            data_addresses: Vec::new(),
        }], &quench_runtime::vm::native_code::NativeTarget::default(), None)
    .unwrap_err();
    assert!(error.contains("duplicate native symbol"), "{error}");
}

/// A function call of a data symbol is a diagnostic.
fn data_called_as_a_function_is_a_diagnostic() {
    let NativeFunction::Definition {
        function: mut main, ..
    } = function("main", Some(0))
    else {
        unreachable!()
    };
    let reference = main.params.user_named_funcs().keys().next().unwrap();
    main.params.reset_user_func_name(
        reference,
        ir::UserExternalName::new(NATIVE_DATA_NAMESPACE, 0),
    );
    let error = emit_native_module("data-call", vec![NativeFunction::Definition {
            name: "main".into(),
            function: main,
            temperature: Temperature::Hot,
        }], vec![NativeData {
            name: "data".into(),
            bytes: vec![0],
            alignment: 1,
            writable: false,
            function_addresses: Vec::new(),
            data_addresses: Vec::new(),
        }], &quench_runtime::vm::native_code::NativeTarget::default(), None)
    .unwrap_err();
    assert!(error.contains("cannot be called as a function"), "{error}");
}

fn link_and_run(object: Vec<u8>) -> Option<i32> {
    let directory = std::env::temp_dir().join(format!(
        "quench-native-object-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos(),
    ));
    std::fs::create_dir(&directory).unwrap();
    let object_path = directory.join("program.o");
    let executable = directory.join("program");
    std::fs::write(&object_path, object).unwrap();
    let link = std::process::Command::new("cc")
        .arg(&object_path)
        .arg("-o")
        .arg(&executable)
        .output()
        .unwrap();
    assert!(
        link.status.success(),
        "{}",
        String::from_utf8_lossy(&link.stderr)
    );
    let status = std::process::Command::new(&executable).status().unwrap();
    std::fs::remove_dir_all(directory).unwrap();
    status.code()
}

#[test]
fn undeclared_and_duplicate_symbols_are_diagnostics() {
    let error = emit_native_module("missing", vec![function("main", Some(1))], Vec::new(), &quench_runtime::vm::native_code::NativeTarget::default(), None).unwrap_err();
    assert!(error.contains("undeclared native function"), "{error}");
    let error = emit_native_module("duplicate", vec![function("main", None), function("main", None)], Vec::new(), &quench_runtime::vm::native_code::NativeTarget::default(), None)
    .unwrap_err();
    assert!(error.contains("duplicate native symbol"), "{error}");
}

#[test]
fn invalid_function_address_relocations_are_diagnostics() {
    let pointer_bytes = std::mem::size_of::<usize>();
    for (addresses, diagnostic) in invalid_function_addresses(pointer_bytes) {
        let error = emit_native_module("bad-address", vec![function("main", None)], vec![NativeData {
                name: "table".into(),
                bytes: vec![0; pointer_bytes],
                alignment: pointer_bytes as u64,
                writable: false,
                function_addresses: addresses,
                data_addresses: Vec::new(),
            }], &quench_runtime::vm::native_code::NativeTarget::default(), None)
        .unwrap_err();
        assert!(error.contains(diagnostic), "{error}");
    }
}

/// Function-address relocations that name an undeclared function, run past their data, or overlap, each with its diagnostic.
fn invalid_function_addresses(
    pointer_bytes: usize,
) -> [(Vec<NativeFunctionAddress>, &'static str); 3] {
    [
        (
            vec![NativeFunctionAddress {
                offset: 0,
                function: 1,
            }],
            "undeclared native function address",
        ),
        (
            vec![NativeFunctionAddress {
                offset: pointer_bytes as u32,
                function: 0,
            }],
            "exceeds data",
        ),
        (
            vec![
                NativeFunctionAddress {
                    offset: 0,
                    function: 0,
                },
                NativeFunctionAddress {
                    offset: 1,
                    function: 0,
                },
            ],
            "overlap",
        ),
    ]
}

#[test]
fn imported_symbol_can_precede_its_caller() {
    let object = emit_native_module("external-call", vec![
            NativeFunction::Import {
                name: "getpagesize".into(),
                signature: signature(),
            },
            function("main", Some(0)),
        ], Vec::new(), &quench_runtime::vm::native_code::NativeTarget::default(), None)
    .unwrap();
    // POSIX exposes only the low eight bits of a normal process exit.
    const EXIT_STATUS_MASK: i32 = u8::MAX as i32;
    // SAFETY: sysconf has no pointer arguments and only queries the host.
    let expected = unsafe { libc::sysconf(libc::_SC_PAGESIZE) } as i32 & EXIT_STATUS_MASK;
    assert_eq!(link_and_run(object), Some(expected));
}

fn import(name: &str) -> NativeFunction {
    NativeFunction::Import {
        name: name.into(),
        signature: signature(),
    }
}

#[test]
fn identical_definitions_fold_up_to_their_callees() {
    let chain = || {
        vec![
            function("main", Some(1)),
            function("a", Some(3)),
            function("b", Some(4)),
            function("c", None),
            function("d", None),
        ]
    };
    assert_eq!(crate::native_object::fold::fold(&mut chain()), [0, 1, 1, 3, 3]);
    assert_eq!(
        link_and_run(emit_native_module("folded", chain(), Vec::new(), &quench_runtime::vm::native_code::NativeTarget::default(), None).unwrap()),
        Some(PROGRAM_EXIT_STATUS as i32)
    );
    let mutual = vec![
        function("main", None),
        function("a", Some(2)),
        function("b", Some(1)),
    ];
    assert_eq!(crate::native_object::fold::fold(&mut { mutual }), [0, 1, 1]);
    let apart = vec![
        function("main", None),
        function("a", Some(3)),
        function("b", Some(4)),
        import("x"),
        import("y"),
    ];
    assert_eq!(crate::native_object::fold::fold(&mut { apart }), [0, 1, 2, 3, 4]);
}

#[test]
fn publishing_with_an_existing_isa_inlines_a_forward_leaf_call() {
    use object::{Object, ObjectSection, SectionKind};
    let bytes = crate::native_object::emit_native_module("forward-leaf", vec![function("main", Some(1)), function("answer", None)], Vec::new(), &Default::default(), None)
    .unwrap();
    let file = object::File::parse(bytes.as_slice()).unwrap();
    for section in file.sections().filter(|section| section.kind() == SectionKind::Text) {
        assert!(section.relocations().next().is_none());
    }
    assert_eq!(link_and_run(bytes), Some(PROGRAM_EXIT_STATUS as i32));
}

/// A coded function of `temperature`. Its bytes are never run: the layout test only reads symbol addresses.
fn coded(name: &str, temperature: Temperature) -> NativeFunction {
    NativeFunction::Code(NativeCode {
        name: name.into(),
        signature: signature(),
        code: vec![0; 4],
        alignment: 1,
        relocations: Vec::new(),
        temperature,
    })
}

#[test]
fn bodies_that_loop_are_laid_out_before_bodies_that_run_once() {
    use object::{Object, ObjectSymbol};
    let tempered = |name: &str, temperature| match function(name, None) {
        NativeFunction::Definition { name, function, .. } => {
            NativeFunction::Definition { name, function, temperature }
        }
        _ => unreachable!("`function` builds a definition"),
    };
    let bytes = emit_native_module("layout", vec![
            tempered("once", Temperature::Once),
            coded("hot_code", Temperature::Hot),
            tempered("hot", Temperature::Hot),
        ], Vec::new(), &quench_runtime::vm::native_code::NativeTarget::default(), None)
    .unwrap();
    let file = object::File::parse(bytes.as_slice()).unwrap();
    let address = |name: &str| {
        file.symbols()
            .find(|symbol| symbol.name().ok() == Some(name))
            .unwrap()
            .address()
    };
    // One sort over both kinds: the hot coded body and the hot definition keep declaration order, then the once body.
    assert!(address("hot_code") < address("hot"));
    assert!(address("hot") < address("once"));
}

#[test]
fn folding_preserves_data_bindings_through_direct_calls() {
    let isa = quench_emit::jit_backend::target_isa().unwrap();
    let load = |name: &str, data| NativeFunction::Definition {
        name: name.into(),
        function: program_loading_function(&*isa, data),
        temperature: Temperature::Hot,
    };
    let mut bodies = [
        load("a", 0), load("b", 1), load("copy", 0),
        function("read_a", Some(0)),
        function("read_b", Some(1)),
        function("read_copy", Some(2)),
    ];
    assert_eq!(crate::native_object::fold::fold(&mut bodies), [0, 1, 0, 3, 4, 3]);
}
