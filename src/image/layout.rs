//! Where an image lives in the address space of the static non-PIE runtime, and the header at the
//! start of its `.qdata`. The runtime takes every address as it is: nothing is relocated at load.

use crate::vm::Vm;

/// The page the ELF segments are aligned to.
pub const PAGE: usize = 1 << 12;
/// The image's program header table, mapped read-only (the kernel reports it as `AT_PHDR`).
pub const QPHDR_BASE: usize = 0x0_8000_0000;
/// `.qcode`: native code, read and execute.
pub const QCODE_BASE: usize = 0x1_0000_0000;
/// `.qdata`: the startup heap, read and write, private.
pub const QDATA_BASE: usize = 0x2_0000_0000;
/// The address space of `.qdata`: the image, then the zero pages the arena continues into at run
/// time (reserved, committed as they are touched).
pub const QDATA_RESERVE: usize = 1 << 30;

/// The suffix of the file, beside a bootstrap's `--image` output, that holds its `.qcode`.
pub const CODE_SUFFIX: &str = ".qcode";

/// The header's identification: an image of this format.
pub const MAGIC: [u8; 8] = *b"QLIMG\0\0\x01";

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
}

/// Where the heap starts: after the header, on a cache line.
pub const HEAP_START: usize = QDATA_BASE + size_of::<Header>().next_multiple_of(64);
