use super::*;

/// The three commands of a test262 case (quench, node, bun), run in `jit` or interpreter mode.
pub(super) fn test262_commands(
    options: &Options,
    runner: &Path,
    file: &Path,
    relative: &str,
    jit: bool,
) -> [Vec<String>; 3] {
    let mut quench = vec![options.quench.display().to_string(), "--case".into()];
    if !jit {
        quench.push("--no-jit".into());
    }
    quench.push(file.display().to_string());
    let mut node = vec![options.node.display().to_string()];
    if !jit {
        node.push("--jitless".into());
    }
    node.extend([runner.display().to_string(), relative.to_owned()]);
    let bun = vec![
        options.bun.display().to_string(),
        runner.display().to_string(),
        relative.to_owned(),
    ];
    [quench, node, bun]
}

/// The three commands of a wast case (quench worker, node, bun), run in `jit` or interpreter mode.
pub(super) fn wasm_commands(
    options: &Options,
    runner: &Path,
    file: &Path,
    script: &Path,
    report: &Path,
    jit: bool,
) -> [Vec<String>; 3] {
    let quench = vec![
        options.quench.display().to_string(),
        "--worker".into(),
        file.display().to_string(),
        report.display().to_string(),
    ];
    let mut node = vec![options.node.display().to_string()];
    if !jit {
        node.push("--wasm-jitless".into());
    }
    node.extend([runner.display().to_string(), script.display().to_string()]);
    let bun = vec![
        options.bun.display().to_string(),
        runner.display().to_string(),
        script.display().to_string(),
    ];
    [quench, node, bun]
}
