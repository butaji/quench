//! The one validation of a Wasm binary: wasmparser's `Validator`, plus the two rules it does not
//! state (custom-descriptor subtyping and branch-hint targets), with spec-suite per-path features.

use std::borrow::Cow;
use std::ops::{Deref, Range};
use std::path::Path;

use wasmparser::{
    BinaryReader, CustomSectionReader, FuncValidatorAllocations, FunctionBody, ImportSectionReader,
    KnownCustom, Operator, Parser, Payload, TypeRef, TypeSectionReader, ValidPayload, Validator,
    WasmFeatures,
};

use crate::error::{ValidationRule, WasmError};
use crate::index::{FuncIndex, TypeIndex};
use crate::{Engine, Module};

/// A module the validator accepted. Only this module's validation constructs one, so holding a
/// `Validated` means the bytes were checked under some feature set.
#[derive(Debug)]
pub struct Validated<T>(T);

impl<T> Validated<T> {
    fn new(value: T) -> Self {
        Self(value)
    }
}

impl<T> Deref for Validated<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl Validated<Module<'_>> {
    /// The module over its own copy of the bytes, for a caller that drops them first.
    pub fn into_owned(self) -> Validated<Module<'static>> {
        Validated::new(Module {
            bytes: Cow::Owned(self.0.bytes().to_vec()),
        })
    }
}

impl Engine {
    /// Parse and validate binary Wasm with the JavaScript API's features. Does not instantiate.
    /// The module borrows `bytes`: lowering reads them in place, so a compile holds no second
    /// copy of the wire bytes beside its caller's (dotnet-aot-wasm: 7.8 MB).
    pub fn compile<'b>(&self, bytes: &'b [u8]) -> Result<Validated<Module<'b>>, WasmError> {
        self.compile_with_features(bytes, js_api_features())
    }

    /// Parse and validate binary Wasm under `features`. Does not instantiate.
    pub fn compile_with_features<'b>(
        &self,
        bytes: &'b [u8],
        features: WasmFeatures,
    ) -> Result<Validated<Module<'b>>, WasmError> {
        inspect_binary_with(bytes, features)?;
        Ok(Validated::new(Module {
            bytes: Cow::Borrowed(bytes),
        }))
    }

    #[cfg(any(test, feature = "text"))]
    pub fn compile_wat(&self, source: &str) -> Result<Validated<Module<'static>>, WasmError> {
        self.compile_wat_with_features(source, core_features())
    }

    #[cfg(any(test, feature = "text"))]
    pub fn compile_wat_with_features(
        &self,
        source: &str,
        features: WasmFeatures,
    ) -> Result<Validated<Module<'static>>, WasmError> {
        let buf = wast::parser::ParseBuffer::new(source).map_err(WasmError::Text)?;
        let mut wat: wast::Wat<'_> = wast::parser::parse(&buf).map_err(WasmError::Text)?;
        let bytes = wat.encode().map_err(WasmError::Text)?;
        inspect_binary_with(&bytes, features)?;
        Ok(Validated::new(Module {
            bytes: Cow::Owned(bytes),
        }))
    }
}

/// Wasm 3.0 core minus extra proposals the amalgamated suite tests *without*.
///
/// `WasmFeatures::all()` / `WASM3` with threads+stack-switching+descriptors
/// enabled makes modules the suite marks invalid validate successfully.
pub fn core_features() -> WasmFeatures {
    WasmFeatures::WASM2
        | WasmFeatures::GC
        | WasmFeatures::TAIL_CALL
        | WasmFeatures::EXTENDED_CONST
        | WasmFeatures::FUNCTION_REFERENCES
        | WasmFeatures::MULTI_MEMORY
        | WasmFeatures::RELAXED_SIMD
        | WasmFeatures::EXCEPTIONS
        | WasmFeatures::MEMORY64
}

/// What the JavaScript API (`WebAssembly.validate`, `compile`, `Module`) accepts: the core set
/// plus threads and the legacy exception-handling proposal (`try`, `catch`, `catch_all`, `delegate`,
/// `rethrow`), which V8 and JavaScriptCore still ship and toolchains such as .NET's still
/// emit (Node v26.10.0 validates such a module). The official suite tests core without it.
pub fn js_api_features() -> WasmFeatures {
    core_features() | WasmFeatures::LEGACY_EXCEPTIONS | WasmFeatures::THREADS
}

/// The proposal directory a spec-suite path names, as the suite's features need it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Proposal {
    Threads,
    CustomPageSizes,
    CustomDescriptors,
    WideArithmetic,
    /// Any other proposal, which the core features cover.
    Other,
}

/// Features the official suite uses for a `.wast` path.
pub fn features_for_path(path: impl AsRef<Path>) -> WasmFeatures {
    let path = path.as_ref();
    let text = path.to_string_lossy().replace('\\', "/");
    match proposal_from_path(&text) {
        Some(Proposal::Threads) => (WasmFeatures::WASM2 | WasmFeatures::THREADS)
            .difference(WasmFeatures::REFERENCE_TYPES)
            .difference(WasmFeatures::MULTI_MEMORY),
        Some(Proposal::CustomPageSizes) => {
            core_features() | WasmFeatures::CUSTOM_PAGE_SIZES | WasmFeatures::MEMORY64
        }
        Some(Proposal::CustomDescriptors) => core_features() | WasmFeatures::CUSTOM_DESCRIPTORS,
        Some(Proposal::WideArithmetic) => core_features() | WasmFeatures::WIDE_ARITHMETIC,
        Some(Proposal::Other) => core_features(),
        None if text.contains("/legacy/") => core_features() | WasmFeatures::LEGACY_EXCEPTIONS,
        None => core_features(),
    }
}

/// The proposal named by the directory after the first `proposals` component of `path`.
fn proposal_from_path(path: &str) -> Option<Proposal> {
    let mut parts = path.split('/');
    while let Some(part) = parts.next() {
        if part == "proposals" {
            return Some(match parts.next()? {
                "threads" => Proposal::Threads,
                "custom-page-sizes" => Proposal::CustomPageSizes,
                "custom-descriptors" => Proposal::CustomDescriptors,
                "wide-arithmetic" => Proposal::WideArithmetic,
                _ => Proposal::Other,
            });
        }
    }
    None
}

/// Decode `bytes` then validate with `features`. A module that does not decode fails with
/// its parse error even where validation failed first.
pub fn inspect_binary_with(bytes: &[u8], features: WasmFeatures) -> Result<(), WasmError> {
    validate_with(bytes, features)
        .map_err(|error| first_parse_error(bytes, features).unwrap_or(error))
}

/// The first error of parsing `bytes` alone, if any.
fn first_parse_error(bytes: &[u8], features: WasmFeatures) -> Option<WasmError> {
    let mut parser = Parser::new(0);
    parser.set_features(features);
    parser
        .parse_all(bytes)
        .find_map(|payload| payload.err().map(WasmError::Parse))
}

/// The single validation: one parse that feeds wasmparser's `Validator` and gathers the facts
/// the rules it leaves out need, then those rules. Function bodies validate after the parse, as
/// `Validator::validate_all` orders them, so a parse error wins over a body's error.
fn validate_with(bytes: &[u8], features: WasmFeatures) -> Result<(), WasmError> {
    let mut parser = Parser::new(0);
    parser.set_features(features);
    let mut validator = Validator::new_with_features(features);
    let mut facts = ExtensionFacts::default();
    let mut functions = Vec::new();
    for payload in parser.parse_all(bytes) {
        let payload = payload.map_err(WasmError::Parse)?;
        if let ValidPayload::Func(function, body) =
            validator.payload(&payload).map_err(WasmError::Validate)?
        {
            functions.push((function, body));
        }
        facts.record(&payload);
    }
    let mut allocations = FuncValidatorAllocations::default();
    for (function, body) in functions {
        let mut body_validator = function.into_validator(allocations);
        body_validator
            .validate(&body)
            .map_err(WasmError::Validate)?;
        allocations = body_validator.into_allocations();
    }
    match facts.error(bytes) {
        Some(rule) => Err(WasmError::Rule(rule)),
        None => Ok(()),
    }
}

/// What the rules wasmparser 0.247 does not check need from a module, gathered as its payloads
/// are validated.
#[derive(Default)]
struct ExtensionFacts {
    /// Per type: its declared supertype (module index) and whether it has a descriptor.
    types: Vec<(Option<TypeIndex>, bool)>,
    imported_functions: u32,
    bodies: Vec<Range<usize>>,
    hints: Vec<(FuncIndex, u32)>,
    /// Set when a payload's contents do not read back: the rules then state no error.
    unreadable: bool,
}

impl ExtensionFacts {
    /// Records the facts of `payload`, which has validated. A payload that does not read back
    /// marks the facts unreadable.
    fn record(&mut self, payload: &Payload<'_>) {
        let readable = match payload {
            Payload::TypeSection(section) => self.record_types(section.clone()),
            Payload::ImportSection(section) => self.record_imports(section.clone()),
            Payload::CodeSectionEntry(body) => {
                self.bodies.push(body.range());
                Some(())
            }
            Payload::CustomSection(section) => self.record_hints(section),
            _ => Some(()),
        };
        self.unreadable |= readable.is_none();
    }

    /// The types of a type section, each with its supertype and whether it has a descriptor.
    fn record_types(&mut self, section: TypeSectionReader<'_>) -> Option<()> {
        for rec in section {
            let rec = rec.ok()?;
            for ty in rec.types() {
                let has_descriptor = ty.composite_type.descriptor_idx.is_some();
                let supertype = ty
                    .supertype_idx
                    .and_then(|index| index.as_module_index())
                    .map(TypeIndex::new);
                self.types.push((supertype, has_descriptor));
            }
        }
        Some(())
    }

    /// The function imports of an import section.
    fn record_imports(&mut self, section: ImportSectionReader<'_>) -> Option<()> {
        for group in section {
            for item in group.ok()? {
                let (_, import) = item.ok()?;
                if matches!(import.ty, TypeRef::Func(_) | TypeRef::FuncExact(_)) {
                    self.imported_functions += 1;
                }
            }
        }
        Some(())
    }

    /// The branch hints of a branch-hints custom section, by function index.
    fn record_hints(&mut self, section: &CustomSectionReader<'_>) -> Option<()> {
        if let KnownCustom::BranchHints(functions) = section.as_known() {
            for function in functions {
                let function = function.ok()?;
                let func = FuncIndex::new(function.func);
                for hint in function.hints {
                    let hint = hint.ok()?;
                    self.hints.push((func, hint.func_offset));
                }
            }
        }
        Some(())
    }

    /// The first rule the module breaks, if any.
    fn error(self, bytes: &[u8]) -> Option<ValidationRule> {
        if self.unreadable {
            return None;
        }
        let types = &self.types;
        for (supertype, has_descriptor) in types {
            if let (Some(parent), true) = (*supertype, *has_descriptor) {
                if types
                    .get(parent.get() as usize)
                    .is_some_and(|(_, parent_has)| !parent_has)
                {
                    return Some(ValidationRule::DescriptorSubtype);
                }
            }
        }

        for (func, func_offset) in self.hints {
            let body = func
                .get()
                .checked_sub(self.imported_functions)
                .and_then(|defined| self.bodies.get(defined as usize))
                .cloned();
            let target = body
                .as_ref()
                .and_then(|body| body.start.checked_add(func_offset as usize));
            let conditional = match (body, target) {
                (Some(body), Some(target)) => conditional_at(bytes, body, target),
                _ => false,
            };
            if !conditional {
                return Some(ValidationRule::BranchHintTarget);
            }
        }
        None
    }
}

/// Whether the operator at absolute offset `target` in the body at `range` is `if` or `br_if`.
fn conditional_at(bytes: &[u8], range: Range<usize>, target: usize) -> bool {
    let Some(data) = bytes.get(range.clone()) else {
        return false;
    };
    let body = FunctionBody::new(BinaryReader::new(data, range.start));
    let Ok(reader) = body.get_operators_reader() else {
        return false;
    };
    for item in reader.into_iter_with_offsets() {
        let Ok((operator, offset)) = item else {
            return false;
        };
        if offset == target {
            return matches!(operator, Operator::If { .. } | Operator::BrIf { .. });
        }
        if offset > target {
            return false;
        }
    }
    false
}

/// The JavaScript API's validation result, without lowering or instantiation.
pub fn validate_binary(bytes: &[u8]) -> bool {
    validate_with(bytes, js_api_features()).is_ok()
}

/// Decode and validate with the JavaScript API's features.
pub fn inspect_binary(bytes: &[u8]) -> Result<(), WasmError> {
    inspect_binary_with(bytes, js_api_features())
}
