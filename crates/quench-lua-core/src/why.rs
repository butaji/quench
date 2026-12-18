//! `quench-lua-core --why <mode> FILE.lua [args...]`: one run of the program with the reports that
//! answer one cost question. A mode turns its `QUENCH_TRACE` reports on for the process (they are
//! read once, so this runs first in `main`) and the words path, which carries them. Reports go to
//! stderr; the program's output stays on stdout.

/// The flag that selects a mode.
pub const WHY_FLAG: &str = "--why";
const TRACE_ENV: &str = "QUENCH_TRACE";
const WORDS_ENV: &str = "QUENCH_CORE_WORDS";

/// The questions `--why` answers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// The residual functions that cost the most in this run, with drift against the model.
    Time,
}

impl Mode {
    /// The mode named `name`, if any.
    #[must_use]
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "time" => Some(Self::Time),
            _ => None,
        }
    }

    /// The `QUENCH_TRACE` reports this mode prints.
    fn traces(self) -> &'static [&'static str] {
        match self {
            Self::Time => &["why", "counters"],
        }
    }
}

/// Parses the arguments after `--why`: the mode, then the program and its arguments.
pub fn parse(args: &[String]) -> Result<(Mode, &[String]), String> {
    let Some((name, rest)) = args.split_first() else {
        return Err("--why needs a mode: time".into());
    };
    let mode = Mode::parse(name).ok_or_else(|| format!("unknown --why mode {name:?}: time"))?;
    Ok((mode, rest))
}

/// Turns the mode's reports on, merged with any `QUENCH_TRACE` already set, and selects the words
/// path. Must run before any trace or path is read, while the process is single-threaded.
pub fn enable(mode: Mode) {
    let mut names: Vec<String> = std::env::var(TRACE_ENV).map(|v| v.split(',').map(str::to_owned).collect()).unwrap_or_default();
    names.extend(mode.traces().iter().map(|&t| t.to_owned()));
    // SAFETY: called first in `main`, before any thread is started and before any environment read.
    unsafe {
        std::env::set_var(TRACE_ENV, names.join(","));
        std::env::set_var(WORDS_ENV, "1");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|s| (*s).to_owned()).collect()
    }

    #[test]
    fn parses_the_mode_then_the_program() {
        let args = words(&["time", "richards.lua", "1", "1", "1"]);
        let (mode, rest) = parse(&args).expect("time is a mode");
        assert_eq!(mode, Mode::Time);
        assert_eq!(rest, &words(&["richards.lua", "1", "1", "1"])[..]);
    }

    #[test]
    fn rejects_a_missing_or_unknown_mode() {
        assert!(parse(&[]).is_err());
        let err = parse(&words(&["speed", "x.lua"])).expect_err("speed is not a mode");
        assert!(err.contains("speed"));
    }
}
