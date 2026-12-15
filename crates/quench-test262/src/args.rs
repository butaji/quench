//! The switches and `NAME VALUE` pairs of the test262 binaries. Each is removed from the argument
//! list as it is read, so what remains is the positional arguments.

use quench_runtime::{ExecutionMode, jit_mode};

use crate::{AOT_FLAG, DYNAMIC_SOURCE_FLAG};

/// Whether `name` is among `args`; every occurrence is removed.
pub fn flag<T: PartialEq<str>>(args: &mut Vec<T>, name: &str) -> bool {
    let present = args.iter().any(|arg| arg == name);
    args.retain(|arg| arg != name);
    present
}

/// The value after the first `name`, removed with it. `None` when `name` is absent, and
/// `Some(None)` when it is the last argument and has no value.
pub fn value_of<T>(args: &mut Vec<T>, name: &str) -> Option<Option<T>>
where
    T: PartialEq<str>,
{
    let index = args.iter().position(|arg| arg == name)?;
    args.remove(index);
    Some((index < args.len()).then(|| args.remove(index)))
}

/// Select native-only (`--aot`), the interpreter (`--no-jit`), one JIT tier alone (`--b-jit`,
/// `--u-jit`, `--q-jit`) or, by default, every tier, and remove the mode switch. The tier choice is
/// the process's (`jit_mode::set_process`), the one mapping `quench` uses.
pub fn take_execution_mode<T: PartialEq<str>>(args: &mut Vec<T>) -> ExecutionMode {
    let native = flag(args, AOT_FLAG);
    let jit = jit_mode::flags()
        .find(|switch| args.iter().any(|arg| arg == *switch))
        .and_then(jit_mode::from_flag)
        .unwrap_or_default();
    args.retain(|arg| !jit_mode::flags().any(|switch| arg == switch));
    jit_mode::set_process(jit);
    if native {
        ExecutionMode::NativeOnly
    } else {
        jit_mode::execution_mode(jit)
    }
}

/// The execution mode and the dynamic-source switch of a run; dynamic source requires `--aot`.
pub fn take_run_mode<T: PartialEq<str>>(args: &mut Vec<T>) -> Result<(ExecutionMode, bool), String> {
    let dynamic_source = flag(args, DYNAMIC_SOURCE_FLAG);
    let mode = take_execution_mode(args);
    if dynamic_source && mode != ExecutionMode::NativeOnly {
        return Err("--dynamic-source requires --aot".into());
    }
    Ok((mode, dynamic_source))
}
