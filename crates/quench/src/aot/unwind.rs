//! Where a thrown value goes: the handler of the nearest frame whose call site catches it, read off the image's
//! site table, which the build writes from Cranelift's call-site records (`lower::SiteTable`). A function that
//! catches calls through `try_call`, so its call site names its handler; every other frame is passed by its frame
//! record (the saved frame pointer, then the return address), so the path that throws nothing pays nothing.
//! Shared by the support object (`replay_support`) and the process's own residual run (`host`): one definition.

use super::site_layout::{FRAMED, HEADER_BYTES, HEADER_COUNTS, SITE_BYTES, SPAN_BYTES};
use super::thrown_kind;

/// The exit status of a process an uncaught throw ends.
pub(crate) const UNCAUGHT_STATUS: i32 = 1;

/// The names of the errors a residual program builds (`kinds::Val::Failure`), by the class word of the record.
pub(crate) const ERROR_NAMES: [&str; 4] = ["Error", "TypeError", "RangeError", "ReferenceError"];
/// The class word of an Error: Lua's `error` raises one (`Emitter::lua_error`).
pub(crate) const ERROR: usize = 0;
/// The class word of a ReferenceError: a read of a name no binding holds raises one.
pub(crate) const REFERENCE_ERROR: usize = 3;
/// The class word of a TypeError: a null object's field read raises one.
pub(crate) const TYPE_ERROR: usize = 1;
/// The words of an error's record: its class word (`ERROR_NAMES`), its message's bytes and their length.
pub(crate) const ERROR_WORDS: usize = 3;
/// The word of an error's record that holds its message's length.
const MESSAGE_LENGTH_WORD: usize = 2;

/// A function's span: its code's address, its code's bytes (with `FRAMED` where it keeps a frame record, clear for a
/// leaf that runs on its caller's), and the end of its sites, which follow the previous span's
/// (`jit_backend::code_sites`).
#[repr(C)]
pub(crate) struct Span {
    function: usize,
    code: u32,
    end: u32,
}

/// A catching call site: its return address's offset in its span's code, the stack pointer's distance below the frame
/// pointer there, and its handler's offset in the code.
#[repr(C)]
pub(crate) struct Site {
    ret: u32,
    frame: u32,
    handler: u32,
}

const _: () = assert!(size_of::<Span>() == SPAN_BYTES && size_of::<Site>() == SITE_BYTES);

/// Where a throw resumes: the handler's code, and the stack and frame pointers of its frame.
pub(crate) struct Resume {
    pub(crate) pc: usize,
    pub(crate) sp: usize,
    pub(crate) fp: usize,
}

/// The image's site table.
pub(crate) struct Table {
    spans: &'static [Span],
    sites: &'static [Site],
}

impl Table {
    /// The table at `address`, which the image's entry registered; empty for none.
    ///
    /// # Safety
    /// A non-zero `address` must be a site table the build wrote, live for the run.
    pub(crate) unsafe fn at(address: usize) -> Self {
        if address == 0 {
            return Self {
                spans: &[],
                sites: &[],
            };
        }
        // SAFETY: the caller's contract: the counts, then the spans and the sites.
        unsafe {
            let [spans, sites] = *(address as *const [u32; HEADER_COUNTS]);
            let first = (address + HEADER_BYTES) as *const Span;
            let spans = core::slice::from_raw_parts(first, spans as usize);
            let first_site = first.add(spans.len()) as *const Site;
            Self {
                spans,
                sites: core::slice::from_raw_parts(first_site, sites as usize),
            }
        }
    }

    /// The span of the function whose code holds `pc`, by its index, where the table holds it (`code_sites`: a
    /// function that catches or that faults without a frame record, and the first and last).
    fn span(&self, pc: usize) -> Option<(usize, &Span)> {
        self.spans.iter().enumerate().find(|(_, span)| {
            pc >= span.function && pc < span.function + (span.code & !FRAMED) as usize
        })
    }

    /// The catching call site whose return address is `pc`, if one is, in the function whose code holds it, with the
    /// span.
    fn site(&self, pc: usize) -> Option<(Option<&Site>, &Span)> {
        let (at, span) = self.span(pc)?;
        let start = at
            .checked_sub(1)
            .and_then(|before| self.spans.get(before))
            .map_or(0, |before| before.end as usize);
        let offset = (pc - span.function) as u32;
        let site = self
            .sites
            .get(start..span.end as usize)?
            .iter()
            .find(|site| site.ret == offset);
        Some((site, span))
    }

    /// Whether `pc` is in the image's code: from the first span's function through the last's.
    pub(crate) fn holds(&self, pc: usize) -> bool {
        match (self.spans.first(), self.spans.last()) {
            (Some(first), Some(last)) => {
                pc >= first.function && pc < last.function + (last.code & !FRAMED) as usize
            }
            _ => false,
        }
    }

    /// Where a throw from the call whose return address is `pc`, in the frame whose frame pointer is `fp`, resumes:
    /// that call site's handler, or the nearest caller's; `None` where the throw leaves the image's code uncaught (the
    /// support never calls back into it, so the frame past the entry's is the support's).
    ///
    /// # Safety
    /// `pc` and `fp` must be a live call's return address and frame pointer in the image's code.
    pub(crate) unsafe fn resume_call(&self, mut pc: usize, mut fp: usize) -> Option<Resume> {
        while self.holds(pc) {
            if let Some((Some(site), span)) = self.site(pc) {
                return Some(Resume {
                    pc: span.function + site.handler as usize,
                    sp: fp - site.frame as usize,
                    fp,
                });
            }
            // SAFETY: a frame that calls keeps its frame record at its frame pointer: the caller's frame pointer,
            // then the return address into the caller.
            unsafe {
                pc = *(fp as *const usize).add(1);
                fp = *(fp as *const usize);
            }
        }
        None
    }

    /// Where a fault at `pc` resumes, the frame pointer `fp` there: the handler of the frame's caller chain; `None`
    /// for a fault outside the image's code. A leaf keeps no frame record, so its return address is `leaf_return` (the
    /// word at its stack pointer on x86-64, the link register on AArch64) and the frame pointer is its caller's; any
    /// other function's frame pointer is its own. Every function that keeps no frame record has its span, which says so
    /// (`code_sites`).
    ///
    /// # Safety
    /// `pc`, `leaf_return` and `fp` must be a faulting instruction's in the image's code.
    pub(crate) unsafe fn resume_fault(
        &self,
        pc: usize,
        leaf_return: usize,
        fp: usize,
    ) -> Option<Resume> {
        if !self.holds(pc) {
            return None;
        }
        let framed = self
            .span(pc)
            .is_none_or(|(_, span)| span.code & FRAMED != 0);
        // SAFETY: the caller's contract; the frame record is live where the function keeps one.
        unsafe {
            if !framed {
                self.resume_call(leaf_return, fp)
            } else {
                self.resume_call(*(fp as *const usize).add(1), *(fp as *const usize))
            }
        }
    }
}

/// The site table the image's entry registered (`register`), 0 before.
static SITES: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

/// Registers the image's site table, which its entry passes as it starts (`lower::Edge::Sites`, `frames`).
pub(crate) fn register(table: usize) {
    SITES.store(table, core::sync::atomic::Ordering::Release);
}

/// The site table registered.
fn table() -> Table {
    // SAFETY: `SITES` is 0 or the table the image registered, live for the run.
    unsafe { Table::at(SITES.load(core::sync::atomic::Ordering::Acquire)) }
}

/// The throw edge (`Edge::Throw`): a residual function calls it with the thrown word and its kind (`thrown_kind`). It
/// reads the call's return address and its caller's frame pointer, then resumes at the handler `throw_from` finds.
#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn quench_throw(_error: usize, _kind: i32) -> ! {
    core::arch::naked_asm!("mov rdx, [rsp]", "mov rcx, rbp", "jmp {from}", from = sym throw_from)
}

/// The throw edge (`Edge::Throw`) on AArch64: the return address is the link register.
#[cfg(target_arch = "aarch64")]
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn quench_throw(_error: usize, _kind: i32) -> ! {
    core::arch::naked_asm!("mov x2, x30", "mov x3, x29", "b {from}", from = sym throw_from)
}

/// The type-error edge (`lower::Edge::TypeError`): a call edge whose argument fails its declared type's test calls it.
/// It throws the TypeError `TYPE_MISMATCH` as `quench_throw` does, from the call's return address and frame pointer.
#[cfg(target_arch = "x86_64")]
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn quench_type_error() -> ! {
    core::arch::naked_asm!(
        "lea rdi, [rip + {record}]",
        "mov esi, {kind}",
        "mov rdx, [rsp]",
        "mov rcx, rbp",
        "jmp {from}",
        record = sym TYPE_MISMATCH,
        kind = const thrown_kind::ERROR_RECORD,
        from = sym throw_from,
    )
}

/// The type-error edge on AArch64: the return address is the link register.
#[cfg(target_arch = "aarch64")]
#[unsafe(naked)]
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn quench_type_error() -> ! {
    core::arch::naked_asm!(
        "adrp x0, {record}",
        "add x0, x0, :lo12:{record}",
        "mov w1, #{kind}",
        "mov x2, x30",
        "mov x3, x29",
        "b {from}",
        record = sym TYPE_MISMATCH,
        kind = const thrown_kind::ERROR_RECORD,
        from = sym throw_from,
    )
}

/// Resumes the throw of `error`, of kind `kind`, from the call whose return address is `pc` in the frame `fp`: at its
/// handler, or the run ends with the uncaught throw (`super::uncaught`).
extern "C" fn throw_from(error: usize, kind: i32, pc: usize, fp: usize) -> ! {
    // SAFETY: the throw edge passes its own call's return address and frame pointer.
    match unsafe { table().resume_call(pc, fp) } {
        // SAFETY: the handler's frame is live: every frame above it is abandoned.
        Some(resume) => unsafe { resume_at(&resume, error) },
        None => super::uncaught(error, kind),
    }
}

/// Jumps to `resume`'s handler with its frame's stack and frame pointers, `error` in the first payload register.
///
/// # Safety
/// `resume` must name a live frame's handler.
#[cfg(target_arch = "x86_64")]
unsafe fn resume_at(resume: &Resume, error: usize) -> ! {
    // SAFETY: the caller's contract.
    unsafe {
        core::arch::asm!(
            "mov rsp, {sp}",
            "mov rbp, {fp}",
            "jmp {pc}",
            sp = in(reg) resume.sp,
            fp = in(reg) resume.fp,
            pc = in(reg) resume.pc,
            in("rax") error,
            options(noreturn),
        )
    }
}

/// Jumps to `resume`'s handler with its frame's stack and frame pointers, `error` in the first payload register.
///
/// # Safety
/// `resume` must name a live frame's handler.
#[cfg(target_arch = "aarch64")]
unsafe fn resume_at(resume: &Resume, error: usize) -> ! {
    // SAFETY: the caller's contract.
    unsafe {
        core::arch::asm!(
            "mov sp, {sp}",
            "mov x29, {fp}",
            "br {pc}",
            sp = in(reg) resume.sp,
            fp = in(reg) resume.fp,
            pc = in(reg) resume.pc,
            in("x0") error,
            options(noreturn),
        )
    }
}

/// Where Linux's `ucontext_t` holds the registers the unwinder reads and writes: the general registers' words.
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub(super) mod context {
    /// The general registers, after the flags, link, stack and mask words.
    const GREGS: usize = 40;
    pub(crate) const FP: usize = GREGS + 10 * 8;
    pub(crate) const SP: usize = GREGS + 15 * 8;
    pub(crate) const PC: usize = GREGS + 16 * 8;
    pub(crate) const PAYLOAD: usize = GREGS + 13 * 8;
    /// x86-64's `call` leaves the return address at the stack pointer.
    pub(crate) const LINK: Option<usize> = None;
}

/// Where Linux's `ucontext_t` holds the registers the unwinder reads and writes: the `sigcontext` words.
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
pub(super) mod context {
    /// The general registers `x0` to `x30`, after the fault address.
    const REGS: usize = 184;
    pub(crate) const FP: usize = REGS + 29 * 8;
    pub(crate) const SP: usize = REGS + 31 * 8;
    pub(crate) const PC: usize = REGS + 32 * 8;
    pub(crate) const PAYLOAD: usize = REGS;
    /// AArch64's `bl` leaves the return address in the link register.
    pub(crate) const LINK: Option<usize> = Some(REGS + 30 * 8);
}

/// Resumes the fault the signal `context` describes at the handler its frames' call sites name, with `error` thrown:
/// the context is rewritten so the return from the signal handler goes there. `false` where no handler catches.
///
/// # Safety
/// `context` must be the `ucontext_t` the kernel passed for a fault in the image's code.
#[cfg(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
))]
pub(crate) unsafe fn resume_fault(context: *mut u8, error: usize) -> bool {
    // SAFETY: the caller's contract: the registers are words of the context.
    unsafe {
        let word = |offset: usize| context.add(offset).cast::<usize>();
        let (pc, sp, fp) = (*word(context::PC), *word(context::SP), *word(context::FP));
        let leaf_return = match context::LINK {
            Some(link) => *word(link),
            None => *(sp as *const usize),
        };
        let Some(resume) = table().resume_fault(pc, leaf_return, fp) else {
            return false;
        };
        *word(context::PC) = resume.pc;
        *word(context::SP) = resume.sp;
        *word(context::FP) = resume.fp;
        *word(context::PAYLOAD) = error;
        true
    }
}

/// No handler resumes a fault where the signal context's layout is not known here: the fault ends the run.
#[cfg(not(all(
    target_os = "linux",
    any(target_arch = "x86_64", target_arch = "aarch64")
)))]
pub(crate) unsafe fn resume_fault(_context: *mut u8, _error: usize) -> bool {
    false
}

/// What an uncaught throw prints, by its kind.
pub(crate) enum Described<'a> {
    /// An error record's class name and message (`ERROR_WORDS`).
    Record(&'static [u8], &'static [u8]),
    /// A string's text.
    Text(&'a [u8]),
    /// A Number's value.
    Number(f64),
}

/// What an uncaught throw of `error`, of kind `kind`, prints.
///
/// # Safety
/// `error` must be the thrown word of kind `kind`: an error record, a string value, or a Number's bits.
pub(crate) unsafe fn describe<'a>(error: usize, kind: i32) -> Described<'a> {
    match kind {
        // SAFETY: the caller's contract: a string value's word.
        thrown_kind::TEXT => Described::Text(unsafe { super::edges::string_text(error as *const u8) }),
        thrown_kind::NUMBER => Described::Number(f64::from_bits(error as u64)),
        // SAFETY: the caller's contract: an error record.
        _ => {
            let (name, message) = unsafe { record(error) };
            Described::Record(name, message)
        }
    }
}

/// An error record's class name and message (`ERROR_WORDS`).
///
/// # Safety
/// `error` must address an error record.
unsafe fn record(error: usize) -> (&'static [u8], &'static [u8]) {
    // SAFETY: the caller's contract: three words, the message's bytes live for the run.
    unsafe {
        let words = error as *const usize;
        let name = ERROR_NAMES.get(*words).copied().unwrap_or(ERROR_NAMES[0]);
        let (bytes, length) = (*words.add(1) as *const u8, *words.add(MESSAGE_LENGTH_WORD));
        let message = if bytes.is_null() {
            &[][..]
        } else {
            core::slice::from_raw_parts(bytes, length)
        };
        (name.as_bytes(), message)
    }
}

/// The TypeError a null object's field read raises, as an error record.
#[repr(C)]
pub(crate) struct Record {
    class: usize,
    bytes: *const u8,
    length: usize,
}

// SAFETY: the record is immutable and its bytes are static.
unsafe impl Sync for Record {}

/// The message of the TypeError a null object's field read raises.
const NULL_READ_MESSAGE: &[u8] = b"Cannot read properties of null";

pub(crate) static NULL_READ: Record = Record {
    class: TYPE_ERROR,
    bytes: NULL_READ_MESSAGE.as_ptr(),
    length: NULL_READ_MESSAGE.len(),
};

/// The message of the TypeError a call edge's failed argument test raises.
const TYPE_MISMATCH_MESSAGE: &[u8] = b"Argument does not match its declared type";

/// The TypeError a call edge raises where its argument fails the test of its declared type (`quench_type_error`).
static TYPE_MISMATCH: Record = Record {
    class: TYPE_ERROR,
    bytes: TYPE_MISMATCH_MESSAGE.as_ptr(),
    length: TYPE_MISMATCH_MESSAGE.len(),
};
