//! An image's runtime at rest, mapped from a dump instead of decoded from its snapshot.
//!
//! A run saved at its first wait for input (`aot::prefix::reach_wait`) resumes by decoding its
//! saved runtime (`SavedWait::rest`), most of an image's start. The build runs the image once
//! more per saved run, with every allocation in the dump arena (`quench_alloc::begin_dump`)
//! and every reservation at its fixed address (`quench_alloc::map_anonymous`), on a worker
//! whose stack, and so its thread-locals, sits at a fixed address
//! (`quench_alloc::run_on_fixed_stack`); once the snapshot is decoded it writes the process
//! memory that state lies in (`write`). The build keeps of the statics and thread-locals only
//! the runtime's own that the run changed (`finish`) and appends the dump to the image. As the
//! image starts it maps the dump back at the same addresses (`adopt`) and binds the host to
//! its own process (`NodeHost::adopt_process`), where the decode would have run.
//!
//! A start that cannot have every address, or runs under a configuration the dump did not
//! (`adoptable`), decodes the snapshot as before.

mod adopt;
mod capture;
mod encode;
mod finish;

pub(crate) use adopt::{adopt, adopt_from, adoptable, append};
pub(crate) use capture::{begin, write};
pub(crate) use finish::finish;

use capture::thread_pointer;
use encode::Header;

use std::fs::File;
use std::os::unix::fs::FileExt;

/// `WAIT:PATH`: the run dumps the saved run `WAIT` to `PATH` once it is restored.
pub(crate) const DUMP_VARIABLE: &str = "QUENCH_IMAGE_DUMP";
const MAGIC: [u8; 8] = *b"QNCHDMP1";
const TRAILER_MAGIC: [u8; 8] = *b"QNCHDMPT";
const PAGE: usize = 4096;
/// The arena's address.
const ARENA_BASE: u64 = quench_alloc::DUMP_BASE as u64;
/// The bytes of a word of the dump: its header's fields and its patches' and foreign names'
/// lengths are little-endian words of this size.
const DUMP_WORD_BYTES: usize = size_of::<u64>();
/// The bytes of a dump's prefix: its magic and its header's length.
const HEADER_PREFIX_BYTES: usize = 2 * DUMP_WORD_BYTES;
/// Where the header's length lies, after the magic.
const HEADER_LENGTH_FIELD: std::ops::Range<usize> = DUMP_WORD_BYTES..HEADER_PREFIX_BYTES;
/// The bit of a run's address that marks it as mapped from the file.
const MAPPED_FLAG_BIT: u32 = 63;
/// The bit a run's packed word shifts its length to; the page index of its place lies below.
const RUN_LENGTH_SHIFT: u32 = 32;
/// The mask of a run's packed word's place, its page index.
const RUN_PAGE_MASK: u64 = (1 << RUN_LENGTH_SHIFT) - 1;
/// The words a run takes in the header's table: its address with its flag, and its length and place.
const WORDS_PER_RUN: usize = 2;
/// A place past any file: the table's size is measured with the dump placed there, so it does not
/// depend on the dump's own place.
const UNPLACED_DATA: u64 = 1 << 62;
/// The bytes of a trailer's footer: its length and its magic.
const TRAILER_FOOTER_BYTES: usize = 2 * DUMP_WORD_BYTES;
/// The bytes of one saved run's entry in a trailer: its dump's offset and length.
const TRAILER_ENTRY_BYTES: usize = 2 * DUMP_WORD_BYTES;

/// A dump: as the dumping run writes it (`write`), its statics and thread-local block whole;
/// as the build appends it (`finish`), only the runtime's own words the run changed.
#[derive(Default)]
pub(crate) struct Dump {
    pub(crate) wait: u64,
    /// The `Box<(EntryRuntime, NativeJsProgram)>` the run leaked.
    pub(crate) root: u64,
    /// `quench_alloc::fixed_space_next` after the run.
    pub(crate) fixed_next: u64,
    /// Anonymous mappings the run made: start, length, protection.
    pub(crate) regions: Vec<(u64, u64, u64)>,
    /// Resident pages of those, of the arena and of the fixed layout table: address, bytes, and
    /// whether the page maps straight from the file (the arena's, which the run never gives
    /// back to the kernel) or is copied (a reservation's, whose released pages must read zero).
    pub(crate) runs: Vec<(u64, Vec<u8>, bool)>,
    /// Static words: address, bytes.
    pub(crate) statics: Vec<(u64, Vec<u8>)>,
    /// Thread-local words of the worker: distance below the thread pointer, bytes.
    pub(crate) tls: Vec<(u64, Vec<u8>)>,
    /// Ranges of the dumping process no dumped word may point into: start, end, name.
    pub(crate) foreign: Vec<(u64, u64, String)>,
}

fn put(out: &mut Vec<u8>, value: u64) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn take(bytes: &[u8], at: &mut usize) -> Result<u64, String> {
    let word = bytes
        .get(*at..*at + DUMP_WORD_BYTES)
        .ok_or("truncated image dump")?;
    *at += DUMP_WORD_BYTES;
    Ok(u64::from_le_bytes(
        word.try_into().map_err(|_| "truncated image dump")?,
    ))
}

/// The saved run this process dumps (`DUMP_VARIABLE`), if it dumps one.
pub(crate) fn requested_wait() -> Option<usize> {
    let value = std::env::var(DUMP_VARIABLE).ok()?;
    value.split_once(':')?.0.parse().ok()
}
