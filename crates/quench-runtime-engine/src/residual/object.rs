//! The S4 emitter: the lowered module as a Cranelift object, linked by `cc -O2` against libc only.

use std::path::Path;
use std::process::Command;

use cranelift_module::default_libcall_names;
use cranelift_object::{ObjectBuilder, ObjectModule};

use super::lower;
use super::plan::{Plan, UnsupportedReason};
use quench_runtime::bytecode::ResidualProgram;
use quench_runtime::vm::jit_backend::{NativeTarget, relocatable_isa};

/// The object bytes of `program`'s planned lowering.
pub(super) fn object_bytes(
    program: &ResidualProgram,
    plan: &Plan,
) -> Result<Vec<u8>, UnsupportedReason> {
    let isa = relocatable_isa(&NativeTarget::default()).map_err(UnsupportedReason::Lowering)?;
    let builder = ObjectBuilder::new(isa, "quench-residual", default_libcall_names())
        .map_err(|error| UnsupportedReason::Lowering(error.to_string()))?;
    let mut module = ObjectModule::new(builder);
    lower::lower(&mut module, program, plan).map_err(UnsupportedReason::Lowering)?;
    module
        .finish()
        .emit()
        .map_err(|error| UnsupportedReason::Lowering(error.to_string()))
}

/// Links the object into `out_path` and returns the binary's bytes.
pub(super) fn link(object: &[u8], out_path: &Path) -> Result<u64, UnsupportedReason> {
    let directory = std::env::temp_dir().join(format!(
        "quench-residual-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |time| time.as_nanos())
    ));
    std::fs::create_dir_all(&directory)
        .map_err(|error| UnsupportedReason::Lowering(error.to_string()))?;
    let object_path = directory.join("residual.o");
    std::fs::write(&object_path, object)
        .map_err(|error| UnsupportedReason::Lowering(error.to_string()))?;
    let mut command = Command::new("cc");
    command.arg("-O2").arg("-o").arg(out_path).arg(&object_path);
    if cfg!(target_os = "macos") {
        command.arg("-Wl,-dead_strip");
    } else {
        command.arg("-Wl,--gc-sections");
    }
    let output = command
        .output()
        .map_err(|error| UnsupportedReason::Lowering(error.to_string()))?;
    let _ = std::fs::remove_dir_all(&directory);
    if !output.status.success() {
        return Err(UnsupportedReason::Lowering(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    std::fs::metadata(out_path)
        .map(|metadata| metadata.len())
        .map_err(|error| UnsupportedReason::Lowering(error.to_string()))
}
