use super::*;

/// The source of the generated module: `FUNCTIONS` small functions and an export of all of them.
pub(super) fn module_source() -> String {
    let mut text = String::new();
    for index in 0..FUNCTIONS {
        let _ = writeln!(
            text,
            "function f{index}(x) {{ return x * {index} + {}; }}",
            index % 7
        );
    }
    let names: Vec<String> = (0..FUNCTIONS).map(|index| format!("f{index}")).collect();
    let _ = writeln!(text, "module.exports = {{ {} }};", names.join(", "));
    text
}

pub(super) fn write_file(path: &Path, text: &str) -> Result<(), String> {
    fs::write(path, text).map_err(|error| format!("{}: {error}", path.display()))
}

/// Writes the scripts into `scratch`: the case name to its entry script.
pub(super) fn write_scripts(scratch: &Path) -> Result<BTreeMap<&'static str, PathBuf>, String> {
    let dir = scratch.join("scripts");
    let module = dir.join("module");
    fs::create_dir_all(&module).map_err(|error| format!("{}: {error}", module.display()))?;
    // The scratch sits inside the repo, whose package.json says "type": "module": the scripts are
    // CommonJS, so their own package.json says so (otherwise `require` is undefined in module).
    write_file(&dir.join("package.json"), "{\"type\": \"commonjs\"}\n")?;
    let empty = dir.join("empty.js");
    write_file(&empty, "")?;
    let hello = dir.join("hello.js");
    write_file(&hello, "console.log(\"hi\")\n")?;
    write_file(&module.join("lib.js"), &module_source())?;
    let main = module.join("main.js");
    write_file(
        &main,
        "const lib = require(\"./lib.js\");\nconsole.log(Object.keys(lib).length);\n",
    )?;
    Ok(BTreeMap::from([
        ("empty", empty),
        ("hello", hello),
        ("module", main),
    ]))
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
