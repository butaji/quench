//! The frame lens: the interpreter frame a leave rebuilds, described once at compile time and
//! written by one generic `put`.

use super::*;

/// Where a live value is when its leave happens.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Home {
    /// An inlined callee's register, which the leave stores to this slot of the entry's
    /// scratch window (`BodyRunContext::scratch`).
    Scratch(u16),
}

/// Where a rebuilt frame resumes: the pc it runs, and whether that pc is a saved continuation
/// (`Frame::pc_is_resume`), which a stack capture reads as the call before it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Resume {
    /// The call at this pc returned: the frame runs the record after it, as a continuation.
    After(u32),
    /// The frame runs this pc itself, as a continuation: a `yield*` step's call record, or the
    /// record a settling activation suspended after.
    At(u32),
    /// The frame runs this exit record, keeping the continuation flag it has.
    Exit(u32),
}

impl Resume {
    /// The pc the frame runs next.
    pub fn pc(self) -> usize {
        match self {
            Self::After(call) => call as usize + 1,
            Self::At(pc) | Self::Exit(pc) => pc as usize,
        }
    }
}

/// The interpreter frame a leave rebuilds, register by register: each live interpreter register
/// with the home its value is in when the leave happens. A register not listed is dead there and
/// keeps the value it has.
///
/// Laws: after `put`, every listed register holds the value its home gave, and `put` writes no
/// other register.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct FrameMap {
    pub live: Box<[(u16, Home)]>,
}

/// The frame header a leave rebuilds with its register file: the receiver and environment the
/// frame's context words hold, which a leave resets to what its frame gives (`put_head`).
#[derive(Clone, Copy)]
pub struct FrameHead {
    pub this: Value,
    pub env: Value,
}

/// Writes each live register of `map` into `registers` from its home, as `read` gives it. A home
/// that `read` does not give leaves its register as it is.
pub fn put(map: &FrameMap, read: impl Fn(Home) -> Option<Value>, registers: &mut [Value]) {
    for &(register, home) in map.live.iter() {
        if let Some(value) = read(home) {
            registers[usize::from(register)] = value;
        }
    }
}
