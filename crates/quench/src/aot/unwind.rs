//! Where a thrown value goes: the handler of the nearest frame whose call site catches it, read off the image's
//! site table, which the build writes from Cranelift's call-site records (`lower::SiteTable`). A function that
//! catches calls through `try_call`, so its call site names its handler; every other frame is passed by its frame
//! record (the saved frame pointer, then the return address), so the path that throws nothing pays nothing.
//! Shared by the support object (`replay_support`) and the process's own residual run (`host`): one definition.

use super::error_class::{CLASS_WORD, ErrorClass, MESSAGE_WORD};
use super::site_layout::{FRAMED, HEADER_BYTES, HEADER_COUNTS, SITE_BYTES, SPAN_BYTES};
use super::thrown_kind;
use super::value_encoding::ValueLayout;

/// The exit status of a process an uncaught throw ends.
pub(crate) const UNCAUGHT_STATUS: i32 = 1;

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
pub(crate) struct CatchSite {
    ret: u32,
    frame: u32,
    handler: u32,
}

const _: () = assert!(size_of::<Span>() == SPAN_BYTES && size_of::<CatchSite>() == SITE_BYTES);

/// Where a throw resumes: the handler's code, and the stack and frame pointers of its frame.
pub(crate) struct Resume {
    pub(crate) pc: usize,
    pub(crate) sp: usize,
    pub(crate) fp: usize,
}

/// The image's site table.
pub(crate) struct Table {
    spans: &'static [Span],
    sites: &'static [CatchSite],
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
            let first_site = first.add(spans.len()) as *const CatchSite;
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
    fn site(&self, pc: usize) -> Option<(Option<&CatchSite>, &Span)> {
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
        Some(resume) => unsafe { resume_at(&resume, error, kind as usize) },
        None => super::uncaught(error, kind),
    }
}

/// Jumps to `resume`'s handler with its frame's stack and frame pointers, the thrown `error` in the first payload
/// register and its `kind` in the second (`rdx`), as the handler's two exception payloads read them.
///
/// # Safety
/// `resume` must name a live frame's handler.
#[cfg(target_arch = "x86_64")]
unsafe fn resume_at(resume: &Resume, error: usize, kind: usize) -> ! {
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
            in("rdx") kind,
            options(noreturn),
        )
    }
}

/// Jumps to `resume`'s handler with its frame's stack and frame pointers, the thrown `error` in the first payload
/// register and its `kind` in the second (`x1`), as the handler's two exception payloads read them.
///
/// # Safety
/// `resume` must name a live frame's handler.
#[cfg(target_arch = "aarch64")]
unsafe fn resume_at(resume: &Resume, error: usize, kind: usize) -> ! {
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
            in("x1") kind,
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
    /// The first payload register (`rax`): the thrown word.
    pub(crate) const PAYLOAD: usize = GREGS + 13 * 8;
    /// The second payload register (`rdx`): the thrown word's kind.
    pub(crate) const KIND: usize = GREGS + 12 * 8;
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
    /// The first payload register (`x0`): the thrown word.
    pub(crate) const PAYLOAD: usize = REGS;
    /// The second payload register (`x1`): the thrown word's kind.
    pub(crate) const KIND: usize = REGS + 8;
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
        // A fault is the TypeError of a null object's read (`NULL_READ`), an Error record.
        *word(context::KIND) = thrown_kind::ERROR_RECORD as usize;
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
    /// An error record's class name and message text.
    Record(&'static [u8], &'a [u8]),
    /// A string's text.
    Text(&'a [u8]),
    /// A Number's value.
    Number(f64),
}

/// What an uncaught throw of `error`, of kind `kind`, prints.
///
/// # Safety
/// `error` must be the thrown word of kind `kind`: an error record, a string value, a Number's bits, or nil's word.
pub(crate) unsafe fn describe<'a>(error: usize, kind: i32) -> Described<'a> {
    match kind {
        // SAFETY: the caller's contract: a string value's word.
        thrown_kind::TEXT => Described::Text(unsafe { super::edges::string_text(error as *const u8) }),
        thrown_kind::NUMBER => Described::Number(f64::from_bits(error as u64)),
        // Nil prints as its text: `nil`.
        thrown_kind::NIL => Described::Text(b"nil"),
        // SAFETY: the caller's contract: an error record.
        _ => {
            let (name, message) = unsafe { record(error) };
            Described::Record(name, message)
        }
    }
}

/// An error record's class name and message text, in the layout `error_class` names: the class word, then the message's
/// string value.
///
/// # Safety
/// `error` must address an error record.
unsafe fn record<'a>(error: usize) -> (&'static [u8], &'a [u8]) {
    // SAFETY: the caller's contract: the class word, then the message word, a string value that lives for the run.
    unsafe {
        let words = error as *const usize;
        let class = ErrorClass::of_word(*words.add(CLASS_WORD)).unwrap_or(ErrorClass::Error);
        let message = super::edges::string_text(*words.add(MESSAGE_WORD) as *const u8);
        (class.name().as_bytes(), message)
    }
}

/// A static error record: its class word, then the address of its message's static string value, as `record` reads it.
#[repr(C)]
pub(crate) struct Record {
    class: usize,
    message: *const u8,
}

// SAFETY: the record is immutable and its message is static.
unsafe impl Sync for Record {}

/// A static string value of `N` ASCII bytes, in the layout the closed program's string values take: the length word
/// (`ValueLayout::string_length_word`), then the bytes.
#[repr(C)]
pub(crate) struct Text<const N: usize> {
    length: u64,
    bytes: [u8; N],
}

impl<const N: usize> Text<N> {
    const fn new(bytes: [u8; N]) -> Self {
        Self {
            length: ValueLayout::string_length_word(N as u64, false),
            bytes,
        }
    }
}

/// A static error record of class `$class` whose message is the ASCII literal `$text`.
macro_rules! static_error {
    ($class:expr, $text:literal) => {{
        static TEXT: Text<{ $text.len() }> = Text::new(*$text);
        Record {
            class: $class.word(),
            message: core::ptr::addr_of!(TEXT).cast(),
        }
    }};
}

/// The TypeError a null object's field read raises.
pub(crate) static NULL_READ: Record =
    static_error!(ErrorClass::TypeError, b"Cannot read properties of null");

/// The TypeError a call edge raises where its argument fails the test of its declared type (`quench_type_error`).
static TYPE_MISMATCH: Record =
    static_error!(ErrorClass::TypeError, b"Argument does not match its declared type");
