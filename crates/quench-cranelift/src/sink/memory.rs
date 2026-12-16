//! u-jit sink: each finished function becomes code bytes plus relocations. No module, no linker:
//! the runtime places the bytes in executable memory and patches the relocations.

use cranelift_codegen::binemit::Reloc as CodeReloc;
use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::entity::PrimaryMap;
use cranelift_codegen::ir::immediates::Imm64;
use cranelift_codegen::ir::{
    ExtFuncData, ExternalName, FuncRef, Function, GlobalValue, GlobalValueData, Signature,
    UserExternalName, UserExternalNameRef,
};
use cranelift_codegen::isa::TargetIsa;
use cranelift_codegen::{CompiledCode, Context, MachReloc, RelocTarget};

use super::{CompileError, Sink};

/// User-name namespace of block functions; also the namespace of every function name lowering gives.
pub(crate) const NS_BLOCK: u32 = 0;
/// User-name namespace of runtime edges.
const NS_EDGE: u32 = 1;
/// User-name namespace of code cells.
const NS_CELL: u32 = 2;
/// User-name namespace of static data objects; the index is the data id.
const NS_DATA: u32 = 3;

/// What a relocation points at, in the quench namespaces.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// Function of block `N`.
    Block(u32),
    /// Runtime edge `N`.
    Edge(u32),
    /// Code cell `N`.
    Cell(u32),
    /// Static data object `N` (index into [`MemorySink::data_sizes`]).
    Data(u32),
}

impl Target {
    /// Decode a user name created by this sink. Only this sink names relocation targets.
    fn from_name(namespace: u32, index: u32) -> Self {
        match namespace {
            NS_BLOCK => Self::Block(index),
            NS_EDGE => Self::Edge(index),
            NS_CELL => Self::Cell(index),
            NS_DATA => Self::Data(index),
            _ => unreachable!("namespace {namespace} is not created by the memory sink"),
        }
    }
}

/// One patch site of a compiled function.
#[derive(Clone, Copy, Debug)]
pub struct Reloc {
    /// Byte offset of the patch site inside the function's code.
    pub offset: u32,
    /// How the site is patched (Cranelift's relocation kind).
    pub kind: CodeReloc,
    /// The quench entity the site refers to.
    pub target: Target,
    /// Constant added to the target's address.
    pub addend: i64,
}

/// Machine code of one block's function, with its patch sites.
#[derive(Clone, Debug)]
pub struct Compiled {
    /// Block whose function this is.
    pub id: u32,
    /// Position-dependent code bytes.
    pub bytes: Vec<u8>,
    /// Patch sites in `bytes`.
    pub relocs: Vec<Reloc>,
}

/// Compiles every finished function to memory-resident code.
#[derive(Debug, Default)]
pub struct MemorySink {
    compiled: Vec<Compiled>,
    data_sizes: Vec<u32>,
    errors: Vec<CompileError>,
}

impl MemorySink {
    /// An empty sink.
    pub fn new() -> Self {
        Self::default()
    }

    /// Successfully compiled functions, in definition order.
    pub fn compiled(&self) -> &[Compiled] {
        &self.compiled
    }

    /// Size in bytes of static data object `i`, indexed by the data id.
    pub fn data_sizes(&self) -> &[u32] {
        &self.data_sizes
    }

    /// Functions that failed to compile or place.
    pub fn errors(&self) -> &[CompileError] {
        &self.errors
    }
}

/// Reference to the user name `(namespace, index)` as a call target of `func`.
fn import(func: &mut Function, namespace: u32, index: u32, signature: &Signature) -> FuncRef {
    let signature = func.import_signature(signature.clone());
    let name = user_name(func, namespace, index);
    func.import_function(ExtFuncData {
        name,
        signature,
        colocated: false,
        patchable: false,
    })
}

/// Address of the user name `(namespace, index)` as a symbol of `func`.
fn symbol(func: &mut Function, namespace: u32, index: u32) -> GlobalValue {
    let name = user_name(func, namespace, index);
    func.create_global_value(GlobalValueData::Symbol {
        name,
        offset: Imm64::new(0),
        colocated: false,
        tls: false,
    })
}

/// External name `(namespace, index)` as declared in `func`.
fn user_name(func: &mut Function, namespace: u32, index: u32) -> ExternalName {
    let name = func.declare_imported_user_function(UserExternalName { namespace, index });
    ExternalName::user(name)
}

/// Compiled code of block `id`, or `None` when a relocation names no quench target.
fn compiled(
    id: u32,
    code: &CompiledCode,
    names: &PrimaryMap<UserExternalNameRef, UserExternalName>,
) -> Option<Compiled> {
    let relocs = code
        .buffer
        .relocs()
        .iter()
        .map(|reloc| target_reloc(reloc, names))
        .collect::<Option<Vec<_>>>()?;
    Some(Compiled {
        id,
        bytes: code.code_buffer().to_vec(),
        relocs,
    })
}

/// Quench form of a Cranelift relocation, or `None` when it names no quench entity.
fn target_reloc(
    reloc: &MachReloc,
    names: &PrimaryMap<UserExternalNameRef, UserExternalName>,
) -> Option<Reloc> {
    let RelocTarget::ExternalName(ExternalName::User(name)) = &reloc.target else {
        return None;
    };
    let name = &names[*name];
    Some(Reloc {
        offset: reloc.offset,
        kind: reloc.kind,
        target: Target::from_name(name.namespace, name.index),
        addend: reloc.addend,
    })
}

impl Sink for MemorySink {
    fn direct(&mut self, func: &mut Function, id: u32, signature: &Signature) -> FuncRef {
        import(func, NS_BLOCK, id, signature)
    }

    fn edge(&mut self, func: &mut Function, id: u32, signature: &Signature) -> FuncRef {
        import(func, NS_EDGE, id, signature)
    }

    fn cell(&mut self, func: &mut Function, id: u32) -> GlobalValue {
        symbol(func, NS_CELL, id)
    }

    fn data(&mut self, func: &mut Function, bytes: u32) -> GlobalValue {
        let index = self.data_sizes.len() as u32;
        self.data_sizes.push(bytes);
        symbol(func, NS_DATA, index)
    }

    fn define(&mut self, isa: &dyn TargetIsa, id: u32, func: Function) {
        let names = func.params.user_named_funcs().clone();
        let mut ctx = Context::for_function(func);
        match ctx.compile(isa, &mut ControlPlane::default()) {
            Ok(code) => match compiled(id, code, &names) {
                Some(done) => self.compiled.push(done),
                None => self
                    .errors
                    .push(CompileError::UnmodelledReloc { block: id }),
            },
            Err(failure) => self.errors.push(CompileError::Codegen {
                block: id,
                error: failure.inner,
            }),
        }
    }
}
