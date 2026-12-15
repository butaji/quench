//! Activation storage for nonescaping views. Cranelift owns the slot.
//! The interpreter's typed element rows own the access and conversion.
use super::frame::ClosedFrame;
use super::*;
use staged::abstract_frame::Effect;
use staged::abstract_objects::ViewAccess;
use staged::abstract_stage::Site;
use staged::closed_access::{RECORD_WORD_BYTES, clear_words, narrow_int32};
use staged::emitted_words::slot_address;

/// Bound both stack growth per frame and the number of initialization stores.
const LOCAL_BYTES: u32 = 4096;

#[derive(Default)]
pub(super) struct Backings {
    slots: Vec<(Site, ir::StackSlot)>,
    bytes: u32,
}

impl Backings {
    fn allocate(
        &mut self,
        builder: &mut Builder<'_>,
        site: Site,
        bytes: u32,
    ) -> Result<(), Residue> {
        let Err(index) = self.slots.binary_search_by_key(&site, |s| s.0) else {
            return Err(Residue);
        };
        let slot = self.reserve(builder, bytes)?;
        self.slots.insert(index, (site, slot));
        Ok(())
    }

    pub(super) fn reserve(&mut self, builder: &mut Builder<'_>, bytes: u32) -> Result<ir::StackSlot, Residue> {
        let words = bytes.div_ceil(RECORD_WORD_BYTES);
        let size = words.checked_mul(RECORD_WORD_BYTES).ok_or(Residue)?;
        if size == 0 || size > LOCAL_BYTES - self.bytes {
            return Err(Residue);
        }
        let slot = builder.create_sized_stack_slot(ir::StackSlotData::new(
            ir::StackSlotKind::ExplicitSlot,
            size,
            RECORD_WORD_BYTES.trailing_zeros() as u8,
        ));
        clear_words(builder, slot, words);
        self.bytes += size;
        Ok(slot)
    }

    fn get(&self, site: Site) -> Option<ir::StackSlot> {
        let index = self.slots.binary_search_by_key(&site, |s| s.0).ok()?;
        Some(self.slots[index].1)
    }
}

pub(super) fn prepare(
    builder: &mut Builder<'_>,
    homes: &mut impl Homes,
    plans: &mut ClosedPlans,
    effect: Option<Effect>,
) -> Result<(), Residue> {
    match effect {
        Some(Effect::LocalBytes { backing, bytes }) => {
            homes
                .locals()
                .ok_or(Residue)?
                .backings
                .allocate(builder, backing, bytes)?;
        }
        Some(Effect::LocalElement(access)) => {
            let slot = homes
                .locals()
                .ok_or(Residue)?
                .backings
                .get(access.backing())
                .ok_or(Residue)?;
            plans.local_element = Some((access, slot));
        }
        _ => {}
    }
    Ok(())
}

impl<H: Homes> ClosedFrame<'_, '_, H> {
    pub(super) fn local_index(&mut self, stage: &mut Emit<'_, '_>, key: Operand) -> Option<ir::Value> {
        let (word, rep) = self.operand(stage, key)?;
        convert(stage.builder, word, rep, Rep::Int32).ok()
    }

    pub(super) fn local_read(
        &mut self,
        stage: &mut Emit<'_, '_>,
        access: ViewAccess,
        slot: ir::StackSlot,
        key: Operand,
    ) -> Option<ir::Value> {
        let index = self.local_index(stage, key)?;
        let values = slot_address(stage.machine(), slot, access.offset());
        let word = access.load(stage, values, index, self.miss)?;
        if access.integer() && stage.builder.func().dfg.value_type(word) == ir::types::I64 {
            return Some(narrow_int32(stage.machine(), word));
        }
        Some(word)
    }
}
