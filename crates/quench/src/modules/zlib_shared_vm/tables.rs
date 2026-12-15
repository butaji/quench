//! Constant tables of the zlib module: exported classes, convenience methods, factories, return codes and parameter prefixes.

use crate::modules::zlib_constants::{Mode, ZlibMode};

/// The exported constructors, their modes and parents.
pub(super) const PUBLIC_CLASSES: [(&str, Mode); 11] = [
    ("Deflate", Mode::Zlib(ZlibMode::Deflate)),
    ("Inflate", Mode::Zlib(ZlibMode::Inflate)),
    ("Gzip", Mode::Zlib(ZlibMode::Gzip)),
    ("Gunzip", Mode::Zlib(ZlibMode::Gunzip)),
    ("DeflateRaw", Mode::Zlib(ZlibMode::DeflateRaw)),
    ("InflateRaw", Mode::Zlib(ZlibMode::InflateRaw)),
    ("Unzip", Mode::Zlib(ZlibMode::Unzip)),
    ("BrotliCompress", Mode::BrotliCompress),
    ("BrotliDecompress", Mode::BrotliDecompress),
    ("ZstdCompress", Mode::ZstdCompress),
    ("ZstdDecompress", Mode::ZstdDecompress),
];

/// The convenience methods: the asynchronous name, the synchronous one and the class.
pub(super) const CONVENIENCE: [(&str, &str, &str); 11] = [
    ("deflate", "deflateSync", "Deflate"),
    ("gzip", "gzipSync", "Gzip"),
    ("deflateRaw", "deflateRawSync", "DeflateRaw"),
    ("unzip", "unzipSync", "Unzip"),
    ("inflate", "inflateSync", "Inflate"),
    ("gunzip", "gunzipSync", "Gunzip"),
    ("inflateRaw", "inflateRawSync", "InflateRaw"),
    ("brotliCompress", "brotliCompressSync", "BrotliCompress"),
    (
        "brotliDecompress",
        "brotliDecompressSync",
        "BrotliDecompress",
    ),
    ("zstdCompress", "zstdCompressSync", "ZstdCompress"),
    ("zstdDecompress", "zstdDecompressSync", "ZstdDecompress"),
];

/// The `create*` factories, in Node's order.
pub(super) const FACTORIES: [(&str, &str); 11] = [
    ("createDeflate", "Deflate"),
    ("createInflate", "Inflate"),
    ("createDeflateRaw", "DeflateRaw"),
    ("createInflateRaw", "InflateRaw"),
    ("createGzip", "Gzip"),
    ("createGunzip", "Gunzip"),
    ("createUnzip", "Unzip"),
    ("createBrotliCompress", "BrotliCompress"),
    ("createBrotliDecompress", "BrotliDecompress"),
    ("createZstdCompress", "ZstdCompress"),
    ("createZstdDecompress", "ZstdDecompress"),
];

/// The return codes `zlib.codes` translates both ways.
pub(super) const CODES: [&str; 9] = [
    "Z_OK",
    "Z_STREAM_END",
    "Z_NEED_DICT",
    "Z_ERRNO",
    "Z_STREAM_ERROR",
    "Z_DATA_ERROR",
    "Z_MEM_ERROR",
    "Z_BUF_ERROR",
    "Z_VERSION_ERROR",
];

/// The prefixes naming each parameterized family's parameters.
pub(super) const BROTLI_PARAMETERS: &str = "BROTLI_PARAM_";
pub(super) const ZSTD_COMPRESS_PARAMETERS: &str = "ZSTD_c_";
pub(super) const ZSTD_DECOMPRESS_PARAMETERS: &str = "ZSTD_d_";

/// The prefix of the constants the module re-exports as deprecated top-level members.
pub(super) const UNEXPORTED_CONSTANTS: &str = "BROTLI";

/// The words of a `DEP0108` warning for `bytesRead`'s getter and setter.
pub(super) const BYTES_READ_DEPRECATION: &str = "DEP0108";
pub(super) const BYTES_READ_GET_WARNING: &str = "zlib.bytesRead is deprecated and will change its meaning in the future. Use zlib.bytesWritten instead.";
pub(super) const BYTES_READ_SET_WARNING: &str =
    "Setting zlib.bytesRead is deprecated. This feature will be removed in the future.";

/// An unset slot in a parameter array (`fill(-1)` on a `Uint32Array`).
pub(super) const UNSET_PARAMETER: u32 = u32::MAX;
/// `2 ** 32`, the modulus of `ToUint32`.
/// The number of slots in `_writeState`: output then input bytes left.
pub(super) const WRITE_STATE_SLOTS: f64 = 2.0;

pub(super) const INTERNAL_ASSERTION_NOTE: &str = "This is caused by either a bug in Node.js or incorrect usage of Node.js internals.\nPlease open an issue with this stack trace at https://github.com/nodejs/node/issues\n";

/// The position of a method's third argument: the callback most of them take.
pub(super) const THIRD_ARGUMENT_INDEX: usize = 2;
