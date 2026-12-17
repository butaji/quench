//! Lazily lowered modules: the kept code section and the record each first call lowers.

use crate::wasm::unsupported::WasmUnsupported;
use super::*;
use quench_stack::lazy::Block;
mod private_calls;

/// The code section of a module whose functions lower on their first calls, kept so each
/// body can be read again: one copy of its bytes and each body's range in them.
pub struct WasmLazyCode {
    bytes: Box<[u8]>,
    /// The module offset of `bytes[0]`.
    base: usize,
    calls: private_calls::PrivateCalls,
    bodies: Box<[WasmLazyBody]>,
}

/// A defined function's declared type and its body's module range.
#[derive(Clone, Copy)]
pub struct WasmLazyBody {
    pub ty: u32,
    pub start: u32,
    pub end: u32,
}

impl WasmLazyCode {
    /// `bytes` are the module's from offset `base` on and hold every body in `bodies`.
    #[inline]
    pub fn new(bytes: Box<[u8]>, base: usize, bodies: Vec<WasmLazyBody>) -> Self {
        Self {
            bytes,
            base,
            bodies: bodies.into(),
            calls: Default::default(),
        }
    }

    /// Each defined function's declared callable type, in module order.
    #[inline]
    pub(super) fn callable_types(&self) -> Vec<WasmCallableType> {
        self.bodies
            .iter()
            .map(|body| WasmCallableType::Declared(body.ty))
            .collect()
    }

    fn body(&self, index: usize) -> Result<wasmparser::FunctionBody<'_>, Diagnostic> {
        let body = self
            .bodies
            .get(index)
            .ok_or_else(|| Diagnostic::unsupported("wasm", WasmUnsupported::UnknownFunctionBody))?;
        let start = (body.start as usize).checked_sub(self.base);
        let bytes = start.and_then(|start| self.bytes.get(start..body.end as usize - self.base));
        let bytes = bytes.ok_or_else(|| {
            Diagnostic::unsupported("wasm", WasmUnsupported::FunctionBodyOutsideCode)
        })?;
        Ok(wasmparser::FunctionBody::new(
            wasmparser::BinaryReader::new(bytes, body.start as usize),
        ))
    }
}

impl<'b> inline::SourceTable<'b, wasmparser::OperatorsReader<'b>> for &'b WasmLazyCode {
    fn count(&self) -> usize {
        self.bodies.len()
    }

    fn locals(&self, index: usize) -> Result<Vec<wasmparser::ValType>, Diagnostic> {
        let error = |message: WasmUnsupported| Diagnostic::unsupported("wasm", message);
        let mut locals = Vec::new();
        let reader = self
            .body(index)?
            .get_locals_reader()
            .map_err(|error| Diagnostic::unsupported("wasm", WasmUnsupported::Foreign(error.to_string())))?;
        for local in reader {
            let (count, ty) =
                local.map_err(|error| Diagnostic::unsupported("wasm", WasmUnsupported::Foreign(error.to_string())))?;
            let length = usize::try_from(count)
                .ok()
                .and_then(|count| locals.len().checked_add(count))
                .filter(|length| *length <= usize::from(u16::MAX))
                .ok_or_else(|| error(WasmUnsupported::TooManyFunctionLocals))?;
            locals.resize(length, ty);
        }
        Ok(locals)
    }

    fn operators(&self, index: usize) -> Result<wasmparser::OperatorsReader<'b>, Diagnostic> {
        let this: &'b WasmLazyCode = self;
        this.body(index)?
            .get_operators_reader()
            .map_err(|error| Diagnostic::unsupported("wasm", WasmUnsupported::Foreign(error.to_string())))
    }
}

/// The record of one lazily lowered function: its source is the function's index, and it
/// materializes against the module's state and the program's constants.
pub(crate) struct WasmLazyFunction;

impl Block for WasmLazyFunction {
    type Source = usize;
    type Ready = Function;
    type Ctx<'c> = (&'c WasmLazy, &'c [Constant]);
    type Error = Diagnostic;

    fn materialize(
        index: &usize,
        (lazy, program_constants): Self::Ctx<'_>,
    ) -> Result<Function, Diagnostic> {
        let index = *index;
        let sources: &WasmLazyCode = &lazy.code;
        let plan = inline::LeafPlan::resume(
            &lazy.name,
            &sources,
            inline::Bindings {
                memories: &lazy.memories,
                globals: lazy.globals.len(),
            },
            &lazy.facts,
        );
        let mut constants = lazy.constants.borrow_mut();
        let function = lazy.bindings().lower_defined(
            index,
            &plan,
            SignaturePool::Finished(&lazy.signatures),
            &mut constants,
            program_constants,
        )?;
        assert_eq!(
            constants.len(),
            program_constants.len(),
            "Wasm function {index} of {} interned a constant its compile did not",
            lazy.name
        );
        Ok(function)
    }
}

/// What a module whose functions lower on their first calls keeps to lower them: its code,
/// its inlining plan's decisions, and the constants and signatures its compile settled.
pub(crate) struct WasmLazy {
    pub(super) name: Rc<str>,
    pub(super) code: Rc<WasmLazyCode>,
    pub(super) facts: inline::PlanFacts,
    pub(super) constants: std::cell::RefCell<ConstantPool>,
    pub(super) signatures: Rc<WasmSignatures>,
    pub(super) globals: Rc<[WasmGlobal]>,
    pub(super) memories: Rc<[WasmMemory]>,
    pub(super) data: Rc<[WasmData]>,
    pub(super) tables: Rc<[WasmTable]>,
    pub(super) elements: Rc<[WasmElement]>,
    pub(super) tags: Rc<[WasmTag]>,
}

impl std::fmt::Debug for WasmLazy {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("WasmLazy")
            .field("name", &self.name)
            .field("functions", &self.code.bodies.len())
            .finish()
    }
}

impl WasmLazy {
    /// The module state the functions of this module read, as its compile left it.
    fn bindings(&self) -> ModuleBindings<'_> {
        ModuleBindings {
            name: &self.name,
            globals: &self.globals,
            memories: &self.memories,
            data: &self.data,
            tables: &self.tables,
            elements: &self.elements,
            tags: &self.tags,
        }
    }

    /// The raw WebAssembly code section bytes kept for lazy lowering.
    pub(crate) fn code_bytes_len(&self) -> usize {
        self.code.bytes.len()
    }

    /// The record of function `index`, lowered as the module's compile lowered it, against
    /// a program that holds `program_constants`.
    pub(crate) fn lower(&self, index: usize, program_constants: &[Constant]) -> Function {
        WasmLazyFunction::materialize(&index, (self, program_constants)).unwrap_or_else(|error| {
            panic!(
                "Wasm function {index} of {} lowered at compile but not again: {error:?}",
                self.name
            )
        })
    }
}
