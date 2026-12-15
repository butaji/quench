use super::*;

pub(super) fn write_file(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))
}

/// Writes the scripts into `scratch`: the case name to its entry script.
pub(super) fn write_scripts(scratch: &Path) -> Result<BTreeMap<&'static str, PathBuf>, String> {
    let dir = scratch.join("scripts");
    fs::create_dir_all(&dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    // The scratch sits inside the repo, whose package.json says "type": "module": the scripts are
    // CommonJS, so their own package.json says so.
    write_file(&dir.join("package.json"), "{\"type\": \"commonjs\"}\n")?;
    let empty = dir.join("empty.js");
    write_file(&empty, "")?;
    let hello = dir.join("hello.js");
    write_file(&hello, "console.log(\"hi\")\n")?;
    Ok(BTreeMap::from([("empty", empty), ("hello", hello)]))
}

/// The suite's fixtures, as its own `run.js` loads them after `base.js`.
pub(super) fn v8_fixtures(run: &str) -> Vec<&str> {
    run.lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("load('")?
                .strip_suffix("');")?
                .strip_suffix(".js")
        })
        .filter(|name| *name != "base")
        .collect()
}

/// The V8-v7 fixtures as runnable scripts in `scratch`, by case name (`v8-<fixture>`).
pub(super) fn write_v8_scripts(
    root: &Path,
    scratch: &Path,
) -> Result<Vec<(String, PathBuf)>, String> {
    let suite = root.join(V8_SUITE);
    let read = |name: &str| {
        fs::read_to_string(suite.join(name)).map_err(|error| {
            format!(
                "{}: {error} (git submodule update --init {V8_SUITE})",
                suite.join(name).display()
            )
        })
    };
    let base = read("base.js")?;
    let run = read("run.js")?;
    v8_fixtures(&run)
        .into_iter()
        .map(|fixture| {
            let path = scratch.join("scripts").join(format!("v8-{fixture}.js"));
            write_file(
                &path,
                &format!("{base}\n{}\n{V8_RUNNER}", read(&format!("{fixture}.js"))?),
            )?;
            Ok((format!("v8-{fixture}"), path))
        })
        .collect()
}
