//! What a run of an image uses, to be put side by side. The heap is closed to the run: a use of it stops in a handler that notes the word and opens the page for
//! one instruction, after which the page is closed again. A function starts with a stop: the handler notes it and puts its first byte back.
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use super::pages::PAGE;

type Handler = extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void);

/// The notes: a bit for each word of a heap of 4 GB, then the places of the functions called.
pub const CALLS: usize = 1 << 26;
pub const NOTES: usize = CALLS + (1 << 22);
/// An instruction uses few pages at once.
const FEW: usize = 8;
const STEP: i64 = 0x100;
const STOP: u8 = 0xcc;

static NOTED: AtomicUsize = AtomicUsize::new(0);
static AT: AtomicUsize = AtomicUsize::new(0);
static LEN: AtomicUsize = AtomicUsize::new(0);
static OPEN: [AtomicUsize; FEW] = [const { AtomicUsize::new(0) }; FEW];
static ELSE: AtomicUsize = AtomicUsize::new(0);

static CALLED: AtomicUsize = AtomicUsize::new(0);
/// Where the functions start, in order, with the first byte of each.
static ENTRIES: std::sync::OnceLock<Vec<(usize, u8)>> = std::sync::OnceLock::new();
static PLACES: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();

/// What the program that this process runs next uses is to be noted at NOTES; its functions start at PLACES, which are in order.
pub fn note_at(notes: usize, places: Vec<usize>) {
    NOTED.store(notes, Relaxed);
    let _ = PLACES.set(places);
}

pub fn noting() -> bool { NOTED.load(Relaxed) != 0 }

fn note(a: usize) -> bool {
    let i = a.wrapping_sub(AT.load(Relaxed));
    if i >= LEN.load(Relaxed) { return false }
    unsafe { *((NOTED.load(Relaxed) + i / 64) as *mut u8) |= 1 << (i / 8 % 8) }
    true
}

fn allow(at: usize, len: usize, prot: libc::c_int) { unsafe { libc::mprotect(at as *mut _, len, prot) }; }

unsafe fn stepping(context: *mut libc::c_void, on: bool) {
    let flags = unsafe { &mut (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs[libc::REG_EFL as usize] };
    if on { *flags |= STEP } else { *flags &= !STEP }
}

extern "C" fn used(signal: libc::c_int, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
    let a = unsafe { (*info).si_addr() } as usize;
    if !note(a) { return unsafe { std::mem::transmute::<usize, Handler>(ELSE.load(Relaxed)) }(signal, info, context) }
    let page = a & !(PAGE - 1);
    allow(page, PAGE, libc::PROT_READ | libc::PROT_WRITE);
    if let Some(free) = OPEN.iter().find(|p| p.load(Relaxed) == 0) { free.store(page, Relaxed) }
    unsafe { stepping(context, true) };
}

extern "C" fn stepped(_: libc::c_int, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
    const BY_STEP: libc::c_int = 2;
    if unsafe { (*info).si_code } != BY_STEP { return unsafe { called(context) } }
    for p in &OPEN { let page = p.swap(0, Relaxed); if page != 0 { allow(page, PAGE, libc::PROT_NONE) } }
    unsafe { stepping(context, false) };
}

/// The run stopped behind the first byte of a function: that byte is put back and runs next.
unsafe fn called(context: *mut libc::c_void) {
    let at = unsafe { &mut (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs[libc::REG_RIP as usize] };
    *at -= 1;
    let entry = *at as usize;
    let Some(&(_, byte)) = ENTRIES.get().and_then(|e| e.binary_search_by_key(&entry, |e| e.0).ok().map(|i| &e[i])) else { unsafe { libc::abort() } };
    unsafe {
        *(entry as *mut u8) = byte;
        *((NOTED.load(Relaxed) + CALLS) as *mut usize).add(CALLED.fetch_add(1, Relaxed)) = entry;
    }
}

/// Closes the heap of LEN bytes at AT and puts a stop at the start of each function in CODE, a place and a length. Every other fault goes to OTHERS.
pub fn watch(at: usize, len: usize, code: (usize, usize), others: Handler) {
    for (to, v) in [(&AT, at), (&LEN, len), (&ELSE, others as *const () as usize)] { to.store(v, Relaxed) }
    for (signal, handler) in [(libc::SIGSEGV, used as Handler), (libc::SIGTRAP, stepped as Handler)] {
        unsafe {
            let mut sa: libc::sigaction = std::mem::zeroed();
            sa.sa_sigaction = handler as *const () as usize;
            sa.sa_flags = libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_NODEFER;
            libc::sigaction(signal, &sa, std::ptr::null_mut());
        }
    }
    allow(code.0, code.1.next_multiple_of(PAGE), libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC);
    let byte = |&p: &usize| (p, unsafe { std::mem::replace(&mut *(p as *mut u8), STOP) });
    let _ = ENTRIES.set(PLACES.get().map_or_else(Vec::new, |p| p.iter().map(byte).collect()));
    allow(at, len, libc::PROT_NONE);
}

/// Lets the system use the heap, whose own uses stop in no handler: PLACES are those it is given.
pub fn by_system<T>(places: impl IntoIterator<Item = usize>, call: impl FnOnce() -> T) -> T {
    let (at, len) = (AT.load(Relaxed), LEN.load(Relaxed));
    if len == 0 { return call() }
    for a in places { note(a); }
    allow(at, len, libc::PROT_READ | libc::PROT_WRITE);
    let made = call();
    allow(at, len, libc::PROT_NONE);
    made
}
