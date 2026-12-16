//! Process-wide settings belong to the embedding executable.
#[cfg(unix)]
#[global_allocator]
static GLOBAL_ALLOCATOR: quench_alloc::QuenchAlloc = quench_alloc::QuenchAlloc::new();

include!(concat!(env!("OUT_DIR"), "/cli_link_inputs.rs"));
