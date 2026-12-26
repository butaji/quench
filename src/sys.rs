use std::cell::RefCell;

use crate::mem::{self, Fault, K_PAIR, Mem, W};
use crate::kernel::{items, show as text, write};

thread_local! { static ARGS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) }; }

pub fn set_args(args: Vec<String>) { ARGS.set(args) }

/// %sys-parse reads straight into the heap; a form takes at most 6 words per byte of text.
pub fn parse(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let src = bytes(m, a[0]);
    m.reserve((6 * src.len() as u64 + 8) * mem::WORD)?;
    crate::read::read_into(m, true, &src)?.into_iter().rev().try_fold(W::NIL, |d, x| cons(m, x, d))
}

fn cons(m: &Mem, a: W, d: W) -> Result<W, Fault> { let w = m.alloc(K_PAIR, 2)?; mem::set(w, mem::PAIR_CAR, a); mem::set(w, mem::PAIR_CDR, d); Ok(w) }

fn strs(m: &Mem, xs: &[String]) -> Result<W, Fault> {
    m.reserve(xs.iter().map(|x| mem::str_words(x.len()) as u64 + 4).sum::<u64>() * mem::WORD)?;
    xs.iter().rev().try_fold(W::NIL, |rest, x| cons(m, m.alloc_str(x.as_bytes())?, rest))
}

pub fn bytes(m: &Mem, w: W) -> std::borrow::Cow<'static, [u8]> { if m.is(w, mem::K_STR) { mem::str_bytes(w).into() } else { text(w).into_bytes().into() } }

pub fn arg(a: &[W], i: usize) -> String { text(a[i]) }

pub fn args(m: &Mem, _: &[W]) -> Result<W, Fault> { ARGS.with_borrow(|a| strs(m, a)) }

pub fn show(m: &Mem, a: &[W]) -> Result<W, Fault> { m.alloc_text(write(a[0]).into_bytes()) }

/// A word as the kernel takes it: an int, the bytes of a string, (STR . OFFSET) into them, or a list as an array that ends in 0.
fn raw(m: &Mem, w: W, held: &mut Vec<Vec<i64>>) -> i64 {
    if let Some(i) = m.int(w) { return i }
    if m.is(w, mem::K_STR) { return mem::slot_ptr(w, mem::STR_BYTES) as i64 }
    if m.is(w, K_PAIR) && let Some(at) = m.int(mem::get(w, mem::PAIR_CDR)) { return raw(m, mem::get(w, mem::PAIR_CAR), held) + at }
    let words: Vec<i64> = items(w).into_iter().map(|x| raw(m, x, held)).chain([0]).collect();
    held.push(words);
    held[held.len() - 1].as_ptr() as i64
}

/// The system call A[0] (what it gives, or -errno), or the C function at the address A[0]. Call -2 starts the program A[1] = (FILE ARGV), found on the path, and gives its number. Call -1 gives the address of the function a name stands for, 0 for none: only a dynamic program has any.
pub fn call(m: &Mem, a: &[W]) -> Result<W, Fault> {
    let (mut held, mut v, n) = (Vec::new(), [0i64; 10], m.int(a[0]).ok_or("%sys-call: the number is an int")?);
    for (to, w) in v.iter_mut().zip(items(a[1])) { *to = raw(m, w, &mut held) }
    let [p, q, r, s, t, u, _w, _x, _y, _z] = v;
    m.mk_int(match n {
        -2 => unsafe { start(p as *const libc::c_char, q as *const *mut libc::c_char) },
        #[cfg(not(target_feature = "crt-static"))]
        -1 => unsafe { libc::dlsym(libc::RTLD_DEFAULT, p as *const libc::c_char) as i64 },
        #[cfg(not(target_feature = "crt-static"))]
        4096.. => unsafe { std::mem::transmute::<usize, extern "C" fn(i64, i64, i64, i64, i64, i64, i64, i64, i64, i64) -> i64>(n as usize)(p, q, r, s, t, u, _w, _x, _y, _z) },
        _ => unsafe { syscall(n, p, q, r, s, t, u) },
    })
}

/// Calls `libc::syscall` across Linux (`c_long`) and macOS/BSD (`c_int`), returning `-errno` on `-1`.
/// 64-bit/pointer Darwin calls must use `dlsym` (`-1`) + C ABI (`>= 4096`) because Darwin's `syscall` returns `c_int`.
unsafe fn syscall(n: i64, p: i64, q: i64, r: i64, s: i64, t: i64, u: i64) -> i64 {
    #[cfg(target_os = "linux")]
    let r = unsafe { libc::syscall(n as libc::c_long, p, q, r, s, t, u) };
    #[cfg(not(target_os = "linux"))]
    let r = i64::from(unsafe { libc::syscall(n as libc::c_int, p, q, r, s, t, u) });
    if r == -1 { -i64::from(std::io::Error::last_os_error().raw_os_error().unwrap_or(0)) } else { r }
}

/// A program Rust starts ignores a closed pipe, and one it starts would inherit that.
unsafe fn start(file: *const libc::c_char, argv: *const *mut libc::c_char) -> i64 {
    unsafe extern "C" { static environ: *const *mut libc::c_char; }
    let mut pid = 0;
    let e = unsafe {
        let was = libc::signal(libc::SIGPIPE, libc::SIG_DFL);
        let e = libc::posix_spawnp(&mut pid, file, std::ptr::null(), std::ptr::null(), argv, environ);
        libc::signal(libc::SIGPIPE, was);
        e
    };
    i64::from(if e == 0 { pid } else { -e })
}
