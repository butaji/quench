use crate::clif::R;
use crate::clif::pages::{self, Arena};

pub const IMAGE_CAPACITY: usize = 1 << 25;

/// A code image starts with the offsets of its entries (main and apply1), then its stubs, then its functions.
pub const ENTRIES: usize = 2;
pub const STUBS_AT: usize = (4 * ENTRIES).next_multiple_of(pages::STUB);

pub fn emit(base: usize, compile: impl FnOnce(&mut Arena) -> R<[usize; ENTRIES]>) -> R<Vec<u8>> {
    let mut arena = Arena::fixed(base, IMAGE_CAPACITY).map_err(|e| e.to_string())?;
    let entries = compile(&mut arena)?;
    let mut bytes = unsafe { std::slice::from_raw_parts(base as *const u8, arena.used()) }.to_vec();
    for (i, addr) in entries.iter().enumerate() { bytes[4 * i..4 * i + 4].copy_from_slice(&((addr - base) as u32).to_le_bytes()) }
    Ok(bytes)
}

/// The code stays mapped while this lives.
pub struct Executable { _arena: Arena, entries: [usize; ENTRIES] }

impl Executable {
    pub fn entry(&self, index: usize) -> usize { self.entries[index] }
}

/// # Safety
/// `arena` must own a writable, trusted code image produced by `emit` with as many `hosts` and one more stub, and no thread may
/// execute the code before this returns.
pub unsafe fn start(arena: Arena, hosts: impl Iterator<Item = usize>) -> R<Executable> {
    let base = arena.base();
    let entries = std::array::from_fn(|i| base + unsafe { ((base + 4 * i) as *const u32).read_unaligned() } as usize);
    pages::write_stubs(base + STUBS_AT, hosts);
    arena.make_executable().map_err(|e| format!("cannot seal native code image: {e}"))?;
    Ok(Executable { _arena: arena, entries })
}
