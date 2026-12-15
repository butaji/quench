//! Placing a linked body's rows in one code buffer: the entry thunk, the rows copied and patched
//! (`quench_bjit::Layout::copy_patch`), the exit stubs and routines behind them, and the symbolic fields
//! a loader fills.
use super::*;
use crate::aot_image::Symbol;
use crate::compiled::Refusal;
use quench_bjit::EXIT_STUB_LEN;

/// An AArch64 branch instruction: four bytes, its 26-bit immediate the last field ld64 relocates.
const BRANCH_INSTRUCTION_BYTES: usize = 4;
const BRANCH_IMMEDIATE_BITS: u32 = 26;
const BRANCH_IMMEDIATE_MASK: u32 = (1 << BRANCH_IMMEDIATE_BITS) - 1;

/// A run-time address a linked body names by symbol: the code offset of its absolute word, which the
/// loader fills (`Symbol`), where the code holds zero.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SymbolSite {
    pub offset: usize,
    pub symbol: Symbol,
    /// The hole's class (`quench_bjit::ABS64`, `ABS32` for a 32-bit immediate, or `BRANCH26` for an Apple AArch64 helper call,
    /// which the loader patches as a branch rather than a word).
    pub class: u8,
    /// The field's addend (`SymbolicField::addend`), which a PC-relative field (`REL32`) takes.
    pub addend: i64,
}

/// The symbol that hole `hole` of row `row` names in `symbols`, if it names one.
fn named_symbol(symbols: &[Symbolic], row: usize, hole: u32) -> Option<Symbol> {
    symbols
        .get(row)
        .into_iter()
        .flatten()
        .flatten()
        .find(|(index, _)| u32::from(*index) == hole)
        .map(|(_, symbol)| *symbol)
}

/// The symbolic fields of `rows` (`symbols` by row, the symbol of each row's named hole), at their code
/// offsets from the code's start, `head` bytes past the entry thunk; a field must be an absolute word.
fn symbol_sites(
    layout: &quench_bjit::Layout<'_>,
    symbols: &[Symbolic],
    head: usize,
) -> Result<Vec<SymbolSite>, Refusal> {
    layout
        .symbolic_fields(|row, hole| named_symbol(symbols, row, hole).is_some())
        .into_iter()
        .map(|field| -> Result<SymbolSite, Refusal> {
        // A value hole is an absolute word, a 32-bit immediate where the value is one (a guard's shape,
        // `Symbol::GuardShape`), or a PC-relative 32-bit field (`REL32`, the symbol's address less the field's);
        // Apple AArch64 names a helper call as a branch hole (`Reloc::Arm64Call`), which the loader patches in place.
        let symbol = named_symbol(symbols, field.row, field.hole).ok_or(Refusal::Link)?;
        if !matches!(field.class, quench_bjit::ABS64 | quench_bjit::ABS32 | quench_bjit::REL32 | quench_bjit::BRANCH26) {
            return Err(Refusal::Link);
        }
        Ok(SymbolSite { offset: head + field.offset, symbol, class: field.class, addend: field.addend })
    }).collect()
}

/// Copies the rows behind the thunk, then the exit routines and each stub, and patches each
/// row's exits to their targets, `exits` by row and exit kind (a leave row's start, or a stub);
/// the code is position independent, so the buffer can move to executable memory. The rows are
/// in layout order: the hot rows first, so nothing cold sits between them. Also the code offset of
/// each row and, for a loop region, of the resume thunk (`entry_resume`), which follows the stubs;
/// each resume stub's `jumps` is patched to its row.
/// Patches each jump's displacement to its target row (`patch_jump`), the rows starting at `head`.
fn patch_jumps(
    code: &mut [u8],
    head: usize,
    starts: &[usize],
    jumps: &[Jump],
) -> Result<(), Refusal> {
    for jump in jumps {
        patch_jump(
            code,
            head + starts[jump.row],
            starts[jump.target] as i64 - starts[jump.row] as i64,
        )?;
    }
    Ok(())
}

/// Clears the displacement field of each symbolic branch: it arrives carrying the stencil's placeholder displacement in its
/// immediate, which ld64 reads as an addend (`ARM64_RELOC_ADDEND` is what it would need); the loader patches the branch, so
/// its field starts at zero.
fn clear_branch_addends(code: &mut [u8], sites: &[SymbolSite]) -> Result<(), Refusal> {
    for site in sites {
        if site.class == quench_bjit::BRANCH26 {
            let field = code
                .get_mut(site.offset..site.offset + BRANCH_INSTRUCTION_BYTES)
                .ok_or(Refusal::Link)?;
            let word = u32::from_le_bytes(field.try_into().expect("four-byte instruction"));
            field.copy_from_slice(&(word & !BRANCH_IMMEDIATE_MASK).to_le_bytes());
        }
    }
    Ok(())
}

pub fn place_rows(
    ending: Ending,
    rows: &[Placed],
    (exits, routines): (&[Vec<Target>], &[Vec<u8>]),
    jumps: &[Jump],
    proven_row: usize,
    symbols: &[Symbolic],
) -> Result<(Vec<u8>, Vec<usize>, usize, Vec<SymbolSite>), Refusal> {
    let head = thunk_len(ending)?;
    let resume = resume_code(ending)?;
    // The rows' length and starts, known before any copy: the stubs and routines lie after the copied code, and the
    // exits' addresses (which the copy patches in) come from the starts.
    let layout = quench_bjit::layout(rows);
    let len = layout.code_len();
    let starts = layout.starts();
    let mut code = vec![0u8; head + len + tail_len(exits, routines, resume.len())];
    let (addresses, mut at) = route_exits(&mut code, head, len, (exits, routines), starts)?;
    let fallback = code.as_ptr() as usize;
    copy_rows(&mut code, head, &layout, &addresses, fallback);
    patch_jumps(&mut code, head, starts, jumps)?;
    let sites = symbol_sites(&layout, symbols, head)?;
    clear_branch_addends(&mut code, &sites)?;
    let proven_at = head + starts.get(proven_row).copied().unwrap_or(0);
    write_thunk(&mut code, ending, head, proven_at)?;
    code[at..at + resume.len()].copy_from_slice(resume);
    let resume_at = at;
    at += resume.len();
    code.truncate(at);
    Ok((
        code,
        layout.into_starts(head),
        resume_at,
        sites,
    ))
}

/// The entry-resume routine a region's thunk ends in, if its ending is a region's.
fn resume_code(ending: Ending) -> Result<&'static [u8], Refusal> {
    Ok(if ending == Ending::Region {
        &routine("entry_resume").map_err(|_| Refusal::Unlowered(None))?.code
    } else {
        &[]
    })
}

/// The bytes after the copied rows: the stubs, the routines and the resume routine.
fn tail_len(exits: &[Vec<Target>], routines: &[Vec<u8>], resume: usize) -> usize {
    let stubs = exits
        .iter()
        .flatten()
        .filter(|target| matches!(target, Target::External(_)))
        .count();
    routines.iter().map(Vec::len).sum::<usize>() + stubs * EXIT_STUB_LEN + resume
}

/// Appends the routines after the copied code (`head + len`), then returns the exits' addresses (which the copy
/// patches in) and the end of the routines.
fn route_exits(
    code: &mut Vec<u8>,
    head: usize,
    len: usize,
    (exits, routines): (&[Vec<Target>], &[Vec<u8>]),
    starts: &[usize],
) -> Result<(Vec<Vec<usize>>, usize), Refusal> {
    let base = code.as_mut_ptr() as usize;
    let (routine_at, at) = append_routines(code, head + len, routines);
    exit_addresses(code, (base + head, starts), at, (exits, &routine_at))
}

/// Copies the rows after the head, each exit taking its address from `addresses`, or `fallback` past them.
fn copy_rows(
    code: &mut [u8],
    head: usize,
    layout: &quench_bjit::Layout<'_>,
    addresses: &[Vec<usize>],
    fallback: usize,
) {
    // SAFETY: `place_rows` sized `code` for `layout.code_len()` bytes from `head`, disjoint from the rows' source. The
    // stubs and routines written above lie after the copied code, so the copy does not overlap them.
    unsafe {
        layout.copy_patch(code.as_mut_ptr().add(head), |row, kind| {
            addresses[row]
                .get(kind as usize)
                .copied()
                .unwrap_or(fallback)
        });
    }
}

/// Writes the region's thunk over the head of the code.
fn write_thunk(
    code: &mut [u8],
    ending: Ending,
    head: usize,
    proven_at: usize,
) -> Result<(), Refusal> {
    let thunk_bytes = thunk(ending, head, proven_at)?;
    debug_assert_eq!(thunk_bytes.len(), head);
    code[..head].copy_from_slice(&thunk_bytes);
    Ok(())
}

/// The rows of a linked region in placement order: its entry's rows, its body's, and its leaves', each
/// with its hole words; the body's rows take their branch targets.
#[quench_macros::test_visible]
pub(super) fn placed_rows<'a>(
    entry: &'a [EntryRow],
    body: &[&'a Planned],
    leaves: &'a Leaves,
    holes: &'a [[u64; HOLES]],
    targets: &[Option<usize>],
    failed_row: usize,
) -> Vec<Placed<'a>> {
    let (g, n) = (entry.len(), body.len());
    let mut rows: Vec<Placed> = Vec::with_capacity(g + n + leaves.0.len());
    rows.extend(entry.iter().enumerate().map(|(k, row)| Placed {
        stencil: row.stencil,
        hole: &holes[k],
        taken: row.taken(failed_row),
        cold: false,
    }));
    rows.extend(body.iter().enumerate().map(|(k, row)| Placed {
        stencil: row.stencil,
        hole: &holes[g + k],
        taken: targets[k],
        cold: row.cold,
    }));
    rows.extend(leaves.0.iter().enumerate().map(|(k, (_, stencil))| Placed {
        stencil,
        hole: &holes[g + n + k],
        taken: None,
        cold: false,
    }));
    rows
}
