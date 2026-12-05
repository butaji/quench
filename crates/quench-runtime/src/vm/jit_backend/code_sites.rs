//! The call sites of compiled functions, as a residual image's site table holds them (`aot::residual::unwind`):
//! for each function its span (its code's bytes, and whether it keeps a frame record), then each call site that
//! catches or may collect: its return address's offset, its handler's, the stack pointer's distance below the frame
//! pointer and the count of its root words. Past the entries, each site's roots in the sites' order: a bitmap of the
//! word slots above the stack pointer at the call (Cranelift's stack map), bit `i` of word `w` the slot at
//! `(w * 32 + i) * ROOT_SLOT_BYTES`, which the collector reads (`collector`). A bitmap, not an offset per root: the
//! roots were most of the table (richards, 2026-12-05: 987 roots of 60 sites, 3.9 of the table's 6.4 KB).
use cranelift_codegen::{CompiledCode, MachExceptionHandler};

/// The first word of a span entry (`unwind::SPAN`), and a site's handler where it catches nothing.
pub const SPAN: u32 = u32::MAX;
/// The bytes of the table's header (the entry count) and of one entry (a function's address and four words).
pub const HEADER_BYTES: usize = 8;
pub const ENTRY_BYTES: usize = 24;
/// The bytes of a root slot, the unit of a site's root bitmap: a word.
pub const ROOT_SLOT_BYTES: u32 = 8;

/// What a function's compiled code says of its frames.
#[derive(Clone, Debug, Default)]
pub struct CodeSites {
    pub bytes: u32,
    pub framed: bool,
    /// Each catching call site: its return address's offset, its handler's offset, and the stack pointer's
    /// distance below the frame pointer at the call.
    pub sites: Vec<(u32, u32, u32)>,
    /// Each call site that may collect: its return address's offset, the stack pointer's distance below the frame
    /// pointer at the call, and its roots' frame slots, as offsets from that stack pointer (each a whole slot,
    /// `ROOT_SLOT_BYTES`).
    pub roots: Vec<(u32, u32, Vec<u32>)>,
}

impl CodeSites {
    /// The sites of `compiled`: a call with a default handler catches; any other call site is passed by its frame
    /// record. `None` where a catching site has no frame offset or names a handler other than a default, or a root
    /// is no whole slot.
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
        let roots: Vec<(u32, u32, Vec<u32>)> = compiled
            .buffer
            .user_stack_maps()
            .iter()
            .map(|(ret, frame, map)| {
                (
                    *ret,
                    *frame,
                    map.entries().map(|(_, offset)| offset).collect(),
                )
            })
            .collect();
        if roots.iter().flat_map(|root| &root.2).any(|offset| offset % ROOT_SLOT_BYTES != 0) {
            return None;
        }
        Some(Self {
            roots,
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
    let (mut entries, mut roots): (Vec<(u32, [u32; 4])>, Vec<u32>) = (Vec::new(), Vec::new());
    for (function, sites) in functions {
        entries.push((*function, [SPAN, sites.bytes, u32::from(sites.framed), 0]));
        function_entries(*function, sites, (&mut entries, &mut roots));
    }
    let mut bytes =
        Vec::with_capacity(HEADER_BYTES + entries.len() * ENTRY_BYTES + roots.len() * 4);
    bytes.extend_from_slice(&(entries.len() as u64).to_ne_bytes());
    let mut addresses = Vec::with_capacity(entries.len());
    for (function, words) in entries {
        addresses.push((bytes.len() as u32, function));
        bytes.extend_from_slice(&0u64.to_ne_bytes());
        for word in words {
            bytes.extend_from_slice(&word.to_ne_bytes());
        }
    }
    for root in roots {
        bytes.extend_from_slice(&root.to_ne_bytes());
    }
    (bytes, addresses)
}

/// The call sites of `function` (`sites`), in order of their return addresses: each a site entry, its roots appended
/// to `roots`.
fn function_entries(
    function: u32,
    sites: &CodeSites,
    (entries, roots): (&mut Vec<(u32, [u32; 4])>, &mut Vec<u32>),
) {
    let mut rets: Vec<u32> = sites
        .sites
        .iter()
        .map(|site| site.0)
        .chain(sites.roots.iter().map(|root| root.0))
        .collect();
    rets.sort_unstable();
    rets.dedup();
    for ret in rets {
        let site = sites.sites.iter().find(|site| site.0 == ret);
        let (handler, frame) = site.map_or((SPAN, 0), |site| (site.1, site.2));
        let root = sites.roots.iter().find(|root| root.0 == ret);
        let frame = root.map_or(frame, |root| root.1);
        let bitmap = slot_bitmap(root.map_or(&[][..], |root| &root.2[..]));
        entries.push((function, [ret, handler, frame, bitmap.len() as u32]));
        roots.extend(bitmap);
    }
}

/// The bitmap of root `offsets` (whole slots, `CodeSites::of`): bit `i` of word `w` is the slot `w * 32 + i`.
fn slot_bitmap(offsets: &[u32]) -> Vec<u32> {
    let mut words = Vec::new();
    for slot in offsets.iter().map(|offset| offset / ROOT_SLOT_BYTES) {
        let word = (slot / u32::BITS) as usize;
        if words.len() <= word {
            words.resize(word + 1, 0);
        }
        words[word] |= 1 << (slot % u32::BITS);
    }
    words
}
