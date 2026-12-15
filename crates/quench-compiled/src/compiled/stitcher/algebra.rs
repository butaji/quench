//! The b-jit stitcher as an instance of the row algebra (`quench_rows::algebra`). A row's image is its piece: its
//! stencil, its hole words and the piece it branches to, indexed within its fragment. `seq` places one fragment after
//! another and moves its branches with it (the hole relocation). `branch`, `loop_` and `call` are the composite
//! emitters of the stitch: a fact test is proven at its edge, so its miss exits are the taken arm's own pieces, and
//! `leave` is empty; a loop's back edge is a branch inside its body; a call is the fragment the family planned for its
//! callee. A pure branch has no stencil yet: the planner emits only fact tests, so its arms are not stitched.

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

/// The stitch algebra over a family's planned pieces: a row names its piece by `RowRef::op`, and a call names the
/// fragment its callee was planned as, by `FunctionId`.
pub struct StencilAlgebra<'a> {
    pub pieces: &'a [Piece],
    pub calls: &'a [Fragment],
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
    fn branch(&mut self, _test: Test, taken: Fragment, _other: Fragment) -> Fragment {
        taken
    }
    fn loop_(&mut self, _trip: Trip, body: Fragment) -> Fragment {
        body
    }
    fn call(&mut self, function: FunctionId) -> Fragment {
        self.calls[function.0 as usize].clone()
    }
}

/// The fragment of `pieces` in order: piece `k` is the row `RowRef::new(k, 0)`, and the term is their sequence.
pub fn straight(pieces: &[Piece]) -> Result<Fragment, Refusal> {
    let rows = (0..pieces.len())
        .map(|index| u16::try_from(index).map(|op| RowRef::new(op, 0)))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|_| Refusal::Layout)?;
    let term = Combinator::sequence(rows.into_iter());
    Ok(map(
        &mut StencilAlgebra {
            pieces,
            calls: &[],
        },
        &term,
    ))
}
