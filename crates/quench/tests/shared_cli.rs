//! Source entry, argv and Wasm export selection through one executable.
#![cfg(all(feature = "source", feature = "wasm"))]
use std::path::Path;
use std::process::{Command, Output};

fn invoke(file: &Path, export: Option<&str>, args: &[&str]) -> Output {
    let mut cli = Command::new(env!("CARGO_BIN_EXE_quench"));
    cli.env_remove("NODE_OPTIONS").arg("--no-jit");
    if let Some(name) = export {
        cli.arg(format!("--invoke={name}"));
    }
    cli.arg(file).args(args).output().expect("run quench")
}

#[test]
fn one_executable_runs_all_three_sources() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shared-cli");
    std::fs::create_dir_all(&root).unwrap();
    let sources = [
        ("entry.lua", "print(arg[1] - arg[2])", None),
        (
            "entry.js",
            "console.log(process.argv[2] - process.argv[3])",
            None,
        ),
        (
            "entry.wat",
            r#"(module (func (export "sub") (param i32 i32) (result i32)
            local.get 0 local.get 1 i32.sub))"#,
            Some("sub"),
        ),
    ];
    for (name, source, export) in sources {
        let file = root.join(name);
        std::fs::write(&file, source).unwrap();
        let output = invoke(&file, export, &["19", "7"]);
        assert!(output.status.success(), "{name}: {output:?}");
        assert_eq!(output.stdout, b"12\n", "{name}");
    }
}

#[test]
fn binary_export_uses_its_signature_and_rejects_non_functions() {
    let source = r#"(module (memory (export "memory") 1)
        (func (export "id") (param i64) (result i64) local.get 0))"#;
    let buffer = wast::parser::ParseBuffer::new(source).unwrap();
    let mut module = wast::parser::parse::<wast::Wat<'_>>(&buffer).unwrap();
    let file = Path::new(env!("CARGO_TARGET_TMPDIR")).join("shared-cli.wasm");
    std::fs::write(&file, module.encode().unwrap()).unwrap();
    let output = invoke(&file, Some("id"), &["4294967296"]);
    assert!(output.status.success(), "{output:?}");
    assert_eq!(output.stdout, b"4294967296\n");
    for (name, args) in [
        ("memory", &["1"][..]),
        ("missing", &["1"]),
        ("id", &[]),
        ("id", &["no"]),
    ] {
        let output = invoke(&file, Some(name), args);
        assert_eq!(output.status.code(), Some(1), "{name}: {output:?}");
        assert!(output.stdout.is_empty());
    }
}
