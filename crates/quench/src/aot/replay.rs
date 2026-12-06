//! A strict image's code: an entry Cranelift emits as an object (`cranelift-object`), which asks
//! the questions its build-time runs assumed answers to, makes the writes of the run whose
//! answers hold and exits with its status. It links with the support object this compiler
//! carries (`replay_support.rs`, built by `build.rs`), with the C library only where that object
//! does not make the kernel's calls itself, and nothing else: no
//! engine, no interpreter, no table walked at run time. The writes are straight-line calls on
//! data the build left; the questions are the only branches.
use super::prefix::Question;
use quench_layers::engine::closed_code::frontend::{FunctionBuilder, FunctionBuilderContext};
use quench_layers::engine::closed_code::{
    self as code,
    ir::{self, types, AbiParam},
};
use quench_layers::engine::{
    emit_native_module_for, NativeData, NativeDataAddress, NativeFunction, NativeFunctionAddress,
    NATIVE_DATA_NAMESPACE, NATIVE_FUNCTION_NAMESPACE,
};
use quench_runtime::vm::jit_backend::NativeTarget;
use std::collections::BTreeMap;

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
    (
        "quench_environment_is",
        &[Param::P, Param::P, Param::P],
        true,
    ),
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
        signature.params.extend(params.iter().map(|param| {
            AbiParam::new(match param {
                Param::I32 => types::I32,
                Param::P => pointer,
            })
        }));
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
    let callees = import_callees(&mut entry, &signature);
    let mut context = FunctionBuilderContext::new();
    let mut builder = FunctionBuilder::new(&mut entry, &mut context);
    let start = builder.create_block();
    builder.switch_to_block(start);
    call(&mut builder, &callees, Callee::IgnoreSigpipe, &[]);
    for run in runs {
        emit_run(&mut builder, &callees, &mut data, run, pointer)?;
    }
    let status = code::constant(&mut builder, types::I32, NO_RUN);
    code::ret(&mut builder, &[status]);
    builder.seal_block(start);
    builder.finalize(isa.frontend_config());
    let functions = module_functions(&signature, entry);
    emit_native_module_for("quench_strict_image", functions, data.records, target)
}

/// The module's functions: each callee's import with its signature, then the entry definition.
fn module_functions(
    signature: &dyn Fn(&[Param], bool) -> ir::Signature,
    entry: ir::Function,
) -> Vec<NativeFunction> {
    let mut functions: Vec<NativeFunction> = CALLEES
        .iter()
        .map(|(name, params, returns)| NativeFunction::Import {
            name: (*name).to_owned(),
            signature: signature(params, *returns),
        })
        .collect();
    functions.push(NativeFunction::Definition {
        name: ENTRY.to_owned(),
        function: entry,
    });
    functions
}

/// Imports the entry's callees into `entry`, in `CALLEES`' order, each with its signature.
fn import_callees(
    entry: &mut ir::Function,
    signature: &dyn Fn(&[Param], bool) -> ir::Signature,
) -> Vec<ir::FuncRef> {
    CALLEES
        .iter()
        .enumerate()
        .map(|(index, (_, params, returns))| {
            let name = entry.declare_imported_user_function(ir::UserExternalName::new(
                NATIVE_FUNCTION_NAMESPACE,
                index as u32,
            ));
            let signature = entry.import_signature(signature(params, *returns));
            entry.import_function(ir::ExtFuncData {
                name: ir::ExternalName::user(name),
                signature,
                colocated: false,
                patchable: false,
            })
        })
        .collect()
}

/// Calls `callee` with `arguments`, returning its first result where it has one.
fn call(
    builder: &mut FunctionBuilder<'_>,
    callees: &[ir::FuncRef],
    callee: Callee,
    arguments: &[ir::Value],
) -> Option<ir::Value> {
    code::call(builder, callees[callee as usize], arguments)
        .first()
        .copied()
}

/// Emits one run: each question asked in turn, leaving on to the next run where an answer does not
/// hold, then the run's writes and its exit status.
fn emit_run(
    builder: &mut FunctionBuilder<'_>,
    callees: &[ir::FuncRef],
    data: &mut Data,
    run: &Run<'_>,
    pointer: ir::Type,
) -> Result<(), String> {
    let next = builder.create_block();
    for (question, answer) in run.answers {
        let asked = ask(builder, callees, data, question, pointer)?;
        let holds = builder.create_block();
        code::branch_on_answer(builder, asked, *answer, holds, next);
        builder.switch_to_block(holds);
        builder.seal_block(holds);
    }
    for (fd, bytes) in run.effects {
        let fd = code::constant(builder, types::I32, i64::from(*fd));
        let length = code::constant(builder, pointer, bytes.len() as i64);
        let bytes = data.address(builder, bytes.clone(), pointer);
        call(builder, callees, Callee::Put, &[fd, bytes, length]);
    }
    let status = code::constant(builder, types::I32, i64::from(run.exit));
    code::ret(builder, &[status]);
    builder.switch_to_block(next);
    builder.seal_block(next);
    Ok(())
}

/// The value a question's callee answers with: the terminal's or colour's status, or the
/// environment variable's comparison with its value.
fn ask(
    builder: &mut FunctionBuilder<'_>,
    callees: &[ir::FuncRef],
    data: &mut Data,
    question: &Question,
    pointer: ir::Type,
) -> Result<ir::Value, String> {
    let asked = match question {
        Question::Terminal(fd) => {
            let fd = code::constant(builder, types::I32, i64::from(*fd));
            call(builder, callees, Callee::Terminal, &[fd])
        }
        Question::Colorize(fd) => {
            let fd = code::constant(builder, types::I32, i64::from(*fd));
            call(builder, callees, Callee::Colorize, &[fd])
        }
        Question::Environment(name, value) => {
            let mut terminated = name.as_bytes().to_vec();
            terminated.push(0);
            let name = data.address(builder, terminated, pointer);
            let length = code::constant(builder, pointer, value.len() as i64);
            let value = data.address(builder, value.as_bytes().to_vec(), pointer);
            call(
                builder,
                callees,
                Callee::EnvironmentIs,
                &[name, value, length],
            )
        }
    };
    asked.ok_or("a question returns its answer".into())
}

/// The bytes the entry names, each once.
#[derive(Default)]
pub(super) struct Data {
    pub(super) records: Vec<NativeData>,
    /// Ordered, not hashed: a hashed map's probe count follows the process's random seed, which moved the
    /// residual compile by a few Ir from run to run and flipped the gate's tier order.
    index: BTreeMap<Vec<u8>, u32>,
    /// The writable record of each key the entry names (`cell`), each once: a dense id (a function index).
    cells: Vec<Option<u32>>,
    /// The record the image's site table fills (`sites`), once its functions are compiled.
    pub(super) sites: Option<u32>,
    /// The record of the image's root table (`roots`), which `finish_roots` fills once every cell is named.
    roots: Option<u32>,
    /// The global value of each record in the function `symbols_of` names (`symbol`): one per record and
    /// function, so each use's address is the same instruction, which the optimizer merges.
    symbols: Vec<Option<ir::GlobalValue>>,
    symbols_of: Option<ir::UserFuncName>,
    /// The record of each dispatch table (`table`), by its functions, each once.
    tables: BTreeMap<Vec<u32>, u32>,
}

impl Data {
    /// The address of `bytes` in the entry `builder` emits.
    pub(super) fn address(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        bytes: Vec<u8>,
        pointer: ir::Type,
    ) -> ir::Value {
        self.aligned(builder, bytes, 1, pointer)
    }

    /// The address of `bytes` read as words (word-aligned): a value every evaluation of its literal shares.
    pub(crate) fn words(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        bytes: Vec<u8>,
        pointer: ir::Type,
    ) -> ir::Value {
        self.aligned(builder, bytes, u64::from(pointer.bytes()), pointer)
    }

    /// The address of read-only `bytes` at `alignment` at least, one record per distinct bytes over the whole entry.
    pub(crate) fn aligned(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        bytes: Vec<u8>,
        alignment: u64,
        pointer: ir::Type,
    ) -> ir::Value {
        let records = &mut self.records;
        let index = *self.index.entry(bytes).or_insert_with_key(|bytes| {
            records.push(NativeData {
                name: format!("quench_strict_bytes_{}", records.len()),
                // An empty record still has an address: a byte no call reads.
                bytes: if bytes.is_empty() {
                    vec![0]
                } else {
                    bytes.clone()
                },
                alignment,
                writable: false,
                function_addresses: Vec::new(),
                data_addresses: Vec::new(),
            });
            (records.len() - 1) as u32
        });
        if let Some(record) = self.records.get_mut(index as usize) {
            record.alignment = record.alignment.max(alignment);
        }
        self.symbol(builder, index, pointer)
    }

    /// The address of a read-only table of the addresses of `functions` (module function indices), one word each,
    /// one record per distinct table over the whole entry.
    pub(crate) fn table(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        functions: Vec<u32>,
        pointer: ir::Type,
    ) -> ir::Value {
        let records = &mut self.records;
        let word = pointer.bytes() as usize;
        let index = *self
            .tables
            .entry(functions)
            .or_insert_with_key(|functions| {
                let function_addresses = functions
                    .iter()
                    .enumerate()
                    .map(|(at, function)| NativeFunctionAddress {
                        offset: (at * word) as u32,
                        function: *function,
                    })
                    .collect();
                records.push(NativeData {
                    name: format!("quench_strict_table_{}", records.len()),
                    bytes: vec![0; functions.len().max(1) * word],
                    alignment: word as u64,
                    writable: false,
                    function_addresses,
                    data_addresses: Vec::new(),
                });
                (records.len() - 1) as u32
            });
        self.symbol(builder, index, pointer)
    }

    /// The address of writable record `key` of `bytes` zero bytes (word-aligned), one record per key over the
    /// whole entry: a closed program's static storage, as a closure's own fields.
    pub(crate) fn cell(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        key: u32,
        bytes: usize,
        pointer: ir::Type,
    ) -> ir::Value {
        if self.cells.len() <= key as usize {
            self.cells.resize(key as usize + 1, None)
        }
        let records = &mut self.records;
        let index = *self.cells[key as usize].get_or_insert_with(|| {
            records.push(NativeData {
                name: format!("quench_strict_cell_{key}"),
                bytes: vec![0; bytes.max(1)],
                alignment: std::mem::size_of::<u64>() as u64,
                writable: true,
                function_addresses: Vec::new(),
                data_addresses: Vec::new(),
            });
            (records.len() - 1) as u32
        });
        self.symbol(builder, index, pointer)
    }

    /// The address of the image's root table: a count, then each writable record's start and end
    /// (`collector::quench_heap_start`), which `finish_roots` fills once the entry's functions name every cell.
    pub(crate) fn roots(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        pointer: ir::Type,
    ) -> ir::Value {
        let records = &mut self.records;
        let index = *self.roots.get_or_insert_with(|| {
            records.push(NativeData {
                name: "quench_residual_roots".to_owned(),
                bytes: Vec::new(),
                alignment: std::mem::size_of::<u64>() as u64,
                writable: false,
                function_addresses: Vec::new(),
                data_addresses: Vec::new(),
            });
            (records.len() - 1) as u32
        });
        self.symbol(builder, index, pointer)
    }

    /// Fills the root table (`roots`) with every writable record's start and end.
    pub(crate) fn finish_roots(&mut self) {
        /// Words of a range in the root table: its start and end.
        const RANGE_WORDS: usize = 2;
        let Some(table) = self.roots else { return };
        let word = std::mem::size_of::<u64>();
        let cells: Vec<(u32, usize)> = self
            .records
            .iter()
            .enumerate()
            .filter(|(_, record)| record.writable)
            .map(|(index, record)| (index as u32, record.bytes.len()))
            .collect();
        let mut bytes = vec![0; word * (1 + RANGE_WORDS * cells.len())];
        bytes[..word].copy_from_slice(&(cells.len() as u64).to_ne_bytes());
        let mut addresses = Vec::new();
        for (at, (data, length)) in cells.into_iter().enumerate() {
            let offset = (word * (1 + RANGE_WORDS * at)) as u32;
            addresses.push(NativeDataAddress {
                offset,
                data,
                addend: 0,
            });
            addresses.push(NativeDataAddress {
                offset: offset + word as u32,
                data,
                addend: length as i64,
            });
        }
        if let Some(record) = self.records.get_mut(table as usize) {
            record.bytes = bytes;
            record.data_addresses = addresses;
        }
    }

    /// The address of the image's site table (`jit_backend::code_sites`), a record the link fills once every function
    /// is compiled: one per image.
    pub(crate) fn sites(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        pointer: ir::Type,
    ) -> ir::Value {
        let records = &mut self.records;
        let index = *self.sites.get_or_insert_with(|| {
            records.push(NativeData {
                name: "quench_residual_sites".to_owned(),
                bytes: vec![0; quench_runtime::vm::jit_backend::site_layout::HEADER_BYTES],
                alignment: std::mem::size_of::<u64>() as u64,
                writable: false,
                function_addresses: Vec::new(),
                data_addresses: Vec::new(),
            });
            (records.len() - 1) as u32
        });
        self.symbol(builder, index, pointer)
    }

    /// The address of data record `index` in the function `builder` emits. The record's global value
    /// is declared once per function, so repeated uses name the same address.
    /// Forgets the symbols declared in the function being built, which an aborted attempt declared in a function that
    /// is thrown away: the retry, of the same name, declares its own.
    pub(crate) fn forget_symbols(&mut self) {
        self.symbols_of = None;
        self.symbols.clear();
    }

    fn symbol(
        &mut self,
        builder: &mut FunctionBuilder<'_>,
        index: u32,
        pointer: ir::Type,
    ) -> ir::Value {
        if self.symbols_of.as_ref() != Some(&builder.func.name) {
            self.symbols_of = Some(builder.func.name.clone());
            self.symbols.clear();
        }
        let at = index as usize;
        if self.symbols.len() <= at {
            self.symbols.resize(at + 1, None);
        }
        let symbol = match self.symbols[at] {
            Some(symbol) => symbol,
            None => {
                let name = builder
                    .func
                    .declare_imported_user_function(ir::UserExternalName::new(
                        NATIVE_DATA_NAMESPACE,
                        index,
                    ));
                let symbol = builder.create_global_value(ir::GlobalValueData::Symbol {
                    name: ir::ExternalName::user(name),
                    offset: ir::Imm64::new(0),
                    colocated: true,
                    tls: false,
                });
                self.symbols[at] = Some(symbol);
                symbol
            }
        };
        code::data_address(builder, pointer, symbol)
    }
}
