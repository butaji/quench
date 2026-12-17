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

#[cfg(feature = "jit")]
#[path = "support/aot_compile.rs"]
mod aot_compile;

/// Check the emitted control flow as well as the solved facts. A folded
/// back edge must still leave a valid path to each observable exit.
#[cfg(feature = "jit")]
#[test]
fn counted_initialization_images_preserve_both_exits() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("counted-initialization");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    let wat = include_str!("../../../quench-bench/primitives/cd/vector_loop_alloc.wat");
    let buffer = wast::parser::ParseBuffer::new(wat).unwrap();
    let mut module = wast::parser::parse::<wast::Wat<'_>>(&buffer).unwrap();
    let wasm = module.encode().unwrap();
    for (lang, source) in [
        (
            "js",
            &include_bytes!("../../../quench-bench/primitives/cd/vector_loop_alloc.js")[..],
        ),
        (
            "lua",
            &include_bytes!("../../../quench-bench/primitives/cd/vector_loop_alloc.lua")[..],
        ),
        ("wasm", &wasm[..]),
    ] {
        let file = root.join("input").with_extension(lang);
        let image = root.join(format!("image-{lang}"));
        std::fs::write(&file, source).unwrap();
        let built = aot_compile::compile_experiment(&file, &image);
        assert!(built.status.success(), "{lang} {built:?}");
        for (args, count, expected) in [
            (&[][..], "0", "0\n"),
            (&["run"][..], "18000", "7\n"),
            (&["run", "alt"][..], "9", "7\n"),
        ] {
            let mut command = Command::new(&image);
            if lang == "wasm" {
                command.arg(count);
            } else {
                command.args(args);
            }
            let output = command.output().unwrap();
            assert!(output.status.success(), "{lang} {count} {output:?}");
            assert_eq!(output.stdout, expected.as_bytes(), "{lang} {count}");
        }
    }
}

#[cfg(feature = "jit")]
#[test]
fn canonical_product_images_preserve_signed_zero_and_overflow() {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR")).join("canonical-products");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::write(root.join("package.json"), r#"{"type":"module"}"#).unwrap();
    for (name, expr, zero, product) in [
        ("negative-left", "-2 * x", "-Infinity", "-14"),
        ("negative-right", "x * -2", "-Infinity", "-14"),
        ("positive", "x * 2", "Infinity", "14"),
        ("wide", "x * 1073741824", "Infinity", "7516192768"),
    ] {
        let file = root.join(name).with_extension("js");
        let image = root.join(name);
        let source = format!(
            "function product(x) {{ return {expr}; }}
             const x = process.argv[2] ? 7 : 0;
             const y = product(x);
             console.log(x ? y : 1 / y);"
        );
        std::fs::write(&file, source).unwrap();
        let built = aot_compile::compile_experiment(&file, &image);
        assert!(built.status.success(), "{expr} {built:?}");
        for (args, expected) in [(&[][..], zero), (&["run"][..], product)] {
            let interpreted = invoke(&file, None, args);
            let compiled = Command::new(&image).args(args).output().unwrap();
            for output in [interpreted, compiled] {
                assert!(output.status.success(), "{expr} {output:?}");
                assert_eq!(output.stdout, format!("{expected}\n").as_bytes(), "{expr}");
            }
        }
    }
}
