
use crate::clif::R;
use crate::clif::code::{self, Arena};

const IMAGE_MAGIC: &[u8; 8] = b"QLCODE05";
const HEAD: usize = IMAGE_MAGIC.len() + size_of::<u32>();
const WORD: usize = size_of::<u32>();
pub const IMAGE_CAPACITY: usize = 1 << 24;

/// The stubs of an image of N entries follow its header.
fn stubs_at(n: usize) -> usize { (HEAD + WORD * n).next_multiple_of(code::STUB) }

pub fn emit(base: usize, n: usize, compile: impl FnOnce(&mut Arena) -> R<Vec<usize>>) -> R<Vec<u8>> {
    let mut arena = Arena::fixed(base, IMAGE_CAPACITY, stubs_at(n)).map_err(|e| e.to_string())?;
    let bodies = compile(&mut arena)?;
    if bodies.len() != n {
        return Err(format!("image: {} entries compiled, {n} laid out", bodies.len()));
    }
    let mut bytes = unsafe { std::slice::from_raw_parts(base as *const u8, arena.used()) }.to_vec();
    drop(arena);
    bytes[..IMAGE_MAGIC.len()].copy_from_slice(IMAGE_MAGIC);
    bytes[IMAGE_MAGIC.len()..IMAGE_MAGIC.len() + WORD].copy_from_slice(&(n as u32).to_le_bytes());
    for (i, addr) in bodies.iter().enumerate() {
        let at = HEAD + WORD * i;
        bytes[at..at + WORD].copy_from_slice(&((addr - base) as u32).to_le_bytes());
    }
    Ok(bytes)
}

/// Maps the code of an image file at `base`. `offset` is page aligned.
pub fn map_image(file: &std::fs::File, offset: u64, base: usize, len: usize) -> R<Arena> {
    if !(HEAD..=isize::MAX as usize).contains(&len) {
        return Err("invalid code image length".into());
    }
    Arena::file(base, file, offset, len).map_err(|e| e.to_string())
}

pub struct Executable {
    arena: Arena,
    offsets: Vec<usize>,
}

impl Executable {
    pub fn entry(&self, index: usize) -> usize { self.arena.base() + self.offsets[index] }
}

/// # Safety
/// `arena` must own a writable, trusted code image produced by `emit` with as many `hosts`, and no thread may
/// execute the code before this returns.
pub unsafe fn start(arena: Arena, n: usize, hosts: impl Iterator<Item = usize>) -> R<Executable> {
    let base = arena.base();
    let word = |at: usize| unsafe { ((base + at) as *const u32).read_unaligned() } as usize;
    if unsafe { std::slice::from_raw_parts(base as *const u8, IMAGE_MAGIC.len()) } != IMAGE_MAGIC || word(IMAGE_MAGIC.len()) != n {
        return Err("not a code image for this interpreter".into());
    }
    let offsets = (0..n).map(|i| word(HEAD + WORD * i)).collect();
    code::write_stubs(base + stubs_at(n), hosts);
    arena.make_executable().map_err(|e| format!("cannot seal native code image: {e}"))?;
    Ok(Executable { arena, offsets })
}
