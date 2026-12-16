//! A single engine image for matched JS, Lua and Wasm instruction profiles.
//! Build with --no-default-features --features lane,quench-runtime/source.
//! This is a diagnostic embedding, not the CLI used for startup or RSS scores.
use quench_lua::{compiler, stdlib::LuaHost};
use quench_runtime::{Engine, ExecutionMode, Host, MemoryPolicy, Runtime, SystemHost};

#[path = "../../cli_unwind.rs"]
mod cli_unwind;
#[path = "../executable.rs"]
mod executable;

fn interpreted<H: Host>(mut runtime: Runtime<H>) -> Runtime<H> {
    runtime.set_execution_mode(ExecutionMode::Interpreted);
    runtime.set_memory_policy(MemoryPolicy::MemoryFirst);
    runtime
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args
        .next()
        .expect("expected a Lua, JavaScript or Wasm primitive");
    let source = std::fs::read_to_string(&path).unwrap();
    let tail: Vec<_> = args.collect();
    if path.ends_with(".lua") {
        let program = compiler::compile_chunk(source.as_bytes(), &path).unwrap();
        let host = LuaHost::new(path, tail);
        interpreted(Runtime::new_bare(host))
            .execute_bare(program)
            .unwrap();
    } else if path.ends_with(".wat") {
        use quench_runtime::WasmValue;
        let module = quench_wasm::Engine::new()
            .compile_wat(&source)
            .unwrap()
            .lower_shared_module()
            .unwrap();
        let (export, values) = match tail.split_first() {
            Some((flag, values)) if flag.starts_with("--export=") => (&flag[9..], values),
            _ => ("run", tail.as_slice()),
        };
        let entry = module
            .exports()
            .iter()
            .find(|item| item.name == export)
            .unwrap();
        let args: Vec<_> = values
            .iter()
            .map(|arg| WasmValue::I32(arg.parse().unwrap()))
            .collect();
        let mut runtime = interpreted(Runtime::new(SystemHost));
        let instance = runtime.instantiate_wasm_module(&module).unwrap();
        match runtime.invoke_wasm(&instance, entry.index, &args).unwrap() {
            Some(WasmValue::I32(value)) => println!("{value}"),
            Some(WasmValue::I64(value)) => println!("{value}"),
            Some(WasmValue::F64(bits)) => println!("{}", f64::from_bits(bits)),
            other => panic!("expected a scalar result, got {other:?}"),
        }
    } else {
        assert!(path.ends_with(".js"));
        // Match a Lua chunk's local bindings. Only the argument vector is supplied.
        assert!(
            tail.iter()
                .all(|s| s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
        );
        let script =
            format!("(function(process) {{\n{source}\n}})({{argv: ['', '', ...{tail:?}]}});");
        let program = Engine::specialize(&script, &path).unwrap();
        interpreted(Runtime::new(SystemHost))
            .execute(&program)
            .unwrap();
    }
}
