//! The element frame for dense and typed accesses over stencil places.

use crate::bytecode::{Operand, Register};
use crate::layout::{
    JS_STEP_ARRAY_CHAIN_INDEX_FREE_ADDRESS, JS_STEP_ARRAY_MARK_BLOCK_COUNT,
    JS_STEP_ARRAY_MARK_BLOCKS, JS_STEP_ARRAY_RECORD_BASE, JS_STEP_BUFFER_RELOCATIONS,
    JS_STEP_STORE_WATCH, JS_STEP_TYPED_VIEW_DIRECTORY,
    JS_STEP_TYPED_VIEW_PAGES, STORE_WATCH_COUNTS,
};
use crate::places::on_place;
use crate::places::{Places, View, index_of};
use crate::staged::barrier::{MarkList, counted_store_unlogged};
use crate::staged::element_rows::ElementView;
use crate::staged::elements::{DenseView, live_view, prove_view};
use crate::staged::typed_view::{TypedRecords, prove_viewed};
use crate::staged::{Concrete, ElementFrame, Frame};
use crate::words::{HOLE_A, HOLE_B, payload, word_at};

impl<V: View> ElementFrame<Concrete> for Places<V> {
    /// The array records the activation's dispatch payload holds, where one is reserved: the stage
    /// binds to the payload, and its ids resolve through the reserved base (`JS_STEP_ARRAY_RECORD_BASE`).
    #[inline(always)]
    fn array_records(&mut self, stage: &mut Concrete) -> Option<()> {
        let dispatch = payload(&self.s);
        stage.bind_dispatch(dispatch);
        (word_at(dispatch, JS_STEP_ARRAY_RECORD_BASE) != 0).then_some(())
    }

    #[inline(always)]
    fn tagged_index_word(&mut self, stage: &mut Concrete, key: Operand) -> Option<u64> {
        let register = key.register_index()?;
        if self.place(register).code != crate::codes::MEM {
            return None;
        }
        Some(self.tagged(stage, register))
    }

    /// The int32 index of the key register: the place's int32 (`places::index_of`), as its low
    /// half; a key that is no int32 leaves at the miss edge.
    #[inline(always)]
    fn index_key(&mut self, _stage: &mut Concrete, key: Operand, _miss: ()) -> Option<u64> {
        let place = self.place(key.register_index()?);
        let index = on_place!(place, index_of(&self.s))?;
        Some(u64::from(index as u32))
    }

    /// The direct array's write barrier admits `value` unlogged (`barrier::counted_store_unlogged`
    /// over the array records' mark list): the rule of the interpreter's `Heap::array_store_unlogged`
    /// and the u-jit's `store_gate`. Any other store is the VM's.
    #[inline(always)]
    fn array_store_gate(
        &mut self,
        stage: &mut Concrete,
        base: u64,
        value: u64,
        miss: (),
    ) -> Option<()> {
        let list = MarkList {
            blocks: JS_STEP_ARRAY_MARK_BLOCKS,
            count: JS_STEP_ARRAY_MARK_BLOCK_COUNT,
        };
        counted_store_unlogged(
            stage,
            payload(&self.s) as u64,
            (JS_STEP_STORE_WATCH, STORE_WATCH_COUNTS),
            list,
            base,
            value,
            miss,
        )
    }

    /// The held index-free chain proof's word, through the dispatch payload's address of it
    /// (`JsStepDispatch::array_chain_index_free_address`).
    #[inline(always)]
    fn index_free_chain(&mut self, _stage: &mut Concrete) -> Option<u64> {
        let address = word_at(payload(&self.s), JS_STEP_ARRAY_CHAIN_INDEX_FREE_ADDRESS) as usize;
        Some(word_at(address, 0))
    }

    /// A typed array's element reads deliver the element's Value word (`typed_read_value`), as the rows' places hold.
    #[inline(always)]
    fn typed_values(&self) -> bool {
        self.view.typed_values()
    }

    /// Every b-jit body with an append row is enrolled on `space::INTEGRITY` (`Input::Integrity`), so its code retires when the ordinary-elements fact breaks.
    /// An entry-view row holds no object word and never takes `store_added`.
    #[inline(always)]
    fn rests_on_ordinary(&self) -> bool {
        self.view.entry_view().is_none()
    }

    #[inline(always)]
    fn proved_view(
        &mut self,
        stage: &mut Concrete,
        object: u64,
        writable: bool,
    ) -> Option<DenseView<u64>> {
        if !writable {
            return None;
        }
        if let Some(ElementView::Dense(view)) = self.view.entry_view() {
            return Some(view);
        }
        self.array_records(stage)?;
        prove_view(stage, object, true, ())
    }

    /// Supply the entry view or, for unspecialized reads, let the row demand records from this dispatch.
    /// Writable stores prove dense views via `proved_view` and typed stores use `TYPED_STORE_ROW`.
    #[inline(always)]
    fn kept_view(
        &mut self,
        stage: &mut Concrete,
        base: u64,
        writable: bool,
    ) -> Option<ElementView<u64>> {
        if let Some(view) = self.view.entry_view() {
            return Some(view);
        }
        if writable {
            return None;
        }
        stage.bind_dispatch(payload(&self.s));
        live_view(stage, base, false, || self.typed_records())
    }
}

impl<V: View> Places<V> {
    #[inline(always)]
    fn typed_records(&self) -> Option<TypedRecords<u64>> {
        let payload = payload(&self.s);
        let records = TypedRecords {
            directory: word_at(payload, JS_STEP_TYPED_VIEW_DIRECTORY),
            pages: word_at(payload, JS_STEP_TYPED_VIEW_PAGES),
            relocations: word_at(payload, JS_STEP_BUFFER_RELOCATIONS),
        };
        (records.directory != 0).then_some(records)
    }

    /// The typed view of the array in `register`, proved for the kind `native` the interpreter's record
    /// observed (`prove_typed_view` with the kind fixed): a value of another kind, or no typed array,
    /// leaves (`None`). An element row then reads or stores in place with no dispatch on the kind.
    #[inline(always)]
    pub(crate) fn proved_typed_view(
        &mut self,
        register: Register,
        native: crate::staged::typed_elements::NativeKind,
        writable: bool,
    ) -> Option<ElementView<u64>> {
        let mut stage = Concrete::from_hole(0);
        let base = Frame::tagged(self, &mut stage, register);
        let records = self.typed_records()?;
        prove_viewed(&mut stage, records, base, native, writable, ())
            .map(|viewed| ElementView::Typed(viewed.view()))
    }
}
