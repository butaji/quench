use crate::intl_prelude::*;

#[derive(Default)]
pub(super) struct CollatorOverrides {
    pub(super) numeric: bool,
    pub(super) case_first: bool,
    pub(super) ignore_punctuation: bool,
}

pub(super) struct CollatorRequest {
    pub(super) usage: String,
    pub(super) sensitivity: String,
    pub(super) ignore_punctuation: bool,
    pub(super) numeric: bool,
    pub(super) case_first: String,
    pub(super) collation: Option<String>,
    pub(super) overrides: CollatorOverrides,
}

impl CollatorRequest {
    pub(super) fn with_defaults() -> Self {
        Self {
            usage: "sort".into(),
            sensitivity: "variant".into(),
            ignore_punctuation: false,
            numeric: false,
            case_first: "false".into(),
            collation: None,
            overrides: CollatorOverrides::default(),
        }
    }
}

pub(super) struct ResolvedCollator {
    pub(super) locale: String,
    pub(super) usage: String,
    pub(super) sensitivity: String,
    pub(super) collation: String,
    pub(super) numeric: bool,
    pub(super) case_first: String,
    pub(super) ignore_punctuation: bool,
}

pub(super) fn boolean_value(flag: bool) -> Value {
    if flag { Value::TRUE } else { Value::FALSE }
}
