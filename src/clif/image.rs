
use crate::clif::R;
use crate::clif::code::{self, Arena, Sites};
use std::collections::HashMap;

const IMAGE_MAGIC: &[u8; 8] = b"QLCODE04";
const HEAD: usize = IMAGE_MAGIC.len() + 2 * size_of::<u32>();
const WORD: usize = size_of::<u32>();
const CODE_ALIGN: usize = 16;
const IMAGE_CAPACITY: usize = 1 << 24;

pub fn emit(base: usize, n: usize, compile: impl FnOnce(&mut Arena) -> R<(Vec<usize>, Sites, Vec<(u32, u32)>)>) -> R<Vec<u8>> {
    let header = (HEAD + WORD * n).next_multiple_of(CODE_ALIGN);
    let mut arena = Arena::fixed(base, IMAGE_CAPACITY, header).map_err(|e| e.to_string())?;
    let (bodies, shims, roots) = compile(&mut arena)?;
    if bodies.len() != n {
        return Err(format!("image: {} entries compiled, {n} laid out", bodies.len()));
    }
    let mut bytes = unsafe { std::slice::from_raw_parts(base as *const u8, arena.used()) }.to_vec();
    drop(arena);
    let table = shim_table(base, &shims, &mut bytes);
    let table_at = bytes.len();
    bytes[..IMAGE_MAGIC.len()].copy_from_slice(IMAGE_MAGIC);
    bytes[IMAGE_MAGIC.len()..IMAGE_MAGIC.len() + WORD].copy_from_slice(&(n as u32).to_le_bytes());
    bytes[IMAGE_MAGIC.len() + WORD..HEAD].copy_from_slice(&(table_at as u32).to_le_bytes());
    for (i, addr) in bodies.iter().enumerate() {
        let at = HEAD + WORD * i;
        bytes[at..at + WORD].copy_from_slice(&((addr - base) as u32).to_le_bytes());
    }
    bytes.extend(table);
    bytes.resize(bytes.len().next_multiple_of(WORD), 0);
    bytes.extend(roots_table(&roots).into_iter().flat_map(u32::to_le_bytes));
    Ok(bytes)
}

fn roots_table(roots: &[(u32, u32)]) -> Vec<u32> {
    let calls: Vec<_> = roots.chunk_by(|a, b| a.0 == b.0).collect();
    let mut table = vec![calls.len() as u32];
    let (mut maps, mut index) = (Vec::new(), HashMap::new());
    for call in calls {
        let mut map = vec![0u32; call.iter().map(|r| r.1 as usize / 256 + 1).max().unwrap_or(0)];
        for r in call { map[r.1 as usize / 256] |= 1 << (r.1 / 8 % 32) }
        let at = *index.entry(map.clone()).or_insert_with(|| { let at = maps.len() as u32; maps.push(map.len() as u32); maps.extend(map); at });
        table.extend([call[0].0, at]);
    }
    table.extend(maps);
    table
}

fn shim_table(base: usize, shims: &Sites, bytes: &mut [u8]) -> Vec<u8> {
    let mut names: Vec<&str> = Vec::new();
    let mut index = HashMap::new();
    let mut sites = Vec::new();
    for (site, name) in shims {
        let at = site - base;
        bytes[at..at + 8].fill(0);
        let i = *index.entry(name.as_str()).or_insert_with(|| {
            names.push(name);
            names.len() - 1
        });
        sites.extend((at as u32).to_le_bytes());
        sites.extend((i as u32).to_le_bytes());
    }
    let mut table = Vec::new();
    table.extend((names.len() as u32).to_le_bytes());
    for name in &names {
        table.extend((name.len() as u32).to_le_bytes());
        table.extend(name.as_bytes());
    }
    table.extend((shims.len() as u32).to_le_bytes());
    table.extend(sites);
    table
}

pub fn map_image(base: usize, len: usize, src: &mut impl std::io::Read) -> R<Arena> {
    if !(HEAD..=isize::MAX as usize).contains(&len) {
        return Err("invalid code image length".into());
    }
    let arena = Arena::fixed(base, len.next_multiple_of(code::PAGE), 0).map_err(|e| e.to_string())?;
    // The fresh arena owns the entire destination. No code runs until linking finishes.
    code::writing(|| src.read_exact(unsafe { std::slice::from_raw_parts_mut(base as *mut u8, len) }))
        .map_err(|e| e.to_string())?;
    Ok(arena)
}

pub struct Executable {
    arena: Arena,
    offsets: Vec<usize>,
    pub roots: usize,
}

impl Executable {
    pub fn entry(&self, index: usize) -> usize { self.arena.base() + self.offsets[index] }
}

/// # Safety
/// `arena` must own a writable, trusted code image produced by `emit`. Its
/// relocation sites and symbol indices must be valid, and no thread may
/// execute the code until all relocations have been installed.
pub unsafe fn link_shims(arena: Arena, n: usize, shim: impl Fn(&str) -> Option<usize>) -> R<Executable> {
    let base = arena.base();
    let word = |at: usize| unsafe { ((base + at) as *const u32).read_unaligned() } as usize;
    if unsafe { std::slice::from_raw_parts(base as *const u8, IMAGE_MAGIC.len()) } != IMAGE_MAGIC || word(IMAGE_MAGIC.len()) != n {
        return Err("not a code image for this interpreter".into());
    }
    let offsets = (0..n).map(|i| word(HEAD + WORD * i)).collect();
    let mut at = word(IMAGE_MAGIC.len() + WORD);
    let count = word(at);
    at += WORD;
    let mut names = Vec::with_capacity(count);
    for _ in 0..count {
        let len = word(at);
        let bytes = unsafe { std::slice::from_raw_parts((base + at + WORD) as *const u8, len) };
        names.push(std::str::from_utf8(bytes).map_err(|e| e.to_string())?);
        at += WORD + len;
    }
    let addrs = names.iter().map(|name| shim(name).ok_or_else(|| format!("no host shim {name}"))).collect::<R<Vec<usize>>>()?;
    let sites = word(at);
    at += WORD;
    for _ in 0..sites {
        let (site, i) = (word(at), word(at + WORD));
        at += 2 * WORD;
        code::writing(|| unsafe { ((base + site) as *mut usize).write_unaligned(addrs[i]) });
    }
    arena.make_executable().map_err(|e| format!("cannot seal native code image: {e}"))?;
    Ok(Executable { arena, offsets, roots: base + at.next_multiple_of(WORD) })
}
