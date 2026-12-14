//! The Cranelift ISA of a target: its triple with the baseline's flags, or the host's own
//! detection for the `native` baseline (`NativeTarget` is the runtime's plain description).

use cranelift_codegen::isa::{self, OwnedTargetIsa};
use cranelift_codegen::settings::{self, Configurable};
use quench_runtime::vm::native_code::{IsaBaseline, NativeTarget};

/// The Cranelift ISA of `target` under the shared `flags` of a publication and level.
pub(super) fn isa_of(
    target: &NativeTarget,
    flags: settings::Flags,
) -> Result<OwnedTargetIsa, String> {
    builder_of(target)?
        .finish(flags)
        .map_err(|error| error.to_string())
}

/// The ISA builder for the target's triple, with the baseline's flags enabled. `Native` is the
/// host's own detection.
fn builder_of(target: &NativeTarget) -> Result<isa::Builder, String> {
    if target.baseline == IsaBaseline::Native {
        return host_builder();
    }
    let mut builder = isa::lookup(target.triple.clone())
        .map_err(|error| format!("{}: {error}", target.triple))?;
    for flag in target.baseline.flags() {
        builder
            .enable(flag)
            .map_err(|error| format!("{flag}: {error}"))?;
    }
    Ok(builder)
}

fn host_builder() -> Result<isa::Builder, String> {
    cranelift_native::builder().map_err(|error| error.to_string())
}
