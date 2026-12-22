//! The code arena: the machine code of a unit's functions, linked into a fixed-address range (the
//! image's code, see `clif::image`).
//!
//! A `Unit` compiles its functions with cranelift-codegen (`Context::compile`), keeps each one's bytes
//! and relocations, and `link`s them into the arena: the bytes are copied in, the relocations are
//! applied (calls between the unit's functions, and calls to the host's shims at their absolute
//! addresses). The arena's pages are read-write-execute and unmapped when the arena is dropped.
//!
//! On Apple Silicon (which refuses RWX pages without `MAP_JIT`) the pages are mapped with `MAP_JIT`,
//! and writes are bracketed by `writing`, which toggles the calling thread's write protection.

use std::collections::HashMap;
use std::io;

use cranelift_codegen::Context;
use cranelift_codegen::RelocTarget;
use cranelift_codegen::binemit::Reloc;
use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::ir::{self, ExternalName, Function, Signature, UserExternalName};
use cranelift_codegen::isa::OwnedTargetIsa;

/// The page size an arena's capacity is rounded to. Apple Silicon maps files only at 16 KiB boundaries.
#[cfg(target_os = "macos")]
pub const PAGE: usize = 1 << 14;
#[cfg(not(target_os = "macos"))]
pub const PAGE: usize = 1 << 12;
/// The alignment of each function in a block.
const FUNC_ALIGN: usize = 16;

/// A function of a unit: its index is the namespace-0 index its references carry.
pub type FuncId = u32;

/// The shim calls of a linked unit: the absolute address each holds, and the shim's name.
pub type Sites = Vec<(usize, String)>;

/// A fixed-address code arena: the bump range `cur..end` of the mapping at `base`, never reused.
pub struct Arena {
    base: usize,
    cur: usize,
    end: usize,
}

/// The flags of a mapping of code pages: `MAP_JIT` on macOS, where RWX pages need it.
#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const JIT: libc::c_int = libc::MAP_JIT;
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
const JIT: libc::c_int = 0;

/// Runs `f` with the calling thread allowed to write code: on Apple Silicon the JIT pages are
/// write-protected per thread, elsewhere writes are always allowed.
pub fn writing<T>(f: impl FnOnce() -> T) -> T {
    jit_write_protect(0);
    let r = f();
    jit_write_protect(1);
    r
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn jit_write_protect(enabled: libc::c_int) {
    // SAFETY: a per-thread protection switch; every call pairs with the one `writing` makes.
    unsafe { libc::pthread_jit_write_protect_np(enabled) };
}

#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
fn jit_write_protect(_enabled: libc::c_int) {}

impl Arena {
    /// A fixed-address arena: `capacity` bytes at `base` (failing if the range is taken), with the
    /// first `reserved` bytes left for the caller's header.
    pub fn fixed(base: usize, capacity: usize, reserved: usize) -> io::Result<Arena> {
        // Linux refuses a taken range; macOS has no MAP_FIXED_NOREPLACE, so it takes the hint and the
        // mapping is checked to be at `base`. Elsewhere MAP_FIXED.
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
        if p == libc::MAP_FAILED || p as usize != base {
            if p != libc::MAP_FAILED {
                // SAFETY: the mapping just made, not used.
                unsafe { libc::munmap(p, capacity) };
            }
            return Err(io::Error::other(format!("cannot map {capacity} bytes at {base:#x}: {}", io::Error::last_os_error())));
        }
        Ok(Arena { base, cur: base + reserved, end: base + capacity })
    }

    /// The bytes of the arena handed out so far, from its base.
    pub fn used(&self) -> usize {
        self.cur - self.base
    }

    /// `size` bytes at the next 16-aligned address.
    pub fn alloc(&mut self, size: usize) -> io::Result<usize> {
        let addr = self.cur.next_multiple_of(FUNC_ALIGN);
        if addr + size > self.end {
            return Err(io::Error::other("the image region is full"));
        }
        self.cur = addr + size;
        Ok(addr)
    }
}

impl Drop for Arena {
    fn drop(&mut self) {
        // SAFETY: the mapping `fixed` made; nothing runs the code once its arena is gone.
        unsafe { libc::munmap(self.base as *mut _, self.end - self.base) };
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
    let mut a = addr & !(LINE - 1);
    while a < addr + len {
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

/// The linked unit: each function's address (0 for the shims, which are the host's), and the site
/// of each call to a shim (its absolute address is written at link; the image keeps the site and the
/// shim's name, and writes the address at load).
pub struct Linked {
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
            let RelocTarget::ExternalName(ExternalName::User(reff)) = &r.target else {
                return Err(format!("{}: relocation target {:?} is not a unit function", ctx.func.name, r.target));
            };
            let name = &ctx.func.params.user_named_funcs()[*reff];
            if name.namespace != 0 || name.index as usize >= self.decls.len() {
                return Err(format!("{}: a reference to an unknown function", ctx.func.name));
            }
            relocs.push((r.offset, r.kind, name.index, r.addend));
        }
        self.bodies[id as usize] = Some(Body { code, relocs });
        Ok(())
    }

    /// Lays out the defined functions in one block of the arena, applies their relocations and makes
    /// the block's instructions coherent.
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
        let base = mem.alloc(size).map_err(|e| format!("code: {e}"))?;
        let addrs: Vec<usize> = self
            .decls
            .iter()
            .enumerate()
            .map(|(i, d)| match (d.shim, &self.bodies[i]) {
                (Some(a), _) => a,
                (None, Some(_)) => base + offs[i],
                (None, None) => 0,
            })
            .collect();
        let shims = self.shim_sites(base, &offs)?;
        writing(|| self.place(base, &offs, &addrs))?;
        flush_icache(base, size);
        Ok(Linked { addrs, shims })
    }

    /// The calls to shims in the bodies laid out at `base`: each call's absolute address, and the shim.
    fn shim_sites(&self, base: usize, offs: &[usize]) -> Result<Sites, String> {
        let mut sites = Sites::new();
        for (i, b) in self.bodies.iter().enumerate() {
            for &(offset, kind, target, _) in b.iter().flat_map(|b| &b.relocs) {
                let d = &self.decls[target as usize];
                if d.shim.is_some() {
                    if kind != Reloc::Abs8 {
                        return Err(format!("{}: a shim call by {kind:?}, not an absolute address", d.name));
                    }
                    sites.push((base + offs[i] + offset as usize, d.name.clone()));
                }
            }
        }
        Ok(sites)
    }

    /// Copies each defined function's bytes to its offset from `base` and applies its relocations.
    fn place(&self, base: usize, offs: &[usize], addrs: &[usize]) -> Result<(), String> {
        for (i, b) in self.bodies.iter().enumerate() {
            let Some(b) = b else { continue };
            let at = base + offs[i];
            // SAFETY: the arena's block holds the bytes of every body at its offset; this function's lie in it.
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
