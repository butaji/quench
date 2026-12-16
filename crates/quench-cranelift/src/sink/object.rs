//! AOT sink: functions and data go into a `cranelift_object` module that is emitted as one object
//! file. Blocks are exported so that objects link against each other; edges are imported from the
//! runtime; cells and static data are local to the object.

use std::collections::HashMap;

use cranelift_codegen::Context;
use cranelift_codegen::ir::{FuncRef, Function, GlobalValue, Signature};
use cranelift_codegen::isa::TargetIsa;
use cranelift_module::{DataDescription, DataId, FuncId, Linkage, Module};
use cranelift_object::{ObjectModule, object};

use super::{CompileError, Sink};

/// Errors from [`ObjectSink::finish`].
#[derive(Debug)]
pub enum ObjectError {
    /// Functions or declarations that did not make it into the module.
    Compile(Vec<CompileError>),
    /// The object writer failed.
    Emit(object::write::Error),
}

/// Emits the functions and data of one program into an object file.
pub struct ObjectSink {
    module: ObjectModule,
    names: HashMap<u32, String>,
    cells: HashMap<u32, DataId>,
    data_count: u32,
    errors: Vec<CompileError>,
}

impl ObjectSink {
    /// Wrap a module the caller built from an `ObjectBuilder`. The module owns the target ISA.
    pub fn new(module: ObjectModule) -> Self {
        Self {
            module,
            names: HashMap::new(),
            cells: HashMap::new(),
            data_count: 0,
            errors: Vec::new(),
        }
    }

    /// Name block `id` `symbol` in the object instead of `quench_block_{id}`. Used before the
    /// block is lowered, so the function is exported under that symbol.
    pub fn name_block(&mut self, id: u32, symbol: &str) {
        self.names.insert(id, symbol.to_owned());
    }

    /// Finalize the module and return the object file bytes.
    pub fn finish(self) -> Result<Vec<u8>, ObjectError> {
        if !self.errors.is_empty() {
            return Err(ObjectError::Compile(self.errors));
        }
        self.module.finish().emit().map_err(ObjectError::Emit)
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

    /// Declare and define a zero-initialized static data object of `bytes` bytes.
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

impl Sink for ObjectSink {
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
        let func_id = match self
            .module
            .declare_function(&symbol, Linkage::Export, &func.signature)
        {
            Ok(func_id) => func_id,
            Err(error) => {
                self.errors.push(CompileError::Module { block: id, error });
                return;
            }
        };
        let mut ctx = Context::for_function(func);
        if let Err(error) = self.module.define_function(func_id, &mut ctx) {
            self.errors.push(CompileError::Module { block: id, error });
        }
    }
}
