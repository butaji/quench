//! The JavaScript-bound value model of a projected answer, and the record filter every
//! projection starts from.

use super::super::wire::{CLASS_IN, RecordData, RecordType, Response};

/// A JavaScript value in an answer, built on the VM thread.
#[derive(Clone, Debug)]
pub(crate) enum Field {
    Text(String),
    Number(f64),
    ArrayBuffer(Vec<u8>),
    Strings(Vec<String>),
    Undefined,
}

/// An object's properties in creation order.
pub(crate) type Object = Vec<(String, Field)>;

#[derive(Clone, Debug)]
pub(crate) enum Item {
    Text(String),
    Strings(Vec<String>),
    Object(Object),
}

#[derive(Clone, Debug)]
pub(crate) enum Answer {
    /// An array; `None` entries are holes, as c-ares' TLSA projection indexes by record.
    List(Vec<Option<Item>>),
    Object(Object),
}

/// A successful query: `oncomplete(0, answer[, ttls])`.
#[derive(Clone, Debug)]
pub(crate) struct Reply {
    pub(crate) answer: Answer,
    pub(crate) ttls: Option<Vec<u32>>,
}

pub(super) fn text(value: impl Into<String>) -> Field {
    Field::Text(value.into())
}

pub(super) fn number(value: impl Into<f64>) -> Field {
    Field::Number(value.into())
}

pub(super) fn property(name: &str, value: Field) -> (String, Field) {
    (name.to_owned(), value)
}

pub(super) fn list(items: Vec<Option<Item>>) -> Reply {
    Reply {
        answer: Answer::List(items),
        ttls: None,
    }
}

pub(super) fn texts(values: impl IntoIterator<Item = String>) -> Vec<Option<Item>> {
    values
        .into_iter()
        .map(|value| Some(Item::Text(value)))
        .collect()
}

/// TXT and CAA projections also accept CHAOS-class records.
const CLASS_CHAOS: u16 = 3;

/// The records of `kind` in the IN class, and in CHAOS too when `chaos` is set.
pub(super) fn records_in(
    response: &Response,
    kind: RecordType,
    chaos: bool,
) -> impl Iterator<Item = &RecordData> {
    response.answers.iter().filter_map(move |record| {
        let class_ok = record.class == CLASS_IN || (chaos && record.class == CLASS_CHAOS);
        (class_ok && record.kind == Some(kind)).then_some(&record.data)
    })
}
