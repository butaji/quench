//! The kinds of expensive fallback and their names: the one definition the setting, the report and the
//! census (`quench-lint`, which mounts this file) share.

/// One kind of expensive fallback.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Fallback {
    JitReject,
    HelperCall,
    Deopt,
    OpaqueNative,
}

impl Fallback {
    /// Every kind, in `name` order.
    pub const ALL: [Fallback; 4] = [
        Self::JitReject,
        Self::HelperCall,
        Self::Deopt,
        Self::OpaqueNative,
    ];

    /// The kind's name in the setting, the report and the census (`fallbacks.txt`).
    pub const fn name(self) -> &'static str {
        match self {
            Self::JitReject => "jit-reject",
            Self::HelperCall => "helper-call",
            Self::Deopt => "deopt",
            Self::OpaqueNative => "opaque-native",
        }
    }
}
