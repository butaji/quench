use crate::intl_prelude::*;
use quench_intl::{CollatorCaseFirst, CollatorSensitivity, CollatorUsage};

#[derive(Default)]
pub(super) struct CollatorOverrides {
    pub(super) numeric: bool,
    pub(super) case_first: bool,
    pub(super) ignore_punctuation: bool,
}

pub(super) struct CollatorRequest {
    pub(super) usage: CollatorUsage,
    pub(super) sensitivity: CollatorSensitivity,
    pub(super) ignore_punctuation: bool,
    pub(super) numeric: bool,
    pub(super) case_first: CollatorCaseFirst,
    pub(super) collation: Option<String>,
    pub(super) overrides: CollatorOverrides,
}

impl CollatorRequest {
    pub(super) fn with_defaults() -> Self {
        Self {
            usage: CollatorUsage::Sort,
            sensitivity: CollatorSensitivity::Variant,
            ignore_punctuation: false,
            numeric: false,
            case_first: CollatorCaseFirst::False,
            collation: None,
            overrides: CollatorOverrides::default(),
        }
    }
}

pub(super) struct ResolvedCollatorOptions {
    pub(super) locale: String,
    pub(super) usage: CollatorUsage,
    pub(super) sensitivity: CollatorSensitivity,
    pub(super) collation: String,
    pub(super) numeric: bool,
    pub(super) case_first: CollatorCaseFirst,
    pub(super) ignore_punctuation: bool,
}

pub(super) fn boolean_value(flag: bool) -> Value {
    if flag { Value::TRUE } else { Value::FALSE }
}
