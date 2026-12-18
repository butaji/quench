//! The JIT's compile routes the compiled tiers take (`jit_routes` installs them as `Vm::new` makes a runtime).

use quench_runtime::vm::layer_hooks::Linked;
use quench_runtime::vm::tier_policy::Tiers;
use quench_regexp::backtrack::native::NativeCompiler;

/// The JIT's route of `specialize_in_lane` for a function with no ahead image.
pub type LaneJit = fn(
    *mut quench_runtime::vm::engine_types::LaneContext,
    &quench_runtime::vm::engine_types::LaneView,
    u32,
    &[quench_runtime::Value],
) -> crate::compiled::LaneBodyOutcome;

/// The routes `Vm::new` installs.
pub struct JitRoutes {
    /// `dispatch_fast::specialize_in_lane`'s route for a function with no ahead image.
    pub lane: LaneJit,
    /// A hot loop's region (`compiled::start_osr_region`).
    pub region: crate::compiled::RegionStart,
    /// A Wasm program's code (`compile_program_with_diagnostics_and_root_mode`).
    pub wasm: crate::compiled::WasmCompile,
    /// The compiler policy for hot regexp programs (`regexp_native::enable`).
    pub regexp: fn(&Tiers) -> NativeCompiler,
}

use std::ptr;
use std::sync::atomic::{AtomicPtr, Ordering};

pub static JIT: Linked<JitRoutes> = Linked::unlinked();
static JIT_INSTALLER: AtomicPtr<()> = AtomicPtr::new(ptr::null_mut());

/// Registers the JIT route constructor without touching its `.data.rel.ro` table at startup.
pub fn register_jit_installer(install: fn() -> &'static JitRoutes) {
    let _ = JIT_INSTALLER.compare_exchange(
        ptr::null_mut(),
        install as *mut (),
        Ordering::Release,
        Ordering::Relaxed,
    );
}

#[cold]
#[inline(never)]
fn install_jit() -> Option<&'static JitRoutes> {
    let installer = JIT_INSTALLER.load(Ordering::Acquire);
    if installer.is_null() {
        return None;
    }
    // SAFETY: `register_jit_installer` only publishes `fn() -> &'static JitRoutes`.
    let make: fn() -> &'static JitRoutes = unsafe { std::mem::transmute(installer) };
    let table = make();
    JIT.install(table);
    Some(table)
}

/// The installed routes, or `None` in a binary that never makes a runtime with `Vm::new`.
#[inline]
pub fn jit() -> Option<&'static JitRoutes> {
    if let Some(table) = JIT.get() {
        return Some(table);
    }
    install_jit()
}
