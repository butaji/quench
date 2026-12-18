//! Dev-time handler override (feature `clif`): the op handlers `dev-clif` compiled from the Blocks
//! on disk replace the release ones, op by op; an op it does not handle keeps its release handler.
//! A compiled handler runs in Cranelift's tail convention, the release ones in `rust-preserve-none`;
//! two gates of a few instructions adapt the registers between them (`vm`, `pc`, `base` in r12,
//! r13, r14 for the release handlers).

use std::sync::atomic::{AtomicUsize, Ordering};

use dev_clif::{Field, Host, HostShim, Layout};

use super::code::{A_BYTE, B_HALF, C_HALF, HEAD, SITE, SITE_WORDS, words};
use super::frame::Ci;
use super::ops::shims;
use super::run::Status;
use super::wire::{Shape, Shim};
use super::Vm;
use crate::op::{COUNT, NAMES, Op};

/// The word a cell of each op starts with when the op is compiled (0: the release handler).
static TABLE: [AtomicUsize; COUNT] = [const { AtomicUsize::new(0) }; COUNT];

/// The compiled body of each op, by opcode: where `ql_gate_in` continues.
#[unsafe(no_mangle)]
static mut QL_BODIES: [usize; COUNT] = [0; COUNT];

unsafe extern "C" {
    fn ql_gate_in();
    fn ql_gate_out();
}

// Into a compiled handler from a release one: its op is the cell's instruction byte, its body the
// table's entry, and its arguments move from the release convention to the tail convention.
// Out of one into a release handler (rcx: where): the reverse move, then the jump.
std::arch::global_asm!(
    ".text",
    ".globl ql_gate_in",
    "ql_gate_in:",
    "movzx eax, byte ptr [r13 + {ins}]",
    "mov rdi, r12",
    "mov rsi, r13",
    "mov rdx, r14",
    "lea rcx, [rip + {bodies}]",
    "jmp qword ptr [rcx + rax * 8]",
    ".globl ql_gate_out",
    "ql_gate_out:",
    "mov r12, rdi",
    "mov r13, rsi",
    "mov r14, rdx",
    "jmp rcx",
    ins = const super::code::INS_BYTE,
    bodies = sym QL_BODIES,
);

/// The handler word of `op`'s cell: the compiled one's gate, else `release`.
pub fn handler_word(op: usize, release: usize) -> usize {
    match TABLE[op].load(Ordering::Relaxed) {
        0 => release,
        gate => gate,
    }
}

fn field(offset: usize, bytes: u8) -> Field {
    Field { offset: offset as i32, bytes }
}

fn host() -> Host {
    let shim = |s: Shim| HostShim { name: s.name, addr: s.addr, nargs: s.nargs, coded: s.shape == Shape::Coded };
    let half = size_of::<u16>();
    Host {
        ops: NAMES.iter().enumerate().map(|(i, n)| (*n, words(Op::from_u8(i as u8).expect("an op")))).collect(),
        shims: shims::table().into_iter().map(shim).collect(),
        consts: shims::consts(),
        layout: Layout {
            head: HEAD,
            site: SITE,
            site_words: SITE_WORDS,
            a: field(A_BYTE, 1),
            b: field(B_HALF * half, half as u8),
            c: field(C_HALF * half, half as u8),
            vm_ci: std::mem::offset_of!(Vm, ci) as i32,
            ci_pc: std::mem::offset_of!(Ci, pc) as i32,
        },
        gate: ql_gate_out as *const () as usize,
        done: Status::Done as i64,
        error: Status::Error as i64,
    }
}

/// What a compile did: the ops now running compiled, and those left to the release handlers.
pub struct Report {
    pub compiled: Vec<&'static str>,
    pub skipped: Vec<(String, String)>,
}

/// Compiles the Blocks in `sources` and installs their handlers. Call before the first `Vm::new`:
/// cells translated earlier keep the handlers they got.
pub fn install(sources: &[Vec<u8>]) -> Result<Report, String> {
    let image = dev_clif::compile(&host(), sources)?;
    let mut compiled = Vec::new();
    for &(op, body) in &image.compiled.bodies {
        // SAFETY: single-threaded install before any handler runs.
        unsafe { (&raw mut QL_BODIES).cast::<usize>().add(op).write(body) };
        TABLE[op].store(ql_gate_in as *const () as usize, Ordering::Relaxed);
        compiled.push(NAMES[op]);
    }
    let skipped = image.compiled.skipped.clone();
    std::mem::forget(image);
    Ok(Report { compiled, skipped })
}
