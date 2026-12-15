//! What an operation reads, writes and may do, as data (Stage v2): the memory regions a native load or store belongs
//! to, and the one effect type, `quench_rows::Effects`. The one effect table is the opcode catalog's column
//! (`bytecode::opcode_rows`, read by `Op::effect`); a specializer reads it to keep facts across operations (a fact
//! about a region survives until an operation that writes the region), and the bytecode rewrites read whether an
//! instruction writes the heap, throws or leaves its line.

pub use super::region::Region;
pub use quench_rows::Effects;
use quench_rows::effects::CallEffects;

/// The mask of a region: its bit in a region set.
const fn bit(region: Region) -> u16 {
    1 << region as u16
}

/// Every region but the frame: the memory an opcode row's heap read or write names.
const HEAP_MASK: u16 = !bit(Region::Frame);

/// The regions whose writes change an object's shape, form or prototype link, or the storage they point into: the
/// layout word, the payload and records words, and array elements (their storage form).
const SHAPE_MASK: u16 = bit(Region::ShapeWord) | bit(Region::Payload) | bit(Region::Records) | bit(Region::Elements);

/// The regions whose writes change a property or environment slot's value in place: object slots, captured cells,
/// and array elements.
const SLOT_MASK: u16 = bit(Region::ObjectSlots) | bit(Region::Cells) | bit(Region::Elements);

/// An opcode row that reads the heap.
pub(crate) const HEAP_READ: Effects = Effects::READS_HEAP.union(Effects::reads_regions(HEAP_MASK));

/// An opcode row that writes the heap.
pub(crate) const HEAP_WRITE: Effects = Effects::WRITES_HEAP.union(Effects::writes_regions(HEAP_MASK));

/// Reads `region`: a read of any region but the frame is a heap read.
pub(super) const fn reads(region: Region) -> Effects {
    Effects::reads_region(region as u32).union(heap_flag(region, Effects::READS_HEAP))
}

/// Writes `region`: a write of any region but the frame is a heap write.
pub(super) const fn writes(region: Region) -> Effects {
    Effects::writes_region(region as u32).union(heap_flag(region, Effects::WRITES_HEAP))
}

const fn heap_flag(region: Region, flag: Effects) -> Effects {
    match region {
        Region::Frame => Effects::PURE,
        Region::ObjectSlots { .. } |
        Region::ShapeWord { .. } |
        Region::Elements { .. } |
        Region::HeapMeta { .. } |
        Region::MissCounters { .. } |
        Region::Records { .. } |
        Region::Payload { .. } |
        Region::Cells { .. } |
        Region::EntryCell { .. } |
        Region::LoopEntry { .. } |
        Region::Dispatch { .. } |
        Region::Constants { .. } |
        Region::Invalidation { .. } |
        Region::RecordBases { .. } |
        Region::Fields { .. } => flag,
    }
}

/// What a call of a body whose rows sum to `effects` may do to a caller's proofs (`CallEffects`): guest code it may
/// run is unknown, else the regions its writes reach decide.
pub(crate) const fn call_effects(effects: Effects) -> CallEffects {
    if effects.contains(Effects::CALLS_JS) {
        return CallEffects::UNKNOWN;
    }
    let written = effects.written_regions();
    CallEffects {
        reshapes: written & SHAPE_MASK != 0,
        writes_slots: written & SLOT_MASK != 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn region_access_preserves_the_heap_boundary() {
        for &region in Region::ALL {
            let read = reads(region);
            let write = writes(region);
            assert!(read.contains(Effects::reads_region(region as u32)));
            assert!(write.contains(Effects::writes_region(region as u32)));
            assert_eq!(HEAP_READ.contains(read), region != Region::Frame);
            assert_eq!(HEAP_WRITE.contains(write), region != Region::Frame);
            assert_eq!(read.contains(Effects::READS_HEAP), region != Region::Frame);
            assert_eq!(write.contains(Effects::WRITES_HEAP), region != Region::Frame);
        }
    }

    #[test]
    fn call_summary_preserves_the_written_regions() {
        let slots = writes(Region::Cells);
        let layout = writes(Region::ShapeWord);
        assert_eq!(call_effects(slots), CallEffects { reshapes: false, writes_slots: true });
        assert_eq!(call_effects(layout), CallEffects { reshapes: true, writes_slots: false });
        assert_eq!(call_effects(layout.union(slots)), CallEffects::UNKNOWN);
        assert_eq!(call_effects(Effects::CALLS_JS), CallEffects::UNKNOWN);
        assert!(call_effects(reads(Region::Elements)).is_none());
    }
}
