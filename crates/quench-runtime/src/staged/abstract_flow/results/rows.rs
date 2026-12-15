//! Effects that neither identify a callee nor forward an argument pack.

macro_rules! plain_effects {
    () => {
         Effect::Abrupt { .. } | Effect::Branch { .. } | Effect::Call { .. } | Effect::Clock { .. } |
         Effect::Concatenate { .. } | Effect::EmptyRecord { .. } | Effect::Environment { .. } |
         Effect::Field { .. } | Effect::Input { .. } | Effect::Line { .. } | Effect::Math { .. } |
         Effect::Open { .. } | Effect::TextNumber { .. } | Effect::TimeRecord { .. } |
         Effect::TimeValue { .. } | Effect::FreshView { .. } | Effect::LocalBytes { .. } |
         Effect::LocalElement { .. } | Effect::SuperCall { .. } | Effect::Super { .. } |
         Effect::SuperError { .. } | Effect::Allocated { .. } | Effect::Element { .. }
    };
}

pub(super) use plain_effects;
