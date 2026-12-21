//! What the libraries and the natively compiled programs keep per VM beside the heap. It lives in
//! the VM, so an image carries it with the VM.

use crate::qc::native::PROGRAMS;
use crate::qc::par::defs::Defs;
use crate::value::Value;

pub struct Host {
    /// `io`'s default output file, which `io.write` returns; nil until `io` is open.
    pub(crate) output: Value,
    /// The qc primitives' root table (handle → the values its builder keeps), pinned.
    pub(crate) prim_roots: Value,
    /// The prototype builders under construction by this VM's QuenchCode compiler.
    pub(crate) prim_builders: crate::qc::primitives::Builders,
    /// Each natively compiled program's constants (`qc::native::Program`), null until installed.
    pub(crate) programs: [*const (); PROGRAMS],
    /// Each installed program's entry (the generating function `install` returns), rooted; nil until installed.
    pub(crate) program_entries: [Value; PROGRAMS],
    /// The top-level definitions the VM loaded, for `par-map`'s workers.
    pub(crate) defs: Defs,
    /// The nodes of the store at or above this were made as residual code by the generated
    /// compiler that last ran (`boot::generate`): code is used as it is, not converted.
    pub(crate) code_from: u32,
    pub(crate) records: Option<crate::qc::records::Records>,
    /// The binding-time annotation installed in this VM last, with the state it was installed from
    /// (`mix::project::first`) and the reusable pinned slot holding its root.
    pub(crate) installed: Option<(std::sync::Arc<String>, usize)>,
    /// The natively compiled programs' constants this VM owns, copies made by `Vm::duplicate`:
    /// each is released with the VM.
    pub(crate) copies: Vec<Box<dyn std::any::Any>>,
    /// Host resources owned by this VM's JS runtime (SharedArrayBuffer stores,
    /// async Atomics waiters). Released when the VM is dropped.
    pub(crate) js_sab: Option<Box<crate::js::sab::Registry>>,
    /// The JS runtime's ordinary-object fast-path keys, once a fast native ran on this VM.
    pub(crate) js_fast_keys: Option<crate::js::rt::JsFastKeys>,
}

impl Default for Host {
    fn default() -> Host {
        Host::new()
    }
}

impl Host {
    pub const fn new() -> Host {
        Host {
            output: Value::NIL,
            prim_roots: Value::NIL,
            prim_builders: crate::qc::primitives::Builders::new(),
            programs: [std::ptr::null(); PROGRAMS],
            program_entries: [Value::NIL; PROGRAMS],
            defs: Defs::new(),
            code_from: 0,
            records: None,
            installed: None,
            copies: Vec::new(),
            js_sab: None,
            js_fast_keys: None,
        }
    }
}
