//! Arena ids as staged code sees them: an `Id<W, F>` names a record of family `F` (a run of the
//! element arena, an extras record, a layout entry, a property-value run, an environment run) by
//! its index, and the one way to an address is `Id::resolve`, the family's table base plus the
//! index times its stride. A word loaded from an id field is an `Id`, never an address
//! (`load_id`), and `ArenaStage::table` takes a `Resolve` only this module makes, so no staged code
//! can add a field offset to an id or reach a table base around its family: reading an id as a
//! pointer does not compile.

use super::super::{Stage, Table};
use super::super::super::region::Access;
use std::marker::PhantomData;

/// The proof that a table base is read by `Id::resolve`: `Stage::table`'s second argument, which
/// nothing outside this module constructs.
#[derive(Clone, Copy)]
pub struct Resolve(());

/// A stage that knows the arena tables: the only stage an arena id resolves on (`Id::resolve`).
pub trait ArenaStage: Stage {
    /// Whether `target`, an encoded prototype link (`ProtoLink::bits`), lies on the prototype chain
    /// of the object record `object`, as `(decided, holds)`: at most `max_depth` links past the
    /// first are followed, and a link naming no object
    /// record (a proxy, an array, a function) or a longer chain leaves it undecided, for the
    /// caller's residual. The default unrolls the walk, one nested conditional per link, as a
    /// specializer emits it; a stage that knows its words loops.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn walk_prototypes(
        &mut self,
        object: Self::Word,
        target: Self::Word,
        max_depth: u32,
    ) -> (Self::Cond, Self::Cond)
    where
        Self: Sized,
    {
        super::super::super::object::walk_prototypes(self, object, target, max_depth)
    }
    /// The base of `table`. Only `Id::resolve` calls it: `Resolve` is its proof, which no other
    /// code can make, so a table base is reached through a family's id and nowhere else.
    fn table(&mut self, table: Table, resolve: Resolve) -> Self::Word;
}

/// A record family an arena id names: the table its ids index and the bytes one index step covers.
pub trait Family: Copy {
    /// The table whose base index zero names.
    const TABLE: Table;
    /// Bytes per index.
    const STRIDE: u64;
    /// Exclusive bound guaranteed by the arena for every live id, when known.
    const CAPACITY: Option<usize> = None;
}

/// Keep exactly the index bits a proven family can use. This is a decode,
/// never a bounds check. Unknown capacities retain the whole low word.
const fn index_mask(capacity: Option<usize>) -> u64 {
    match capacity {
        Some(n) if n.is_power_of_two() && n <= u32::MAX as usize => (n - 1) as u64,
        _ => u32::MAX as u64,
    }
}

/// The id of a record of family `F`, as the word `W` of a stage. Opaque: only `resolve` reads it.
#[derive(Clone, Copy)]
pub struct Id<W, F: Family> {
    index: W,
    family: PhantomData<F>,
}

impl<W: Copy, F: Family> Id<W, F> {
    /// The address of the record this id names: the family's table base plus the index times the
    /// stride. The one place a staged id becomes an address.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn resolve<S: ArenaStage<Word = W>>(self, stage: &mut S) -> W {
        let offset = stage.mul_imm(self.index(), F::STRIDE);
        let base = family_base::<S, F>(stage);
        stage.add(base, offset)
    }

    /// The index word, for a check against the family's own table (never an address).
    pub(crate) fn index(self) -> W {
        self.index
    }
}

/// The base of family `F`'s table: zero where the heap has none, which a caller guards before a resolve.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub fn family_base<S: ArenaStage, F: Family>(stage: &mut S) -> S::Word {
    stage.table(F::TABLE, Resolve(()))
}

/// A record field that holds an id of family `F` as a `u32`: its offset, readable only by
/// `load_id`, so no raw load reads it as anything but an id.
#[derive(Clone, Copy)]
pub struct IdField<F: Family> {
    offset: i32,
    family: PhantomData<F>,
}

impl<F: Family> IdField<F> {
    /// The field at byte `offset` of its record.
    pub const fn at(offset: usize) -> Self {
        Self { offset: offset as i32, family: PhantomData }
    }
}

/// The id the field `field` of the record at `record` holds.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn load_id<S: Stage, F: Family>(stage: &mut S, at: Access, record: S::Word, field: IdField<F>) -> Id<S::Word, F> {
    Id { index: stage.load_u32(at, record, field.offset), family: PhantomData }
}

/// The id a word's low half holds, where an edge has proved the word names one of family `F` (an
/// untagged payload word, a tagged environment storage once its tag is tested).
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn id_of_bits<S: Stage, F: Family>(stage: &mut S, bits: S::Word) -> Id<S::Word, F> {
    let mask = const { index_mask(F::CAPACITY) };
    id_of_index(stage.and_imm(bits, mask))
}

/// An id made from an index the stage computed (an id read from an image word or a frame
/// column), where the producer states the family.
#[cfg_attr(not(quench_unoptimized), inline(always))]
pub(crate) fn id_of_index<W, F: Family>(index: W) -> Id<W, F> {
    Id { index, family: PhantomData }
}

#[cfg(test)]
#[test]
fn family_decode_preserves_wide_offsets() {
    use crate::staged::{concrete::Concrete, elements::ArrayRecords, object::ObjectRecords};

    assert_eq!(index_mask(None), u64::from(u32::MAX));
    assert_eq!(index_mask(Some(3)), u64::from(u32::MAX));
    fn check<F: Family>() {
        let stage = &mut Concrete::over(Default::default());
        let base = family_base::<_, F>(stage);
        let last = F::CAPACITY.unwrap() as u64 - 1;
        assert_eq!(index_mask(F::CAPACITY), last);
        for index in [0, 1, last / 2, last] {
            let bits = 0xffff_abcd_0000_0000 | index;
            let id = id_of_bits::<_, F>(stage, bits);
            assert_eq!(id.index(), index);
            assert_eq!(id.resolve(stage), base + index * F::STRIDE);
        }
    }
    check::<ObjectRecords>();
    check::<ArrayRecords>();
}
