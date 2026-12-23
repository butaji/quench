use crate::clif::R;
use crate::clif::code::{self, Arena};

pub const IMAGE_CAPACITY: usize = 1 << 24;

/// A code image starts with the offsets of its N entries, then its stubs, then its functions.
fn stubs_at(n: usize) -> usize { (4 * n).next_multiple_of(code::STUB) }

pub fn emit(base: usize, n: usize, compile: impl FnOnce(&mut Arena) -> R<Vec<usize>>) -> R<Vec<u8>> {
    let mut arena = Arena::fixed(base, IMAGE_CAPACITY, stubs_at(n)).map_err(|e| e.to_string())?;
    let entries = compile(&mut arena)?;
    let mut bytes = unsafe { std::slice::from_raw_parts(base as *const u8, arena.used()) }.to_vec();
    for (i, addr) in entries.iter().enumerate().take(n) { bytes[4 * i..4 * i + 4].copy_from_slice(&((addr - base) as u32).to_le_bytes()) }
    Ok(bytes)
}

/// The code stays mapped while this lives.
pub struct Executable { _arena: Arena, entries: Vec<usize> }

impl Executable {
    pub fn entry(&self, index: usize) -> usize { self.entries[index] }
}

/// # Safety
/// `arena` must own a writable, trusted code image produced by `emit` with N entries and as many `hosts`, and no thread may
/// execute the code before this returns.
pub unsafe fn start(arena: Arena, n: usize, hosts: impl Iterator<Item = usize>) -> R<Executable> {
    let base = arena.base();
    let entries = (0..n).map(|i| base + unsafe { ((base + 4 * i) as *const u32).read_unaligned() } as usize).collect();
    code::write_stubs(base + stubs_at(n), hosts);
    arena.make_executable().map_err(|e| format!("cannot seal native code image: {e}"))?;
    Ok(Executable { _arena: arena, entries })
}
