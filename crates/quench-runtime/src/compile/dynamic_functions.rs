//! Cold compile-time items of `compile`, kept in this module to keep `compile` within its size.
use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynamicFunctionKind {
    Ordinary,
    Async,
    Generator,
    AsyncGenerator,
}

#[cfg(feature = "native-execution")]
pub(crate) const DYNAMIC_FUNCTION_GOAL: &str = "dynamic-function";

pub(crate) const DYNAMIC_FUNCTION_PUBLIC_NAME: &str = "anonymous";

/// The name of every Function-constructor program. Its frames report their origin, not this
/// name (`CompilationOrigin::FunctionConstructor`), so one name serves all of them and keys
/// their compiled form by text alone.
pub(crate) const DYNAMIC_FUNCTION_SOURCE_NAME: &str = "<Function>";

/// A Function-constructor program's source: the coerced parameter and body strings,
/// normalized, in the expression the compiler parses (`(function anonymous(…\n) {\n…\n})`),
/// and where its parameter list ends.
pub(crate) struct DynamicFunctionSource {
    pub(crate) text: String,
    pub(super) parameter_list_end: usize,
}

impl DynamicFunctionSource {
    pub(crate) fn new(parameters: &str, body: &str, kind: DynamicFunctionKind) -> Self {
        let body = early::normalize_dynamic_function_body(body);
        let parameters = early::normalize_dynamic_function_parameters(parameters);
        const EXPRESSION_OPEN: &str = "(";
        const EXPRESSION_CLOSE: &str = ")";
        const PARAMETER_LIST_END: &str = "\n)";
        let function_prefix = format!("{} {DYNAMIC_FUNCTION_PUBLIC_NAME}(", kind.source_prefix());
        Self {
            text: format!(
                "{EXPRESSION_OPEN}{}{EXPRESSION_CLOSE}",
                kind.source(&parameters, &body)
            ),
            parameter_list_end: EXPRESSION_OPEN.len()
                + function_prefix.len()
                + parameters.len()
                + PARAMETER_LIST_END.len(),
        }
    }
}

impl DynamicFunctionKind {
    pub(super) const ALL: [Self; 4] = [
        Self::Ordinary,
        Self::Async,
        Self::Generator,
        Self::AsyncGenerator,
    ];

    pub(crate) fn from_source_prefix(prefix: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|kind| kind.source_prefix() == prefix)
    }

    #[cfg(feature = "native-execution")]
    pub(crate) fn native_parts<'a>(
        self,
        mode: &'a str,
        parameters: &'a str,
        body: &'a str,
    ) -> [&'a str; 5] {
        [
            mode,
            DYNAMIC_FUNCTION_GOAL,
            self.source_prefix(),
            parameters,
            body,
        ]
    }

    pub(super) fn source_prefix(self) -> &'static str {
        match self {
            Self::Ordinary => "function",
            Self::Async => "async function",
            Self::Generator => "function*",
            Self::AsyncGenerator => "async function*",
        }
    }

    pub(crate) fn source(self, parameters: &str, body: &str) -> String {
        format!(
            "{} {DYNAMIC_FUNCTION_PUBLIC_NAME}({parameters}\n) {{\n{body}\n}}",
            self.source_prefix()
        )
    }
}
pub(crate) struct EvalRegExpLiteral {
    pub(crate) span: Range<usize>,
    pub(crate) flags: String,
}

/// The first characters, past white space, `/*…*/` and `//` comments and opening
/// parentheses, after which a Script of one parenthesized regular expression literal may
/// still begin: the literal's own `/`, and the starts of the comments this scan leaves to
/// the parser (Annex B's `<!--` and `-->`, and a hashbang `#!`).
pub(super) const SINGLE_REGEXP_LITERAL_STARTS: [u8; 4] = *b"/<-#";
/// Arena bytes reserved per byte of module source: a parse of a module text allocates this many
/// times the text's length.
pub(super) const MODULE_ARENA_BYTES_PER_SOURCE_BYTE: usize = 6;
/// Arena bytes reserved per byte of TypeScript source, for a parse that only reads its structure.
pub(super) const TYPESCRIPT_ARENA_BYTES_PER_SOURCE_BYTE: usize = 4;
/// Source bytes per atom slot reserved up front in a compiler's atom table.
pub(super) const SOURCE_BYTES_PER_ATOM_HINT: usize = 32;

/// Whether `source` may be a Script of one (possibly parenthesized) regular expression
/// literal, which `Engine::eval_single_regexp_literal` then parses to decide: false only when
/// the first token past white space, ordinary comments and `(` is something else. Skipping
/// Rust's white space, which is ECMAScript's plus U+0085 and less U+FEFF, as well as U+FEFF,
/// keeps the test an over-approximation: it rejects no source the parse would accept.
pub(super) fn may_begin_single_regexp_literal(source: &str) -> bool {
    let mut rest = source;
    loop {
        rest = rest.trim_start_matches(|character: char| {
            character.is_whitespace() || character == '\u{FEFF}'
        });
        if let Some(after) = rest.strip_prefix("/*") {
            let Some(end) = after.find("*/") else {
                return true;
            };
            rest = &after[end + "*/".len()..];
        } else if let Some(after) = rest.strip_prefix("//") {
            let Some(end) = after.find(['\n', '\r', '\u{2028}', '\u{2029}']) else {
                return true;
            };
            rest = &after[end..];
        } else if let Some(after) = rest.strip_prefix('(') {
            rest = after;
        } else {
            return rest
                .bytes()
                .next()
                .is_some_and(|first| SINGLE_REGEXP_LITERAL_STARTS.contains(&first));
        }
    }
}
