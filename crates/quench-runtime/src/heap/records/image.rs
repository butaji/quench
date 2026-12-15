//! Record space images: a space of `Relocatable` records as a snapshot keeps it. The used range
//! `[0, high_water)` goes out verbatim (a section of the arena table, `ArenaKind`), and the live ids
//! go out as a bitmap beside the high water mark. A restore maps the range over the space's reserved
//! range and rebuilds the block bookkeeping: `add_blocks_through` makes the blocks (a hole withholds
//! its ids), each live id is claimed and marked old, and `finish_snapshot_inserts` makes the ids it
//! skipped reusable.

use super::*;
use crate::heap::image_pages::ImagePages;


impl<T: crate::heap::side_arena::Relocatable, const CAPACITY: usize, const HOLE: usize>
    RecordSpace<T, CAPACITY, HOLE>
{
    /// The used range as bytes, which a snapshot writes verbatim. Records are written whole and
    /// `T` has no implicit padding, and the range is zeroed where no record was written.
    pub(in crate::heap) fn image_bytes(&self) -> &[u8] {
        const { assert!(!std::mem::needs_drop::<T>()) };
        let bytes = self.next_id as usize * size_of::<T>();
        if bytes == 0 {
            return &[];
        }
        // SAFETY: the first `next_id` records lie in the reserved range (allocation grew it), and
        // every byte of them is initialized (see above); nothing writes them while the borrow lives.
        unsafe { std::slice::from_raw_parts(self.base().cast::<u8>(), bytes) }
    }

    /// The live ids as a bitmap, one bit per id below the high water mark, in `u64` words.
    pub(in crate::heap) fn live_bitmap(&self) -> Vec<u64> {
        let mut words = vec![0u64; (self.next_id as usize).div_ceil(OCCUPANCY_WORD_BITS)];
        self.for_each_live(|id, _| {
            if let Some(word) = words.get_mut(id as usize / OCCUPANCY_WORD_BITS) {
                *word |= 1 << (id as usize % OCCUPANCY_WORD_BITS);
            }
        });
        words
    }

    /// Restores the space from an image of `high_water` records (`image_bytes`) whose live ids are
    /// the bits of `live` (`live_bitmap`). `None` where the image does not fit this space, or a live
    /// id lies past the image or in the hole.
    pub(in crate::heap) fn restore_image(
        &mut self,
        pages: ImagePages<'_>,
        high_water: RecordId,
        live: &[u64],
    ) -> Option<()> {
        const { assert!(!std::mem::needs_drop::<T>()) };
        let count = high_water as usize;
        if pages.len() != count * size_of::<T>() || live.len() != count.div_ceil(OCCUPANCY_WORD_BITS) {
            return None;
        }
        if count > 0 {
            if !self.ensure_reserved() || count > self.capacity() {
                return None;
            }
            pages.map_over(self.base().cast::<u8>())?;
        }
        self.next_id = high_water;
        self.add_image_blocks(count)?;
        self.claim_live_ids(live, count)?;
        self.finish_snapshot_inserts();
        Some(())
    }

    /// Adds the blocks the image's `count` ids span, each marked dirty: its pages hold written records.
    fn add_image_blocks(&mut self, count: usize) -> Option<()> {
        if count == 0 {
            return Some(());
        }
        let (last_block, _) = Self::split_id((count - 1) as RecordId);
        self.add_blocks_through(last_block);
        for block_index in 0..=last_block {
            self.dirty.insert(block_index);
        }
        Some(())
    }

    /// Claims and marks each live id of the bitmap, which must lie below `count` and outside the hole.
    fn claim_live_ids(&mut self, live: &[u64], count: usize) -> Option<()> {
        for (word_index, &word) in live.iter().enumerate() {
            let mut bits = word;
            while bits != 0 {
                let id = word_index * OCCUPANCY_WORD_BITS + bits.trailing_zeros() as usize;
                bits &= bits - 1;
                self.restore_live_id(id, count)?;
            }
        }
        Some(())
    }

    /// Makes one live id occupied and old.
    fn restore_live_id(&mut self, id: usize, count: usize) -> Option<()> {
        let id = RecordId::try_from(id).ok().filter(|&id| (id as usize) < count)?;
        if Self::in_hole(id) {
            return None;
        }
        let (block_index, record_index) = Self::split_id(id);
        if !self.claim_block(block_index, record_index) {
            return None;
        }
        self.blocks[block_index].mark_if_new(record_index);
        self.live += 1;
        Some(())
    }
}
