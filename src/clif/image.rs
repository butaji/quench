//! Code images: machine code laid out for a fixed address, with the names of the host shims it
//! calls; the loader maps the bytes there and writes each shim's address (`link_shims`).

use crate::clif::R;
use crate::clif::code::{self, Arena, Sites};
use std::collections::HashMap;

/// The magic a code image starts with. Then the handler count and the offset of the shim table, one
/// `u32` each, and one `u32` offset per handler from the image's base; the code; and the shim table:
/// the names of the host functions the code calls (a `u32` count, then each name as a `u32` length
/// and its bytes), and the call sites (a `u32` count, then each as its `u32` offset from the base
/// and the `u32` index of its name). A site holds zero until `link_shims` writes the address.
const IMAGE_MAGIC: &[u8; 8] = b"QLCODE04";
/// Bytes of the header's fixed part: the magic, the handler count and the table's offset.
const HEAD: usize = IMAGE_MAGIC.len() + 2 * size_of::<u32>();
/// Bytes of a `u32` in the header and the table.
const WORD: usize = size_of::<u32>();
/// Where the code starts after the header: a multiple of this.
const CODE_ALIGN: usize = 16;
/// Room the compiled code may take.
const IMAGE_CAPACITY: usize = 1 << 24;

/// The code image laid out for address `base`, of the `n` entries `compile` places in the arena it is
/// given: its header, the bytes of every compiled entry and the shim table (see `IMAGE_MAGIC`).
/// Nothing in it is an address of this process: the image is the same wherever the host maps it. The
/// range must be free in this process while it compiles.
pub fn emit(base: usize, n: usize, compile: impl FnOnce(&mut Arena) -> R<(Vec<usize>, Sites)>) -> R<Vec<u8>> {
    let header = (HEAD + WORD * n).next_multiple_of(CODE_ALIGN);
    let mut arena = Arena::fixed(base, IMAGE_CAPACITY, header).map_err(|e| e.to_string())?;
    let (bodies, shims) = compile(&mut arena)?;
    if bodies.len() != n {
        return Err(format!("image: {} entries compiled, {n} laid out", bodies.len()));
    }
    let mut bytes = vec![0u8; arena.used()];
    // SAFETY: the arena is mapped at `base` for at least `bytes.len()` bytes, until it is dropped below.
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

/// The shim table of the sites `shims` (absolute addresses in the image at `base`): their names, each
/// site's offset and name index. Zeroes the sites in `bytes`, the code.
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

/// Maps `image` (an emitted image) at `base`, readable, writable and executable, as the host's
/// loader does for its code segment. The mapping stays for the process's life.
pub fn map_image(base: usize, image: &[u8]) -> R<()> {
    let arena = code::Arena::fixed(base, image.len().next_multiple_of(code::PAGE), 0).map_err(|e| e.to_string())?;
    // SAFETY: the arena was just mapped at `base` for at least `image.len()` bytes.
    code::writing(|| unsafe { std::ptr::copy_nonoverlapping(image.as_ptr(), base as *mut u8, image.len()) });
    std::mem::forget(arena);
    Ok(())
}

/// Checks the image mapped at `base` for `n` handlers, writes each shim call's address (`shim` gives
/// the host function of a name) and returns the handler offsets.
///
/// # Safety
/// `base` holds an image `emit` made, mapped readable, writable and executable (`code::writing`
/// brackets the writes).
pub unsafe fn link_shims(base: usize, n: usize, shim: impl Fn(&str) -> Option<usize>) -> R<Vec<usize>> {
    // SAFETY: the caller maps an image at `base`; every read is within its header and table.
    let word = |at: usize| unsafe { ((base + at) as *const u32).read_unaligned() } as usize;
    // SAFETY: as above.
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
        // SAFETY: as above; the name's bytes are in the table.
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
        // SAFETY: a site of the image's code, which holds the eight bytes of an absolute address.
        code::writing(|| unsafe { ((base + site) as *mut usize).write_unaligned(addrs[i]) });
    }
    Ok(offsets)
}
