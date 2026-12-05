//! AOT bootstrap fixtures: runtime loaded node api.

use super::*;

#[cfg(unix)]
pub(super) fn qualify_runtime_loaded_node_api(profile: &str, support: Option<String>) {
    use std::fs;
    let directory = std::env::temp_dir().join(format!(
        "quench node api image, {profile}-{}",
        std::process::id()
    ));
    let sources = directory.join("sources");
    fs::create_dir_all(&sources).unwrap();
    let addon = directory.join("addon.node");
    build_napi_addon(&addon);
    let entry = sources.join("entry.cjs");
    write_napi_entry(&entry);
    let oracle = node_napi_oracle(&entry, &addon);
    let sdk = directory.join("support.jsonl");
    if let Some(support) = &support {
        fs::write(&sdk, support).unwrap();
    }
    let binary = directory.join("program");
    let report = directory.join("report.json");
    let sdk = support.is_some().then_some(sdk.as_path());
    compile_napi_program(&entry, sdk, &binary, &report, profile);
    fs::remove_dir_all(&sources).unwrap();
    assert_napi_native_matches(&binary, &directory, &addon, &oracle);
    let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert_reduced_payload(&report, &binary);
    assert!(
        report["dynamic_interface"]["linked"]
            .as_array()
            .unwrap()
            .iter()
            .any(|name| name == "napi_create_int32")
    );
    eprintln!(
        "Node-API dynamic registration/callback/value/descriptors matched Node after source removal: {}",
        binary.display()
    );
}

#[cfg(unix)]
fn build_napi_addon(addon: &Path) {
    use std::process::Command;
    let mut rustc = Command::new("rustc");
    rustc
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/aot-bootstrap/napi-addon.rs"))
        .args([
            "--edition=2024",
            "--crate-type=cdylib",
            "--crate-name=quench_napi_fixture",
            "-C",
            "panic=abort",
            "-o",
        ])
        .arg(addon)
        .env("QUENCH_FIXTURE_NODE_API_VERSION", "8");
    #[cfg(target_os = "macos")]
    rustc.args(["-C", "link-arg=-Wl,-undefined,dynamic_lookup"]);
    let built = rustc.output().unwrap();
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
}

#[cfg(unix)]
fn write_napi_entry(entry: &Path) {
    std::fs::write(
        entry,
        r#"
const target = { exports: {} };
process.dlopen(target, process.argv[2]);
const increment = target.exports.increment;
console.log(JSON.stringify({answer:target.exports.answer, result:increment(41),
  name:increment.name, length:increment.length, keys:Object.keys(target.exports),
  descriptor:Object.getOwnPropertyDescriptor(target.exports, 'answer')}));
"#,
    )
    .unwrap();
}

#[cfg(unix)]
fn node_napi_oracle(entry: &Path, addon: &Path) -> std::process::Output {
    use std::process::Command;
    let oracle = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()))
        .arg(entry)
        .arg(addon)
        .output()
        .unwrap();
    assert!(
        oracle.status.success(),
        "{}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    oracle
}

#[cfg(unix)]
fn compile_napi_program(
    entry: &Path,
    sdk: Option<&Path>,
    binary: &Path,
    report: &Path,
    profile: &str,
) {
    use std::process::Command;
    let mut compiler = Command::new(env!("CARGO_BIN_EXE_quench"));
    compiler
        .arg("compile")
        .arg("--engine-fallback")
        .arg(entry)
        .arg("-o")
        .arg(binary)
        .args(["--profile", profile])
        .arg("--report")
        .arg(report);
    if let Some(sdk) = sdk {
        compiler.arg("--sdk-report").arg(sdk);
    }
    let compiled = compiler.output().unwrap();
    assert!(
        compiled.status.success(),
        "{}",
        String::from_utf8_lossy(&compiled.stderr)
    );
}

#[cfg(unix)]
fn assert_napi_native_matches(
    binary: &Path,
    directory: &Path,
    addon: &Path,
    oracle: &std::process::Output,
) {
    use std::process::Command;
    let native = Command::new(binary)
        .arg(addon)
        .env_clear()
        .current_dir(directory)
        .output()
        .unwrap();
    assert_eq!(
        native.status.code(),
        oracle.status.code(),
        "{}",
        String::from_utf8_lossy(&native.stderr)
    );
    assert_eq!(native.stdout, oracle.stdout);
    assert_eq!(native.stderr, oracle.stderr);
}
