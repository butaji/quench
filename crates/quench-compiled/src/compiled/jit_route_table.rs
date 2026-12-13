//! The JIT's compile routes the compiled tiers take (`jit_routes` installs them as `Vm::new` makes a runtime).

/// The JIT's route of `specialize_in_lane` for a function with no ahead image.
pub type LaneJit = fn(
    *mut quench_runtime::vm::engine_types::LaneContext,
    &quench_runtime::vm::engine_types::LaneView,
    u32,
    &[quench_runtime::Value],
    crate::compiled::LaneBodyStart<'_>,
) -> crate::compiled::LaneBodyOutcome;

/// The routes `Vm::new` installs.
pub struct JitRoutes {
    /// `dispatch_fast::specialize_in_lane`'s route for a function with no ahead image.
    pub lane: LaneJit,
    /// A hot loop's region (`compiled::start_osr_region`).
    pub region: crate::compiled::RegionStart,
    /// A Wasm program's code (`compile_program_with_diagnostics_and_root_mode`).
    pub wasm: crate::compiled::WasmCompile,
    /// The compiler of hot regexp programs (`regexp_native::enable`).
    pub regexp: fn(bool, (u32, u32)),
}

pub static JIT: std::sync::OnceLock<JitRoutes> = std::sync::OnceLock::new();

/// The installed routes, or `None` in a binary that never makes a runtime with `Vm::new`.
#[inline]
pub fn jit() -> Option<&'static JitRoutes> {
    JIT.get()
}
