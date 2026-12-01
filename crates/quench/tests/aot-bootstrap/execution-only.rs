use quench_runtime::{ExecutionMode, ExecutionRequest, Host, ResidualProgram, Runtime, SystemHost};

fn main() {
    assert!(quench_runtime::NATIVE_SUPPORT_IS_EXECUTION_ONLY);
    let mut host = quench::NodeHost::new(vec!["quench".into()]);
    assert_unlinked_resolutions_rejected(&mut host);
    let program = ResidualProgram::read_binary(std::path::Path::new(
        &std::env::args().nth(1).expect("archived program path"),
    ))
    .unwrap();
    for mode in [
        ExecutionMode::Interpreted,
        ExecutionMode::Compiled,
        ExecutionMode::NativeOnly,
    ] {
        let mut runtime = Runtime::new(SystemHost);
        runtime.set_execution_mode(mode);
        let diagnostics = runtime
            .compile_entry(ExecutionRequest::script(
                "let compilationOnly = ;",
                "unavailable.js",
            ))
            .unwrap_err();
        assert!(
            diagnostics[0]
                .to_string()
                .contains("entry source compilation is unavailable")
        );
        let error = runtime.execute(&program).unwrap_err();
        assert!(
            error.to_string().contains("native guest code required"),
            "{mode:?}: {error}"
        );
    }
    println!("execution-only support rejects source and unlinked code in every mode");
}

fn assert_unlinked_resolutions_rejected(host: &mut quench::NodeHost) {
    for specifier in ["node:fs", "./unlinked.mjs"] {
        let error = host
            .resolve_dynamic_import("/unlinked/entry.mjs", specifier)
            .err()
            .expect("execution-only host admitted module source resolution");
        assert_eq!(
            error.message,
            "native guest code required: module source resolution is unavailable"
        );
    }
}
