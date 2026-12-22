
use crate::clif::R;
use crate::clif::code::{self, Arena, Sites};
use std::collections::HashMap;

const IMAGE_MAGIC: &[u8; 8] = b"QLCODE04";
const HEAD: usize = IMAGE_MAGIC.len() + 2 * size_of::<u32>();
const WORD: usize = size_of::<u32>();
const CODE_ALIGN: usize = 16;
const IMAGE_CAPACITY: usize = 1 << 24;

pub fn emit(base: usize, n: usize, compile: impl FnOnce(&mut Arena) -> R<(Vec<usize>, Sites)>) -> R<Vec<u8>> {
    let header = (HEAD + WORD * n).next_multiple_of(CODE_ALIGN);
    let mut arena = Arena::fixed(base, IMAGE_CAPACITY, header).map_err(|e| e.to_string())?;
    let (bodies, shims) = compile(&mut arena)?;
    if bodies.len() != n {
        return Err(format!("image: {} entries compiled, {n} laid out", bodies.len()));
    }
    let mut bytes = vec![0u8; arena.used()];
    unsafe { std::ptr::copy_nonoverlapping(base as *const u8, bytes.as_mut_ptr(), bytes.len()) };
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
    Ok(bytes)
}

fn shim_table(base: usize, shims: &Sites, bytes: &mut [u8]) -> Vec<u8> {
    let mut names: Vec<&str> = Vec::new();
    let mut index = HashMap::new();
    let mut sites = Vec::with_capacity(shims.len());
    for (site, name) in shims {
        let at = site - base;
        bytes[at..at + 8].fill(0);
        let i = *index.entry(name.as_str()).or_insert_with(|| {
            names.push(name);
            names.len() - 1
        });
        sites.push(((at as u32).to_le_bytes(), (i as u32).to_le_bytes()));
    }
    let mut table = Vec::new();
    table.extend((names.len() as u32).to_le_bytes());
    for name in &names {
        table.extend((name.len() as u32).to_le_bytes());
        table.extend(name.as_bytes());
    }
    table.extend((sites.len() as u32).to_le_bytes());
    for (at, i) in &sites {
        table.extend(at);
        table.extend(i);
    }
    table
}

pub fn map_image(base: usize, image: &[u8]) -> R<()> {
    let arena = code::Arena::fixed(base, image.len().next_multiple_of(code::PAGE), 0).map_err(|e| e.to_string())?;
    code::writing(|| unsafe { std::ptr::copy_nonoverlapping(image.as_ptr(), base as *mut u8, image.len()) });
    std::mem::forget(arena);
    Ok(())
}

pub unsafe fn link_shims(base: usize, n: usize, shim: impl Fn(&str) -> Option<usize>) -> R<Vec<usize>> {
    let word = |at: usize| unsafe { ((base + at) as *const u32).read_unaligned() } as usize;
    let magic = unsafe { std::slice::from_raw_parts(base as *const u8, IMAGE_MAGIC.len()) };
    if magic != IMAGE_MAGIC || word(IMAGE_MAGIC.len()) != n {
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
    Ok(offsets)
}
