//! End-to-end residual image check: a `node:readline/promises` question compiles to the small
//! standalone image (no realm, no Node host) and answers from standard input.

use std::{fs, io::Write, process::{Command, Stdio}};

const PROGRAM: &str = r#"import * as readline from "node:readline/promises";
const rl = readline.createInterface({ input: process.stdin, output: process.stdout });
const name = await rl.question("Your name? ");
console.log("hi, " + name);
if ("history".startsWith(name)) console.log("match");
rl.close();
"#;

#[test]
#[ignore = "explicit residual image link and execution check"]
fn a_readline_question_compiles_to_a_residual_image() {
    let directory = std::env::temp_dir().join(format!("quench-residual-readline-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let entry = directory.join("question.mjs");
    fs::write(&entry, PROGRAM).unwrap();
    let binary = directory.join("question");
    let report = directory.join("question.json");
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .args(["compile"]).arg(&entry).arg("-o").arg(&binary)
        .args(["--profile", "experiment", "--report"]).arg(&report)
        .output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let report: serde_json::Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
    assert_eq!(report["support_variant"], "residual", "{report}");
    let mut child = Command::new(&binary).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"hist\n").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout), "Your name? hi, hist\nmatch\n");
    fs::remove_dir_all(directory).unwrap();
}

/// The demo's own shape: the options object a `MakeObject` allocates for the constant-key
/// stores after it, a completer closure no call reaches, the question, a prompt from the
/// answer, a line listener that closes the interface, and a close listener that reads the
/// answer captured from the module's environment. The lines that arrive with the question's
/// chunk are dispatched before the listeners exist, as Node's non-terminal interface does, so
/// only the close listener's output follows the prompt.
const LISTENERS: &str = r#"import * as readline from "node:readline/promises";
const rl = readline.createInterface({
  input: process.stdin,
  output: process.stdout,
  completer: (line) => [line],
});
const name = await rl.question("Your name? ");
rl.setPrompt(name + "> ");
rl.prompt();
rl.on("line", (line) => {
  if (line === "exit") return rl.close();
  console.log("you said: " + line);
  rl.prompt();
});
rl.on("close", () => console.log("bye, " + name));
"#;

#[test]
#[ignore = "explicit residual image link and execution check"]
fn the_readline_demo_with_listeners_compiles_to_a_residual_image() {
    let directory = std::env::temp_dir().join(format!("quench-residual-listeners-{}", std::process::id()));
    fs::create_dir_all(&directory).unwrap();
    let entry = directory.join("listeners.mjs");
    fs::write(&entry, LISTENERS).unwrap();
    let binary = directory.join("listeners");
    let report = directory.join("listeners.json");
    let output = Command::new(env!("CARGO_BIN_EXE_quench"))
        .args(["compile"]).arg(&entry).arg("-o").arg(&binary)
        .args(["--profile", "experiment", "--report"]).arg(&report)
        .output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
    let report: serde_json::Value = serde_json::from_slice(&fs::read(&report).unwrap()).unwrap();
    assert_eq!(report["support_variant"], "residual", "{report}");
    let mut child = Command::new(&binary).stdin(Stdio::piped()).stdout(Stdio::piped()).spawn().unwrap();
    child.stdin.take().unwrap().write_all(b"Ada\nhi\nhistory\n").unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert_eq!(String::from_utf8_lossy(&output.stdout), "Your name? Ada> bye, Ada\n");
    fs::remove_dir_all(directory).unwrap();
}
