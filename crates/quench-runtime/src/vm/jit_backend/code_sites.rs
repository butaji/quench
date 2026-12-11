//! The catching call sites of compiled functions, as a residual image's site table holds them
//! (`aot::residual::unwind`), in the words `site_layout` names: the spans a throw or a fault reads, then each call
//! site that catches, in its function's order. A site names no address of its own, being its span's. The collector
//! reads no site: it scans the stack (`replay_support::collector`), so a call that may collect needs no entry.
use super::site_layout::{FRAMED, HEADER_BYTES, SITE_BYTES, SPAN_BYTES};
use cranelift_codegen::{CompiledCode, MachExceptionHandler};

/// What a function's compiled code says of its frames.
#[derive(Clone, Debug, Default)]
pub struct CodeSites {
    pub bytes: u32,
    pub framed: bool,
    /// Whether an instruction may fault (a null object's field read): a fault in a function that keeps no frame
    /// record is read off its span (`unwind::Table::from_fault`).
    pub traps: bool,
    /// Each catching call site: its return address's offset, the stack pointer's distance below the frame pointer at
    /// the call, and its handler's offset.
    pub sites: Vec<[u32; 3]>,
}

impl CodeSites {
    /// The sites of `compiled`: a call with a default handler catches; any other call site is passed by its frame
    /// record. `None` where a catching site has no frame offset or names a handler other than a default, or the code's
    /// bytes reach `FRAMED`.
    pub fn of(compiled: &CompiledCode) -> Option<Self> {
        let bytes = u32::try_from(compiled.code_buffer().len())
            .ok()
            .filter(|bytes| *bytes < FRAMED)?;
        Some(Self {
            bytes,
            framed: compiled
                .buffer
                .frame_layout()
                .is_some_and(|layout| layout.framed),
            traps: !compiled.buffer.traps().is_empty(),
            sites: catching_sites(compiled)?,
        })
    }
}

/// The catching call sites of `compiled` (`CodeSites::sites`); `None` where one has no frame offset or names a
/// handler other than a default.
fn catching_sites(compiled: &CompiledCode) -> Option<Vec<[u32; 3]>> {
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
        sites.push([site.ret_addr, site.frame_offset?, target.as_offset()]);
    }
    Some(sites)
}

/// Whether the site table holds the span of `code`, the function at `at` of `count` in address order: the first and
/// the last bound the image's code (`unwind::Table::holds`), a function with catching sites names them, and one that
/// keeps no frame record but may fault tells the fault where its return address is. Any other frame is passed by its
/// frame record and needs no span.
fn spanned(at: usize, count: usize, code: &CodeSites) -> bool {
    at == 0 || at + 1 == count || !code.sites.is_empty() || (code.traps && !code.framed)
}

/// The site table of `functions` (each a function's declaration index and its sites, in address order): its bytes,
/// with each span's function address 0, and where each address goes (the byte offset, the function's declaration
/// index).
pub fn site_table(functions: &[(u32, CodeSites)]) -> (Vec<u8>, Vec<(u32, u32)>) {
    let count = functions.len();
    let functions: Vec<&(u32, CodeSites)> = functions
        .iter()
        .enumerate()
        .filter(|(at, (_, code))| spanned(*at, count, code))
        .map(|(_, f)| f)
        .collect();
    let sites: usize = functions.iter().map(|(_, code)| code.sites.len()).sum();
    let mut bytes =
        Vec::with_capacity(HEADER_BYTES + functions.len() * SPAN_BYTES + sites * SITE_BYTES);
    for count in [functions.len(), sites] {
        bytes.extend_from_slice(&(count as u32).to_ne_bytes());
    }
    bytes.resize(HEADER_BYTES, 0);
    let mut addresses = Vec::with_capacity(functions.len());
    let mut end = 0;
    for (function, code) in &functions {
        end += code.sites.len() as u32;
        addresses.push((bytes.len() as u32, *function));
        bytes.extend_from_slice(&0u64.to_ne_bytes());
        let framed = if code.framed { FRAMED } else { 0 };
        [code.bytes | framed, end]
            .iter()
            .for_each(|word| bytes.extend_from_slice(&word.to_ne_bytes()));
    }
    let words = functions
        .iter()
        .flat_map(|(_, code)| code.sites.iter().flatten());
    words.for_each(|word| bytes.extend_from_slice(&word.to_ne_bytes()));
    (bytes, addresses)
}
