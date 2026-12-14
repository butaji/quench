//! The tier order is a type fact: no-jit > b-jit > u-jit >= aot in instructions, and default no costlier than the
//! best of them. This crate does not compile while any measured bench breaks it; each violating bench fails its own
//! assertion, named in the error. The baseline is re-measured by tools/ir-gate.sh (tools/ir-gate.baseline).

include!(concat!(env!("OUT_DIR"), "/measured.rs"));
