use super::*;

impl Diagnostic {
    fn message(&self) -> &str {
        match self.kind {
            DiagnosticKind::Syntax | DiagnosticKind::Compilation => &self.message,
            DiagnosticKind::StackExhausted => crate::stack::STACK_EXHAUSTED_MESSAGE,
        }
    }

    /// Whether parsing or ECMAScript early-error validation rejected the source.
    /// Backend limits and unsupported syntax are separate compilation failures.
    pub fn is_syntax_error(&self) -> bool {
        self.kind == DiagnosticKind::Syntax
    }

    /// The UTF-8 offset in the source the diagnostic points at.
    pub fn offset(&self) -> u32 {
        self.span.start
    }

    /// The diagnostic message without a leading SyntaxError class name.
    pub fn syntax_message(&self) -> &str {
        let message = self.message();
        message.strip_prefix(SYNTAX_ERROR_PREFIX).unwrap_or(message)
    }

    /// A parse failure, reported with V8's message at OXC's position.
    pub(super) fn parse_failure(
        source_name: &str,
        source: &str,
        error: &oxc_diagnostics::OxcDiagnostic,
    ) -> Self {
        let offset = error.labels.first().map_or(0, |label| label.offset());
        Self {
            kind: DiagnosticKind::Syntax,
            source: source_name.into(),
            message: syntax_message::parse_failure(source, error),
            span: Span::new(offset, offset),
        }
    }

    pub(crate) fn is_stack_exhausted(&self) -> bool {
        self.kind == DiagnosticKind::StackExhausted
    }

    pub(super) fn stack_exhausted(source: &str) -> Self {
        Self {
            kind: DiagnosticKind::StackExhausted,
            source: source.into(),
            message: String::new(),
            span: Span::default(),
        }
    }

    pub(crate) fn unsupported(source: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            kind: DiagnosticKind::Compilation,
            source: source.into(),
            message: message.into(),
            span: Span::default(),
        }
    }
}
impl fmt::Debug for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Diagnostic")
            .field("source", &self.source)
            .field("message", &self.message())
            .field("span", &self.span)
            .finish()
    }
}
impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}..{}: {}",
            self.source,
            self.span.start,
            self.span.end,
            self.message()
        )
    }
}
