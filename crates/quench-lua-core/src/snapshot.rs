//! The startup snapshot of a words run. A run that records one starts the process's dump arena
//! (`quench_alloc::begin_dump`) before it allocates anything it keeps, so every block the machine
//! and the printed program reach lies at `DUMP_BASE`. At the point the program is ready to run,
//! the arena and the two structs are written. A later run of the same key maps the arena back at
//! `DUMP_BASE`, maps the library image at `IMAGE_AT` (the dump mapped it there, so the store's base
//! is not stored), and takes the structs from the file: no parse, lowering, library boot, partial
//! evaluation or printing. Pointers stay valid because the binary is not position-independent
//! (`relocation-model=static`) and every block they reach is in the arena or the image.

use std::fs::File;
use std::io::Read;
use std::mem::size_of;
use std::os::fd::AsRawFd;
use std::path::{Path, PathBuf};

use quench_alloc::{DUMP_BASE, IMAGE_AT, begin_dump, end_dump};
use quench_core::kernel::Machine;
use std::os::unix::fs::MetadataExt;
use quench_core::pipeline::{Printed, library_digest, library_image, snapshot_file, write_atomically};

const MAGIC: &[u8; 8] = b"QSNAP002";
/// A header word: a `u64`, little-endian.
const HEADER_WORD: usize = size_of::<u64>();
/// The header's words after the magic: the arena's length and offset, the two structs' sizes, the
/// key's length and the library image's length.
const HEADER_WORDS: usize = 6;
const HEADER_LEN: usize = MAGIC.len() + HEADER_WORDS * HEADER_WORD;
const PAGE: usize = 4096;
/// The environment switches under which a run takes no snapshot: each one changes what runs.
const SWITCHES: [&str; 4] = ["QUENCH_TRACE", "QUENCH_DEV", "QUENCH_CORE_PE", "QUENCH_CORE_NATIVE"];
/// The switch that selects the words path, the only one a snapshot holds.
const WORDS: &str = "QUENCH_CORE_WORDS";
/// The running executable's file.
const EXECUTABLE: &str = "/proc/self/exe";

/// How the run starts.
pub enum Plan {
    Off,
    Restore(Restored),
    Record(Recording),
}

/// The machine and the printed program of a snapshot, ready to run.
pub struct Restored {
    pub machine: Machine,
    pub printed: Printed,
}

/// A run that writes its snapshot to `file` under `key` once the program is printed.
pub struct Recording {
    file: PathBuf,
    key: Vec<u8>,
    image_len: usize,
}

/// Decides how the run of the script at `path` starts. Called before the process enables its
/// allocator: a recording starts the dump arena, and a restore maps it.
pub fn plan(path: &Path) -> Plan {
    if !words_run() {
        return Plan::Off;
    }
    let Ok(source) = std::fs::read(path) else { return Plan::Off };
    let key = key_of(path, &source);
    let Some(file) = snapshot_file(&key) else { return Plan::Off };
    if let Some(restored) = restore(&file, &key) {
        return Plan::Restore(restored);
    }
    // A run that builds the library records nothing: the build's transients would fill the image.
    let Some(image_len) = library_image().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len() as usize) else {
        return Plan::Off;
    };
    if !begin_dump() {
        return Plan::Off;
    }
    Plan::Record(Recording { file, key, image_len })
}

/// Whether this run may use a snapshot: the words path, with no switch that changes the run.
fn words_run() -> bool {
    std::env::var_os(WORDS).is_some() && SWITCHES.iter().all(|v| std::env::var_os(v).is_none())
}

/// What a snapshot is valid for: this executable (the snapshot holds its code addresses, so any
/// other build, even of the same library, must miss), its library (the digest), the script's path
/// and its bytes. The run input (arguments) is not part of it: a run builds its input from its own.
fn key_of(path: &Path, source: &[u8]) -> Vec<u8> {
    let mut key = library_digest().to_le_bytes().to_vec();
    if let Ok(exe) = std::fs::metadata(EXECUTABLE) {
        for word in [exe.dev(), exe.ino(), exe.size(), exe.mtime().cast_unsigned(), exe.mtime_nsec().cast_unsigned()] {
            key.extend_from_slice(&word.to_le_bytes());
        }
    }
    key.extend_from_slice(path.as_os_str().as_encoded_bytes());
    key.push(0);
    key.extend_from_slice(source);
    key
}

impl Recording {
    /// Writes the snapshot of a machine and its printed program, ending the dump arena. The arena
    /// is written up to its used span, padded to a page; the structs are copied as they are.
    pub fn write(&self, machine: &Machine, printed: &Printed) -> std::io::Result<()> {
        let (base, used) = end_dump();
        debug_assert_eq!(base, DUMP_BASE);
        let arena_len = used.next_multiple_of(PAGE);
        let machine_bytes = struct_bytes(machine);
        let printed_bytes = struct_bytes(printed);
        let arena_off = (HEADER_LEN + self.key.len() + machine_bytes.len() + printed_bytes.len()).next_multiple_of(PAGE);
        let mut file = Vec::with_capacity(arena_off + arena_len);
        file.extend_from_slice(MAGIC);
        for w in [arena_len, arena_off, machine_bytes.len(), printed_bytes.len(), self.key.len(), self.image_len] {
            file.extend_from_slice(&(w as u64).to_le_bytes());
        }
        file.extend_from_slice(&self.key);
        file.extend_from_slice(machine_bytes);
        file.extend_from_slice(printed_bytes);
        file.resize(arena_off, 0);
        // SAFETY: the dump has ended, so nothing writes the arena now; its first `arena_len` bytes
        // are reserved (mapped) memory of the arena, the used span and the page padding after it.
        file.extend_from_slice(unsafe { std::slice::from_raw_parts(base as *const u8, arena_len) });
        write_atomically(&self.file, &file)
    }
}

/// The bytes of a struct, as they are in memory.
fn struct_bytes<T>(value: &T) -> &[u8] {
    // SAFETY: `value` is a live `T` of `size_of::<T>()` bytes; the bytes are read, not interpreted.
    unsafe { std::slice::from_raw_parts((value as *const T).cast::<u8>(), size_of::<T>()) }
}

/// The snapshot of `key` in `file`, mapped and read, if it holds that key.
fn restore(file: &Path, key: &[u8]) -> Option<Restored> {
    let mut f = File::open(file).ok()?;
    let mut magic = [0u8; MAGIC.len()];
    f.read_exact(&mut magic).ok()?;
    if &magic != MAGIC {
        return None;
    }
    let arena_len = read_word(&mut f)?;
    let arena_off = read_word(&mut f)?;
    let machine_len = read_word(&mut f)?;
    let printed_len = read_word(&mut f)?;
    let key_len = read_word(&mut f)?;
    let image_len = read_word(&mut f)?;
    if machine_len != size_of::<Machine>() || printed_len != size_of::<Printed>() || key_len != key.len() {
        return None;
    }
    let mut stored = vec![0u8; key_len];
    f.read_exact(&mut stored).ok()?;
    if stored != key {
        return None;
    }
    let mut machine_bytes = vec![0u8; machine_len];
    f.read_exact(&mut machine_bytes).ok()?;
    let mut printed_bytes = vec![0u8; printed_len];
    f.read_exact(&mut printed_bytes).ok()?;
    // A file cut short (a write that ran out of space) holds no snapshot: a mapping past its end
    // would fault on first touch.
    let whole = arena_off.checked_add(arena_len)?;
    if usize::try_from(f.metadata().ok()?.len()).ok()? < whole {
        return None;
    }
    map_library_and_arena(&f, (arena_off, arena_len), image_len)?;
    // SAFETY: the bytes are a `Machine` and a `Printed` written by `record` of this binary (the key
    // holds its digest); their pointers now name the arena just mapped at the same addresses.
    let machine = unsafe { std::ptr::read_unaligned(machine_bytes.as_ptr().cast::<Machine>()) };
    // SAFETY: as above, for the printed program.
    let printed = unsafe { std::ptr::read_unaligned(printed_bytes.as_ptr().cast::<Printed>()) };
    Some(Restored { machine, printed })
}

/// Maps the library image (which must be `image_len` bytes) at `IMAGE_AT` and the arena of the
/// snapshot `f` at `DUMP_BASE`.
fn map_library_and_arena(f: &File, (arena_off, arena_len): (usize, usize), image_len: usize) -> Option<()> {
    let image = File::open(library_image()?).ok()?;
    if image.metadata().ok()?.len() != image_len as u64 {
        return None;
    }
    map_fixed(&image, IMAGE_AT, 0, image_len, libc::PROT_READ)?;
    map_fixed(f, DUMP_BASE, arena_off, arena_len, libc::PROT_READ | libc::PROT_WRITE)
}

/// Maps `len` bytes of `f` from `offset` at `at`, where nothing else may be: a mapping that would
/// replace one fails.
fn map_fixed(f: &File, at: usize, offset: usize, len: usize, prot: libc::c_int) -> Option<()> {
    // SAFETY: a fixed, no-replace mapping of a file the caller opened; the range must be free.
    let mapped = unsafe {
        libc::mmap(
            at as *mut libc::c_void,
            len,
            prot,
            libc::MAP_PRIVATE | libc::MAP_FIXED_NOREPLACE,
            f.as_raw_fd(),
            libc::off_t::try_from(offset).ok()?,
        )
    };
    (mapped as usize == at).then_some(())
}

/// One header word after the current position.
fn read_word(f: &mut File) -> Option<usize> {
    let mut word = [0u8; HEADER_WORD];
    f.read_exact(&mut word).ok()?;
    usize::try_from(u64::from_le_bytes(word)).ok()
}
