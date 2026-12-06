//! The code zone: the one home of compiled code's executable memory, shared by every tier and
//! every VM in the process (Self's zone, HotSpot's code cache).
//!
//! Regions are reserved once and carved into chunks. Small bodies are bump-allocated from an
//! open chunk at `CODE_GRANULE` alignment, so they share pages and lie next to the code
//! compiled with them; a body larger than a chunk takes a run of whole chunks. A freed body's
//! block goes on its size class's free list for the next body of that size or smaller, and a
//! chunk whose last body is freed returns its pages to the system.

#[allow(unused_imports)]
use crate::ext_traits::*;
pub(crate) mod retire;
pub(crate) mod views;

use std::cell::Cell;
use std::sync::{Mutex, MutexGuard, PoisonError};
use views::Views;

pub(crate) use quench_runtime::vm::engine_types::CODE_GRANULE;
/// The unit pages are committed and returned in: a multiple of every supported page size.
const CHUNK_BYTES: usize = 64 * 1024;
/// A region's chunks: 64 MiB of address space, reserved without committing.
const REGION_CHUNKS: usize = 1024;
const SMALL_CLASSES: usize = CHUNK_BYTES / CODE_GRANULE;
const CLASS_WORD_BITS: usize = u64::BITS as usize;
const CLASS_WORDS: usize = SMALL_CLASSES.div_ceil(CLASS_WORD_BITS);

use quench_runtime::vm::engine_types::Block;

#[quench_macros::ext(BlockOps1)]
impl Block {
    fn chunk(self) -> usize {
        self.offset as usize / CHUNK_BYTES
    }

    fn after(self, bytes: usize) -> Self {
        Self {
            offset: self.offset + bytes as u32,
            ..self
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Chunk {
    /// Holds no body; its pages are returned.
    Free,
    /// Small bodies, `live` bytes of them in use.
    Small { live: u32 },
    /// The first of a large body's `chunks` chunks.
    Head { chunks: u32 },
    /// A later chunk of a large body.
    Tail,
}

struct Region {
    views: Views,
    chunks: Box<[Chunk]>,
}

/// The chunk small bodies are bumped from, and its unused tail.
#[derive(Clone, Copy)]
struct Open {
    cursor: Block,
    end: u32,
}

struct CodeHeap {
    regions: Vec<Region>,
    /// Free small blocks by `granules - 1`.
    free: Vec<Vec<Block>>,
    /// Which `free` classes hold a block.
    nonempty: [u64; CLASS_WORDS],
    open: Option<Open>,
}

// SAFETY: the heap holds addresses of regions it owns; the mutex serializes every access.
unsafe impl Send for CodeHeap {}

static HEAP: Mutex<CodeHeap> = Mutex::new(CodeHeap::new());

fn heap() -> MutexGuard<'static, CodeHeap> {
    HEAP.lock().unwrap_or_else(PoisonError::into_inner)
}

impl CodeHeap {
    const fn new() -> Self {
        Self {
            regions: Vec::new(),
            free: Vec::new(),
            nonempty: [0; CLASS_WORDS],
            open: None,
        }
    }

    /// Places a body of `bytes`, returning its block and the bytes the zone holds for it.
    fn allocate(&mut self, bytes: usize) -> Result<(Block, usize), String> {
        let granules = bytes.max(1).div_ceil(CODE_GRANULE);
        if granules > SMALL_CLASSES {
            return self.allocate_span(bytes.div_ceil(CHUNK_BYTES));
        }
        let block = match self.reuse(granules) {
            Some(block) => block,
            None => self.bump(granules)?,
        };
        let granted = granules * CODE_GRANULE;
        let Chunk::Small { live } = &mut self.regions[block.region as usize].chunks[block.chunk()]
        else {
            unreachable!("small blocks lie in small chunks");
        };
        *live += granted as u32;
        Ok((block, granted))
    }

    /// Returns a body's block, as `allocate` granted it.
    fn free(&mut self, block: Block, granted: usize) {
        let state = &mut self.regions[block.region as usize].chunks[block.chunk()];
        match *state {
            Chunk::Head { chunks } => self.release(block.region, block.chunk(), chunks as usize),
            Chunk::Small { live } => {
                let live = live - granted as u32;
                *state = Chunk::Small { live };
                if live == 0 {
                    self.reclaim(block);
                } else {
                    self.release_interior(block, granted);
                    self.push_free(block, granted / CODE_GRANULE);
                }
            }
            Chunk::Free | Chunk::Tail => unreachable!("a body's block starts in its own chunk"),
        }
    }

    /// Returns the whole pages a freed block of a live chunk spans to the system, as `reclaim` does
    /// for a chunk's pages: the block's bytes are no body's, so no code runs on them. The pages it
    /// shares with its neighbours stay, since those may hold live code.
    fn release_interior(&self, block: Block, bytes: usize) {
        let page = views::page_bytes();
        let start = (block.offset as usize).next_multiple_of(page);
        let end = (block.offset as usize + bytes) / page * page;
        if end > start {
            self.regions[block.region as usize]
                .views
                .release(start, end - start);
        }
    }

    /// A free block of at least `granules`, split to size.
    fn reuse(&mut self, granules: usize) -> Option<Block> {
        let class = self.nonempty_class_from(granules - 1)?;
        let block = self.free[class]
            .pop()
            .expect("nonempty class holds a block");
        if self.free[class].is_empty() {
            self.nonempty[class / CLASS_WORD_BITS] &= !(1 << (class % CLASS_WORD_BITS));
        }
        let held = class + 1;
        if held > granules {
            self.push_free(block.after(granules * CODE_GRANULE), held - granules);
        }
        Some(block)
    }

    fn nonempty_class_from(&self, class: usize) -> Option<usize> {
        let (first, bit) = (class / CLASS_WORD_BITS, class % CLASS_WORD_BITS);
        let masked = |word: usize| {
            if word == first {
                self.nonempty[word] & (u64::MAX << bit)
            } else {
                self.nonempty[word]
            }
        };
        (first..CLASS_WORDS)
            .find(|&word| masked(word) != 0)
            .map(|word| word * CLASS_WORD_BITS + masked(word).trailing_zeros() as usize)
    }

    fn push_free(&mut self, block: Block, granules: usize) {
        if self.free.is_empty() {
            self.free.resize_with(SMALL_CLASSES, Vec::new);
        }
        let class = granules - 1;
        self.free[class].push(block);
        self.nonempty[class / CLASS_WORD_BITS] |= 1 << (class % CLASS_WORD_BITS);
    }

    /// The next `granules` of the open chunk, opening another when it is full. The full
    /// chunk's tail becomes a free block.
    fn bump(&mut self, granules: usize) -> Result<Block, String> {
        let bytes = (granules * CODE_GRANULE) as u32;
        let open = match self.open {
            Some(open) if open.end - open.cursor.offset >= bytes => open,
            previous => {
                if let Some(full) = previous.filter(|full| full.end > full.cursor.offset) {
                    self.push_free(
                        full.cursor,
                        (full.end - full.cursor.offset) as usize / CODE_GRANULE,
                    );
                }
                self.open_chunk()?
            }
        };
        self.open = Some(Open {
            cursor: open.cursor.after(bytes as usize),
            ..open
        });
        Ok(open.cursor)
    }

    fn open_chunk(&mut self) -> Result<Open, String> {
        let (region, chunk) = self.free_run(1)?;
        self.regions[region as usize].chunks[chunk] = Chunk::Small { live: 0 };
        let start = (chunk * CHUNK_BYTES) as u32;
        Ok(Open {
            cursor: Block {
                region,
                offset: start,
            },
            end: start + CHUNK_BYTES as u32,
        })
    }

    fn allocate_span(&mut self, chunks: usize) -> Result<(Block, usize), String> {
        let (region, first) = self.free_run(chunks)?;
        let states = &mut self.regions[region as usize].chunks[first..first + chunks];
        states.fill(Chunk::Tail);
        states[0] = Chunk::Head {
            chunks: chunks as u32,
        };
        Ok((
            Block {
                region,
                offset: (first * CHUNK_BYTES) as u32,
            },
            chunks * CHUNK_BYTES,
        ))
    }

    /// The lowest run of `chunks` free chunks, reserving a region when none has one.
    fn free_run(&mut self, chunks: usize) -> Result<(u32, usize), String> {
        let found = self.regions.iter().enumerate().find_map(|(index, region)| {
            let mut run = 0;
            region
                .chunks
                .iter()
                .position(|chunk| {
                    run = if *chunk == Chunk::Free { run + 1 } else { 0 };
                    run == chunks
                })
                .map(|last| (index as u32, last + 1 - chunks))
        });
        if let Some(run) = found {
            return Ok(run);
        }
        let count = chunks.max(REGION_CHUNKS);
        let views = Views::reserve(count * CHUNK_BYTES)?;
        quench_runtime::jit_coverage::note_code_region(views.exec as usize, count * CHUNK_BYTES);
        self.regions.push(Region {
            views,
            chunks: vec![Chunk::Free; count].into_boxed_slice(),
        });
        Ok(((self.regions.len() - 1) as u32, 0))
    }

    /// A small chunk with no live body: drops its free blocks and returns its pages, or
    /// rewinds it when it is the open chunk.
    fn reclaim(&mut self, block: Block) {
        let chunk = block.chunk();
        for class in 0..SMALL_CLASSES {
            if self.nonempty[class / CLASS_WORD_BITS] & (1 << (class % CLASS_WORD_BITS)) == 0 {
                continue;
            }
            self.free[class].retain(|free| free.region != block.region || free.chunk() != chunk);
            if self.free[class].is_empty() {
                self.nonempty[class / CLASS_WORD_BITS] &= !(1 << (class % CLASS_WORD_BITS));
            }
        }
        let start = Block {
            region: block.region,
            offset: (chunk * CHUNK_BYTES) as u32,
        };
        match &mut self.open {
            Some(open) if open.cursor.region == block.region && open.cursor.chunk() == chunk => {
                open.cursor = start;
            }
            _ => self.release(block.region, chunk, 1),
        }
    }

    fn release(&mut self, region: u32, first: usize, chunks: usize) {
        let region = &mut self.regions[region as usize];
        region
            .views
            .release(first * CHUNK_BYTES, chunks * CHUNK_BYTES);
        region.chunks[first..first + chunks].fill(Chunk::Free);
    }
}

thread_local! {
    /// The tier and function of the body this thread publishes next, for the perf map.
    static PUBLICATION: Cell<(&'static str, usize)> = const { Cell::new(("", usize::MAX)) };
}

/// Names the body this thread publishes inside `publish` (tier, function index) in the perf map.
pub(crate) fn publishing<R>(tier: &'static str, function: usize, publish: impl FnOnce() -> R) -> R {
    let before = PUBLICATION.with(|label| label.replace((tier, function)));
    let result = publish();
    PUBLICATION.with(|label| label.set(before));
    result
}

/// With `QUENCH_TRACE=perf-map`, appends the published body to `/tmp/perf-PID.map` (the format
/// `perf` reads: start, size, name) as `tier-fFUNCTION@file:line`, the line being the publishing
/// call. The one place every tier's code enters the zone, so every body is named.
fn record_publication(pointer: *mut u8, length: usize, site: &std::panic::Location<'_>) {
    if !quench_runtime::trace::Channel::PerfMap.on() {
        return;
    }
    use std::io::Write;
    let (tier, function) = PUBLICATION.with(Cell::get);
    let tier = if tier.is_empty() { "jit" } else { tier };
    let function = if function == usize::MAX {
        String::new()
    } else {
        format!("-f{function}")
    };
    let file = site.file().rsplit('/').next().unwrap_or("");
    if let Ok(mut map) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(format!("/tmp/perf-{}.map", std::process::id()))
    {
        let _ = writeln!(
            map,
            "{:x} {length:x} {tier}{function}@{file}:{}",
            pointer as usize,
            site.line()
        );
    }
    // The code itself, for disassembly at its address next to an instruction-level profile.
    // SAFETY: `length` bytes of the body just published, readable through its executable mapping.
    let bytes = unsafe { std::slice::from_raw_parts(pointer, length) };
    let _ = std::fs::write(
        format!(
            "/tmp/quench-jit-{}-{:x}.bin",
            std::process::id(),
            pointer as usize
        ),
        bytes,
    );
}

pub(crate) use quench_runtime::vm::engine_types::CodeMemory;
/// The `int3` opcode: fills code that must trap if it is ever reached.
const INT3_BYTE: u8 = 0xcc;

#[quench_macros::ext(CodeMemoryOps1)]
impl CodeMemory {
    /// The body's first executable byte.
    pub(crate) fn pointer(&self) -> *mut u8 {
        self.pointer
    }

    #[track_caller]
    pub(crate) fn new(bytes: &[u8]) -> Option<Self> {
        Self::assemble(bytes.len(), |_, code| {
            code.copy_from_slice(bytes);
            Ok(())
        })
        .ok()
    }

    /// Places `length` bytes of code, lets `fill` write them knowing their final executable
    /// address, and publishes them. Copy-and-patch publication needs the address to resolve
    /// PC-relative continuations.
    #[track_caller]
    pub(crate) fn assemble(
        length: usize,
        fill: impl FnOnce(*mut u8, &mut [u8]) -> Result<(), String>,
    ) -> Result<Self, String> {
        let (memory, views) = {
            let mut heap = heap();
            let (block, granted) = heap.allocate(length)?;
            let views = heap.regions[block.region as usize].views;
            let pointer = views.exec.wrapping_add(block.offset as usize);
            (
                Self {
                    pointer,
                    length: granted,
                    block,
                },
                views,
            )
        };
        let offset = memory.block.offset as usize;
        // SAFETY: `length <= granted` bytes of the writable view, owned by `memory`.
        let code = unsafe { std::slice::from_raw_parts_mut(views.writer(offset), length) };
        Views::writing(|| fill(memory.pointer, code))?;
        retire::retire(views, offset, length);
        views::flush_icache(memory.pointer, length);
        record_publication(memory.pointer, length, std::panic::Location::caller());
        Ok(memory)
    }
}

#[cfg(test)]
pub(crate) mod tests;

#[unsafe(no_mangle)]
fn quench_engine_drop_code_memory(memory: &mut CodeMemory) {
    if quench_runtime::trace::Dev::PoisonFreedCode.on() {
        // The block stays allocated and traps from now on: a run that enters or returns into
        // freed code stops at once, at the address it reached (TOD-2060).
        let views = heap().regions[memory.block.region as usize].views;
        let offset = memory.block.offset as usize;
        // SAFETY: the block's `length` bytes of the writable view, still owned by this memory.
        let code = unsafe { std::slice::from_raw_parts_mut(views.writer(offset), memory.length) };
        let _ = Views::writing(|| {
            code.fill(INT3_BYTE);
            Ok::<(), String>(())
        });
        retire::retire(views, offset, memory.length);
        views::flush_icache(memory.pointer, memory.length);
        eprintln!(
            "QUENCH_CODE_POISONED address={:p} bytes={}",
            memory.pointer, memory.length
        );
        return;
    }
    heap().free(memory.block, memory.length);
}
const _: quench_runtime::vm::layer_hooks::signatures::drop_code_memory =
    quench_engine_drop_code_memory;
