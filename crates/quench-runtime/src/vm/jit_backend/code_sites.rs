//! The call sites of compiled functions, as a residual image's site table holds them (`aot::residual::unwind`):
//! for each function its span (its code's bytes, and whether it keeps a frame record), then each call site that
//! catches: its return address's offset, its handler's and the stack pointer's distance below the frame pointer.
use cranelift_codegen::{CompiledCode, MachExceptionHandler};

/// The first word of a span entry (`unwind::SPAN`), and a site's handler where it catches nothing.
pub const SPAN: u32 = u32::MAX;
/// The bytes of the table's header (the entry count) and of one entry (a function's address and four words).
pub const HEADER_BYTES: usize = 8;
pub const ENTRY_BYTES: usize = 24;

/// What a function's compiled code says of its frames.
#[derive(Clone, Debug, Default)]
pub struct CodeSites {
    pub bytes: u32,
    pub framed: bool,
    /// Each catching call site: its return address's offset, its handler's offset, and the stack pointer's
    /// distance below the frame pointer at the call.
    pub sites: Vec<(u32, u32, u32)>,
}

impl CodeSites {
    /// The sites of `compiled`: a call with a default handler catches; any other call site is passed by its frame
    /// record. `None` where a catching site has no frame offset or names a handler other than a default.
    pub fn of(compiled: &CompiledCode) -> Option<Self> {
        let mut sites = Vec::new();
        for site in compiled.buffer.call_sites() {
            let Some(handler) = site.exception_handlers.first() else {
                continue;
            };
            let MachExceptionHandler::Default(target) = handler else {
                return None;
            };
            if !target.is_offset() {
                return None;
            }
            sites.push((site.ret_addr, target.as_offset(), site.frame_offset?));
        }
        Some(Self {
            bytes: u32::try_from(compiled.code_buffer().len()).ok()?,
            framed: compiled
                .buffer
                .frame_layout()
                .is_some_and(|layout| layout.framed),
            sites,
        })
    }
}

/// The site table of `functions` (each a function's declaration index and its sites): its bytes, with each entry's
/// function address 0, and where each address goes (the byte offset, the function's declaration index).
pub fn site_table(functions: &[(u32, CodeSites)]) -> (Vec<u8>, Vec<(u32, u32)>) {
    let count: usize = functions
        .iter()
        .map(|(_, sites)| 1 + sites.sites.len())
        .sum();
    let mut bytes = Vec::with_capacity(HEADER_BYTES + count * ENTRY_BYTES);
    bytes.extend_from_slice(&(count as u64).to_ne_bytes());
    let mut addresses = Vec::with_capacity(count);
    let mut entry = |bytes: &mut Vec<u8>, function: u32, words: [u32; 4]| {
        addresses.push((bytes.len() as u32, function));
        bytes.extend_from_slice(&0u64.to_ne_bytes());
        for word in words {
            bytes.extend_from_slice(&word.to_ne_bytes());
        }
    };
    for (function, sites) in functions {
        entry(
            &mut bytes,
            *function,
            [SPAN, sites.bytes, u32::from(sites.framed), 0],
        );
        for (ret, handler, frame) in &sites.sites {
            entry(&mut bytes, *function, [*ret, *handler, *frame, 0]);
        }
    }
    (bytes, addresses)
}
