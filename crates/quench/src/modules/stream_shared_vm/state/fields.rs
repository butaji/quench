//! The state property table: which bit or held value each `ReadableState` and `WritableState`
//! property projects, and the data index an accessor carries to find its row.

use super::*;

/// What a held-value field reads while its bit is clear.
#[derive(Clone, Copy)]
pub(super) enum Absent {
    Null,
    Undefined,
    Nop,
    EmptyArray,
}

/// A state property, as the state prototype's accessor projects it.
#[derive(Clone, Copy)]
pub(super) enum Field {
    Flag(u32),
    /// A value held in `slot` while `bit` is set. `always` stores every assigned value,
    /// not only truthy ones.
    Held {
        bit: u32,
        slot: Slot,
        absent: Absent,
        always: bool,
    },
    /// `'utf8'` while `bit` is set, otherwise the held encoding.
    DefaultEncoding(u32),
    /// `null`/`undefined` (`absent`) without `has`, otherwise whether `on` is set.
    Tristate {
        has: u32,
        on: u32,
        absent: Absent,
    },
    Paused,
    PipesCount,
    BufferedRequestCount,
}

pub(super) const READABLE_FIELDS: &[(&str, Field)] = &[
    ("objectMode", Field::Flag(OBJECT_MODE)),
    ("ended", Field::Flag(readable::ENDED)),
    ("endEmitted", Field::Flag(readable::END_EMITTED)),
    ("reading", Field::Flag(readable::READING)),
    ("constructed", Field::Flag(CONSTRUCTED)),
    ("sync", Field::Flag(readable::SYNC)),
    ("needReadable", Field::Flag(readable::NEED_READABLE)),
    ("emittedReadable", Field::Flag(readable::EMITTED_READABLE)),
    (
        "readableListening",
        Field::Flag(readable::READABLE_LISTENING),
    ),
    ("resumeScheduled", Field::Flag(readable::RESUME_SCHEDULED)),
    ("errorEmitted", Field::Flag(ERROR_EMITTED)),
    ("emitClose", Field::Flag(EMIT_CLOSE)),
    ("autoDestroy", Field::Flag(AUTO_DESTROY)),
    ("destroyed", Field::Flag(DESTROYED)),
    ("closed", Field::Flag(CLOSED)),
    ("closeEmitted", Field::Flag(CLOSE_EMITTED)),
    ("multiAwaitDrain", Field::Flag(readable::MULTI_AWAIT_DRAIN)),
    ("readingMore", Field::Flag(readable::READING_MORE)),
    ("dataEmitted", Field::Flag(readable::DATA_EMITTED)),
    (
        "errored",
        Field::Held {
            bit: ERRORED,
            slot: Slot::ErroredValue,
            absent: Absent::Null,
            always: false,
        },
    ),
    (
        "defaultEncoding",
        Field::DefaultEncoding(readable::DEFAULT_UTF8_ENCODING),
    ),
    (
        "decoder",
        Field::Held {
            bit: readable::DECODER,
            slot: Slot::DecoderValue,
            absent: Absent::Null,
            always: false,
        },
    ),
    (
        "encoding",
        Field::Held {
            bit: readable::ENCODING,
            slot: Slot::EncodingValue,
            absent: Absent::Null,
            always: false,
        },
    ),
    (
        "flowing",
        Field::Tristate {
            has: readable::HAS_FLOWING,
            on: readable::FLOWING,
            absent: Absent::Null,
        },
    ),
    ("pipesCount", Field::PipesCount),
    ("paused", Field::Paused),
];

pub(super) const WRITABLE_FIELDS: &[(&str, Field)] = &[
    ("objectMode", Field::Flag(OBJECT_MODE)),
    ("finalCalled", Field::Flag(writable::FINAL_CALLED)),
    ("needDrain", Field::Flag(writable::NEED_DRAIN)),
    ("ending", Field::Flag(writable::ENDING)),
    ("ended", Field::Flag(writable::ENDED)),
    ("finished", Field::Flag(writable::FINISHED)),
    ("destroyed", Field::Flag(DESTROYED)),
    ("decodeStrings", Field::Flag(writable::DECODE_STRINGS)),
    ("writing", Field::Flag(writable::WRITING)),
    ("sync", Field::Flag(writable::SYNC)),
    ("bufferProcessing", Field::Flag(writable::BUFFER_PROCESSING)),
    ("constructed", Field::Flag(CONSTRUCTED)),
    ("prefinished", Field::Flag(writable::PREFINISHED)),
    ("errorEmitted", Field::Flag(ERROR_EMITTED)),
    ("emitClose", Field::Flag(EMIT_CLOSE)),
    ("autoDestroy", Field::Flag(AUTO_DESTROY)),
    ("closed", Field::Flag(CLOSED)),
    ("closeEmitted", Field::Flag(CLOSE_EMITTED)),
    ("allBuffers", Field::Flag(writable::ALL_BUFFERS)),
    ("allNoop", Field::Flag(writable::ALL_NOOP)),
    (
        "errored",
        Field::Held {
            bit: ERRORED,
            slot: Slot::ErroredValue,
            absent: Absent::Null,
            always: false,
        },
    ),
    (
        "writable",
        Field::Tristate {
            has: writable::HAS_WRITABLE,
            on: writable::WRITABLE,
            absent: Absent::Undefined,
        },
    ),
    (
        "defaultEncoding",
        Field::DefaultEncoding(writable::DEFAULT_UTF8_ENCODING),
    ),
    (
        "writecb",
        Field::Held {
            bit: writable::WRITE_CB,
            slot: Slot::WriteCbValue,
            absent: Absent::Nop,
            always: true,
        },
    ),
    (
        "afterWriteTickInfo",
        Field::Held {
            bit: writable::AFTER_WRITE_TICK_INFO,
            slot: Slot::AfterWriteTickInfoValue,
            absent: Absent::Null,
            always: true,
        },
    ),
    (
        "buffered",
        Field::Held {
            bit: writable::BUFFERED,
            slot: Slot::BufferedValue,
            absent: Absent::EmptyArray,
            always: true,
        },
    ),
];

/// Fields with no setter.
pub(super) fn read_only(field: Field) -> bool {
    matches!(field, Field::PipesCount | Field::BufferedRequestCount)
}

/// The field an accessor's data index names: the readable fields, then the writable ones,
/// then `bufferedRequestCount`.
pub(super) fn field(index: usize) -> Field {
    match index.checked_sub(READABLE_FIELDS.len()) {
        None => READABLE_FIELDS[index].1,
        Some(index) => WRITABLE_FIELDS
            .get(index)
            .map_or(Field::BufferedRequestCount, |(_, field)| *field),
    }
}
