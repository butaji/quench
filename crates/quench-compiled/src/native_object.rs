//! Object publication: native functions (Cranelift IR, or code an AOT image already relocated)
//! and data, with the entry table `NativeJsProgram::from_linked_image` reads.

pub mod fold;
pub mod leaves;
pub use leaves::LeafSplicer;
pub mod module;
mod parallel;
use module::define_code;
pub use module::{
    NativeCode, NativeJsModule, NativeReloc, lower_native_js_module, lower_native_js_module_for,
};

use cranelift_codegen::ir;
use cranelift_module::{DataDescription, Linkage, Module};
use cranelift_object::{ObjectBuilder, ObjectModule};
use quench_emit::jit_backend::CompileLevel;

/// Cranelift Module's function namespace. Indices refer to declaration order,
/// including imports; these are symbolic identities, never process addresses.
pub const NATIVE_FUNCTION_NAMESPACE: u32 = 0;

/// Cranelift Module's data namespace; indices refer to data declaration order.
pub const NATIVE_DATA_NAMESPACE: u32 = 1;

/// Adjacent addresses are compared in pairs.
const NATIVE_ADDRESS_PAIR: usize = 2;

/// A pointer-sized function address, resolved by the system linker.
pub struct NativeFunctionAddress {
    pub offset: u32,
    /// Index in the module's function declaration order, including imports.
    pub function: u32,
}

/// A pointer-sized address of another data record plus `addend`, resolved by the system linker.
pub struct NativeDataAddress {
    pub offset: u32,
    /// Index in the module's data declaration order.
    pub data: u32,
    pub addend: i64,
}

/// Linker-owned program constants, assets, or writable native storage.
pub struct NativeData {
    pub name: String,
    pub bytes: Vec<u8>,
    pub alignment: u64,
    pub writable: bool,
    pub function_addresses: Vec<NativeFunctionAddress>,
    pub data_addresses: Vec<NativeDataAddress>,
}

/// A symbol's signature has one authority: its definition, or its import.
// A module holds one entry per symbol and emits each once; most are definitions, so
// boxing them would add an allocation per function to save space on a few imports.
#[allow(clippy::large_enum_variant)]
pub enum NativeFunction {
    Definition {
        name: String,
        function: ir::Function,
        /// The Cranelift level the body compiles at: `Quick` for code that runs once, else the module's own.
        level: CompileLevel,
    },
    Code(NativeCode),
    Import {
        name: String,
        signature: ir::Signature,
    },
}

/// Emit a host-native relocatable object without allocating executable memory.
/// All symbols are declared before compilation so recursion and forward calls
/// resolve through the same table. The system linker performs final placement.
pub fn emit_native_object(
    module_name: &str,
    functions: Vec<NativeFunction>,
) -> Result<Vec<u8>, String> {
    emit_native_module(module_name, functions, Vec::new())
}

/// Publish native functions and data together, resolving symbolic references
/// through their respective declaration namespaces before execution.
pub fn emit_native_module(
    module_name: &str,
    functions: Vec<NativeFunction>,
    data: Vec<NativeData>,
) -> Result<Vec<u8>, String> {
    emit_native_module_for(
        module_name,
        functions,
        data,
        &quench_runtime::vm::native_code::NativeTarget::default(),
    )
}

/// Publish a module as an object for `target`. The triple picks the object format (ELF,
/// Mach-O, COFF); the baseline picks the instructions.
pub fn emit_native_module_for(
    module_name: &str,
    functions: Vec<NativeFunction>,
    data: Vec<NativeData>,
    target: &quench_runtime::vm::native_code::NativeTarget,
) -> Result<Vec<u8>, String> {
    let isa = quench_emit::jit_backend::relocatable_isa(target)?;
    emit_native_module_with_sites(module_name, functions, data, isa.clone(), isa, None)
}

/// The object of `functions`, whose leaves are spliced in (`inline_leaves`, or `LeafSplicer` as each was defined),
/// compiled for `isa`, except the bodies at `CompileLevel::Quick`, which compile for `quick` (the same target at
/// that level, `jit_backend::relocatable_isa_level`). Data record `sites` (where given) is filled with the defined
/// functions' site table (`jit_backend::code_sites`), which an image's unwinder reads.
pub fn emit_native_module_with_sites(
    module_name: &str,
    mut functions: Vec<NativeFunction>,
    mut data: Vec<NativeData>,
    isa: cranelift_codegen::isa::OwnedTargetIsa,
    quick: cranelift_codegen::isa::OwnedTargetIsa,
    sites: Option<usize>,
) -> Result<Vec<u8>, String> {
    let builder = ObjectBuilder::new(
        isa.clone(),
        module_name,
        cranelift_module::default_libcall_names(),
    )
    .map_err(|error| error.to_string())?;
    let mut module = ObjectModule::new(builder);
    leaves::inline_leaves(&mut functions, &*isa)?;
    let representatives = fold::fold(&mut functions);
    let symbols = declare_native_functions(&mut module, &functions, &representatives)?;
    let data_symbols = declare_native_data(&mut module, &data)?;
    let declared = (&symbols[..], &representatives[..]);
    let isas = (&*isa, &*quick);
    let code_sites =
        define_native_bodies(&mut module, isas, functions, declared, data_symbols.len())?;
    record_code_sites(&mut data, sites, &code_sites);
    let data_ids = data_symbols.clone();
    for (id, item) in data_symbols.into_iter().zip(data) {
        define_native_data(&mut module, &*isa, &symbols, &data_ids, id, item)?;
    }
    module.finish().emit().map_err(|error| error.to_string())
}

/// The site table of one defined function, by its declaration index.
type DefinedSites = (u32, quench_emit::jit_backend::code_sites::CodeSites);

/// Defines the bodies of `functions` in layout order (`partition_bodies`): the IR definitions compiled on workers
/// (`parallel`), then the coded functions. Each definition's site table is recorded in that same order.
fn define_native_bodies(
    module: &mut ObjectModule,
    isas: parallel::Isas<'_>,
    functions: Vec<NativeFunction>,
    (symbols, representatives): (&[cranelift_module::FuncId], &[usize]),
    data_count: usize,
) -> Result<Vec<DefinedSites>, String> {
    let (codes, definitions) = partition_bodies(functions, (symbols, representatives), data_count)?;
    let mut code_sites = Vec::new();
    for (at, body) in parallel::compile_all(isas, definitions)? {
        code_sites.push(define_compiled(module, symbols[at], at, body)?);
    }
    for (index, code) in codes {
        define_code(module, symbols[index], code)?;
    }
    Ok(code_sites)
}

/// The bodies `define_native_bodies` defines: the coded functions by declaration index, and the checked IR
/// definitions that fold into no earlier one, each with its symbol. The definitions are in layout order: the
/// bodies that loop before the bodies that run once (`runs_once`), each group in declaration order. Cranelift
/// appends a defined function to `.text` in the order it is defined, so this order is the image's.
fn partition_bodies(
    functions: Vec<NativeFunction>,
    (symbols, representatives): (&[cranelift_module::FuncId], &[usize]),
    data_count: usize,
) -> Result<(Vec<(usize, NativeCode)>, Vec<parallel::Definition>), String> {
    let mut codes = Vec::new();
    let mut definitions = Vec::new();
    for (index, definition) in functions.into_iter().enumerate() {
        match definition {
            NativeFunction::Code(code) => codes.push((index, code)),
            NativeFunction::Definition { .. } if representatives[index] != index => {}
            NativeFunction::Definition { name, function, level } => {
                check_native_references(&name, &function, symbols.len(), data_count)?;
                definitions.push((index, name, symbols[index], function, level));
            }
            NativeFunction::Import { .. } => {}
        }
    }
    definitions.sort_by_key(|(_, _, _, _, level)| runs_once(*level));
    Ok((codes, definitions))
}

/// Whether a body compiled at `level` runs once, so is laid out after the bodies that loop: `Quick` is the level
/// `Temperature::Once` takes (`aot::projection::temperature`).
fn runs_once(level: CompileLevel) -> bool {
    level == CompileLevel::Quick
}

/// Defines one compiled function's bytes under its symbol: its declaration index with its site table.
fn define_compiled(
    module: &mut ObjectModule,
    id: cranelift_module::FuncId,
    index: usize,
    body: parallel::Compiled,
) -> Result<DefinedSites, String> {
    module
        .define_function_bytes(id, body.alignment, &body.bytes, &body.relocations)
        .map_err(|error| format!("{}: {error}", body.name))?;
    Ok((index as u32, body.sites))
}

/// Fills the data record `sites` names, where one is given, with the site table of the defined functions,
/// which an image's unwinder reads.
fn record_code_sites(data: &mut [NativeData], sites: Option<usize>, code_sites: &[DefinedSites]) {
    if let Some(record) = sites.and_then(|at| data.get_mut(at)) {
        let (bytes, addresses) =
            quench_emit::jit_backend::code_sites::site_table(code_sites);
        record.bytes = bytes;
        record.function_addresses = addresses
            .into_iter()
            .map(|(offset, function)| NativeFunctionAddress { offset, function })
            .collect();
    }
}

/// Declares every function (defined, coded or imported) in order, so that its index names its symbol.
fn declare_native_functions(
    module: &mut ObjectModule,
    functions: &[NativeFunction],
    representatives: &[usize],
) -> Result<Vec<cranelift_module::FuncId>, String> {
    let mut symbols = Vec::with_capacity(functions.len());
    for (index, function) in functions.iter().enumerate() {
        let folded = representatives[index] != index;
        let (name, signature, linkage) = declaration(function, folded);
        // Duplicate declarations would make declaration indices cease to name
        // their own symbols, so reject them even when signatures match.
        if module.get_name(name).is_some() {
            return Err(format!("duplicate native symbol: {name}"));
        }
        let declared = module
            .declare_function(name, linkage, signature)
            .map_err(|error| error.to_string())?;
        symbols.push(match folded {
            false => declared,
            true => symbols[representatives[index]],
        });
    }
    Ok(symbols)
}

/// The name, signature and linkage `function` is declared with. A `folded` definition is its representative's
/// symbol (`fold`); its own name stays declared, unreferenced, so each later index still names its own symbol.
fn declaration(function: &NativeFunction, folded: bool) -> (&String, &ir::Signature, Linkage) {
    match function {
        NativeFunction::Definition { name, function, .. } if folded => {
            (name, &function.signature, Linkage::Import)
        }
        NativeFunction::Definition { name, function, .. } => {
            (name, &function.signature, Linkage::Export)
        }
        NativeFunction::Code(code) => (&code.name, &code.signature, Linkage::Export),
        NativeFunction::Import { name, signature } => (name, signature, Linkage::Import),
    }
}

/// Declares every data record in order, after checking its alignment and name.
fn declare_native_data(
    module: &mut ObjectModule,
    data: &[NativeData],
) -> Result<Vec<cranelift_module::DataId>, String> {
    let mut data_symbols = Vec::with_capacity(data.len());
    for item in data {
        if !item.alignment.is_power_of_two() {
            return Err(format!(
                "{}: native data alignment must be a nonzero power of two",
                item.name
            ));
        }
        if module.get_name(&item.name).is_some() {
            return Err(format!("duplicate native symbol: {}", item.name));
        }
        data_symbols.push(
            module
                .declare_data(&item.name, Linkage::Export, item.writable, false)
                .map_err(|error| error.to_string())?,
        );
    }
    Ok(data_symbols)
}

/// Rejects a defined function's test-only names and any reference to an undeclared native function
/// or data record, or to a thread-local symbol.
fn check_native_references(
    name: &str,
    function: &ir::Function,
    function_count: usize,
    data_count: usize,
) -> Result<(), String> {
    if function
        .dfg
        .ext_funcs
        .values()
        .any(|external| matches!(external.name, ir::ExternalName::TestCase(_)))
    {
        return Err(format!("{name}: test-only external names cannot be linked"));
    }
    // Inlining leaves unused FuncRef/name declarations behind. Validate
    // actual instructions, not those non-emitted compilation records.
    for instruction in function
        .layout
        .blocks()
        .flat_map(|block| function.layout.block_insts(block))
    {
        match function.dfg.insts[instruction] {
            ir::InstructionData::UnaryGlobalValue {
                opcode: ir::Opcode::SymbolValue,
                global_value,
            } => {
                check_symbol_value(name, function, global_value, function_count, data_count)?;
            }
            ir::InstructionData::Call { func_ref, .. }
            | ir::InstructionData::TryCall { func_ref, .. }
            | ir::InstructionData::FuncAddr { func_ref, .. } => {
                check_call_target(name, function, func_ref, function_count)?;
            }
            _ => {}
        }
    }
    Ok(())
}

/// Checks a symbol's global value: its target is linkable and declared, and not thread-local.
fn check_symbol_value(
    name: &str,
    function: &ir::Function,
    global_value: ir::GlobalValue,
    function_count: usize,
    data_count: usize,
) -> Result<(), String> {
    let ir::GlobalValueData::Symbol {
        name: target, tls, ..
    } = &function.global_values[global_value]
    else {
        return Ok(());
    };
    if matches!(target, ir::ExternalName::TestCase(_)) {
        return Err(format!("{name}: test-only external names cannot be linked"));
    }
    if let ir::ExternalName::User(reference) = target {
        let target = &function.params.user_named_funcs()[*reference];
        let declared = match target.namespace {
            NATIVE_FUNCTION_NAMESPACE => (target.index as usize) < function_count,
            NATIVE_DATA_NAMESPACE => (target.index as usize) < data_count,
            _ => false,
        };
        if !declared {
            return Err(format!(
                "{name}: undeclared native function or data {target}"
            ));
        }
    }
    if *tls {
        return Err(format!(
            "{name}: thread-local native symbols are not declared"
        ));
    }
    Ok(())
}

/// Checks a call's target: a declared native function, and not a data or private symbol.
fn check_call_target(
    name: &str,
    function: &ir::Function,
    func_ref: ir::FuncRef,
    function_count: usize,
) -> Result<(), String> {
    if let ir::ExternalName::User(reference) = function.dfg.ext_funcs[func_ref].name {
        let target = &function.params.user_named_funcs()[reference];
        if target.namespace != NATIVE_FUNCTION_NAMESPACE {
            return Err(format!(
                "{name}: data or private symbol {target} cannot be called as a function"
            ));
        }
        if target.index as usize >= function_count {
            return Err(format!("{name}: undeclared native function {target}"));
        }
    }
    Ok(())
}

/// Defines one data record: its bytes, its alignment and its function and data addresses, which
/// must lie within the record and name declared symbols.
fn define_native_data(
    module: &mut ObjectModule,
    isa: &dyn cranelift_codegen::isa::TargetIsa,
    symbols: &[cranelift_module::FuncId],
    data_ids: &[cranelift_module::DataId],
    id: cranelift_module::DataId,
    item: NativeData,
) -> Result<(), String> {
    let pointer_bytes = usize::from(isa.pointer_bytes());
    check_native_data(&item, symbols.len(), data_ids.len(), pointer_bytes)?;
    let mut description = DataDescription::new();
    // Writable zeros take no bytes of the object: zero-initialized storage (`.bss`), which the loader clears.
    let zeros = item.writable && item.bytes.iter().all(|byte| *byte == 0);
    match zeros {
        true => description.define_zeroinit(item.bytes.len()),
        false => description.define(item.bytes.into_boxed_slice()),
    }
    description.set_align(item.alignment);
    for address in item.function_addresses {
        let function =
            module.declare_func_in_data(symbols[address.function as usize], &mut description);
        description.write_function_addr(address.offset, function);
    }
    for address in item.data_addresses {
        let data = module.declare_data_in_data(data_ids[address.data as usize], &mut description);
        description.write_data_addr(address.offset, data, address.addend);
    }
    module
        .define_data(id, &description)
        .map_err(|error| error.to_string())?;
    Ok(())
}

/// Checks a data record's addresses: no two overlap, and each one lies within the record and names
/// a declared symbol.
fn check_native_data(
    item: &NativeData,
    symbol_count: usize,
    data_count: usize,
    pointer_bytes: usize,
) -> Result<(), String> {
    let mut offsets: Vec<_> = item
        .function_addresses
        .iter()
        .map(|address| address.offset)
        .chain(item.data_addresses.iter().map(|address| address.offset))
        .collect();
    offsets.sort_unstable();
    if offsets
        .windows(NATIVE_ADDRESS_PAIR)
        .any(|pair| u64::from(pair[0]) + pointer_bytes as u64 > u64::from(pair[1]))
    {
        return Err(format!("{}: native function addresses overlap", item.name));
    }
    for address in &item.data_addresses {
        if address.data as usize >= data_count {
            return Err(format!("{}: undeclared native data address", item.name));
        }
        if (address.offset as usize)
            .checked_add(pointer_bytes)
            .is_none_or(|end| end > item.bytes.len())
        {
            return Err(format!("{}: native data address exceeds data", item.name));
        }
    }
    check_function_addresses(item, symbol_count, pointer_bytes)
}

/// Checks each function address of a data record: it names a declared symbol and lies within the record.
fn check_function_addresses(
    item: &NativeData,
    symbol_count: usize,
    pointer_bytes: usize,
) -> Result<(), String> {
    for address in &item.function_addresses {
        if address.function as usize >= symbol_count {
            return Err(format!("{}: undeclared native function address", item.name));
        }
        if (address.offset as usize)
            .checked_add(pointer_bytes)
            .is_none_or(|end| end > item.bytes.len())
        {
            return Err(format!(
                "{}: native function address exceeds data",
                item.name
            ));
        }
    }
    Ok(())
}

