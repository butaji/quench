//! The key of a shard's object, the name it is kept under in `OUT_DIR/objects/` and in the shared cache: the
//! toolchain (rustc's path and its `-vV`), the target, every argument of the shard's optimized compile (cpu, cfgs, the
//! flags file's flags), and the closure of IR its rows reach (`ir_key`). An object is reused wherever its key is the
//! same, on any rerun, branch or box; the rows' checks still run on every read.

use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
};

/// FNV-1a over 128 bits: a stable hash (the standard library's is not promised across releases), wide enough that
/// two different inputs never share a key in practice.
#[derive(Clone, Copy)]
struct Fnv(u128);

impl Fnv {
    const OFFSET: u128 = 0x6c62_272e_07bb_0142_62b8_2175_6295_c58d;
    const PRIME: u128 = 0x0000_0000_0100_0000_0000_0000_0000_013b;

    fn new() -> Self {
        Self(Self::OFFSET)
    }

    fn bytes(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u128::from(*byte)).wrapping_mul(Self::PRIME);
        }
    }

    /// `bytes` with its length first, so the concatenation of two fields is not ambiguous.
    fn field(&mut self, bytes: &[u8]) {
        self.bytes(&(bytes.len() as u64).to_le_bytes());
        self.bytes(bytes);
    }
}

/// The key of a shard object built by `rustc` with `args` from rows whose IR closure is `closure`, as hex.
pub fn object_key(rustc: &Path, args: &[String], closure: &str) -> String {
    let mut hash = Fnv::new();
    hash.field(rustc.as_os_str().as_encoded_bytes());
    hash.field(&toolchain(rustc));
    hash.field(std::env::var("TARGET").unwrap_or_default().as_bytes());
    for arg in args {
        hash.field(arg.as_bytes());
    }
    hash.field(closure.as_bytes());
    format!("{:032x}", hash.0)
}

/// The digest of the inputs every shard key is made of at once: the toolchain, the target, the arguments of each
/// variant's shard command, and the contents of every file in `files` (`inputs_key` in `build.rs`).
pub fn inputs_key(rustc: &Path, args: &[String], files: &[PathBuf]) -> String {
    let mut hash = Fnv::new();
    hash.field(rustc.as_os_str().as_encoded_bytes());
    hash.field(&toolchain(rustc));
    hash.field(std::env::var("TARGET").unwrap_or_default().as_bytes());
    for arg in args {
        hash.field(arg.as_bytes());
    }
    for file in files {
        hash.field(file.as_os_str().as_encoded_bytes());
        hash.field(&fs::read(file).unwrap_or_default());
    }
    format!("{:032x}", hash.0)
}

/// `rustc -vV`, read once.
fn toolchain(rustc: &Path) -> Vec<u8> {
    static VERSION: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();
    VERSION
        .get_or_init(|| {
            Command::new(rustc)
                .arg("-vV")
                .output()
                .map(|output| output.stdout)
                .unwrap_or_default()
        })
        .clone()
}
