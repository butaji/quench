//! The proof state of a row: what the body and entry prove held, and the meet of two paths' proofs.

use super::*;

/// What one row runs knowing: the registers whose value was proved a direct object, by the register that
/// defined the value (a copy's proof is its source's), the subset an access in the body proved (`established`,
/// so `objects` minus `established` is the entry seed's alone), the copies still holding their source's value, and the
/// class-typed receivers whose exact shape and prototype link hold here: the entry proved them, or a held read checked
/// them, and no row since may change an object's shape (`may_reshape`). `loop_held`: every loop-invariant receiver whose
/// entry checked its exact shape, killed with `shapes`; the only shapes an access may leave unkilled
/// (`shape_hit`). `stores`: the entry checked that the run stores
/// specialized (`guard::stores`), and no row since has run code that could rewrite that word (`runs_code`): a store the
/// proofs admit needs no test of its own. `released`: a call on some path cleared `stores`, and no store re-read the word
/// since (`Decoded::recheck`).
/// `layouts`: the set of layouts each direct object holds, of a loop receiver the entry proved, a class receiver the entry
/// proved, a typed read of a slot whose every value has one of the layouts proved, a call's return (`returns::called`) or an
/// arena store's after layout (`relaid`), keyed by the register that holds the value and read through `layout`. A single
/// layout is a set of one; a join of two paths holds their union (`meet_layouts`). A row is flat where every layout of its
/// receiver's set places the read as its site expects (`flat_layouts`).
#[derive(Clone, Default, PartialEq)]
pub(super) struct Proved {
    /// Boolean words proved on every path, independently of their polarity.
    pub(super) booleans: Vec<Register>,
    pub(super) objects: Vec<Register>,
    pub(super) established: Vec<Register>,
    pub(super) copies: Vec<(Register, Register)>,
    pub(super) shapes: Vec<Register>,
    pub(super) loop_held: Vec<Register>,
    pub(super) layouts: Vec<(Register, LayoutSet)>,
    pub(super) stores: bool,
    pub(super) released: bool,
}

impl Proved {
    /// The register whose value `register` holds: its source where it is a live copy.
    pub(super) fn root(&self, register: Register) -> Register {
        self.copies
            .iter()
            .find(|(copy, _)| *copy == register)
            .map_or(register, |(_, source)| *source)
    }

    pub(super) fn holds(&self, register: Register) -> bool {
        self.objects.contains(&self.root(register))
    }

    /// The layouts the direct object `register` holds is one of, where a typed read or an entry proved them.
    pub(super) fn layout(&self, register: Register) -> Option<LayoutSet> {
        let root = self.root(register);
        self.layouts
            .iter()
            .find(|(held, _)| *held == root)
            .map(|(_, layouts)| *layouts)
    }

    /// `register` written: its proof, its copy and the copies of its old value go.
    pub(super) fn write(&mut self, register: Register) {
        self.booleans.retain(|held| *held != register);
        self.objects.retain(|held| *held != register);
        self.established.retain(|held| *held != register);
        self.shapes.retain(|held| *held != register);
        self.loop_held.retain(|held| *held != register);
        self.layouts.retain(|(held, _)| *held != register);
        self.copies
            .retain(|(copy, source)| *copy != register && *source != register);
    }
}

/// The meet of two paths' proofs: what both hold.
pub(super) fn meet(a: &Proved, b: &Proved) -> Proved {
    Proved {
        booleans: held_in_both(&a.booleans, &b.booleans),
        objects: held_in_both(&a.objects, &b.objects),
        established: held_in_both(&a.established, &b.established),
        copies: held_in_both(&a.copies, &b.copies),
        shapes: held_in_both(&a.shapes, &b.shapes),
        loop_held: held_in_both(&a.loop_held, &b.loop_held),
        layouts: meet_layouts(&a.layouts, &b.layouts),
        stores: a.stores && b.stores,
        released: a.released || b.released,
    }
}

/// The entries of `a` that `b` also holds, in `a`'s order.
pub(super) fn held_in_both<T: Copy + PartialEq, C: FromIterator<T>>(a: &[T], b: &[T]) -> C {
    a.iter().filter(|held| b.contains(held)).copied().collect()
}

/// The layouts both paths hold a register's direct object of, joined: the register may be of either path's layout
/// (`Lattice::join`), and it keeps a set only where the join names a layout (`Many` is unknown, so it is dropped).
pub(super) fn meet_layouts(a: &[(Register, LayoutSet)], b: &[(Register, LayoutSet)]) -> Vec<(Register, LayoutSet)> {
    a.iter()
        .filter_map(|&(register, layouts)| {
            let (_, other) = b.iter().find(|(held, _)| *held == register)?;
            let joined = layouts.join(*other);
            (joined != LayoutSet::TOP).then_some((register, joined))
        })
        .collect()
}

