//! The b-jit stitcher as an instance of the row algebra (`quench_rows::algebra`). A row's image is its piece: its
//! stencil, its hole words and the piece it branches to, indexed within its fragment. `seq` places one fragment after
//! another and moves its branches with it (the hole relocation). A fact test is proven at its edge, so its taken arm is
//! the straight line and its miss is `leave`, which is empty. Every other composite form (a pure branch, a branch whose
//! miss arm is code, a loop's back edge, a call) has no stencil here: `place_term` refuses a term that contains one,
//! so it cannot be planned as a straight line.

use quench_bjit::{HOLES, Row, Stencil};
use quench_rows::algebra::{Algebra, map};
use quench_rows::{Combinator, FunctionId, RowRef, Test, Trip};

use crate::compiled::Refusal;

/// One planned row, owned: its stencil, its hole words, and the piece it branches to (an index into its fragment).
#[derive(Clone, Copy)]
pub struct Piece {
    pub stencil: &'static Stencil,
    pub hole: [u64; HOLES],
    pub taken: Option<usize>,
    /// Placed after every hot part (`quench_bjit::Row::cold`).
    pub cold: bool,
}

impl Piece {
    fn shifted(self, by: usize) -> Self {
        Self { taken: self.taken.map(|index| index + by), ..self }
    }

    pub fn new(stencil: &'static Stencil, hole: [u64; HOLES], taken: Option<usize>) -> Self {
        Self {
            stencil,
            hole,
            taken,
            cold: false,
        }
    }
}

/// Pieces in order, as one code: the value of every algebra image in the stitch.
#[derive(Clone, Default)]
pub struct Fragment {
    pub pieces: Vec<Piece>,
}

/// A leaf contributes one piece, so its relocation is exactly its prefix length.
/// Result's collection uses this same fold and stops at the first refused row.
impl FromIterator<Piece> for Fragment {
    fn from_iter<I: IntoIterator<Item = Piece>>(rows: I) -> Self {
        let pieces = rows.into_iter()
            .enumerate()
            .map(|(prefix, piece)| piece.shifted(prefix))
            .collect();
        Self { pieces }
    }
}

impl Fragment {
    /// `self`, then `next`: `next`'s branches move past the pieces of `self`.
    pub fn then(mut self, next: Fragment) -> Self {
        let shift = self.pieces.len();
        self.pieces
            .extend(next.pieces.into_iter().map(|piece| piece.shifted(shift)));
        self
    }

    /// The rows `place_rows` copies, each borrowing its hole words.
    pub fn rows(&self) -> Vec<Row<'_>> {
        self.pieces
            .iter()
            .map(|piece| Row {
                stencil: piece.stencil,
                hole: &piece.hole,
                taken: piece.taken,
                cold: piece.cold,
            })
            .collect()
    }
}

/// Each row names one piece. An unsupported form has no image in a straight line.
struct StencilAlgebra<'a>(&'a [Piece]);

impl Algebra for StencilAlgebra<'_> {
    type Code = Result<Fragment, Refusal>;

    fn row(&mut self, row: RowRef) -> Self::Code {
        self.run(std::iter::once(row))
    }

    fn run(&mut self, rows: impl Iterator<Item = RowRef>) -> Self::Code {
        rows.map(|row| self.0.get(usize::from(row.op)).copied().ok_or(Refusal::Layout))
            .collect()
    }

    fn id(&mut self) -> Self::Code {
        Ok(Fragment::default())
    }

    fn seq(&mut self, first: Self::Code, then: Self::Code) -> Self::Code {
        Ok(first?.then(then?))
    }

    fn leave(&mut self) -> Self::Code {
        self.id()
    }

    /// A fact test is already proven at its edge. Its miss must be empty.
    fn branch(&mut self, test: Test, taken: Self::Code, other: Self::Code) -> Self::Code {
        let taken = taken?;
        if matches!(test, Test::Pure) || !other?.pieces.is_empty() {
            return Err(Refusal::Control);
        }
        Ok(taken)
    }

    fn loop_(&mut self, _trip: Trip, _body: Self::Code) -> Self::Code {
        Err(Refusal::Control)
    }

    fn call(&mut self, _function: FunctionId) -> Self::Code {
        Err(Refusal::Control)
    }
}

/// Map a term through the same row fold used for straight runs.
pub fn place_term(pieces: &[Piece], term: &Combinator) -> Result<Fragment, Refusal> {
    map(&mut StencilAlgebra(pieces), term)
}

/// The fragment of `pieces` in order: piece `k` is the row `RowRef::new(k, 0)`, and the term is their sequence.
pub fn straight(pieces: &[Piece]) -> Result<Fragment, Refusal> {
    if pieces.len() > usize::from(u16::MAX) + 1 {
        return Err(Refusal::Layout);
    }
    let rows = (0..pieces.len()).map(|index| RowRef::new(index as u16, 0));
    StencilAlgebra(pieces).run(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    static EMPTY: Stencil = Stencil {
        code: std::borrow::Cow::Borrowed(&[]),
        relocs: Vec::new(),
        imm32: Vec::new(),
        tail: None,
        hot_len: 0,
    };

    #[test]
    fn direct_and_nested_runs_relocate_the_same_prefixes() {
        let pieces = [
            Piece::new(&EMPTY, [1; HOLES], Some(1)),
            Piece::new(&EMPTY, [2; HOLES], Some(0)),
            Piece::new(&EMPTY, [3; HOLES], None),
        ];
        let rows = [0, 1, 2].map(|op| RowRef::new(op, 0));
        let nested = Combinator::Seq(
            Box::new(Combinator::guard(5, Combinator::leaf(rows[0]))),
            Box::new(Combinator::sequence(rows[1..].iter().copied())),
        );
        let stream: Fragment = pieces.into_iter().collect();
        for block in [straight(&pieces).unwrap(), place_term(&pieces, &nested).unwrap(), stream] {
            let actual: Vec<_> = block.rows().iter().map(|row| (row.hole[0], row.taken)).collect();
            assert_eq!(actual, [(1, Some(1)), (2, Some(1)), (3, None)]);
        }
        let missing = Combinator::leaf(RowRef::new(3, 0));
        assert!(matches!(place_term(&pieces, &missing), Err(Refusal::Layout)));
    }

    #[test]
    fn a_refusal_does_not_request_the_next_stencil() {
        let rows = [Ok(Piece::new(&EMPTY, [0; HOLES], None)), Err(Refusal::Layout)]
            .into_iter()
            .chain(std::iter::once_with(|| panic!("unreachable producer")));
        assert!(matches!(rows.collect::<Result<Fragment, _>>(), Err(Refusal::Layout)));
    }
}
