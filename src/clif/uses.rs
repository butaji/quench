//! What a run of an image uses, to be put side by side. The heap and the literals are closed to the run: a use of them stops in a handler that notes the word and opens the page for
//! one instruction, after which the page is closed again, until its uses tell nothing new for a while. A function starts with a stop: the handler notes it and puts its first byte back.
//! A system call stops too (Linux's user dispatch), notes what it is given and is made again with all pages open if it met a closed one. The program that runs has no part in any of it.
use std::sync::atomic::{AtomicBool, AtomicU16, AtomicUsize, Ordering::Relaxed};

use super::pages::PAGE;

type Handler = extern "C" fn(libc::c_int, *mut libc::siginfo_t, *mut libc::c_void);

/// The notes: a bit for each word of a heap of nearly 4 GB, the same for the literals, 64 MB, then the places of the functions called.
pub const LITERALS: usize = CALLS - (1 << 20);
pub const CALLS: usize = 1 << 26;
pub const NOTES: usize = CALLS + (1 << 22);
/// An instruction uses few pages at once.
const FEW: usize = 8;
/// Uses of a page in a row that tell nothing new, after which it stays open.
const CALM: u16 = 32;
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
    for p in [a, b, c, d, e, f] { let _ = note(p); }
    if n == libc::SYS_write { for i in (0..c).step_by(8) { let _ = note(b + i); } }
    let ask = || unsafe { ql_gate(n, a, b, c, d, e, f) };
    let mut said = ask();
    if said == -i64::from(libc::EFAULT) {
        allow_all(libc::PROT_READ | libc::PROT_WRITE);
        said = ask();
        allow_all(libc::PROT_NONE);
    }
    regs[libc::REG_RAX as usize] = said;
}

static NOTED: AtomicUsize = AtomicUsize::new(0);
/// Where the heap and the literals are and how many bytes they have.
static CLOSED: [[AtomicUsize; 2]; 2] = [const { [const { AtomicUsize::new(0) }; 2] }; 2];
static OPEN: [AtomicUsize; FEW] = [const { AtomicUsize::new(0) }; FEW];
static ELSE: AtomicUsize = AtomicUsize::new(0);

/// Where the program's code is and how many bytes it has.
static CODE: [AtomicUsize; 2] = [const { AtomicUsize::new(0) }; 2];
/// How long an instruction is that used a closed page: 16 times its place, and its length. A step tells it once, because a step leaves a virtual machine and a stop does not.
static LENGTHS: [AtomicUsize; 1 << 16] = [const { AtomicUsize::new(0) }; 1 << 16];
/// The instruction that is stepped over, the place behind it where the run stops, and the byte that belongs there.
static AT: AtomicUsize = AtomicUsize::new(0);
static BEHIND: AtomicUsize = AtomicUsize::new(0);
static KEPT: AtomicUsize = AtomicUsize::new(0);

static CALLED: AtomicUsize = AtomicUsize::new(0);
/// Where the functions start, in order, with the first byte of each.
static ENTRIES: std::sync::OnceLock<Vec<(usize, u8)>> = std::sync::OnceLock::new();
static PLACES: std::sync::OnceLock<Vec<usize>> = std::sync::OnceLock::new();

/// What the program that this process runs next uses is to be noted at NOTES; its functions start at PLACES, which are in order.
pub fn note_at(notes: usize, places: Vec<usize>) {
    NOTED.store(notes, Relaxed);
    let _ = PLACES.set(places);
}

/// Notes the word at A if it is in a closed place, and tells whether that is news.
fn note(a: usize) -> Option<bool> {
    let Some((i, notes)) = CLOSED.iter().zip([0, LITERALS]).map(|([at, len], notes)| (a.wrapping_sub(at.load(Relaxed)), len.load(Relaxed), notes)).find(|(i, len, _)| i < len).map(|(i, _, notes)| (i, notes)) else { return None };
    let (byte, bit) = (unsafe { &mut *((NOTED.load(Relaxed) + notes + i / 64) as *mut u8) }, 1 << (i / 8 % 8));
    let news = *byte & bit == 0;
    *byte |= bit;
    Some(news)
}

fn allow_all(prot: libc::c_int) { for [at, len] in &CLOSED { allow(at.load(Relaxed), len.load(Relaxed), prot) } }

fn allow(at: usize, len: usize, prot: libc::c_int) { unsafe { ql_gate(libc::SYS_mprotect, at, len, prot as usize, 0, 0, 0) }; }

fn length_at(at: usize) -> &'static AtomicUsize { &LENGTHS[(at ^ at >> 16) % LENGTHS.len()] }

/// Lets the instruction that stopped run, and stops behind it.
unsafe fn step(context: *mut libc::c_void) {
    let regs = unsafe { &mut (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs };
    let at = regs[libc::REG_RIP as usize] as usize;
    let known = length_at(at).load(Relaxed);
    if known >> 4 != at || at.wrapping_sub(CODE[0].load(Relaxed)) >= CODE[1].load(Relaxed) {
        AT.store(at, Relaxed);
        return regs[libc::REG_EFL as usize] |= STEP;
    }
    let behind = at + (known & 15);
    if BEHIND.swap(behind, Relaxed) != behind { KEPT.store(unsafe { std::mem::replace(&mut *(behind as *mut u8), STOP) }.into(), Relaxed) }
}

extern "C" fn used(signal: libc::c_int, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
    let a = unsafe { (*info).si_addr() } as usize;
    let Some(news) = note(a) else { return unsafe { std::mem::transmute::<usize, Handler>(ELSE.load(Relaxed)) }(signal, info, context) };
    if !STOPS.load(Relaxed) { stop_calls(true) }
    let page = a & !(PAGE - 1);
    allow(page, PAGE, libc::PROT_READ | libc::PROT_WRITE);
    let times = &TIMES[page / PAGE % TIMES.len()];
    if news { times.store(0, Relaxed) } else if times.fetch_add(1, Relaxed) >= CALM { return }
    if let Some(free) = OPEN.iter().find(|p| p.load(Relaxed) == 0) { free.store(page, Relaxed) }
    unsafe { step(context) };
}

extern "C" fn stepped(_: libc::c_int, info: *mut libc::siginfo_t, context: *mut libc::c_void) {
    const BY_STEP: libc::c_int = 2;
    let regs = unsafe { &mut (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs };
    let now = regs[libc::REG_RIP as usize] as usize;
    if unsafe { (*info).si_code } == BY_STEP {
        let at = AT.load(Relaxed);
        if (1..16).contains(&now.wrapping_sub(at)) { length_at(at).store(at << 4 | (now - at), Relaxed) }
        regs[libc::REG_EFL as usize] &= !STEP;
    } else if now - 1 == BEHIND.load(Relaxed) {
        BEHIND.store(0, Relaxed);
        unsafe { *((now - 1) as *mut u8) = KEPT.load(Relaxed) as u8 };
        regs[libc::REG_RIP as usize] -= 1;
    } else {
        return unsafe { called(context) };
    }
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
    CODE[0].store(code.0, Relaxed);
    CODE[1].store(code.1, Relaxed);
    for (signal, handler) in [(libc::SIGSEGV, used as Handler), (libc::SIGTRAP, stepped as Handler), (libc::SIGSYS, asked as Handler)] {
        const SA_RESTORER: libc::c_int = 0x0400_0000;
        // As the system has it: the handler, the flags, what a handler returns to and the signals held back.
        let action = [handler as *const () as usize, (libc::SA_SIGINFO | libc::SA_ONSTACK | libc::SA_NODEFER | SA_RESTORER) as usize, ql_restore as *const () as usize, 0];
        unsafe { ql_gate(libc::SYS_rt_sigaction, signal as usize, action.as_ptr() as usize, 0, 8, 0, 0) };
    }
    allow(code.0, code.1.next_multiple_of(PAGE), libc::PROT_READ | libc::PROT_WRITE | libc::PROT_EXEC);
    let byte = |&p: &usize| (p, unsafe { std::mem::replace(&mut *(p as *mut u8), STOP) });
    let _ = ENTRIES.set(PLACES.get().map_or_else(Vec::new, |p| p.iter().map(byte).collect()));
    allow_all(libc::PROT_NONE);
    stop_calls(true);
}
