use crate::qs::R;
use crate::qs::code::{self, Arena};

/// A code image starts with the offsets of its entries (main and apply1), then its stubs, then its functions.
pub const ENTRIES: usize = 2;
const STUBS_AT: usize = (4 * ENTRIES).next_multiple_of(code::STUB);

/// The code stays mapped while this lives.
pub struct Executable { _arena: Arena, entries: [usize; ENTRIES] }

impl Executable {
    pub fn entry(&self, index: usize) -> usize { self.entries[index] }
}

/// # Safety
/// `arena` must own a writable, trusted code image produced by `emit` with as many `hosts`, and no thread may
/// execute the code before this returns.
pub unsafe fn start(arena: Arena, hosts: impl Iterator<Item = usize>) -> R<Executable> {
    let base = arena.base();
    let entries = std::array::from_fn(|i| base + unsafe { ((base + 4 * i) as *const u32).read_unaligned() } as usize);
    code::write_stubs(base + STUBS_AT, hosts);
    arena.make_executable().map_err(|e| format!("cannot seal native code image: {e}"))?;
    Ok(Executable { _arena: arena, entries })
}
