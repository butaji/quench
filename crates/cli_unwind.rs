// Only the executable owns this dependency. Linking the library into a
// different host must leave that host's choice of unwinder intact.
#[cfg(quench_static_unwinder)]
#[link(name = "gcc_eh", kind = "static", modifiers = "-bundle")]
unsafe extern "C" {}
