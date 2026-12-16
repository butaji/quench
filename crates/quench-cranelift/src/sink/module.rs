//! Module sink: finished functions and data go into a `cranelift_module` module. The u-jit
//! instance is a `JITModule` whose functions are finalized and called in place; the AOT instance
//! is an `ObjectModule` emitted as one object file. Blocks are exported so that objects link
//! against each other; edges are imported from the runtime; cells and static data are local.

use std::collections::HashMap;

use cranelift_codegen::Context;
use cranelift_codegen::ir::{FuncRef, Function, GlobalValue, Signature};
use cranelift_codegen::isa::TargetIsa;
use cranelift_jit::JITModule;
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module, ModuleError};
use cranelift_object::{ObjectModule, object};

use super::{CompileError, Sink};

/// Errors from [`ModuleSink::<ObjectModule>::finish`].
#[derive(Debug)]
pub enum ObjectError {
    /// Functions or declarations that did not make it into the module.
    Compile(Vec<CompileError>),
    /// The object writer failed.
    Emit(object::write::Error),
}

/// Places the functions and data of one program into a Cranelift module.
pub struct ModuleSink<M: Module> {
    module: M,
    names: HashMap<u32, String>,
    functions: HashMap<u32, FuncId>,
    cells: HashMap<u32, DataId>,
    data_count: u32,
    errors: Vec<CompileError>,
}

impl<M: Module> ModuleSink<M> {
    /// Wrap a module the caller built for its target. The module owns the target ISA.
    pub fn new(module: M) -> Self {
        Self {
            module,
            names: HashMap::new(),
            functions: HashMap::new(),
            cells: HashMap::new(),
            data_count: 0,
            errors: Vec::new(),
        }
    }

    /// Name block `id` `symbol` in the module instead of `quench_block_{id}`. Used before the
    /// block is lowered, so the function is exported under that symbol.
    pub fn name_block(&mut self, id: u32, symbol: &str) {
        self.names.insert(id, symbol.to_owned());
    }

    /// The module, with the functions and data defined so far.
    pub fn module(&self) -> &M {
        &self.module
    }

    /// Functions that the module refused, in definition order.
    pub fn errors(&self) -> &[CompileError] {
        &self.errors
    }

    /// Number of blocks whose function is defined in the module.
    pub fn defined(&self) -> usize {
        self.functions.len()
    }

    /// Give back the module, with everything defined in it.
    pub fn into_module(self) -> M {
        self.module
    }

    /// The symbol of block `id`: its explicit name if one was given, else `quench_block_{id}`.
    fn block_symbol(&self, id: u32) -> String {
        self.names
            .get(&id)
            .cloned()
            .unwrap_or_else(|| format!("quench_block_{id}"))
    }

    /// Declare a function; repeated declarations of one name resolve to the same id.
    fn declare_function(&mut self, name: &str, linkage: Linkage, signature: &Signature) -> FuncId {
        self.module
            .declare_function(name, linkage, signature)
            .expect("the lowering declares each block and edge with one signature")
    }

    /// Declare and define a zero-initialized, writable static data object of `bytes` bytes.
    fn define_zeroed(&mut self, name: &str, bytes: usize) -> DataId {
        let data = self
            .module
            .declare_data(name, Linkage::Local, true, false)
            .expect("data symbols are unique by construction");
        let mut description = DataDescription::new();
        description.define_zeroinit(bytes);
        self.module
            .define_data(data, &description)
            .expect("a data symbol is defined once");
        data
    }

    /// The data object of cell `id`, defined on first use as one zeroed pointer.
    fn cell_data(&mut self, id: u32) -> DataId {
        if let Some(&data) = self.cells.get(&id) {
            return data;
        }
        let pointer = usize::from(self.module.target_config().pointer_bytes());
        let data = self.define_zeroed(&format!("quench_cell_{id}"), pointer);
        self.cells.insert(id, data);
        data
    }
}

impl ModuleSink<JITModule> {
    /// Finalize every defined function, so that [`Self::entry`] yields callable code.
    pub fn finalize(&mut self) -> Result<(), ModuleError> {
        self.module.finalize_definitions()
    }

    /// Address of the entry of block `block`'s function, once finalized; `None` when the block
    /// is not defined.
    pub fn entry(&self, block: u32) -> Option<*const u8> {
        let func_id = self.functions.get(&block)?;
        Some(self.module.get_finalized_function(*func_id))
    }
}

impl ModuleSink<ObjectModule> {
    /// Finalize the module and return the object file bytes.
    pub fn finish(self) -> Result<Vec<u8>, ObjectError> {
        if !self.errors.is_empty() {
            return Err(ObjectError::Compile(self.errors));
        }
        self.module.finish().emit().map_err(ObjectError::Emit)
    }
}

impl<M: Module> Sink for ModuleSink<M> {
    fn direct(&mut self, func: &mut Function, id: u32, signature: &Signature) -> FuncRef {
        let symbol = self.block_symbol(id);
        let func_id = self.declare_function(&symbol, Linkage::Export, signature);
        self.module.declare_func_in_func(func_id, func)
    }

    fn edge(&mut self, func: &mut Function, id: u32, signature: &Signature) -> FuncRef {
        let symbol = format!("quench_edge_{id}");
        let func_id = self.declare_function(&symbol, Linkage::Import, signature);
        self.module.declare_func_in_func(func_id, func)
    }

    fn cell(&mut self, func: &mut Function, id: u32) -> GlobalValue {
        let data = self.cell_data(id);
        self.module.declare_data_in_func(data, func)
    }

    fn data(&mut self, func: &mut Function, bytes: u32) -> GlobalValue {
        let index = self.data_count;
        self.data_count += 1;
        let data = self.define_zeroed(&format!("quench_data_{index}"), bytes as usize);
        self.module.declare_data_in_func(data, func)
    }

    fn define(&mut self, _isa: &dyn TargetIsa, id: u32, func: Function) {
        let symbol = self.block_symbol(id);
        let mut ctx = Context::for_function(func);
        let outcome = self
            .module
            .declare_function(&symbol, Linkage::Export, &ctx.func.signature)
            .and_then(|func_id| {
                self.module
                    .define_function(func_id, &mut ctx)
                    .map(|()| func_id)
            });
        match outcome {
            Ok(func_id) => {
                self.functions.insert(id, func_id);
            }
            Err(error) => self.errors.push(CompileError::Module { block: id, error }),
        }
    }
}
