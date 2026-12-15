//! The entry thunk of a region or body, its length, and the offsets its entries lie at.

use super::*;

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
