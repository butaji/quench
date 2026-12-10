//! Host and callable signatures and the import and body facts lowering consumes.

use super::{WasmSignature, WasmSignatures};

/// A host function's signature and, when its types name declarations, the signature pool of
/// the module whose import it satisfies, which owns them.
pub struct WasmHostSignature {
    pub signature: WasmSignature,
    pub(crate) owner: Option<std::rc::Rc<WasmSignatures>>,
}

impl std::fmt::Debug for WasmHostSignature {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.signature.fmt(formatter)
    }
}

impl std::ops::Deref for WasmHostSignature {
    type Target = WasmSignature;
    fn deref(&self) -> &WasmSignature {
        &self.signature
    }
}

impl WasmHostSignature {
    /// The declarations the signature's declared types resolve in.
    #[inline]
    pub(crate) fn declarations(&self) -> Option<&super::super::WasmTypes> {
        self.owner.as_deref().map(|owner| &owner.declarations)
    }
}

/// Binary callables retain their declaration identity. Embedding callables
/// declare an implicit final singleton function type from their signature.
#[derive(Clone, Debug)]
pub enum WasmCallableType {
    Declared(u32),
    Embedded(WasmSignature),
}
/// Expected import facts consumed into the canonical signature pool during lowering.
#[derive(Clone)]
pub struct WasmFunctionImport {
    pub exact: bool,
    pub ty: WasmCallableType,
    pub name: super::super::WasmImportName,
}

/// Frontend-validated facts and the decoded stream, consumed during lowering.
pub struct WasmFunctionBody<I> {
    pub ty: WasmCallableType,
    pub locals: Vec<wasmparser::ValType>,
    pub operators: I,
}
