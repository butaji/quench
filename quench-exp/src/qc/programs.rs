// The QuenchCode programs the binary carries: each name with its source, relative to the crate
// root. Shared by build.rs (which compiles them into the embedded image) and the loader.
pub const PROGRAMS: &[(&str, &str)] = &[("qc", "src/qc/qc.qc"), ("lua", "qc/lua.qc")];
