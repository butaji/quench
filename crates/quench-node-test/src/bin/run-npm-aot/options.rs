//! Command-line options of the npm AOT qualification and the native compile command they select.
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

pub(super) struct Options {
    pub(super) node: PathBuf,
    pub(super) compiler: PathBuf,
    pub(super) output: PathBuf,
    pub(super) compile_timeout: Duration,
    pub(super) execute_timeout: Duration,
    pub(super) profile: String,
    pub(super) sdk_report: Option<PathBuf>,
    pub(super) filter: Option<String>,
}

impl Options {
    pub(super) fn parse() -> Result<Self, String> {
        let args = std::env::args().skip(1).collect::<Vec<_>>();
        let [
            node,
            compiler,
            output,
            compile_seconds,
            execute_seconds,
            rest @ ..,
        ] = args.as_slice()
        else {
            return Err("usage: run-npm-aot NODE COMPILER REPORT COMPILE_SECONDS EXECUTE_SECONDS [--profile iteration|release] [--sdk-report FILE] [--package NAME]".into());
        };
        let duration = |value: &str| -> Result<Duration, String> {
            let seconds = value.parse::<u64>().map_err(|e| e.to_string())?;
            if seconds == 0 {
                return Err("positive deadlines are required".into());
            }
            Ok(Duration::from_secs(seconds))
        };
        let mut options = Self {
            node: fs::canonicalize(node).map_err(|e| e.to_string())?,
            compiler: fs::canonicalize(compiler).map_err(|e| e.to_string())?,
            output: PathBuf::from(output),
            compile_timeout: duration(compile_seconds)?,
            execute_timeout: duration(execute_seconds)?,
            profile: "iteration".into(),
            sdk_report: None,
            filter: None,
        };
        Options::apply_flags(&mut options, rest)?;
        if let Some(parent) = options.output.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        Ok(options)
    }

    /// Applies the `--option VALUE` pairs of `rest` to `options`, each option at most once.
    fn apply_flags(options: &mut Self, rest: &[String]) -> Result<(), String> {
        let mut rest = rest.iter();
        while let Some(option) = rest.next() {
            let value = rest
                .next()
                .ok_or_else(|| format!("missing {option} value"))?;
            match option.as_str() {
                "--profile" if matches!(value.as_str(), "iteration" | "release") => {
                    options.profile.clone_from(value)
                }
                "--sdk-report" => {
                    options.sdk_report = Some(fs::canonicalize(value).map_err(|e| e.to_string())?)
                }
                "--package" if options.filter.is_none() => options.filter = Some(value.clone()),
                _ => return Err(format!("unknown or repeated option {option}")),
            }
        }
        Ok(())
    }

    pub(super) fn compile(&self, entry: &Path, binary: &Path, report: &Path) -> Command {
        let mut command = Command::new(&self.compiler);
        command
            .arg("compile")
            .arg(entry)
            .arg("-o")
            .arg(binary)
            .arg("--report")
            .arg(report)
            .arg("--engine-fallback")
            .arg("--profile")
            .arg(&self.profile);
        if let Some(sdk) = &self.sdk_report {
            command.arg("--sdk-report").arg(sdk);
        }
        command
    }
}
