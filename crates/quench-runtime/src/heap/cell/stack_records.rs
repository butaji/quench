//! Call sites and captured stack data.

use super::*;

#[derive(Clone, Debug)]
pub enum CallSiteLocation {
    Source {
        file_name: String,
        line: u32,
        column: u32,
    },
    Native,
}

#[derive(Clone, Debug)]
pub enum CallSiteName {
    /// Resolve the safe debug name when a CallSite is read, not at capture.
    Callable(Value),
    Static(JsString),
    Anonymous,
}

/// Where eval or `Function` code came from, as its call sites report it.
#[derive(Clone, Debug)]
pub enum EvalOrigin {
    /// The `eval at <caller> (<location>)` text of the compiling caller.
    Caller(JsString),
    /// The code's own `//# sourceURL`, which V8 shows in place of both its caller and the
    /// `<anonymous>` script name.
    SourceUrl(JsString),
}

impl EvalOrigin {
    /// What `getEvalOrigin` reports and an eval nested in this code quotes as its caller.
    pub(crate) fn text(&self) -> &JsString {
        match self {
            Self::Caller(text) | Self::SourceUrl(text) => text,
        }
    }
}

#[derive(Clone, Debug)]
pub struct CallSiteRecord {
    pub(crate) location: CallSiteLocation,
    pub(crate) name: CallSiteName,
    pub(crate) this_value: Value,
    pub(crate) hide_identity: bool,
    pub(crate) is_constructor: bool,
    pub(crate) eval_origin: Option<EvalOrigin>,
}

impl CallSiteRecord {
    pub(super) fn visit_roots(&self, visit: &mut impl FnMut(Value)) {
        visit(self.this_value);
        if let CallSiteName::Callable(function) = self.name {
            visit(function);
        }
    }
}

#[derive(Clone, Debug)]
pub enum StackData {
    Captured {
        records: Vec<CallSiteRecord>,
        source: Option<crate::bytecode::ProgramSource>,
    },
    Formatted(Value),
    CallSite(CallSiteRecord),
}

impl StackData {
    pub(super) fn allocated_bytes(&self) -> usize {
        fn record_bytes(record: &CallSiteRecord) -> usize {
            (match &record.location {
                CallSiteLocation::Source { file_name, .. } => file_name.capacity(),
                CallSiteLocation::Native => 0,
            }) + match &record.name {
                CallSiteName::Static(name) => name.capacity(),
                _ => 0,
            }
        }
        match self {
            Self::Captured { records, .. } => {
                records.capacity() * std::mem::size_of::<CallSiteRecord>()
                    + records.iter().map(record_bytes).sum::<usize>()
            }
            Self::CallSite(record) => record_bytes(record),
            Self::Formatted(_) => 0,
        }
    }
}
