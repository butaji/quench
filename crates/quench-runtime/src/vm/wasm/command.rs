//! A process can supply a scalar argument and observe the returned integer.
//! The module describes the entire initial store. No instance or start code
//! runs while the compiler learns these facts.
use super::{ProgramId, Vm};
use crate::{ResidualProgram, SystemHost, WasmBindingType, WasmModule, WasmType};

/// The sole exported function of a self-contained scalar module. Its memory
/// starts zeroed, is unshared, and needs no imported bindings or initializers.
pub struct Command {
    module: WasmModule,
    index: u32,
    bytes: usize,
}

impl Command {
    pub fn bind(module: WasmModule) -> Result<Self, &'static str> {
        if module.start.is_some()
            || !module.imports().is_empty()
            // Memory commands address their binding at slot zero.
            || (!module.globals.is_empty() && !module.memories.is_empty())
            || module.globals.iter().any(|global| global.immutable_i32().is_none())
            // Replay must discharge all private table uses at this entry.
            || (module.replay.is_none() && (!module.tables.is_empty() || !module.elements.is_empty()))
            || !module.tags.is_empty()
            || !module.data.is_empty()
        {
            return Err("Wasm command requires instance initialization");
        }
        let [export] = module.exports() else {
            return Err("expected one Wasm export");
        };
        if export.kind != wasmparser::ExternalKind::Func {
            return Err("expected a Wasm function");
        }
        let index = export.index;
        let function = module.function(index).ok_or("unknown Wasm function")?;
        let signature = function.signature();
        if signature.params.as_slice() != [WasmType::I32]
            || signature.results.as_slice() != [WasmType::I32]
        {
            return Err("expected Wasm signature (i32) -> i32");
        }
        let bytes = match &*module.memories {
            [] => 0,
            [memory] if !memory.ty.shared && !memory.ty.memory64 && memory.ty.initial <= 1 => {
                memory.byte_length().ok_or("unsupported Wasm memory")?
            }
            _ => return Err("expected at most one private initial Wasm page"),
        };
        // This edge owns the instance for one invocation. A reusable
        // instance can expose its memory even without a memory export.
        let module = match module.replay.as_deref() {
            Some(code) => crate::Engine::lower_memory_body(
                "wasm-instance", code, module.types(), &module.memories[0], Some(index as usize),
            ).map_err(|_| "invalid isolated Wasm entry")?,
            None => module,
        };
        Ok(Self {
            module,
            index,
            bytes,
        })
    }

    /// Run the same isolated body in the current runtime tier. No instance
    /// handle escapes the call, including on a trap.
    pub fn invoke<H: crate::Host>(&self, runtime: &mut crate::Runtime<H>, input: i32)
        -> Result<Option<crate::WasmValue>, crate::JsError>
    {
        let instance = runtime.instantiate_wasm_module(&self.module)?;
        let result = runtime.invoke_wasm(&instance, self.index, &[crate::WasmValue::I32(input)]);
        runtime.release_wasm(instance);
        result
    }

    pub fn program(&self) -> &ResidualProgram {
        self.module.residual()
    }
    pub fn index(&self) -> u32 {
        self.index
    }
    pub fn bytes(&self) -> usize {
        self.bytes
    }

    /// Borrow the same materialized constants and signature authority as
    /// interpreter entry. Registration never invokes a guest function.
    pub fn with_program<T>(
        &self,
        use_program: impl FnOnce(&Vm, ProgramId, &[WasmBindingType]) -> Result<T, String>,
    ) -> Result<T, String> {
        let mut vm = Vm::new_static(SystemHost);
        let id = vm
            .register_wasm_program(&self.module)
            .map_err(|error| error.to_string())?;
        let memory = self
            .module
            .memories
            .first()
            .map(|m| WasmBindingType::Memory {
                ty: m.ty,
                direct: true,
            });
        use_program(&vm, id, memory.as_slice())
    }
}

/// The process convention is independent of how a stage represents i32.
/// A failed invocation exits before the output edge.
pub trait Process {
    type Int;
    type Error;
    fn argument(&mut self, index: u32) -> Self::Int;
    fn invoke(&mut self, argument: Self::Int) -> Result<Self::Int, Self::Error>;
    fn line(&mut self, value: Self::Int);
}

impl Command {
    pub fn run<P: Process>(&self, process: &mut P) -> Result<(), P::Error> {
        let input = process.argument(2);
        let result = process.invoke(input)?;
        process.line(result);
        Ok(())
    }
}
