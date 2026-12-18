//! Thread-local storage of loaded objects. Each object with a PT_TLS segment gets a module id;
//! every thread instantiates the object's block on first use, from the segment's template.
//! The loader's `__tls_get_addr` answers the general-dynamic relocations of addon code.

use super::elf::Mapping;
use libc::Elf64_Phdr;
use std::{
    alloc::{alloc_zeroed, dealloc, handle_alloc_error, Layout},
    cell::RefCell,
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

/// One thread's instance of an object's TLS block.
struct TlsBlock {
    module: u64,
    pointer: *mut u8,
    layout: Layout,
}

impl TlsBlock {
    /// A zeroed block for `image`, holding a copy of the template's initialized bytes.
    fn instantiate(image: TlsImage) -> TlsBlock {
        // SAFETY: the layout's size is nonzero (`TlsImage::new`); zeroed memory is the block's
        // initial state for the bss part.
        let pointer = unsafe { alloc_zeroed(image.layout) };
        if pointer.is_null() {
            handle_alloc_error(image.layout);
        }
        // SAFETY: the template holds `filesz` initialized bytes in the object's mapped segment,
        // and the block is at least `memsz >= filesz` bytes long.
        unsafe { std::ptr::copy_nonoverlapping(image.template as *const u8, pointer, image.filesz) };
        TlsBlock {
            module: image.module,
            pointer,
            layout: image.layout,
        }
    }
}

impl Drop for TlsBlock {
    fn drop(&mut self) {
        // SAFETY: the pointer came from `alloc_zeroed` with this layout and is freed only here.
        unsafe { dealloc(self.pointer, self.layout) };
    }
}

thread_local! {
    /// This thread's blocks, one per module it has touched; freed when the thread exits.
    static BLOCKS: RefCell<Vec<TlsBlock>> = const { RefCell::new(Vec::new()) };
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

/// The calling thread's block for `module`, instantiated on first use.
fn block_for(module: u64) -> *mut u8 {
    BLOCKS.with(|blocks| {
        let mut blocks = blocks.borrow_mut();
        if let Some(block) = blocks.iter().find(|block| block.module == module) {
            return block.pointer;
        }
        let image = image_of(module).expect("TLS module is loaded");
        let block = TlsBlock::instantiate(image);
        let pointer = block.pointer;
        blocks.push(block);
        pointer
    })
}

/// The TLS image of the loaded object with module id `module`.
fn image_of(module: u64) -> Option<TlsImage> {
    super::scope_snapshot()
        .iter()
        .find_map(|object| object.tls.filter(|image| image.module == module))
}
