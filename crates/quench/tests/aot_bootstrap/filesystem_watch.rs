//! AOT bootstrap tests: filesystem watch.

use super::*;

/// The `guest` text of `compile_command_preserves_filesystem_watch_delivery_and_lifecycle`.
const COMPILE_COMMAND_PRESERVES_FILESYSTEM_WATCH_DELIVERY_AND_LIFECYCLE_GUEST: &str = r#"
const fs = require('node:fs');
const mode = process.argv[2], root = process.argv[3], file = root + '/watched.txt';
const WATCH_DELIVERY_DEADLINE_MS = 5000, WATCH_MUTATION_DELAY_MS = 100;
const attributes = descriptor => [descriptor.writable, descriptor.enumerable, descriptor.configurable];
const watchSurface = [fs.watch.name, fs.watch.length, ...attributes(Object.getOwnPropertyDescriptor(fs, 'watch'))];
fs.mkdirSync(root); if (mode === 'file') fs.writeFileSync(file, 'before');
const controller = new AbortController();
if (mode === 'missing') {
  try { fs.watch(file); throw new Error('missing path accepted'); }
  catch (error) { console.log(JSON.stringify({watchSurface,error:[error.name,error.code,error.syscall,error.path === file,error.filename === file,error.errno],
    message:error.message.replace(file,'<path>'),keys:Object.keys(error),descriptors:Object.keys(error).map(name=>attributes(Object.getOwnPropertyDescriptor(error,name)))})); }
} else {
  const events = [];
  const deadline = setTimeout(() => { throw new Error('watch delivery timeout'); }, WATCH_DELIVERY_DEADLINE_MS);
  const watcher = fs.watch(mode === 'file' ? file : root, {encoding:'buffer', signal:controller.signal}, (kind, filename) => {
    if (mode === 'abort' || filename.toString() !== 'watched.txt') return;
    events.push([kind, Buffer.isBuffer(filename), filename.toString()]); watcher.close();
  });
  const prototype = Object.getPrototypeOf(watcher);
  const methods = ['close','ref','unref'].map(name => { const descriptor = Object.getOwnPropertyDescriptor(prototype,name);
    return [name,descriptor.value.name,descriptor.value.length,...attributes(descriptor),descriptor.value === watcher[name]]; });
  const identity = [watcher.ref() === watcher, watcher.unref() === watcher, watcher.ref() === watcher];
  watcher.on('close', () => {
    clearTimeout(deadline);
    console.log(JSON.stringify({events,identity,watchSurface,methods,constructor:watcher.constructor.name,aborted:controller.signal.aborted,
      closeResult:watcher.close(),contents:fs.existsSync(file) ? fs.readFileSync(file,'utf8') : null}));
  });
  setTimeout(() => { if (mode === 'abort') controller.abort('stop');
    else if (mode === 'file') fs.appendFileSync(file,'-after');
    else fs.writeFileSync(file,'created'); }, WATCH_MUTATION_DELAY_MS);
}
"#;

#[test]
#[cfg(any(target_os = "linux", target_os = "macos"))]
#[ignore = "explicit source-independent filesystem-watch oracle qualification"]
fn compile_command_preserves_filesystem_watch_delivery_and_lifecycle() {
    use std::fs;
    let directory =
        std::env::temp_dir().join(format!("quench native watcher, {}", std::process::id()));
    fs::create_dir(&directory).unwrap();
    let sdk = directory.join("support.jsonl");
    fs::write(&sdk, pinned_support_report()).unwrap();
    let guest = COMPILE_COMMAND_PRESERVES_FILESYSTEM_WATCH_DELIVERY_AND_LIFECYCLE_GUEST;
    for extension in ["cjs", "cts"] {
        let sources = directory.join(extension);
        fs::create_dir(&sources).unwrap();
        let entry = sources.join(format!("entry.{extension}"));
        let text = watch_guest_for(extension, guest);
        fs::write(&entry, text).unwrap();
        let oracles = collect_watch_oracles(&entry, &directory, extension);
        let binary = directory.join(format!("native-{extension}"));
        let report = directory.join(format!("{extension}.json"));
        compile_watch_entry(&entry, &sdk, &binary, &report);
        fs::remove_dir_all(&sources).unwrap();
        for (mode, oracle) in oracles {
            assert_watch_native_matches(&binary, &directory, extension, mode, oracle);
        }
        assert_watch_report(report, &binary);
        eprintln!(
            "Filesystem watch delivery/lifecycle ({extension}) matched Node in interpreter, JIT and source-deleted native image: {}",
            binary.display()
        );
    }
}

fn watch_guest_for(extension: &str, guest: &str) -> String {
    let text = if extension == "cts" {
        guest.replace("const watcher = fs.watch(", "const watcher = (fs.watch(").replace("watcher.close();\n  });", "watcher.close();\n  }) as unknown as { close():number, ref():string, unref():boolean });")
    } else {
        guest.to_owned()
    };
    text
}

fn collect_watch_oracles(
    entry: &std::path::PathBuf,
    directory: &std::path::PathBuf,
    extension: &str,
) -> Vec<(&'static str, std::process::Output)> {
    use std::fs;
    use std::process::Command;
    let mut oracles = Vec::new();
    for mode in ["file", "directory", "abort", "missing"] {
        let data = directory.join(format!("{extension}-{mode}-data"));
        let mut node = Command::new(std::env::var_os("NODE_BIN").unwrap_or_else(|| "node".into()));
        let oracle = node.arg(&entry).arg(mode).arg(&data).output().unwrap();
        assert!(
            oracle.status.success(),
            "{}",
            String::from_utf8_lossy(&oracle.stderr)
        );
        assert!(!oracle.stdout.is_empty());
        fs::remove_dir_all(&data).unwrap();
        for jit in [false, true] {
            let actual_data = directory.join(format!("{extension}-{mode}-jit-{jit}-data"));
            let mut command = Command::new(env!("CARGO_BIN_EXE_quench"));
            if !jit {
                command.arg("--no-jit");
            }
            let actual = command
                .arg(&entry)
                .arg(mode)
                .arg(&actual_data)
                .output()
                .unwrap();
            assert_eq!(
                actual.status.code(),
                oracle.status.code(),
                "{extension} {mode} jit={jit}: {}",
                String::from_utf8_lossy(&actual.stderr)
            );
            assert_eq!(actual.stdout, oracle.stdout, "{extension} {mode} jit={jit}");
            assert_eq!(actual.stderr, oracle.stderr);
            fs::remove_dir_all(&actual_data).unwrap();
        }
        oracles.push((mode, oracle));
    }
    oracles
}

fn compile_watch_entry(
    entry: &std::path::PathBuf,
    sdk: &std::path::PathBuf,
    binary: &std::path::PathBuf,
    report: &std::path::PathBuf,
) {
    use std::process::Command;
    let compile = Command::new(env!("CARGO_BIN_EXE_quench"))
        .arg("compile")
        .arg(&entry)
        .arg("-o")
        .arg(&binary)
        .arg("--report")
        .arg(&report)
        .args(["--profile", "iteration", "--sdk-report"])
        .arg(&sdk)
        .output()
        .unwrap();
    assert!(
        compile.status.success(),
        "{}",
        String::from_utf8_lossy(&compile.stderr)
    );
}

fn assert_watch_native_matches(
    binary: &std::path::PathBuf,
    directory: &std::path::PathBuf,
    extension: &str,
    mode: &str,
    oracle: std::process::Output,
) {
    use std::fs;
    use std::process::Command;
    let data = directory.join(format!("{extension}-{mode}-native-data"));
    let actual = Command::new(&binary)
        .arg(mode)
        .arg(&data)
        .env_clear()
        .current_dir(&directory)
        .output()
        .unwrap();
    assert_eq!(
        actual.status.code(),
        oracle.status.code(),
        "{extension} {mode}: {}",
        String::from_utf8_lossy(&actual.stderr)
    );
    assert_eq!(actual.stdout, oracle.stdout, "{extension} {mode}");
    assert_eq!(actual.stderr, oracle.stderr);
    fs::remove_dir_all(data).unwrap();
}

fn assert_watch_report(report: std::path::PathBuf, binary: &std::path::PathBuf) {
    use std::fs;
    let report: serde_json::Value = serde_json::from_slice(&fs::read(report).unwrap()).unwrap();
    assert_reduced_payload(&report, &binary);
}
