//! Thread-local storage of loaded objects. Each object with a PT_TLS segment gets a module id;
//! every thread instantiates the object's block on first use, from the segment's template.
//! The loader's `__tls_get_addr` answers the general-dynamic relocations of addon code.

use super::elf::Mapping;
use libc::Elf64_Phdr;
use std::{
    alloc::{alloc_zeroed, dealloc, handle_alloc_error, Layout},
    ffi::c_void,
    sync::atomic::{AtomicU64, Ordering},
};

/// The first module id. It sits far above the small ids a C library hands out, so a foreign
/// `__tls_get_addr` never mistakes one of ours for its own module.
const FIRST_MODULE: u64 = 0x1000;

static NEXT_MODULE: AtomicU64 = AtomicU64::new(FIRST_MODULE);

/// The static description of an object's TLS block: its module id, its template and its layout.
#[derive(Clone, Copy)]
pub(super) struct TlsImage {
    pub(super) module: u64,
    template: usize,
    filesz: usize,
    layout: Layout,
}

impl TlsImage {
    /// The TLS image of the PT_TLS segment `segment` of an object mapped as `mapping`.
    pub(super) fn new(mapping: &Mapping, segment: &Elf64_Phdr) -> Option<TlsImage> {
        let layout = Layout::from_size_align(
            (segment.p_memsz as usize).max(1),
            (segment.p_align as usize).max(1),
        )
        .ok()?;
        Some(TlsImage {
            module: NEXT_MODULE.fetch_add(1, Ordering::Relaxed),
            template: mapping.bias + segment.p_vaddr as usize,
            filesz: segment.p_filesz as usize,
            layout,
        })
    }
}

/// A zeroed block for `image`, holding a copy of the template's initialized bytes; it lives
/// until its thread's blocks are released (`release_blocks`).
fn instantiate(image: TlsImage) -> *mut u8 {
    // SAFETY: the layout's size is nonzero (`TlsImage::new`); zeroed memory is the block's
    // initial state for the bss part.
    let pointer = unsafe { alloc_zeroed(image.layout) };
    if pointer.is_null() {
        handle_alloc_error(image.layout);
    }
    // SAFETY: the template holds `filesz` initialized bytes in the object's mapped segment,
    // and the block is at least `memsz >= filesz` bytes long.
    unsafe { std::ptr::copy_nonoverlapping(image.template as *const u8, pointer, image.filesz) };
    pointer
}

/// A thread's blocks, indexed by module id less `FIRST_MODULE`; null where not yet touched.
type Blocks = Vec<*mut u8>;

/// The thread-specific key holding each thread's `Blocks`. A key's destructor runs after the C
/// library has run the thread's C++ `thread_local` destructors (`__cxa_thread_atexit_impl`), which
/// may still read addon thread-locals; a Rust `thread_local!` may already be destroyed by then.
fn blocks_key() -> libc::pthread_key_t {
    static KEY: std::sync::OnceLock<libc::pthread_key_t> = std::sync::OnceLock::new();
    *KEY.get_or_init(|| {
        let mut key = 0;
        // SAFETY: creates a key with a destructor that takes the `Blocks` it was given.
        let status = unsafe { libc::pthread_key_create(&mut key, Some(release_blocks)) };
        assert_eq!(status, 0, "a thread-specific key for addon TLS");
        key
    })
}

/// Frees a finished thread's blocks.
extern "C" fn release_blocks(blocks: *mut c_void) {
    // SAFETY: the key only ever holds a `Box<Blocks>` leaked by `thread_blocks`, given back once.
    let blocks = unsafe { Box::from_raw(blocks.cast::<Blocks>()) };
    for (offset, &pointer) in blocks.iter().enumerate() {
        if let Some(image) = (!pointer.is_null()).then(|| image_of(FIRST_MODULE + offset as u64)).flatten() {
            // SAFETY: allocated by `instantiate` with this image's layout, freed only here.
            unsafe { dealloc(pointer, image.layout) };
        }
    }
}

/// The calling thread's `Blocks`, created on its first addon TLS access.
fn thread_blocks() -> &'static mut Blocks {
    let key = blocks_key();
    // SAFETY: the key is live; the value is this thread's own `Blocks` or null.
    let mut blocks = unsafe { libc::pthread_getspecific(key) }.cast::<Blocks>();
    if blocks.is_null() {
        blocks = Box::into_raw(Box::new(Blocks::new()));
        // SAFETY: stores this thread's own value; `release_blocks` takes it back at exit.
        unsafe { libc::pthread_setspecific(key, blocks.cast()) };
    }
    // SAFETY: only this thread reaches its value, and no reference outlives the access.
    unsafe { &mut *blocks }
}

/// The `tls_index` a general-dynamic TLS relocation points at.
#[repr(C)]
pub(super) struct TlsIndex {
    module: u64,
    offset: u64,
}

/// The address of `index`'s variable in the calling thread's block.
///
/// # Safety
/// `index` must point to a `TlsIndex` written by a DTPMOD64/DTPOFF64 relocation.
pub(super) unsafe extern "C" fn quench_addon_tls_get_addr(index: *const TlsIndex) -> *mut c_void {
    // SAFETY: the caller passes a valid tls_index record, per this function's contract.
    let index = unsafe { &*index };
    block_for(index.module).wrapping_add(index.offset as usize).cast()
}

/// The calling thread's block for `module`, instantiated on first use: one index into the
/// thread's dense table per access.
fn block_for(module: u64) -> *mut u8 {
    let offset = (module - FIRST_MODULE) as usize;
    let blocks = thread_blocks();
    if blocks.len() <= offset {
        blocks.resize(offset + 1, std::ptr::null_mut());
    }
    if blocks[offset].is_null() {
        blocks[offset] = instantiate(image_of(module).expect("TLS module is loaded"));
    }
    blocks[offset]
}

/// The TLS image of the loaded object with module id `module`.
fn image_of(module: u64) -> Option<TlsImage> {
    super::scope_snapshot()
        .iter()
        .find_map(|object| object.tls.filter(|image| image.module == module))
}
