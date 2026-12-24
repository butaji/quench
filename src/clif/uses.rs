//! What a run of an image uses, to be put side by side. The heap and the literals are closed to the run: a use of them stops in a handler that notes the word and opens the page for
//! one instruction, after which the page is closed again, until it was used so often that what is still unseen in it is rare. A function starts with a stop: the handler notes it and puts its first byte back.
use std::sync::atomic::{AtomicU16, AtomicUsize, Ordering::Relaxed};

use super::pages::PAGE;

type Handler = extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void);

/// The notes: a bit for each word of a heap of nearly 4 GB, the same for the literals, 64 MB, then the places of the functions called.
pub const LITERALS: usize = CALLS - (1 << 20);
pub const CALLS: usize = 1 << 26;
pub const NOTES: usize = CALLS + (1 << 22);
/// An instruction uses few pages at once.
const FEW: usize = 8;
/// Uses of a page after which it stays open.
const OFTEN: u16 = 2048;
static TIMES: [AtomicU16; 1 << 16] = [const { AtomicU16::new(0) }; 1 << 16];
const STEP: i64 = 0x100;
const STOP: u8 = 0xcc;

static NOTED: AtomicUsize = AtomicUsize::new(0);
/// Where the heap and the literals are and how many bytes they have.
static CLOSED: [[AtomicUsize; 2]; 2] = [const { [const { AtomicUsize::new(0) }; 2] }; 2];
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
    let Some((i, notes)) = CLOSED.iter().zip([0, LITERALS]).map(|([at, len], notes)| (a.wrapping_sub(at.load(Relaxed)), len.load(Relaxed), notes)).find(|(i, len, _)| i < len).map(|(i, _, notes)| (i, notes)) else { return false };
    unsafe { *((NOTED.load(Relaxed) + notes + i / 64) as *mut u8) |= 1 << (i / 8 % 8) }
    true
}

fn allow_all(prot: libc::c_int) { for [at, len] in &CLOSED { allow(at.load(Relaxed), len.load(Relaxed), prot) } }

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
    let times = &TIMES[page / PAGE % TIMES.len()];
    if times.load(Relaxed) == OFTEN { return }
    times.fetch_add(1, Relaxed);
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

/// Closes the heap and the literals, each a place and a length, and puts a stop at the start of each function in CODE, another. Every other fault goes to OTHERS.
pub fn watch(closed: [(usize, usize); 2], code: (usize, usize), others: Handler) {
    for ([to, bytes], (at, len)) in CLOSED.iter().zip(closed) { to.store(at, Relaxed); bytes.store(len, Relaxed); }
    ELSE.store(others as *const () as usize, Relaxed);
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
    allow_all(libc::PROT_NONE);
}

/// Lets the system use the heap and the literals, whose own uses stop in no handler: PLACES are those it is given.
pub fn by_system<T>(places: impl IntoIterator<Item = usize>, call: impl FnOnce() -> T) -> T {
    if CLOSED[0][1].load(Relaxed) == 0 { return call() }
    for a in places { note(a); }
    allow_all(libc::PROT_READ | libc::PROT_WRITE);
    let made = call();
    allow_all(libc::PROT_NONE);
    made
}
