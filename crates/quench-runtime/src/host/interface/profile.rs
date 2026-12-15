//! The constant execution facts a host declares.

/// A host's constant execution facts. A VM reads them once, when it is made.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostProfile {
    /// Whether the VM runs bodies in the lane (`dispatch_fast`). A host that exercises no lane
    /// behaviour turns it off: its VM derives no lane view and the compiler instantiates none
    /// of the lane for it.
    pub runs_lane: bool,
    /// ECMAScript proper tail calls discard strict caller activations. Hosts matching engines
    /// that retain those observable frames turn it off.
    pub proper_tail_calls: bool,
    /// The stage 3 proposal "non-extensible applies to private": adding a private field,
    /// method or accessor to a non-extensible object throws (Test262
    /// `nonextensible-applies-to-private`). Hosts matching engines that do not ship it (V8,
    /// so Node) turn it off.
    pub nonextensible_applies_to_private: bool,
    /// V8's `Atomics.wait` may block the thread in this embedding.
    pub can_block: bool,
}

impl HostProfile {
    /// The profile of a host that overrides none of the facts.
    pub const fn standard() -> Self {
        Self {
            runs_lane: cfg!(feature = "lane"),
            proper_tail_calls: true,
            nonextensible_applies_to_private: true,
            can_block: false,
        }
    }

    /// The profile of a host whose tests exercise no lane behaviour (`runs_lane` off).
    pub const fn without_lane() -> Self {
        Self {
            runs_lane: false,
            ..Self::standard()
        }
    }
}
