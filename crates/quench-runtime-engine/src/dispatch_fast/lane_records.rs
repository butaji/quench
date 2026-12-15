//! Lane instruction, loop-site, indirect-slot and lane-view operations: the fields a record packs.

use super::*;
use crate::dispatch_fast::proof::Why;
use crate::dispatch_fast::rewrite;
use quench_runtime::code_dependencies::retire_site_feedback;
use quench_runtime::vm::engine_types::SpecializedRegion;

pub(super) const NOT_LEAF: LeafForm = quench_runtime::staged::call_leaf::NOT_LEAF;

/// Neither its receiver nor its captures (`CallEntry::Leaf`): it runs in its caller's context.
pub(super) const PLAIN_LEAF: LeafForm = quench_runtime::staged::call_leaf::PLAIN_LEAF;

/// Its captures and not its receiver (`CallEntry::CaptureLeaf`): the call makes the
/// environment its own and binds no receiver unless the leaf materializes.
pub(super) const CAPTURE_LEAF: LeafForm = quench_runtime::staged::call_leaf::CAPTURE_LEAF;

/// Its receiver, and maybe its captures (`CallEntry::ContextLeaf`): the call makes the
/// receiver and the environment its own.
pub(super) const CONTEXT_LEAF: LeafForm = quench_runtime::staged::call_leaf::CONTEXT_LEAF;

/// Its receiver and not its captures (`CallEntry::ThisLeaf`): the call binds the receiver
/// and keeps the caller's environment, which only a materialization makes the callee's.
pub(super) const THIS_LEAF: LeafForm = quench_runtime::staged::call_leaf::THIS_LEAF;

/// The bit of a call link the plain call proved (`script_call_prove_miss`): its target activates
/// plainly and takes the site's argument count, so `script_call_prove_miss` tests only the callee's
/// identity. The index is the link without it (`link_index`); a link without the bit is out of
/// range for `script_call_prove_miss`, which proves it first.
pub(super) const PLAIN_LINK: u16 = 1 << 15;

const _: () = assert!(
    SCRIPT_CALL_TARGETS[0] < PLAIN_LINK as usize && SCRIPT_CALL_TARGETS[1] < PLAIN_LINK as usize
);

/// Proves the plain form of the call record at `ip` (`PLAIN_LINK`). Setting the bit is a step of the site's callee
/// lattice (law 2): the code that read the site's call record retires, through the record's feedback owner
/// (`SpecializedRegion::site_owner`, the owner `Body::sites` enrolls by). A link that already has the bit steps nothing.
///
/// # Safety
/// `ip` is a call record of the running region.
#[inline(always)]
pub(super) unsafe fn prove_plain_link(cx: *mut LaneContext, ip: Ip, i: &LaneInstruction) {
    if i.call_link.get() & PLAIN_LINK != 0 {
        return;
    }
    i.call_link.set(i.call_link.get() | PLAIN_LINK);
    // SAFETY: the record belongs to the running region, whose first record is `base`.
    let owner = unsafe {
        let base = (*cx).base;
        SpecializedRegion::site_owner(base, ip.offset_from_unsigned(base))
    };
    retire_site_feedback(owner);
}

const _: () = assert!(std::mem::size_of::<LaneInstruction>() == 4 * std::mem::size_of::<u64>());

const _: () = assert!(
    std::mem::offset_of!(LaneInstruction, a) == 8
        && std::mem::offset_of!(LaneInstruction, call_link) + 2 <= 16
);

/// A `CallOperand::memo` that names no slot: no table holds this many.
pub(super) const NO_READ_MEMO: u32 = u32::MAX;

/// The kinds of hint a `FieldOperand::shape` holds in place of an exact shape. One table: each kind's
/// code is `NO_FIELD_RECEIVER` minus its discriminant, so the codes are distinct, and no object's exact
/// shape (`Object::exact_shape`, whose id bits never all hold) equals one, so an own-field hint read
/// (`LaneInstruction::field_hint`) misses them all.
#[derive(Clone, Copy)]
#[repr(u32)]
pub(super) enum HintCode {
    /// An inherited entry, its answer baked (`bake_hint_answer`).
    Inherited = 1,
    /// A monomorphic prototype-held read, its answer baked (`bake_hint_answer`).
    Holder = 2,
    /// An own constant (`Vm::own_constant_word_operands`).
    OwnConstant = 3,
    /// A getter's own-field return, its slot baked (`bake_hint_answer`).
    Getter = 4,
    /// A polymorphic read's prototype answers, one arm per receiver layout (`bake_arm`); the mode names their span.
    Arms = 5,
}

impl HintCode {
    /// The `FieldOperand::shape` code of this kind.
    pub(super) const fn shape(self) -> u32 {
        quench_runtime::vm::NO_FIELD_RECEIVER - self as u32
    }
}

/// The polymorphic arms hint (`HintCode::Arms`).
pub(super) const ARMS_HINT: u32 = HintCode::Arms.shape();
/// The lowest hint code: a `FieldOperand::shape` at or above it is a hint, not an exact shape.
pub(super) const FIRST_HINT_SHAPE: u32 = ARMS_HINT;
pub(super) const INHERITED_HINT: u32 = HintCode::Inherited.shape();
pub(super) const HOLDER_HINT: u32 = HintCode::Holder.shape();
pub(super) const OWN_CONSTANT_HINT: u32 = HintCode::OwnConstant.shape();
pub(super) const GETTER_HINT: u32 = HintCode::Getter.shape();

pub(super) use quench_runtime::vm::engine_types::{LOOP_SITE_B_SHIFT, LOOP_SITE_C_SHIFT};


pub(super) const LOOP_SITE_HIGH_SHIFT: u32 = 48;

#[quench_macros::ext(LaneInstructionOps1)]
impl LaneInstruction {
    /// The own-field hint of a `GetField` or `SetField` record: an exact receiver shape and the
    /// slot of its own data field, as the site's primary entry proved it
    /// (`row_get_field_own_refresh`) or a polymorphic store hit it (`POLY_SITE`).
    /// Between shape compactions, which clear every hint (`LaneView::invalidate_shape_bindings`), a
    /// shape's slots never change, so the pair holds whatever the entry holds now.
    #[inline(always)]
    fn field_hint(&self) -> quench_runtime::vm::FieldCache {
        // SAFETY: the view writes `field` for every `GetField` and `SetField` record, the only
        // records whose handlers read the hint.
        quench_runtime::vm::FieldCache::own(
            unsafe { self.operand.field.shape },
            quench_rows::SlotIndex::from_word(u32::from(self.call_link.get())),
        )
    }

    /// The receiver layout a baked hint's held row compares (`bake_hint_answer`): the record's own word.
    #[inline(always)]
    fn baked_layout(&self) -> u64 {
        // SAFETY: the view writes `field` for every `GetField` record whose held rows read the word.
        u64::from(unsafe { self.operand.field.shape })
    }

    #[inline(always)]
    fn imm(&self) -> u32 {
        // SAFETY: the view writes `imm` for every role other than a jump
        // target or constant index, and only those handlers read it.
        unsafe { self.operand.imm }
    }

    #[inline(always)]
    fn jump(&self) -> isize {
        // SAFETY: the view writes `jump` for every jump-target immediate.
        unsafe { self.operand.jump }
    }

    #[inline(always)]
    fn constant(&self) -> Value {
        // SAFETY: the view writes `constant` for every constant index.
        unsafe { self.operand.constant }
    }

    /// Records `site` as this jump record's loop site; false where its address needs more than 48
    /// bits, which the install then keeps from having sites.
    fn set_loop_site(&mut self, site: &LoopSite) -> bool {
        let address = site as *const LoopSite as usize as u64;
        if address >> LOOP_SITE_HIGH_SHIFT != 0 {
            return false;
        }
        self.a = address as u16;
        self.b = (address >> LOOP_SITE_B_SHIFT) as u16;
        self.c = (address >> LOOP_SITE_C_SHIFT) as u16;
        true
    }

    #[inline(always)]
    fn vector_region(&self) -> *const vector_region::VectorRegion {
        // SAFETY: the view writes `region` for the records it gives `vector_region_row`, the
        // only handler that reads it.
        unsafe { self.operand.region }
    }
}

#[quench_macros::ext(LoopSiteOps1)]
impl LoopSite {
    /// Counts an attempt that entered nothing for `reason`.
    fn count_decline(&self, reason: RegionDecline) {
        let count = &self.declines[reason.index()];
        count.set(count.get().saturating_add(1));
    }

    /// Counts an attempt that entered nothing for `reason`, and returns the interpreter's jump at the header.
    fn declined(&self, reason: RegionDecline) -> LoopContinuation {
        self.count_decline(reason);
        LoopContinuation::Jump
    }
}

#[quench_macros::ext(LoopSiteOps2)]
impl LoopSite {
    pub(crate) fn function(&self) -> u32 {
        self.function
    }

    /// Whether native code may still run the loop: its runs have paid for their entries, its
    /// entries are not declining, and it has code or may compile it. A site without it
    /// retires at its next backward jump (`loop_retire_in_lane`).
    fn may_run_natively(&self, policy: quench_runtime::MemoryPolicy) -> bool {
        self.enters() && self.tier.borrow().may_run(self.tiers, policy)
    }

    fn enters(&self) -> bool {
        self.entering.get()
    }

    /// Whether its loop runs in a region entered from the lane: a closed one that still enters and
    /// has run natively (a region that never ran makes none of the loop's work native).
    pub(crate) fn runs_region(&self, memo: &std::cell::RefCell<quench_runtime::vm::specializations::Specializations>) -> bool {
        self.call_boundary_pcs.is_empty()
            && self.region_in(&memo.borrow()).is_some()
            && self.enters()
            && self.tier.borrow().runs() > 0
    }
}

#[quench_macros::ext(IndirectSlotOps1)]
impl IndirectSlot {
    const NONE: Self = Self {
        next: std::ptr::null(),
        register: 0,
        reference: 0,
        entry: 0,
        instance: 0,
    };
}

#[quench_macros::ext(LaneViewOps1)]
impl LaneView {
    /// Gives each return record of a leaf's records (`leaf_body`) its leaf form (`LeafForm`),
    /// which completes a running leaf call (`complete_leaf_in_lane`), so no other function's
    /// return tests for one, and a leaf's return restores only what its call replaced.
    fn specialize_leaf_returns(&self, form: LeafForm) {
        // An execution-only runtime never dispatches records: no leaf return runs.
        #[cfg(not(feature = "lane"))]
        {
            let _ = form;
        }
        #[cfg(feature = "lane")]
        {
            const ORDINARY: &[LaneRow] = &leaf_return_rows!(NOT_LEAF);
            const KINDS: [RowKind; ORDINARY.len()] = {
                let mut kinds = [RowKind::NONE; ORDINARY.len()];
                let mut i = 0;
                while i < kinds.len() {
                    kinds[i] = ORDINARY[i].kind();
                    i += 1;
                }
                kinds
            };
            let rows: &'static [LaneRow; KINDS.len()] = match form {
                CONTEXT_LEAF => const { &leaf_return_rows!(CONTEXT_LEAF) },
                CAPTURE_LEAF => const { &leaf_return_rows!(CAPTURE_LEAF) },
                THIS_LEAF => const { &leaf_return_rows!(THIS_LEAF) },
                _ => const { &leaf_return_rows!(PLAIN_LEAF) },
            };
            for pc in 0..self.records.len() {
                let kind = self.records.kind(pc);
                if let Some(index) = KINDS.iter().position(|&plain| plain == kind) {
                    rewrite::region::<rewrite::Install>(&self.records, pc, rows[index], rewrite::UNCONDITIONAL);
                }
            }
        }
    }
}

pub(crate) const WINDOW_CAPTURED: u16 = 2;

/// Conservative admission granule retained from block initialization. Padding stays
/// spare capacity; logical register counts own initialization and materialization.
pub(super) const ACTIVATION_FILL_BLOCK: usize = 8;

/// Script activation admission groups two base granules.
pub(super) const SCRIPT_FILL_BLOCK: usize = 2 * ACTIVATION_FILL_BLOCK;
