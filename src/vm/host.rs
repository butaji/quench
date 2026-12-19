//! What the libraries and the natively compiled programs keep per VM beside the heap. It lives in
//! the VM, so an image carries it with the VM.

use crate::qc::native::PROGRAMS;
use crate::qc::par::defs::Defs;
use crate::value::Value;

pub struct Host {
    /// `io`'s default output file, which `io.write` returns; nil until `io` is open.
    pub output: Value,
    /// The qc primitives' root table (handle → the values its builder keeps), pinned.
    pub prim_roots: Value,
    /// Each natively compiled program's constants (`qc::native::Program`), null until installed.
    pub programs: [*const (); PROGRAMS],
    /// The top-level definitions the VM loaded, for `par-map`'s workers.
    pub defs: Defs,
}

impl Default for Host {
    fn default() -> Host {
        Host::new()
    }
}

impl Host {
    pub const fn new() -> Host {
        Host { output: Value::NIL, prim_roots: Value::NIL, programs: [std::ptr::null(); PROGRAMS], defs: Defs::new() }
    }
}
