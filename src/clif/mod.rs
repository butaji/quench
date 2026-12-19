//! The QuenchCode op Blocks (qc/ops/*.qc) printed as Cranelift IR and compiled in memory.
//!
//! The same Blocks `qc_ops!` prints as Rust, read by the same reader into the same model
//! (`qc-macro/src/defop/model.rs`, included by path), printed by a second algebra: one rule per
//! Block form (`form.rs`), per primitive kind (`call.rs`) and per leaf (`cx.rs`), none per op.
//! Editing a Block and recompiling takes milliseconds, with no rustc. A dev tool: the release
//! binary never links it (feature `clif`).

#[path = "../../qc-macro/src/defop/model.rs"]
#[allow(dead_code)]
mod model;
use crate::qc::reader;
use crate::block;

mod call;
pub mod code;
mod cx;
mod form;
mod host;
mod jit;
pub mod live;
pub mod region;
mod word;

pub use host::{Field, Host, HostCallee, Layout};
pub use model::Program;

pub type R<T> = Result<T, String>;

/// The program of `sources` (the text of each `.qc` file, in order): its ops' Blocks, instantiated.
pub fn read(sources: &[Vec<u8>]) -> R<Program> {
    let (mut b, mut forms) = (block::Blocks::default(), Vec::new());
    for src in sources {
        let file = reader::read_all(&mut b, src)?;
        forms.extend_from_slice(b.items(file.payload()));
    }
    Program::read(b, &forms)
}

/// Compiles `prog`'s handlers into the global code arena: the address of each handler, in the
/// host's order. The code stays there for the process's life.
pub fn compile(host: &Host, prog: &Program) -> R<Vec<usize>> {
    jit::Jit::new(host)?.compile(host, prog, &mut code::global())
}

/// The magic a code image starts with, then the number of handlers and one `u32` offset per
/// handler from the image's base, in the host's order; the code follows.
pub const IMAGE_MAGIC: &[u8; 8] = b"QLCODE03";
/// Bytes of the header's fixed part: the magic and the count.
pub const IMAGE_HEAD: usize = IMAGE_MAGIC.len() + size_of::<u32>();
/// Bytes of a handler's offset in the header.
const OFFSET_BYTES: usize = size_of::<u32>();
/// Where the code starts after the header: a multiple of this.
const CODE_ALIGN: usize = 16;
/// Room the compiled code may take.
const IMAGE_CAPACITY: usize = 1 << 24;

/// The code image of `prog` laid out for address `base`: its header and the bytes of every compiled
/// handler, final for that address (nothing is relocated when it is mapped there).
/// `host` carries the addresses the code calls (the shims). The range must be free
/// in this process while it compiles.
pub fn emit(host: &Host, prog: &Program, base: usize) -> R<Vec<u8>> {
    let n = host.handlers.len();
    let header = (IMAGE_HEAD + OFFSET_BYTES * n).next_multiple_of(CODE_ALIGN);
    let mut arena = code::Arena::fixed(base, IMAGE_CAPACITY, header).map_err(|e| e.to_string())?;
    let bodies = jit::Jit::new(host)?.compile(host, prog, &mut arena)?;
    let mut bytes = vec![0u8; arena.used()];
    // SAFETY: the arena is mapped at `base` for at least `bytes.len()` bytes, until it is dropped below.
    unsafe { std::ptr::copy_nonoverlapping(base as *const u8, bytes.as_mut_ptr(), bytes.len()) };
    bytes[..IMAGE_MAGIC.len()].copy_from_slice(IMAGE_MAGIC);
    bytes[IMAGE_MAGIC.len()..IMAGE_HEAD].copy_from_slice(&(n as u32).to_le_bytes());
    for (i, addr) in bodies.iter().enumerate() {
        let at = IMAGE_HEAD + OFFSET_BYTES * i;
        bytes[at..at + OFFSET_BYTES].copy_from_slice(&((addr - base) as u32).to_le_bytes());
    }
    // Nothing runs the compiled code: the arena's mapping goes with it.
    drop(arena);
    Ok(bytes)
}

/// Maps `image` (an emitted image) at `base`, readable, writable and executable, as the host's
/// loader does for its code segment. The mapping stays for the process's life.
pub fn map_image(base: usize, image: &[u8]) -> R<()> {
    let mut arena = code::Arena::fixed(base, image.len().next_multiple_of(1 << 12), 0).map_err(|e| e.to_string())?;
    let at = arena.alloc(image.len()).map_err(|e| e.to_string())?;
    // SAFETY: the arena was just mapped at `base` for at least `image.len()` bytes.
    code::writing(|| unsafe { std::ptr::copy_nonoverlapping(image.as_ptr(), at.addr as *mut u8, image.len()) });
    std::mem::forget(arena);
    Ok(())
}

/// The handler offsets of the image mapped at `base`, checked to hold `n` handlers.
///
/// # Safety
/// `base` holds an image `emit` made, mapped readable.
pub unsafe fn image_offsets(base: usize, n: usize) -> R<Vec<usize>> {
    let head = base as *const u8;
    // SAFETY: the caller maps an image at `base`; its header is `IMAGE_HEAD` bytes, then offsets.
    let word = |at: usize| unsafe { head.add(at).cast::<u32>().read_unaligned() } as usize;
    // SAFETY: as above.
    let magic = unsafe { std::slice::from_raw_parts(head, IMAGE_MAGIC.len()) };
    if magic != IMAGE_MAGIC || word(IMAGE_MAGIC.len()) != n {
        return Err("not a code image for this interpreter".into());
    }
    let at = |i: usize| word(IMAGE_HEAD + OFFSET_BYTES * i);
    Ok((0..n).map(at).collect())
}
