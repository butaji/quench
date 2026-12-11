//! A `.ts` entry with no package scope takes its goal from its own module syntax, which the
//! source front end answers: the CLI installs it before resolving the entry, so the goal is
//! the same on every run, whatever the compile cache holds.

use std::process::{Command, Output};

/// Module syntax only the entry's import gives, its binding read only inside a function.
const ENTRY: &str = r#"import { createInterface } from "node:readline";
function kind(): string {
  return typeof createInterface;
}
console.log(kind());
"#;

fn run(engine: &str, entry: &std::path::Path, cache: &std::path::Path, jit: bool) -> Output {
    let mut command = Command::new(engine);
    if !jit && engine != "node" {
        command.arg("--no-jit");
    }
    command
        .arg(entry)
        .env_remove("NODE_OPTIONS")
        .env("XDG_CACHE_HOME", cache)
        .output()
        .expect("run the local Node oracle or Quench")
}

#[test]
fn an_unscoped_typescript_entry_is_a_module_on_every_run() {
    // Outside the repository, whose package.json declares every file under it a module.
    let directory =
        std::env::temp_dir().join(format!("quench-typescript-entry-{}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let entry = directory.join("entry.ts");
    std::fs::write(&entry, ENTRY).unwrap();
    let oracle = run("node", &entry, &directory.join("node-cache"), false);
    assert!(
        oracle.status.success(),
        "Node: {}",
        String::from_utf8_lossy(&oracle.stderr)
    );
    for jit in [false, true] {
        let cache = directory.join(format!("cache-{jit}"));
        for run_index in 0..2 {
            let actual = run(env!("CARGO_BIN_EXE_quench"), &entry, &cache, jit);
            assert_eq!(
                (actual.status.code(), &actual.stdout),
                (oracle.status.code(), &oracle.stdout),
                "jit={jit} run={run_index}: {}",
                String::from_utf8_lossy(&actual.stderr)
            );
        }
    }
    std::fs::remove_dir_all(&directory).unwrap();
}
