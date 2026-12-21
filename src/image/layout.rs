//! Where an image lives in the address space of the runtime, and the header at the
//! start of its `.qdata`. The image's addresses are fixed; the only words the loader writes are the
//! shim calls of `.qcode` (`clif::link_shims`).

use crate::vm::Vm;

/// The page the image's segments are aligned to. Apple Silicon maps files only at 16 KiB
/// boundaries, so `mmap` of a trailer segment needs the host's larger page there.
#[cfg(target_os = "macos")]
pub const PAGE: usize = 1 << 14;
#[cfg(not(target_os = "macos"))]
pub const PAGE: usize = 1 << 12;
/// `.qcode`: native code, read and execute. macOS arm64 loads the executable itself at
/// 0x1_0000_0000, so that OS uses free ranges above it.
#[cfg(not(target_os = "macos"))]
pub const QCODE_BASE: usize = 0x1_0000_0000;
#[cfg(target_os = "macos")]
pub const QCODE_BASE: usize = 0x3_0000_0000;
/// `.qdata`: the startup heap, read and write, private.
#[cfg(not(target_os = "macos"))]
pub const QDATA_BASE: usize = 0x2_0000_0000;
#[cfg(target_os = "macos")]
pub const QDATA_BASE: usize = 0x3_1000_0000;
/// The address space of `.qdata`: the image, then the zero pages the arena continues into at run
/// time (reserved, committed as they are touched).
pub const QDATA_RESERVE: usize = 1 << 30;

/// The independent startup heaps carried by a single executable.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(usize)]
pub enum Language {
    Lua = 1,
    Js,
    Qc,
}

impl Language {
    pub const ALL: [Self; 3] = [Self::Lua, Self::Js, Self::Qc];

    pub fn extension(self) -> &'static str {
        match self {
            Self::Lua => "lua",
            Self::Js => "js",
            Self::Qc => "qc",
        }
    }

    pub fn script(path: &std::path::Path) -> Self {
        let ext = path.extension().and_then(|s| s.to_str());
        Self::ALL.into_iter().find(|lang| Some(lang.extension()) == ext).unwrap_or(Self::Lua)
    }
}

/// The suffix of the file, beside the QX worker's output, that holds its `.qcode`.
pub const CODE_SUFFIX: &str = ".qcode";

/// The header's identification: an image of this format.
pub const MAGIC: [u8; 8] = *b"QLIMG\0\0\x02";

/// The first bytes of `.qdata`. The heap follows it.
#[repr(C)]
pub struct Header {
    pub magic: [u8; 8],
    /// The ABI hash of the bootstrap's import table the image was built against.
    pub abi: u64,
    /// The allocator's state: where it bumps next, and its free blocks.
    pub arena: super::arena::Arena,
    /// The startup VM, ready to run a script.
    pub vm: *mut Vm,
    /// Pinned compiler for QC or JS. Lua keeps its generator in globals.
    pub compiler: crate::value::Value,
}

/// Where the heap starts: after the header, on a cache line.
pub const HEAP_START: usize = QDATA_BASE + size_of::<Header>().next_multiple_of(64);
