
use std::collections::HashMap;
use std::io;

use cranelift_codegen::Context;
use cranelift_codegen::RelocTarget;
use cranelift_codegen::binemit::Reloc;
use cranelift_codegen::control::ControlPlane;
use cranelift_codegen::ir::{ExternalName, Function, Signature};
use cranelift_codegen::isa::OwnedTargetIsa;

#[cfg(target_os = "macos")]
pub const PAGE: usize = 1 << 14;
#[cfg(not(target_os = "macos"))]
pub const PAGE: usize = 1 << 12;
const FUNC_ALIGN: usize = 16;

pub type FuncId = u32;

pub type Sites = Vec<(usize, String)>;

pub struct Arena {
    base: usize,
    cur: usize,
    end: usize,
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
const JIT: libc::c_int = libc::MAP_JIT;
#[cfg(not(all(target_os = "macos", target_arch = "aarch64")))]
const JIT: libc::c_int = 0;

fn fixed_flag() -> libc::c_int {
    #[cfg(target_os = "linux")]
    return libc::MAP_FIXED_NOREPLACE;
    #[cfg(target_os = "macos")]
    return 0;
    #[cfg(not(any(target_os = "linux", target_os = "macos")))]
    return libc::MAP_FIXED;
}

/// Maps `len` bytes of `file` from `offset` at `addr`. `replace` maps over an existing mapping.
pub fn map_file(addr: usize, file: &std::fs::File, offset: u64, len: usize, replace: bool) -> io::Result<()> {
    use std::os::unix::io::AsRawFd;
    let flags = libc::MAP_PRIVATE | if replace { libc::MAP_FIXED } else { fixed_flag() };
    let p = unsafe { libc::mmap(addr as *mut _, len, libc::PROT_READ | libc::PROT_WRITE, flags, file.as_raw_fd(), offset as libc::off_t) };
    if p == libc::MAP_FAILED || p as usize != addr {
        let err = io::Error::last_os_error();
        if p != libc::MAP_FAILED {
            unsafe { libc::munmap(p, len) };
        }
        return Err(io::Error::other(format!("cannot map {len} bytes of the image at {addr:#x}: {err}")));
    }
    Ok(())
}

pub fn writing<T>(f: impl FnOnce() -> T) -> T {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    unsafe { libc::pthread_jit_write_protect_np(0) };
    let r = f();
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    unsafe { libc::pthread_jit_write_protect_np(1) };
    r
}

impl Arena {
    pub fn fixed(base: usize, capacity: usize, reserved: usize) -> io::Result<Arena> {
        let flags = libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | fixed_flag() | JIT;
        // Linux native images are sealed after relocation. Preserve the existing
        // JIT mapping behavior on platforms with different executable-memory rules.
        #[cfg(target_os = "linux")]
        let prot = libc::PROT_READ | libc::PROT_WRITE;
        #[cfg(not(target_os = "linux"))]
        let prot = libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC;
        let p = unsafe { libc::mmap(base as *mut _, capacity, prot, flags, -1, 0) };
        if p == libc::MAP_FAILED || p as usize != base {
            if p != libc::MAP_FAILED {
                unsafe { libc::munmap(p, capacity) };
            }
            return Err(io::Error::other(format!("cannot map {capacity} bytes at {base:#x}: {}", io::Error::last_os_error())));
        }
        Ok(Arena { base, cur: base + reserved, end: base + capacity })
    }

    /// Gives back what is not used, makes the rest executable for good and returns the next free page.
    pub fn seal(self) -> io::Result<usize> {
        let end = self.end;
        let mut kept = std::mem::ManuallyDrop::new(self);
        kept.end = kept.cur.next_multiple_of(PAGE);
        unsafe { libc::munmap(kept.end as *mut _, end - kept.end) };
        kept.make_executable().map(|()| kept.end)
    }

    /// Maps `len` bytes of `file` at `offset` as the whole arena. The mapping is private and copy-on-write, so pages that are only read stay clean file pages.
    pub fn file(base: usize, file: &std::fs::File, offset: u64, len: usize) -> io::Result<Arena> {
        let len = len.next_multiple_of(PAGE);
        map_file(base, file, offset, len, false)?;
        Ok(Arena { base, cur: base + len, end: base + len })
    }

    pub fn used(&self) -> usize {
        self.cur - self.base
    }

    pub fn alloc(&mut self, size: usize) -> io::Result<usize> {
        let addr = self.cur.next_multiple_of(FUNC_ALIGN);
        if addr + size > self.end {
            return Err(io::Error::other("the image region is full"));
        }
        self.cur = addr + size;
        Ok(addr)
    }

    pub(super) fn base(&self) -> usize { self.base }

    pub(super) fn make_executable(&self) -> io::Result<()> {
        let len = self.end - self.base;
        if unsafe { libc::mprotect(self.base as *mut _, len, libc::PROT_READ | libc::PROT_EXEC) } != 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }
}

impl Drop for Arena {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.base as *mut _, self.end - self.base) };
    }
}

#[cfg(all(target_os = "macos", target_arch = "aarch64"))]
fn flush_icache(addr: usize, len: usize) {
    unsafe extern "C" {
        fn sys_icache_invalidate(start: *mut libc::c_void, len: usize);
    }
    unsafe { sys_icache_invalidate(addr as *mut _, len) };
}

#[cfg(all(not(target_os = "macos"), target_arch = "aarch64"))]
fn flush_icache(addr: usize, len: usize) {
    const LINE: usize = 64;
    let mut a = addr & !(LINE - 1);
    while a < addr + len {
        unsafe { core::arch::asm!("dc cvau, {0}", "ic ivau, {0}", in(reg) a) };
        a += LINE;
    }
    unsafe { core::arch::asm!("dsb ish", "isb") };
}

#[cfg(not(target_arch = "aarch64"))]
fn flush_icache(_addr: usize, _len: usize) {}

fn compile_part(isa: &dyn cranelift_codegen::isa::TargetIsa, part: &[Built], names: &[String], ops: &[String]) -> Result<Vec<(FuncId, Body)>, String> {
    let mut ctx = Context::new();
    let mut out = Vec::with_capacity(part.len());
    for Built { id, func, file } in part {
        ctx.func = func.clone();
        out.push((*id, stored(isa, &mut ctx, names, ops, file.as_deref())?));
        ctx.clear();
    }
    Ok(out)
}

const KINDS: [Reloc; 6] = [Reloc::Abs8, Reloc::Abs4, Reloc::X86PCRel4, Reloc::X86CallPCRel4, Reloc::X86CallPLTRel4, Reloc::Arm64Call];

pub struct Built { pub id: FuncId, pub func: Function, file: Option<std::path::PathBuf> }

/// FILE is where the body of a function with this text is kept: see `Unit::kept`.
fn stored(isa: &dyn cranelift_codegen::isa::TargetIsa, ctx: &mut Context, names: &[String], ops: &[String], file: Option<&std::path::Path>) -> Result<Body, String> {
    ctx.compile(isa, &mut ControlPlane::default()).map_err(|e| format!("{}: {:?}", e.func.name, e.inner))?;
    let compiled = ctx.compiled_code().ok_or("a function without compiled code")?;
    let code = compiled.code_buffer().to_vec();
    let runs = compiled.buffer.get_srclocs_sorted().iter().map(|s| (s.start, s.loc.as_abs())).filter(|r| !r.1.is_default()).fold(Vec::<(u32, u32)>::new(), |mut v, (at, op)| { if v.last().is_none_or(|l| l.1 != op.bits()) { v.push((at, op.bits())) } v });
    let runs = runs.into_iter().map(|(at, op)| (at, ops[op as usize].clone())).collect();
    let mut relocs = Vec::new();
    for r in compiled.buffer.relocs() {
        let RelocTarget::ExternalName(ExternalName::User(reff)) = &r.target else {
            return Err(format!("{}: relocation target {:?} is not a unit function", ctx.func.name, r.target));
        };
        let n = ctx.func.params.user_named_funcs().get(*reff).ok_or_else(|| format!("{}: a reference to an unknown function or symbol", ctx.func.name))?;
        relocs.push((r.offset, r.kind, if n.namespace == 1 { &ops[n.index as usize] } else { &names[n.index as usize] }.clone(), r.addend));
    }
    let body = Body { code, relocs, runs };
    if let Some(file) = file {
        let _ = std::fs::create_dir_all(file.with_file_name("")).and_then(|()| std::fs::write(file, body.words()));
    }
    Ok(body)
}

/// A compiled function: its code, the names its relocations point at, and the op that made each run of code.
struct Body {
    code: Vec<u8>,
    relocs: Vec<(u32, Reloc, String, i64)>,
    runs: Vec<(u32, String)>,
}

impl Body {
    /// Two lines of text, the code's length and the relocations as OFFSET KIND ADDEND NAME, and the runs as AT OP; then the code.
    fn words(&self) -> Vec<u8> {
        let kind = |k: Reloc| KINDS.iter().position(|&x| x == k).unwrap_or(usize::MAX);
        let head: String = [format!("{} ", self.code.len())].into_iter().chain(self.relocs.iter().map(|r| format!("{} {} {} {} ", r.0, kind(r.1), r.3, r.2)).chain(["\n".into()]).chain(self.runs.iter().map(|r| format!("{} {} ", r.0, r.1)))).collect();
        format!("{head}\n").into_bytes().into_iter().chain(self.code.iter().copied()).collect()
    }

    fn read(b: &[u8]) -> Option<Body> {
        let mut parts = b.splitn(3, |&c| c == b'\n');
        let mut words = || Some(std::str::from_utf8(parts.next()?).ok()?.split_whitespace().collect::<Vec<_>>());
        let (relocs, runs) = (words()?, words()?);
        let (n, relocs) = relocs.split_first()?;
        let relocs = relocs.chunks_exact(4).map(|r| Some((r[0].parse().ok()?, *KINDS.get(r[1].parse::<usize>().ok()?)?, r[3].to_string(), r[2].parse().ok()?))).collect::<Option<_>>()?;
        let runs = runs.chunks_exact(2).map(|r| Some((r[0].parse().ok()?, r[1].to_string()))).collect::<Option<_>>()?;
        Some(Body { code: parts.next().filter(|c| c.len().to_string() == *n)?.to_vec(), relocs, runs })
    }
}

struct Decl {
    name: String,
    shim: Option<usize>,
}

pub struct Unit {
    isa: OwnedTargetIsa,
    decls: Vec<Decl>,
    names: HashMap<String, FuncId>,
    shims: HashMap<String, usize>,
    bodies: Vec<Option<Body>>,
    ops: Vec<String>,
    keep: Option<std::path::PathBuf>,
}

pub struct Linked {
    addrs: Vec<usize>,
    pub shims: Sites,
    pub runs: Vec<Vec<(usize, u32)>>,
    pub ops: Vec<String>,
}

impl Linked {
    pub fn addr(&self, id: FuncId) -> usize {
        self.addrs[id as usize]
    }
}

impl Unit {
    pub fn new(isa: OwnedTargetIsa, shims: impl IntoIterator<Item = (String, usize)>, keep: Option<std::path::PathBuf>) -> Unit {
        Unit { isa, decls: Vec::new(), names: HashMap::new(), shims: shims.into_iter().collect(), bodies: Vec::new(), ops: Vec::new(), keep }
    }
    /// The file that keeps the body of a function with this text, if this unit keeps bodies.
    fn file(&self, text: &str) -> Option<std::path::PathBuf> {
        let dir = self.keep.as_ref()?;
        let key = (text, std::env::current_exe().and_then(std::fs::metadata).and_then(|m| m.modified()).ok());
        Some(dir.join(format!("{:016x}", std::hash::BuildHasher::hash_one(&std::hash::BuildHasherDefault::<std::hash::DefaultHasher>::default(), key))))
    }
    /// Takes the body kept for function ID, if one was compiled before; else its function is still to be built, and kept in FILE.
    pub fn kept(&mut self, id: FuncId, text: &str) -> Option<Built> {
        let file = self.file(text);
        self.bodies[id as usize] = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| Body::read(&b));
        self.bodies[id as usize].is_none().then_some(Built { id, func: Function::new(), file })
    }
    pub fn op_id(&mut self, name: &str) -> u32 { self.ops.iter().position(|n| n == name).unwrap_or_else(|| { self.ops.push(name.to_string()); self.ops.len() - 1 }) as u32 }

    pub fn target_config(&self) -> cranelift_codegen::isa::TargetFrontendConfig {
        self.isa.frontend_config()
    }

    pub fn make_signature(&self) -> Signature {
        Signature::new(self.isa.default_call_conv())
    }

    pub fn declare(&mut self, name: &str) -> FuncId {
        if let Some(&id) = self.names.get(name) {
            return id;
        }
        self.insert(name, Decl { name: name.to_string(), shim: None })
    }

    pub fn callee(&mut self, name: &str) -> FuncId {
        if let Some(&id) = self.names.get(name) {
            return id;
        }
        let shim = self.shims.get(name).copied();
        self.insert(name, Decl { name: name.to_string(), shim })
    }

    fn insert(&mut self, name: &str, decl: Decl) -> FuncId {
        let id = self.decls.len() as FuncId;
        self.decls.push(decl);
        self.bodies.push(None);
        self.names.insert(name.to_string(), id);
        id
    }

    pub fn colocated(&self, id: FuncId) -> bool { self.decls[id as usize].shim.is_none() }

    pub fn define_all(&mut self, funcs: Vec<Built>) -> Result<(), String> {
        let n = if self.keep.is_some() { std::thread::available_parallelism().map_or(1, |n| n.get()) } else { 1 };
        let chunk = funcs.len().div_ceil(n).max(1);
        let isa = &*self.isa;
        let names: Vec<String> = self.decls.iter().map(|d| d.name.clone()).collect();
        let (names, ops) = (&names, &self.ops);
        let bodies: Vec<Vec<(FuncId, Body)>> = std::thread::scope(|s| {
            let parts: Vec<_> = funcs.chunks(chunk).map(|part| s.spawn(move || compile_part(isa, part, names, ops))).collect();
            parts.into_iter().map(|p| p.join().map_err(|_| "clif: a compile thread panicked".to_string())?).collect::<Result<_, String>>()
        })?;
        for (id, body) in bodies.into_iter().flatten() {
            self.bodies[id as usize] = Some(body);
        }
        Ok(())
    }

    pub fn link(mut self, mem: &mut Arena, data: &HashMap<String, usize>) -> Result<Linked, String> {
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
        let addrs: Vec<usize> = self.decls.iter().enumerate().map(|(i, d)| d.shim.or_else(|| self.bodies[i].as_ref().map(|_| base + offs[i])).or_else(|| data.get(&d.name).copied()).unwrap_or(0)).collect();
        let runs: Vec<Vec<(usize, String)>> = self.bodies.iter().enumerate().map(|(i, b)| b.iter().flat_map(|b| &b.runs).map(|(at, op)| (base + offs[i] + *at as usize, op.clone())).collect()).collect();
        let runs = runs.into_iter().map(|r| r.into_iter().map(|(at, op)| (at, self.op_id(&op))).collect()).collect();
        let shims = writing(|| self.place(base, &offs, &addrs, data))?;
        flush_icache(base, size);
        Ok(Linked { addrs, shims, runs, ops: self.ops })
    }

    fn place(&self, base: usize, offs: &[usize], addrs: &[usize], data: &HashMap<String, usize>) -> Result<Sites, String> {
        let mut shims = Sites::new();
        for (i, b) in self.bodies.iter().enumerate() {
            let Some(b) = b else { continue };
            let at = base + offs[i];
            unsafe { std::ptr::copy_nonoverlapping(b.code.as_ptr(), at as *mut u8, b.code.len()) };
            for (offset, kind, name, addend) in &b.relocs {
                let (site, kind, addend) = (at + *offset as usize, *kind, *addend);
                let (base_addr, shim) = match self.names.get(name) {
                    Some(&f) => (addrs[f as usize], self.decls[f as usize].shim.is_some()),
                    None => self.shims.get(name).map_or_else(|| (data.get(name).copied().unwrap_or(0), false), |&a| (a, true)),
                };
                if shim {
                    if kind != Reloc::Abs8 {
                        return Err(format!("{name}: a shim call by {kind:?}, not an absolute address"));
                    }
                    shims.push((site, name.clone()));
                }
                if base_addr == 0 { return Err(format!("no address for {name}")) }
                let what = (base_addr as i64 + addend) as isize;
                apply(kind, site, what).map_err(|e| format!("relocation {kind:?} at {site:#x}: {e}"))?;
            }
        }
        Ok(shims)
    }
}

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
            let inst = unsafe { (site as *const u32).read_unaligned() };
            (inst | ((diff as u32) & ((1 << 26) - 1))).to_le_bytes().to_vec()
        }
        other => return Err(format!("unsupported relocation {other:?}")),
    };
    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), site as *mut u8, bytes.len()) };
    Ok(())
}
