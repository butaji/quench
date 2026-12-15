//! Box slabs: the boxed side state of records, named by `u32` ids (`NO_PART`, 0, for none). A
//! slot boxes its value, so the value keeps its address while the slab grows, which lets a
//! record hold only the id while the slab owns the box. A release frees the slot for the next
//! allocation to reuse.

use crate::snapshot::{Reader, SnapshotResult, Writer};

/// Boxed values by id: id `n` is slot `n - 1`, and id 0 names no value.
pub(crate) struct BoxSlab<T> {
    slots: Vec<Option<Box<T>>>,
    /// The ids of the empty slots, the last one handed out first.
    free: Vec<u32>,
}

impl<T> Default for BoxSlab<T> {
    fn default() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
        }
    }
}

impl<T> BoxSlab<T> {
    /// Boxes `value` in a reused slot or a new one, and returns its id (never 0).
    pub(crate) fn alloc(&mut self, value: T) -> u32 {
        let boxed = Some(Box::new(value));
        match self.free.pop() {
            Some(id) => {
                self.slots[(id - 1) as usize] = boxed;
                id
            }
            None => {
                self.slots.push(boxed);
                u32::try_from(self.slots.len()).expect("box slab ids exhausted")
            }
        }
    }

    /// The value of `id`, or `None` for 0 and for a released id.
    pub(crate) fn get(&self, id: u32) -> Option<&T> {
        let index = (id as usize).checked_sub(1)?;
        self.slots.get(index)?.as_deref()
    }

    pub(crate) fn get_mut(&mut self, id: u32) -> Option<&mut T> {
        let index = (id as usize).checked_sub(1)?;
        self.slots.get_mut(index)?.as_deref_mut()
    }

    /// Frees the slot of `id` and returns its box, or `None` when `id` names no live value.
    pub(crate) fn release(&mut self, id: u32) -> Option<Box<T>> {
        let index = (id as usize).checked_sub(1)?;
        let boxed = self.slots.get_mut(index)?.take()?;
        self.free.push(id);
        Some(boxed)
    }

    /// Writes every slot in id order: a presence flag, then the value of an occupied one.
    pub(crate) fn write_snapshot(
        &self,
        writer: &mut Writer,
        mut write: impl FnMut(&mut Writer, &T) -> SnapshotResult<()>,
    ) -> SnapshotResult<()> {
        writer.len(self.slots.len());
        for slot in &self.slots {
            match slot {
                Some(value) => {
                    writer.bool(true);
                    write(writer, &**value)?;
                }
                None => writer.bool(false),
            }
        }
        Ok(())
    }

    /// Reads the slots `write_snapshot` wrote back to their ids; the empty ones are free.
    pub(crate) fn read_snapshot(
        reader: &mut Reader<'_>,
        mut read: impl FnMut(&mut Reader<'_>) -> SnapshotResult<T>,
    ) -> SnapshotResult<Self> {
        let count = reader.len()?;
        let mut slab = Self::default();
        for index in 0..count {
            if reader.bool()? {
                slab.slots.push(Some(Box::new(read(reader)?)));
            } else {
                slab.slots.push(None);
                slab.free.push(index as u32 + 1);
            }
        }
        Ok(slab)
    }
}
