//! Zlib families: which family a mode belongs to, and each family's flush flags and their order.

use crate::modules::zlib_constants::{self as constants, Mode};

/// The family a mode belongs to: its handle, flush flags and parameter form.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Family {
    Zlib,
    Brotli,
    Zstd,
}

/// A family's flushes: the default per write, the one ending the stream, the one `flush()`
/// uses, and the bounds an option must lie in.
pub(super) struct Flushes {
    pub(super) flush: f64,
    pub(super) finish: f64,
    pub(super) full: f64,
    pub(super) bounds: (f64, f64),
}

impl Family {
    pub(super) fn of(mode: Mode) -> Self {
        match mode {
            Mode::BrotliCompress | Mode::BrotliDecompress => Self::Brotli,
            Mode::ZstdCompress | Mode::ZstdDecompress => Self::Zstd,
            Mode::Deflate
            | Mode::Inflate
            | Mode::Gzip
            | Mode::Gunzip
            | Mode::DeflateRaw
            | Mode::InflateRaw
            | Mode::Unzip => Self::Zlib,
        }
    }

    pub(super) fn flushes(self) -> Flushes {
        match self {
            Self::Zlib => Flushes {
                flush: constants::Z_NO_FLUSH,
                finish: constants::Z_FINISH,
                full: constants::Z_FULL_FLUSH,
                bounds: (constants::Z_NO_FLUSH, constants::Z_BLOCK),
            },
            Self::Brotli => Flushes {
                flush: constants::BROTLI_OPERATION_PROCESS,
                finish: constants::BROTLI_OPERATION_FINISH,
                full: constants::BROTLI_OPERATION_FLUSH,
                bounds: (
                    constants::BROTLI_OPERATION_PROCESS,
                    constants::BROTLI_OPERATION_EMIT_METADATA,
                ),
            },
            Self::Zstd => Flushes {
                flush: constants::ZSTD_E_CONTINUE,
                finish: constants::ZSTD_E_END,
                full: constants::ZSTD_E_FLUSH,
                bounds: (constants::ZSTD_E_CONTINUE, constants::ZSTD_E_END),
            },
        }
    }
}

/// The zlib flush flags from weakest to strongest (`kFlushFlagList`).
pub(super) const FLUSH_ORDER: [f64; 6] = [
    constants::Z_NO_FLUSH,
    constants::Z_BLOCK,
    constants::Z_PARTIAL_FLUSH,
    constants::Z_SYNC_FLUSH,
    constants::Z_FULL_FLUSH,
    constants::Z_FINISH,
];

pub(super) fn flushiness(flag: f64) -> Option<usize> {
    FLUSH_ORDER.iter().position(|candidate| *candidate == flag)
}

/// `maxFlush(a, b)`: the stronger flush; `b` unless `a` is ranked above it.
pub(super) fn max_flush(a: f64, b: f64) -> f64 {
    match (flushiness(a), flushiness(b)) {
        (Some(first), Some(second)) if first > second => a,
        _ => b,
    }
}
