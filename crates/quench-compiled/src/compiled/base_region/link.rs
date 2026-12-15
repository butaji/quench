use super::super::LaneHelper;
use super::call_plan::DirectFacts;
use super::*;
#[allow(unused_imports)]
use crate::compiled_ext_traits::*;
use crate::compiled::Refusal;
use crate::compiled::stitcher::{Piece, straight};
use quench_bjit::{HOLES, call, padded_holes};

pub mod entry;
pub mod place;
use entry::{guard_mask, loop_shape_count};
pub use entry::{EntryRow, INT32_BIT, entry_rows};
pub mod exits;
pub mod proven;
pub use exits::Target;
use exits::{Leaves, append_routines, exit_addresses, exit_targets};
pub use place::SymbolSite;
pub use place::place_rows;
use place::placed_rows;
use proven::Proven;

/// `jmp rel32`: a resume stub's last row, which jumps to its PC's first row.
#[cfg(target_arch = "x86_64")]
pub use quench_bjit::stub::JMP_REL32;
#[cfg(target_arch = "x86_64")]
pub const JUMP_LEN: usize = quench_bjit::JMP_REL32_LEN;
/// `b`: a resume stub's last row, which branches to its PC's first row.
#[cfg(target_arch = "aarch64")]
pub const JUMP_LEN: usize = quench_bjit::patch::INSN_BYTES;

/// The bytes of a resume stub's jump before `patch_jump` sets its target: `jmp rel32` with a zero
/// displacement (x86-64).
#[cfg(target_arch = "x86_64")]
fn jump_row() -> Vec<u8> {
    [&[JMP_REL32][..], &[0; JUMP_LEN - 1]].concat()
}

/// The bytes of a resume stub's jump before `patch_jump` sets its target: `b` with a zero
/// displacement (AArch64).
#[cfg(target_arch = "aarch64")]
fn jump_row() -> Vec<u8> {
    quench_bjit::stub::A64_B.to_le_bytes().to_vec()
}

/// Patches the jump at `at` of `code` to a row `delta` bytes from the jump's start. An x86-64
/// `jmp rel32` displacement counts from the end of its five bytes; an AArch64 `b` displacement
/// counts from its own start.
#[cfg(target_arch = "x86_64")]
fn patch_jump(code: &mut [u8], at: usize, delta: i64) -> Result<(), Refusal> {
    let displacement = (delta - JUMP_LEN as i64) as i32;
    code[at + 1..at + JUMP_LEN].copy_from_slice(&displacement.to_le_bytes());
    Ok(())
}

/// Patches the jump at `at` of `code` to a row `delta` bytes from the jump's start (AArch64: the
/// `b`'s displacement counts from its own start).
#[cfg(target_arch = "aarch64")]
fn patch_jump(code: &mut [u8], at: usize, delta: i64) -> Result<(), Refusal> {
    let insn = quench_bjit::patch::patch_branch(
        quench_bjit::stub::A64_B,
        quench_bjit::class::BRANCH26,
        delta,
    )
    .map_err(|_| Refusal::Layout)?;
    code[at..at + JUMP_LEN].copy_from_slice(&insn.to_le_bytes());
    Ok(())
}

/// How a region hands back its result: a loop region stores its word through the entry's result
/// pointer and returns status 0, or, where a call it made ended the run (`HoleKind::Status`), that call's
/// status; a function body returns its status and word in two registers, as a lane body does
/// (`lane_body_abi`), a leave with status `NATIVE_JS_STOPPED`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Ending {
    Region,
    Body,
}

impl Ending {
    /// The row of a backward jump: a loop region counts the edge in its entry record
    /// (`JumpPoll`); a function body has no such record, so it only polls (`JumpWatch`).
    /// The one place a poll row is chosen, so no body can reach the counting one.
    pub fn poll(self) -> Kind {
        match self {
            Self::Region => Kind::JumpPoll,
            Self::Body => Kind::JumpWatch,
        }
    }

    /// The helper a call row runs: a body's call is made on the activation its native frame runs
    /// (`LaneHelper::Call`), a loop region's on the lane's own (`LaneHelper::RegionCall`).
    pub fn call_helper(self) -> LaneHelper {
        match self {
            Self::Region => LaneHelper::RegionCall,
            Self::Body => LaneHelper::Call,
        }
    }

    /// The routine that leaves with a word its holes give, and the one that leaves with the
    /// word an exit stub pushed.
    fn tails(self) -> (&'static str, &'static str) {
        match self {
            Self::Region => ("leave_word", "leave_pop"),
            Self::Body => ("leave_stop", "leave_stop_pop"),
        }
    }

    /// The holes of a leave routine that returns `word`.
    fn holes(self, word: u64) -> [u64; HOLES] {
        padded_holes(match self {
            Self::Region => [word, 0, 0],
            Self::Body => [word, u64::from(super::super::NATIVE_JS_STOPPED), 0],
        })
    }
}

/// A routine of the stencil build (`quench-bjit/stencils/entry.rs`) by name, memoized as the rows are.
pub use crate::compiled::stitcher::routine;

/// The entry thunk, its calls to the first row (at `rows_at`) patched. A region's is two `entry_thunk`s: the checked entry
/// calls the first row, and the proven entry (`region_proven_offset`) calls the row at `proven_at`, the first row past the
/// region's shape checks. A body's is followed by its row entry (`entry_rows`, at `rows_entry_offset`), which calls the same
/// first row, and its proven-arguments entry (a second `entry_rows`, at `proven_entry_offset`), which calls the row at
/// `proven_at`: the first row past the Number guards.
pub fn thunk(ending: Ending, rows_at: usize, proven_at: usize) -> Result<Vec<u8>, Refusal> {
    let mut code = Vec::new();
    let names: Vec<(&'static str, usize)> = match ending {
        Ending::Region => vec![("entry_thunk", rows_at), ("entry_thunk", proven_at)],
        Ending::Body => vec![
            ("entry_body", rows_at),
            ("entry_rows", rows_at),
            ("entry_rows", proven_at),
        ],
    };
    for (name, target) in names {
        let stencil = routine(name).map_err(|_| Refusal::Unlowered(None))?;
        let start = code.len();
        code.resize(start + stencil.code.len(), 0);
        crate::compiled::stitcher::place_routine(&mut code, start, stencil, &[0; HOLES], target)
            .map_err(|_| Refusal::Layout)?;
    }
    Ok(code)
}

/// The length of the entry thunk `thunk` builds for `ending`, without building it: the routines it copies
/// (in the same order), whose lengths its patches never change. `place_rows` checks it against the built thunk.
pub fn thunk_len(ending: Ending) -> Result<usize, Refusal> {
    let names: &[&str] = match ending {
        Ending::Region => &["entry_thunk", "entry_thunk"],
        Ending::Body => &["entry_body", "entry_rows", "entry_rows"],
    };
    names
        .iter()
        .try_fold(0, |len, name| {
            let stencil = routine(name).map_err(|_| Refusal::Unlowered(None))?;
            Ok(len + stencil.code.len())
        })
}

/// Where a loop region's proven entry lies in its code: past the checked entry thunk, which starts it. `None` for a
/// body, whose proven-arguments entry is `proven_entry_offset`.
pub fn region_proven_offset(ending: Ending) -> Option<usize> {
    if ending != Ending::Region {
        return None;
    }
    routine("entry_thunk").ok().map(|stencil| stencil.code.len())
}

/// Where a body's row entry (`entry_rows`) lies in its code: past `entry_body`, which starts it.
pub fn rows_entry_offset() -> Option<usize> {
    routine("entry_body").ok().map(|stencil| stencil.code.len())
}

/// Where a body's proven-arguments row entry lies in its code: past `entry_body` and the row entry (`entry_rows`).
pub fn proven_entry_offset() -> Option<usize> {
    Some(rows_entry_offset()? + routine("entry_rows").ok()?.code.len())
}

/// The row entries of a body whose code lies at `base` (`EntryCell::rows`, `proven`), with its guard and `this` facts.
pub fn row_entries(
    base: usize,
    numbers: u64,
    uses_this: bool,
) -> Option<crate::compiled::entry_cell::RowEntries> {
    Some(crate::compiled::entry_cell::RowEntries {
        rows: base + rows_entry_offset()?,
        proven: base + proven_entry_offset()?,
        numbers,
        uses_this,
    })
}

/// The code that writes `spills` back to the register file (a pinned double as a canonical
/// word, a pinned int32 tagged), then copies each of `copies` (destination register, source
/// register) between their frame slots, and ends in the leave routine `tail`, given `leave` as its
/// holes.
pub fn leave_chain(
    spills: &[(Place, Register)],
    copies: &[(Register, Register)],
    tail: &'static str,
    leave: [u64; HOLES],
) -> Result<Vec<u8>, Refusal> {
    let tail = Piece::new(routine(tail).map_err(|_| Refusal::Unlowered(None))?, leave, None);
    let pieces: Vec<Piece> = spill_pieces(spills)?
        .into_iter()
        .chain(copy_pieces(copies)?)
        .chain(std::iter::once(tail))
        .collect();
    let fragment = straight(&pieces)?;
    let rows = fragment.rows();
    let layout = quench_bjit::layout(&rows);
    let mut code = vec![0u8; layout.code_len()];
    crate::compiled::stitcher::place_rows(&mut code, 0, &layout, |_, _| {
        crate::compiled::stitcher::HoleExit::External(0)
    });
    Ok(code)
}

/// The spill pieces of a leave chain: each place's register written back to its frame slot.
fn spill_pieces(spills: &[(Place, Register)]) -> Result<Vec<Piece>, Refusal> {
    spills
        .iter()
        .map(|(place, register)| {
            let row = numeric::Row {
                kind: Kind::Spill,
                dst: Place::Mem,
                a: *place,
                b: Place::Mem,
                speculate: false,
            };
            let stencil = numeric::stencil(row).map_err(|_| Refusal::Unlowered(None))?;
            Ok(Piece::new(stencil, padded_holes([u64::from(*register) * SLOT]), None))
        })
        .collect()
}

/// The copy pieces of a leave chain: each copy's source word moved to its destination's frame slot.
fn copy_pieces(copies: &[(Register, Register)]) -> Result<Vec<Piece>, Refusal> {
    copies
        .iter()
        .map(|(dst, src)| {
            let row = numeric::Row {
                kind: Kind::Move,
                dst: Place::Mem,
                a: Place::Mem,
                b: Place::Mem,
                speculate: false,
            };
            let stencil = numeric::stencil(row).map_err(|_| Refusal::Unlowered(None))?;
            Ok(Piece::new(stencil, padded_holes([u64::from(*dst) * SLOT, u64::from(*src) * SLOT]), None))
        })
        .collect()
}

#[path = "link/layout.rs"]
pub mod layout;
pub use layout::{Layout, spill_list};

/// The parts of the planned rows in layout order, each with its row's first part (`starts`). A row's own rows run before
/// and after it at its PC: a branch to the PC lands on the first.
fn body_parts<'a>(planned: &'a [Planned], starts: &[usize]) -> Vec<Part<'a>> {
    let mut parts = Vec::new();
    for (row, start) in planned.iter().zip(starts) {
        parts.extend(
            row.pre
                .iter()
                .chain(std::iter::once(row))
                .chain(&row.post)
                .map(|part| (part, *start)),
        );
    }
    parts
}

/// The index of each planned row's first part among all parts.
fn row_starts(planned: &[Planned]) -> Vec<usize> {
    let mut at = 0;
    planned
        .iter()
        .map(|row| {
            let start = at;
            at += row.pre.len() + 1 + row.post.len();
            start
        })
        .collect()
}

/// A part of a planned row's run, and the index of the run's first part.
type Part<'a> = (&'a Planned, usize);

/// The index among the placed rows that `row` branches to, given the planned rows' `starts`: a
/// stop is its leave row, a branch inside the region its row, a branch out of it a leave row,
/// and a part of the row's own run the part.
fn branch_target(
    layout: &Layout,
    leaves: &mut Leaves,
    starts: &[usize],
    (row, run): Part,
    parts: usize,
    entry: usize,
) -> Result<Option<usize>, Refusal> {
    let (header, backedge) = (layout.span.header, layout.span.backedge);
    let leave = match (row.stop, row.branch) {
        (Some(stop), _) => stop.leave(),
        (None, Some(Branch::Part(part))) => return Ok(Some(entry + run + part)),
        (None, Some(Branch::Pc(pc))) if (header..=backedge).contains(&pc) => {
            return Ok(Some(entry + starts[(pc - header) as usize]));
        }
        (None, Some(Branch::Pc(pc))) => HoleKind::Pc(pc),
        (None, None) => return Ok(None),
    };
    Ok(Some(entry + parts + leaves.index(layout, leave)?))
}

/// A linked body: its code, the table of its resume stubs, the code offset of each PC's first row
/// (for the PCs that have one, ascending), and the symbols its code names.
pub struct Linked {
    pub code: Vec<u8>,
    pub resumes: ResumeTable,
    pub entries: Vec<(u32, usize)>,
    pub symbols: Vec<SymbolSite>,
    /// The parameter registers whose Number guards the proven-arguments entry skips (`u64::MAX`: no such entry).
    pub number_guards: u64,
    /// The code offset of a loop region's proven entry (`region_proven_offset`); `None` for a body.
    pub proven_entry: Option<usize>,
    /// The body's row table for `jit-dump` (`row_map`): empty unless dumping.
    pub rows: String,
}

/// Lays the entry rows, rows, leave stubs and, for a loop region, resume stubs out as one code buffer
/// behind the entry thunk, with the table of the resume stubs. The hot code is the entry rows and the
/// body, which fall through to their successors; everything a guard, a miss or a branch out of the
/// region reaches (the leave rows, the exit routines and each exiting row's stub) is placed after it
/// (`place_rows`).
/// The hole words of the rows `link` places, in row order: the entry's, the body's, the leave rows' (`leaves` zero words), the
/// stubs', and the proven entry's, which starts at the index returned with them.
fn hole_words(
    entry: &[EntryRow],
    body: &[&Planned],
    leaves: usize,
    stubs: &[Stub],
    proven: &Option<Proven>,
) -> (Vec<[u64; HOLES]>, usize) {
    let mut holes: Vec<[u64; HOLES]> = entry.iter().map(|row| row.holes).collect();
    holes.extend(body.iter().map(|row| row.holes));
    holes.extend(std::iter::repeat_n([0; HOLES], leaves));
    holes.extend(stubs.iter().flat_map(Stub::holes));
    let proven_at = holes.len();
    holes.extend(proven.iter().flat_map(Proven::holes));
    (holes, proven_at)
}

/// The exits of the rows `link` places, in row order: the entry's, the body's, the leave rows' (none), the stubs' and the
/// proven entry's (none past its end).
fn row_exits(
    entry: &[EntryRow],
    body_exits: Vec<Vec<Target>>,
    leaves: usize,
    stubs: &[Stub],
    proven: &Option<Proven>,
    failed_row: usize,
) -> Vec<Vec<Target>> {
    entry
        .iter()
        .map(|row| row.exits(failed_row))
        .chain(body_exits)
        .chain(std::iter::repeat_with(Vec::new).take(leaves))
        .chain(stubs.iter().flat_map(|stub| stub.exits(failed_row)))
        .chain(std::iter::repeat_with(Vec::new).take(proven.as_ref().map_or(0, Proven::len)))
        .collect()
}

/// Links a region's planned rows: its entry, its body's rows, then its leaves, stubs and proven entry, in that order.
pub fn link(
    layout: &Layout,
    planned: &[Planned],
    labels: &[String],
) -> Result<Linked, Refusal> {
    let starts = row_starts(planned);
    let parts = body_parts(planned, &starts);
    let body: Vec<&Planned> = parts.iter().map(|(part, _)| *part).collect();
    let entry = entry_rows(layout, &layout.webs.entry_live(&layout.span), 0, layout.arg_key)?;
    let (g, n) = (entry.len(), body.len());
    let proven = Proven::new(layout, &entry);
    let (mut leaves, failed) = Leaves::open(layout)?;
    let targets = branch_targets(layout, &mut leaves, &starts, &parts, n, g)?;
    let (body_exits, routines) = certified_exits(layout, (planned, labels), &body, (g, n), &mut leaves)?;
    let stubs = link_stubs(layout, planned, g, &starts)?;
    let (holes, proven_at) = hole_words(&entry, &body, leaves.0.len(), &stubs, &proven);
    let failed_row = g + n + failed;
    let mut rows = placed_rows(&entry, &body, &leaves, &holes, &targets, failed_row);
    let jump = leave_row(jump_row());
    let (jumps, proven_row) = place_stubs_and_proven(
        layout,
        &mut rows,
        (&stubs[..], &jump, &holes[..]),
        &proven,
        (proven_at, failed_row),
    )?;
    place_linked(
        layout,
        (planned, &starts, labels),
        &entry,
        &body,
        (body_exits, routines),
        leaves.0.len(),
        &stubs,
        &proven,
        &rows,
        &jumps,
        (failed_row, proven_row),
    )
}

/// Places the resume stubs' rows and jumps (`place_stubs`), then the proven entry's rows after them: the stubs' jumps,
/// and the index of the proven entry's first row.
fn place_stubs_and_proven<'a>(
    layout: &Layout,
    rows: &mut Vec<Placed<'a>>,
    (stubs, jump, holes): (&'a [Stub], &'a Stencil, &'a [[u64; HOLES]]),
    proven: &Option<Proven>,
    (proven_at, failed_row): (usize, usize),
) -> Result<(Vec<Jump>, usize), Refusal> {
    let jumps = place_stubs(rows, stubs, jump, holes, failed_row);
    // A loop region's proven entry starts at its first row past the shape checks, which lead its entry rows (`entry_rows`).
    let proven_row = match layout.ending {
        Ending::Region => loop_shape_count(layout),
        Ending::Body => rows.len(),
    };
    place_proven(proven, rows, holes, proven_at)?;
    Ok((jumps, proven_row))
}

/// The row table a dumped body writes beside its code (`jit-dump`, `code-NNN.rows`): one line per body row, its hot code
/// range `[start, end)` in the code, the function and frame and bytecode PC its decoded row came from (`Layout::origins`, the
/// frame `-` for the caller's own), and what that row was (`labels`, the decoded row's kind, heap and step). A row's cold part
/// is placed after the hot code and is not in its range, so its cost shows as unmapped. Empty unless `labels` is.
fn row_map(
    layout: &Layout,
    planned: &[Planned],
    labels: &[String],
    (offsets, g): (&[usize], usize),
    body: &[&Planned],
) -> String {
    if labels.is_empty() {
        return String::new();
    }
    let owners = planned
        .iter()
        .enumerate()
        .flat_map(|(k, row)| std::iter::repeat_n(k, row.pre.len() + 1 + row.post.len()));
    let mut text = String::new();
    for (i, (owner, part)) in owners.zip(body).enumerate() {
        let start = offsets[g + i];
        let (frame, pc) = match layout.origins.get(owner) {
            Some(Origin::Caller(pc)) => (String::from("-"), *pc),
            Some(Origin::Inlined { frame, pc }) => (frame.to_string(), *pc),
            None => (String::from("-"), u32::MAX),
        };
        let label = labels.get(owner).map_or("", String::as_str);
        text.push_str(&format!(
            "{start}\t{}\t{}\t{frame}\t{pc}\t{label}\n",
            start + part.stencil.hot_len,
            layout.id,
        ));
    }
    text
}

/// The body's exit targets and routines (`exit_targets`), certified for the b-jit exits census (`checks_certificate::b_jit_exits`).
fn certified_exits(
    layout: &Layout,
    (planned, labels): (&[Planned], &[String]),
    body: &[&Planned],
    (g, n): (usize, usize),
    leaves: &mut Leaves,
) -> Result<(Vec<Vec<Target>>, Vec<Vec<u8>>), Refusal> {
    let (body_exits, routines) = exit_targets(layout, body, (g, g + n), leaves)?;
    certify_exits(layout, &body_exits, n);
    certify_exit_kinds(layout, planned, labels, body);
    Ok((body_exits, routines))
}

/// The body's exits summed by the kind of the row each part belongs to (`labels`) and by what the
/// exit is (`ExitClass`), for the census by row kind (`checks_certificate::b_jit_exit_kinds`).
fn certify_exit_kinds(layout: &Layout, planned: &[Planned], labels: &[String], body: &[&Planned]) {
    if labels.is_empty() {
        return;
    }
    let owners = planned
        .iter()
        .enumerate()
        .flat_map(|(k, row)| std::iter::repeat_n(k, row.pre.len() + 1 + row.post.len()));
    let mut kinds = std::collections::BTreeMap::<&str, [usize; 3]>::new();
    for (owner, part) in owners.zip(body) {
        let counts = kinds.entry(row_kind(labels.get(owner).map_or("?", String::as_str))).or_default();
        for exit in &part.exits {
            counts[exit_class(exit)] += 1;
        }
    }
    super::super::checks_certificate::b_jit_exit_kinds(layout.id, &kinds);
}

/// What an exit is, as the census counts it: 0 a guard that leaves the code (`Pc`, `At`), 1 the
/// status a helper left with (an effect, `Status`), 2 a fast arm's miss into its helper (`Ahead`).
/// `Entry` and `Return` are leave rows' kinds, which no body row exits to.
fn exit_class(exit: &HoleKind) -> usize {
    match exit {
        HoleKind::Pc(_) | HoleKind::At(_) | HoleKind::Entry | HoleKind::Return { .. } => 0,
        HoleKind::Status => 1,
        HoleKind::Ahead(_) => 2,
    }
}

/// The variant a Debug `Some(Variant...)` word names.
fn some_variant(word: &str) -> Option<&str> {
    let inner = word.strip_prefix("Some(")?;
    inner.split(|c: char| !c.is_alphanumeric() && c != '_').next()
}

/// The kind a row label (`kind heap step`, as Debug) names: its heap row's or step's variant where it
/// has one (a numeric `kind` is only a placeholder then), else its numeric kind.
fn row_kind(label: &str) -> &str {
    let mut words = label.splitn(2, ' ');
    let kind = words.next().unwrap_or("?");
    let rest = words.next().unwrap_or("");
    rest.split(' ')
        .find_map(some_variant)
        .filter(|name| !name.is_empty())
        .unwrap_or(kind)
}

/// Certifies the body's exit count over its `rows` compiled rows for the b-jit exits census
/// (`checks_certificate::b_jit_exits`), keyed by its function, kind and first PC.
fn certify_exits<T>(layout: &Layout, body_exits: &[Vec<T>], rows: usize) {
    super::super::checks_certificate::b_jit_exits(
        super::super::checks_certificate::CompiledCode {
            function: layout.id,
            region: matches!(layout.ending, Ending::Region),
            head: layout.entries.first().map_or(0, |&(pc, _)| pc),
        },
        body_exits.iter().map(Vec::len).sum(),
        rows,
    );
}

#[path = "link/linking.rs"]
pub mod linking;
use linking::*;

#[path = "link/linked.rs"]
pub mod linked;
use linked::*;
