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

impl Fragment {
    fn one(piece: Piece) -> Self {
        Self {
            pieces: vec![piece],
        }
    }

    /// `self`, then `next`: `next`'s branches move past the pieces of `self`.
    pub fn then(mut self, next: Fragment) -> Self {
        let shift = self.pieces.len();
        self.pieces
            .extend(next.pieces.into_iter().map(|piece| Piece {
                taken: piece.taken.map(|index| index + shift),
                ..piece
            }));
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

/// The stitch algebra over a family's planned pieces: a row names its piece by `RowRef::op`. `refused` is set by any
/// composite form a straight line cannot place; its image is then meaningless and `place_term` refuses it.
pub struct StencilAlgebra<'a> {
    pub pieces: &'a [Piece],
    refused: bool,
}

impl Algebra for StencilAlgebra<'_> {
    type Code = Fragment;
    fn row(&mut self, row: RowRef) -> Fragment {
        Fragment::one(self.pieces[usize::from(row.op)])
    }
    fn id(&mut self) -> Fragment {
        Fragment::default()
    }
    fn seq(&mut self, first: Fragment, then: Fragment) -> Fragment {
        first.then(then)
    }
    fn leave(&mut self) -> Fragment {
        Fragment::default()
    }
    /// A fact test's taken arm is the line, its miss the empty `leave`. A pure test has no stencil, and a miss arm
    /// that is code would be dropped: both are refused.
    fn branch(&mut self, test: Test, taken: Fragment, other: Fragment) -> Fragment {
        if matches!(test, Test::Pure) || !other.pieces.is_empty() {
            self.refused = true;
        }
        taken
    }
    fn loop_(&mut self, _trip: Trip, body: Fragment) -> Fragment {
        self.refused = true;
        body
    }
    /// No callee is planned into a straight line yet.
    fn call(&mut self, _function: FunctionId) -> Fragment {
        self.refused = true;
        Fragment::default()
    }
}

/// The image of `term` over `pieces` as one straight line, or `Refusal::Control` if `term` holds a form the line
/// cannot place (`StencilAlgebra`).
pub fn place_term(pieces: &[Piece], term: &Combinator) -> Result<Fragment, Refusal> {
    let mut algebra = StencilAlgebra {
        pieces,
        refused: false,
    };
    let fragment = map(&mut algebra, term);
    if algebra.refused {
        return Err(Refusal::Control);
    }
    Ok(fragment)
}

/// The fragment of `pieces` in order: piece `k` is the row `RowRef::new(k, 0)`, and the term is their sequence.
pub fn straight(pieces: &[Piece]) -> Result<Fragment, Refusal> {
    let rows = (0..pieces.len())
        .map(|index| u16::try_from(index).map(|op| RowRef::new(op, 0)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Refusal::Layout)?;
    place_term(pieces, &Combinator::sequence(rows.into_iter()))
}
