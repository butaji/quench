//! The code arena: the machine code of the compiled handlers and regions, in pages of its own.
//!
//! A `Unit` compiles functions with cranelift-codegen (`Context::compile`), keeps each one's bytes
//! and relocations, and `link`s them into one `Block` of the arena: the bytes are copied in, the
//! relocations are applied here (calls between the unit's functions, and to the host's shims at
//! their absolute addresses), and the block is sealed executable. A block is owned by whoever
//! made it and freed with `free`; the arena keeps the freed pages' runs for the next block.
//!
//! Two arenas: the global one (`global`), whose blocks are page-aligned, written read-write and
//! sealed read-execute (W^X); and a fixed-address one (`Arena::fixed`), read-write-execute at an
//! address the image will be mapped at (`clif::emit`), unmapped when dropped.
//!
//! On Apple Silicon (which refuses RWX pages without `MAP_JIT`) both arenas map their pages RWX
//! with `MAP_JIT` and never change their protection: writes are bracketed by `writing`, which
//! toggles the calling thread's write protection with `pthread_jit_write_protect_np`. Elsewhere
//! the pages are plain and sealed read-execute as above.

use std::io;
use std::sync::{Mutex, MutexGuard};

use cranelift_codegen::binemit::Reloc;
use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::ir::{self, ExternalName, Function, Signature, UserExternalName};
use cranelift_codegen::isa::OwnedTargetIsa;
use cranelift_codegen::Context;
use cranelift_codegen::RelocTarget;

use std::collections::HashMap;

/// The page size blocks of the global arena are rounded to, shared with image layout.
/// The page code is mapped and protected in. Apple Silicon maps files only at 16 KiB boundaries.
#[cfg(target_os = "macos")]
pub const PAGE: usize = 1 << 14;
#[cfg(not(target_os = "macos"))]
pub const PAGE: usize = 1 << 12;
/// The size of each chunk the global arena maps when its bump runs out.
const CHUNK: usize = 1 << 22;
/// The alignment of each function in a block.
const FUNC_ALIGN: usize = 16;

/// A function of a unit: its index is the namespace-0 index its references carry.
pub type FuncId = u32;

/// The shim calls of a linked unit: the absolute address each holds, and the shim's name.
pub type Sites = Vec<(usize, String)>;

/// Bytes of a block the arena hands out: its address and its length (page-rounded in the global
/// arena). Freed with `free`, or dropped with its fixed arena.
#[derive(Clone, Copy, Debug)]
pub struct Block {
    pub addr: usize,
    pub len: usize,
}

/// Memory for code: the global arena's free runs, or a fixed range.
pub struct Arena {
    /// The fixed range's base and capacity, when this arena is one (bump-allocated, never reused).
    fixed: Option<(usize, usize)>,
    /// The bump range of the global arena's current chunk.
    cur: usize,
    end: usize,
    /// Freed runs (address, length), sorted by address, none adjacent.
    free: Vec<(usize, usize)>,
}

/// The global arena: the machine code of the regions and of the installed handlers.
static GLOBAL: Mutex<Arena> = Mutex::new(Arena { fixed: None, cur: 0, end: 0, free: Vec::new() });

/// The global arena, locked.
pub fn global() -> MutexGuard<'static, Arena> {
    GLOBAL.lock().unwrap_or_else(|e| e.into_inner())
}

/// Frees a block of the global arena.
pub fn free(block: Block) {
    global().free(block);
}

fn os_error(what: &str) -> io::Error {
    io::Error::other(format!("{what}: {}", io::Error::last_os_error()))
}

/// Whether code pages are JIT pages with per-thread write protection (Apple Silicon, see the module docs).
const APPLE_JIT: bool = cfg!(all(target_os = "macos", target_arch = "aarch64"));

/// The protection of the pages the global arena maps (RWX for JIT pages).
const PAGES: i32 = if APPLE_JIT {
    libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC
} else {
    libc::PROT_READ | libc::PROT_WRITE
};
/// The flags of a mapping of code pages: `MAP_JIT` on macOS, where RWX pages need it.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const JIT: libc::c_int = libc::MAP_JIT;
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
const JIT: libc::c_int = 0;

/// Runs `f` with the calling thread allowed to write code: on Apple Silicon the JIT pages are
/// write-protected per thread (and executable by default), elsewhere writes are always allowed.
pub fn writing<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    // SAFETY: a per-thread protection switch; every call pairs with the one below.
    unsafe {
        libc::pthread_jit_write_protect_np(0)
    };
    let r = f();
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    // SAFETY: as above.
    unsafe {
        libc::pthread_jit_write_protect_np(1)
    };
    r
}

/// Sets the protection of `[addr, addr + len)`. A no-op for JIT pages, which stay RWX.
fn protect(addr: usize, len: usize, prot: i32) -> io::Result<()> {
    if APPLE_JIT {
        return Ok(());
    }
    // SAFETY: the range is a block's pages, mapped by this arena.
    if unsafe { libc::mprotect(addr as *mut _, len, prot) } != 0 {
        return Err(os_error("mprotect"));
    }
    Ok(())
}

impl Arena {
    /// A fixed-address arena: `capacity` bytes at `base` (failing if the range is taken), with the
    /// first `reserved` bytes left for the caller's header.
    pub fn fixed(base: usize, capacity: usize, reserved: usize) -> io::Result<Arena> {
        // Linux refuses a taken range; macOS has no MAP_FIXED_NOREPLACE, so it takes the hint and the
        // mapping is checked to be at `base`. Elsewhere MAP_FIXED, as before.
        #[cfg(target_os = "linux")]
        let fixed = libc::MAP_FIXED_NOREPLACE;
        #[cfg(target_os = "macos")]
        let fixed = 0;
        #[cfg(not(any(target_os = "linux", target_os = "macos")))]
        let fixed = libc::MAP_FIXED;
        let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | fixed | JIT;
        let prot = libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC;
        // SAFETY: an anonymous mapping at an address the kernel refuses to take over.
        let p = unsafe { libc::mmap(base as *mut _, capacity, prot, flags, -1, 0) };
        if p != libc::MAP_FAILED && p as usize != base {
            // SAFETY: the mapping just made, not used.
            unsafe { libc::munmap(p, capacity) };
        }
        if p == libc::MAP_FAILED || p as usize != base {
            return Err(io::Error::other(format!("cannot map {capacity} bytes at {base:#x}: {}", io::Error::last_os_error())));
        }
        Ok(Arena { fixed: Some((base, capacity)), cur: base + reserved, end: base + capacity, free: Vec::new() })
    }

    /// The bytes of a fixed arena handed out so far, from its base.
    pub fn used(&self) -> usize {
        self.fixed.map_or(0, |(base, _)| self.cur - base)
    }

    /// A block of `size` bytes, writable. Global blocks are page-rounded; a fixed arena's are
    /// 16-aligned and never reused.
    pub fn alloc(&mut self, size: usize) -> io::Result<Block> {
        if self.fixed.is_some() {
            let addr = self.cur.next_multiple_of(FUNC_ALIGN);
            if addr + size > self.end {
                return Err(io::Error::other("the image region is full"));
            }
            self.cur = addr + size;
            return Ok(Block { addr, len: size });
        }
        let len = size.max(1).next_multiple_of(PAGE);
        if let Some(i) = self.free.iter().position(|&(_, l)| l >= len) {
            let (addr, l) = self.free[i];
            if l == len {
                self.free.remove(i);
            } else {
                self.free[i] = (addr + len, l - len);
            }
            protect(addr, len, PAGES)?;
            return Ok(Block { addr, len });
        }
        if self.cur + len > self.end {
            let chunk = len.max(CHUNK);
            // SAFETY: an anonymous private mapping of fresh pages.
            let p = unsafe { libc::mmap(std::ptr::null_mut(), chunk, PAGES, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | JIT, -1, 0) };
            if p == libc::MAP_FAILED {
                return Err(os_error("mmap"));
            }
            // The rest of the old chunk's bump becomes a free run.
            if self.end > self.cur {
                self.release(self.cur, self.end - self.cur);
            }
            self.cur = p as usize;
            self.end = p as usize + chunk;
        }
        let addr = self.cur;
        self.cur += len;
        Ok(Block { addr, len })
    }

    /// Makes a written block executable (read-execute on the global arena), with the instruction
    /// cache of its bytes made coherent.
    pub fn seal(&mut self, block: Block) -> io::Result<()> {
        if self.fixed.is_none() {
            protect(block.addr, block.len, libc::PROT_READ | libc::PROT_EXEC)?;
        }
        flush_icache(block.addr, block.len);
        Ok(())
    }

    /// Returns a block of the global arena: its pages are given back to the system, and its run
    /// joins the free runs.
    pub fn free(&mut self, block: Block) {
        if self.fixed.is_none() {
            self.release(block.addr, block.len);
        }
    }

    /// Adds the run `[addr, addr + len)` to the free runs, merging it with its neighbours.
    fn release(&mut self, addr: usize, len: usize) {
        // SAFETY: the run is pages this arena mapped; their contents are dead.
        unsafe { libc::madvise(addr as *mut _, len, libc::MADV_DONTNEED) };
        let at = self.free.partition_point(|&(a, _)| a < addr);
        let (mut start, mut size) = (addr, len);
        let mut lo = at;
        if at > 0 && self.free[at - 1].0 + self.free[at - 1].1 == addr {
            lo = at - 1;
            start = self.free[lo].0;
            size += self.free[lo].1;
        }
        let mut hi = at;
        if at < self.free.len() && addr + len == self.free[at].0 {
            size += self.free[at].1;
            hi = at + 1;
        }
        self.free.splice(lo..hi, [(start, size)]);
    }
}

impl Drop for Arena {
    fn drop(&mut self) {
        if let Some((base, capacity)) = self.fixed {
            // SAFETY: the mapping `fixed` made; nothing runs the code once its arena is gone.
            unsafe { libc::munmap(base as *mut _, capacity) };
        }
    }
}

/// Makes the instruction cache of `[addr, addr + len)` coherent with its data (aarch64 needs it
/// after writing code; x86-64 keeps the two coherent).
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn flush_icache(addr: usize, len: usize) {
    unsafe extern "C" {
        fn sys_icache_invalidate(start: *mut libc::c_void, len: usize);
    }
    // SAFETY: the range is a block of this arena.
    unsafe { sys_icache_invalidate(addr as *mut _, len) };
}

#[cfg(all(not(target_os = "macos"), target_arch = "aarch64"))]
fn flush_icache(addr: usize, len: usize) {
    // The cache-line stride of 64 bytes is no larger than any line this CPU has, so every line of
    // the range is visited.
    const LINE: usize = 64;
    let end = addr + len;
    let mut a = addr & !(LINE - 1);
    while a < end {
        // SAFETY: data and instruction cache maintenance by address on memory this process holds.
        unsafe { core::arch::asm!("dc cvau, {0}", "ic ivau, {0}", in(reg) a) };
        a += LINE;
    }
    // SAFETY: barriers only.
    unsafe { core::arch::asm!("dsb ish", "isb") };
}

#[cfg(not(target_arch = "aarch64"))]
fn flush_icache(_addr: usize, _len: usize) {}

/// The compiled bytes of one function, with its relocations to the unit's functions.
struct Body {
    code: Vec<u8>,
    relocs: Vec<(u32, Reloc, FuncId, i64)>,
}

/// A declared function: its name and signature, and the host's address when it is a shim.
struct Decl {
    name: String,
    sig: Signature,
    shim: Option<usize>,
}

/// The functions of one compilation: declared by name, defined by `define`, placed by `link`.
pub struct Unit {
    isa: OwnedTargetIsa,
    decls: Vec<Decl>,
    names: HashMap<String, FuncId>,
    shims: HashMap<String, usize>,
    bodies: Vec<Option<Body>>,
}

/// The linked unit: its block, each function's address (0 for the shims, which are the host's), and
/// the address of each relocation to a shim (its absolute address is written at link; the image
/// keeps the site and the shim's name, and writes the address at load).
pub struct Linked {
    pub block: Block,
    addrs: Vec<usize>,
    pub shims: Sites,
}

impl Linked {
    /// The address of the function `id`.
    pub fn addr(&self, id: FuncId) -> usize {
        self.addrs[id as usize]
    }
}

impl Unit {
    /// An empty unit for `isa`, whose shims are the host's functions at the given addresses.
    pub fn new(isa: OwnedTargetIsa, shims: impl IntoIterator<Item = (String, usize)>) -> Unit {
        Unit { isa, decls: Vec::new(), names: HashMap::new(), shims: shims.into_iter().collect(), bodies: Vec::new() }
    }

    /// The target's frontend config (pointer width and the like).
    pub fn target_config(&self) -> cranelift_codegen::isa::TargetFrontendConfig {
        self.isa.frontend_config()
    }

    /// A signature of the target's default convention; the caller sets the one it needs.
    pub fn make_signature(&self) -> Signature {
        Signature::new(self.isa.default_call_conv())
    }

    /// Declares the unit's function `name` with `sig`; declaring a name again returns its function.
    pub fn declare(&mut self, name: &str, sig: &Signature) -> FuncId {
        if let Some(&id) = self.names.get(name) {
            return id;
        }
        self.insert(name, Decl { name: name.to_string(), sig: sig.clone(), shim: None })
    }

    /// The function or shim declared as `name`.
    pub fn id(&self, name: &str) -> Option<FuncId> {
        self.names.get(name).copied()
    }

    /// Declares the shim `name` (the host's function, at its address) with `sig`.
    pub fn declare_shim(&mut self, name: &str, sig: &Signature) -> Result<FuncId, String> {
        if let Some(&id) = self.names.get(name) {
            return Ok(id);
        }
        let addr = *self.shims.get(name).ok_or_else(|| format!("no host shim {name}"))?;
        Ok(self.insert(name, Decl { name: name.to_string(), sig: sig.clone(), shim: Some(addr) }))
    }

    fn insert(&mut self, name: &str, decl: Decl) -> FuncId {
        let id = self.decls.len() as FuncId;
        self.decls.push(decl);
        self.bodies.push(None);
        self.names.insert(name.to_string(), id);
        id
    }

    /// The reference to `id` in `func`: a call to a function of this unit is colocated (a
    /// relative call); a shim is called at its absolute address.
    pub fn func_ref(&self, id: FuncId, func: &mut Function) -> ir::FuncRef {
        let decl = &self.decls[id as usize];
        let signature = func.import_signature(decl.sig.clone());
        let name = func.declare_imported_user_function(UserExternalName { namespace: 0, index: id });
        func.import_function(ir::ExtFuncData {
            name: ExternalName::user(name),
            signature,
            colocated: decl.shim.is_none(),
            patchable: false,
        })
    }

    /// Compiles the function `id`, whose body `ctx` holds, and keeps its code.
    pub fn define(&mut self, id: FuncId, ctx: &mut Context) -> Result<(), String> {
        ctx.compile(&*self.isa, &mut ControlPlane::default()).map_err(|e| format!("{}: {:?}", e.func.name, e.inner))?;
        let compiled = ctx.compiled_code().ok_or("a function without compiled code")?;
        let code = compiled.code_buffer().to_vec();
        let mut relocs = Vec::new();
        for r in compiled.buffer.relocs() {
            let target = match &r.target {
                RelocTarget::ExternalName(ExternalName::User(reff)) => {
                    let name = &ctx.func.params.user_named_funcs()[*reff];
                    if name.namespace != 0 || name.index as usize >= self.decls.len() {
                        return Err(format!("{}: a reference to an unknown function", ctx.func.name));
                    }
                    name.index
                }
                _ => return Err(format!("{}: relocation target {:?} is not a unit function", ctx.func.name, r.target)),
            };
            relocs.push((r.offset, r.kind, target, r.addend));
        }
        self.bodies[id as usize] = Some(Body { code, relocs });
        Ok(())
    }

    /// Lays out the defined functions in one block of `mem`, applies their relocations and seals
    /// the block executable.
    pub fn link(self, mem: &mut Arena) -> Result<Linked, String> {
        let mut offs = vec![0usize; self.bodies.len()];
        let mut size: usize = 0;
        for (i, b) in self.bodies.iter().enumerate() {
            if let Some(b) = b {
                size = size.next_multiple_of(FUNC_ALIGN);
                offs[i] = size;
                size += b.code.len();
            }
        }
        let block = mem.alloc(size).map_err(|e| format!("code: {e}"))?;
        let addrs: Vec<usize> = self
            .decls
            .iter()
            .enumerate()
            .map(|(i, d)| match (d.shim, &self.bodies[i]) {
                (Some(a), _) => a,
                (None, Some(_)) => block.addr + offs[i],
                (None, None) => 0,
            })
            .collect();
        let mut shims = Sites::new();
        for (i, b) in self.bodies.iter().enumerate() {
            for &(offset, kind, target, _) in b.iter().flat_map(|b| &b.relocs) {
                let d = &self.decls[target as usize];
                if d.shim.is_some() {
                    if kind != Reloc::Abs8 {
                        return Err(format!("{}: a shim call by {kind:?}, not an absolute address", d.name));
                    }
                    shims.push((block.addr + offs[i] + offset as usize, d.name.clone()));
                }
            }
        }
        let placed = writing(|| self.place(block, &offs, &addrs));
        match placed.and_then(|()| mem.seal(block).map_err(|e| format!("code: {e}"))) {
            Ok(()) => Ok(Linked { block, addrs, shims }),
            Err(e) => {
                mem.free(block);
                Err(e)
            }
        }
    }

    /// Copies each defined function's bytes to its offset in `block` and applies its relocations.
    fn place(&self, block: Block, offs: &[usize], addrs: &[usize]) -> Result<(), String> {
        for (i, b) in self.bodies.iter().enumerate() {
            let Some(b) = b else { continue };
            let at = block.addr + offs[i];
            // SAFETY: the block holds `size` bytes writable; this function's bytes lie in it.
            unsafe { std::ptr::copy_nonoverlapping(b.code.as_ptr(), at as *mut u8, b.code.len()) };
            for &(offset, kind, target, addend) in &b.relocs {
                let site = at + offset as usize;
                let what = (addrs[target as usize] as i64 + addend) as isize;
                apply(kind, site, what).map_err(|e| format!("relocation {kind:?} at {site:#x}: {e}"))?;
            }
        }
        Ok(())
    }
}

/// Writes the relocation `kind` at `site` for the target `what` (the absolute address, the addend
/// included). `site` lies in a block `link` allocated, with the relocation's width in it.
fn apply(kind: Reloc, site: usize, what: isize) -> Result<(), String> {
    let bytes: Vec<u8> = match kind {
        Reloc::Abs8 => (what as u64).to_le_bytes().to_vec(),
        Reloc::Abs4 => u32::try_from(what).map_err(|e| e.to_string())?.to_le_bytes().to_vec(),
        Reloc::X86PCRel4 | Reloc::X86CallPCRel4 | Reloc::X86CallPLTRel4 => {
            i32::try_from(what - site as isize).map_err(|e| e.to_string())?.to_le_bytes().to_vec()
        }
        Reloc::Arm64Call => {
            let diff = (what - site as isize) >> 2;
            if diff >> 25 != -1 && diff >> 25 != 0 {
                return Err("an aarch64 call out of range".into());
            }
            // SAFETY: the `bl` template the backend emitted at `site`.
            let inst = unsafe { (site as *const u32).read_unaligned() };
            (inst | ((diff as u32) & ((1 << 26) - 1))).to_le_bytes().to_vec()
        }
        other => return Err(format!("unsupported relocation {other:?}")),
    };
    // SAFETY: as above; the bytes are the relocation's width.
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), site as *mut u8, bytes.len()) };
    Ok(())
}
