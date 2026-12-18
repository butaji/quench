// The QuenchCode programs the binary carries: each name with its source, relative to the crate
// root. build.rs compiles them into the embedded image.
pub const PROGRAMS: &[(&str, &str)] = &[("qc", "src/qc/qc.qc"), ("lua", "qc/lua.qc")];
