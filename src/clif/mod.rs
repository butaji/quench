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
mod cx;
mod fixed;
mod form;
mod host;
mod jit;
pub mod live;
pub mod proof;
pub mod region;
mod word;

pub use host::{Field, Host, HostShim, Layout};
pub use jit::TRAMPOLINES;
pub use model::Program;

pub type R<T> = Result<T, String>;

/// The code compiled from a program and the module that owns its memory: keep the image alive as
/// long as the code runs.
pub struct Image {
    /// The address of each handler, in the host's order.
    pub bodies: Vec<usize>,
    /// The trampolines' addresses: `enter`, `stub`, `tier` (`jit::TRAMPOLINES`).
    pub trampolines: [usize; TRAMPOLINES],
    _module: cranelift_jit::JITModule,
}

/// The program of `sources` (the text of each `.qc` file, in order): its ops' Blocks, instantiated.
pub fn read(sources: &[Vec<u8>]) -> R<Program> {
    let (mut b, mut forms) = (block::Blocks::default(), Vec::new());
    for src in sources {
        let file = reader::read_all(&mut b, src)?;
        forms.extend_from_slice(b.items(file.payload()));
    }
    Program::read(b, &forms)
}

pub fn compile(host: &Host, prog: &Program) -> R<Image> {
    let (bodies, trampolines, module) = jit::Jit::new(None, host)?.compile(host, prog)?;
    Ok(Image { bodies, trampolines, _module: module })
}

/// The magic a code image starts with, then the number of handlers and one `u32` offset per
/// handler from the image's base, in the host's order, then one per trampoline (`enter`, `stub`,
/// `tier`); the code follows.
pub const IMAGE_MAGIC: &[u8; 8] = b"QLCODE02";
/// Bytes of the header's fixed part: the magic and the count.
pub const IMAGE_HEAD: usize = IMAGE_MAGIC.len() + size_of::<u32>();
/// Bytes of a handler's offset in the header.
const OFFSET_BYTES: usize = size_of::<u32>();
/// Where the code starts after the header: a multiple of this.
const CODE_ALIGN: usize = 16;
/// Room the compiled code may take.
const IMAGE_CAPACITY: usize = 1 << 24;

/// The code image of `prog` laid out for address `base`: its header and the bytes of every compiled
/// handler and trampoline, final for that address (nothing is relocated when it is mapped there).
/// `host` carries the addresses the code calls (the shims, the callbacks). The range must be free
/// in this process while it compiles.
pub fn emit(host: &Host, prog: &Program, base: usize) -> R<Vec<u8>> {
    let n = host.handlers.len();
    let header = (IMAGE_HEAD + OFFSET_BYTES * (n + TRAMPOLINES)).next_multiple_of(CODE_ALIGN);
    let (region, used) = fixed::Fixed::map(base, IMAGE_CAPACITY, header).map_err(|e| e.to_string())?;
    let image = compile_at(host, prog, Box::new(region))?;
    let mut bytes = vec![0u8; used.load(std::sync::atomic::Ordering::Relaxed)];
    // SAFETY: the region is mapped at `base` for at least `bytes.len()` bytes, until freed below.
    unsafe { std::ptr::copy_nonoverlapping(base as *const u8, bytes.as_mut_ptr(), bytes.len()) };
    bytes[..IMAGE_MAGIC.len()].copy_from_slice(IMAGE_MAGIC);
    bytes[IMAGE_MAGIC.len()..IMAGE_HEAD].copy_from_slice(&(n as u32).to_le_bytes());
    for (i, addr) in image.bodies.iter().chain(&image.trampolines).enumerate() {
        let at = IMAGE_HEAD + OFFSET_BYTES * i;
        bytes[at..at + OFFSET_BYTES].copy_from_slice(&((addr - base) as u32).to_le_bytes());
    }
    // SAFETY: nothing runs the compiled code.
    unsafe { image._module.free_memory() };
    Ok(bytes)
}

/// `compile`, with the module's code in `region` (a fixed address range).
fn compile_at(host: &Host, prog: &Program, region: Box<dyn cranelift_jit::JITMemoryProvider + Send>) -> R<Image> {
    let (bodies, trampolines, module) = jit::Jit::new(Some(region), host)?.compile(host, prog)?;
    Ok(Image { bodies, trampolines, _module: module })
}

/// Maps `image` (an emitted image) at `base`, readable, writable and executable, as the host's
/// loader does for its code segment.
pub fn map_image(base: usize, image: &[u8]) -> R<()> {
    let (region, _) = fixed::Fixed::map(base, image.len().next_multiple_of(1 << 12), image.len()).map_err(|e| e.to_string())?;
    // SAFETY: the region was just mapped at `base` for at least `image.len()` bytes.
    unsafe { std::ptr::copy_nonoverlapping(image.as_ptr(), base as *mut u8, image.len()) };
    std::mem::forget(region);
    Ok(())
}

/// The handler offsets and the trampolines' (`enter`, `stub`, `tier`) of the image mapped at `base`,
/// checked to hold `n` handlers.
///
/// # Safety
/// `base` holds an image `emit` made, mapped readable.
pub unsafe fn image_offsets(base: usize, n: usize) -> R<(Vec<usize>, [usize; TRAMPOLINES])> {
    let head = base as *const u8;
    // SAFETY: the caller maps an image at `base`; its header is `IMAGE_HEAD` bytes, then offsets.
    let word = |at: usize| unsafe { head.add(at).cast::<u32>().read_unaligned() } as usize;
    // SAFETY: as above.
    let magic = unsafe { std::slice::from_raw_parts(head, IMAGE_MAGIC.len()) };
    if magic != IMAGE_MAGIC || word(IMAGE_MAGIC.len()) != n {
        return Err("not a code image for this interpreter".into());
    }
    let at = |i: usize| word(IMAGE_HEAD + OFFSET_BYTES * i);
    Ok(((0..n).map(at).collect(), std::array::from_fn(|t| at(n + t))))
}
