use super::super::LaneHelper;
use super::call_plan::DirectFacts;
use super::declared::EntryGuard;
use super::*;
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_bjit::{HOLES, call, padded_holes};

pub(crate) mod entry;
pub(crate) mod place;
use entry::guard_mask;
pub(crate) use entry::{EntryRow, INT32_BIT, entry_rows};
pub(crate) mod exits;
pub(crate) mod proven;
pub(crate) use exits::Target;
use exits::{Leave, Leaves, append_routines, exit_addresses, exit_targets};
pub(crate) use place::SymbolSite;
pub(crate) use place::place_rows;
use place::placed_rows;
use proven::Proven;

/// `jmp rel32`: a resume stub's last row, which jumps to its PC's first row.
#[cfg(target_arch = "x86_64")]
pub(crate) use quench_bjit::stub::JMP_REL32;
#[cfg(target_arch = "x86_64")]
pub(crate) const JUMP_LEN: usize = quench_bjit::JMP_REL32_LEN;
/// `b`: a resume stub's last row, which branches to its PC's first row.
#[cfg(target_arch = "aarch64")]
pub(crate) const JUMP_LEN: usize = quench_bjit::patch::INSN_BYTES;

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
fn patch_jump(code: &mut [u8], at: usize, delta: i64) -> Result<(), String> {
    let displacement = (delta - JUMP_LEN as i64) as i32;
    code[at + 1..at + JUMP_LEN].copy_from_slice(&displacement.to_le_bytes());
    Ok(())
}

/// Patches the jump at `at` of `code` to a row `delta` bytes from the jump's start (AArch64: the
/// `b`'s displacement counts from its own start).
#[cfg(target_arch = "aarch64")]
fn patch_jump(code: &mut [u8], at: usize, delta: i64) -> Result<(), String> {
    let insn = quench_bjit::patch::patch_branch(
        quench_bjit::stub::A64_B,
        quench_bjit::class::BRANCH26,
        delta,
    )
    .map_err(|error| format!("resume jump: {error:?}"))?;
    code[at..at + JUMP_LEN].copy_from_slice(&insn.to_le_bytes());
    Ok(())
}

/// How a region hands back its result: a loop region stores its word through the entry's result
/// pointer and returns status 0, or, where a call it made ended the run (`Leave::Status`), that call's
/// status; a function body returns its status and word in two registers, as a lane body does
/// (`lane_body_abi`), a leave with status `NATIVE_JS_STOPPED`.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Ending {
    Region,
    Body,
}

impl Ending {
    /// The row of a backward jump: a loop region counts the edge in its entry record
    /// (`JumpPoll`); a function body has no such record, so it only polls (`JumpWatch`).
    /// The one place a poll row is chosen, so no body can reach the counting one.
    pub(crate) fn poll(self) -> Kind {
        match self {
            Self::Region => Kind::JumpPoll,
            Self::Body => Kind::JumpWatch,
        }
    }

    /// The helper a call row runs: a body's call is made on the activation its native frame runs
    /// (`LaneHelper::Call`), a loop region's on the lane's own (`LaneHelper::RegionCall`).
    pub(crate) fn call_helper(self) -> LaneHelper {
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
pub(crate) use crate::compiled::stitcher::routine;

/// The entry thunk, its calls to the first row (at `rows_at`) patched. A body's is followed by its row entry
/// (`entry_rows`, at `rows_entry_offset`), which calls the same first row, and its proven-arguments entry (a second
/// `entry_rows`, at `proven_entry_offset`), which calls the row at `proven_at`: the first row past the Number guards.
pub(crate) fn thunk(ending: Ending, rows_at: usize, proven_at: usize) -> Result<Vec<u8>, String> {
    let mut code = Vec::new();
    let names: Vec<(&'static str, usize)> = match ending {
        Ending::Region => vec![("entry_thunk", rows_at)],
        Ending::Body => vec![
            ("entry_body", rows_at),
            ("entry_rows", rows_at),
            ("entry_rows", proven_at),
        ],
    };
    for (name, target) in names {
        let stencil = routine(name)?;
        let start = code.len();
        code.resize(start + stencil.code.len(), 0);
        crate::compiled::stitcher::place_routine(&mut code, start, stencil, &[0; HOLES], target)
            .map_err(|error| format!("entry thunk: {error}"))?;
    }
    Ok(code)
}

/// The length of the entry thunk `thunk` builds for `ending`, without building it: the routines it copies
/// (in the same order), whose lengths its patches never change. `place_rows` checks it against the built thunk.
pub(crate) fn thunk_len(ending: Ending) -> Result<usize, String> {
    let names: &[&str] = match ending {
        Ending::Region => &["entry_thunk"],
        Ending::Body => &["entry_body", "entry_rows", "entry_rows"],
    };
    names
        .iter()
        .try_fold(0, |len, name| Ok(len + routine(name)?.code.len()))
}

/// Where a body's row entry (`entry_rows`) lies in its code: past `entry_body`, which starts it.
pub(crate) fn rows_entry_offset() -> Option<usize> {
    routine("entry_body").ok().map(|stencil| stencil.code.len())
}

/// Where a body's proven-arguments row entry lies in its code: past `entry_body` and the row entry (`entry_rows`).
pub(crate) fn proven_entry_offset() -> Option<usize> {
    Some(rows_entry_offset()? + routine("entry_rows").ok()?.code.len())
}

/// The row entries of a body whose code lies at `base` (`EntryCell::rows`, `proven`), with its guard and `this` facts.
pub(crate) fn row_entries(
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
pub(crate) fn leave_chain(
    spills: &[(Place, Register)],
    copies: &[(Register, Register)],
    tail: &'static str,
    leave: [u64; HOLES],
) -> Result<Vec<u8>, String> {
    let mut chain = spill_chain(spills)?;
    chain.extend(copy_chain(copies)?);
    chain.push((routine(tail)?, leave));
    let rows: Vec<Placed> = chain
        .iter()
        .map(|(stencil, hole)| Placed {
            stencil: *stencil,
            hole,
            taken: None,
            cold: false,
        })
        .collect();
    let mut code = vec![0u8; crate::compiled::stitcher::room(&rows)];
    let (len, _) = crate::compiled::stitcher::place_rows(&mut code, 0, &rows, |_, _| {
        crate::compiled::stitcher::Exit::Address(0)
    });
    code.truncate(len);
    Ok(code)
}

/// The spill rows of a leave chain: each place's register written back to its frame slot.
fn spill_chain(
    spills: &[(Place, Register)],
) -> Result<Vec<(&'static Stencil, [u64; HOLES])>, String> {
    let mut chain = Vec::new();
    for (place, register) in spills {
        let row = numeric::Row {
            kind: Kind::Spill,
            dst: Place::Mem,
            a: *place,
            b: Place::Mem,
            speculate: false,
        };
        chain.push((
            numeric::stencil(row)?,
            padded_holes([u64::from(*register) * SLOT]),
        ));
    }
    Ok(chain)
}

/// The copy rows of a leave chain: each copy's source word moved to its destination's frame slot.
fn copy_chain(
    copies: &[(Register, Register)],
) -> Result<Vec<(&'static Stencil, [u64; HOLES])>, String> {
    let mut chain = Vec::new();
    for (dst, src) in copies {
        let row = numeric::Row {
            kind: Kind::Move,
            dst: Place::Mem,
            a: Place::Mem,
            b: Place::Mem,
            speculate: false,
        };
        chain.push((
            numeric::stencil(row)?,
            padded_holes([u64::from(*dst) * SLOT, u64::from(*src) * SLOT]),
        ));
    }
    Ok(chain)
}

#[path = "link/layout.rs"]
mod layout;
pub(crate) use layout::{Layout, spill_list};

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
) -> Result<Option<usize>, String> {
    let (header, backedge) = (layout.span.header, layout.span.backedge);
    let leave = match (row.stop, row.branch) {
        (Some(stop), _) => stop.leave(),
        (None, Some(Branch::Part(part))) => return Ok(Some(entry + run + part)),
        (None, Some(Branch::Pc(pc))) if (header..=backedge).contains(&pc) => {
            return Ok(Some(entry + starts[(pc - header) as usize]));
        }
        (None, Some(Branch::Pc(pc))) => Leave::Pc(pc),
        (None, None) => return Ok(None),
    };
    Ok(Some(entry + parts + leaves.index(layout, leave)?))
}

/// A linked body: its code, the table of its resume stubs, the code offset of each PC's first row
/// (for the PCs that have one, ascending), and the symbols its code names.
pub(crate) struct Linked {
    pub(crate) code: Vec<u8>,
    pub(crate) resumes: ResumeTable,
    pub(crate) entries: Vec<(u32, usize)>,
    pub(crate) symbols: Vec<SymbolSite>,
    /// The parameter registers whose Number guards the proven-arguments entry skips (`u64::MAX`: no such entry).
    pub(crate) number_guards: u64,
    /// The body's row table for `jit-dump` (`row_map`): empty unless dumping.
    pub(crate) rows: String,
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

/// Links a region's planned rows: its entry, its body's rows, and its leaves, placed behind the body in the order the
/// leave rows, then each stub's rows and jump (`place_stubs`), then the proven entry's.
pub(crate) fn link(
    layout: &Layout,
    planned: &[Planned],
    labels: &[String],
) -> Result<Linked, String> {
    let starts = row_starts(planned);
    let parts = body_parts(planned, &starts);
    let body: Vec<&Planned> = parts.iter().map(|(part, _)| *part).collect();
    let entry = entry_rows(layout, &layout.webs.entry_live(&layout.span), 0)?;
    let (g, n) = (entry.len(), body.len());
    let proven = Proven::new(layout, &entry);
    let (mut leaves, failed) = Leaves::open(layout)?;
    let targets = branch_targets(layout, &mut leaves, &starts, &parts, n, g)?;
    let (body_exits, routines) = certified_exits(layout, &body, (g, n), &mut leaves)?;
    let stubs = link_stubs(layout, planned, g, &starts)?;
    let (holes, proven_at) = hole_words(&entry, &body, leaves.0.len(), &stubs, &proven);
    let failed_row = g + n + failed;
    let mut rows = placed_rows(&entry, &body, &leaves, &holes, &targets, failed_row);
    let jump = leave_row(jump_row());
    let (jumps, proven_row) = place_stubs_and_proven(
        &mut rows,
        (&stubs[..], &jump, &holes[..]),
        &proven,
        (proven_at, failed_row),
    )?;
    let (code, offsets, thunk, sites) = place_linked(
        layout,
        &entry,
        &body,
        (body_exits, routines),
        leaves.0.len(),
        &stubs,
        &proven,
        &rows,
        &jumps,
        (failed_row, proven_row),
    )?;
    Ok(Linked {
        code,
        resumes: ResumeTable::of(thunk, &stubs, &jumps, &offsets)?,
        entries: linked_entries(layout, planned, &starts, &offsets, g),
        symbols: sites,
        number_guards: proven.as_ref().map_or(u64::MAX, |_| guard_mask(&entry)),
        rows: row_map(layout, planned, labels, (&offsets, g), &body),
    })
}

/// Places the resume stubs' rows and jumps (`place_stubs`), then the proven entry's rows after them: the stubs' jumps,
/// and the index of the proven entry's first row.
fn place_stubs_and_proven<'a>(
    rows: &mut Vec<Placed<'a>>,
    (stubs, jump, holes): (&'a [Stub], &'a Stencil, &'a [[u64; HOLES]]),
    proven: &Option<Proven>,
    (proven_at, failed_row): (usize, usize),
) -> Result<(Vec<Jump>, usize), String> {
    let jumps = place_stubs(rows, stubs, jump, holes, failed_row);
    let proven_row = rows.len();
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
    body: &[&Planned],
    (g, n): (usize, usize),
    leaves: &mut Leaves,
) -> Result<(Vec<Vec<Target>>, Vec<Vec<u8>>), String> {
    let (body_exits, routines) = exit_targets(layout, body, (g, g + n), leaves)?;
    certify_exits(layout, &body_exits);
    Ok((body_exits, routines))
}

/// Certifies the body's exit count for the b-jit exits census (`checks_certificate::b_jit_exits`).
fn certify_exits<T>(layout: &Layout, body_exits: &[Vec<T>]) {
    super::super::checks_certificate::b_jit_exits(
        layout.id,
        matches!(layout.ending, Ending::Region),
        body_exits.iter().map(Vec::len).sum(),
    );
}

#[path = "link/linking.rs"]
mod linking;
use linking::*;

#[path = "link/linked.rs"]
mod linked;
use linked::*;
#[cfg(test)]
pub(crate) mod tests;
