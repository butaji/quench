//! A single engine image for matched JS, Lua and Wasm instruction profiles.
//! Build with --no-default-features --features lane,quench-runtime/source.
//! This is a diagnostic embedding, not the CLI used for startup or RSS scores.
use quench_lua::{compiler, stdlib::LuaHost};
use quench_runtime::{Engine, ExecutionMode, Host, MemoryPolicy, Runtime, SystemHost};

fn interpreted<H: Host>(mut runtime: Runtime<H>) -> Runtime<H> {
    runtime.set_execution_mode(ExecutionMode::Interpreted);
    runtime.set_memory_policy(MemoryPolicy::MemoryFirst);
    runtime
}

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("expected a Lua, JavaScript or Wasm primitive");
    let source = std::fs::read_to_string(&path).unwrap();
    let tail: Vec<_> = args.collect();
    if path.ends_with(".lua") {
        let program = compiler::compile_chunk(source.as_bytes(), &path).unwrap();
        let host = LuaHost::new(path, tail);
        interpreted(Runtime::new_bare(host))
            .execute_bare(program)
            .unwrap();
    } else if path.ends_with(".wat") {
        let function = quench_wasm::Engine::new()
            .compile_wat(&source)
            .unwrap()
            .lower_shared_i32("run")
            .unwrap();
        let args: Vec<i32> = tail.iter().map(|arg| arg.parse().unwrap()).collect();
        let result = interpreted(Runtime::new(SystemHost))
            .execute_wasm_i32(&function, &args)
            .unwrap()
            .expect("an i32 primitive result");
        println!("{result}");
    } else {
        assert!(path.ends_with(".js"));
        // Match a Lua chunk's local bindings. Only the argument vector is supplied.
        assert!(
            tail.iter()
                .all(|s| s.bytes().all(|b| b.is_ascii_alphanumeric()))
        );
        let script =
            format!("(function(process) {{\n{source}\n}})({{argv: ['', '', ...{tail:?}]}});");
        let program = Engine::specialize(&script, &path).unwrap();
        interpreted(Runtime::new(SystemHost))
            .execute(&program)
            .unwrap();
    }
}
