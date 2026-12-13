//! This build of the engine and the core (`build.rs`): the only build an ahead image runs on.
/// This build of the engine and the core (`build.rs`): the only build an ahead image runs on.
pub const AHEAD_BUILD_ID: u64 = match u64::from_str_radix(env!("QUENCH_ENGINE_BUILD_ID"), 16) {
    Ok(id) => id,
    Err(_) => 0,
};

/// The link-time hook through which the core's `quench compile` reads this build (`native_link::NativeSupport::check_build`).
#[unsafe(no_mangle)]
fn quench_engine_build_id() -> u64 {
    AHEAD_BUILD_ID
}
const _: quench_runtime::vm::layer_hooks::signatures::engine_build_id = quench_engine_build_id;

use quench_runtime::vm::engine_types::AHEAD_BUILD_ID_PREFIX;

/// `AHEAD_BUILD_ID_PREFIX` and the build ID, kept in every object of this crate's library so
/// `quench compile` can read which build a runtime library is before it links an image against
/// it (`native_link::NativeSupport::check_build`): an image only runs on its own build.
#[used]
pub(crate) static AHEAD_BUILD_ID_MARK: [u8; 32] = {
    let id = env!("QUENCH_ENGINE_BUILD_ID").as_bytes();
    let mut mark = [0u8; 32];
    let mut at = 0;
    while at < 16 {
        mark[at] = AHEAD_BUILD_ID_PREFIX[at];
        mark[16 + at] = id[at];
        at += 1;
    }
    mark
};
