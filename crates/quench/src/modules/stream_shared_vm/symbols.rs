//! The symbols the stream classes key their private and protocol slots with, and where each
//! symbol comes from.

use quench_runtime::{RootId, RootedError};

use crate::modules::js::{Context, Outcome, call_method, get, is_undefined};

/// The symbols the stream classes key their private and protocol slots with.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Slot {
    State,
    ErroredValue,
    DefaultEncodingValue,
    DecoderValue,
    EncodingValue,
    OnFinishedValue,
    WriteCbValue,
    AfterWriteTickInfoValue,
    BufferedValue,
    OnConstructed,
    Destroy,
    Construct,
    Callback,
    PairCallback,
    OtherSide,
    IsDestroyed,
    IsErrored,
    IsReadable,
    IsWritable,
    IsDisturbed,
    Rejection,
    AsyncDispose,
    AsyncIterator,
    Iterator,
    HasInstance,
    Dispose,
}

/// Where a slot's symbol comes from.
#[derive(Clone, Copy)]
enum SymbolSource {
    /// A fresh `Symbol(description)`, private to the module.
    Private(&'static str),
    /// A private name no reflection exposes (a class's `#field`).
    PrivateName(&'static str),
    /// `Symbol.for(key)`, shared with every library that names it.
    Registered(&'static str),
    /// A well-known `Symbol[name]`.
    WellKnown(&'static str),
    /// A well-known `Symbol[name]`, or `Symbol.for(key)` where the engine lacks it.
    WellKnownOr(&'static str, &'static str),
}

/// Each slot's symbol source, in `Slot` order.
const SOURCES: [SymbolSource; Slot::ALL.len()] = [
    SymbolSource::Private("kState"),
    SymbolSource::Private("kErroredValue"),
    SymbolSource::Private("kDefaultEncodingValue"),
    SymbolSource::Private("kDecoderValue"),
    SymbolSource::Private("kEncodingValue"),
    SymbolSource::Private("kOnFinishedValue"),
    SymbolSource::Private("kWriteCbValue"),
    SymbolSource::Private("kAfterWriteTickInfoValue"),
    SymbolSource::Private("kBufferedValue"),
    SymbolSource::Private("kOnConstructed"),
    SymbolSource::Private("kDestroy"),
    SymbolSource::Private("kConstruct"),
    SymbolSource::Private("kCallback"),
    SymbolSource::Private("Callback"),
    SymbolSource::PrivateName("#otherSide"),
    SymbolSource::Registered("nodejs.stream.destroyed"),
    SymbolSource::Registered("nodejs.stream.errored"),
    SymbolSource::Registered("nodejs.stream.readable"),
    SymbolSource::Registered("nodejs.stream.writable"),
    SymbolSource::Registered("nodejs.stream.disturbed"),
    SymbolSource::Registered("nodejs.rejection"),
    SymbolSource::WellKnownOr("asyncDispose", "nodejs.asyncDispose"),
    SymbolSource::WellKnown("asyncIterator"),
    SymbolSource::WellKnown("iterator"),
    SymbolSource::WellKnown("hasInstance"),
    SymbolSource::WellKnownOr("dispose", "nodejs.dispose"),
];

impl Slot {
    pub(super) const ALL: [Self; 26] = [
        Self::State,
        Self::ErroredValue,
        Self::DefaultEncodingValue,
        Self::DecoderValue,
        Self::EncodingValue,
        Self::OnFinishedValue,
        Self::WriteCbValue,
        Self::AfterWriteTickInfoValue,
        Self::BufferedValue,
        Self::OnConstructed,
        Self::Destroy,
        Self::Construct,
        Self::Callback,
        Self::PairCallback,
        Self::OtherSide,
        Self::IsDestroyed,
        Self::IsErrored,
        Self::IsReadable,
        Self::IsWritable,
        Self::IsDisturbed,
        Self::Rejection,
        Self::AsyncDispose,
        Self::AsyncIterator,
        Self::Iterator,
        Self::HasInstance,
        Self::Dispose,
    ];

    fn source(self) -> SymbolSource {
        SOURCES[self as usize]
    }
}

/// Retains each slot's symbol, in `Slot` order.
pub(super) fn retain_slots(c: &mut Context<'_>) -> Result<[RootId; Slot::ALL.len()], RootedError> {
    let undefined = c.undefined();
    let mut slots = [undefined; Slot::ALL.len()];
    for (index, slot) in Slot::ALL.iter().enumerate() {
        let symbol = make_symbol(c, slot.source())?;
        slots[index] = c.retain(symbol)?;
    }
    Ok(slots)
}

fn make_symbol(c: &mut Context<'_>, source: SymbolSource) -> Outcome {
    let global = c.global_root()?;
    let symbol = get(c, global, "Symbol")?;
    let registered = |c: &mut Context<'_>, key: &str| {
        let description = c.string_rooted(key);
        call_method(c, symbol, "for", &[description])
    };
    match source {
        SymbolSource::Private(description) => Ok(c.symbol_rooted(Some(description))),
        SymbolSource::PrivateName(description) => Ok(c.private_symbol_rooted(Some(description))),
        SymbolSource::Registered(key) => registered(c, key),
        SymbolSource::WellKnown(name) => get(c, symbol, name),
        SymbolSource::WellKnownOr(name, key) => {
            let known = get(c, symbol, name)?;
            if is_undefined(c, known) {
                registered(c, key)
            } else {
                Ok(known)
            }
        }
    }
}
