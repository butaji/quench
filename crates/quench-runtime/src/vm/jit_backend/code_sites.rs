//! The call sites of compiled functions, as a residual image's site table holds them (`aot::residual::unwind`), in
//! the words `site_layout` names: each function's span, then each call site that catches or may collect, in its
//! function's order, then each site's roots: a bitmap of the word slots above the stack pointer at the call
//! (Cranelift's stack map), bit `i` of word `w` the slot at `(w * 32 + i) * ROOT_SLOT_BYTES`, which the collector
//! reads (`collector`). A bitmap, not an offset per root: the roots were most of the table (richards, 2026-12-05: 987
//! roots of 60 sites, 3.9 of the table's 6.4 KB). A site names no address of its own, being its span's: 24 -> 12
//! bytes a site, 24 -> 16 a span (deltablue, 2026-12-05: 6240 -> 3624 bytes). A handler is a catch of its own, most
//! sites catching nothing, and a site names where its bitmap starts, each bitmap held once (a straight run of calls
//! mostly holds the same roots): the collector reads a site's roots in one step, and the table shrinks (richards,
//! 2026-12-07: 1304 -> 1152 bytes).
use super::site_layout::{
    CATCH_BYTES, FRAME_BITS, FRAMED, HEADER_BYTES, ROOT_SLOT_BYTES, SITE_BYTES, SPAN_BYTES,
};
use cranelift_codegen::{CompiledCode, MachExceptionHandler};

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
        Some(Self {
            roots: root_sites(compiled)?,
            bytes: u32::try_from(compiled.code_buffer().len()).ok()?,
            framed: compiled
                .buffer
                .frame_layout()
                .is_some_and(|layout| layout.framed),
            sites: catching_sites(compiled)?,
        })
        .filter(Self::encodable)
    }

    /// Whether the site table's words hold these sites: the code's bytes below `FRAMED`, each frame distance within
    /// `FRAME_BITS`, and each root bitmap's count of words in the bits above them.
    fn encodable(&self) -> bool {
        let frames = self
            .sites
            .iter()
            .map(|site| site.2)
            .chain(self.roots.iter().map(|root| root.1));
        let words = self
            .roots
            .iter()
            .map(|root| slot_bitmap(&root.2).len() as u64);
        self.bytes < FRAMED
            && frames.into_iter().all(|frame| frame < 1 << FRAME_BITS)
            && words
                .into_iter()
                .all(|count| count < 1 << (u32::BITS - FRAME_BITS))
    }
}

/// The catching call sites of `compiled` (`CodeSites::sites`); `None` where one has no frame offset or names a
/// handler other than a default.
fn catching_sites(compiled: &CompiledCode) -> Option<Vec<(u32, u32, u32)>> {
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
    Some(sites)
}

/// The call sites of `compiled` that may collect, with their roots (`CodeSites::roots`); `None` where a root is no
/// whole slot.
fn root_sites(compiled: &CompiledCode) -> Option<Vec<(u32, u32, Vec<u32>)>> {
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
    let whole = roots
        .iter()
        .flat_map(|root| &root.2)
        .all(|offset| offset % ROOT_SLOT_BYTES == 0);
    whole.then_some(roots)
}

/// The site table of `functions` (each a function's declaration index and its sites): its bytes, with each span's
/// function address 0, and where each address goes (the byte offset, the function's declaration index).
pub fn site_table(functions: &[(u32, CodeSites)]) -> (Vec<u8>, Vec<(u32, u32)>) {
    let mut table = Table::default();
    let mut spans = Vec::with_capacity(functions.len());
    for (function, code) in functions {
        table.function(code);
        let framed = if code.framed { FRAMED } else { 0 };
        spans.push((*function, [code.bytes | framed, table.sites.len() as u32]));
    }
    let mut bytes = Vec::with_capacity(
        HEADER_BYTES
            + spans.len() * SPAN_BYTES
            + table.sites.len() * SITE_BYTES
            + table.catches.len() * CATCH_BYTES
            + table.roots.len() * size_of::<u32>(),
    );
    for count in [spans.len(), table.sites.len(), table.catches.len(), table.roots.len()] {
        bytes.extend_from_slice(&(count as u32).to_ne_bytes());
    }
    let mut addresses = Vec::with_capacity(spans.len());
    for (function, words) in spans {
        addresses.push((bytes.len() as u32, function));
        bytes.extend_from_slice(&0u64.to_ne_bytes());
        words.iter().for_each(|word| bytes.extend_from_slice(&word.to_ne_bytes()));
    }
    let words = table.sites.into_iter().flatten().chain(table.catches.into_iter().flatten()).chain(table.roots);
    words.for_each(|word| bytes.extend_from_slice(&word.to_ne_bytes()));
    (bytes, addresses)
}

/// The site table's words past its spans, as its functions' sites append them.
#[derive(Default)]
struct Table {
    sites: Vec<[u32; 3]>,
    catches: Vec<[u32; 2]>,
    roots: Vec<u32>,
    /// Where each bitmap stored starts in `roots`.
    stored: std::collections::HashMap<Vec<u32>, u32>,
}

impl Table {
    /// Appends the call sites of a function (`code`), in order of their return addresses.
    fn function(&mut self, code: &CodeSites) {
        let mut rets: Vec<u32> = code.sites.iter().map(|site| site.0).chain(code.roots.iter().map(|root| root.0)).collect();
        rets.sort_unstable();
        rets.dedup();
        for ret in rets {
            let site = code.sites.iter().find(|site| site.0 == ret);
            if let Some(&(_, handler, _)) = site {
                self.catches.push([self.sites.len() as u32, handler]);
            }
            let root = code.roots.iter().find(|root| root.0 == ret);
            let frame = root.map_or(site.map_or(0, |site| site.2), |root| root.1);
            let bitmap = slot_bitmap(root.map_or(&[][..], |root| &root.2[..]));
            let words = (bitmap.len() as u32) << FRAME_BITS;
            let roots = &mut self.roots;
            let start = *self.stored.entry(bitmap).or_insert_with_key(|bitmap| {
                roots.extend(bitmap);
                (roots.len() - bitmap.len()) as u32
            });
            self.sites.push([ret, frame | words, start]);
        }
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
