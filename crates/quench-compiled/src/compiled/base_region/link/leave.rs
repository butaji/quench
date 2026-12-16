//! The leave chain: spill and copy pieces, ending in a leave routine.

use super::*;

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
    let pieces = spill_pieces(spills)
        .chain(copy_pieces(copies))
        .chain(std::iter::once(Ok(tail)));
    // The tail's index must still fit the shared row identifier.
    if spills.len().saturating_add(copies.len()) > usize::from(u16::MAX) {
        return Err(Refusal::Layout);
    }
    let fragment = pieces.collect::<Result<Fragment, _>>()?;
    let rows = fragment.rows();
    let mut code = vec![0u8; crate::compiled::stitcher::room(&rows)];
    let (len, _) = crate::compiled::stitcher::place_rows(&mut code, 0, &rows, |_, _| {
        crate::compiled::stitcher::ResolvedExit::Address(0)
    });
    code.truncate(len);
    Ok(code)
}

/// The spill pieces of a leave chain: each place's register written back to its frame slot.
fn spill_pieces(spills: &[(Place, Register)]) -> impl Iterator<Item = Result<Piece, Refusal>> {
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
            Ok(Piece::new(stencil, padded_holes([frame_slot(*register)]), None))
        })
}

/// The copy pieces of a leave chain: each copy's source word moved to its destination's frame slot.
fn copy_pieces(copies: &[(Register, Register)]) -> impl Iterator<Item = Result<Piece, Refusal>> {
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
            Ok(Piece::new(stencil, padded_holes([frame_slot(*dst), frame_slot(*src)]), None))
        })
}
