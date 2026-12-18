//! The host texts of long strings, made once per record (`Heap::host_texts`).
use crate::vm::wtf16::JsString;
use std::cell::RefCell;

/// The units past which a string's host text is kept: below it, a copy costs about what a lookup does.
pub(super) const HOST_TEXT_MIN_UNITS: u32 = 256;
/// The texts kept, each in the way its record id selects.
const WAYS: usize = 4;

/// A few record ids and the host text each made, one per way (`id % WAYS`).
#[derive(Default)]
pub(crate) struct HostTexts(RefCell<[Option<(u32, JsString)>; WAYS]>);

impl HostTexts {
    /// The text `record_id` made, or the one `make` makes now, kept for the next read.
    #[inline]
    pub(super) fn of(&self, record_id: u32, make: impl FnOnce() -> JsString) -> JsString {
        let way = record_id as usize % WAYS;
        if let Some((id, text)) = &self.0.borrow()[way]
            && *id == record_id
        {
            return text.clone();
        }
        let text = make();
        self.0.borrow_mut()[way] = Some((record_id, text.clone()));
        text
    }

    /// Forgets every text: a collection may free the ids, and a later string may take one.
    pub(super) fn clear(&self) {
        *self.0.borrow_mut() = Default::default();
    }
}
