//! A frame's element callouts (`ElementFrame`): what the element rows read back of the tier's
//! proofs of an array (its kept view, its record table, its key's int32) and the VM's own steps
//! behind the dense arm. Every default declines, leaving the row to the host path.

use super::element_rows::ElementView;
use super::elements::DenseView;
use super::{ArenaStage, ArithFrame, KeyedStore, PropertyFrame, value};
use crate::bytecode::{Atom, Operand, Register};

/// The element frame's contract for a stencil. Every element method refuses by default (`None`, the row's miss edge):
/// `kept_view`, `array_store_gate`, `index_free_chain` and `proved_view`/`keep_view`. `index_key`,
/// `index_offset` and `element_probed` carry the stage logic every frame shares (an int32 guard and
/// the fast-then-host join), so they are not overrides. `index_get_host` is declared on `PropertyFrame`,
/// which this trait extends, and refuses there (`None`); `stored` is the same fast-then-slow join as
/// `element_probed`. Neither is redeclared here, since a second declaration would make the call ambiguous.
pub trait ElementFrame<S: ArenaStage>: PropertyFrame<S> + ArithFrame<S> {
    /// Whether a store row its plan leaves takes the VM's store in place (`field_store`, `element_store`). A frame
    /// that keeps declining answers `false`, and the row stays unresolved.
    #[inline]
    fn general_stores(&self) -> bool {
        false
    }

    /// Whether a load row its plan leaves takes the VM's read in place (`field_load`, `element_load`). A frame
    /// that keeps declining answers `false`, and the row stays unresolved.
    #[inline]
    fn general_loads(&self) -> bool {
        false
    }

    /// The VM's indexed read of `base[key]` (`Vm::load_element_step`) into `destination`, a symbol key's getter in
    /// place as `field_load`'s. `None` where the frame has no host, or the read raised or pushed its getter.
    #[inline]
    fn element_load(
        &mut self,
        _stage: &mut S,
        _operands: [Operand; 2],
        _destination: Register,
    ) -> Option<(S::Word, Self::Fact)> {
        None
    }

    /// The VM's keyed store `store`: a placeholder word where it stored. `None` where the frame has no host, or the
    /// store raised, leaving the instruction to the interpreter.
    #[inline]
    fn element_store(&mut self, _stage: &mut S, _store: KeyedStore) -> Option<S::Word> {
        None
    }

    /// The dense view of the array `object` that the frame's array storage proofs
    /// hold, its readable elements, or its writable ones where `writable` (a store replacing in
    /// place). A proved span has a full-width length at most i32::MAX, origin zero or one
    /// and keeps its bounds check, which also proves the key's tag (`span_access`).
    #[inline]
    fn proved_view(
        &mut self,
        _stage: &mut S,
        _object: S::Word,
        _writable: bool,
    ) -> Option<DenseView<S::Word>> {
        None
    }

    /// The element `base[key]` reads where the frame's facts place it whole (a closed array literal's
    /// sealed word, or a value the frame keeps): no view and no guard. `None` where the frame holds no such
    /// plan, and the read takes its view.
    #[cfg(not(stencil_build))]
    #[inline]
    fn planned_element(
        &mut self,
        _stage: &mut S,
        _base: Register,
        _key: Operand,
    ) -> Option<S::Word> {
        None
    }

    /// The atom of the property an access at `key` names, where the frame proves the key a Static string that the
    /// program's key rule classifies named (`KeyRule::classify`): the access is then the named access of that atom
    /// (`element_rows::named_lookup`), with no key test. `None` where the frame proves no such key.
    #[cfg(not(stencil_build))]
    #[inline]
    fn named_key(&self, _key: Operand) -> Option<Atom> {
        None
    }

    /// The store of register `value` to `base[key]` where the frame's facts place the element whole (a closed
    /// array literal's sealed word at an index its key's fact bounds into the literal): one store, no view and
    /// no guard; the stored word. `None` where the frame holds no such plan, and the store takes its view.
    #[cfg(not(stencil_build))]
    #[inline]
    fn planned_element_store(
        &mut self,
        _stage: &mut S,
        _base: Register,
        _key: Register,
        _value: Register,
    ) -> Option<S::Word> {
        None
    }

    /// The test that the key of a store the frame's plan grows lies within the array's length (`ElementStore::grow`):
    /// within, the store writes in place (`planned_element_store`); past it, `grow_store` makes room. `None` where
    /// the plan grows nothing, and the store takes its ordinary path.
    #[cfg(not(stencil_build))]
    #[inline]
    fn growth_within(&self, _stage: &mut S) -> Option<S::Cond> {
        None
    }

    /// The store of register `value` past the length of a growing array (`growth_within` does not hold): the growth
    /// edge makes room for the key among the array's words and writes the element; the stored word. `None` where the
    /// frame grows nothing.
    #[cfg(not(stencil_build))]
    #[inline]
    fn grow_store(&mut self, _stage: &mut S, _value: Register) -> Option<S::Word> {
        None
    }

    /// The word of the held index-free chain proof (`heap::index_free_chain_link_address`): the
    /// encoded prototype link of `Array.prototype` while the proof covers its chain, else zero.
    /// An element store that adds an element in place (`elements::store_added`) matches the
    /// array's link against it. A proven own-only hole needs no chain lookup.
    /// Without either proof the store leaves to the VM.
    #[inline]
    fn index_free_chain(&mut self, _stage: &mut S) -> Option<S::Word> {
        None
    }

    /// The receiver shape the store's site proved keeps no hook (`Vm::lookup_clear_shape`): an element
    /// store that adds in place (`elements::store_added`) trusts a receiver of this exact shape with a
    /// null prototype link as it trusts the empty shape. `None` where the site proved none.
    #[inline]
    fn lookup_clear_shape(&mut self, _stage: &mut S) -> Option<S::Word> {
        None
    }

    /// The array records the element rows address (`elements::ArrayRecords`, resolved through the
    /// stage's arenas): a frame binds its stage to them, and `None` where it answers no element read.
    #[inline]
    fn array_records(&mut self, _stage: &mut S) -> Option<()> {
        None
    }

    /// An addition needs the live length and prototype even when a span proves replacement: the
    /// array records the frame binds for the addition.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn addition_records(&mut self, stage: &mut S) -> Option<()> {
        self.array_records(stage)
    }

    /// Whether the row rests on the ordinary-elements proof of its array (`Heap::holds_ordinary_elements`,
    /// a `space::INTEGRITY` dependency): a write through a backing reads no integrity bit, so an addition
    /// (`elements::store_added`) is made only under it. A frame that rests on none leaves additions.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn rests_on_ordinary(&self) -> bool {
        false
    }

    /// A wrapping element consumes only ToInt32 of the value. A frame
    /// may also produce that word by a total numeric conversion.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn wrapping_element(&mut self, stage: &mut S, operand: Operand) -> Option<S::Word> {
        self.held_int(stage, operand).map(super::Int32::word)
    }

    /// The tagged word of an element access's key operand; a register's by default.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn key_word(&mut self, stage: &mut S, key: Operand) -> Option<S::Word> {
        Some(self.tagged(stage, key.register_index()?))
    }

    /// The original tagged key if the frame would require an int32 tag
    /// before indexing. Unboxed places can have different conversions.
    #[inline]
    fn tagged_index_word(&mut self, _stage: &mut S, _key: Operand) -> Option<S::Word> {
        None
    }

    /// The int32 index of an element access's key operand, as its low half; a key that is no
    /// int32 leaves at `miss`. A frame that proved the key's representation reads it back.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn index_key(&mut self, stage: &mut S, key: Operand, miss: S::Miss) -> Option<S::Word> {
        let bits = self.key_word(stage, key)?;
        let int = value::is_kind(stage, bits, value::Kind::Int32);
        stage.guard(int, miss)?;
        Some(stage.and_imm(bits, u64::from(u32::MAX)))
    }

    /// `index_key` as one unsigned compare of the word past the int32 tag
    /// (`Value::int_key_offset`): the tag, sign and range test at once, the offset the index. A
    /// negative int32, which no backing holds, leaves here rather than at the bounds test.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn index_offset(&mut self, stage: &mut S, key: Operand, miss: S::Miss) -> Option<S::Word> {
        let bits = self.key_word(stage, key)?;
        let offset = value::int_payload(stage, bits);
        let over = stage.ugt_imm(offset, u64::from(i32::MAX as u32));
        let index = stage.not(over);
        stage.guard(index, miss)?;
        Some(offset)
    }

    /// Whether a read with no kept view reads every backing of a direct array in place
    /// (`elements::any_backing_element`: wide, narrow and double), as the interpreter's frame
    /// does; a frame that keeps views proves the wide one alone (`prove_view`).
    #[inline]
    fn reads_any_backing(&self) -> bool {
        false
    }

    /// Whether a typed element a kept view reads is its `Value` word (`typed_read_value`) rather
    /// than its Number's `f64` word (`typed_read`): a frame whose registers hold values (the
    /// interpreter's lane) takes the value, so an int32 element stays an int32; a tier that keeps
    /// the Number unboxed takes the `f64`.
    #[inline]
    fn typed_values(&self) -> bool {
        false
    }

    /// The view of the array `base` an earlier access proved, or its loop's entering edge did for
    /// a typed array, which no storage change has retired; a view proved writable answers a read too.
    #[inline]
    fn kept_view(
        &mut self,
        _stage: &mut S,
        _base: S::Word,
        _writable: bool,
    ) -> Option<ElementView<S::Word>> {
        None
    }

    /// Records the dense view an element access proved of the array `base`.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn keep_view(
        &mut self,
        _stage: &mut S,
        _base: S::Word,
        _writable: bool,
        _view: DenseView<S::Word>,
    ) {
    }

    /// Continues where a store of `value` into the array `base` needs no barrier log, for a
    /// value whose type the frame did not prove immediate; a frame with no gate leaves at `miss`.
    #[inline]
    fn array_store_gate(
        &mut self,
        _stage: &mut S,
        _base: S::Word,
        _value: S::Word,
        _miss: S::Miss,
    ) -> Option<()> {
        None
    }

    /// What `fast` reads from the proved view, which leaves at the edge it is given (a hole, or
    /// an index past the backing); where it misses, `host` instead, and past the join only what
    /// both prove holds.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    fn element_probed(
        &mut self,
        stage: &mut S,
        miss: S::Miss,
        fast: impl FnOnce(&mut S, &mut Self, S::Miss) -> Option<S::Word>,
        host: impl FnOnce(&mut S, &mut Self, S::Miss) -> Option<S::Word>,
    ) -> Option<S::Word> {
        match fast(stage, self, miss) {
            Some(word) => Some(word),
            None => host(stage, self, miss),
        }
    }
}
