//! A strict image's code: an entry Cranelift emits as an object (`cranelift-object`), which asks
//! the questions its build-time runs assumed answers to, makes the writes of the run whose
//! answers hold and exits with its status. It links with the support object this compiler
//! carries (`replay_support.rs`, built by `build.rs`), with the C library only where that object
//! does not make the kernel's calls itself, and nothing else: no
//! engine, no interpreter, no table walked at run time. The writes are straight-line calls on
//! data the build left; the questions are the only branches.
use super::prefix::Question;
use quench_layers::engine::{emit_native_module_for, NativeData, NativeFunction, NATIVE_DATA_NAMESPACE, NATIVE_FUNCTION_NAMESPACE};
use quench_runtime::cranelift_codegen::ir::{self, condcodes::IntCC, types, AbiParam, InstBuilder};
use quench_runtime::cranelift_frontend::{FunctionBuilder, FunctionBuilderContext};
use quench_runtime::vm::jit_backend::NativeTarget;
use std::collections::HashMap;

/// The support object, compiled for the target this compiler runs on.
pub(super) const SUPPORT: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/replay_support.o"));

/// The status an image exits with when no run's answers hold, which only a process whose
/// questions changed answer between two of its calls could reach (`EX_SOFTWARE`).
const NO_RUN: i64 = 70;

/// One run the image can make: the answers it assumes, its writes in order and its exit status.
pub(super) struct Run<'a> {
    pub(super) answers: &'a [(Question, bool)],
    pub(super) effects: &'a [(i32, Vec<u8>)],
    pub(super) exit: i32,
}

/// The functions the entry calls, in declaration order: the module's function namespace
/// numbers them so, the entry last.
#[derive(Clone, Copy)]
enum Callee {
    IgnoreSigpipe,
    Put,
    Terminal,
    EnvironmentIs,
    Colorize,
}

/// Each callee's symbol, parameters (`P` a pointer) and whether it returns an `i32`.
const CALLEES: [(&str, &[Param], bool); 5] = [
    ("quench_ignore_sigpipe", &[], false),
    ("quench_put", &[Param::I32, Param::P, Param::P], false),
    ("quench_terminal", &[Param::I32], true),
    ("quench_environment_is", &[Param::P, Param::P, Param::P], true),
    ("quench_colorize", &[Param::I32], true),
];

#[derive(Clone, Copy)]
enum Param {
    I32,
    P,
}

/// The entry's symbol.
const ENTRY: &str = "main";

/// The image's object: its entry and the bytes its writes and questions name.
pub(super) fn object(runs: &[Run<'_>], target: &NativeTarget) -> Result<Vec<u8>, String> {
    let isa = quench_runtime::vm::jit_backend::relocatable_isa(target)?;
    let pointer = isa.pointer_type();
    let call_conv = isa.default_call_conv();
    let signature = |params: &[Param], returns: bool| {
        let mut signature = ir::Signature::new(call_conv);
        signature.params.extend(params.iter().map(|param| AbiParam::new(match param { Param::I32 => types::I32, Param::P => pointer })));
        if returns {
            signature.returns.push(AbiParam::new(types::I32));
        }
        signature
    };
    let mut data = Data::default();
    let mut entry = ir::Function::with_name_signature(
        ir::UserFuncName::user(NATIVE_FUNCTION_NAMESPACE, CALLEES.len() as u32),
        signature(&[], true),
    );
    let callees: Vec<ir::FuncRef> = CALLEES.iter().enumerate().map(|(index, (_, params, returns))| {
        let name = entry.declare_imported_user_function(ir::UserExternalName::new(NATIVE_FUNCTION_NAMESPACE, index as u32));
        let signature = entry.import_signature(signature(params, *returns));
        entry.import_function(ir::ExtFuncData { name: ir::ExternalName::user(name), signature, colocated: false, patchable: false })
    }).collect();
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut entry, &mut context);
    let start = builder.create_block();
    builder.switch_to_block(start);
    let call = |builder: &mut FunctionBuilder<'_>, callee: Callee, arguments: &[ir::Value]| {
        let call = builder.ins().call(callees[callee as usize], arguments);
        builder.inst_results(call).first().copied()
    };
    call(&mut builder, Callee::IgnoreSigpipe, &[]);
    for run in runs {
        let next = builder.create_block();
        for (question, answer) in run.answers {
            let asked = match question {
                Question::Terminal(fd) => {
                    let fd = builder.ins().iconst(types::I32, i64::from(*fd));
                    call(&mut builder, Callee::Terminal, &[fd])
                }
                Question::Colorize(fd) => {
                    let fd = builder.ins().iconst(types::I32, i64::from(*fd));
                    call(&mut builder, Callee::Colorize, &[fd])
                }
                Question::Environment(name, value) => {
                    let mut terminated = name.as_bytes().to_vec();
                    terminated.push(0);
                    let name = data.address(&mut builder, terminated, pointer);
                    let length = builder.ins().iconst(pointer, value.len() as i64);
                    let value = data.address(&mut builder, value.as_bytes().to_vec(), pointer);
                    call(&mut builder, Callee::EnvironmentIs, &[name, value, length])
                }
            }.ok_or("a question returns its answer")?;
            let holds = builder.create_block();
            let differs = if *answer { IntCC::Equal } else { IntCC::NotEqual };
            let differs = builder.ins().icmp_imm_s(differs, asked, 0);
            builder.ins().brif(differs, next, &[], holds, &[]);
            builder.switch_to_block(holds);
            builder.seal_block(holds);
        }
        for (fd, bytes) in run.effects {
            let fd = builder.ins().iconst(types::I32, i64::from(*fd));
            let length = builder.ins().iconst(pointer, bytes.len() as i64);
            let bytes = data.address(&mut builder, bytes.clone(), pointer);
            call(&mut builder, Callee::Put, &[fd, bytes, length]);
        }
        let status = builder.ins().iconst(types::I32, i64::from(run.exit));
        builder.ins().return_(&[status]);
        builder.switch_to_block(next);
        builder.seal_block(next);
    }
    let status = builder.ins().iconst(types::I32, NO_RUN);
    builder.ins().return_(&[status]);
    builder.seal_block(start);
    builder.finalize(isa.frontend_config());
    let mut functions: Vec<NativeFunction> = CALLEES.iter()
        .map(|(name, params, returns)| NativeFunction::Import { name: (*name).to_owned(), signature: signature(params, *returns) })
        .collect();
    functions.push(NativeFunction::Definition { name: ENTRY.to_owned(), function: entry });
    emit_native_module_for("quench_strict_image", functions, data.records, target)
}

/// The alignment of a writable module slot: a word.
pub(super) const SLOT_ALIGN: u64 = 8;

/// The bytes the entry names, each once.
#[derive(Default)]
pub(super) struct Data {
    pub(super) records: Vec<NativeData>,
    index: HashMap<Vec<u8>, u32>,
}

impl Data {
    /// The address of the writable record `index` in `builder`: a module slot the program fills
    /// as it runs (`mutable`).
    pub(super) fn record(&mut self, builder: &mut FunctionBuilder<'_>, index: u32, pointer: ir::Type) -> ir::Value {
        let name = builder.func.declare_imported_user_function(ir::UserExternalName::new(NATIVE_DATA_NAMESPACE, index));
        let symbol = builder.create_global_value(ir::GlobalValueData::Symbol {
            name: ir::ExternalName::user(name),
            offset: ir::immediates::Imm64::new(0),
            colocated: true,
            tls: false,
        });
        builder.ins().symbol_value(pointer, symbol)
    }

    /// A writable record of `bytes`, never shared: a module slot a residual program fills.
    pub(super) fn mutable(&mut self, bytes: Vec<u8>) -> u32 {
        let records = &mut self.records;
        records.push(NativeData {
            name: format!("quench_residual_slot_{}", records.len()),
            bytes,
            alignment: SLOT_ALIGN,
            writable: true,
            function_addresses: Vec::new(),
            data_addresses: Vec::new(),
        });
        (records.len() - 1) as u32
    }

    /// The address of `bytes` in the entry `builder` emits.
    pub(super) fn address(&mut self, builder: &mut FunctionBuilder<'_>, bytes: Vec<u8>, pointer: ir::Type) -> ir::Value {
        let records = &mut self.records;
        let index = *self.index.entry(bytes).or_insert_with_key(|bytes| {
            records.push(NativeData {
                name: format!("quench_strict_bytes_{}", records.len()),
                // An empty record still has an address: a byte no call reads.
                bytes: if bytes.is_empty() { vec![0] } else { bytes.clone() },
                alignment: 1,
                writable: false,
                function_addresses: Vec::new(),
                data_addresses: Vec::new(),
            });
            (records.len() - 1) as u32
        });
        let name = builder.func.declare_imported_user_function(ir::UserExternalName::new(NATIVE_DATA_NAMESPACE, index));
        let symbol = builder.create_global_value(ir::GlobalValueData::Symbol {
            name: ir::ExternalName::user(name),
            offset: ir::immediates::Imm64::new(0),
            colocated: true,
            tls: false,
        });
        builder.ins().symbol_value(pointer, symbol)
    }
}
