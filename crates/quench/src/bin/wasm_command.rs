//! Invoke a numeric Wasm export through the shared runtime.
//! An explicit command leaves JS module loading and script arguments alone.
use quench_runtime::{
    jit_mode, EntryRuntime, ExecutionMode, MemoryPolicy, SystemHost, Teardown, WasmExternKind,
    WasmModule, WasmType, WasmValue,
};
use std::process::ExitCode;

pub(super) fn dispatch(args: &[String]) -> Option<Result<ExitCode, String>> {
    let flags = args.iter().take_while(|arg| jit_mode::is_flag(arg)).count();
    let (command, rest) = args[flags..].split_first()?;
    let export = command.strip_prefix("--invoke=")?;
    Some(run(&args[..flags], export, rest))
}

fn run(flags: &[String], export: &str, args: &[String]) -> Result<ExitCode, String> {
    let mut cap = None;
    for flag in flags {
        jit_mode::select(&mut cap, flag)?;
    }
    let (path, values) = args
        .split_first()
        .ok_or("usage: quench [--no-jit] --invoke=NAME MODULE [ARGS...]")?;
    let mode = jit_mode::install(cap.unwrap_or_default());
    let memory = match mode {
        ExecutionMode::Compiled => MemoryPolicy::Throughput,
        _ => MemoryPolicy::MemoryFirst,
    };
    quench::shared_run::select_memory_policy_for(memory);
    let module = load(path, mode)?;
    let (entry, parameters) = arguments(&module, export, values)?;
    let result = EntryRuntime::with_wasm_module(
        SystemHost,
        &module,
        mode,
        memory,
        Teardown::ProcessExit,
        |runtime, instance| runtime.invoke_wasm(instance, entry, &parameters),
    )
    .map_err(|error| error.to_string())?;
    print_result(result)
}

fn arguments(
    module: &WasmModule,
    export: &str,
    values: &[String],
) -> Result<(u32, Vec<WasmValue>), String> {
    let entry = module
        .exports()
        .iter()
        .find(|item| {
            item.name == export && WasmExternKind::from(item.kind) == WasmExternKind::Function
        })
        .ok_or_else(|| format!("no function export {export:?}"))?;
    let function = module
        .function(entry.index)
        .ok_or("invalid function index")?;
    let signature = function.signature();
    if signature.params.len() != values.len() {
        return Err(format!(
            "{export} expects {} arguments, got {}",
            signature.params.len(),
            values.len()
        ));
    }
    let parameters = signature
        .params
        .iter()
        .zip(values)
        .map(|(&ty, text)| number(ty, text))
        .collect::<Result<Vec<_>, _>>()?;
    Ok((entry.index, parameters))
}

fn print_result(result: Option<WasmValue>) -> Result<ExitCode, String> {
    match result {
        None => {}
        Some(WasmValue::I32(n)) => println!("{n}"),
        Some(WasmValue::I64(n)) => println!("{n}"),
        Some(WasmValue::F32(bits)) => println!("{}", f32::from_bits(bits)),
        Some(WasmValue::F64(bits)) => println!("{}", f64::from_bits(bits)),
        _ => return Err("expected a scalar numeric result".into()),
    }
    Ok(ExitCode::SUCCESS)
}

fn load(path: &str, mode: ExecutionMode) -> Result<WasmModule, String> {
    let bytes = std::fs::read(path).map_err(|error| format!("{path}: {error}"))?;
    let engine = quench_wasm::Engine::new();
    let module = if path.ends_with(".wat") {
        let text = std::str::from_utf8(&bytes).map_err(|error| format!("{path}: {error}"))?;
        engine.compile_wat(text)
    } else {
        engine.compile(&bytes)
    }
    .map_err(|error| format!("{path}: {error}"))?;
    module
        .lower_shared_module_for(mode)
        .map_err(|error| format!("{path}: {error}"))
}

fn number(ty: WasmType, text: &str) -> Result<WasmValue, String> {
    let invalid = || format!("invalid {ty:?} argument {text:?}");
    match ty {
        WasmType::I32 => text.parse().map(WasmValue::I32).map_err(|_| invalid()),
        WasmType::I64 => text.parse().map(WasmValue::I64).map_err(|_| invalid()),
        WasmType::F32 => text
            .parse::<f32>()
            .map(|n| WasmValue::F32(n.to_bits()))
            .map_err(|_| invalid()),
        WasmType::F64 => text
            .parse::<f64>()
            .map(|n| WasmValue::F64(n.to_bits()))
            .map_err(|_| invalid()),
        _ => Err(format!("unsupported argument type {ty:?}")),
    }
}
