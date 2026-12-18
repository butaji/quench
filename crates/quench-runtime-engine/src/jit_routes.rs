//! The JIT's compile routes, which link only into a binary whose runtimes run them: `Vm::new`
//! installs them (`quench_layer_enable_jit`) as it makes a runtime, while a binary that only
//! resumes a runtime saved at rest (`Vm::new_at_rest`) never names them, so it links no
//! Cranelift. Without them every route declines and the interpreter runs, as under `--no-jit`.
//! The lane's handlers are installed the same way: every opcode's by `Vm::new`
//! (`install_all_lane_rows`).
#[allow(unused_imports)]
use crate::ext_traits::*;
use quench_runtime::vm::layer_hooks::Linked;

pub(crate) use crate::compiled::jit_route_table::{JitRoutes, jit};

pub(crate) type LaneFusion = fn(
    &mut [crate::dispatch_fast::RecordDraft],
    &[quench_runtime::bytecode::WideInstruction],
    Option<&quench_runtime::compile::liveness::RegisterMasks>,
    bool,
    bool,
) -> Vec<(usize, usize)>;

static LANE_FUSION: Linked<LaneFusion> = Linked::unlinked();
static LANE_FUSION_INSTALLER: std::sync::atomic::AtomicPtr<()> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

#[cold]
#[inline(never)]
fn run_installer(slot: &std::sync::atomic::AtomicPtr<()>) {
    let installer = slot.load(std::sync::atomic::Ordering::Acquire);
    if installer.is_null() {
        return;
    }
    // SAFETY: only `fn()` installers are registered in these slots.
    let install: fn() = unsafe { std::mem::transmute(installer) };
    install();
}

/// The lane's fusion pass, or `None` when built or initialized without lane rows.
#[inline]
pub(crate) fn lane_fusion() -> Option<LaneFusion> {
    if let Some(fuse) = LANE_FUSION.get().copied() {
        return Some(fuse);
    }
    run_installer(&LANE_FUSION_INSTALLER);
    LANE_FUSION.get().copied()
}

#[cfg(feature = "jit")]
fn jit_table() -> &'static JitRoutes {
    static TABLE: JitRoutes = JitRoutes {
        lane: crate::dispatch_fast::jit_lane_body,
        region: crate::compiled::loop_pending,
        wasm: <quench_runtime::vm::Vm as crate::compiled::WasmCompileVm>::compile_wasm_program,
        regexp: crate::regexp_native::enable_compiler,
    };
    &TABLE
}

#[unsafe(no_mangle)]
fn quench_layer_enable_jit() {
    #[cfg(feature = "lane")]
    {
        LANE_ROWS_INSTALLER.store(
            install_all_lane_rows as *mut (),
            std::sync::atomic::Ordering::Release,
        );
        LANE_FUSION_INSTALLER.store(
            install_lane_fusion as *mut (),
            std::sync::atomic::Ordering::Release,
        );
    }
    #[cfg(feature = "jit")]
    crate::compiled::jit_route_table::register_jit_installer(jit_table);
}
const _: quench_runtime::vm::layer_hooks::signatures::enable_jit = quench_layer_enable_jit;

use crate::dispatch_fast::{LaneHandler, LaneHandlers};
use quench_runtime::vm::engine_types::LoopRows;

type LaneRows = [LaneHandlers; quench_runtime::bytecode::Op::COUNT];

/// The installed image is dense. An image without lane rows never names
/// this static, so its handlers remain removable by the linker.
#[cfg(feature = "lane")]
macro_rules! lane_rows {
    ($($op:expr),+) => {
        static ALL_LANE_ROWS: LaneRows = [$(crate::dispatch_fast::lane_handlers::<$op>()),+];
        $(#[cfg(test)] const _: () = crate::dispatch_fast::check_lane_projection::<$op>();)+
    };
}

#[cfg(feature = "lane")]
quench_runtime::project_opcodes!(lane_rows);

static LANE_ROWS: Linked<LaneRows> = Linked::unlinked();
static LANE_ROWS_INSTALLER: std::sync::atomic::AtomicPtr<()> =
    std::sync::atomic::AtomicPtr::new(std::ptr::null_mut());

#[inline]
fn lane_rows() -> Option<&'static LaneRows> {
    if let Some(rows) = LANE_ROWS.get() {
        return Some(rows);
    }
    run_installer(&LANE_ROWS_INSTALLER);
    LANE_ROWS.get()
}

/// Installs every opcode's lane handlers; the first installation holds.
pub fn install_all_lane_rows() {
    #[cfg(feature = "lane")]
    LANE_ROWS.install(&ALL_LANE_ROWS);
}

/// Installs the lane's superinstruction fusion pass (`fuse_chains`, `fuse_rows`); the first
/// installation holds. `loop_sites` is whether the view installs loop sites (every JS view; no Wasm
/// view).
pub fn install_lane_fusion() {
    #[cfg(feature = "lane")]
    static FUSE: LaneFusion = |records, decoded, live, loop_sites, raw_results| {
        use crate::dispatch_fast::lane_frame::{fuse_chains, fuse_rows};
        let mut fused = fuse_chains(records, decoded, live, raw_results);
        fused.extend(fuse_rows(records, decoded, live, loop_sites, raw_results));
        fused
    };
    #[cfg(feature = "lane")]
    LANE_FUSION.install(&FUSE);
}

/// The loop-site rows of opcode `op`'s backward jump (`loop_rows`): `None` for an opcode no loop site can hold.
#[inline]
pub(crate) fn loop_rows_in_lane(op: usize) -> Option<LoopRows> {
    lane_rows()?.get(op)?.loop_rows()
}

/// The installed handler of opcode `op` for one key rule (`typed`), jump direction and accumulator field.
#[inline]
pub(crate) fn handler_in_lane(typed: bool, backward: bool, acc: u8, op: usize) -> Option<LaneHandler> {
    lane_rows()?.get(op)?.select(typed, backward, acc)
}
