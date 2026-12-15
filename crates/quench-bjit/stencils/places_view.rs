//! The loop-entry view of an element row: `Viewed` is the `View` of a row whose array the loop's entry
//! proved. The element rows run the staged `ElementRead` / `ElementWrite` through that frame
//! (`element_rows::step`), so an entry row and a dense row are one definition: the entry view replaces the
//! proof `prove_view` would make (`View::entry_view`), and every other answer (the key's int32, the store
//! gate, the replacement) is `Places`' own.
//!
//! An entry row's array is not a frame slot of its row: the hole the frame would name holds the
//! entry's site offset (or another operand), so `Viewed::tagged_override` answers the array register
//! with 0 and never loads it. Nothing reads that word: a kept view answers the access, and the
//! element rows' host path (`index_get_host`) is the trait default, which leaves.
//!
//! Holes: the dense entry read and store take the entry site at hole 1 (read) or 0 (store), the
//! typed rows the same site at hole 1 (read) or 0 (store), exactly as the hand rows read them.

use crate::bytecode::Register;
use crate::stage::stage_site;
use crate::words::word_at;
use crate::layout::{JS_STEP_LOOP_ENTRY, LOOP_ENTRY_ARRAY_COUNT_AT, TypedArrayKind};
use crate::places::View;
use crate::stage::StencilStage;
use crate::staged::element_rows::ElementView;
use crate::staged::elements::DenseView;
use crate::staged::typed_elements::NativeKind;
use crate::staged::{entry, proof::typed_view_entry_guard};
use crate::words::S;

/// The hole holding the site table an element access reads its shape facts from (a dense access's
/// stage; the entry rows' views are proved by the loop's entry, so they read no site table).
pub(crate) const ELEMENT_SITES: u8 = 3;

/// The loop entry's view of the array in register `array`: the array register answers 0 as its tagged word
/// (see the module docs), and `entry_view` is the view the entry proved.
#[derive(Clone, Copy)]
pub(crate) struct Viewed {
    /// The array register of the row; its frame slot is not read (see the module docs).
    array: Register,
    /// The entry's view of the array, proved by the loop's entering edge.
    view: ElementView<u64>,
}

impl Viewed {
    /// The view of the row's array in register `array`, which the loop entry proved as `view`.
    #[inline(always)]
    pub(crate) fn new(array: Register, view: ElementView<u64>) -> Self {
        Self { array, view }
    }
}

impl View for Viewed {
    type Plans = crate::staged::NoPlans;

    #[inline(always)]
    fn plans(&self) -> crate::staged::NoPlans {
        crate::staged::NoPlans
    }

    /// The array register answers 0: the entry row's array is not in its frame (see the module docs).
    #[inline(always)]
    fn tagged_override(&self, register: Register) -> Option<u64> {
        (register == self.array).then_some(0)
    }

    /// The loop entry's view answers every access of the row, a read and a store alike.
    #[inline(always)]
    fn entry_view(&self) -> Option<ElementView<u64>> {
        Some(self.view)
    }

    /// The entry row's typed reads take the trait's answer (`ElementFrame::typed_values`: the Number's word).
    #[inline(always)]
    fn typed_values(&self) -> bool {
        false
    }

    /// A view frame has no register file of its own (`CallFrame` is not reached through it).
    #[inline(always)]
    fn call_registers(&self, _s: &S) -> Option<u64> {
        None
    }
}

/// The dense view of the array whose entry words lie at the offset the site of hole `H` holds: the
/// backing `(values, length)` the loop's entry proved (`entry::entry_backing`).
#[inline(always)]
pub(crate) fn entry_dense<const H: u8>(payload: usize) -> ElementView<u64> {
    let mut stage = StencilStage::with_payload(H, payload as u64);
    let record = word_at(payload, JS_STEP_LOOP_ENTRY);
    let offset = stage_site(&mut stage);
    let (values, length) = entry::entry_backing(&mut stage, record, offset);
    ElementView::Dense(DenseView {
        values,
        length,
        packed: false,
        within: false,
        double: None,
        uncounted: false,
        origin: None,
    })
}

/// The native kind typed row `KIND` (counted from `first`) plans (`TypedArrayKind` in discriminant order).
#[inline(always)]
pub(crate) fn typed_kind<const KIND: u8>(first: u8) -> Option<NativeKind> {
    NativeKind::new(TypedArrayKind::ALL[usize::from(KIND - first)])
}

/// The typed view the loop's entry recorded for the array whose entry words lie at the offset of the site
/// at hole `at`, of the kind row `KIND` (counted from `first`) plans: the entry proved the kind once.
#[inline(always)]
pub(crate) fn entry_typed<const KIND: u8>(
    payload: usize,
    (at, first): (u8, u8),
) -> Option<ElementView<u64>> {
    let native = typed_kind::<KIND>(first)?;
    let mut stage = StencilStage::with_payload(at, payload as u64);
    let offset = stage_site(&mut stage);
    let record = word_at(payload, JS_STEP_LOOP_ENTRY);
    let values = entry::entry_word(&mut stage, record, offset);
    let length = entry::entry_word(&mut stage, record, offset + LOOP_ENTRY_ARRAY_COUNT_AT);
    Some(ElementView::Typed(
        typed_view_entry_guard((values, length), native).view(),
    ))
}
