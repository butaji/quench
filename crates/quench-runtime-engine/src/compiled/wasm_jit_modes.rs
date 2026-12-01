//! Wasm JIT modes: root and selective compile switches, their test overrides and the root opt level.

pub(super) fn jit_root_override() -> Result<Option<usize>, ()> {
    #[cfg(test)]
    if let Some(mode) = WASM_JIT_MODE_TEST_OVERRIDE.with(std::cell::Cell::get) {
        return Ok(mode.root);
    }
    quench_runtime::trace::Dev::WasmRoot
        .value()
        .map(|root| root.parse::<usize>().map_err(|_| ()))
        .transpose()
}

/// Whether Wasm modules stay selective for good, compiling only their hot roots
/// (`WasmModuleCompile::NEVER`): an A/B arm against the default, which compiles a long runner
/// whole.
pub(crate) fn jit_wasm_selective_enabled() -> bool {
    quench_runtime::trace::Dev::WasmSelective.on()
}

pub(super) fn jit_wasm_root_only_enabled() -> bool {
    #[cfg(test)]
    if let Some(mode) = WASM_JIT_MODE_TEST_OVERRIDE.with(std::cell::Cell::get) {
        return mode.root_only;
    }
    quench_runtime::trace::Dev::WasmRootOnly.on()
}

pub(super) fn jit_wasm_root_first_enabled() -> bool {
    #[cfg(test)]
    if let Some(mode) = WASM_JIT_MODE_TEST_OVERRIDE.with(std::cell::Cell::get) {
        return mode.root_first;
    }
    quench_runtime::trace::Dev::WasmRootFirst.on()
}

#[cfg(test)]
#[derive(Clone, Copy, Default)]
struct WasmJitModeTestOverride {
    root_only: bool,
    root_first: bool,
    root: Option<usize>,
}

#[cfg(test)]
thread_local! {
    static WASM_JIT_MODE_TEST_OVERRIDE: std::cell::Cell<Option<WasmJitModeTestOverride>> =
        const { std::cell::Cell::new(None) };
    static WASM_JIT_EAGER_UNREACHABLE_REJECTED_FOR_TEST: std::cell::Cell<bool> =
        const { std::cell::Cell::new(false) };
}

/// Whether the eager artifact compiles functions holding `unreachable` (C asserts and aborts,
/// which most Emscripten functions hold): the trap lowers to a return of the trap status. A test
/// may reject them to keep such a function for the tier.
pub(super) fn eager_unreachable_admitted() -> bool {
    #[cfg(test)]
    if WASM_JIT_EAGER_UNREACHABLE_REJECTED_FOR_TEST.with(std::cell::Cell::get) {
        return false;
    }
    true
}

#[cfg(test)]
pub(crate) fn with_eager_unreachable_rejected_for_test<R>(run: impl FnOnce() -> R) -> R {
    struct Restore(bool);
    impl Drop for Restore {
        fn drop(&mut self) {
            WASM_JIT_EAGER_UNREACHABLE_REJECTED_FOR_TEST.with(|rejected| rejected.set(self.0));
        }
    }
    let previous =
        WASM_JIT_EAGER_UNREACHABLE_REJECTED_FOR_TEST.with(|rejected| rejected.replace(true));
    let _restore = Restore(previous);
    run()
}

#[cfg(test)]
pub(crate) fn with_wasm_jit_mode_for_test<R>(
    root_only: bool,
    root_first: bool,
    root: Option<usize>,
    run: impl FnOnce() -> R,
) -> R {
    struct Restore(Option<WasmJitModeTestOverride>);

    impl Drop for Restore {
        fn drop(&mut self) {
            WASM_JIT_MODE_TEST_OVERRIDE.with(|override_mode| override_mode.set(self.0));
        }
    }

    let previous = WASM_JIT_MODE_TEST_OVERRIDE.with(|override_mode| {
        override_mode.replace(Some(WasmJitModeTestOverride {
            root_only,
            root_first,
            root,
        }))
    });
    let _restore = Restore(previous);
    run()
}

pub(super) fn jit_root_opt_level(root: Option<usize>, root_only: bool) -> Result<&'static str, ()> {
    if root.is_none() {
        return Ok("speed");
    }
    parse_jit_root_opt_level(
        root_only,
        quench_runtime::trace::Dev::WasmRootOptLevel.value(),
    )
}

pub(super) fn parse_jit_root_opt_level(
    root_only: bool,
    level: Option<&str>,
) -> Result<&'static str, ()> {
    let Some(level) = level else {
        return Ok(if root_only { "none" } else { "speed" });
    };
    match level {
        "none" => Ok("none"),
        "speed" => Ok("speed"),
        "speed_and_size" => Ok("speed_and_size"),
        _ => Err(()),
    }
}

/// Linux process RSS and high-water mark, in KiB, for opt-in JIT diagnostics.
#[cfg(target_os = "linux")]
pub(super) fn jit_memory_snapshot() -> Option<(u64, u64)> {
    let status = std::fs::read_to_string("/proc/self/status").ok()?;
    let mut rss = None;
    let mut high_water = None;
    for line in status.lines() {
        if let Some(value) = line.strip_prefix("VmRSS:") {
            rss = value.split_whitespace().next()?.parse().ok();
        } else if let Some(value) = line.strip_prefix("VmHWM:") {
            high_water = value.split_whitespace().next()?.parse().ok();
        }
        if rss.is_some() && high_water.is_some() {
            break;
        }
    }
    Some((rss?, high_water?))
}

#[cfg(not(target_os = "linux"))]
pub(super) fn jit_memory_snapshot() -> Option<(u64, u64)> {
    None
}
