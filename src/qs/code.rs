use std::io;

#[cfg(target_os = "macos")]
pub const PAGE: usize = 1 << 14;
#[cfg(not(target_os = "macos"))]
pub const PAGE: usize = 1 << 12;
const FUNC_ALIGN: usize = 16;

pub type FuncId = u32;

/// A stub jumps to the host address in its last eight bytes. Code reaches the host through the stubs its unit starts with, so an image has its host addresses in one page.
pub const STUB: usize = 16;
#[cfg(target_arch = "x86_64")]
const JUMP: [u8; 8] = [0xff, 0x25, 2, 0, 0, 0, 0x90, 0x90];
#[cfg(target_arch = "aarch64")]
const JUMP: [u8; 8] = [0x50, 0, 0, 0x58, 0, 2, 0x1f, 0xd6];

pub fn write_stubs(at: usize, hosts: impl Iterator<Item = usize>) {
    writing(|| for (i, host) in hosts.enumerate() { unsafe { ((at + STUB * i) as *mut ([u8; 8], [u8; 8])).write((JUMP, host.to_le_bytes())) } });
}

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

/// Maps `len` bytes at exactly `addr`: of `file` from `offset`, or fresh ones without a file.
fn map(addr: usize, len: usize, prot: libc::c_int, flags: libc::c_int, file: Option<&std::fs::File>, offset: u64) -> io::Result<()> {
    use std::os::unix::io::AsRawFd;
    let p = unsafe { libc::mmap(addr as *mut _, len, prot, flags | if file.is_some() { 0 } else { libc::MAP_ANONYMOUS }, file.map_or(-1, |f| f.as_raw_fd()), offset as libc::off_t) };
    if p != libc::MAP_FAILED && p as usize == addr { return Ok(()) }
    let err = io::Error::last_os_error();
    if p != libc::MAP_FAILED { unsafe { libc::munmap(p, len) }; }
    Err(io::Error::other(format!("cannot map {len} bytes at {addr:#x}: {err}")))
}

/// Maps `len` bytes of `file` from `offset` at `addr`. `replace` maps over an existing mapping.
pub fn map_file(addr: usize, file: &std::fs::File, offset: u64, len: usize, replace: bool) -> io::Result<()> {
    map(addr, len, libc::PROT_READ | libc::PROT_WRITE, libc::MAP_PRIVATE | if replace { libc::MAP_FIXED } else { fixed_flag() }, Some(file), offset)
}

/// A new file that has no name on disk.
pub fn unnamed() -> io::Result<std::fs::File> {
    #[cfg(target_os = "linux")]
    let fd = unsafe { libc::memfd_create(c"code".as_ptr(), libc::MFD_CLOEXEC) };
    #[cfg(not(target_os = "linux"))]
    let fd = unsafe { libc::fileno(libc::tmpfile()) };
    if fd < 0 { Err(io::Error::last_os_error()) } else { Ok(unsafe { std::os::fd::FromRawFd::from_raw_fd(fd) }) }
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
        // Linux images are sealed after relocation; other systems keep their JIT mapping rules.
        let exec = if cfg!(target_os = "linux") { 0 } else { libc::PROT_EXEC };
        map(base, capacity, libc::PROT_READ | libc::PROT_WRITE | exec, libc::MAP_PRIVATE | fixed_flag() | JIT, None, 0)?;
        Ok(Arena { base, cur: base + reserved, end: base + capacity })
    }

    /// Maps `len` bytes of `file` at `offset` as the whole arena. The mapping is private and copy-on-write, so pages that are only read stay clean file pages.
    pub fn file(base: usize, file: &std::fs::File, offset: u64, len: usize) -> io::Result<Arena> {
        let len = len.next_multiple_of(PAGE);
        map_file(base, file, offset, len, false)?;
        Ok(Arena { base, cur: base + len, end: base + len })
    }

    /// An arena wherever the system has room.
    pub fn anywhere(capacity: usize) -> io::Result<Arena> {
        let p = unsafe { libc::mmap(std::ptr::null_mut(), capacity, libc::PROT_READ | libc::PROT_EXEC, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE | JIT, -1, 0) };
        if p == libc::MAP_FAILED { return Err(io::Error::last_os_error()) }
        Ok(Arena { base: p as usize, cur: p as usize, end: p as usize + capacity })
    }

    /// Adds BYTES, code that refers to nothing by distance, and gives its place. Its pages can be written or run, never both.
    pub fn put(&mut self, bytes: &[u8]) -> io::Result<usize> {
        let at = self.alloc(bytes.len())?;
        let (from, to) = (at & !(PAGE - 1), (at + bytes.len()).next_multiple_of(PAGE));
        let allow = |how| if cfg!(target_os = "linux") && unsafe { libc::mprotect(from as *mut _, to - from, libc::PROT_READ | how) } != 0 { Err(io::Error::last_os_error()) } else { Ok(()) };
        allow(libc::PROT_WRITE)?;
        writing(|| unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len()) });
        allow(libc::PROT_EXEC)?;
        flush_icache(at, bytes.len());
        Ok(at)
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
