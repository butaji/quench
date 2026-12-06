//! Compilation sites and the preparation errors they report.

#[derive(Clone, Copy, Debug)]
pub enum CompilationSite {
    Harness,
    Entry,
    Dependency,
}

pub(super) fn compile_failure(
    errors: &[quench_runtime::Diagnostic],
    site: CompilationSite,
) -> String {
    if !errors.is_empty()
        && errors
            .iter()
            .all(quench_runtime::Diagnostic::is_syntax_error)
    {
        let phase = match site {
            CompilationSite::Harness => "harness",
            CompilationSite::Entry => "runtime",
            CompilationSite::Dependency => "resolution",
        };
        format!("quench {phase} SyntaxError: {errors:?}")
    } else {
        format!("quench compilation failed: {errors:?}")
    }
}

#[derive(Debug)]
pub enum NativePreparationError {
    Source {
        site: CompilationSite,
        diagnostics: Vec<quench_runtime::Diagnostic>,
    },
    Other(String),
}
impl From<String> for NativePreparationError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}
impl std::fmt::Display for NativePreparationError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Source {
                site: CompilationSite::Harness,
                diagnostics,
            } => write!(f, "quench AOT harness SyntaxError: {diagnostics:?}"),
            Self::Source { site, diagnostics } => f.write_str(&compile_failure(diagnostics, *site)),
            Self::Other(message) => f.write_str(message),
        }
    }
}
impl NativePreparationError {
    pub fn expected_syntax_negative(&self, metadata: &crate::TestMetadata) -> bool {
        match self {
            Self::Source { site, diagnostics }
                if !diagnostics.is_empty()
                    && diagnostics
                        .iter()
                        .all(quench_runtime::Diagnostic::is_syntax_error)
                    && metadata.negative_type.as_deref() == Some("SyntaxError") =>
            {
                match site {
                    CompilationSite::Entry => {
                        matches!(metadata.negative_phase.as_deref(), Some("parse" | "early"))
                    }
                    CompilationSite::Dependency => {
                        metadata.negative_phase.as_deref() == Some("resolution")
                    }
                    CompilationSite::Harness => false,
                }
            }
            _ => false,
        }
    }
}
