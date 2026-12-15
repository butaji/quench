//! Shared directive parsing, validation and result scoring; execution is explicit.

use crate::legacy_try::unfold_if_legacy;
use crate::shared_wast::Store;
use crate::wast_protocol;
use quench_wasm::{WasmError, features_for_path, inspect_binary_with};
use wasmparser::WasmFeatures;
use wast::lexer::Lexer;
use wast::parser::{self, ParseBuffer};
use wast::{QuoteWat, Wast, WastDirective};

/// The kind of a scored directive, named as reports name it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DirectiveKind {
    Module,
    ModuleInstance,
    AssertMalformed,
    AssertInvalid,
    AssertUnlinkable,
    AssertReturn,
    AssertTrap,
    AssertExhaustion,
    AssertException,
    AssertSuspension,
    Register,
    Invoke,
    Thread,
    Wait,
    /// A whole file that could not be read or parsed.
    File,
}

impl DirectiveKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Module => "module",
            Self::ModuleInstance => "module_instance",
            Self::AssertMalformed => "assert_malformed",
            Self::AssertInvalid => "assert_invalid",
            Self::AssertUnlinkable => "assert_unlinkable",
            Self::AssertReturn => "assert_return",
            Self::AssertTrap => "assert_trap",
            Self::AssertExhaustion => "assert_exhaustion",
            Self::AssertException => "assert_exception",
            _ => self.as_str_later(),
        }
    }

    /// The name of the kinds `as_str` does not spell: the suspension, the commands and the wait.
    fn as_str_later(self) -> &'static str {
        match self {
            Self::AssertSuspension => "assert_suspension",
            Self::Register => "register",
            Self::Invoke => "invoke",
            Self::Thread => "thread",
            Self::Wait => "wait",
            Self::File => "wast",
            _ => unreachable!("`as_str` names every directive kind"),
        }
    }

    /// The kind of `directive`. Directives with no kind of their own are `Wait`.
    pub(crate) fn of(directive: &WastDirective<'_>) -> Self {
        match directive {
            WastDirective::Module(_) | WastDirective::ModuleDefinition(_) => Self::Module,
            WastDirective::ModuleInstance { .. } => Self::ModuleInstance,
            WastDirective::Register { .. } => Self::Register,
            WastDirective::Invoke(_) => Self::Invoke,
            WastDirective::Thread(_) => Self::Thread,
            _ => assertion_kind(directive).unwrap_or(Self::Wait),
        }
    }
}

/// The kind of an assertion directive, if `directive` is one.
fn assertion_kind(directive: &WastDirective<'_>) -> Option<DirectiveKind> {
    let kind = match directive {
        WastDirective::AssertMalformed { .. } | WastDirective::AssertMalformedCustom { .. } => {
            DirectiveKind::AssertMalformed
        }
        WastDirective::AssertInvalid { .. } | WastDirective::AssertInvalidCustom { .. } => {
            DirectiveKind::AssertInvalid
        }
        WastDirective::AssertUnlinkable { .. } => DirectiveKind::AssertUnlinkable,
        WastDirective::AssertReturn { .. } => DirectiveKind::AssertReturn,
        WastDirective::AssertTrap { .. } => DirectiveKind::AssertTrap,
        WastDirective::AssertExhaustion { .. } => DirectiveKind::AssertExhaustion,
        WastDirective::AssertException { .. } => DirectiveKind::AssertException,
        WastDirective::AssertSuspension { .. } => DirectiveKind::AssertSuspension,
        _ => return None,
    };
    Some(kind)
}

/// One scored wast directive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DirectiveResult {
    pub line: usize,
    pub kind: DirectiveKind,
    pub passed: bool,
    pub expected: String,
    pub got: String,
}

impl DirectiveResult {
    pub(crate) fn pass(
        line: usize,
        kind: DirectiveKind,
        expected: impl Into<String>,
        got: impl Into<String>,
    ) -> Self {
        Self {
            line,
            kind,
            passed: true,
            expected: expected.into(),
            got: got.into(),
        }
    }

    pub(crate) fn fail(
        line: usize,
        kind: DirectiveKind,
        expected: impl Into<String>,
        got: impl Into<String>,
    ) -> Self {
        Self {
            passed: false,
            ..Self::pass(line, kind, expected, got)
        }
    }

    /// A directive the runner does not execute yet: it expects its own kind and fails.
    pub(crate) fn unimplemented(line: usize, kind: DirectiveKind, got: impl Into<String>) -> Self {
        Self::fail(line, kind, kind.as_str(), got)
    }
}

/// Per-file directive scores.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WastReport {
    pub results: Vec<DirectiveResult>,
}

impl WastReport {
    pub fn passed(&self) -> usize {
        self.results.iter().filter(|r| r.passed).count()
    }

    pub fn failed(&self) -> usize {
        self.results.iter().filter(|r| !r.passed).count()
    }
}

/// A report of one failed file: a read or parse failure is one failing directive at line 1.
pub(crate) fn file_failure(expected: &str, got: String) -> WastReport {
    WastReport {
        results: vec![DirectiveResult::fail(1, DirectiveKind::File, expected, got)],
    }
}

/// Parse `source` as wast and score every directive using features for `filename`.
pub fn run_wast(filename: &str, source: &str) -> WastReport {
    run_wast_using(filename, source, Store::new())
}

pub(crate) fn run_wast_using(filename: &str, source: &str, mut store: Store) -> WastReport {
    let source = unfold_if_legacy(filename, source);
    let source = source.as_ref();
    let features = features_for_path(filename);
    let mut lexer = Lexer::new(source);
    lexer.allow_confusing_unicode(true);
    let buf = match ParseBuffer::new_with_lexer(lexer) {
        Ok(buf) => buf,
        Err(error) => return file_failure("parse", error.to_string()),
    };
    let mut script: Wast<'_> = match parser::parse(&buf) {
        Ok(script) => script,
        Err(error) => return file_failure("parse", error.to_string()),
    };

    let mut results = Vec::with_capacity(script.directives.len());
    for directive in &mut script.directives {
        let line = line_of(directive.span(), source);
        results.push(score_directive(line, directive, features, &mut store));
    }
    WastReport { results }
}

fn line_of(span: wast::token::Span, source: &str) -> usize {
    span.linecol_in(source).0 + 1
}

fn score_directive(
    line: usize,
    directive: &mut WastDirective<'_>,
    features: WasmFeatures,
    store: &mut Store,
) -> DirectiveResult {
    match directive {
        WastDirective::AssertMalformed {
            module, message, ..
        }
        | WastDirective::AssertMalformedCustom {
            module, message, ..
        } => score_rejection(
            line,
            module,
            message,
            features,
            DirectiveKind::AssertMalformed,
            "malformed",
        ),
        WastDirective::AssertInvalid {
            module, message, ..
        }
        | WastDirective::AssertInvalidCustom {
            module, message, ..
        } => score_rejection(
            line,
            module,
            message,
            features,
            DirectiveKind::AssertInvalid,
            "invalid",
        ),
        WastDirective::Module(module) => score_module(line, module, features, store),
        WastDirective::ModuleDefinition(module) => {
            score_module_definition(line, module, features, store)
        }
        other => score_runtime_directive(line, other, features, store),
    }
}

fn score_module_definition(
    line: usize,
    module: &mut QuoteWat<'_>,
    features: WasmFeatures,
    store: &mut Store,
) -> DirectiveResult {
    match inspect_quote_with(module, features) {
        Ok(()) => {
            store.define_quote(module, features);
            module_result(line, true, "valid".to_string())
        }
        Err(error) => module_result(line, false, error.to_string()),
    }
}

fn score_runtime_directive(
    line: usize,
    directive: &mut WastDirective<'_>,
    features: WasmFeatures,
    store: &mut Store,
) -> DirectiveResult {
    match directive {
        WastDirective::ModuleInstance {
            instance, module, ..
        } => {
            let result = store.instantiate_def(
                instance.map(|id| id.name()),
                module.map(|id| id.name()),
            );
            transition_result(line, DirectiveKind::ModuleInstance, "instance", result)
        }
        WastDirective::AssertReturn { exec, results, .. } => {
            wast_protocol::score_return(line, exec, results, store, features)
        }
        WastDirective::AssertTrap { exec, message, .. } => {
            wast_protocol::score_trap(line, exec, message, store, features)
        }
        WastDirective::Invoke(invoke) => wast_protocol::score_invoke(line, invoke, store),
        WastDirective::AssertExhaustion { call, message, .. } => {
            wast_protocol::score_exhaustion(line, call, message, store)
        }
        WastDirective::AssertException { exec, .. } => {
            wast_protocol::score_exception(line, exec, store, features)
        }
        WastDirective::AssertUnlinkable {
            module, message, ..
        } => wast_protocol::score_unlinkable(line, module, message, features, store),
        WastDirective::Register { name, module, .. } => {
            let result = store.register(name, module.map(|id| id.name()));
            transition_result(line, DirectiveKind::Register, "register", result)
        }
        other => DirectiveResult::unimplemented(line, DirectiveKind::of(other), "unimplemented"),
    }
}

/// A module that must be rejected: it passes when encoding or validation fails, and its
/// `expected_message` is then `label (message)`.
fn score_rejection(
    line: usize,
    module: &mut QuoteWat<'_>,
    expected_message: &str,
    features: WasmFeatures,
    kind: DirectiveKind,
    label: &str,
) -> DirectiveResult {
    let expected = format!("{label} ({expected_message})");
    match inspect_quote_with(module, features) {
        Err(error) => DirectiveResult::pass(line, kind, expected, error.to_string()),
        Ok(()) => DirectiveResult::fail(line, kind, expected, "valid"),
    }
}

/// A module that must be valid, instantiated on the shared VM.
fn score_module(
    line: usize,
    module: &mut QuoteWat<'_>,
    features: WasmFeatures,
    store: &mut Store,
) -> DirectiveResult {
    match inspect_quote_with(module, features) {
        Ok(()) => match store.instantiate_quote(module, features) {
            Ok(()) => module_result(line, true, "valid".to_string()),
            Err(got) => module_result(line, false, got),
        },
        Err(error) => module_result(line, false, error.to_string()),
    }
}

fn module_result(line: usize, passed: bool, got: String) -> DirectiveResult {
    DirectiveResult {
        line,
        kind: DirectiveKind::Module,
        passed,
        expected: "valid".to_string(),
        got,
    }
}

fn transition_result(
    line: usize,
    kind: DirectiveKind,
    expected: &str,
    result: Result<(), String>,
) -> DirectiveResult {
    DirectiveResult {
        line,
        kind,
        passed: result.is_ok(),
        expected: expected.into(),
        got: result.map_or_else(|error| error, |()| "ok".into()),
    }
}

/// Encode a wast module then inspect with `features` (quench-wasm's one validation).
fn inspect_quote_with(module: &mut QuoteWat<'_>, features: WasmFeatures) -> Result<(), WasmError> {
    let bytes = module.encode().map_err(WasmError::Text)?;
    inspect_binary_with(&bytes, features)
}

#[cfg(test)]
mod tests {
    use super::{DirectiveKind, run_wast};
    use quench_wasm::{WasmError, inspect_binary};

    #[test]
    fn assert_malformed_binary_passes() {
        let source = r#"(assert_malformed (module binary "") "unexpected end")"#;
        let report = run_wast("malformed.wast", source);
        assert_eq!(report.results.len(), 1);
        assert!(report.results[0].passed, "{:?}", report.results[0]);
        assert_eq!(report.results[0].kind, DirectiveKind::AssertMalformed);
    }

    #[test]
    fn assert_malformed_quote_passes() {
        let source = r#"(assert_malformed (module quote "(module") "unexpected eof")"#;
        let report = run_wast("quote.wast", source);
        assert_eq!(report.results.len(), 1);
        assert!(report.results[0].passed, "{:?}", report.results[0]);
    }

    #[test]
    fn assert_malformed_text_passes() {
        let source = r#"(assert_malformed (module binary "\00as") "unexpected end")"#;
        let report = run_wast("text-bin.wast", source);
        assert!(report.results[0].passed, "{:?}", report.results[0]);
    }

    #[test]
    fn assert_invalid_passes() {
        let source = r#"
(assert_invalid
  (module (func (unreachable) (drop (local.get 0))))
  "unknown local")
"#;
        let report = run_wast("invalid.wast", source);
        assert_eq!(report.results.len(), 1);
        assert!(report.results[0].passed, "{:?}", report.results[0]);
        assert_eq!(report.results[0].kind, DirectiveKind::AssertInvalid);
    }

    #[test]
    fn valid_module_accepted_without_running() {
        let source = r#"(module (func (export "answer") (result i32) i32.const 42))"#;
        let report = run_wast("module.wast", source);
        assert_eq!(report.results.len(), 1);
        assert!(report.results[0].passed, "{:?}", report.results[0]);
        assert_eq!(report.results[0].kind, DirectiveKind::Module);
    }

    #[test]
    fn invoke_and_assert_return_run_i32() {
        let source = r#"
(module (func (export "answer") (result i32) i32.const 42))
(assert_return (invoke "answer") (i32.const 42))
(invoke "answer")
"#;
        let report = run_wast("exec.wast", source);
        assert_eq!(report.results.len(), 3);
        assert!(
            report.results.iter().all(|r| r.passed),
            "{:?}",
            report.results
        );
        assert_eq!(report.results[1].kind, DirectiveKind::AssertReturn);
        assert_eq!(report.results[2].kind, DirectiveKind::Invoke);
    }

    #[test]
    fn inspect_binary_classifies_empty_as_parse_error() {
        match inspect_binary(b"") {
            Err(WasmError::Parse(_)) => {}
            other => panic!("expected parse error, got {other:?}"),
        }
    }

    #[test]
    fn inspect_binary_accepts_empty_module() {
        let bytes = wat_bytes("(module)");
        assert!(inspect_binary(&bytes).is_ok());
    }

    #[test]
    fn confusing_unicode_is_lexed_not_a_file_parse_failure() {
        let source = "(module (func (export \"\u{202e}krow\") (result i32) i32.const 1))\n";
        let report = run_wast("names.wast", source);
        assert_eq!(report.results.len(), 1, "{:?}", report.results);
        assert_eq!(report.results[0].kind, DirectiveKind::Module);
        assert!(report.results[0].passed, "{:?}", report.results[0]);
    }

    fn wat_bytes(source: &str) -> Vec<u8> {
        let buf = wast::parser::ParseBuffer::new(source).expect("buf");
        let mut wat: wast::Wat<'_> = wast::parser::parse(&buf).expect("wat");
        wat.encode().expect("encode")
    }
}
