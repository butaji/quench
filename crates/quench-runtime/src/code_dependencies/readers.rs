use super::*;

impl CodeReaders {
    /// A reader slot for a new subscription: a freed one if any, else a new one at the end.
    /// `None` when the reader count no longer fits a link.
    pub(super) fn take_reader_slot(&mut self) -> Option<NonZeroU32> {
        Some(match self.free {
            Some(link) => {
                self.free = self.readers[(link.get() - 1) as usize].next;
                link
            }
            None => {
                let link = self
                    .readers
                    .len()
                    .checked_add(1)
                    .and_then(|length| u32::try_from(length).ok())
                    .and_then(NonZeroU32::new)?;
                self.readers.push(Reader {
                    code: None,
                    next: None,
                });
                link
            }
        })
    }
}
