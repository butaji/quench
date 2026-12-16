//! Object constructors over property storage: from inline values, a run header, or a header of inline values.

use super::*;

impl Object {

    #[quench_macros::test_visible]
    /// Inlined: most callers pass constant inline values (`Object::new`), which then pack
    /// to a constant payload word.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn with_property_storage(
        proto: Value,
        properties: ValueVec,
        inline_properties: [Value; INLINE_PROPERTY_COUNT],
        extras: &mut ExtrasArena,
        elements: &mut ElementArena,
    ) -> Self {
        let mut object = Self::from_header(Self::encode_proto(proto), 0, 0);
        object.initialize_properties(properties, extras, elements);
        // A new object has no extras: its payload word holds the values when each is narrow.
        if properties.has_inline_property_storage() {
            match Self::pack_inline(inline_properties) {
                Some(word) => object.payload = word,
                None => object.extras_mut(extras, elements).inline_properties = inline_properties,
            }
        }
        object
    }

    /// An object of `header`'s prototype and inline shape holding `inline`: what
    /// `with_property_storage` makes, from header words derived once. `None` when a value
    /// has no narrow form, so the payload word cannot hold it.
    #[cfg_attr(not(quench_unoptimized), inline(always))]
    pub(crate) fn from_inline_header(
        header: InlineObjectHeader,
        inline: [Value; INLINE_PROPERTY_COUNT],
    ) -> Option<Self> {
        Some(Self {
            head: ObjectHead {
                payload: Self::pack_inline(inline)?,
                layout: header.layout,
            },
        })
    }

    /// An object of a run header (`InlineObjectHeader::of_run`) whose values start at arena
    /// position `start`: what `with_property_storage` makes of that run, which has no extras.
    #[inline]
    pub(crate) fn from_run_header(header: InlineObjectHeader, start: u32) -> Self {
        Self {
            head: ObjectHead {
                payload: u64::from(start),
                layout: header.layout,
            },
        }
    }

}
