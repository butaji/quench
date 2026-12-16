//! Validate sections and bodies once, then check the descriptor and branch-hint
//! rules that wasmparser 0.247 leaves to the embedding.

use std::borrow::Cow;
use std::ops::Deref;

use wasmparser::{
    BinaryReader, CustomSectionReader, FuncValidatorAllocations, FunctionBody, KnownCustom,
    Operator, Parser, Payload, ValidPayload, Validator, WasmFeatures,
};

use super::js_api_features;
use crate::error::{ValidationRule, WasmError};
use crate::index::FuncIndex;
use crate::{Engine, Module};

/// A module or borrowed function body accepted under the selected Wasm features.
/// Only this validation boundary can construct the proof.
#[derive(Debug)]
pub struct Validated<T>(T);

impl<T> Deref for Validated<T> {
    type Target = T;

    fn deref(&self) -> &T {
        &self.0
    }
}

impl Validated<Module<'_>> {
    /// Detach from the caller, copying only borrowed bytes.
    pub fn into_owned(self) -> Validated<Module<'static>> {
        Validated(Module {
            bytes: Cow::Owned(self.0.bytes.into_owned()),
        })
    }
}

impl Engine {
    /// One validation boundary for borrowed binaries and owned encoder output.
    pub fn compile_bytes<'b>(
        &self,
        bytes: Cow<'b, [u8]>,
        features: WasmFeatures,
    ) -> Result<Validated<Module<'b>>, WasmError> {
        inspect_binary_with(&bytes, features)?;
        Ok(Validated(Module { bytes }))
    }
}

/// Decode `bytes` then validate with `features`. A module that does not decode fails with
/// its parse error even where validation failed first.
pub fn inspect_binary_with(bytes: &[u8], features: WasmFeatures) -> Result<(), WasmError> {
    let mut payloads = parse(bytes, features);
    validate_with(&mut payloads, features).map_err(|error| {
        // Validation can stop at an invalid section. Only the unparsed suffix
        // can still contain a higher-priority parse error.
        payloads
            .find_map(Result::err)
            .map(WasmError::Parse)
            .unwrap_or(error)
    })
}

fn parse(
    bytes: &[u8],
    features: WasmFeatures,
) -> impl Iterator<Item = wasmparser::Result<Payload<'_>>> {
    let mut parser = Parser::new(0);
    parser.set_features(features);
    parser.parse_all(bytes)
}

/// Validate each body against its code-section type snapshot. Defer its error until
/// all sections have validated, preserving the ordering of Validator::validate_all.
fn validate_with<'a>(
    payloads: &mut impl Iterator<Item = wasmparser::Result<Payload<'a>>>,
    features: WasmFeatures,
) -> Result<(), WasmError> {
    let mut validator = Validator::new_with_features(features);
    let mut facts = ExtensionFacts::default();
    let mut allocations = FuncValidatorAllocations::default();
    let mut bodies = Vec::new();
    let mut body_error = None;
    for payload in payloads {
        let payload = payload.map_err(WasmError::Parse)?;
        match validator.payload(&payload).map_err(WasmError::Validate)? {
            ValidPayload::Func(function, body) if body_error.is_none() => {
                let mut checker = function.into_validator(allocations);
                match checker.validate(&body) {
                    Ok(()) => bodies.push(Validated(body.as_bytes())),
                    Err(error) => body_error = Some(error),
                }
                allocations = checker.into_allocations();
            }
            _ => facts.record(&payload, &validator),
        }
    }
    if let Some(error) = body_error {
        return Err(WasmError::Validate(error));
    }
    match facts.error(&bodies) {
        Some(rule) => Err(WasmError::Rule(rule)),
        None => Ok(()),
    }
}

/// What the rules wasmparser 0.247 does not check need from a module, gathered as its payloads
/// are validated.
#[derive(Default)]
struct ExtensionFacts {
    descriptor_violation: bool,
    imported_functions: u32,
    hints: Vec<(FuncIndex, u32)>,
    /// Set when a payload's contents do not read back: the rules then state no error.
    unreadable: bool,
}

impl ExtensionFacts {
    /// Records the facts of `payload`, which has validated. A payload that does not read back
    /// marks the facts unreadable.
    fn record(&mut self, payload: &Payload<'_>, validator: &Validator) {
        let readable = match payload {
            // With the proposal off, validation already excluded every descriptor.
            Payload::TypeSection(_) if validator.features().custom_descriptors() => {
                // Canonical IDs resolve both module and recursion-group references.
                let types = validator.types(0).expect("validated type section");
                self.descriptor_violation |= (0..types.core_type_count_in_module()).any(|index| {
                    let id = types.core_type_at_in_module(index);
                    types[id].composite_type.descriptor_idx.is_some()
                        && types.supertype_of(id).is_some_and(|parent| {
                            types[parent].composite_type.descriptor_idx.is_none()
                        })
                });
                Some(())
            }
            // The import section precedes all function declarations. Its validated
            // function index space contains exactly the imports, including exact ones.
            Payload::ImportSection(_) => {
                self.imported_functions += validator
                    .types(0)
                    .expect("validated imports")
                    .function_count();
                Some(())
            }
            Payload::CustomSection(section) => self.record_hints(section),
            _ => Some(()),
        };
        self.unreadable |= readable.is_none();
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
    fn error(self, bodies: &[Validated<&[u8]>]) -> Option<ValidationRule> {
        if self.unreadable {
            return None;
        }
        if self.descriptor_violation {
            return Some(ValidationRule::DescriptorSubtype);
        }

        for (func, func_offset) in self.hints {
            let conditional = func
                .get()
                .checked_sub(self.imported_functions)
                .and_then(|defined| bodies.get(defined as usize))
                .is_some_and(|body| conditional_at(body, func_offset));
            if !conditional {
                return Some(ValidationRule::BranchHintTarget);
            }
        }
        None
    }
}

/// Whether the hinted instruction in the function body is an `if` or `br_if`.
fn conditional_at(bytes: &Validated<&[u8]>, offset: u32) -> bool {
    // Hints are relative to the locals declaration, the start of as_bytes().
    let target = offset as usize;
    let body = FunctionBody::new(BinaryReader::new(bytes, 0));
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
    let features = js_api_features();
    validate_with(&mut parse(bytes, features), features).is_ok()
}

/// Decode and validate with the JavaScript API's features.
pub fn inspect_binary(bytes: &[u8]) -> Result<(), WasmError> {
    inspect_binary_with(bytes, js_api_features())
}
