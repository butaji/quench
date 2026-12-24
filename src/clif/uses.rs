//! What a run of an image uses, to be put side by side. The heap and the literals are closed to the run: a use of them stops in a handler that notes the word and opens the page for
//! one instruction, after which the page is closed again (a step the first time an instruction of the image stops there, which tells where it ends, and from then on a stop put behind it, because a step costs a virtual machine 20 times a stop), until it was used so often that what is still unseen in it is rare. A function starts with a stop: the handler notes it and puts its first byte back.
//! A system call stops too (Linux's user dispatch) and is made with all pages open, because the system reads no closed one. The program that runs has no part in any of it.
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicU8, AtomicUsize, Ordering::Relaxed};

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

// The only code whose system calls do not stop.
core::arch::global_asm!(".pushsection .text.ql_gate,\"ax\",@progbits", ".globl ql_gate", "ql_gate:", "mov rax, rdi", "mov rdi, rsi", "mov rsi, rdx", "mov rdx, rcx", "mov r10, r8", "mov r8, r9", "mov r9, [rsp + 8]", "syscall", "ret",
    ".globl ql_restore", "ql_restore:", "mov eax, 15", "syscall", ".globl ql_gate_end", "ql_gate_end:", "ud2", ".popsection");
unsafe extern "C" {
    /// The system call N with the arguments behind it: its result, or -errno.
    fn ql_gate(n: i64, a: usize, b: usize, c: usize, d: usize, e: usize, f: usize) -> i64;
    fn ql_restore();
    fn ql_gate_end();
}
/// Calls that do not come back to where they were made, or do so twice: they are made again while none stops.
const PLAIN: [i64; 4] = [libc::SYS_rt_sigreturn, libc::SYS_clone, libc::SYS_clone3, libc::SYS_vfork];
static STOPS: AtomicBool = AtomicBool::new(false);

fn stop_calls(on: bool) {
    const PR_SET_SYSCALL_USER_DISPATCH: usize = 59;
    let gate = ql_gate as *const () as usize;
    let (at, len) = if on { (gate, ql_gate_end as *const () as usize + 1 - gate) } else { (0, 0) };
    let made = unsafe { ql_gate(libc::SYS_prctl, PR_SET_SYSCALL_USER_DISPATCH, on.into(), at, len, 0, 0) };
    STOPS.store(on && made == 0, Relaxed);
}

extern "C" fn asked(_: libc::c_int, _: *mut libc::siginfo_t, context: *mut libc::c_void) {
    let regs = unsafe { &mut (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs };
    let n = regs[libc::REG_RAX as usize];
    if PLAIN.contains(&n) {
        const SYSCALL: i64 = 2;
        regs[libc::REG_RIP as usize] -= SYSCALL;
        return stop_calls(false);
    }
    let [a, b, c, d, e, f] = [libc::REG_RDI, libc::REG_RSI, libc::REG_RDX, libc::REG_R10, libc::REG_R8, libc::REG_R9].map(|r| regs[r as usize] as usize);
    for p in [a, b, c, d, e, f] { note(p); }
    if n == libc::SYS_write { for i in (0..c).step_by(8) { note(b + i); } }
    allow_all(libc::PROT_READ | libc::PROT_WRITE);
    regs[libc::REG_RAX as usize] = unsafe { ql_gate(n, a, b, c, d, e, f) };
    allow_all(libc::PROT_NONE);
}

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

fn note(a: usize) -> bool {
    let Some((i, notes)) = CLOSED.iter().zip([0, LITERALS]).map(|([at, len], notes)| (a.wrapping_sub(at.load(Relaxed)), len.load(Relaxed), notes)).find(|(i, len, _)| i < len).map(|(i, _, notes)| (i, notes)) else { return false };
    unsafe { *((NOTED.load(Relaxed) + notes + i / 64) as *mut u8) |= 1 << (i / 8 % 8) }
    true
}

fn allow_all(prot: libc::c_int) { for [at, len] in &CLOSED { allow(at.load(Relaxed), len.load(Relaxed), prot) } }

fn allow(at: usize, len: usize, prot: libc::c_int) { unsafe { ql_gate(libc::SYS_mprotect, at, len, prot as usize, 0, 0, 0) }; }

/// The image's code, how long each instruction that was stepped over is, by its first byte, and the stop put behind one: its place and the byte that was there.
static CODE: std::sync::OnceLock<(usize, Vec<AtomicU8>)> = std::sync::OnceLock::new();
static BEHIND: (AtomicUsize, AtomicU8) = (AtomicUsize::new(0), AtomicU8::new(0));
static STEPPED: AtomicUsize = AtomicUsize::new(0);
const LONGEST: usize = 15;

fn length(at: usize) -> Option<&'static AtomicU8> { CODE.get().and_then(|(from, lens)| lens.get(at.wrapping_sub(*from))) }

/// Lets the instruction at AT run and stops behind it.
unsafe fn one(at: usize, context: *mut libc::c_void) {
    if BEHIND.0.load(Relaxed) != 0 { return }
    match length(at).map_or(0, |l| l.load(Relaxed)) {
        0 => { STEPPED.store(at, Relaxed); unsafe { stepping(context, true) } }
        n => { let next = at + n as usize; BEHIND.0.store(next, Relaxed); BEHIND.1.store(unsafe { std::mem::replace(&mut *(next as *mut u8), STOP) }, Relaxed) }
    }
}

unsafe fn stepping(context: *mut libc::c_void, on: bool) {
    let flags = unsafe { &mut (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs[libc::REG_EFL as usize] };
    if on { *flags |= STEP } else { *flags &= !STEP }
}

extern "C" fn used(signal: libc::c_int, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
    let a = unsafe { (*info).si_addr() } as usize;
    if !note(a) { return unsafe { std::mem::transmute::<usize, Handler>(ELSE.load(Relaxed)) }(signal, info, context) }
    if !STOPS.load(Relaxed) { stop_calls(true) }
    let page = a & !(PAGE - 1);
    allow(page, PAGE, libc::PROT_READ | libc::PROT_WRITE);
    let times = &TIMES[page / PAGE % TIMES.len()];
    if times.load(Relaxed) == OFTEN { return }
    times.fetch_add(1, Relaxed);
    if let Some(free) = OPEN.iter().find(|p| p.load(Relaxed) == 0) { free.store(page, Relaxed) }
    unsafe { one((*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs[libc::REG_RIP as usize] as usize, context) };
}

extern "C" fn stepped(_: libc::c_int, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
    const BY_STEP: libc::c_int = 2;
    let at = unsafe { &mut (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs[libc::REG_RIP as usize] };
    if unsafe { (*info).si_code } == BY_STEP {
        let from = STEPPED.load(Relaxed);
        if let (Some(l), n @ 1..=LONGEST) = (length(from), (*at as usize).wrapping_sub(from)) { l.store(n as u8, Relaxed) }
        unsafe { stepping(context, false) }
    } else if *at as usize - 1 == BEHIND.0.load(Relaxed) {
        *at -= 1;
        unsafe { *(*at as *mut u8) = BEHIND.1.load(Relaxed) }
        BEHIND.0.store(0, Relaxed);
    } else { return unsafe { called(context) } }
    for p in &OPEN { let page = p.swap(0, Relaxed); if page != 0 { allow(page, PAGE, libc::PROT_NONE) } }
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
    for (signal, handler) in [(libc::SIGSEGV, used as Handler), (libc::SIGTRAP, stepped as Handler), (libc::SIGSYS, asked as Handler)] {
        const SA_RESTORER: libc::c_int = 0x0400_0000;
        // As the system has it: the handler, the flags, what a handler returns to and the signals held back.
        let action = [handler as *const () as usize, (libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_NODEFER | SA_RESTORER) as usize, ql_restore as *const () as usize, 0];
        unsafe { ql_gate(libc::SYS_rt_sigaction, signal as usize, action.as_ptr() as usize, 0, 8, 0, 0) };
    }
    allow(code.0, code.1.next_multiple_of(PAGE), libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC);
    let _ = CODE.set((code.0, (0..code.1).map(|_| AtomicU8::new(0)).collect()));
    let byte = |&p: &usize| (p, unsafe { std::mem::replace(&mut *(p as *mut u8), STOP) });
    let _ = ENTRIES.set(PLACES.get().map_or_else(Vec::new, |p| p.iter().map(byte).collect()));
    allow_all(libc::PROT_NONE);
    stop_calls(true);
}
