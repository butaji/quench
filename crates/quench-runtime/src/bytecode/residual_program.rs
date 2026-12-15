//! The residual program: its fields, encoded records, and validation proof.

use super::*;

/// The sizes of a program's inline-cache site tables (`ResidualProgram::cache_site_counts`):
/// its field, method and object literal sites.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub(crate) struct CacheSiteCounts {
    pub(crate) fields: u16,
    pub(crate) methods: usize,
    pub(crate) objects: usize,
}

impl CacheSiteCounts {
    /// Whether caches laid out for `layout` hold every site of these counts.
    #[inline]
    pub(crate) fn fits_within(self, layout: Self) -> bool {
        self.fields <= layout.fields
            && self.methods <= layout.methods
            && self.objects <= layout.objects
    }
}

#[quench_macros::test_visible]
#[derive(Clone, Debug, Default)]
pub struct ResidualProgram {
    pub specialized: bool,
    pub kind: ProgramKind,
    pub key_rule: KeyRule,
    pub(crate) module_requests: Vec<ModuleRequest>,
    pub(crate) module_imports: Vec<ModuleImportBinding>,
    pub(crate) module_link_plan: Option<ModuleLinkPlan>,
    /// The TypeScript declared environment (`DeclaredTypes`); none for JavaScript.
    pub declared_types: Option<Box<DeclaredTypes>>,
    pub source_name: String,
    pub source: Option<ProgramSource>,
    pub atoms: AtomTable,
    pub constants: append_vec::AppendVec<Constant>,
    pub functions: append_vec::AppendVec<FunctionSlot>,
    pub(crate) cache_sites: chunk_append::SiteCount,
    pub(crate) method_sites: append_vec::AppendVec<MethodSite>,
    pub method_arguments: append_vec::AppendVec<Register>,
    pub field_sites: append_vec::AppendVec<FieldSite>,
    pub(crate) object_sites: append_vec::AppendVec<ObjectSite>,
    pub(crate) regexp_literal_sites: append_vec::AppendVec<RegExpLiteralSite>,
    pub(crate) literal_templates: append_vec::AppendVec<Box<[LiteralStep]>>,
    pub superinstructions: append_vec::AppendVec<Superinstruction>,
    pub(crate) rewrite_ranges: crate::compile::replay::RewriteRanges,
    /// How its functions can be compiled again from source, when they can.
    pub(crate) replay: Option<std::rc::Rc<crate::compile::replay::ProgramReplay>>,
    /// The tagged template sites the load compiled: a global eval of a program with any (own
    /// template objects, per evaluation) is never cached.
    pub(crate) template_sites: u32,
    /// Each nested first-call stub's scopes, by stub id, which an encoding keeps with the stubs.
    pub(crate) first_call_scopes: crate::compile::first_call::FirstCallStubs,
    /// The records a decoded program keeps encoded until their functions' first read.
    pub(crate) encoded_records: Option<std::rc::Rc<EncodedRecords>>,
    /// Whether the program is known to be valid (`ValidationProof`).
    pub(crate) validated: ValidationProof,
    /// The index of the `undefined` constant, which every compiled program holds and an
    /// unlowered record's lowering reads, derived on first use.
    pub(crate) undefined_constant: std::cell::OnceCell<u32>,
    /// What each function's closures read of the environments they close over, when the
    /// compiler derived it; without it a closure keeps its whole scope chain.
    pub(crate) closure_reads: Option<std::rc::Rc<ClosureReads>>,
    /// The kept code of a Wasm module whose functions lower on their first calls: a
    /// released slot's record is lowered from it (`WasmLazy::lower`).
    pub(crate) wasm_lazy: Option<std::rc::Rc<crate::wasm::WasmLazy>>,
    /// The compile-cache records of the functions its load released, encoded as each was
    /// finished, until its compact encoding takes them (`binary::LoadEncoding`).
    pub(crate) load_encoding: LoadRecords,
}

/// The encoded records of a decoded program's deferred functions (`binary::decode_program`):
/// each decodes on its function's first read, as a released record compiles again. A program
/// loaded from the compile cache runs a small part of its functions, and decoding every
/// record had been most of its load.
pub(crate) struct EncodedRecords {
    /// The program's whole encoding, as the host handed it over: its records stay in place,
    /// in pages that a mapped file keeps out of memory until a record is read.
    pub(crate) bytes: KeptBytes,
    /// A compact encoding's atom ids, by table position (`binary::BinaryReader`).
    pub(crate) atoms: Option<std::rc::Rc<[u32]>>,
    /// Per function, its record in `bytes`, when it is deferred.
    pub(crate) ranges: Box<[Option<DeferredRecord>]>,
}

impl std::fmt::Debug for EncodedRecords {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("EncodedRecords")
            .field("ranges", &self.ranges.len())
            .finish_non_exhaustive()
    }
}

/// Bytes a program was decoded from (its compact form, or a snapshot's), which the program keeps
/// for as long as it lives.
pub type KeptBytes = std::rc::Rc<dyn AsRef<[u8]>>;

/// Whether a program is known valid without validating it: this build's compiler output, compiled and
/// validated or decoded from its checksummed form by `Runtime::compile_entry`, which hands it
/// to its embedder unchanged. A clone, which its owner may change, starts unvalidated.
#[quench_macros::test_visible]
#[derive(Debug, Default)]
pub(crate) enum ValidationProof {
    #[default]
    Unvalidated,
    Validated,
}

impl ValidationProof {
    #[quench_macros::test_visible]
    pub(crate) fn holds(&self) -> bool {
        matches!(self, Self::Validated)
    }

    /// The transition taken once `validate` accepts the program; a validated program stays validated.
    #[inline]
    pub(crate) fn establish(&mut self) {
        *self = Self::Validated;
    }
}

impl Clone for ValidationProof {
    fn clone(&self) -> Self {
        Self::Unvalidated
    }
}

#[cold]
#[inline(never)]
pub(super) fn local_loads_in_bounds(code: &[Instr], wide: &[WideInstruction], locals: u16) -> bool {
    code.iter().all(|instruction| {
        !instruction.op().addresses_local_slot() || instruction.local_slot() < usize::from(locals)
    }) && wide.iter().all(|instruction| {
        !instruction.op().addresses_local_slot() || instruction.local_slot() < usize::from(locals)
    })
}

/// Project the original rows directly, preserving operands and function boundaries.
impl<P: quench_rows::Projection<Program = Self>> quench_rows::lifecycle::Subject<P> for ResidualProgram {
    fn project_on(&self, target: &mut P, facts: &quench_rows::snapshot::Snapshot) -> Result<P::Residual, P::Refusal> {
        target.project_program(self, facts)
    }
}
